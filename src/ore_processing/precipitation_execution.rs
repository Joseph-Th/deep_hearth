//! Finite-energy, atom-balanced two-reactant chemistry with separate product custody.

use std::error::Error;
use std::fmt::{Display, Formatter};

use super::ChemicalReactionDefinition;
#[cfg(test)]
use super::ChemicalReactionKind;
use crate::capability::CapabilityEvaluationError;
#[cfg(test)]
use crate::content::{
    FORM_CRUSHED, FORM_MATTE, FORM_MOLTEN, FORM_SCRAP, MATERIAL_GALENA, MATERIAL_IRON,
    MATERIAL_IRON_SULFIDE, MATERIAL_LEAD,
};
use crate::core::quantity::{Energy, Mass, Temperature};
use crate::core::state::AppState;
use crate::core::throughput::MassFlowDurationError;
use crate::energy::EnergyStoreId;
use crate::energy::{EnergyCarrier, EnergySupplyError, PowerDurationError};
use crate::equipment::EquipmentId;
use crate::equipment::EquipmentProviderError;
use crate::inventory::{ConsumedMaterialTrace, MaterialLotSelection, StockpileId};
use crate::maintenance::ActiveConditionDurationError;
use crate::material::{CommodityKey, MaterialLotSpec};
use crate::production::{
    ProcessId, ProcessInputError, ProcessOutputStream, ProcessOutputStreamId, ProcessResolution,
    ProcessResolutionError, ProductionJobId, ProductionJobRecord, validate_process_inputs,
};
use crate::registry::Registries;

use super::powered_physics::{
    PoweredOreEquipmentError, PoweredOreJobValidationError, PoweredOreProviderError,
    PoweredOreSupplyError, PoweredOreTimingError, resolve_powered_ore_job_replay,
    resolve_powered_ore_provider, resolve_powered_ore_supply, validate_powered_ore_job_replay,
};

// Exactly one-fifth of the balanced PbS + Fe -> Pb + FeS molar charge.
// All four terms are whole milligrams; the 59.021 g unit fits the physically
// constructible four-pot 80 g arc furnace without inventing finer precision.
#[cfg(test)]
pub(super) const GALENA_MG: u64 = ChemicalReactionKind::LeadPrecipitation
    .charge()
    .ore_mass
    .milligrams();
#[cfg(test)]
pub(super) const IRON_MG: u64 = ChemicalReactionKind::LeadPrecipitation
    .charge()
    .reductant_mass
    .milligrams();
#[cfg(test)]
pub(super) const LEAD_MG: u64 = ChemicalReactionKind::LeadPrecipitation
    .charge()
    .primary_mass
    .milligrams();
#[cfg(test)]
pub(super) const MATTE_MG: u64 = ChemicalReactionKind::LeadPrecipitation
    .charge()
    .residue_mass
    .milligrams();

#[derive(Clone, Copy, Debug)]
pub struct ChemicalReactionRequest<'a> {
    process: ProcessId,
    source: StockpileId,
    selections: &'a [MaterialLotSelection],
    equipment: EquipmentId,
    energy_store: EnergyStoreId,
}

impl<'a> ChemicalReactionRequest<'a> {
    #[must_use]
    pub const fn new(
        process: ProcessId,
        source: StockpileId,
        selections: &'a [MaterialLotSelection],
        equipment: EquipmentId,
        energy_store: EnergyStoreId,
    ) -> Self {
        Self {
            process,
            source,
            selections,
            equipment,
            energy_store,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChemicalReactionBatchError {
    UnrecognizedInput {
        commodity: CommodityKey,
    },
    ImpureInput {
        commodity: CommodityKey,
    },
    InputTooHot {
        current: Temperature,
        maximum: Temperature,
    },
    MissingReactant,
    InvalidMolarCharge {
        ore: Mass,
        reductant: Mass,
        required_ore: Mass,
        required_reductant: Mass,
    },
    MassOverflow,
}

impl Display for ChemicalReactionBatchError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnrecognizedInput { commodity } => write!(
                formatter,
                "chemical reaction input material {} form {} is not a supported reactant",
                commodity.material().value(),
                commodity.form().value()
            ),
            Self::ImpureInput { commodity } => write!(
                formatter,
                "chemical reaction input material {} form {} is not chemically pure",
                commodity.material().value(),
                commodity.form().value()
            ),
            Self::InputTooHot { current, maximum } => write!(
                formatter,
                "chemical reaction input is {} mK; maximum is {} mK",
                current.millikelvin(),
                maximum.millikelvin()
            ),
            Self::MissingReactant => {
                formatter.write_str("chemical charge requires both authored reactants")
            }
            Self::InvalidMolarCharge {
                ore,
                reductant,
                required_ore,
                required_reductant,
            } => write!(
                formatter,
                "chemical charge has {} mg ore and {} mg reductant; whole charge units require {}:{} mg",
                ore.milligrams(),
                reductant.milligrams(),
                required_ore.milligrams(),
                required_reductant.milligrams()
            ),
            Self::MassOverflow => formatter.write_str(
                "chemical reaction reactant or product mass exceeds the representable range",
            ),
        }
    }
}
impl Error for ChemicalReactionBatchError {}

