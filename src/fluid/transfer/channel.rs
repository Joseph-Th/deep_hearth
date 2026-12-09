//! Shared bounded gravity channel topology for manual pours and passive feeds.
//!
//! Grounded copper troughs follow one cardinal level run; their small
//! built-in grade is below voxel resolution. Water exits over a clear lower
//! lip. No persistent pipe contents, pumping or branching are implied.

use std::collections::BTreeSet;

use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::{StructuralElementId, StructuralLifecycle};

use super::FluidStoreId;

const MAX_CHANNEL_CELLS: u8 = 8;

pub(in crate::fluid) fn step(position: VoxelCoord, dx: i64, dz: i64) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        position.x().checked_add(dx)?,
        position.y(),
        position.z().checked_add(dz)?,
    ))
}

pub(in crate::fluid) fn clear(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    !state.structures().blocks_full_cell(position)
        && state
            .world()
            .full_cell_collision_at(registries.world(), position)
            == Some(false)
}

fn sound_channel(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> Option<StructuralElementId> {
    if !clear(registries, state, position)
        || crate::world::generated_position_lacks_fixed_footing(registries, state, position)
    {
        return None;
    }
    let mut members = state
        .structures()
        .elements_covering(position)
        .filter(|member| !member.embodied_material().is_empty());
    let member = members.next()?;
    (members.next().is_none()
        && member.has_channel_gate()
        && member.lifecycle() == StructuralLifecycle::Active
        && !member.is_cracked()
        && !member.channel_gate_closed())
    .then_some(member.id())
}

pub(in crate::fluid) struct ChannelRoute {
    pub(in crate::fluid) destination: FluidStoreId,
    pub(in crate::fluid) segments: Vec<StructuralElementId>,
}

/// Follow an uninterrupted level cardinal run. The first non-channel cell
/// is its sole outlet; there must be a clear vertical drop into a lower store.
/// Query only the bounded cells and outlet position, never remote store scans.
pub(in crate::fluid) fn channel_routes(
    registries: &Registries,
    state: &AppState,
    source: VoxelCoord,
) -> Vec<ChannelRoute> {
    let mut destinations = Vec::new();
    let Some(lower_y) = source.y().checked_sub(1) else {
        return destinations;
    };
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let mut cursor = source;
        let mut segments = Vec::new();
        for count in 0..=MAX_CHANNEL_CELLS {
            let Some(next) = step(cursor, dx, dz) else {
                break;
            };
            if let Some(id) = sound_channel(registries, state, next) {
                segments.push(id);
                cursor = next;
                continue;
            }
            if count > 0
                && clear(registries, state, next)
                && !state.structures().has_materialized_member_at(next)
            {
                let outlet = VoxelCoord::new(next.x(), lower_y, next.z());
                if clear(registries, state, outlet) {
                    destinations.extend(state.logistics().fluid_stores_at(outlet).map(
                        |destination| ChannelRoute {
                            destination,
                            segments: segments.clone(),
                        },
                    ));
                }
            }
            break;
        }
    }
    destinations
}

/// Reverse the same bounded cardinal topology from a known receiving voxel.
/// This discovers candidate inlet cells only; forward route validation still
/// owns authorization and endpoint eligibility.
pub(in crate::fluid) fn channel_inlet_positions(
    registries: &Registries,
    state: &AppState,
    receiver: VoxelCoord,
) -> BTreeSet<VoxelCoord> {
    let mut inlets = BTreeSet::new();
    let Some(y) = receiver.y().checked_add(1) else {
        return inlets;
    };
    let lip = VoxelCoord::new(receiver.x(), y, receiver.z());
    if !clear(registries, state, lip) || state.structures().has_materialized_member_at(lip) {
        return inlets;
    }
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let mut cursor = lip;
        for count in 0..=MAX_CHANNEL_CELLS {
            let Some(next) = step(cursor, dx, dz) else {
                break;
            };
            if sound_channel(registries, state, next).is_some() {
                cursor = next;
                continue;
            }
            if count > 0
                && clear(registries, state, next)
                && !state.structures().has_materialized_member_at(next)
            {
                inlets.insert(next);
            }
            break;
        }
    }
    inlets
}

pub(super) fn channel_destinations(
    registries: &Registries,
    state: &AppState,
    source: VoxelCoord,
) -> BTreeSet<FluidStoreId> {
    channel_routes(registries, state, source)
        .into_iter()
        .map(|route| route.destination)
        .collect()
}
