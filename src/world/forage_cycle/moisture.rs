//! Bounded soil-connected moisture potential from finite natural water custody.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use crate::content::{BLOCK_STATE_SOIL, FLUID_WATER};
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::WorldState;

/// Maximum face-connected seepage path, not an unlimited regional aquifer.
pub(super) const BASIN_ROOT_REACH_VOXELS: u64 = 12;
pub(super) const BASIN_ROOT_VERTICAL_REACH_VOXELS: u64 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RootMoisture {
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
pub(super) struct RootMoistureSurvey {
    springs_by_x: BTreeMap<i64, BTreeMap<(i64, i64), u32>>,
    footprints: RefCell<BTreeMap<VoxelCoord, SoilDistances>>,
}

impl RootMoistureSurvey {
    pub(super) fn from_springs(springs: impl IntoIterator<Item = (VoxelCoord, u32)>) -> Self {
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

    pub(super) fn observe(state: &AppState) -> Self {
        let springs = state.fluid().spring_soil().filter_map(|(id, soil)| {
            if state.logistics().fluid_store_position(id) != Some(soil.position) {
                return None;
            }
            let pool = state.fluid().get_store(id)?;
            let standing_water = pool
                .contents()
                .filter(|liquid| liquid.fluid() == FLUID_WATER);
            let retained = standing_water
                .map_or(0, |liquid| u128::from(liquid.volume().microliters()))
                .saturating_add(u128::from(soil.soaked.microliters()))
                .min(u128::from(pool.capacity().microliters()));
            let fraction_ppm =
                u32::try_from(retained * 1_000_000 / u128::from(pool.capacity().microliters()))
                    .expect("bounded natural water ratio fits ppm");
            Some((soil.position, fraction_ppm))
        });
        Self::from_springs(springs)
    }

    pub(super) fn at(&self, world: &WorldState, position: VoxelCoord) -> RootMoisture {
        self.at_with_soil(position, |cell| {
            world.block_at(cell) == Some(BLOCK_STATE_SOIL)
        })
    }

    /// The same bounded projection accepts a predicate so topology tests
    /// can isolate discontinuities, paths and coordinate limits.
    pub(super) fn at_with_soil(
        &self,
        position: VoxelCoord,
        is_soil: impl Fn(VoxelCoord) -> bool,
    ) -> RootMoisture {
        let Some(floor) = offset(position, 0, -1, 0) else {
            return RootMoisture::NoBasin;
        };
        if !is_soil(floor) {
            return RootMoisture::NoBasin;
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
                    .or_insert_with(|| connected_soil(basin, &is_soil));
                if let Some(&distance) = distances.get(&floor) {
                    let potential = u64::from(fraction_ppm)
                        * (BASIN_ROOT_REACH_VOXELS + 1 - u64::from(distance))
                        / BASIN_ROOT_REACH_VOXELS;
                    wettest =
                        Some(wettest.map_or(potential, |current: u64| current.max(potential)));
                }
            }
        }
        wettest.map_or(RootMoisture::NoBasin, |potential| RootMoisture::Basin {
            fraction_ppm: u32::try_from(potential).expect("attenuation cannot increase saturation"),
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

fn connected_soil(basin: VoxelCoord, is_soil: &impl Fn(VoxelCoord) -> bool) -> SoilDistances {
    let mut distances = BTreeMap::new();
    let mut queue = VecDeque::new();
    // Water contacts the floor and four banks, never the air above it.
    for (dx, dy, dz) in FACES.into_iter().filter(|&(_, dy, _)| dy <= 0) {
        if let Some(cell) = offset(basin, dx, dy, dz).filter(|&cell| is_soil(cell)) {
            distances.insert(cell, 1);
            queue.push_back((cell, 1_u8));
        }
    }
    while let Some((cell, distance)) = queue.pop_front() {
        if u64::from(distance) >= BASIN_ROOT_REACH_VOXELS {
            continue;
        }
        for (dx, dy, dz) in FACES {
            let Some(next) = offset(cell, dx, dy, dz) else {
                continue;
            };
            if next.y().abs_diff(basin.y().saturating_sub(1)) > BASIN_ROOT_VERTICAL_REACH_VOXELS
                || distances.contains_key(&next)
                || !is_soil(next)
            {
                continue;
            }
            distances.insert(next, distance + 1);
            queue.push_back((next, distance + 1));
        }
    }
    distances
}
