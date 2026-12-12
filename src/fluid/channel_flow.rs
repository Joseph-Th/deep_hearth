//! Passive gravity delivery between real stationary water stores.
//!
//! An intact channel and two physically placed, unmounted endpoints are the
//! authorization. Natural spring basins and ceramic jars can supply or receive.
//! Every step is finite, conservative, and computed from current custody.
//! No autonomous pipe contents or inferred remotely placed endpoints exist.

use std::collections::BTreeSet;

use crate::content::{FLUID_WATER, STRUCTURAL_PROFILE_COPPER_CHANNEL};
use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::StructuralElementId;

use super::catchment::exchange;
use super::transfer::channel::{
    ChannelRoute, channel_inlet_positions, channel_routes, clear, step,
};
use super::{FluidContents, FluidStoreId, FluidStoreRecord};

/// Authored open-channel flow limit: 10 mL per 3.6-second simulation tick.
pub const GRAVITY_CHANNEL_VOLUME_PER_TICK: Volume = Volume::from_microliters(10_000);

/// A local forecast or settled transfer, with no authority to move water.
/// Forecasts ignore competition with other routes; zero indicates no exact
/// volume currently fits the available contents and receiving capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GravityChannelFeed {
    pub source: FluidStoreId,
    pub destination: FluidStoreId,
    pub volume: Volume,
}

struct PlannedFeed {
    receipt: GravityChannelFeed,
    segments: Vec<StructuralElementId>,
    source_after: Option<FluidContents>,
    destination_after: FluidContents,
}

pub(super) fn grounded_port<'a>(
    registries: &Registries,
    state: &'a AppState,
    id: FluidStoreId,
) -> Option<(&'a FluidStoreRecord, VoxelCoord)> {
    let record = state.fluid().get_store(id)?;
    if record.supported_by().is_some() || state.logistics().carried_water_jar() == Some(id) {
        return None;
    }
    let position = state.logistics().fluid_store_position(id)?;
    (clear(registries, state, position)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, position)
        && !state.structures().has_materialized_member_at(position))
    .then_some((record, position))
}

/// Only the two water-specific, grounded custody types participate in passive
/// transport. In particular an empty generic store is not an irrigation basin.
pub(super) fn grounded_water_port<'a>(
    registries: &Registries,
    state: &'a AppState,
    id: FluidStoreId,
) -> Option<(&'a FluidStoreRecord, VoxelCoord)> {
    let (record, position) = grounded_port(registries, state, id)?;
    (record.is_water_jar() || state.fluid().is_natural_spring(id)).then_some((record, position))
}

/// Every route is derived from the indexed physical cells and current
/// stationary custody. Neither source nor destination may be mounted.
fn eligible_routes(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
) -> Vec<ChannelRoute> {
    let Some((_, position)) = grounded_water_port(registries, state, source) else {
        return Vec::new();
    };
    let mut routes = channel_routes(registries, state, position);
    routes.retain(|route| grounded_water_port(registries, state, route.destination).is_some());
    routes.sort_by_key(|route| route.destination);
    routes.dedup_by_key(|route| route.destination);
    routes
}

fn plan_feed(state: &AppState, source: FluidStoreId, route: ChannelRoute) -> Option<PlannedFeed> {
    let mut source_after = state.fluid().get_store(source)?.contents();
    let destination = state.fluid().get_store(route.destination)?;
    let mut destination_after = destination.contents();
    if source_after?.fluid() != FLUID_WATER
        || destination_after.is_some_and(|contents| contents.fluid() != FLUID_WATER)
    {
        return None;
    }
    let volume = exchange(
        &mut source_after,
        &mut destination_after,
        GRAVITY_CHANNEL_VOLUME_PER_TICK,
        destination.capacity(),
    );
    if volume.is_zero() {
        return None;
    }
    Some(PlannedFeed {
        receipt: GravityChannelFeed {
            source,
            destination: route.destination,
            volume,
        },
        segments: route.segments,
        source_after,
        destination_after: destination_after?,
    })
}

