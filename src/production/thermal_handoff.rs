//! Receipt-bound local thermal follow-ups. Intent owns no physical resources.

use serde::{Deserialize, Serialize};
use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialLotProfile, RetainedMaterialStack, StockpileId};
use crate::material::MaterialLotSpec;
use crate::registry::Registries;
use crate::thermal::{player_thermal_recipes, validate_start_player_thermal_batch_from_stack};

use super::local_order::{historical_route_is_valid, local_stationary_route};
use super::{
    LocalOrderError, ProcessCompletion, ProcessId, ProcessOutputStreamId, ProductionJobId,
    ProductionState, ProductionValidationError, ValidatedStartProcess,
};

const MAX_HANDOFFS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalHandoffRequest {
    pub parent: ProductionJobId,
    pub stream: ProcessOutputStreamId,
    pub process: ProcessId,
    pub equipment: EquipmentId,
    pub energy: EnergyStoreId,
    pub destination: StockpileId,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum Stage {
    Armed,
    Ready(RetainedMaterialStack),
    ChangedLanding,
    Running(ProductionJobId),
    Complete(ProductionJobId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalHandoffStatus {
    Armed,
    AwaitingResume,
    ChangedLanding,
    Running(ProductionJobId),
    Complete(ProductionJobId),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThermalHandoff {
    request: ThermalHandoffRequest,
    source: StockpileId,
    output: MaterialLotSpec,
    stage: Stage,
}

impl ThermalHandoff {
    pub const fn request(&self) -> ThermalHandoffRequest {
        self.request
    }
    pub const fn source(&self) -> StockpileId {
        self.source
    }
    pub const fn output(&self) -> &MaterialLotSpec {
        &self.output
    }
    pub fn status(&self) -> ThermalHandoffStatus {
        match self.stage {
            Stage::Armed => ThermalHandoffStatus::Armed,
            Stage::Ready(_) => ThermalHandoffStatus::AwaitingResume,
            Stage::ChangedLanding => ThermalHandoffStatus::ChangedLanding,
            Stage::Running(job) => ThermalHandoffStatus::Running(job),
            Stage::Complete(job) => ThermalHandoffStatus::Complete(job),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ThermalHandoffError {
    UnknownParent,
    UnsupportedStream,
    UnsupportedRecipe,
    LocalRouteRequired,
    IncompatibleProvider,
    AlreadyAssigned,
    Limit,
    NoHandoff,
    NotReady,
    ChangedLanding,
    Admission(LocalOrderError),
}

impl Display for ThermalHandoffError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownParent => f.write_str("select an admitted production job"),
            Self::UnsupportedStream => f.write_str("handoff requires one exact output parcel in the selected stream"),
            Self::UnsupportedRecipe => f.write_str("select an authored thermal recipe matching the output"),
            Self::LocalRouteRequired => f.write_str("handoff requires a living local player and stationary source, station, energy and destination"),
            Self::IncompatibleProvider => f.write_str("incompatible nominal station, energy store or destination phase"),
            Self::AlreadyAssigned => f.write_str("a handoff already exists for this parent job"),
            Self::Limit => f.write_str("sixteen retained handoffs; clear one before assigning another"),
            Self::NoHandoff => f.write_str("no handoff with that parent job ID"),
            Self::NotReady => f.write_str("handoff is not awaiting admission"),
            Self::ChangedLanding => f.write_str("landed parcel merged or changed; cancel and select actual feed manually"),
            Self::Admission(error) => Display::fmt(error, f),
        }
    }
}

impl std::error::Error for ThermalHandoffError {}

impl ProductionState {
    pub fn thermal_handoffs(&self) -> impl Iterator<Item = &ThermalHandoff> {
        self.local_orders.handoffs.iter()
    }

    pub fn thermal_handoff(&self, parent: ProductionJobId) -> Option<&ThermalHandoff> {
        self.thermal_handoffs()
            .find(|entry| entry.request.parent == parent)
    }
}

fn recipe_matches(
    registries: &Registries,
    request: ThermalHandoffRequest,
    spec: &MaterialLotSpec,
) -> bool {
    player_thermal_recipes(registries)
        .iter()
        .any(|recipe| recipe.process == request.process && recipe.matches_output_spec(spec))
}

/// Read-only authorization of intent, not future admission. The actual batch
/// is resolved only after the selected parcel physically lands.
pub fn validate_assign_thermal_handoff(
    registries: &Registries,
    state: &AppState,
    request: ThermalHandoffRequest,
) -> Result<ThermalHandoff, ThermalHandoffError> {
    use ThermalHandoffError as E;
    if state.production().thermal_handoff(request.parent).is_some() {
        return Err(E::AlreadyAssigned);
    }
    if state.production().thermal_handoffs().count() >= MAX_HANDOFFS {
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
    if !recipe_matches(registries, request, spec) {
        return Err(E::UnsupportedRecipe);
    }
    let source = stream.destination();
    if crate::player::validate_player_action(state).is_err()
        || !local_stationary_route(state, [source, request.destination])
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
    let recipe = player_thermal_recipes(registries)
        .into_iter()
        .find(|r| r.process == request.process)
        .expect("matched recipe");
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
    {
        return Err(E::IncompatibleProvider);
    }
    Ok(ThermalHandoff {
        request,
        source,
        output: spec.clone(),
        stage: Stage::Armed,
    })
}

/// Local planned routes, not a guarantee of future charge or capacity.
pub fn thermal_handoff_candidates(
    registries: &Registries,
    state: &AppState,
) -> Vec<ThermalHandoff> {
    let mut routes = Vec::new();
    if state.production().thermal_handoffs().count() >= MAX_HANDOFFS {
        return routes;
    }
    let recipes = player_thermal_recipes(registries);
    for projection in super::project_player_local_production_jobs(state) {
        if state.production().thermal_handoff(projection.job).is_some() {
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
            for recipe in recipes.iter().filter(|r| r.matches_output_spec(spec)) {
                append_candidate_routes(
                    registries,
                    state,
                    projection.job,
                    stream.id(),
                    recipe,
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
    recipe: &crate::thermal::PlayerThermalRecipe,
    routes: &mut Vec<ThermalHandoff>,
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
                let request = ThermalHandoffRequest {
                    parent,
                    stream,
                    process: recipe.process,
                    equipment: station.id(),
                    energy: store.id(),
                    destination: pile.id(),
                };
                if let Ok(entry) = validate_assign_thermal_handoff(registries, state, request) {
                    routes.push(entry);
                }
            }
        }
    }
}

pub fn assign_thermal_handoff(
    registries: &Registries,
    state: &mut AppState,
    request: ThermalHandoffRequest,
) -> Result<(), ThermalHandoffError> {
    let entry = validate_assign_thermal_handoff(registries, state, request)?;
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let index = entries.partition_point(|e| e.request.parent < request.parent);
    entries.insert(index, entry);
    Ok(())
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    entry: &ThermalHandoff,
) -> Result<ValidatedStartProcess, ThermalHandoffError> {
    use ThermalHandoffError as E;
    let feed = match &entry.stage {
        Stage::Ready(feed) => feed,
        Stage::ChangedLanding => return Err(E::ChangedLanding),
        _ => return Err(E::NotReady),
    };
    let r = entry.request;
    if !local_stationary_route(state, [entry.source, r.destination])
        || state.logistics().is_equipment_carried(r.equipment)
    {
        return Err(E::LocalRouteRequired);
    }
    if state.logistics().has_pending_direct_action() {
        return Err(E::Admission(LocalOrderError::PendingInteraction));
    }
    let stack = feed
        .reobserve(registries, state)
        .map_err(|e| E::Admission(LocalOrderError::Stack(e)))?;
    validate_start_player_thermal_batch_from_stack(
        registries,
        state,
        r.process,
        &stack,
        entry.output.mass(),
        r.equipment,
        r.energy,
        r.destination,
    )
    .map_err(|e| E::Admission(LocalOrderError::Thermal(e)))
}

pub fn validate_resume_thermal_handoff(
    registries: &Registries,
    state: &AppState,
    parent: ProductionJobId,
) -> Result<(), ThermalHandoffError> {
    let entry = state
        .production()
        .thermal_handoff(parent)
        .ok_or(ThermalHandoffError::NoHandoff)?;
    prepare_resume(registries, state, entry).map(|_| ())
}

pub fn resume_thermal_handoff(
    registries: &Registries,
    state: &mut AppState,
    parent: ProductionJobId,
) -> Result<ProductionJobId, ThermalHandoffError> {
    let entry = state
        .production()
        .thermal_handoff(parent)
        .ok_or(ThermalHandoffError::NoHandoff)?;
    let plan = prepare_resume(registries, state, entry)?;
    let child = plan
        .commit(state)
        .map_err(|e| ThermalHandoffError::Admission(LocalOrderError::Commit(e)))?;
    state
        .production_state_mut()
        .local_orders
        .handoffs
        .iter_mut()
        .find(|e| e.request.parent == parent)
        .expect("retained handoff")
        .stage = Stage::Running(child);
    Ok(child)
}

pub fn cancel_thermal_handoff(
    state: &mut AppState,
    parent: ProductionJobId,
) -> Result<(), ThermalHandoffError> {
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let index = entries
        .iter()
        .position(|e| e.request.parent == parent)
        .ok_or(ThermalHandoffError::NoHandoff)?;
    entries.remove(index);
    Ok(())
}

fn capture(
    registries: &Registries,
    state: &AppState,
    entry: &ThermalHandoff,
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

/// Observe all landings before admitting any follow-up. A failed admission
/// retains exact feed and is never retried on an unrelated completion.
pub(super) fn continue_handoffs(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
) {
    let updates: Vec<_> = state
        .production()
        .thermal_handoffs()
        .filter_map(|entry| {
            let stage = match entry.stage {
                Stage::Armed => {
                    let receipt = completions
                        .iter()
                        .find(|receipt| receipt.job() == entry.request.parent)?;
                    capture(registries, state, entry, receipt)
                        .map_or(Stage::ChangedLanding, Stage::Ready)
                }
                Stage::Running(child)
                    if completions.iter().any(|receipt| receipt.job() == child) =>
                {
                    Stage::Complete(child)
                }
                _ => return None,
            };
            Some((entry.request.parent, stage))
        })
        .collect();
    let mut ready = Vec::new();
    for (parent, stage) in updates {
        if matches!(stage, Stage::Ready(_)) {
            ready.push(parent);
        }
        state
            .production_state_mut()
            .local_orders
            .handoffs
            .iter_mut()
            .find(|e| e.request.parent == parent)
            .expect("retained handoff")
            .stage = stage;
    }
    for parent in ready {
        let _ = resume_thermal_handoff(registries, state, parent);
    }
}

fn valid_child(state: &AppState, entry: &ThermalHandoff, child: ProductionJobId) -> bool {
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
        && job
            .single_output_stream()
            .is_some_and(|stream| stream.destination() == r.destination)
}

pub(super) fn validate_loaded_handoffs(
    registries: &Registries,
    state: &AppState,
    active: &mut std::collections::BTreeSet<ProductionJobId>,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidThermalHandoff;
    let entries = &state.production().local_orders.handoffs;
    let cursor = state.production().next_job_id();
    if entries.len() > MAX_HANDOFFS
        || entries
            .windows(2)
            .any(|pair| pair[0].request.parent >= pair[1].request.parent)
    {
        return Err(invalid);
    }
    for entry in entries {
        let r = entry.request;
        if r.parent.value() == 0
            || r.parent.value() >= cursor
            || r.stream.value() == 0
            || !historical_route_is_valid(
                state,
                [entry.source, r.destination],
                r.equipment,
                r.energy,
            )
            || !recipe_matches(registries, r, &entry.output)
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
        let valid = match &entry.stage {
            Stage::Armed => parent
                .and_then(|job| job.get_output_stream(r.stream))
                .is_some_and(|stream| {
                    stream.destination() == entry.source
                        && stream.outputs() == std::slice::from_ref(&entry.output)
                }),
            Stage::Ready(feed) => {
                parent.is_none()
                    && feed.stockpile() == entry.source
                    && feed.valid_reference(registries, state)
                    && feed.matches_spec(&entry.output)
            }
            Stage::ChangedLanding => parent.is_none(),
            Stage::Running(child) => {
                parent.is_none()
                    && *child > r.parent
                    && child.value() < cursor
                    && active.insert(*child)
                    && valid_child(state, entry, *child)
            }
            Stage::Complete(child) => {
                parent.is_none()
                    && *child > r.parent
                    && child.value() < cursor
                    && state.production().get_job(*child).is_none()
            }
        };
        if !valid {
            return Err(invalid);
        }
    }
    Ok(())
}
