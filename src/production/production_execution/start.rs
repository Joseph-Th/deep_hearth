//! Owns process-start admission, resource routing, and atomic commit.

mod admission;
mod commit;
mod errors;
mod player;
mod routing;
pub use commit::StartProcessCommitError;
pub use errors::StartProcessError;
pub use player::{
    StartPlayerProcessError, validate_start_player_process, validate_start_player_process_routed,
};

use crate::core::state::AppState;
use crate::core::time::{ControlTick, TickSpan, require_simulation_boundary};
use crate::energy::{EnergyConsumptionReservation, EnergyIngressReservation};
use crate::equipment::ValidatedEquipmentUse;
use crate::inventory::{ConsumptionReservation, StockpileId, ValidatedStockpileStructuralLoad};
use crate::labor::ValidatedPlayerAttention;
use crate::player::{PlayerAdmissionState, player_admission_state};
use crate::registry::Registries;

use super::super::resolution::{ProcessOutputStreamId, ProcessResolution};
use super::super::resource_contract::{
    ProcessResourceContractError, ProcessResourceSnapshot, validate_process_resource_contract,
};
use super::super::state::{
    ProductionJobEquipment, ProductionJobIdentity, ProductionJobRecord, ProductionJobResources,
    ProductionJobSchedule,
};
use admission::{
    ValidatedEnergyReservations, ValidatedEquipmentResources, ValidatedJobAllocation,
    ValidatedMaterialReservation, validate_energy_reservations, validate_equipment_resources,
    validate_job_allocation, validate_material_reservation, validate_source_structural_load,
    validate_structural_revision_budget,
};
use routing::{ValidatedOutputRouting, validate_output_routing};

/// Explicit route assigning one resolved physical stream to one stockpile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessOutputRoute {
    stream: ProcessOutputStreamId,
    destination: StockpileId,
}

impl ProcessOutputRoute {
    #[must_use]
    pub const fn new(stream: ProcessOutputStreamId, destination: StockpileId) -> Self {
        Self {
            stream,
            destination,
        }
    }

    #[must_use]
    pub const fn stream(self) -> ProcessOutputStreamId {
        self.stream
    }

    #[must_use]
    pub const fn destination(self) -> StockpileId {
        self.destination
    }
}

/// Consumed proof that process references, matter, capacity, time, and job identity are valid.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct ValidatedStartProcess {
    job: ProductionJobRecord,
    expected_control_tick: ControlTick,
    next_job_id: u64,
    expected_production_revision: u64,
    next_production_revision: u64,
    expected_logistics_revision: u64,
    player_attention: Option<ValidatedPlayerAttention>,
    reservation: ConsumptionReservation,
    energy_reservation: Option<EnergyConsumptionReservation>,
    energy_ingress_reservation: Option<EnergyIngressReservation>,
    equipment_use: Option<ValidatedEquipmentUse>,
    destination_structure_revision: Option<u64>,
    destination_footing_revisions: Option<(u64, u64)>,
    structural_load: Option<ValidatedStockpileStructuralLoad>,
}

impl ValidatedStartProcess {
    /// Read the exact proposed job for owner-side admission projections.
    pub(crate) const fn planned_job(&self) -> &ProductionJobRecord {
        &self.job
    }

    fn bind_player_attention(mut self, attention: ValidatedPlayerAttention) -> Self {
        debug_assert!(
            self.player_attention.is_none(),
            "player production authorization cannot bind attention twice"
        );
        self.player_attention = Some(attention);
        self
    }
}

/// Validates capability-level preconditions for starting a timed material transformation without
/// mutating state.
///
/// This surface is for worlds without a fully admitted player. Ordinary admitted-player runtime
/// must use [`validate_start_player_process`] so locality and vitality cannot be bypassed.
pub fn validate_start_process(
    registries: &Registries,
    state: &AppState,
    resolution: &ProcessResolution,
    source: StockpileId,
    destination: StockpileId,
) -> Result<ValidatedStartProcess, StartProcessError> {
    validate_capability_start_context(state)?;
    let Some(stream) = resolution.single_output_stream() else {
        return Err(StartProcessError::OutputRouteCountMismatch {
            streams: resolution.output_streams().len(),
            routes: 1,
        });
    };
    validate_start_process_routed_internal(
        registries,
        state,
        resolution,
        source,
        &[ProcessOutputRoute::new(stream.id(), destination)],
        false,
    )
}

