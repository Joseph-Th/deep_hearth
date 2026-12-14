//! Renderer-neutral local illumination derived from finite located energy stores.

use std::collections::{BTreeSet, VecDeque};

use crate::core::arithmetic::checked_mul_div_ceil;
use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::{CubeFace, VoxelCoord};
use crate::world::ChunkCoord;

use super::EnergyStoreId;
use super::definitions::MAX_LOCAL_LIGHT_LEVEL;

/// One currently active located local-light emitter.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalLightSourceProjection {
    store: EnergyStoreId,
    position: VoxelCoord,
    level: u8,
}

impl LocalLightSourceProjection {
    #[must_use]
    pub const fn store(self) -> EnergyStoreId {
        self.store
    }

    #[must_use]
    pub const fn position(self) -> VoxelCoord {
        self.position
    }

    #[must_use]
    pub const fn level(self) -> u8 {
        self.level
    }
}

/// Current block-aware local-light assessment at one world voxel.
///
/// This is a read model, not persisted lighting state. Environmental skylight,
/// indirect bounce, meshing, and visibility remain adapter/world concerns.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalIlluminationAssessment {
    position: VoxelCoord,
    level: u8,
    strongest_source: Option<EnergyStoreId>,
}

impl LocalIlluminationAssessment {
    #[must_use]
    pub const fn position(self) -> VoxelCoord {
        self.position
    }

    #[must_use]
    pub const fn level(self) -> u8 {
        self.level
    }

    #[must_use]
    pub const fn strongest_source(self) -> Option<EnergyStoreId> {
        self.strongest_source
    }
}

fn light_sources_at_locations<'a>(
    registries: &'a Registries,
    state: &'a AppState,
    locations: impl Iterator<Item = (EnergyStoreId, VoxelCoord)> + 'a,
) -> impl Iterator<Item = LocalLightSourceProjection> + 'a {
    locations.filter_map(move |(store, position)| {
        let record = state.energy().get_store(store).unwrap_or_else(|| {
            panic!("runtime invariant broken: located energy store disappeared")
        });
        if record.stored().is_zero() {
            return None;
        }
        let definition = registries
            .energy()
            .get_store(record.definition())
            .unwrap_or_else(|| panic!("runtime invariant broken: energy definition disappeared"));
        let maximum_level = definition.local_light_level();
        if maximum_level == 0 {
            return None;
        }
        // Only active emitters need spatial checks. Terrain can be generated
        // and structures materialized around a store, but a full-cell
        // obstacle at the emitter position must not radiate through itself.
        if !voxel_transmits_light(registries, state, position) {
            return None;
        }
        // A combustion emitter fades as its finite heat charge is spent. A smaller
        // alternative fuel charge (e.g. woodworking chips) starts dimmer instead of
        // producing a full-strength fire for a shorter, invisible burn horizon.
        // The primary authored fuel charge defines full brightness; stacked fuel
        // remains capped at that brightness. Noncombustion emitters use their capacity.
        let full_brightness_energy = definition
            .combustion_profile()
            .map_or(definition.capacity(), |profile| profile.released_energy());
        let level = checked_mul_div_ceil(
            record.stored().min(full_brightness_energy).nanojoules(),
            u128::from(maximum_level),
            full_brightness_energy.nanojoules(),
        )
        .and_then(|scaled| u8::try_from(scaled).ok())
        .unwrap_or_else(|| unreachable!("bounded finite emission fits authored light level"));
        Some(LocalLightSourceProjection {
            store,
            position,
            level,
        })
    })
}

fn active_local_light_sources<'a>(
    registries: &'a Registries,
    state: &'a AppState,
) -> impl Iterator<Item = LocalLightSourceProjection> + 'a {
    light_sources_at_locations(
        registries,
        state,
        state.logistics().energy_store_locations(),
    )
}

/// Projects every currently active located local-light emitter in stable store-ID order.
///
/// The projection is read-only and contains presentation facts only. It does not grant energy,
/// logistics, interaction, or visibility authority.
#[must_use]
pub fn project_local_light_sources(
    registries: &Registries,
    state: &AppState,
) -> Vec<LocalLightSourceProjection> {
    active_local_light_sources(registries, state).collect()
}

