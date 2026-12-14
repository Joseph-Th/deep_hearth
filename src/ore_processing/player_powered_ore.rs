//! Actor-visible powered ore worksite choices over exact local custody.
//!
//! No resource is invented: each executable option uses real material lots,
//! authored equipment, finite charged energy, and an explicit output owner.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::{Energy, Mass};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::energy::{EnergyStoreId, EnergySupplyError};
use crate::equipment::EquipmentId;
use crate::inventory::{
    MaterialLotSelection, MaterialStackProjection, MaterialStackProjectionError, StockpileId,
};
use crate::logistics::{PlayerInventoryProjectionError, project_player_inventory};
use crate::material::{CommodityKey, FormId};
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::production::{
    OrderAdmission, ProcessId, ProcessOutputRoute, ProcessOutputStreamId, ProcessResolution,
    StartPlayerProcessError, StartProcessError, ValidatedStartProcess,
};
use crate::registry::Registries;

use super::{
    ComminutionRequest, ComminutionResolutionError, ConstituentSeparationProcessDefinition,
    ConstituentSeparationRequest, ConstituentSeparationResolutionError, PoweredOreMassEnvelope,
    ResolvedComminution, ResolvedConstituentSeparation, ResolvedScreening,
    ScreeningProcessDefinition, ScreeningRequest, ScreeningResolutionError,
    assess_powered_ore_mass_envelope, resolve_comminution_process,
    resolve_constituent_separation_process, resolve_representable_screening_mass,
    resolve_screening_process,
};

/// A currently possible local feed, equipment, power store, and output route.
/// Retains the private lot slices and inventory revision so starting a stale
/// choice never substitutes ore of the same visible name.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerPoweredOreOption {
    stack: MaterialStackProjection,
    process: ProcessId,
    equipment: EquipmentId,
    store: EnergyStoreId,
    destination: StockpileId,
    maximum_mass: Mass,
    duration: TickSpan,
    required_energy: Energy,
    deferred_until_boundary: bool,
}

impl PlayerPoweredOreOption {
    pub const fn source(&self) -> StockpileId {
        self.stack.stockpile()
    }
    /// The exact actor-visible feed cohort, without exposing private lot selections.
    pub const fn feed_stack(&self) -> &MaterialStackProjection {
        &self.stack
    }
    pub const fn feed(&self) -> CommodityKey {
        self.stack.commodity()
    }
    pub const fn process(&self) -> ProcessId {
        self.process
    }
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }
    pub const fn energy_store(&self) -> EnergyStoreId {
        self.store
    }
    pub const fn destination(&self) -> StockpileId {
        self.destination
    }
    pub const fn maximum_mass(&self) -> Mass {
        self.maximum_mass
    }
    pub const fn duration_for_maximum(&self) -> TickSpan {
        self.duration
    }
    pub const fn required_energy_for_maximum(&self) -> Energy {
        self.required_energy
    }
    /// This is a read-only next-boundary preview, not an admitted job.
    /// The caller must revalidate when the control clock reaches its slow boundary.
    pub const fn deferred_until_boundary(&self) -> bool {
        self.deferred_until_boundary
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlayerPoweredOreOptionError {
    ZeroMass,
    SecondaryOutputNotAvailable,
    AboveCurrentMaximum { requested: Mass, maximum: Mass },
    Stack(MaterialStackProjectionError),
    Comminution(ComminutionResolutionError),
    Separation(ConstituentSeparationResolutionError),
    Screening(ScreeningResolutionError),
    Start(StartPlayerProcessError),
}

impl Display for PlayerPoweredOreOptionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "player powered ore option unavailable: {self:?}")
    }
}

impl Error for PlayerPoweredOreOptionError {}

/// Select a mechanical preparation operation without combining unrelated menu rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerPoweredOreOperation {
    Comminution,
    Separation,
    Screening,
}

/// A resolved input and provider for which the exact ore resolver reports
/// insufficient stored energy. This is not an executable choice: output
/// custody and full start admission must still be checked after charging.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerPoweredOreChargeNeed {
    pub feed_stack: MaterialStackProjection,
    pub process: ProcessId,
    pub equipment: EquipmentId,
    pub store: EnergyStoreId,
    pub mass: Mass,
    pub available_energy: Energy,
    pub required_energy: Energy,
}