/// Deterministic reaction outputs reconstructed from immutable consumed traces.
fn resolve_reaction_batch(
    traces: &[ConsumedMaterialTrace],
    definition: ChemicalReactionDefinition,
) -> Result<[MaterialLotSpec; 2], ChemicalReactionBatchError> {
    let charge = definition.charge();
    let temperature = definition.operating_temperature();
    let mut ore = 0_u64;
    let mut reductant = 0_u64;
    for trace in traces {
        let profile = trace.profile();
        let commodity = profile.commodity();
        if profile.temperature() > temperature {
            return Err(ChemicalReactionBatchError::InputTooHot {
                current: profile.temperature(),
                maximum: temperature,
            });
        }
        if profile
            .composition()
            .parts_per_million(commodity.material())
            != 1_000_000
        {
            return Err(ChemicalReactionBatchError::ImpureInput { commodity });
        }
        let target = if commodity == charge.ore {
            &mut ore
        } else if charge.matches_reductant(commodity) {
            &mut reductant
        } else {
            return Err(ChemicalReactionBatchError::UnrecognizedInput { commodity });
        };
        *target = target
            .checked_add(trace.mass().milligrams())
            .ok_or(ChemicalReactionBatchError::MassOverflow)?;
    }
    if ore == 0 || reductant == 0 {
        return Err(ChemicalReactionBatchError::MissingReactant);
    }
    let units = ore / charge.ore_mass.milligrams();
    if !ore.is_multiple_of(charge.ore_mass.milligrams())
        || reductant
            != units
                .checked_mul(charge.reductant_mass.milligrams())
                .ok_or(ChemicalReactionBatchError::MassOverflow)?
    {
        return Err(ChemicalReactionBatchError::InvalidMolarCharge {
            ore: Mass::from_milligrams(ore),
            reductant: Mass::from_milligrams(reductant),
            required_ore: charge.ore_mass,
            required_reductant: charge.reductant_mass,
        });
    }
    let product = |commodity, mass: Mass| -> Result<_, ChemicalReactionBatchError> {
        let mass = units
            .checked_mul(mass.milligrams())
            .ok_or(ChemicalReactionBatchError::MassOverflow)?;
        Ok(MaterialLotSpec::new(
            commodity,
            Mass::from_milligrams(mass),
            temperature,
        ))
    };
    Ok([
        product(charge.primary, charge.primary_mass)?,
        product(charge.residue, charge.residue_mass)?,
    ])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChemicalReactionResolutionError {
    UnknownProcess {
        process: ProcessId,
    },
    Input(ProcessInputError),
    Batch(ChemicalReactionBatchError),
    Equipment(EquipmentProviderError),
    Capability(CapabilityEvaluationError),
    MissingMassFlowCapability,
    MissingMaximumBatchMassCapability,
    BatchMassExceeded {
        selected: Mass,
        maximum: Mass,
    },
    Energy(EnergySupplyError),
    WrongEnergyCarrier {
        required: EnergyCarrier,
        provided: EnergyCarrier,
    },
    ThroughputDuration(MassFlowDurationError),
    EnergyDuration(PowerDurationError),
    ConditionDuration(ActiveConditionDurationError),
    Resolution(ProcessResolutionError),
}

impl Display for ChemicalReactionResolutionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownProcess { process } => {
                write!(
                    formatter,
                    "chemical reaction process {} is not registered",
                    process.value()
                )
            }
            Self::Input(error) => {
                write!(
                    formatter,
                    "chemical reaction input selection failed: {error}"
                )
            }
            Self::Batch(error) => write!(formatter, "chemical reaction batch rejected: {error}"),
            Self::Equipment(error) => {
                write!(formatter, "chemical reaction furnace unavailable: {error}")
            }
            Self::Capability(error) => write!(
                formatter,
                "chemical reaction furnace capability failed: {error}"
            ),
            Self::MissingMassFlowCapability => formatter
                .write_str("chemical reaction furnace lacks the authored mass-flow capability"),
            Self::MissingMaximumBatchMassCapability => formatter.write_str(
                "chemical reaction furnace lacks the authored maximum-batch-mass capability",
            ),
            Self::BatchMassExceeded { selected, maximum } => write!(
                formatter,
                "chemical reaction charge is {} mg but furnace maximum is {} mg",
                selected.milligrams(),
                maximum.milligrams()
            ),
            Self::Energy(error) => write!(
                formatter,
                "chemical reaction electrical supply unavailable: {error}"
            ),
            Self::WrongEnergyCarrier { required, provided } => write!(
                formatter,
                "chemical reaction requires {required:?} energy but supply carries {provided:?}"
            ),
            Self::ThroughputDuration(error) => write!(
                formatter,
                "chemical reaction throughput cannot be scheduled: {error}"
            ),
            Self::EnergyDuration(error) => write!(
                formatter,
                "chemical reaction energy delivery cannot be scheduled: {error}"
            ),
            Self::ConditionDuration(error) => write!(
                formatter,
                "chemical reaction furnace condition cannot sustain the batch: {error}"
            ),
            Self::Resolution(error) => {
                write!(
                    formatter,
                    "chemical reaction output resolution failed: {error}"
                )
            }
        }
    }
}
impl Error for ChemicalReactionResolutionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Input(error) => Some(error),
            Self::Batch(error) => Some(error),
            Self::Equipment(error) => Some(error),
            Self::Capability(error) => Some(error),
            Self::Energy(error) => Some(error),
            Self::ThroughputDuration(error) => Some(error),
            Self::EnergyDuration(error) => Some(error),
            Self::ConditionDuration(error) => Some(error),
            Self::Resolution(error) => Some(error),
            Self::UnknownProcess { .. }
            | Self::MissingMassFlowCapability
            | Self::MissingMaximumBatchMassCapability
            | Self::BatchMassExceeded { .. }
            | Self::WrongEnergyCarrier { .. } => None,
        }
    }
}

