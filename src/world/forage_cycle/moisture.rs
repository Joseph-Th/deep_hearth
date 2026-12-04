//! Bounded soil-connected moisture potential from finite natural water custody.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};

use crate::content::BLOCK_STATE_SOIL;
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::{WorldRegistry, WorldState};

/// Maximum face-connected seepage path, not an unlimited regional aquifer.
pub(in crate::world) const BASIN_ROOT_REACH_VOXELS: u64 = 12;
pub(in crate::world) const BASIN_ROOT_VERTICAL_REACH_VOXELS: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::world) enum RootMoisture {
    NoBasin,
    /// Finite basin saturation attenuated by the shortest soil path.
    Basin {
        fraction_ppm: u32,
    },
}

type SoilDistances = BTreeMap<VoxelCoord, u8>;

/// Front-local observation, not another water owner. Only nearby sources
/// requested by viable roots build a footprint; each footprint is reused
/// across roots for the duration of this immutable survey.
pub(in crate::world) struct RootMoistureSurvey {
    springs_by_x: BTreeMap<i64, BTreeMap<(i64, i64), u32>>,
    footprints: RefCell<BTreeMap<VoxelCoord, SoilDistances>>,
}

impl RootMoistureSurvey {
    pub(in crate::world) fn from_springs(
        springs: impl IntoIterator<Item = (VoxelCoord, u32)>,
    ) -> Self {
        let mut springs_by_x = BTreeMap::<i64, BTreeMap<(i64, i64), u32>>::new();
        for (position, fraction_ppm) in springs {
            springs_by_x
                .entry(position.x())
                .or_default()
                .entry((position.z(), position.y()))
                .and_modify(|wettest| *wettest = (*wettest).max(fraction_ppm))
                .or_insert(fraction_ppm);
        }
        Self {
            springs_by_x,
            footprints: RefCell::new(BTreeMap::new()),
        }
    }

    pub(in crate::world) fn observe(state: &AppState) -> Self {
        Self::from_springs(crate::fluid::root_water_sources(state))
    }

    /// Update only the water amount after a planned draw. Terrain connectivity
    /// remains immutable for the duration of this crop cycle.
    pub(in crate::world) fn record_draw(&mut self, basin: VoxelCoord, fraction_ppm: u32) {
        let entry = self
            .springs_by_x
            .get_mut(&basin.x())
            .and_then(|by_z| by_z.get_mut(&(basin.z(), basin.y())))
            .expect("selected basin belongs to the survey");
        *entry = fraction_ppm;
    }

    pub(in crate::world) fn best_at(
        &self,
        registry: &WorldRegistry,
        world: &WorldState,
        position: VoxelCoord,
    ) -> (RootMoisture, Option<VoxelCoord>) {
        let Some(full) = registry.represented_mass_for_state(BLOCK_STATE_SOIL) else {
            return (RootMoisture::NoBasin, None);
        };
        self.best_with_cost(position, |cell| soil_step_cost(registry, world, full, cell))
    }

    #[cfg(test)]
    pub(super) fn at(
        &self,
        registry: &WorldRegistry,
        world: &WorldState,
        position: VoxelCoord,
    ) -> RootMoisture {
        self.best_at(registry, world, position).0
    }

    #[cfg(test)]
    pub(super) fn at_with_soil(
        &self,
        position: VoxelCoord,
        is_soil: impl Fn(VoxelCoord) -> bool,
    ) -> RootMoisture {
        self.best_with_cost(position, |cell| is_soil(cell).then_some(1))
            .0
    }

    #[cfg(test)]
    pub(super) fn at_with_cost(
        &self,
        position: VoxelCoord,
        cost: impl Fn(VoxelCoord) -> Option<u8>,
    ) -> RootMoisture {
        self.best_with_cost(position, cost).0
    }

    /// Shared bounded topology projection for current and reconstructed soil.
    pub(in crate::world) fn best_with_cost(
        &self,
        position: VoxelCoord,
        step_cost: impl Fn(VoxelCoord) -> Option<u8>,
    ) -> (RootMoisture, Option<VoxelCoord>) {
        let Some(floor) = offset(position, 0, -1, 0) else {
            return (RootMoisture::NoBasin, None);
        };
        if step_cost(floor).is_none() {
            return (RootMoisture::NoBasin, None);
        }
        let reach = BASIN_ROOT_REACH_VOXELS as i64;
        let mut wettest = None;
        let mut footprints = self.footprints.borrow_mut();
        for (&x, by_z) in self
            .springs_by_x
            .range(position.x().saturating_sub(reach)..=position.x().saturating_add(reach))
        {
            let min_z = position.z().saturating_sub(reach);
            let max_z = position.z().saturating_add(reach);
            for (&(z, y), &fraction_ppm) in by_z.range((min_z, i64::MIN)..=(max_z, i64::MAX)) {
                if position.y().abs_diff(y) > BASIN_ROOT_VERTICAL_REACH_VOXELS
                    || position.x().abs_diff(x) + position.z().abs_diff(z) > BASIN_ROOT_REACH_VOXELS
                {
                    continue;
                }
                let basin = VoxelCoord::new(x, y, z);
                let distances = footprints
                    .entry(basin)
                    .or_insert_with(|| connected_soil(basin, &step_cost));
                if let Some(&distance) = distances.get(&floor) {
                    let potential = u64::from(fraction_ppm)
                        * (BASIN_ROOT_REACH_VOXELS + 1 - u64::from(distance))
                        / BASIN_ROOT_REACH_VOXELS;
                    // Stable spatial order breaks equal-potential ties.
                    if wettest.is_none_or(|(current, _)| potential > current) {
                        wettest = Some((potential, basin));
                    }
                }
            }
        }
        wettest.map_or((RootMoisture::NoBasin, None), |(potential, basin)| {
            (
                RootMoisture::Basin {
                    fraction_ppm: u32::try_from(potential)
                        .expect("attenuation cannot increase saturation"),
                },
                Some(basin),
            )
        })
    }
}

