//! Bounded observation of existing, exposed mineral-bearing terrain cells.

use crate::content::{FORM_CHIP, FORM_ORE, MATERIAL_STONE};
use crate::core::state::AppState;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::{CubeFace, VoxelBounds, VoxelCoord};
use crate::survival::Vitality;
use crate::world::{
    BlockStateId, CHUNK_SIDE, SECTION_SIDE, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldChunk,
    WorldSection,
};

use super::{clear_landmark_ray, landmark_cell_is_lit, player_eye_origin};

const MINERAL_SIGHT_RADIUS: i64 = 12;
const MINERAL_SIGHT_HEIGHT: i64 = 6;

fn mineral_commodity(registries: &Registries, block: BlockStateId) -> Option<CommodityKey> {
    let commodity = registries
        .world()
        .block_for_state(block)?
        .excavation()?
        .fragmented_commodity();
    (commodity.form() == FORM_ORE).then_some(commodity)
}

fn sight_bounds(from: VoxelCoord, radius: i64, height: i64) -> Option<VoxelBounds> {
    VoxelBounds::new(
        VoxelCoord::new(
            from.x().saturating_sub(radius),
            from.y().saturating_sub(height).max(WORLD_MIN_Y),
            from.z().saturating_sub(radius),
        ),
        VoxelCoord::new(
            from.x().saturating_add(radius + 1),
            from.y()
                .saturating_add(height + 1)
                .min(WORLD_MAX_Y_EXCLUSIVE),
            from.z().saturating_add(radius + 1),
        ),
    )
    .ok()
}

fn mineral_cells(
    registries: &Registries,
    state: &AppState,
    bounds: VoxelBounds,
) -> Vec<(VoxelCoord, CommodityKey)> {
    let mut cells = Vec::new();
    for chunk in state.world().chunks_intersecting_horizontal_bounds(bounds) {
        for section in chunk.sections() {
            collect_section_minerals(registries, chunk, section, bounds, &mut cells);
        }
    }
    cells
}

fn collect_section_minerals(
    registries: &Registries,
    chunk: &WorldChunk,
    section: &WorldSection,
    bounds: VoxelBounds,
    cells: &mut Vec<(VoxelCoord, CommodityKey)>,
) {
    let min = bounds.min();
    let max = bounds.max_exclusive();
    let Some((x, z)) = chunk.coord().bounded_world_origin() else {
        return;
    };
    let bottom = section.y() * SECTION_SIDE as i64;
    let start_y = bottom.max(min.y());
    let end_y = (bottom + SECTION_SIDE as i64).min(max.y());
    if start_y >= end_y
        || !section
            .palette()
            .iter()
            .any(|&block| mineral_commodity(registries, block).is_some())
    {
        return;
    }
    for y in start_y..end_y {
        for z in z.max(min.z())..z.saturating_add(CHUNK_SIDE as i64).min(max.z()) {
            for x in x.max(min.x())..x.saturating_add(CHUNK_SIDE as i64).min(max.x()) {
                let voxel = VoxelCoord::new(x, y, z);
                if let Some(commodity) = mineral_commodity(registries, chunk.block_at(voxel)) {
                    cells.push((voxel, commodity));
                }
            }
        }
    }
}

/// Nearest visible terrain cell that can supply ordinary quarry fragments.
/// This bounded query never reports a reserve, grants excavation range or
/// treats an occluded block as an exposed face.
pub fn nearest_visible_quarry_face(
    registries: &Registries,
    state: &AppState,
) -> Option<VoxelCoord> {
    let from = state.player_observation_position()?;
    let bounds = sight_bounds(from, MINERAL_SIGHT_RADIUS, MINERAL_SIGHT_HEIGHT)?;
    let eye = super::player_eye_position(registries, state)?;
    let mut candidates = quarry_candidates(registries, state, bounds);
    candidates.sort_unstable_by_key(|site| {
        (
            from.x().abs_diff(site.x()) + from.y().abs_diff(site.y()) + from.z().abs_diff(site.z()),
            *site,
        )
    });
    candidates.into_iter().find(|target| {
        clear_landmark_ray(registries, state, eye, *target, |face| {
            face.and_then(|face| face.adjacent_voxel(*target))
                .is_some_and(|outside| landmark_cell_is_lit(registries, state, outside))
        })
    })
}

fn quarry_candidates(
    registries: &Registries,
    state: &AppState,
    bounds: VoxelBounds,
) -> Vec<VoxelCoord> {
    let min = bounds.min();
    let max = bounds.max_exclusive();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_CHIP);
    let mut candidates = Vec::new();
    for y in min.y()..max.y() {
        for z in min.z()..max.z() {
            for x in min.x()..max.x() {
                let site = VoxelCoord::new(x, y, z);
                if state
                    .world()
                    .block_at(site)
                    .and_then(|block| registries.world().block_for_state(block)?.excavation())
                    .is_some_and(|excavation| excavation.fragmented_commodity() == stone)
                    && has_open_quarry_face(state, site)
                {
                    candidates.push(site);
                }
            }
        }
    }
    candidates
}

fn has_open_quarry_face(state: &AppState, site: VoxelCoord) -> bool {
    [
        CubeFace::Top,
        CubeFace::Bottom,
        CubeFace::North,
        CubeFace::South,
        CubeFace::East,
        CubeFace::West,
    ]
    .into_iter()
    .filter_map(|face| face.adjacent_voxel(site))
    .any(|outside| state.world().block_at(outside) == Some(BlockStateId::AIR))
}

/// Identify visibly illuminated ore-bearing block faces, not inferred deposits.
/// Neither buried cells, ungenerated terrain, grade nor remaining mass is disclosed.
pub fn available_visible_mineral_faces(
    registries: &Registries,
    state: &AppState,
) -> Vec<(VoxelCoord, CommodityKey)> {
    visible_mineral_faces(
        registries,
        state,
        MINERAL_SIGHT_RADIUS,
        MINERAL_SIGHT_HEIGHT,
    )
}

/// Deliberate terrain scan, using the same landscape horizon as other distant
/// landmarks and a taller window for cliffs. Never called by every travel
/// step. It inspects only materialized cells with a lit, unobstructed ray.
pub fn scan_visible_mineral_faces(
    registries: &Registries,
    state: &AppState,
) -> Vec<(VoxelCoord, CommodityKey)> {
    visible_mineral_faces(
        registries,
        state,
        i64::from(super::LANDMARK_SIGHT_HORIZONTAL_RADIUS),
        16,
    )
}

fn visible_mineral_faces(
    registries: &Registries,
    state: &AppState,
    radius: i64,
    height: i64,
) -> Vec<(VoxelCoord, CommodityKey)> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    if !state
        .survival()
        .player()
        .is_some_and(|player| player.vitality() != Vitality::ZERO)
    {
        return Vec::new();
    }
    let Some(bounds) = sight_bounds(player.position(), radius, height) else {
        return Vec::new();
    };
    let Ok(eye) = player_eye_origin(
        player.body().foot_position(),
        player.body().stance(),
        registries.survival().physiology().locomotion(),
    ) else {
        return Vec::new();
    };
    mineral_cells(registries, state, bounds)
        .into_iter()
        .filter(|(target, _)| {
            clear_landmark_ray(registries, state, eye, *target, |face| {
                face.and_then(|face| face.adjacent_voxel(*target))
                    .is_some_and(|outside| landmark_cell_is_lit(registries, state, outside))
            })
        })
        .collect()
}