impl From<PoweredOreProviderError> for ChemicalReactionResolutionError {
    fn from(error: PoweredOreProviderError) -> Self {
        match error {
            PoweredOreProviderError::Provider(error) => Self::Equipment(error),
            PoweredOreProviderError::Capability(error) => Self::Capability(error),
            PoweredOreProviderError::Equipment(error) => match error {
                PoweredOreEquipmentError::MissingMassFlowCapability => {
                    Self::MissingMassFlowCapability
                }
                PoweredOreEquipmentError::MissingMaximumBatchMassCapability => {
                    Self::MissingMaximumBatchMassCapability
                }
                PoweredOreEquipmentError::BatchMassExceeded { selected, maximum } => {
                    Self::BatchMassExceeded { selected, maximum }
                }
            },
        }
    }
}
impl From<PoweredOreSupplyError> for ChemicalReactionResolutionError {
    fn from(error: PoweredOreSupplyError) -> Self {
        match error {
            PoweredOreSupplyError::Supply(error) => Self::Energy(error),
            PoweredOreSupplyError::WrongEnergyCarrier { required, provided } => {
                Self::WrongEnergyCarrier { required, provided }
            }
            PoweredOreSupplyError::Timing(error) => match error {
                PoweredOreTimingError::Throughput(error) => Self::ThroughputDuration(error),
                PoweredOreTimingError::Energy(error) => Self::EnergyDuration(error),
                PoweredOreTimingError::Condition(error) => Self::ConditionDuration(error),
            },
        }
    }
}

#[must_use]
#[derive(Debug)]
pub struct ResolvedChemicalReaction {
    resolution: ProcessResolution,
    required_energy: Energy,
    equipment: EquipmentId,
}

impl ResolvedChemicalReaction {
    pub const fn process_resolution(&self) -> &ProcessResolution {
        &self.resolution
    }
    pub const fn required_energy(&self) -> Energy {
        self.required_energy
    }
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }
}