/// Observe only routes connected to a source at the player's current voxel.
pub fn player_gravity_channel_feeds(
    registries: &Registries,
    state: &AppState,
) -> Vec<GravityChannelFeed> {
    if crate::player::validate_player_action(state).is_err() {
        return Vec::new();
    }
    state
        .available_local_fluid_stores()
        .flat_map(|source| {
            eligible_routes(registries, state, source.id())
                .into_iter()
                .map(move |route| {
                    let destination = route.destination;
                    plan_feed(state, source.id(), route).map_or(
                        GravityChannelFeed {
                            source: source.id(),
                            destination,
                            volume: Volume::ZERO,
                        },
                        |plan| plan.receipt,
                    )
                })
        })
        .collect()
}

pub(super) fn incoming_gravity_feeds(
    registries: &Registries,
    state: &AppState,
    receiver: FluidStoreId,
    position: VoxelCoord,
) -> Vec<GravityChannelFeed> {
    let mut feeds = Vec::new();
    for inlet in channel_inlet_positions(registries, state, position) {
        for source in state.logistics().fluid_stores_at(inlet) {
            // Same selected feasible route as the forward planner before contention.
            if let Some(plan) = eligible_routes(registries, state, source)
                .into_iter()
                .find_map(|route| plan_feed(state, source, route))
                && plan.receipt.destination == receiver
            {
                feeds.push(plan.receipt);
            }
        }
    }
    feeds.sort_by_key(|feed| feed.source);
    feeds
}

fn inlet_candidates(state: &AppState) -> BTreeSet<FluidStoreId> {
    let mut inlets = BTreeSet::new();
    for member in state
        .structures()
        .elements_with_profile(STRUCTURAL_PROFILE_COPPER_CHANNEL)
    {
        let position = member.bounds().min();
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(inlet) = step(position, dx, dz) {
                inlets.extend(state.logistics().fluid_stores_at(inlet));
            }
        }
    }
    inlets
}

fn plan_feeds(registries: &Registries, state: &AppState) -> Vec<PlannedFeed> {
    let mut used_stores = BTreeSet::new();
    let mut used_segments = BTreeSet::new();
    let mut plans = Vec::new();
    for source in inlet_candidates(state) {
        if used_stores.contains(&source) {
            continue;
        }
        for route in eligible_routes(registries, state, source) {
            if used_stores.contains(&route.destination)
                || route.segments.iter().any(|id| used_segments.contains(id))
            {
                continue;
            }
            if let Some(plan) = plan_feed(state, source, route) {
                used_stores.insert(source);
                used_stores.insert(plan.receipt.destination);
                used_segments.extend(plan.segments.iter().copied());
                plans.push(plan);
                break;
            }
        }
    }
    plans
}

/// Settled gravity transfers and the actual occupied channel cells. The pump
/// phase shares these exclusions rather than independently reusing a trough.
#[derive(Default)]
pub(crate) struct GravityChannelSettlement {
    pub(crate) feeds: Vec<GravityChannelFeed>,
    pub(crate) segments: BTreeSet<StructuralElementId>,
}

/// Settle disjoint, pre-flow transfers after the natural water/crop phases.
/// This optional passive phase never fails a tick on revision exhaustion.
/// Stable source/destination IDs resolve contention; a store or channel cell
/// serves at most one transfer in a tick, preventing same-tick relay.
pub(crate) fn apply_gravity_channel_flow(
    registries: &Registries,
    state: &mut AppState,
) -> GravityChannelSettlement {
    let mut settlement = GravityChannelSettlement::default();
    for plan in plan_feeds(registries, state) {
        let Some(next_revision) = state.fluid().revision().checked_add(1) else {
            break;
        };
        state.fluid_state_mut().apply_store_transfer(
            plan.receipt.source,
            plan.source_after,
            plan.receipt.destination,
            plan.destination_after,
            next_revision,
        );
        settlement.feeds.push(plan.receipt);
        settlement.segments.extend(plan.segments);
    }
    settlement
}
