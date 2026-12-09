//! Bounded manually fed gravity channels between a carried jar and a lower vessel.
//!
//! Grounded copper troughs follow one cardinal level run; their small
//! built-in grade is below voxel resolution. Water exits over a clear lower
//! lip. No persistent pipe contents, pumping, automatic flow or branching
//! are implied by this direct, conservative transfer.

use std::collections::BTreeSet;

use crate::content::BasicStructuralMember;
use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::StructuralLifecycle;

use super::FluidStoreId;

const MAX_CHANNEL_CELLS: u8 = 8;

fn step(position: VoxelCoord, dx: i64, dz: i64) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        position.x().checked_add(dx)?,
        position.y(),
        position.z().checked_add(dz)?,
    ))
}

fn clear(registries: &Registries, state: &AppState, position: VoxelCoord) -> bool {
    !state.structures().blocks_full_cell(position)
        && state
            .world()
            .full_cell_collision_at(registries.world(), position)
            == Some(false)
}

fn sound_channel(registries: &Registries, state: &AppState, position: VoxelCoord) -> bool {
    if !clear(registries, state, position)
        || crate::world::generated_position_lacks_fixed_footing(registries, state, position)
    {
        return false;
    }
    let kind = BasicStructuralMember::Channel;
    let (length, area) = kind.dimensions();
    let mut members = state
        .structures()
        .elements_covering(position)
        .filter(|member| !member.embodied_material().is_empty());
    let Some(member) = members.next() else {
        return false;
    };
    members.next().is_none()
        && member.profile() == kind.profile()
        && member.material() == kind.commodity().material()
        && member.is_grounded()
        && member.length() == length
        && member.cross_section() == area
        && member.bounds().voxel_count() == Some(1)
        && member.lifecycle() == StructuralLifecycle::Active
        && !member.is_cracked()
        && member
            .embodied_material()
            .iter()
            .all(|trace| trace.profile().commodity() == kind.commodity())
}

/// Follow an uninterrupted level cardinal run. The first non-channel cell
/// is its sole outlet; there must be a clear vertical drop into a lower store.
/// Query only the bounded cells and outlet position, never remote store scans.
pub(super) fn channel_destinations(
    registries: &Registries,
    state: &AppState,
    source: VoxelCoord,
) -> BTreeSet<FluidStoreId> {
    let mut destinations = BTreeSet::new();
    let Some(lower_y) = source.y().checked_sub(1) else {
        return destinations;
    };
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let mut cursor = source;
        for count in 0..=MAX_CHANNEL_CELLS {
            let Some(next) = step(cursor, dx, dz) else {
                break;
            };
            if sound_channel(registries, state, next) {
                cursor = next;
                continue;
            }
            if count > 0
                && clear(registries, state, next)
                && !state.structures().has_materialized_member_at(next)
            {
                let outlet = VoxelCoord::new(next.x(), lower_y, next.z());
                if clear(registries, state, outlet) {
                    destinations.extend(state.logistics().fluid_stores_at(outlet));
                }
            }
            break;
        }
    }
    destinations
}
