//! Direct player-labor constituent separation using the same conservative material projection as machinery.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::{Mass, MassFlow};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::equipment::EquipmentId;
use crate::inventory::{
    MaterialLotSelection, MaterialStackProjection, MaterialStackProjectionError, StockpileId,
};
use crate::labor::{
    PlayerWork, PlayerWorkCommitError, PlayerWorkStartError, ValidatedPlayerWorkStart,
    validate_player_work_start,
};
use crate::logistics::{
    PlayerEquipmentAccessError, PlayerStockpileAccessError, validate_player_equipment_access,
    validate_player_stockpile_access,
};
use crate::player::validate_optional_player_action;
use crate::production::{
    ProcessId, ProcessInputError, ProcessOutputRoute, ProcessOutputStream, ProcessResolution,
    ProcessResolutionError, ProductionJobId, StartProcessCommitError, StartProcessError,
    ValidatedStartProcess, validate_process_inputs, validate_start_manual_process_routed,
};
use crate::registry::Registries;

use super::{ConstituentSeparationBatchError, resolve_separation_outputs};
use crate::ore_processing::ManualConstituentSeparationProcessDefinition;
use crate::ore_processing::manual_physics::{
    resolve_manual_ore_duration, resolve_manual_ore_equipment, validate_manual_ore_batch,
    validate_manual_ore_handling,
};
use crate::ore_processing::{ManualOreEquipmentError, ManualOrePhysicsError};

/// Explicit selected-batch request for direct hand sorting.
#[derive(Clone, Copy, Debug)]
pub struct ManualConstituentSeparationRequest<'selection> {
    process: ProcessId,
    source: StockpileId,
    selections: &'selection [MaterialLotSelection],
    equipment: Option<EquipmentId>,
}

impl<'selection> ManualConstituentSeparationRequest<'selection> {
    #[must_use]
    pub const fn new(
        process: ProcessId,
        source: StockpileId,
        selections: &'selection [MaterialLotSelection],
    ) -> Self {
        Self {
            process,
            source,
            selections,
            equipment: None,
        }
    }

    /// Uses a durable picking surface/workstation while preserving direct player attention.
    #[must_use]
    pub const fn with_equipment(mut self, equipment: EquipmentId) -> Self {
        self.equipment = Some(equipment);
        self
    }
}

/// Failure while resolving a manual separation batch before any player attention is reserved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManualConstituentSeparationResolutionError {
    UnknownProcess { process: ProcessId },
    PlayerDead,
    StockpileAccess(PlayerStockpileAccessError),
    EquipmentAccess(PlayerEquipmentAccessError),
    Stack(MaterialStackProjectionError),
    Input(ProcessInputError),
    Equipment(ManualOreEquipmentError),
    Physics(ManualOrePhysicsError),
    Batch(ConstituentSeparationBatchError),
    Resolution(ProcessResolutionError),
}

impl Display for ManualConstituentSeparationResolutionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownProcess { process } => write!(
                formatter,
                "process {} has no authored manual constituent-separation semantics",
                process.value()
            ),
            Self::PlayerDead => formatter.write_str("dead player cannot resolve manual separation"),
            Self::StockpileAccess(error) => {
                write!(
                    formatter,
                    "manual separation stockpile access failed: {error}"
                )
            }
            Self::EquipmentAccess(error) => {
                write!(
                    formatter,
                    "manual separation equipment access failed: {error}"
                )
            }
            Self::Stack(error) => {
                write!(
                    formatter,
                    "manual separation stack selection failed: {error}"
                )
            }
            Self::Input(error) => write!(formatter, "manual separation input failed: {error}"),
            Self::Equipment(error) => {
                write!(formatter, "manual separation equipment failed: {error}")
            }
            Self::Physics(error) => write!(formatter, "manual separation physics failed: {error}"),
            Self::Batch(error) => write!(formatter, "manual separation batch failed: {error}"),
            Self::Resolution(error) => {
                write!(
                    formatter,
                    "manual separation process resolution failed: {error}"
                )
            }
        }
    }
}

impl Error for ManualConstituentSeparationResolutionError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::StockpileAccess(error) => Some(error),
            Self::EquipmentAccess(error) => Some(error),
            Self::Stack(error) => Some(error),
            Self::Input(error) => Some(error),
            Self::Equipment(error) => Some(error),
            Self::Physics(error) => Some(error),
            Self::Batch(error) => Some(error),
            Self::Resolution(error) => Some(error),
            Self::UnknownProcess { .. } | Self::PlayerDead => None,
        }
    }
}

/// Fully resolved manual sorting batch with optional durable equipment and no stored energy.
#[must_use]
#[derive(Debug)]
pub struct ResolvedManualConstituentSeparation {
    resolution: ProcessResolution,
    processing_rate: MassFlow,
    target_mass: Mass,
    residue_mass: Mass,
}

impl ResolvedManualConstituentSeparation {
    pub const fn process_resolution(&self) -> &ProcessResolution {
        &self.resolution
    }

    #[must_use]
    pub const fn processing_rate(&self) -> MassFlow {
        self.processing_rate
    }

