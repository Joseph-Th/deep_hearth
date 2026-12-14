//! Windborne food cues through bounded, physically open generated terrain.
//!
//! Unlike short-range sight, a scent can follow an air detour around a trunk.
//! It never supplies remote coordinates, exact material custody, or freshness.

use std::collections::VecDeque;

use crate::content::{MATERIAL_BERRIES, MATERIAL_WILD_NUTS};
use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::surface::SurfaceResourceKind;
use crate::survival::{FoodFreshness, Vitality, assess_surface_food_freshness};

use super::weather::{REGION_SIDE_VOXELS, local_airflow_at};
use super::{BlockCollisionShape, WindCondition, WindDirection, assess_player_weather};

const MAX_AIR_STEPS: u8 = 8;
// Bound candidate checks per traversed edge, independently of the physical reach.
const MAX_PRUNED_SOURCES: usize = 8;
const CALM_AIR_STEPS: u8 = 3;
/// Odor immediately around a source disperses through open air even upwind.
/// Beyond this local envelope, only the directional wind plume is detectable.
const LOCAL_DIFFUSION_STEPS: u8 = 2;
const BREEZE_AIR_STEPS: u8 = 6;
const MAX_VERTICAL_DEVIATION: u64 = 2;
const STRONG_SCENT_STEPS: u8 = 4;
const DISTINCT_SOURCE_MASS_MG: u64 = 250_000;
const AIR_SIDE: usize = MAX_AIR_STEPS as usize * 2 + 1;
const AIR_HEIGHT: usize = MAX_VERTICAL_DEVIATION as usize * 2 + 1;
const AIR_VISITED_WORDS: usize = (AIR_SIDE * AIR_SIDE * AIR_HEIGHT).div_ceil(64);

/// The breadth-first search cannot leave its fixed, observer-relative
/// air envelope. A small stack bitmap tracks both open and blocked cells
/// without allocating or comparing ordered voxel keys for each visited edge.
struct VisitedAir {
    origin: VoxelCoord,
    words: [u64; AIR_VISITED_WORDS],
}

impl VisitedAir {
    fn new(origin: VoxelCoord) -> Self {
        let mut visited = Self {
            origin,
            words: [0; AIR_VISITED_WORDS],
        };
        visited.insert(origin);
        visited
    }