/// Validates two **physically selected** reactants, their integer mole charge,
/// installed furnace throughput/temperature, finite electrical supply and
/// separate metal and residue or captured-gas custody streams.
pub fn resolve_chemical_reaction(
    registries: &Registries,
    state: &AppState,
    request: ChemicalReactionRequest<'_>,
) -> Result<ResolvedChemicalReaction, ChemicalReactionResolutionError> {
    let definition = registries
        .ore_processing()
        .get_chemical_reaction(request.process)
        .ok_or(ChemicalReactionResolutionError::UnknownProcess {
            process: request.process,
        })?;
    let inputs =
        validate_process_inputs(state, request.process, request.source, request.selections)
            .map_err(ChemicalReactionResolutionError::Input)?;
    let mass = inputs.input_mass();
    let provider = resolve_powered_ore_provider(
        registries,
        state,
        request.process,
        request.equipment,
        definition.operating_profile(),
        mass,
    )
    .map_err(ChemicalReactionResolutionError::from)?;
    let [metal, residue_product] = resolve_reaction_batch(inputs.consumed_inputs(), definition)
        .map_err(ChemicalReactionResolutionError::Batch)?;
    let supply = resolve_powered_ore_supply(
        registries,
        state,
        request.energy_store,
        definition.operating_profile(),
        mass,
        provider.processing_rate(),
        provider.condition_before(),
    )
    .map_err(ChemicalReactionResolutionError::from)?;
    let resolution = inputs
        .resolve_with_energy_and_equipment(
            supply.duration(),
            vec![
                ProcessOutputStream::new(ProcessOutputStreamId::PRIMARY, vec![metal]),
                ProcessOutputStream::new(ProcessOutputStreamId::RESIDUE, vec![residue_product]),
            ],
            supply.energy_supply(),
            provider.validated_use(),
            supply.condition_after(),
        )
        .map_err(ChemicalReactionResolutionError::Resolution)?;
    Ok(ResolvedChemicalReaction {
        resolution,
        required_energy: supply.required_energy(),
        equipment: provider.id(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChemicalReactionJobValidationError {
    Powered(PoweredOreJobValidationError),
    Batch(ChemicalReactionBatchError),
    OutputMismatch { job: ProductionJobId },
}

impl Display for ChemicalReactionJobValidationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Powered(error) => write!(
                formatter,
                "persisted chemical reaction job violates powered ore physics: {error}"
            ),
            Self::Batch(error) => write!(
                formatter,
                "persisted chemical reaction job has an invalid reactant charge: {error}"
            ),
            Self::OutputMismatch { job } => write!(
                formatter,
                "persisted chemical reaction job {} has noncanonical chemical product outputs",
                job.value()
            ),
        }
    }
}
impl Error for ChemicalReactionJobValidationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Powered(error) => Some(error),
            Self::Batch(error) => Some(error),
            Self::OutputMismatch { .. } => None,
        }
    }
}

pub(crate) fn validate_loaded_chemical_reaction_job(
    registries: &Registries,
    job: &ProductionJobRecord,
) -> Result<(), ChemicalReactionJobValidationError> {
    let Some(definition) = registries
        .ore_processing()
        .get_chemical_reaction(job.process())
    else {
        return Ok(());
    };
    let replay = resolve_powered_ore_job_replay(registries, job, definition.operating_profile())
        .map_err(ChemicalReactionJobValidationError::Powered)?;
    let [metal, residue_product] = resolve_reaction_batch(job.consumed_inputs(), definition)
        .map_err(ChemicalReactionJobValidationError::Batch)?;
    let matches = match job.output_streams() {
        [primary, residue] => {
            primary.id() == ProcessOutputStreamId::PRIMARY
                && residue.id() == ProcessOutputStreamId::RESIDUE
                && primary.outputs() == [metal]
                && residue.outputs() == [residue_product]
        }
        _ => false,
    };
    if !matches {
        return Err(ChemicalReactionJobValidationError::OutputMismatch { job: job.id() });
    }
    validate_powered_ore_job_replay(registries, job, replay)
        .map_err(ChemicalReactionJobValidationError::Powered)
}

#[cfg(test)]
#[path = "precipitation_execution_tests.rs"]
mod tests;