/// Read-only worksite catalog. Only `options` are numbered execution choices.
pub struct PlayerPoweredOreCatalog {
    pub options: Vec<PlayerPoweredOreOption>,
    pub charge_needs: Vec<PlayerPoweredOreChargeNeed>,
}

enum ResolvedPoweredOreBatch {
    Comminution(ResolvedComminution),
    Separation(ResolvedConstituentSeparation),
    Screening(ResolvedScreening),
}

impl ResolvedPoweredOreBatch {
    fn resolution(&self) -> &ProcessResolution {
        match self {
            Self::Comminution(batch) => batch.process_resolution(),
            Self::Separation(batch) => batch.process_resolution(),
            Self::Screening(batch) => batch.process_resolution(),
        }
    }

    fn energy(&self) -> Energy {
        match self {
            Self::Comminution(batch) => batch.required_energy(),
            Self::Separation(batch) => batch.required_energy(),
            Self::Screening(batch) => batch.required_energy(),
        }
    }

    fn secondary_stream(&self) -> Option<ProcessOutputStreamId> {
        match self {
            Self::Comminution(_) => None,
            Self::Separation(_) => Some(ConstituentSeparationProcessDefinition::RESIDUE_STREAM),
            Self::Screening(_) => Some(ScreeningProcessDefinition::OVERSIZE_STREAM),
        }
    }

    fn validate_start(
        &self,
        registries: &Registries,
        state: &AppState,
        source: StockpileId,
        destination: StockpileId,
        secondary: Option<StockpileId>,
    ) -> Result<ValidatedStartProcess, StartPlayerProcessError> {
        self.validate_start_with_admission(
            registries,
            state,
            source,
            destination,
            secondary,
            OrderAdmission::Player,
        )
    }

    fn validate_start_with_admission(
        &self,
        registries: &Registries,
        state: &AppState,
        source: StockpileId,
        destination: StockpileId,
        secondary: Option<StockpileId>,
        admission: OrderAdmission,
    ) -> Result<ValidatedStartProcess, StartPlayerProcessError> {
        let resolution = self.resolution();
        let routes = resolution
            .output_streams()
            .iter()
            .map(|stream| {
                let target = if Some(stream.id()) == self.secondary_stream() {
                    secondary.unwrap_or(destination)
                } else {
                    destination
                };
                ProcessOutputRoute::new(stream.id(), target)
            })
            .collect::<Vec<_>>();
        admission.start_routed(registries, state, resolution, source, &routes)
    }
}

fn resolve_batch(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    source: StockpileId,
    selections: &[MaterialLotSelection],
    machine: EquipmentId,
    store: EnergyStoreId,
) -> Result<ResolvedPoweredOreBatch, PlayerPoweredOreOptionError> {
    if registries
        .ore_processing()
        .get_constituent_separation(process)
        .is_some()
    {
        resolve_constituent_separation_process(
            registries,
            state,
            ConstituentSeparationRequest::new(process, source, selections, machine, store),
        )
        .map(ResolvedPoweredOreBatch::Separation)
        .map_err(PlayerPoweredOreOptionError::Separation)
    } else if registries.ore_processing().get_screening(process).is_some() {
        resolve_screening_process(
            registries,
            state,
            ScreeningRequest::new(process, source, selections, machine, store),
        )
        .map(ResolvedPoweredOreBatch::Screening)
        .map_err(PlayerPoweredOreOptionError::Screening)
    } else {
        resolve_comminution_process(
            registries,
            state,
            ComminutionRequest::new(process, source, selections, machine, store),
        )
        .map(ResolvedPoweredOreBatch::Comminution)
        .map_err(PlayerPoweredOreOptionError::Comminution)
    }
}

