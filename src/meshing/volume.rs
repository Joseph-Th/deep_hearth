//! Padded block neighborhood and presentation skylight for one section.
//!
//! Skylight here is a renderer-neutral visual field: each open-sky cell has level 15 and light
//! spreads through non-opaque cells, losing two levels per face step. It reaches at most seven
//! steps, so an eight-cell margin contains every path that can light a sampled cell; meshing a
//! section therefore never needs global light state. Ungenerated columns read as open air.

use std::collections::VecDeque;

use crate::spatial::VoxelCoord;
use crate::world::{BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldState};

use super::StateLooks;

pub(super) const SKY_LEVEL_MAX: u8 = 15;
const SKY_LEVEL_STEP: u8 = 2;
/// One cell for face/occlusion samples plus seven skylight steps.
pub(super) const MARGIN: i64 = 8;
pub(super) const SIDE: usize = 16;
const PADDED: usize = SIDE + 2 * MARGIN as usize;
const PADDED_I64: i64 = PADDED as i64;

pub(super) struct PaddedVolume {
    states: Vec<BlockStateId>,
    opaque: Vec<bool>,
    sky: Vec<u8>,
}

const fn index(x: usize, y: usize, z: usize) -> usize {
    (y * PADDED + z) * PADDED + x
}

/// Converts a section-local coordinate (which may reach into the margin) to a padded index.
fn padded(local: [i64; 3]) -> Option<usize> {
    let [x, y, z] = local.map(|value| value + MARGIN);
    let inside = |value: i64| (0..PADDED_I64).contains(&value);
    (inside(x) && inside(y) && inside(z)).then(|| index(x as usize, y as usize, z as usize))
}

impl PaddedVolume {
    /// Gathers states around the section whose minimum world cell is `section_min`.
    pub(super) fn gather(
        world: &WorldState,
        looks: &StateLooks<'_>,
        section_min: [i64; 3],
    ) -> Self {
        let (mut volume, sky_floors) = Self::gather_initial(world, looks, section_min);
        volume.propagate_sky(&sky_floors);
        volume
    }

    /// The full-sky cells in each column always form a contiguous top run.
    /// Store its lowest padded Y, or PADDED for a completely dark column.
    fn gather_initial(
        world: &WorldState,
        looks: &StateLooks<'_>,
        section_min: [i64; 3],
    ) -> (Self, [usize; PADDED * PADDED]) {
        let cell_count = PADDED * PADDED * PADDED;
        let mut volume = Self {
            states: vec![BlockStateId::AIR; cell_count],
            opaque: vec![false; cell_count],
            sky: vec![0; cell_count],
        };
        let mut sky_floors = [PADDED; PADDED * PADDED];
        let [min_x, min_y, min_z] = section_min;
        let min_y = min_y - MARGIN;
        for z in 0..PADDED {
            for x in 0..PADDED {
                // The generated chunk itself can touch either i64 boundary.
                // Unrepresentable margin columns are outside the world, like
                // ungenerated neighbors, not wrapped copies of distant terrain.
                let column = min_x
                    .checked_add(x as i64 - MARGIN)
                    .zip(min_z.checked_add(z as i64 - MARGIN));
                sky_floors[z * PADDED + x] =
                    volume.gather_column(world, looks, [x, z], column, min_y);
            }
        }
        (volume, sky_floors)
    }

    fn gather_column(
        &mut self,
        world: &WorldState,
        looks: &StateLooks<'_>,
        [x, z]: [usize; 2],
        column: Option<(i64, i64)>,
        min_y: i64,
    ) -> usize {
        let mut sky_floor = PADDED;
        let (world_x, world_z) = column.unwrap_or((0, 0));
        let chunk = column.and_then(|_| {
            world.get_chunk(ChunkCoord::containing(VoxelCoord::new(world_x, 0, world_z)))
        });
        let above = VoxelCoord::new(world_x, min_y + PADDED_I64, world_z);
        let mut open_sky =
            chunk.is_none_or(|chunk| !chunk.has_opaque_block_at_or_above(looks.registry(), above));
        // The vertical run shares one chunk and one horizontal cell. Resolve the
        // canonical section slot only when the run crosses into a new section.
        // The cell read itself is identical to the canonical per-voxel path.
        let local_x = world_x.rem_euclid(crate::world::SECTION_SIDE as i64) as usize;
        let local_z = world_z.rem_euclid(crate::world::SECTION_SIDE as i64) as usize;
        let mut slot_section: Option<i64> = None;
        let mut slot: Option<usize> = None;
        for y in (0..PADDED).rev() {
            let world_y = min_y + y as i64;
            let cell = index(x, y, z);
            if world_y < WORLD_MIN_Y {
                // Below the world floor is unbroken ground: it hides faces and blocks light.
                self.opaque[cell] = true;
                open_sky = false;
                continue;
            }
            let state = match chunk {
                Some(chunk) if world_y < WORLD_MAX_Y_EXCLUSIVE => {
                    let section = world_y.div_euclid(crate::world::SECTION_SIDE as i64);
                    if slot_section != Some(section) {
                        slot_section = Some(section);
                        slot = chunk.section_slot(world_y);
                    }
                    let local_y = world_y.rem_euclid(crate::world::SECTION_SIDE as i64) as usize;
                    match slot {
                        Some(slot) => chunk.section_cell_at(slot, [local_x, local_y, local_z]),
                        None => BlockStateId::AIR,
                    }
                }
                _ => BlockStateId::AIR,
            };
            let opaque = looks.is_opaque(state);
            open_sky &= !opaque;
            self.states[cell] = state;
            self.opaque[cell] = opaque;
            if open_sky {
                self.sky[cell] = SKY_LEVEL_MAX;
                sky_floor = y;
            }
        }
        sky_floor
    }