    /// Insert one checked, in-envelope neighbor. The caller bounds horizontal
    /// displacement by the search depth and vertical displacement explicitly.
    fn insert(&mut self, voxel: VoxelCoord) -> bool {
        let x = (voxel.x() - self.origin.x() + i64::from(MAX_AIR_STEPS)) as usize;
        let y = (voxel.y() - self.origin.y() + MAX_VERTICAL_DEVIATION as i64) as usize;
        let z = (voxel.z() - self.origin.z() + i64::from(MAX_AIR_STEPS)) as usize;
        debug_assert!(x < AIR_SIDE && z < AIR_SIDE && y < AIR_HEIGHT);
        let index = (x * AIR_HEIGHT + y) * AIR_SIDE + z;
        let word = &mut self.words[index / 64];
        let bit = 1 << (index % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

fn scent_reach(wind: WindCondition) -> u8 {
    match wind {
        WindCondition::Calm => CALM_AIR_STEPS,
        WindCondition::Breeze => BREEZE_AIR_STEPS,
        WindCondition::Gusting => MAX_AIR_STEPS,
    }
}

/// General character of a plant smell. No source identity or position is disclosed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForageScentKind {
    SweetFruit,
    WildNuts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ForageScentIntensity {
    Faint,
    Distinct,
}

/// One player's ambiguous sensory clue. Several physical patches of the
/// same kind contribute to a single cue; it is never a remote resource handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForageScent {
    kind: ForageScentKind,
    intensity: ForageScentIntensity,
}

impl ForageScent {
    #[must_use]
    pub const fn kind(self) -> ForageScentKind {
        self.kind
    }

    #[must_use]
    pub const fn intensity(self) -> ForageScentIntensity {
        self.intensity
    }
}

fn passable_air(registries: &Registries, state: &AppState, at: VoxelCoord) -> bool {
    !state.structures().blocks_full_cell(at)
        && state.world().tree_trunk_at(at).is_none()
        && state
            .world()
            .block_at(at)
            .and_then(|state_id| registries.world().block_for_state(state_id))
            .is_some_and(|block| block.collision() == BlockCollisionShape::Empty)
}

fn fresh_scent_kind(
    registries: &Registries,
    state: &AppState,
    resource: &crate::surface::SurfaceResourceRecord,
) -> Option<ForageScentKind> {
    if resource.kind() != SurfaceResourceKind::Opportunity {
        return None;
    }
    let kind = match resource.commodity().material() {
        MATERIAL_BERRIES => ForageScentKind::SweetFruit,
        MATERIAL_WILD_NUTS => ForageScentKind::WildNuts,
        _ => return None,
    };
    matches!(
        assess_surface_food_freshness(registries, resource, state.tick()),
        Some(FoodFreshness::Fresh { .. })
    )
    .then_some(kind)
}

/// Collect only indexed fresh sources inside the maximum search envelope.
/// A dense source set or unrepresentable half-open box retains the unrestricted
/// bounded air search; neither can conceal a possible scent.
fn scent_candidates(
    registries: &Registries,
    state: &AppState,
    observer: VoxelCoord,
) -> Option<Vec<VoxelCoord>> {
    let radius = i64::from(MAX_AIR_STEPS);
    let vertical = MAX_VERTICAL_DEVIATION as i64;
    let limits = (
        observer.x().checked_sub(radius),
        observer.y().checked_sub(vertical),
        observer.z().checked_sub(radius),
        observer.x().checked_add(radius + 1),
        observer.y().checked_add(vertical + 1),
        observer.z().checked_add(radius + 1),
    );
    let (Some(min_x), Some(min_y), Some(min_z), Some(max_x), Some(max_y), Some(max_z)) = limits
    else {
        return None;
    };
    let bounds = VoxelBounds::new(
        VoxelCoord::new(min_x, min_y, min_z),
        VoxelCoord::new(max_x, max_y, max_z),
    )
    .ok()?;
    let mut positions = Vec::new();
    for resource in state.surface().available_resources_in_bounds(bounds) {
        if !super::within_manhattan_reach(observer, resource.position(), u64::from(MAX_AIR_STEPS))
            || positions.contains(&resource.position())
            || fresh_scent_kind(registries, state, resource).is_none()
        {
            continue;
        }
        // Sparse sources benefit most from pruning. Do not collect or sort
        // every patch in a dense garden just to fall back to ordinary search.
        if positions.len() == MAX_PRUNED_SOURCES {
            return None;
        }
        positions.push(resource.position());
    }
    Some(positions)
}

/// A face-connected route cannot be shorter than its Manhattan distance.
/// The bound only discards impossible paths; it never establishes visibility.
fn can_reach_candidate(
    candidates: Option<&[VoxelCoord]>,
    position: VoxelCoord,
    remaining: u8,
) -> bool {
    candidates.is_none_or(|positions| {
        positions
            .iter()
            .any(|target| super::within_manhattan_reach(position, *target, u64::from(remaining)))
    })
}

fn scent_reaches_player(
    source: VoxelCoord,
    player: VoxelCoord,
    wind_direction: Option<WindDirection>,
    air_steps: u8,
) -> bool {
    // Local diffusion is not a long-distance wind clue. Never make food
    // one or two open-air steps away inexplicably odorless on its upwind side.
    if air_steps <= LOCAL_DIFFUSION_STEPS {
        return true;
    }
    let Some(direction) = wind_direction else {
        return air_steps <= CALM_AIR_STEPS;
    };
    let (wx, wz) = direction.delta();
    // Relative axes are differences of signed voxel coordinates. Use i128 to
    // prevent extreme world positions from overflowing a weather query.
    let dx = i128::from(player.x()) - i128::from(source.x());
    let dz = i128::from(player.z()) - i128::from(source.z());
    let along = dx * i128::from(wx) + dz * i128::from(wz);
    let across = (dx * i128::from(wz) - dz * i128::from(wx)).abs();
    // The downwind fan widens by one cell for every two along-wind steps.
    // A calm day has a short local scent, but an upwind long-distance player
    // never receives a source's hidden coordinates by searching every chunk.
    along >= 0 && across <= (along / 2 + 1)
}

fn live_food_scent(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
    distance: u8,
    observer: VoxelCoord,
) -> impl Iterator<Item = ForageScent> {
    let mut airflow = None;
    state
        .surface()
        .available_resources_at(Some(position))
        .filter_map(move |resource| {
            let kind = fresh_scent_kind(registries, state, resource)?;
            // Every source can diffuse through the first two open steps,
            // regardless of its weather or sky exposure. Only longer routes
            // need to resolve the source-local wind and its upwind inlet.
            if distance > LOCAL_DIFFUSION_STEPS {
                let (reach, direction) = *airflow.get_or_insert_with(|| {
                    local_airflow_at(registries, state, position, state.tick())
                        .map_or((LOCAL_DIFFUSION_STEPS, None), |weather| {
                            (scent_reach(weather.wind()), weather.wind_direction())
                        })
                });
                if distance > reach
                    || !scent_reaches_player(position, observer, direction, distance)
                {
                    return None;
                }
            }
            Some(ForageScent {
                kind,
                intensity: if distance <= STRONG_SCENT_STEPS
                    && resource.remaining_mass().milligrams() >= DISTINCT_SOURCE_MASS_MG
                {
                    ForageScentIntensity::Distinct
                } else {
                    ForageScentIntensity::Faint
                },
            })
        })
}

/// Current sensory cues from living, finite, unspoiled food patches.
///
/// A bounded search follows at most eight face-connected open voxels in
/// generated terrain, including around full-cell walls and trees. Unknown
/// chunks are opaque; no global forage lookup, terrain creation, or retained
/// discovery flag is involved. Wind direction gates distant scent and its
/// strength changes with distance and depletion. Returns at most two
/// category-level clues, never source positions or IDs.
#[must_use]
pub fn assess_player_forage_scents(registries: &Registries, state: &AppState) -> Vec<ForageScent> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    if state
        .survival()
        .player()
        .is_none_or(|survival| survival.vitality() == Vitality::ZERO)
    {
        return Vec::new();
    }
    let start = player.position();
    // Empty clearings need neither a weather lookup nor bounded air traversal.
    let candidates = scent_candidates(registries, state, start);
    if candidates.as_ref().is_some_and(Vec::is_empty) {
        return Vec::new();
    }
    let Some(weather) = assess_player_weather(registries, state) else {
        return Vec::new();
    };
    if !passable_air(registries, state, start) {
        return Vec::new();
    }
    // A source up to eight air steps away can have a different front near a
    // regional border. Elsewhere the observer's shorter range remains exact.
    let near_frontier = [start.x(), start.z()].into_iter().any(|axis| {
        let within_region = axis.rem_euclid(REGION_SIDE_VOXELS);
        within_region < i64::from(MAX_AIR_STEPS)
            || within_region >= REGION_SIDE_VOXELS - i64::from(MAX_AIR_STEPS)
    });
    let reach = if near_frontier {
        MAX_AIR_STEPS
    } else {
        scent_reach(weather.wind())
    };
    search_air(registries, state, start, reach, candidates)
}

fn search_air(
    registries: &Registries,
    state: &AppState,
    start: VoxelCoord,
    reach: u8,
    mut candidates: Option<Vec<VoxelCoord>>,
) -> Vec<ForageScent> {
    debug_assert!(reach <= MAX_AIR_STEPS);
    let mut visited = VisitedAir::new(start);
    let mut queue = VecDeque::from([(start, 0u8)]);
    let mut best: [Option<ForageScentIntensity>; 2] = [None, None];
    while let Some((voxel, steps)) = queue.pop_front() {
        if !can_reach_candidate(candidates.as_deref(), voxel, reach - steps) {
            continue;
        }
        // BFS reaches a source on its shortest open route. A longer path
        // cannot improve its wind admission or strength. Remove the source
        // from future search bounds once its actual scent has been assessed.
        let at_source = candidates.as_mut().is_none_or(|positions| {
            if let Some(index) = positions.iter().position(|&position| position == voxel) {
                positions.swap_remove(index);
                true
            } else {
                false
            }
        });
        if at_source {
            for scent in live_food_scent(registries, state, voxel, steps, start) {
                let index = match scent.kind {
                    ForageScentKind::SweetFruit => 0,
                    ForageScentKind::WildNuts => 1,
                };
                best[index] =
                    Some(best[index].map_or(scent.intensity, |old| old.max(scent.intensity)));
            }
        }
        // Both source categories already have the strongest possible cue.
        // Further air traversal cannot improve either player-facing observation.
        if best == [Some(ForageScentIntensity::Distinct); 2] {
            break;
        }
        if candidates.as_ref().is_some_and(Vec::is_empty) {
            break;
        }
        if steps == reach {
            continue;
        }
        for (dx, dy, dz) in [
            (1, 0, 0),
            (-1, 0, 0),
            (0, 0, 1),
            (0, 0, -1),
            (0, 1, 0),
            (0, -1, 0),
        ] {
            let (Some(x), Some(y), Some(z)) = (
                voxel.x().checked_add(dx),
                voxel.y().checked_add(dy),
                voxel.z().checked_add(dz),
            ) else {
                continue;
            };
            let neighbor = VoxelCoord::new(x, y, z);
            if start.y().abs_diff(y) > MAX_VERTICAL_DEVIATION
                || !can_reach_candidate(candidates.as_deref(), neighbor, reach - steps - 1)
                || !visited.insert(neighbor)
                || !passable_air(registries, state, neighbor)
            {
                continue;
            }
            queue.push_back((neighbor, steps + 1));
        }
    }
    [
        (ForageScentKind::SweetFruit, best[0]),
        (ForageScentKind::WildNuts, best[1]),
    ]
    .into_iter()
    .filter_map(|(kind, intensity)| intensity.map(|intensity| ForageScent { kind, intensity }))
    .collect()
}

#[cfg(test)]
#[path = "forage_scent_tests.rs"]
mod tests;
