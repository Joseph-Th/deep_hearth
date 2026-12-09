//! Read-only, physically connected supply forecasts from a local receiving jar.
//! These are independent source-side projections, not reservations or guarantees
//! that the next slow tick's shared arbitration will select a particular feed.

use crate::core::quantity::Volume;
use crate::{AppState, Registries};

use super::channel_flow::{grounded_port, incoming_gravity_feeds};
use super::pump::incoming_pump_flows;
use super::{FluidStoreId, GravityChannelFeed, WaterLiftFlow};

/// Observable intake state of one exact-local, stationary water jar.
/// This is a current projection, not a reservation or a weather forecast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerWaterCollectionStatus {
    pub stored: Volume,
    pub capacity: Volume,
    pub exposed_rain: bool,
    pub connected: bool,
}

impl PlayerWaterCollectionStatus {
    #[must_use]
    pub fn has_supply(self) -> bool {
        self.exposed_rain || self.connected
    }
}

/// Both player adapters use the same locality, custody and supply projection
/// to admit and continue a bounded collection watch.
pub fn player_water_collection_status(
    registries: &Registries,
    state: &AppState,
    jar: FluidStoreId,
) -> Option<PlayerWaterCollectionStatus> {
    let position = state.player_observation_position()?;
    let record = state.fluid().get_store(jar)?;
    if !record.is_water_jar()
        || state.logistics().carried_water_jar() == Some(jar)
        || state.logistics().fluid_store_position(jar) != Some(position)
    {
        return None;
    }
    Some(PlayerWaterCollectionStatus {
        stored: record.stored_volume(),
        capacity: record.capacity(),
        exposed_rain: state.fluid().collects_rain(jar)
            && crate::world::has_open_sky(registries, state, position),
        connected: !player_incoming_water_feeds(registries, state, jar).is_empty(),
    })
}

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