/// Exact-local powered ore choices at any 20 Hz control time.
/// At a slow boundary the canonical start validates the full route. Between
/// boundaries, projections are explicitly deferred: they have validated feed,
/// equipment, finite charge and visible output headroom, but other start-time
/// prerequisites remain conditional until the next slow boundary. A preview
/// never grants permission to start early or reserve capacity.
pub fn player_local_powered_ore_options(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
) -> Result<Vec<PlayerPoweredOreOption>, PlayerInventoryProjectionError> {
    Ok(project_local_catalog(registries, state, operation, false)?.options)
}

/// Include charge-limited candidates without changing ready row numbering.
pub fn player_local_powered_ore_catalog(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
) -> Result<PlayerPoweredOreCatalog, PlayerInventoryProjectionError> {
    project_local_catalog(registries, state, operation, true)
}

fn project_local_catalog(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
    include_charge_needs: bool,
) -> Result<PlayerPoweredOreCatalog, PlayerInventoryProjectionError> {
    let inventory = project_player_inventory(registries, state)?;
    let stores = state
        .available_local_energy_stores()
        .map(|record| record.id())
        .collect::<Vec<_>>();
    let equipment = inventory
        .equipment()
        .iter()
        .map(|record| record.equipment())
        .chain(
            inventory
                .local_equipment()
                .iter()
                .map(|record| record.equipment()),
        )
        .collect::<Vec<_>>();
    let sources = std::iter::once(inventory.carried()).chain(inventory.local_containers());
    let destinations = std::iter::once(inventory.carried().stockpile())
        .chain(
            inventory
                .local_containers()
                .iter()
                .map(|record| record.stockpile()),
        )
        .collect::<Vec<_>>();
    let mut catalog = PlayerPoweredOreCatalog {
        options: Vec::new(),
        charge_needs: Vec::new(),
    };
    // Capability, condition, and energy envelopes do not depend on feed lots or
    // output destinations. A worksite may hold many separate grade/temperature
    // stacks of one ore form: assess its physical providers once per input form
    // during this read-only menu request, not once for every stack.
    let mut capacities_by_form = BTreeMap::<FormId, Vec<AvailablePoweredOreCapacity>>::new();
    for source in sources {
        for stack in source.stacks() {
            let capacities = capacities_by_form
                .entry(stack.commodity().form())
                .or_insert_with(|| {
                    available_capacities_for_form(
                        registries,
                        state,
                        operation,
                        stack.commodity().form(),
                        &equipment,
                        &stores,
                    )
                });
            for &capacity in capacities.iter() {
                if include_charge_needs
                    && let Some(need) = charge_need_for_stack(registries, state, stack, capacity)
                {
                    catalog.charge_needs.push(need);
                }
                for &destination in &destinations {
                    if let Some(option) =
                        ready_option_for_route(registries, state, stack, capacity, destination)
                    {
                        catalog.options.push(option);
                    }
                }
            }
        }
    }
    Ok(catalog)
}

/// Shared process, machine, and power limit for every stack of an input form.
/// Destination capacity and exact feed selection are still checked separately.
#[derive(Clone, Copy)]
struct AvailablePoweredOreCapacity {
    process: ProcessId,
    machine: EquipmentId,
    store: EnergyStoreId,
    envelope: PoweredOreMassEnvelope,
}

fn bounded_feed_mass(
    registries: &Registries,
    stack: &MaterialStackProjection,
    process: ProcessId,
    limit: Mass,
) -> Option<Mass> {
    let mass = stack.mass().min(limit);
    let mass = match registries.ore_processing().get_screening(process) {
        Some(definition) => resolve_representable_screening_mass(
            definition,
            stack.particle_size_distribution()?,
            mass,
        )
        .ok()?,
        None => mass,
    };
    (!mass.is_zero()).then_some(mass)
}

