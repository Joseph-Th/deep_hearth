//! Shared continuous-player collision authority, occupied bounds and world generation gates.

use super::{
    AppState, LocomotionDefinition, NANOMETERS_PER_MICROMETER, PlayerBodyState, PlayerStance,
    Registries, supporting_floor_y,
};
use crate::spatial::{NANOMETERS_PER_VOXEL, VoxelBounds, VoxelCoord};
use crate::structural::StructuralElementRecord;
use crate::world::{
    BlockCollisionShape, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldChunk, WorldRegistry,
    WorldState,
};

pub(crate) fn player_body_uses_generated_world(
    state: &AppState,
    locomotion: LocomotionDefinition,
) -> bool {
    state.logistics().player().is_some_and(|player| {
        horizontal_voxel_bounds(player.body(), locomotion)
            .is_some_and(|bounds| horizontal_chunks_generated(state.world(), bounds))
    })
}

/// Read-only standing-space projection using the same complete body footprint,
/// supporting floors, structures, living trunks, and resident occupancy as movement.
/// This reports current physical feasibility, not a route to the position.
#[must_use]
pub fn project_player_standing_space(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    let Some(body) = PlayerBodyState::centered_on_voxel_floor(position) else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    state.world().has_generated_terrain_at(position)
        && player_body_fits_continuous_world(body, locomotion)
        && first_player_body_collision(registries.world(), state.world(), body, locomotion)
            .is_none()
        && first_player_structure_collision(registries, state, body).is_none()
        && first_player_temple_caste_collision(registries, state, body).is_none()
        && player_body_is_grounded_at(registries, state, body)
}

pub(crate) fn player_body_fits_continuous_world(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> bool {
    horizontal_voxel_bounds(body, locomotion).is_some()
        && length_nanometers(locomotion.standing_height()).is_some_and(|height| {
            body.foot_position()
                .y_nanometers()
                .checked_add(height)
                .is_some()
        })
}

/// Whether the actual continuous player body rests on a collision surface
/// in generated terrain. Zero vertical velocity alone does not prove contact,
/// and a moving resident can supply physical (but not fixed) support.
#[must_use]
pub fn player_body_is_grounded(registries: &Registries, state: &AppState) -> bool {
    let Some(player) = state.logistics().player().copied() else {
        return false;
    };
    player_body_is_grounded_at(registries, state, player.body())
}

/// Evaluate a proposed body using the same generated-world floor geometry as
/// live gravity, including transient support from resident occupancy.
pub(super) fn player_body_is_grounded_at(
    registries: &Registries,
    state: &AppState,
    body: PlayerBodyState,
) -> bool {
    let locomotion = registries.survival().physiology().locomotion();
    let Some(bounds) = horizontal_voxel_bounds(body, locomotion) else {
        return false;
    };
    if !horizontal_chunks_generated(state.world(), bounds) {
        return false;
    }
    supporting_floor_y(registries, state, body, bounds) == Some(body.foot_position().y_nanometers())
}

/// A materialized collision member beneath any part of the player's horizontal
/// footprint can be the current floor. Its removal at a slow boundary must
/// retain the immediately following 20 Hz gravity/collision step.
pub(crate) fn player_body_stands_above_structure(
    registries: &Registries,
    state: &AppState,
    element: crate::structural::StructuralElementId,
) -> bool {
    let Some(record) = state.structures().get_element(element) else {
        return false;
    };
    if record.embodied_material().is_empty() {
        return false;
    }
    let Some(shape) = CellFootprint::member(record) else {
        return false;
    };
    let Some(player) = state.logistics().player() else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    let Some((min_x, max_x, min_z, max_z)) = horizontal_voxel_bounds(player.body(), locomotion)
    else {
        return true;
    };
    let Some(below_y) = player.body().foot_position().y_nanometers().checked_sub(1) else {
        return true;
    };
    let below_y = below_y.div_euclid(NANOMETERS_PER_VOXEL);
    let bounds = record.bounds();
    let min = bounds.min();
    let max = bounds.max_exclusive();
    if !(min.y() <= below_y && below_y < max.y()) {
        return false;
    }
    (min_z.max(min.z())..=max_z.min(max.z() - 1)).any(|z| {
        (min_x.max(min.x())..=max_x.min(max.x() - 1))
            .any(|x| shape.overlaps_body(player.body(), locomotion, VoxelCoord::new(x, below_y, z)))
    })
}

/// Whether one currently missing chunk intersects the player's continuous
/// horizontal body footprint. Generation beneath exclusive work would switch
/// that job from abstract admission to control-rate gravity mid-interval.
pub(crate) fn player_body_footprint_intersects_chunk(
    registries: &Registries,
    state: &AppState,
    coord: ChunkCoord,
) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    let Some((min_x, max_x, min_z, max_z)) = horizontal_voxel_bounds(player.body(), locomotion)
    else {
        return false;
    };
    let first = ChunkCoord::containing(VoxelCoord::new(min_x, 0, min_z));
    let last = ChunkCoord::containing(VoxelCoord::new(max_x, 0, max_z));
    (first.x()..=last.x()).contains(&coord.x()) && (first.z()..=last.z()).contains(&coord.z())
}

