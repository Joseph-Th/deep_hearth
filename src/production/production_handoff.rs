//! Receipt-bound stationary production follow-ups. Intent owns no physical resources.

use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialLotProfile, RetainedMaterialStack, StockpileId};
use crate::material::MaterialLotSpec;
use crate::material::MaterialPhase;
use crate::registry::Registries;

#[path = "handoff_recipe.rs"]
mod recipe;
use recipe::HandoffRecipe;
#[path = "recurring_handoff.rs"]
pub(super) mod recurring;

use super::local_order::{historical_route_is_valid, local_stationary_route};
use super::{
    LocalOrderError, OrderAdmission, ProcessCompletion, ProcessId, ProcessOutputStreamId,
    ProductionJobId, ProductionState, ProductionValidationError, ValidatedStartProcess,
};

const MAX_HANDOFFS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductionHandoffRequest {
    pub parent: ProductionJobId,
    pub stream: ProcessOutputStreamId,
    pub process: ProcessId,
    pub equipment: EquipmentId,
    pub energy: EnergyStoreId,
    pub destination: StockpileId,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub secondary: Option<StockpileId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Stage {
    Armed,
    Ready(RetainedMaterialStack),
    ChangedLanding,
    Running(ProductionJobId),
    Complete(ProductionJobId),
    Recurring {
        order: ProductionJobId,
        phase: RecurringPhase,
    },
}

// Nonrecursive extension of the original one-shot save representation.
// Old handoffs retain their exact serialized shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum RecurringPhase {
    Armed,
    Ready(RetainedMaterialStack),
    ChangedLanding,
    Running(ProductionJobId),
    Complete(ProductionJobId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductionHandoffStatus {
    Armed,
    AwaitingResume,
    ChangedLanding,
    Running(ProductionJobId),
    Complete(ProductionJobId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductionHandoff {
    request: ProductionHandoffRequest,
    source: StockpileId,
    output: MaterialLotSpec,
    stage: Stage,
}

impl ProductionHandoff {
    pub const fn request(&self) -> ProductionHandoffRequest {
        self.request
    }
    pub const fn source(&self) -> StockpileId {
        self.source
    }
    pub const fn output(&self) -> &MaterialLotSpec {
        &self.output
    }
    pub fn status(&self) -> ProductionHandoffStatus {
        use ProductionHandoffStatus as S;
        match self.stage {
            Stage::Armed
            | Stage::Recurring {
                phase: RecurringPhase::Armed,
                ..
            } => S::Armed,
            Stage::Ready(_)
            | Stage::Recurring {
                phase: RecurringPhase::Ready(_),
                ..
            } => S::AwaitingResume,
            Stage::ChangedLanding
            | Stage::Recurring {
                phase: RecurringPhase::ChangedLanding,
                ..
            } => S::ChangedLanding,
            Stage::Running(job)
            | Stage::Recurring {
                phase: RecurringPhase::Running(job),
                ..
            } => S::Running(job),
            Stage::Complete(job)
            | Stage::Recurring {
                phase: RecurringPhase::Complete(job),
                ..
            } => S::Complete(job),
        }
    }

    /// Stable upstream order ID, distinct from the current parcel's parent ID.
    pub const fn recurring_order(&self) -> Option<ProductionJobId> {
        match self.stage {
            Stage::Recurring { order, .. } => Some(order),
            _ => None,
        }
    }

    fn feed(&self) -> Option<&RetainedMaterialStack> {
        match &self.stage {
            Stage::Ready(feed)
            | Stage::Recurring {
                phase: RecurringPhase::Ready(feed),
                ..
            } => Some(feed),
            _ => None,
        }
    }

    fn settle_phase(&mut self, phase: RecurringPhase) {
        self.stage = if let Some(order) = self.recurring_order() {
            Stage::Recurring { order, phase }
        } else {
            phase.into_once()
        };
    }

    pub(super) fn detach_order(&mut self) {
        if let Stage::Recurring { phase, .. } = &self.stage {
            self.stage = phase.clone().into_once();
        }
    }
}

impl RecurringPhase {
    fn into_once(self) -> Stage {
        match self {
            Self::Armed => Stage::Armed,
            Self::Ready(feed) => Stage::Ready(feed),
            Self::ChangedLanding => Stage::ChangedLanding,
            Self::Running(job) => Stage::Running(job),
            Self::Complete(job) => Stage::Complete(job),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProductionHandoffError {
    UnknownParent,
    RecurringOrderRequired,
    UnsupportedStream,
    UnsupportedRecipe,
    LocalRouteRequired,
    StationaryRouteUnavailable,
    IncompatibleProvider,
    BatchExceedsNominalCapacity {
        selected: crate::core::quantity::Mass,
        maximum: crate::core::quantity::Mass,
    },
    AlreadyAssigned,
    Limit,
    NoHandoff,
    NotReady,
    ChangedLanding,
    Admission(LocalOrderError),
}

impl Display for ProductionHandoffError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownParent => f.write_str("select an admitted production job"),
            Self::RecurringOrderRequired => f.write_str("select an active unfinished multi-batch ore, thermal or reaction order without a recurring handoff"),
            Self::UnsupportedStream => f.write_str("handoff requires one exact output parcel in the selected stream"),
            Self::UnsupportedRecipe => f.write_str("select an authored thermal or powered ore recipe matching the output and stream routing"),
            Self::LocalRouteRequired => f.write_str("handoff requires a living local player and stationary source, station, energy and destination"),
            Self::StationaryRouteUnavailable => f.write_str("retained stationary route unavailable: check fixed footing, machine, store, destinations and player vitality"),
            Self::IncompatibleProvider => f.write_str("incompatible nominal station, energy store or destination phase"),
            Self::BatchExceedsNominalCapacity { selected, maximum } => write!(f, "handoff parcel {} mg exceeds nominal downstream station capacity {} mg; upgrade the station or choose a smaller upstream batch", selected.milligrams(), maximum.milligrams()),
            Self::AlreadyAssigned => f.write_str("a handoff already exists for this parent job"),
            Self::Limit => f.write_str("sixteen retained handoffs; clear one before assigning another"),
            Self::NoHandoff => f.write_str("no handoff with that parent job ID"),
            Self::NotReady => f.write_str("handoff is not awaiting admission"),
            Self::ChangedLanding => f.write_str("landed parcel merged or changed; cancel and select actual feed manually"),
            Self::Admission(error) => Display::fmt(error, f),
        }
    }
}

impl std::error::Error for ProductionHandoffError {}

impl ProductionState {
    pub fn production_handoffs(&self) -> impl Iterator<Item = &ProductionHandoff> {
        self.local_orders.handoffs.iter()
    }

    pub fn production_handoff(&self, parent: ProductionJobId) -> Option<&ProductionHandoff> {
        self.production_handoffs()
            .find(|entry| entry.request.parent == parent)
    }
}

/// Read-only authorization of intent, not future admission. The actual batch
/// is resolved only after the selected parcel physically lands.
pub fn validate_assign_production_handoff(
    registries: &Registries,
    state: &AppState,
    request: ProductionHandoffRequest,
) -> Result<ProductionHandoff, ProductionHandoffError> {
    use ProductionHandoffError as E;
    if state
        .production()
        .production_handoff(request.parent)
        .is_some()
    {
        return Err(E::AlreadyAssigned);
    }
    if state.production().production_handoffs().count() >= MAX_HANDOFFS {
        return Err(E::Limit);
    }
    let parent = state
        .production()
        .get_job(request.parent)
        .ok_or(E::UnknownParent)?;
    let stream = parent
        .get_output_stream(request.stream)
        .ok_or(E::UnsupportedStream)?;
    let [spec] = stream.outputs() else {
        return Err(E::UnsupportedStream);
    };
    let recipe = HandoffRecipe::matching(registries, request.process, spec)
        .filter(|recipe| recipe.accepts_secondary(request.secondary))
        .ok_or(E::UnsupportedRecipe)?;
    let source = stream.destination();
    if crate::player::validate_player_action(state).is_err()
        || !local_stationary_route(
            state,
            [
                source,
                request.destination,
                request.secondary.unwrap_or(request.destination),
            ],
        )
        || state.logistics().is_equipment_carried(request.equipment)
        || crate::logistics::validate_player_equipment_access(state, request.equipment).is_err()
        || crate::logistics::validate_player_energy_store_access(state, request.energy).is_err()
    {
        return Err(E::LocalRouteRequired);
    }
    let topology = registries
        .process_topology(request.process)
        .ok_or(E::UnsupportedRecipe)?;
    let equipment = state
        .equipment()
        .get_equipment(request.equipment)
        .ok_or(E::IncompatibleProvider)?;
    let store = state
        .energy()
        .get_store(request.energy)
        .ok_or(E::IncompatibleProvider)?;
    if !topology
        .nominal_providers()
        .contains(&equipment.definition())
        || !topology
            .compatible_energy_stores()
            .contains(&store.definition())
        || !state
            .inventory()
            .get_stockpile(request.destination)
            .is_some_and(|pile| pile.storage_profile().can_store_phase(recipe.output_phase))
        || request.secondary.is_some_and(|id| {
            !state
                .inventory()
                .get_stockpile(id)
                .is_some_and(|pile| pile.storage_profile().can_store_phase(MaterialPhase::Solid))
        })
    {
        return Err(E::IncompatibleProvider);
    }
    let maximum = recipe
        .nominal_batch_capacity(registries, equipment.definition())
        .ok_or(E::IncompatibleProvider)?;
    if spec.mass() > maximum {
        return Err(E::BatchExceedsNominalCapacity {
            selected: spec.mass(),
            maximum,
        });
    }
    Ok(ProductionHandoff {
        request,
        source,
        output: spec.clone(),
        stage: Stage::Armed,
    })
}

/// Local planned routes, not a guarantee of future charge or capacity.
pub fn production_handoff_candidates(
    registries: &Registries,
    state: &AppState,
) -> Vec<ProductionHandoff> {
    let mut routes = Vec::new();
    if state.production().production_handoffs().count() >= MAX_HANDOFFS {
        return routes;
    }
    for projection in super::project_player_local_production_jobs(state) {
        if state
            .production()
            .production_handoff(projection.job)
            .is_some()
        {
            continue;
        }
        let job = state
            .production()
            .get_job(projection.job)
            .expect("projected job");
        for stream in job.output_streams() {
            let [spec] = stream.outputs() else {
                continue;
            };
            if !local_stationary_route(state, [stream.destination()]) {
                continue;
            }
            for recipe in HandoffRecipe::matching_recipes(registries, spec) {
                append_candidate_routes(
                    registries,
                    state,
                    projection.job,
                    stream.id(),
                    &recipe,
                    &mut routes,
                );
            }
        }
    }
    routes
}

fn append_candidate_routes(
    registries: &Registries,
    state: &AppState,
    parent: ProductionJobId,
    stream: ProcessOutputStreamId,
    recipe: &HandoffRecipe,
    routes: &mut Vec<ProductionHandoff>,
) {
    let Some(topology) = registries.process_topology(recipe.process) else {
        return;
    };
    for station in state
        .available_local_equipment()
        .filter(|e| topology.nominal_providers().contains(&e.definition()))
    {
        for store in state.available_local_energy_stores().filter(|e| {
            topology
                .compatible_energy_stores()
                .contains(&e.definition())
        }) {
            for pile in state
                .available_local_ground_stockpiles()
                .filter(|p| p.storage_profile().can_store_phase(recipe.output_phase))
            {
                let request = ProductionHandoffRequest {
                    parent,
                    stream,
                    process: recipe.process,
                    equipment: station.id(),
                    energy: store.id(),
                    destination: pile.id(),
                    secondary: None,
                };
                append_destination_routes(registries, state, request, recipe, routes);
            }
        }
    }
}

fn append_destination_routes(
    registries: &Registries,
    state: &AppState,
    request: ProductionHandoffRequest,
    recipe: &HandoffRecipe,
    routes: &mut Vec<ProductionHandoff>,
) {
    if let Ok(entry) = validate_assign_production_handoff(registries, state, request) {
        routes.push(entry);
    }
    if recipe.secondary_stream.is_some() {
        for pile in state.available_local_ground_stockpiles().filter(|pile| {
            pile.id() != request.destination
                && pile.storage_profile().can_store_phase(MaterialPhase::Solid)
        }) {
            let request = ProductionHandoffRequest {
                secondary: Some(pile.id()),
                ..request
            };
            if let Ok(entry) = validate_assign_production_handoff(registries, state, request) {
                routes.push(entry);
            }
        }
    }
}

pub fn assign_production_handoff(
    registries: &Registries,
    state: &mut AppState,
    request: ProductionHandoffRequest,
) -> Result<(), ProductionHandoffError> {
    let entry = validate_assign_production_handoff(registries, state, request)?;
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let index = entries.partition_point(|e| e.request.parent < request.parent);
    entries.insert(index, entry);
    Ok(())
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    entry: &ProductionHandoff,
    admission: OrderAdmission,
) -> Result<ValidatedStartProcess, ProductionHandoffError> {
    use ProductionHandoffError as E;
    let feed = entry.feed().ok_or_else(|| {
        if entry.status() == ProductionHandoffStatus::ChangedLanding {
            E::ChangedLanding
        } else {
            E::NotReady
        }
    })?;
    let r = entry.request;
    if !admission.is_stationary()
        && (!local_stationary_route(
            state,
            [
                entry.source,
                r.destination,
                r.secondary.unwrap_or(r.destination),
            ],
        ) || state.logistics().is_equipment_carried(r.equipment))
    {
        return Err(E::LocalRouteRequired);
    }
    if !admission.is_stationary() && state.logistics().has_pending_direct_action() {
        return Err(E::Admission(LocalOrderError::PendingInteraction));
    }
    let stack = feed
        .reobserve(registries, state)
        .map_err(|e| E::Admission(LocalOrderError::Stack(e)))?;
    let recipe = HandoffRecipe::matching(registries, r.process, &entry.output)
        .ok_or(E::UnsupportedRecipe)?;
    recipe
        .validate_start(registries, state, r, &stack, entry.output.mass(), admission)
        .map_err(E::Admission)
}

pub fn validate_resume_production_handoff(
    registries: &Registries,
    state: &AppState,
    parent: ProductionJobId,
) -> Result<(), ProductionHandoffError> {
    let entry = state
        .production()
        .production_handoff(parent)
        .ok_or(ProductionHandoffError::NoHandoff)?;
    prepare_resume(registries, state, entry, OrderAdmission::Player).map(|_| ())
}

/// Conditional read-only preview of the next automatic attempt. It does not
/// authorize a remote manual resume or imply that a charge receipt occurred.
pub fn validate_automatic_production_handoff(
    registries: &Registries,
    state: &AppState,
    parent: ProductionJobId,
) -> Result<(), ProductionHandoffError> {
    let entry = state
        .production()
        .production_handoff(parent)
        .ok_or(ProductionHandoffError::NoHandoff)?;
    let admission = automatic_admission(registries, state, entry)?;
    prepare_resume(registries, state, entry, admission).map(|_| ())
}

fn automatic_admission(
    registries: &Registries,
    state: &AppState,
    entry: &ProductionHandoff,
) -> Result<OrderAdmission, ProductionHandoffError> {
    let r = entry.request;
    OrderAdmission::stationary(
        registries,
        state,
        r.process,
        [
            entry.source,
            r.destination,
            r.secondary.unwrap_or(r.destination),
        ],
        r.equipment,
        r.energy,
    )
    .ok_or(ProductionHandoffError::StationaryRouteUnavailable)
}

pub fn resume_production_handoff(
    registries: &Registries,
    state: &mut AppState,
    parent: ProductionJobId,
) -> Result<ProductionJobId, ProductionHandoffError> {
    resume_handoff(registries, state, parent, false)
}

fn resume_handoff(
    registries: &Registries,
    state: &mut AppState,
    parent: ProductionJobId,
    automatic: bool,
) -> Result<ProductionJobId, ProductionHandoffError> {
    let entry = state
        .production()
        .production_handoff(parent)
        .ok_or(ProductionHandoffError::NoHandoff)?;
    let admission = if automatic {
        automatic_admission(registries, state, entry)?
    } else {
        OrderAdmission::Player
    };
    let plan = prepare_resume(registries, state, entry, admission)?;
    let child = plan
        .commit(state)
        .map_err(|e| ProductionHandoffError::Admission(LocalOrderError::Commit(e)))?;
    state
        .production_state_mut()
        .local_orders
        .handoffs
        .iter_mut()
        .find(|e| e.request.parent == parent)
        .expect("retained handoff")
        .settle_phase(RecurringPhase::Running(child));
    Ok(child)
}

pub fn cancel_production_handoff(
    state: &mut AppState,
    parent: ProductionJobId,
) -> Result<(), ProductionHandoffError> {
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let index = entries
        .iter()
        .position(|e| e.request.parent == parent)
        .ok_or(ProductionHandoffError::NoHandoff)?;
    entries.remove(index);
    Ok(())
}

fn capture(
    registries: &Registries,
    state: &AppState,
    entry: &ProductionHandoff,
    receipt: &ProcessCompletion,
) -> Option<RetainedMaterialStack> {
    let landing = receipt.landings().iter().find(|landing| {
        landing.stream() == entry.request.stream && landing.destination() == entry.source
    })?;
    let [parcel] = landing.parcels() else {
        return None;
    };
    if parcel.output() != &entry.output {
        return None;
    }
    RetainedMaterialStack::from_landing(
        registries,
        state,
        entry.source,
        parcel.lot(),
        parcel.output(),
    )
}

/// Observe all landings before admitting any follow-up. Assignment authorizes
/// unattended admission at landing and one retry per actual matching energy
/// ingress or sink dissipation tick. Unrelated completions never retry a waiting handoff.
pub(super) fn continue_handoffs(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
    charged: &[EnergyStoreId],
    dissipated: &[EnergyStoreId],
) -> Vec<(ProductionJobId, ProductionJobId)> {
    // Waiting entries are selected before new landings, so a simultaneous
    // parent completion and charge receipt cannot duplicate an attempt.
    let mut ready: Vec<_> = state
        .production()
        .production_handoffs()
        .filter(|entry| {
            entry.status() == ProductionHandoffStatus::AwaitingResume
                && super::local_order::energy_retry_matches(
                    registries,
                    entry.request.process,
                    entry.request.energy,
                    charged,
                    dissipated,
                )
        })
        .map(|entry| entry.request.parent)
        .collect();
    let updates: Vec<_> = state
        .production()
        .production_handoffs()
        .filter_map(|entry| {
            let stage = match entry.status() {
                ProductionHandoffStatus::Armed => {
                    let receipt = completions
                        .iter()
                        .find(|receipt| receipt.job() == entry.request.parent)?;
                    capture(registries, state, entry, receipt)
                        .map_or(RecurringPhase::ChangedLanding, RecurringPhase::Ready)
                }
                ProductionHandoffStatus::Running(child)
                    if completions.iter().any(|receipt| receipt.job() == child) =>
                {
                    RecurringPhase::Complete(child)
                }
                _ => return None,
            };
            Some((entry.request.parent, stage))
        })
        .collect();
    let mut upstream_ready = Vec::new();
    for (parent, stage) in updates {
        if matches!(stage, RecurringPhase::Ready(_)) {
            ready.push(parent);
        }
        let entry = state
            .production()
            .production_handoff(parent)
            .expect("retained handoff");
        let order = entry.recurring_order();
        let finished = order.is_some_and(|id| recurring::upstream_finished(state.production(), id));
        let child_completed = matches!(stage, RecurringPhase::Complete(_));
        if !finished && let (Some(order), RecurringPhase::Complete(child)) = (order, &stage) {
            upstream_ready.push((*child, order));
        }
        let entry = state
            .production_state_mut()
            .local_orders
            .handoffs
            .iter_mut()
            .find(|e| e.request.parent == parent)
            .expect("retained handoff");
        entry.settle_phase(stage);
        // Keep the stable order association through the final parcel's
        // delivery and any blockers, so a reload can still identify it.
        if finished && child_completed {
            entry.detach_order();
        }
    }
    ready.sort_unstable();
    for parent in ready {
        let _ = resume_handoff(registries, state, parent, true);
    }
    upstream_ready
}

fn valid_child(
    state: &AppState,
    entry: &ProductionHandoff,
    child: ProductionJobId,
    recipe: &HandoffRecipe,
) -> bool {
    let r = entry.request;
    let Some(job) = state.production().get_job(child) else {
        return false;
    };
    let profile = MaterialLotProfile::from_spec(&entry.output);
    job.process() == r.process
        && job.source() == entry.source
        && job.consumed_mass() == entry.output.mass()
        && job
            .consumed_inputs()
            .iter()
            .all(|input| input.profile() == &profile)
        && job.equipment_provider().map(|trace| trace.equipment()) == Some(r.equipment)
        && job
            .consumed_energy()
            .map(|trace| trace.source())
            .or_else(|| job.released_energy().map(|trace| trace.destination()))
            == Some(r.energy)
        && job.output_streams().iter().all(|stream| {
            let destination = if Some(stream.id()) == recipe.secondary_stream {
                r.secondary.unwrap_or(r.destination)
            } else {
                r.destination
            };
            stream.destination() == destination
        })
}

pub(super) fn validate_loaded_handoffs(
    registries: &Registries,
    state: &AppState,
    active: &mut std::collections::BTreeSet<ProductionJobId>,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidProductionHandoff;
    let entries = &state.production().local_orders.handoffs;
    let cursor = state.production().next_job_id();
    if entries.len() > MAX_HANDOFFS
        || entries
            .windows(2)
            .any(|pair| pair[0].request.parent >= pair[1].request.parent)
    {
        return Err(invalid);
    }
    let mut recurring_orders = std::collections::BTreeSet::new();
    for entry in entries {
        if let Some(order) = entry.recurring_order() {
            if !recurring_orders.insert(order)
                || !recurring::valid_link(registries, state, entry, order)
            {
                return Err(invalid);
            }
        }
        let r = entry.request;
        let recipe = HandoffRecipe::matching(registries, r.process, &entry.output)
            .filter(|recipe| recipe.accepts_secondary(r.secondary))
            .ok_or_else(|| invalid.clone())?;
        if r.parent.value() == 0
            || r.parent.value() >= cursor
            || r.stream.value() == 0
            || !historical_route_is_valid(
                state,
                [
                    entry.source,
                    r.destination,
                    r.secondary.unwrap_or(r.destination),
                ],
                r.equipment,
                r.energy,
            )
            || crate::material::validate_material_phase_state(
                registries.materials(),
                entry.output.commodity(),
                entry.output.composition(),
                entry.output.temperature(),
            )
            .is_err()
            || crate::material::validate_material_particle_size_state(
                registries.materials(),
                entry.output.commodity(),
                entry.output.particle_size_distribution(),
            )
            .is_err()
        {
            return Err(invalid);
        }
        let parent = state.production().get_job(r.parent);
        let valid = match entry.status() {
            ProductionHandoffStatus::Armed => parent
                .and_then(|job| job.get_output_stream(r.stream))
                .is_some_and(|stream| {
                    stream.destination() == entry.source
                        && stream.outputs() == std::slice::from_ref(&entry.output)
                }),
            ProductionHandoffStatus::AwaitingResume => {
                let feed = entry.feed().expect("ready phase retains feed");
                parent.is_none()
                    && feed.stockpile() == entry.source
                    && feed.valid_reference(registries, state)
                    && feed.matches_spec(&entry.output)
            }
            ProductionHandoffStatus::ChangedLanding => parent.is_none(),
            ProductionHandoffStatus::Running(child) => {
                parent.is_none()
                    && child > r.parent
                    && child.value() < cursor
                    && active.insert(child)
                    && valid_child(state, entry, child, &recipe)
            }
            ProductionHandoffStatus::Complete(child) => {
                parent.is_none()
                    && child > r.parent
                    && child.value() < cursor
                    && state.production().get_job(child).is_none()
            }
        };
        if !valid {
            return Err(invalid);
        }
    }
    Ok(())
}