fn charge_need_for_stack(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    capacity: AvailablePoweredOreCapacity,
) -> Option<PlayerPoweredOreChargeNeed> {
    let AvailablePoweredOreCapacity {
        process,
        machine,
        store,
        envelope,
    } = capacity;
    let mass = bounded_feed_mass(
        registries,
        stack,
        process,
        envelope.maximum_mass_with_replenished_energy(),
    )?;
    if mass <= envelope.maximum_mass() {
        return None;
    }
    let selections = stack
        .selections_for_mass(state, stack.stockpile(), mass)
        .ok()?;
    let error = resolve_batch(
        registries,
        state,
        process,
        stack.stockpile(),
        &selections,
        machine,
        store,
    )
    .err()?;
    let (available_energy, required_energy) = match error {
        PlayerPoweredOreOptionError::Comminution(ComminutionResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        ))
        | PlayerPoweredOreOptionError::Separation(ConstituentSeparationResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        ))
        | PlayerPoweredOreOptionError::Screening(ScreeningResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        )) => (available, requested),
        _ => return None,
    };
    Some(PlayerPoweredOreChargeNeed {
        feed_stack: stack.clone(),
        process,
        equipment: machine,
        store,
        mass,
        available_energy,
        required_energy,
    })
}

/// Each combination is checked by canonical process admission rather than by
/// guessing whether a container can accept a future product lot.
fn ready_option_for_route(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    capacity: AvailablePoweredOreCapacity,
    destination: StockpileId,
) -> Option<PlayerPoweredOreOption> {
    let AvailablePoweredOreCapacity {
        process,
        machine,
        store,
        envelope,
    } = capacity;
    let stockpile = state.inventory().get_stockpile(destination)?;
    let headroom = if destination == stack.stockpile() {
        stockpile.available_capacity().checked_add(stack.mass())?
    } else {
        stockpile.available_capacity()
    };
    let mass = bounded_feed_mass(
        registries,
        stack,
        process,
        envelope.maximum_mass().min(headroom),
    )?;
    let selections = stack
        .selections_for_mass(state, stack.stockpile(), mass)
        .ok()?;
    let resolved = resolve_batch(
        registries,
        state,
        process,
        stack.stockpile(),
        &selections,
        machine,
        store,
    )
    .ok()?;
    let deferred_until_boundary =
        match resolved.validate_start(registries, state, stack.stockpile(), destination, None) {
            Ok(_) => false,
            Err(StartPlayerProcessError::Process(StartProcessError::SimulationBoundary(_))) => true,
            Err(_) => return None,
        };
    Some(PlayerPoweredOreOption {
        stack: stack.clone(),
        process,
        equipment: machine,
        store,
        destination,
        maximum_mass: mass,
        duration: resolved.resolution().duration(),
        required_energy: resolved.energy(),
        deferred_until_boundary,
    })
}

fn available_capacities_for_form(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
    form: FormId,
    equipment: &[EquipmentId],
    stores: &[EnergyStoreId],
) -> Vec<AvailablePoweredOreCapacity> {
    let ore = registries.ore_processing();
    let processes = match operation {
        PlayerPoweredOreOperation::Comminution => ore
            .comminution_definitions()
            .filter(|definition| definition.input_form() == form)
            .map(|definition| definition.process())
            .collect::<Vec<_>>(),
        PlayerPoweredOreOperation::Screening => ore
            .screening_definitions()
            .filter(|definition| definition.input_form() == form)
            .map(|definition| definition.process())
            .collect::<Vec<_>>(),
        PlayerPoweredOreOperation::Separation => ore
            .constituent_separation_definitions()
            .filter(|definition| definition.input_form() == form)
            .map(|definition| definition.process())
            .collect::<Vec<_>>(),
    };
    let mut capacities = Vec::new();
    for process in processes {
        for &machine in equipment {
            for &store in stores {
                let Some(envelope) =
                    assess_powered_ore_mass_envelope(registries, state, process, machine, store)
                        .ok()
                else {
                    continue;
                };
                let capacity = AvailablePoweredOreCapacity {
                    process,
                    machine,
                    store,
                    envelope,
                };
                if !envelope.maximum_mass_with_replenished_energy().is_zero() {
                    capacities.push(capacity);
                }
            }
        }
    }
    capacities
}

