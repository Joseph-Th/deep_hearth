//! Scheduler-only authorization for bounded, explicitly opted-in production orders.
//!
//! No remote player actions or generic process starts are authorized. A retained
//! stationary route may only admit its original process with its original
//! endpoints. The family resolver still reobserves the exact feed and the
//! production owner still reserves all resources on the real slow boundary.

use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::StockpileId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::local_order::OrderRecord;
use super::{
    ProcessId, ProcessOutputRoute, ProcessResolution, StartPlayerProcessError, StartProcessError,
    ValidatedStartProcess, validate_start_player_process, validate_start_player_process_routed,
};

#[derive(Clone, Copy)]
pub(crate) enum OrderAdmission {
    Player,
    Stationary(StationaryOrderPermit),
}

#[derive(Clone, Copy)]
pub(crate) struct StationaryOrderPermit {
    site: VoxelCoord,
    process: ProcessId,
    piles: [StockpileId; 3],
    equipment: EquipmentId,
    energy: EnergyStoreId,
}

impl OrderAdmission {
    /// Only the production order scheduler calls this, after receipt settlement.
    /// Legacy local behavior remains available if a carried or displaced
    /// machine makes the retained route unsuitable for unattended loading.
    pub(super) fn automatic(
        registries: &Registries,
        state: &AppState,
        order: &impl OrderRecord,
    ) -> Self {
        if !order.progress().resume_on_charge
            || order.progress().is_finished()
            || order.progress().active.is_some()
            || crate::player::validate_player_action(state).is_err()
        {
            return Self::Player;
        }
        let piles = order.stationary_piles();
        let Some(site) = state.logistics().stationary_stockpile_position(piles[0]) else {
            return Self::Player;
        };
        let permit = StationaryOrderPermit {
            site,
            process: order.process(),
            piles,
            equipment: order.equipment(),
            energy: order.energy_store(),
        };
        if permit.route_available(state)
            && !crate::world::generated_position_lacks_fixed_footing(registries, state, site)
        {
            Self::Stationary(permit)
        } else {
            Self::Player
        }
    }

    pub(crate) const fn is_stationary(self) -> bool {
        matches!(self, Self::Stationary(_))
    }

    pub(crate) fn start(
        self,
        registries: &Registries,
        state: &AppState,
        resolution: &ProcessResolution,
        source: StockpileId,
        destination: StockpileId,
    ) -> Result<ValidatedStartProcess, StartPlayerProcessError> {
        if matches!(self, Self::Player) {
            return validate_start_player_process(
                registries,
                state,
                resolution,
                source,
                destination,
            );
        }
        let Some(stream) = resolution.single_output_stream() else {
            return Err(StartPlayerProcessError::Process(
                StartProcessError::OutputRouteCountMismatch {
                    streams: resolution.output_streams().len(),
                    routes: 1,
                },
            ));
        };
        self.start_routed(
            registries,
            state,
            resolution,
            source,
            &[ProcessOutputRoute::new(stream.id(), destination)],
        )
    }

    pub(crate) fn start_routed(
        self,
        registries: &Registries,
        state: &AppState,
        resolution: &ProcessResolution,
        source: StockpileId,
        routes: &[ProcessOutputRoute],
    ) -> Result<ValidatedStartProcess, StartPlayerProcessError> {
        match self {
            Self::Player => {
                validate_start_player_process_routed(registries, state, resolution, source, routes)
            }
            Self::Stationary(permit) => {
                super::production_execution::validate_start_retained_order_process(
                    registries, state, &permit, resolution, source, routes,
                )
            }
        }
    }
}

impl StationaryOrderPermit {
    fn route_available(&self, state: &AppState) -> bool {
        self.piles.iter().all(|&id| {
            state.logistics().stationary_stockpile_position(id) == Some(self.site)
                && crate::world::solid_stockpile_position(state, id).is_none()
        }) && state
            .logistics()
            .stationary_equipment_position(self.equipment)
            == Some(self.site)
            && state.logistics().energy_store_position(self.energy) == Some(self.site)
    }

    pub(super) fn matches(
        &self,
        state: &AppState,
        resolution: &ProcessResolution,
        source: StockpileId,
        routes: &[ProcessOutputRoute],
    ) -> bool {
        let energy_input = resolution.energy_input().map(|trace| trace.source());
        let energy_sink = resolution
            .energy_sink()
            .map(|sink| sink.trace().destination());
        crate::player::validate_player_action(state).is_ok()
            && self.route_available(state)
            && self.process == resolution.process()
            && self.piles[0] == source
            && resolution
                .equipment_input()
                .map(|provider| provider.equipment())
                == Some(self.equipment)
            && energy_input.or(energy_sink) == Some(self.energy)
            && energy_input.is_none_or(|id| id == self.energy)
            && energy_sink.is_none_or(|id| id == self.energy)
            && routes
                .iter()
                .all(|route| self.piles[1..].contains(&route.destination()))
            && self.piles[1..]
                .iter()
                .all(|id| routes.iter().any(|route| route.destination() == *id))
    }
}