pub(crate) fn validate_start_manual_process(
    registries: &Registries,
    state: &AppState,
    resolution: &ProcessResolution,
    source: StockpileId,
    destination: StockpileId,
) -> Result<ValidatedStartProcess, StartProcessError> {
    let Some(stream) = resolution.single_output_stream() else {
        return Err(StartProcessError::OutputRouteCountMismatch {
            streams: resolution.output_streams().len(),
            routes: 1,
        });
    };
    validate_start_process_routed_internal(
        registries,
        state,
        resolution,
        source,
        &[ProcessOutputRoute::new(stream.id(), destination)],
        true,
    )
}

pub(crate) fn validate_start_manual_process_routed(
    registries: &Registries,
    state: &AppState,
    resolution: &ProcessResolution,
    source: StockpileId,
    routes: &[ProcessOutputRoute],
) -> Result<ValidatedStartProcess, StartProcessError> {
    validate_start_process_routed_internal(registries, state, resolution, source, routes, true)
}

/// Validates capability-level resolved production while assigning one destination to each
/// inseparable output stream.
///
/// Routes bind typed stream identities rather than relying on vector position. Multiple streams may
/// intentionally share one stockpile; their capacity reservation is aggregated atomically. Fully
/// admitted player worlds must use [`validate_start_player_process_routed`].
pub fn validate_start_process_routed(
    registries: &Registries,
    state: &AppState,
    resolution: &ProcessResolution,
    source: StockpileId,
    routes: &[ProcessOutputRoute],
) -> Result<ValidatedStartProcess, StartProcessError> {
    validate_capability_start_context(state)?;
    validate_start_process_routed_internal(registries, state, resolution, source, routes, false)
}

/// A retained order's private permit is minted only from a charge-enabled
/// order with actual stationary custody. It grants no personal labor.
pub(in crate::production) fn validate_start_retained_order_process(
    registries: &Registries,
    state: &AppState,
    permit: &crate::production::order_admission::StationaryOrderPermit,
    resolution: &ProcessResolution,
    source: StockpileId,
    routes: &[ProcessOutputRoute],
) -> Result<ValidatedStartProcess, StartPlayerProcessError> {
    if !permit.matches(state, resolution, source, routes) {
        return Err(StartPlayerProcessError::Process(
            StartProcessError::PlayerAuthorizationRequired,
        ));
    }
    validate_start_process_routed_internal(registries, state, resolution, source, routes, false)
        .map_err(StartPlayerProcessError::Process)
}

fn validate_capability_start_context(state: &AppState) -> Result<(), StartProcessError> {
    if player_admission_state(state) == PlayerAdmissionState::Admitted {
        return Err(StartProcessError::PlayerAuthorizationRequired);
    }
    Ok(())
}

fn validate_resolution_contract(
    registries: &Registries,
    resolution: &ProcessResolution,
    source: StockpileId,
    allow_player_labor: bool,
) -> Result<super::super::ProcessId, StartProcessError> {
    let process = resolution.process();
    if source != resolution.source() {
        return Err(StartProcessError::ResolutionSourceMismatch {
            bound: resolution.source(),
            requested: source,
        });
    }
    if registries.production().get_process(process).is_none() {
        return Err(StartProcessError::UnknownProcess { process });
    }
    if !allow_player_labor && registries.manual_process_exertion(process).is_some() {
        return Err(StartProcessError::ManualProcessRequiresPlayerWork { process });
    }
    let topology = registries.process_topology(process).unwrap_or_else(|| {
        panic!(
            "registered production process {} has no process topology",
            process.value()
        )
    });
    validate_process_resource_contract(
        topology,
        ProcessResourceSnapshot::new(
            resolution
                .equipment_input()
                .map(|provider| provider.definition()),
            resolution
                .energy_input()
                .map(|trace| (trace.carrier(), trace.definition())),
            resolution
                .energy_sink()
                .map(|sink| (sink.trace().carrier(), sink.trace().definition())),
        ),
    )
    .map_err(|error| match error {
        ProcessResourceContractError::Equipment => {
            StartProcessError::ResolutionEquipmentTopologyMismatch { process }
        }
        ProcessResourceContractError::Energy => {
            StartProcessError::ResolutionEnergyTopologyMismatch { process }
        }
    })?;
    Ok(process)
}