/// Spatially indexed physical floor members under the player's exact body
/// footprint. Most grounded players stand on terrain, so the common case
/// performs no global structure scan or mining/production due-work scan.
/// Candidate order is normalized because the index is derived, not authority.
pub(crate) fn player_body_floor_structures(
    registries: &Registries,
    state: &AppState,
) -> Vec<crate::structural::StructuralElementId> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    let locomotion = registries.survival().physiology().locomotion();
    let Some((min_x, max_x, min_z, max_z)) = horizontal_voxel_bounds(player.body(), locomotion)
    else {
        return Vec::new();
    };
    let Some(below_y) = player.body().foot_position().y_nanometers().checked_sub(1) else {
        return Vec::new();
    };
    let below_y = below_y.div_euclid(NANOMETERS_PER_VOXEL);
    let mut floor = Vec::new();
    for z in min_z..=max_z {
        for x in min_x..=max_x {
            for member in state
                .structures()
                .elements_covering(VoxelCoord::new(x, below_y, z))
            {
                if !member.embodied_material().is_empty()
                    && CellFootprint::member(member).is_some_and(|shape| {
                        shape.overlaps_body(
                            player.body(),
                            locomotion,
                            VoxelCoord::new(x, below_y, z),
                        )
                    })
                    && !floor.contains(&member.id())
                {
                    floor.push(member.id());
                }
            }
        }
    }
    floor.sort_unstable();
    floor
}

/// An actually occupied temple resident cell can support the player's
/// continuous footprint. Unlike terrain, that floor can leave on a slow
/// resident step, so the boundary's gravity sample cannot be skipped.
///
/// Use the same horizontal bounds and occupied-cell query as motion itself.
/// Checking only the central voxel would miss a partly supported player.
pub(crate) fn player_body_stands_above_temple_caste(
    registries: &Registries,
    state: &AppState,
) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    let Some((min_x, max_x, min_z, max_z)) = horizontal_voxel_bounds(player.body(), locomotion)
    else {
        return true;
    };
    let Some(below_y) = player.body().foot_position().y_nanometers().checked_sub(1) else {
        return true;
    };
    let y = below_y.div_euclid(NANOMETERS_PER_VOXEL);
    (min_z..=max_z).any(|z| {
        (min_x..=max_x).any(|x| {
            crate::kobolds::temple_caste_occupies_voxel(registries, state, VoxelCoord::new(x, y, z))
        })
    })
}