/// Resolves the chosen ore quantity anew and returns the ordinary, revision-
/// bound production start. The caller never manipulates inventory lot IDs.
pub fn validate_start_player_powered_ore_option(
    registries: &Registries,
    state: &AppState,
    option: &PlayerPoweredOreOption,
    mass: Mass,
) -> Result<ValidatedStartProcess, PlayerPoweredOreOptionError> {
    validate_start_player_powered_ore_option_routed(registries, state, option, mass, None)
}

/// Route the secondary physical stream (separation residue or screen oversize)
/// independently while retaining the selected feed, machine, power and primary
/// destination. The original row's combined-destination maximum is a conservative
/// limit; all actual stream destinations must pass canonical admission again.
pub fn validate_start_player_powered_ore_option_routed(
    registries: &Registries,
    state: &AppState,
    option: &PlayerPoweredOreOption,
    mass: Mass,
    secondary: Option<StockpileId>,
) -> Result<ValidatedStartProcess, PlayerPoweredOreOptionError> {
    validate_powered_ore_actor(state)?;
    if mass.is_zero() {
        return Err(PlayerPoweredOreOptionError::ZeroMass);
    }
    if mass > option.maximum_mass {
        return Err(PlayerPoweredOreOptionError::AboveCurrentMaximum {
            requested: mass,
            maximum: option.maximum_mass,
        });
    }
    validate_exact_powered_ore_batch(
        registries,
        state,
        &option.stack,
        mass,
        ExactPoweredOreRoute {
            process: option.process,
            equipment: option.equipment,
            store: option.store,
            destination: option.destination,
            secondary,
        },
    )
}

fn validate_powered_ore_actor(state: &AppState) -> Result<(), PlayerPoweredOreOptionError> {
    // Recheck the living actor before revealing quantity or lot revision errors.
    validate_player_action(state)
        .map_err(|error| {
            PlayerPoweredOreOptionError::Start(match error {
                PlayerActionValidationError::PlayerNotAdmitted => {
                    StartPlayerProcessError::PlayerNotAdmitted
                }
                PlayerActionValidationError::PlayerDead => StartPlayerProcessError::PlayerDead,
            })
        })
        .map(|_| ())
}

#[derive(Clone, Copy)]
pub(crate) struct ExactPoweredOreRoute {
    pub process: ProcessId,
    pub equipment: EquipmentId,
    pub store: EnergyStoreId,
    pub destination: StockpileId,
    pub secondary: Option<StockpileId>,
}

/// Resolve a fresh exact-stack batch through the same physical resolver and
/// routed start as a menu option. Durable orders have already bound the
/// originally selected row's conservative mass limit; future admissions
/// revalidate actual split destinations rather than rediscover a row.
pub(crate) fn validate_exact_powered_ore_batch(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    mass: Mass,
    route: ExactPoweredOreRoute,
) -> Result<ValidatedStartProcess, PlayerPoweredOreOptionError> {
    validate_exact_order_ore_batch(
        registries,
        state,
        stack,
        mass,
        route,
        OrderAdmission::Player,
    )
}

pub(crate) fn validate_exact_order_ore_batch(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    mass: Mass,
    route: ExactPoweredOreRoute,
    admission: OrderAdmission,
) -> Result<ValidatedStartProcess, PlayerPoweredOreOptionError> {
    validate_powered_ore_actor(state)?;
    if mass.is_zero() {
        return Err(PlayerPoweredOreOptionError::ZeroMass);
    }
    let source = stack.stockpile();
    let selections = stack
        .selections_for_mass(state, source, mass)
        .map_err(PlayerPoweredOreOptionError::Stack)?;
    let resolved = resolve_batch(
        registries,
        state,
        route.process,
        source,
        &selections,
        route.equipment,
        route.store,
    )?;
    if route.secondary.is_some() && resolved.secondary_stream().is_none() {
        return Err(PlayerPoweredOreOptionError::SecondaryOutputNotAvailable);
    }
    resolved
        .validate_start_with_admission(
            registries,
            state,
            source,
            route.destination,
            route.secondary,
            admission,
        )
        .map_err(PlayerPoweredOreOptionError::Start)
}

#[cfg(test)]
#[path = "player_powered_ore_tests.rs"]
mod tests;
