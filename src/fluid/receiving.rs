//! Read-only supply and observation projections for local receiving jars and natural basins.
//! These are independent source-side projections, not reservations or guarantees
//! that the next slow tick's shared arbitration will select a particular feed.

use crate::core::quantity::Volume;
use crate::{AppState, Registries};

use super::channel_flow::{grounded_water_port, incoming_gravity_feeds};
use super::pump::incoming_pump_flows;
use super::{FluidStoreId, GravityChannelFeed, WaterLiftFlow};

/// Observable intake state of one exact-local, stationary water jar or natural spring.
/// This is a current projection, not a reservation or a weather forecast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerWaterCollectionStatus {
    pub stored: Volume,
    pub capacity: Volume,
    pub exposed_rain: bool,
    pub connected: bool,
    pub natural_basin: bool,
    /// Current natural recharge paths, independent of connected infrastructure.
    pub natural_recharge: Option<SpringRecharge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpringRecharge {
    OpenSky,
    CoveredWithSnow,
    Covered,
}

impl PlayerWaterCollectionStatus {
    #[must_use]
    /// Open sky or retained snow permits a future natural inflow even when
    /// none is occurring now. Neither promises replenishment.
    pub fn can_watch(self) -> bool {
        matches!(
            self.natural_recharge,
            Some(SpringRecharge::OpenSky | SpringRecharge::CoveredWithSnow)
        ) || self.exposed_rain
            || self.connected
    }
}

/// Both player adapters use the same locality, custody and supply projection
/// to admit and continue a bounded collection watch.
pub fn player_water_collection_status(
    registries: &Registries,
    state: &AppState,
    store: FluidStoreId,
) -> Option<PlayerWaterCollectionStatus> {
    let position = state.player_observation_position()?;
    let record = state.fluid().get_store(store)?;
    let natural_basin = state.fluid().is_natural_spring(store);
    if (!record.is_water_jar() && !natural_basin)
        || state.logistics().carried_water_jar() == Some(store)
        || state.logistics().fluid_store_position(store) != Some(position)
    {
        return None;
    }
    let open_sky = (natural_basin || state.fluid().collects_rain(store))
        && crate::world::has_open_sky(registries, state, position);
    let natural_recharge = natural_basin.then(|| {
        if open_sky {
            SpringRecharge::OpenSky
        } else if state
            .fluid()
            .spring_soil
            .get(&store)
            .is_some_and(|soil| !soil.snowpack.is_zero())
        {
            SpringRecharge::CoveredWithSnow
        } else {
            SpringRecharge::Covered
        }
    });
    Some(PlayerWaterCollectionStatus {
        stored: record.stored_volume(),
        capacity: record.capacity(),
        exposed_rain: record.is_water_jar() && state.fluid().collects_rain(store) && open_sky,
        connected: !player_incoming_water_feeds(registries, state, store).is_empty(),
        natural_basin,
        natural_recharge,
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

/// Only an admitted living player's exact-local stationary receiving jar or basin may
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
    let Some((_, position)) = grounded_water_port(registries, state, receiver) else {
        return Vec::new();
    };
    if state.player_observation_position() != Some(position) {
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