/// Project only emitters inside the requested drawable columns. Reuse the
/// exact finite-light eligibility and level calculation used by global queries.
pub(crate) fn project_local_light_sources_in_chunks(
    registries: &Registries,
    state: &AppState,
    chunks: &[ChunkCoord],
) -> Vec<LocalLightSourceProjection> {
    light_sources_at_locations(
        registries,
        state,
        state
            .logistics()
            .energy_store_locations_in_chunks(chunks)
            .into_iter(),
    )
    .collect()
}

/// Returns current bounded local illumination from nonempty located authored light sources.
///
/// Burning sources dim with remaining finite energy relative to their authored primary fuel
/// charge, so smaller alternative fuel and approaching burnout have observable consequences.
/// Source levels fall by one per face-adjacent non-opaque voxel. Opaque blocks and missing
/// terrain on a locally generated route stop propagation; ungenerated opening space
/// remains traversable until terrain is actually generated there. Materialized
/// full-footprint structural walls block both kinds of routes.
/// A verified clear shortest route needs no flood search; an obstructed probe
/// falls back to the exact bounded graph search, including alternate routes.
/// Overlapping sources use the strongest current contribution; equal
/// contributions retain the lowest stable store ID because logistics iterates locations in
/// store-ID order.
pub fn assess_local_illumination(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> LocalIlluminationAssessment {
    let mut level = 0_u8;
    let mut strongest_source = None;
    // An opaque destination cannot receive light from any source. Check once
    // before searching each overlapping emitter's bounded propagation graph.
    if !voxel_transmits_light(registries, state, position) {
        return LocalIlluminationAssessment {
            position,
            level,
            strongest_source,
        };
    }
    // Authored finite light cannot influence voxels beyond its bounded radius.
    // Query location custody through its position index, not all world stores.
    let candidates = state
        .logistics()
        .energy_store_locations_near(position, MAX_LOCAL_LIGHT_LEVEL - 1);
    for source in light_sources_at_locations(registries, state, candidates.into_iter()) {
        // The Manhattan bound is optimistic: obstacles can only lower contribution.
        // Skipping equal contributions also preserves the first (lowest ID) source.
        let distance = manhattan_distance(source.position(), position);
        if u128::from(source.level()) <= distance + u128::from(level) {
            continue;
        }
        let contribution = propagated_light_level(registries, state, source, position);
        if contribution > level {
            level = contribution;
            strongest_source = Some(source.store());
        }
    }
    LocalIlluminationAssessment {
        position,
        level,
        strongest_source,
    }
}

const LIGHT_PROPAGATION_FACES: [CubeFace; 6] = [
    CubeFace::Top,
    CubeFace::Bottom,
    CubeFace::North,
    CubeFace::South,
    CubeFace::East,
    CubeFace::West,
];

fn propagated_light_level(
    registries: &Registries,
    state: &AppState,
    source: LocalLightSourceProjection,
    target: VoxelCoord,
) -> u8 {
    if source.position() == target {
        return source.level();
    }
    let distance = manhattan_distance(source.position(), target);
    if distance >= u128::from(source.level()) {
        return 0;
    }

    // Distant generated chunks cannot extinguish a local opening light.
    // Keep the constant-time falloff only within one ungenerated column,
    // where no materialized structure obstructs a shortest route.
    let locally_generated = [source.position(), target]
        .into_iter()
        .any(|position| state.world().has_generated_terrain_at(position));
    if locally_generated
        && !voxel_transmits_light_on_route(registries, state, source.position(), true)
    {
        return 0;
    }
    if !locally_generated
        && ChunkCoord::containing(source.position()) == ChunkCoord::containing(target)
        && !state
            .structures()
            .has_air_route_barrier_in_voxel_box(source.position(), target)
    {
        return source.level()
            - u8::try_from(distance).expect("distance is below bounded source light level");
    }

    // A physically clear Manhattan-shortest route already attains the
    // maximum possible contribution. Open air needs no graph allocation.
    // A failed probe proves nothing: alternate shortest paths and longer
    // detours must still be searched with exactly the same occlusion rules.
    if clear_shortest_light_route(
        registries,
        state,
        source.position(),
        target,
        locally_generated,
    ) {
        return source.level()
            - u8::try_from(distance).expect("distance is below bounded source light level");
    }
    search_light_detours(registries, state, source, target, locally_generated)
}

/// Check one shortest route without guessing that the rest of the box is
/// transparent. Moving toward the target cannot overflow a coordinate.
fn clear_shortest_light_route(
    registries: &Registries,
    state: &AppState,
    mut position: VoxelCoord,
    target: VoxelCoord,
    locally_generated: bool,
) -> bool {
    while position != target {
        let toward = |a: i64, b: i64| {
            a + match a.cmp(&b) {
                std::cmp::Ordering::Less => 1,
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => -1,
            }
        };
        let adjacent = if position.y() != target.y() {
            VoxelCoord::new(position.x(), toward(position.y(), target.y()), position.z())
        } else if position.x() != target.x() {
            VoxelCoord::new(toward(position.x(), target.x()), position.y(), position.z())
        } else {
            VoxelCoord::new(position.x(), position.y(), toward(position.z(), target.z()))
        };
        if state
            .structures()
            .blocks_gate_center_edge(position, adjacent)
            || !voxel_transmits_light_on_route(registries, state, adjacent, locally_generated)
        {
            return false;
        }
        position = adjacent;
    }
    true
}

fn search_light_detours(
    registries: &Registries,
    state: &AppState,
    source: LocalLightSourceProjection,
    target: VoxelCoord,
    locally_generated: bool,
) -> u8 {
    // Breadth-first discovery visits each cell by its shortest path, hence its
    // strongest contribution. No per-cell level map or repeat relaxation is needed.
    let mut visited = BTreeSet::from([source.position()]);
    let mut frontier = VecDeque::from([(source.position(), source.level())]);
    while let Some((position, level)) = frontier.pop_front() {
        if level <= 1 {
            continue;
        }
        let next_level = level - 1;
        for face in LIGHT_PROPAGATION_FACES {
            let Some(adjacent) = face.adjacent_voxel(position) else {
                continue;
            };
            // Even through completely open terrain, a ray must lose at least
            // one level per remaining Manhattan step. Do not explore branches
            // that cannot arrive with positive light at the queried cell.
            if u128::from(next_level) <= manhattan_distance(adjacent, target) {
                continue;
            }
            // Occlusion is constant throughout this read-only search. Remember
            // blocked cells as well, so another path cannot repeat their lookup.
            if state
                .structures()
                .blocks_gate_center_edge(position, adjacent)
                || !visited.insert(adjacent)
                || !voxel_transmits_light_on_route(registries, state, adjacent, locally_generated)
            {
                continue;
            }
            if adjacent == target {
                return next_level;
            }
            frontier.push_back((adjacent, next_level));
        }
    }
    0
}

pub(super) fn voxel_transmits_light(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    voxel_transmits_light_on_route(registries, state, position, false)
}

/// Missing terrain is open only on a purely ungenerated route. If either
/// endpoint is generated, unknown intervening cells remain opaque.
fn voxel_transmits_light_on_route(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
    locally_generated: bool,
) -> bool {
    if state.structures().blocks_full_cell(position)
        || state.world().tree_trunk_at(position).is_some()
    {
        return false;
    }
    match state.world().block_at(position) {
        Some(block_state) => !registries
            .world()
            .block_for_state(block_state)
            .unwrap_or_else(|| panic!("runtime invariant broken: world block state disappeared"))
            .is_opaque(),
        None => !locally_generated && !state.world().has_generated_terrain_at(position),
    }
}

fn manhattan_distance(a: VoxelCoord, b: VoxelCoord) -> u128 {
    // Three u64 coordinate differences always fit in u128.
    u128::from(a.x().abs_diff(b.x()))
        + u128::from(a.y().abs_diff(b.y()))
        + u128::from(a.z().abs_diff(b.z()))
}

#[cfg(test)]
#[path = "illumination_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "illumination_structures_tests.rs"]
mod structures_tests;