pub(crate) fn first_player_body_collision(
    registry: &WorldRegistry,
    world: &WorldState,
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> Option<VoxelCoord> {
    first_player_body_collision_where(body, locomotion, |voxel| {
        // Ungenerated horizontal chunks are not yet collision authority, but a generated
        // column cannot admit a body into vertical cells outside the supported world.
        world.get_chunk(ChunkCoord::containing(voxel)).is_some()
            && world_cell_blocks_motion(registry, world, voxel)
    })
}

/// A creature does not cease to be solid when hidden from the player.
/// Admission and trusted-load checking share the continuous body footprint.
pub(crate) fn first_player_temple_caste_collision(
    registries: &Registries,
    state: &AppState,
    body: PlayerBodyState,
) -> Option<VoxelCoord> {
    let locomotion = registries.survival().physiology().locomotion();
    first_player_body_collision_where(body, locomotion, |voxel| {
        crate::kobolds::temple_caste_occupies_voxel(registries, state, voxel)
    })
}

/// Local horizontal bounds of one vertically full-height collision prism.
/// Rectangular horizontal footprint of a full-height colliding member.
#[derive(Clone, Copy)]
pub(super) struct CellFootprint {
    pub(super) x: (i64, i64),
    pub(super) z: (i64, i64),
}

impl CellFootprint {
    pub(super) const FULL: Self = Self {
        x: (0, NANOMETERS_PER_VOXEL),
        z: (0, NANOMETERS_PER_VOXEL),
    };

    fn member(record: &StructuralElementRecord) -> Option<Self> {
        if record.geometry().covers_horizontal_footprint() {
            Some(Self::FULL)
        } else {
            record
                .partial_horizontal_offsets()
                .map(|[x, z]| Self { x, z })
        }
    }

    /// Compare half-open body and prism intervals without world-coordinate
    /// multiplication overflow, including negative voxels.
    pub(super) fn overlaps_axis(
        (low, high): (i64, i64),
        center: i64,
        width: i64,
        cell: i64,
    ) -> bool {
        let origin = i128::from(cell) * i128::from(NANOMETERS_PER_VOXEL);
        let lower = i128::from(center) - i128::from(width / 2);
        let upper = lower + i128::from(width);
        lower < origin + i128::from(high) && upper > origin + i128::from(low)
    }

    pub(super) fn overlaps_body(
        self,
        body: PlayerBodyState,
        locomotion: LocomotionDefinition,
        voxel: VoxelCoord,
    ) -> bool {
        let Some(width) = length_nanometers(locomotion.body_width()) else {
            return true;
        };
        let foot = body.foot_position();
        Self::overlaps_axis(self.x, foot.x_nanometers(), width, voxel.x())
            && Self::overlaps_axis(self.z, foot.z_nanometers(), width, voxel.z())
    }
}

fn structure_collision_footprint(state: &AppState, voxel: VoxelCoord) -> Option<CellFootprint> {
    if !state.world().has_generated_terrain_at(voxel) {
        return None;
    }
    embodied_collision_footprint(state, voxel)
}

fn embodied_collision_footprint(state: &AppState, voxel: VoxelCoord) -> Option<CellFootprint> {
    // Walls have exclusive cell custody. Other collision footprints are
    // nested full cells and centered squares, even at authored joints.
    state
        .structures()
        .elements_covering(voxel)
        .filter(|member| !member.embodied_material().is_empty())
        .filter_map(CellFootprint::member)
        .max_by_key(|shape| i128::from(shape.x.1 - shape.x.0) * i128::from(shape.z.1 - shape.z.0))
}

/// Full cells and authored upright prisms are solid to a continuous
/// player body in generated terrain. Inert plans remain non-colliding.
pub(crate) fn first_player_structure_collision(
    registries: &Registries,
    state: &AppState,
    body: PlayerBodyState,
) -> Option<VoxelCoord> {
    let locomotion = registries.survival().physiology().locomotion();
    first_player_body_collision_where(body, locomotion, |voxel| {
        structure_collision_footprint(state, voxel)
            .is_some_and(|shape| shape.overlaps_body(body, locomotion, voxel))
    })
}

fn structure_blocks_player_cell(state: &AppState, voxel: VoxelCoord) -> bool {
    state.world().has_generated_terrain_at(voxel) && state.structures().blocks_full_cell(voxel)
}

pub(crate) fn first_player_body_collision_in_chunk(
    registry: &WorldRegistry,
    state: &AppState,
    chunk: &WorldChunk,
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> Option<VoxelCoord> {
    first_player_body_collision_where(body, locomotion, |voxel| {
        ChunkCoord::containing(voxel) == chunk.coord()
            && (!(WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE).contains(&voxel.y())
                || block_is_solid(registry, chunk.block_at(voxel))
                || embodied_collision_footprint(state, voxel)
                    .is_some_and(|shape| shape.overlaps_body(body, locomotion, voxel)))
    })
}

/// Physical intersection of a proposed full-cell member and the continuous player body.
/// Pre-generation authored traversal graphs have no voxel collision authority.
pub(crate) fn first_player_body_overlap_with_bounds(
    registries: &Registries,
    state: &AppState,
    bounds: VoxelBounds,
) -> Option<VoxelCoord> {
    let body = state.logistics().player()?.body();
    let locomotion = registries.survival().physiology().locomotion();
    first_player_body_collision_where(body, locomotion, |voxel| {
        state.world().has_generated_terrain_at(voxel) && bounds.has_voxel(voxel)
    })
}

/// Proposed member collision, before any material has been transferred.
pub(crate) fn first_player_body_overlap_with_member(
    registries: &Registries,
    state: &AppState,
    member: &StructuralElementRecord,
) -> Option<VoxelCoord> {
    let shape = CellFootprint::member(member)?;
    let body = state.logistics().player()?.body();
    let locomotion = registries.survival().physiology().locomotion();
    first_player_body_collision_where(body, locomotion, |voxel| {
        state.world().has_generated_terrain_at(voxel)
            && member.bounds().has_voxel(voxel)
            && shape.overlaps_body(body, locomotion, voxel)
    })
}

pub(crate) fn player_body_occupies_voxel(
    registries: &Registries,
    state: &AppState,
    voxel: VoxelCoord,
) -> bool {
    let Some(player) = state.logistics().player().copied() else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    let Some((min_x, max_x, min_y, max_y, min_z, max_z)) =
        player_body_voxel_bounds(player.body(), locomotion)
    else {
        // Unrepresentable continuous geometry cannot authorize a free cell.
        return true;
    };
    (min_x..=max_x).contains(&voxel.x())
        && (min_y..=max_y).contains(&voxel.y())
        && (min_z..=max_z).contains(&voxel.z())
}

pub(super) fn first_player_body_collision_where(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
    mut collides: impl FnMut(VoxelCoord) -> bool,
) -> Option<VoxelCoord> {
    let (min_x, max_x, min_y, max_y, min_z, max_z) = player_body_voxel_bounds(body, locomotion)?;
    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let voxel = VoxelCoord::new(x, y, z);
                if collides(voxel) {
                    return Some(voxel);
                }
            }
        }
    }
    None
}