    #[must_use]
    pub const fn duration(&self) -> TickSpan {
        self.resolution.duration()
    }

    #[must_use]
    pub const fn target_mass(&self) -> Mass {
        self.target_mass
    }

    #[must_use]
    pub const fn residue_mass(&self) -> Mass {
        self.residue_mass
    }
}

/// Resolves a deterministic hand-sorting pass from exact selected composition.
pub fn resolve_manual_constituent_separation_process(
    registries: &Registries,
    state: &AppState,
    request: ManualConstituentSeparationRequest<'_>,
) -> Result<ResolvedManualConstituentSeparation, ManualConstituentSeparationResolutionError> {
    let ManualConstituentSeparationRequest {
        process,
        source,
        selections,
        equipment,
    } = request;
    let definition = registries
        .ore_processing()
        .get_manual_constituent_separation(process)
        .ok_or(ManualConstituentSeparationResolutionError::UnknownProcess { process })?;
    let inputs = validate_process_inputs(state, process, source, selections)
        .map_err(ManualConstituentSeparationResolutionError::Input)?;
    validate_manual_ore_handling(inputs.consumed_inputs())
        .map_err(ManualConstituentSeparationResolutionError::Physics)?;
    let selected_mass = inputs.input_mass();
    validate_manual_ore_batch(definition.operating_profile(), selected_mass)
        .map_err(ManualConstituentSeparationResolutionError::Physics)?;
    let target_particle_size_policy = registries
        .materials()
        .get_form(definition.target_output_form())
        .unwrap_or_else(|| {
            unreachable!("registered manual separation target output form must remain available")
        })
        .particle_size_policy();
    let outputs = resolve_separation_outputs(
        registries.materials(),
        definition.physics(),
        target_particle_size_policy,
        inputs.consumed_inputs(),
    )
    .map_err(ManualConstituentSeparationResolutionError::Batch)?;
    let output_streams = vec![
        ProcessOutputStream::new(
            ManualConstituentSeparationProcessDefinition::TARGET_STREAM,
            outputs.target,
        ),
        ProcessOutputStream::new(
            ManualConstituentSeparationProcessDefinition::RESIDUE_STREAM,
            outputs.residue,
        ),
    ];
    let (resolution, processing_rate) = match equipment {
        None => {
            let duration = resolve_manual_ore_duration(
                registries.core().physical_tick_duration(),
                definition.operating_profile(),
                selected_mass,
            )
            .map_err(ManualConstituentSeparationResolutionError::Physics)?;
            let resolution = inputs
                .resolve_without_resources_routed(duration, output_streams)
                .map_err(ManualConstituentSeparationResolutionError::Resolution)?;
            (resolution, definition.processing_rate())
        }
        Some(equipment) => {
            let assisted = resolve_manual_ore_equipment(
                registries,
                state,
                process,
                definition.operating_profile(),
                selected_mass,
                equipment,
            )
            .map_err(ManualConstituentSeparationResolutionError::Equipment)?;
            let duration = assisted.duration();
            let resolution = inputs
                .resolve_with_equipment_routed(
                    duration,
                    output_streams,
                    assisted.equipment_use(),
                    assisted.condition_after(),
                )
                .map_err(ManualConstituentSeparationResolutionError::Resolution)?;
            (resolution, assisted.processing_rate())
        }
    };
    Ok(ResolvedManualConstituentSeparation {
        resolution,
        processing_rate,
        target_mass: outputs.target_mass,
        residue_mass: outputs.residue_mass,
    })
}

/// Resolves hand sorting from an actor-visible material cohort and mass.
/// Exact lot slices stay private to the inventory stack owner.
pub fn resolve_manual_constituent_separation_from_stack(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: Option<EquipmentId>,
) -> Result<ResolvedManualConstituentSeparation, ManualConstituentSeparationResolutionError> {
    // A dead actor's prior stack is not permission to inspect current world
    // custody or inventory revisions. Pure process resolution remains separate.
    validate_optional_player_action(state)
        .map_err(|_| ManualConstituentSeparationResolutionError::PlayerDead)?;
    validate_player_stockpile_access(state, stack.stockpile())
        .map_err(ManualConstituentSeparationResolutionError::StockpileAccess)?;
    if let Some(id) = equipment {
        validate_player_equipment_access(state, id)
            .map_err(ManualConstituentSeparationResolutionError::EquipmentAccess)?;
    }
    let selections = stack
        .selections_for_mass(state, stack.stockpile(), mass)
        .map_err(ManualConstituentSeparationResolutionError::Stack)?;
    let request = ManualConstituentSeparationRequest::new(process, stack.stockpile(), &selections);
    resolve_manual_constituent_separation_process(
        registries,
        state,
        equipment.map_or(request, |id| request.with_equipment(id)),
    )
}

/// Failure while reserving a resolved manual separation job and exclusive player labor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartManualConstituentSeparationError {
    PlayerDead,
    StockpileAccess(PlayerStockpileAccessError),
    EquipmentAccess(PlayerEquipmentAccessError),
    Process(StartProcessError),
    Work(PlayerWorkStartError),
}