fn offset(cell: VoxelCoord, dx: i64, dy: i64, dz: i64) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        cell.x().checked_add(dx)?,
        cell.y().checked_add(dy)?,
        cell.z().checked_add(dz)?,
    ))
}

const FACES: [(i64, i64, i64); 6] = [
    (1, 0, 0),
    (-1, 0, 0),
    (0, -1, 0),
    (0, 1, 0),
    (0, 0, 1),
    (0, 0, -1),
];

/// Resistance is an integer path cost relative to one full soil cell.
/// Tiny remnants do not become infinite-capacity conduits just because
/// collision geometry still represents their occupied cell.
pub(in crate::world) fn soil_step_cost(
    registry: &WorldRegistry,
    world: &WorldState,
    full: Mass,
    cell: VoxelCoord,
) -> Option<u8> {
    if world.block_at(cell) != Some(BLOCK_STATE_SOIL) {
        return None;
    }
    soil_resistance(full, world.represented_mass_at(registry, cell)?)
}

pub(in crate::world) fn soil_resistance(full: Mass, remaining: Mass) -> Option<u8> {
    if remaining.is_zero() || full.is_zero() {
        return None;
    }
    let cost = full.milligrams().div_ceil(remaining.milligrams());
    (cost <= BASIN_ROOT_REACH_VOXELS).then(|| u8::try_from(cost).expect("bounded resistance"))
}

type SoilFront = BinaryHeap<Reverse<(u8, VoxelCoord)>>;

fn admit_soil_step(
    distances: &mut SoilDistances,
    queue: &mut SoilFront,
    cell: VoxelCoord,
    previous: u8,
    max_distance: u8,
    step_cost: &impl Fn(VoxelCoord) -> Option<u8>,
) {
    // Every traversable cell costs at least one. Skip a redundant terrain
    // read when the known path cannot be improved even by intact soil.
    if distances
        .get(&cell)
        .is_some_and(|&old| old <= previous.saturating_add(1))
    {
        return;
    }
    let Some(cost) = step_cost(cell).and_then(|step| previous.checked_add(step)) else {
        return;
    };
    if cost > max_distance || distances.get(&cell).is_some_and(|&old| old <= cost) {
        return;
    }
    distances.insert(cell, cost);
    queue.push(Reverse((cost, cell)));
}

fn connected_soil(
    basin: VoxelCoord,
    step_cost: &impl Fn(VoxelCoord) -> Option<u8>,
) -> SoilDistances {
    // Water contacts the floor and four banks, never the air above it.
    let contacts = FACES
        .into_iter()
        .filter(|&(_, dy, _)| dy <= 0)
        .filter_map(|(dx, dy, dz)| offset(basin, dx, dy, dz));
    walk_connected_soil(
        contacts,
        basin.y().saturating_sub(1),
        BASIN_ROOT_REACH_VOXELS as u8,
        step_cost,
    )
}

/// Fungi extend a bounded network from their actual root floor, not from
/// every neighboring air or rock cell. This reuses the hydraulic path cost
/// and face-connected traversal rather than inventing a second soil model.
pub(in crate::world) fn rooted_soil_footprint(
    root: VoxelCoord,
    reach: u8,
    step_cost: &impl Fn(VoxelCoord) -> Option<u8>,
) -> BTreeMap<VoxelCoord, u8> {
    walk_connected_soil(
        offset(root, 0, -1, 0),
        root.y().saturating_sub(1),
        reach,
        step_cost,
    )
}

fn walk_connected_soil(
    contacts: impl IntoIterator<Item = VoxelCoord>,
    floor_y: i64,
    max_distance: u8,
    step_cost: &impl Fn(VoxelCoord) -> Option<u8>,
) -> SoilDistances {
    let mut distances = BTreeMap::new();
    let mut queue = BinaryHeap::new();
    for cell in contacts {
        admit_soil_step(&mut distances, &mut queue, cell, 0, max_distance, step_cost);
    }
    // A longer intact route may conduct better than a short excavated one.
    while let Some(Reverse((distance, cell))) = queue.pop() {
        if distance >= max_distance || distances.get(&cell) != Some(&distance) {
            continue;
        }
        for (dx, dy, dz) in FACES {
            let Some(next) = offset(cell, dx, dy, dz) else {
                continue;
            };
            if next.y().abs_diff(floor_y) <= BASIN_ROOT_VERTICAL_REACH_VOXELS {
                admit_soil_step(
                    &mut distances,
                    &mut queue,
                    next,
                    distance,
                    max_distance,
                    step_cost,
                );
            }
        }
    }
    distances
}