    /// Full-sky cells cannot improve one another. Only a horizontal step
    /// across unequal column floors can enter a shadowed non-opaque cell:
    /// the vertical cell immediately below a full-sky run is always opaque.
    /// Seed precisely those first attenuated cells, then propagate normally.
    fn propagate_sky(&mut self, floors: &[usize; PADDED * PADDED]) {
        let mut queue = VecDeque::new();
        for z in 0..PADDED {
            for x in 0..PADDED {
                let column = z * PADDED + x;
                if x + 1 < PADDED {
                    self.seed_sky_boundary(floors, column, column + 1, &mut queue);
                }
                if z + 1 < PADDED {
                    self.seed_sky_boundary(floors, column, column + PADDED, &mut queue);
                }
            }
        }
        self.propagate_from(&mut queue);
    }

    fn seed_sky_boundary(
        &mut self,
        floors: &[usize; PADDED * PADDED],
        a: usize,
        b: usize,
        queue: &mut VecDeque<usize>,
    ) {
        let (lit, shaded) = if floors[a] < floors[b] {
            (a, b)
        } else {
            (b, a)
        };
        for y in floors[lit]..floors[shaded] {
            let cell = y * PADDED * PADDED + shaded;
            if !self.opaque[cell] && self.sky[cell] == 0 {
                self.sky[cell] = SKY_LEVEL_MAX - SKY_LEVEL_STEP;
                queue.push_back(cell);
            }
        }
    }

    fn propagate_from(&mut self, queue: &mut VecDeque<usize>) {
        while let Some(cell) = queue.pop_front() {
            let level = self.sky[cell];
            if level <= SKY_LEVEL_STEP {
                continue;
            }
            let next = level - SKY_LEVEL_STEP;
            for neighbor in neighbors(cell) {
                if !self.opaque[neighbor] && self.sky[neighbor] < next {
                    self.sky[neighbor] = next;
                    queue.push_back(neighbor);
                }
            }
        }
    }

    /// State at a section-local coordinate; the margin reaches eight cells beyond the section.
    pub(super) fn state(&self, local: [i64; 3]) -> BlockStateId {
        padded(local).map_or(BlockStateId::AIR, |cell| self.states[cell])
    }

    pub(super) fn is_opaque(&self, local: [i64; 3]) -> bool {
        padded(local).is_some_and(|cell| self.opaque[cell])
    }

    pub(super) fn sky(&self, local: [i64; 3]) -> u8 {
        padded(local).map_or(0, |cell| self.sky[cell])
    }

    #[cfg(test)]
    pub(super) fn sky_snapshot(&self) -> Vec<u8> {
        self.sky.clone()
    }

    /// Test reference: seed every full-sky cell in the previous column order,
    /// then execute the same attenuation kernel. The shared initial gather
    /// isolates the difference in propagation without timing inside the core.
    #[cfg(test)]
    pub(super) fn gather_full_front(
        world: &WorldState,
        looks: &StateLooks<'_>,
        section_min: [i64; 3],
    ) -> Self {
        let (mut volume, floors) = Self::gather_initial(world, looks, section_min);
        let mut queue = VecDeque::new();
        for (column, floor) in floors.into_iter().enumerate() {
            for y in (floor..PADDED).rev() {
                queue.push_back(y * PADDED * PADDED + column);
            }
        }
        volume.propagate_from(&mut queue);
        volume
    }

    /// Recompute propagation from a full rescan of the level-maximum cells, so a
    /// test can independently prove the boundary front is equivalent.
    #[cfg(test)]
    pub(super) fn rescan_and_propagate(&self) -> Vec<u8> {
        let mut sky = vec![0_u8; self.sky.len()];
        let mut queue = VecDeque::new();
        for cell in 0..self.sky.len() {
            if self.sky[cell] == SKY_LEVEL_MAX {
                sky[cell] = SKY_LEVEL_MAX;
                queue.push_back(cell);
            }
        }
        while let Some(cell) = queue.pop_front() {
            let level = sky[cell];
            if level <= SKY_LEVEL_STEP {
                continue;
            }
            let next = level - SKY_LEVEL_STEP;
            for neighbor in neighbors(cell) {
                if !self.opaque[neighbor] && sky[neighbor] < next {
                    sky[neighbor] = next;
                    queue.push_back(neighbor);
                }
            }
        }
        sky
    }
}

fn neighbors(cell: usize) -> impl Iterator<Item = usize> {
    let x = cell % PADDED;
    let z = (cell / PADDED) % PADDED;
    let y = cell / (PADDED * PADDED);
    let last = PADDED - 1;
    [
        (x > 0).then(|| cell - 1),
        (x < last).then(|| cell + 1),
        (z > 0).then(|| cell - PADDED),
        (z < last).then(|| cell + PADDED),
        (y > 0).then(|| cell - PADDED * PADDED),
        (y < last).then(|| cell + PADDED * PADDED),
    ]
    .into_iter()
    .flatten()
}