impl Display for StartManualConstituentSeparationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerDead => formatter.write_str("dead player cannot start manual separation"),
            Self::StockpileAccess(error) => {
                write!(
                    formatter,
                    "manual separation stockpile access failed: {error}"
                )
            }
            Self::EquipmentAccess(error) => {
                write!(
                    formatter,
                    "manual separation equipment access failed: {error}"
                )
            }
            Self::Process(error) => write!(formatter, "manual separation start failed: {error}"),
            Self::Work(error) => {
                write!(formatter, "manual separation labor is unavailable: {error}")
            }
        }
    }
}

impl Error for StartManualConstituentSeparationError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::PlayerDead => None,
            Self::StockpileAccess(error) => Some(error),
            Self::EquipmentAccess(error) => Some(error),
            Self::Process(error) => Some(error),
            Self::Work(error) => Some(error),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManualConstituentSeparationCommitError {
    StaleLogisticsRevision { expected: u64, actual: u64 },
    Process(StartProcessCommitError),
    Work(PlayerWorkCommitError),
}

impl Display for ManualConstituentSeparationCommitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleLogisticsRevision { expected, actual } => write!(
                formatter,
                "manual separation expected logistics revision {expected} but current revision is {actual}"
            ),
            Self::Process(error) => write!(formatter, "manual separation commit failed: {error}"),
            Self::Work(error) => {
                write!(formatter, "manual separation labor commit failed: {error}")
            }
        }
    }
}

impl Error for ManualConstituentSeparationCommitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::StaleLogisticsRevision { .. } => None,
            Self::Process(error) => Some(error),
            Self::Work(error) => Some(error),
        }
    }
}

/// Consumed proof that routed output capacity and player labor were available together.
#[must_use]
pub struct ValidatedManualConstituentSeparationStart {
    process: ValidatedStartProcess,
    work: ValidatedPlayerWorkStart,
    expected_logistics_revision: u64,
}

impl ValidatedManualConstituentSeparationStart {
    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<ProductionJobId, ManualConstituentSeparationCommitError> {
        let actual_logistics_revision = state.logistics().revision();
        if actual_logistics_revision != self.expected_logistics_revision {
            return Err(
                ManualConstituentSeparationCommitError::StaleLogisticsRevision {
                    expected: self.expected_logistics_revision,
                    actual: actual_logistics_revision,
                },
            );
        }
        self.work
            .precheck(state)
            .map_err(ManualConstituentSeparationCommitError::Work)?;
        let job = self
            .process
            .commit(state)
            .map_err(ManualConstituentSeparationCommitError::Process)?;
        self.work.apply(state);
        Ok(job)
    }
}

/// Admits one already-resolved hand-sorting operation with explicit target and residue routes.
pub fn validate_start_manual_constituent_separation(
    registries: &Registries,
    state: &AppState,
    resolved: &ResolvedManualConstituentSeparation,
    source: StockpileId,
    target_destination: StockpileId,
    residue_destination: StockpileId,
) -> Result<ValidatedManualConstituentSeparationStart, StartManualConstituentSeparationError> {
    // A retained resolution from a prior living actor does not authorize
    // checking either output route after player death.
    validate_optional_player_action(state)
        .map_err(|_| StartManualConstituentSeparationError::PlayerDead)?;
    let process_id = resolved.process_resolution().process();
    let definition = registries
        .ore_processing()
        .get_manual_constituent_separation(process_id)
        .ok_or(StartManualConstituentSeparationError::Process(
            StartProcessError::UnknownProcess {
                process: process_id,
            },
        ))?;
    validate_player_stockpile_access(state, source)
        .map_err(StartManualConstituentSeparationError::StockpileAccess)?;
    validate_player_stockpile_access(state, target_destination)
        .map_err(StartManualConstituentSeparationError::StockpileAccess)?;
    validate_player_stockpile_access(state, residue_destination)
        .map_err(StartManualConstituentSeparationError::StockpileAccess)?;
    if let Some(provider) = resolved.process_resolution().equipment_input() {
        validate_player_equipment_access(state, provider.equipment())
            .map_err(StartManualConstituentSeparationError::EquipmentAccess)?;
    }
    let routes = [
        ProcessOutputRoute::new(
            ManualConstituentSeparationProcessDefinition::TARGET_STREAM,
            target_destination,
        ),
        ProcessOutputRoute::new(
            ManualConstituentSeparationProcessDefinition::RESIDUE_STREAM,
            residue_destination,
        ),
    ];
    let process = validate_start_manual_process_routed(
        registries,
        state,
        resolved.process_resolution(),
        source,
        &routes,
    )
    .map_err(StartManualConstituentSeparationError::Process)?;
    let work = validate_player_work_start(
        registries,
        state,
        PlayerWork::ManualProduction {
            job: process.job_id(),
        },
        resolved.duration(),
        definition.exertion(),
    )
    .map_err(StartManualConstituentSeparationError::Work)?;
    Ok(ValidatedManualConstituentSeparationStart {
        process,
        work,
        expected_logistics_revision: state.logistics().revision(),
    })
}
