//! Read-only, physically connected supply forecasts from a local receiving jar.
//! These are independent source-side projections, not reservations or guarantees
//! that the next slow tick's shared arbitration will select a particular feed.

use crate::core::quantity::Volume;
use crate::{AppState, Registries};

use super::channel_flow::{grounded_port, incoming_gravity_feeds};
use super::pump::incoming_pump_flows;
use super::{FluidStoreId, GravityChannelFeed, WaterLiftFlow};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncomingWaterFeed {
    Gravity(GravityChannelFeed),
    Pump(WaterLiftFlow),
}

impl IncomingWaterFeed {
    #[must_use]
    pub fn volume(self) -> Volume {
        match self {
            Self::Gravity(feed) => feed.volume,
            Self::Pump(flow) => flow.volume,
        }
    }
}

/// Only an admitted living player's exact-local stationary receiving jar may
/// reveal its currently feasible connected feeds. Reverse discovery is bounded
/// by the existing channel length and riser geometry; no remote census occurs.
pub fn player_incoming_water_feeds(
    registries: &Registries,
    state: &AppState,
    receiver: FluidStoreId,
) -> Vec<IncomingWaterFeed> {
    if crate::player::validate_player_action(state).is_err() {
        return Vec::new();
    }
    let Some((record, position)) = grounded_port(registries, state, receiver) else {
        return Vec::new();
    };
    if !record.is_water_jar() || state.player_observation_position() != Some(position) {
        return Vec::new();
    }
    incoming_gravity_feeds(registries, state, receiver, position)
        .into_iter()
        .map(IncomingWaterFeed::Gravity)
        .chain(
            incoming_pump_flows(registries, state, receiver, position)
                .into_iter()
                .map(IncomingWaterFeed::Pump),
        )
        .collect()
}