fn validate_start_process_routed_internal(
    registries: &Registries,
    state: &AppState,
    resolution: &ProcessResolution,
    source: StockpileId,
    routes: &[ProcessOutputRoute],
    allow_player_labor: bool,
) -> Result<ValidatedStartProcess, StartProcessError> {
    require_simulation_boundary(state.control_tick())
        .map_err(StartProcessError::SimulationBoundary)?;
    let process = validate_resolution_contract(registries, resolution, source, allow_player_labor)?;
    let ValidatedOutputRouting {
        output_streams,
        inbound_by_destination,
        destination_structure_revision,
        destination_footing_revisions,
    } = validate_output_routing(registries, state, resolution, routes)?;
    crate::production::validate_process_start_site(
        state,
        resolution,
        source,
        output_streams.iter().map(|stream| stream.destination()),
    )
    .map_err(|mismatch| StartProcessError::SpatialEndpointMismatch {
        first: mismatch.first,
        first_position: mismatch.first_position,
        second: mismatch.second,
        second_position: mismatch.second_position,
    })?;
    let ValidatedJobAllocation {
        current,
        completes_at,
        job_id,
        next_job_id,
        expected_production_revision,
        next_production_revision,
    } = validate_job_allocation(state, resolution)?;
    let ValidatedMaterialReservation {
        reservation,
        storage_history: material_storage_history,
    } = validate_material_reservation(state, resolution, inbound_by_destination, completes_at)?;
    let consumed_inputs = reservation.consumed_inputs().to_vec();
    let ValidatedEnergyReservations {
        consumption: energy_reservation,
        ingress: energy_ingress_reservation,
        consumed: consumed_energy,
        released: released_energy,
    } = validate_energy_reservations(registries, state, resolution)?;
    let ValidatedEquipmentResources {
        selection: equipment_use,
        provider: equipment_provider,
    } = validate_equipment_resources(state, resolution)?;
    let structural_load = validate_source_structural_load(registries, state, &reservation)?;
    validate_structural_revision_budget(
        state,
        structural_load.as_ref(),
        destination_structure_revision,
    )?;

    let job = ProductionJobRecord {
        identity: ProductionJobIdentity {
            id: job_id,
            process,
            source,
        },
        schedule: ProductionJobSchedule {
            started_at: current,
            completes_at,
            active_duration: resolution.duration(),
            completed_suspension_time: TickSpan::ZERO,
            suspension: None,
        },
        resources: ProductionJobResources {
            consumed_inputs,
            material_storage_history,
            consumed_energy,
            released_energy,
        },
        equipment: ProductionJobEquipment {
            provider: equipment_provider,
            requires_active_support: equipment_use
                .is_some_and(|selection| selection.support().is_some()),
            condition_after: resolution.equipment_condition_after(),
        },
        output_streams,
    };
    if let Some(position) = crate::production::retained_player_anchor(state, &job)
        && !crate::logistics::player_stationary_placement_supported(registries, state)
    {
        return Err(StartProcessError::RetainedPlayerSiteRequiresFixedFloor { position });
    }
    Ok(ValidatedStartProcess {
        job,
        expected_control_tick: state.control_tick(),
        next_job_id,
        expected_production_revision,
        next_production_revision,
        expected_logistics_revision: state.logistics().revision(),
        player_attention: None,
        reservation,
        energy_reservation,
        energy_ingress_reservation,
        equipment_use,
        destination_structure_revision,
        destination_footing_revisions,
        structural_load,
    })
}