/// The same exact occupied voxel envelope drives player/world collision and
/// actor/structure overlap. Keeping it shared prevents stance or face-rounding
/// differences from making a blocking voxel appear unoccupied to another owner.
fn player_body_voxel_bounds(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> Option<(i64, i64, i64, i64, i64, i64)> {
    let (min_x, max_x, min_z, max_z) = horizontal_voxel_bounds(body, locomotion)?;
    let foot_y = body.foot_position().y_nanometers();
    let height = length_nanometers(body_height(locomotion, body.stance()))?;
    let top_inclusive = foot_y.checked_add(height)?.checked_sub(1)?;
    Some((
        min_x,
        max_x,
        foot_y.div_euclid(NANOMETERS_PER_VOXEL),
        top_inclusive.div_euclid(NANOMETERS_PER_VOXEL),
        min_z,
        max_z,
    ))
}

pub(super) const fn body_height(
    locomotion: LocomotionDefinition,
    stance: PlayerStance,
) -> crate::core::quantity::Length {
    match stance {
        PlayerStance::Standing => locomotion.standing_height(),
        PlayerStance::Crouching => locomotion.crouching_height(),
    }
}

/// All movement axes, standing clearance and grounding share solid-cell authority.
/// Concealed temple residents remain physical obstacles just like generated rock.
/// Small opening residents are contact targets rather than full-cube walls:
/// same-cell melee and den-custody recovery must remain possible. Their patrol
/// separately avoids entering the larger player's occupied footprint.
pub(super) fn player_motion_footprint(
    registries: &Registries,
    state: &AppState,
    voxel: VoxelCoord,
) -> Option<CellFootprint> {
    if crate::kobolds::temple_caste_occupies_voxel(registries, state, voxel) {
        Some(CellFootprint::FULL)
    } else {
        player_fixed_footprint(registries, state, voxel)
    }
}

pub(super) fn player_fixed_footprint(
    registries: &Registries,
    state: &AppState,
    voxel: VoxelCoord,
) -> Option<CellFootprint> {
    if world_cell_blocks_motion(registries.world(), state.world(), voxel) {
        Some(CellFootprint::FULL)
    } else {
        structure_collision_footprint(state, voxel)
    }
}

pub(super) fn body_cell_blocks_motion(
    registries: &Registries,
    state: &AppState,
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
    voxel: VoxelCoord,
) -> bool {
    player_motion_footprint(registries, state, voxel)
        .is_some_and(|shape| shape.overlaps_body(body, locomotion, voxel))
}

/// Terrain, standing trunks and embodied structures remain in place between
/// neutral control frames. Moving temple residents collide with the player,
/// but must not be accepted as a permanent floor for scheduled attention work.
pub(in crate::logistics) fn player_cell_has_fixed_support(
    registries: &Registries,
    state: &AppState,
    voxel: VoxelCoord,
) -> bool {
    world_cell_blocks_motion(registries.world(), state.world(), voxel)
        || structure_blocks_player_cell(state, voxel)
}

fn block_is_solid(registry: &WorldRegistry, state: crate::world::BlockStateId) -> bool {
    registry
        .block_for_state(state)
        .is_some_and(|block| block.collision() == BlockCollisionShape::FullCube)
}

/// Collision authority is the same on every movement axis: unknown cells are never air.
/// The separate player-admission query checks whether a chunk is generated before using this.
pub(super) fn world_cell_blocks_motion(
    registry: &WorldRegistry,
    world: &WorldState,
    voxel: VoxelCoord,
) -> bool {
    world
        .full_cell_collision_at(registry, voxel)
        .unwrap_or(true)
}

pub(super) fn horizontal_voxel_bounds(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> Option<(i64, i64, i64, i64)> {
    let width = length_nanometers(locomotion.body_width())?;
    let half = width / 2;
    let position = body.foot_position();
    let min_x_nm = position.x_nanometers().checked_sub(half)?;
    let max_x_nm = position.x_nanometers().checked_add(width - half)?;
    let min_z_nm = position.z_nanometers().checked_sub(half)?;
    let max_z_nm = position.z_nanometers().checked_add(width - half)?;
    let max_x_inclusive = max_x_nm.checked_sub(1)?;
    let max_z_inclusive = max_z_nm.checked_sub(1)?;
    Some((
        min_x_nm.div_euclid(NANOMETERS_PER_VOXEL),
        max_x_inclusive.div_euclid(NANOMETERS_PER_VOXEL),
        min_z_nm.div_euclid(NANOMETERS_PER_VOXEL),
        max_z_inclusive.div_euclid(NANOMETERS_PER_VOXEL),
    ))
}

pub(super) fn horizontal_chunks_generated(
    world: &WorldState,
    bounds: (i64, i64, i64, i64),
) -> bool {
    let (min_x, max_x, min_z, max_z) = bounds;
    for z in min_z..=max_z {
        for x in min_x..=max_x {
            if world
                .get_chunk(ChunkCoord::containing(VoxelCoord::new(x, 0, z)))
                .is_none()
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn length_nanometers(length: crate::core::quantity::Length) -> Option<i64> {
    i64::try_from(u128::from(length.micrometers()).checked_mul(NANOMETERS_PER_MICROMETER as u128)?)
        .ok()
}

#[cfg(test)]
#[path = "collision_tests.rs"]
mod tests;
