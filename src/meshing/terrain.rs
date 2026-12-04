//! Shared-lattice terrain shape, continuous texture projection and natural pigments.

use crate::content::{BLOCK_STATE_SOIL, BLOCK_STATE_STONE};
use crate::world::{BlockStateId, WorldGenerationSeed, WorldState, terrain_moisture};

use super::quad::SurfaceSample;
use super::volume::PaddedVolume;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TerrainMaterial {
    Soil,
    Stone,
}

impl TerrainMaterial {
    pub(super) fn of(state: BlockStateId) -> Option<Self> {
        match state {
            BLOCK_STATE_SOIL => Some(Self::Soil),
            BLOCK_STATE_STONE => Some(Self::Stone),
            _ => None,
        }
    }

    pub(super) const fn other_state(self) -> BlockStateId {
        match self {
            Self::Soil => BLOCK_STATE_STONE,
            Self::Stone => BLOCK_STATE_SOIL,
        }
    }
}

// An oblique world projection has nonzero area on all six face orientations.
// Every adjoining face therefore shares its edge UVs, including bends and
// soil/stone transitions. Integer coefficients preserve the phase on rebasing.
const U: [i128; 3] = [71, 41, 17];
const V: [i128; 3] = [21, -65, 73];

pub(super) struct TerrainSurface<'a> {
    volume: &'a PaddedVolume,
    minimum: [i64; 3],
    base: [f64; 3],
    phase: [f64; 2],
    seed: Option<WorldGenerationSeed>,
}

impl<'a> TerrainSurface<'a> {
    pub(super) fn new(
        volume: &'a PaddedVolume,
        world: &WorldState,
        minimum: [i64; 3],
        base: [f64; 3],
    ) -> Self {
        let origin: [i128; 3] = std::array::from_fn(|i| i128::from(minimum[i]) - base[i] as i128);
        let phase = [U, V].map(|axis| {
            axis.into_iter()
                .zip(origin)
                .map(|(a, b)| a * b)
                .sum::<i128>()
                .rem_euclid(100) as f64
                / 100.0
        });
        Self {
            volume,
            minimum,
            base,
            phase,
            seed: world.generation_profile().map(|profile| profile.seed()),
        }
    }

    pub(super) fn sample(&self, position: [f64; 3], material: TerrainMaterial) -> SurfaceSample {
        let local = std::array::from_fn(|i| (position[i] - self.base[i]) as i64);
        let world = std::array::from_fn(|i| i128::from(self.minimum[i]) + i128::from(local[i]));
        let corner = TerrainCorner::gather(self.volume, local);
        let soil = corner.soil_fraction();
        let normal = corner.normal();
        let displacement = corner.displacement(noise(world, 10));
        let position = std::array::from_fn(|i| position[i] + displacement[i]);
        let uv = self.texture_coordinates(position, world);
        let moisture = self.moisture(world);
        let variation = field_noise(world, 8, 5);
        let tint = terrain_tint(soil, normal, moisture, variation);
        let secondary_weight = match material {
            TerrainMaterial::Soil => 1.0 - soil,
            TerrainMaterial::Stone => soil,
        };
        SurfaceSample {
            position,
            uv,
            tint,
            normal,
            secondary_weight,
        }
    }

    fn texture_coordinates(&self, position: [f64; 3], world: [i128; 3]) -> [f32; 2] {
        let projected = [U, V].map(|axis| {
            axis.into_iter()
                .zip(position)
                .map(|(a, b)| a as f64 * b / 100.0)
                .sum::<f64>()
        });
        std::array::from_fn(|i| {
            (projected[i] + self.phase[i]) as f32
                + field_noise(world, i as u64, 3) * 0.42
                + noise(world, i as u64 + 3) * 0.08
        })
    }

    fn moisture(&self, world: [i128; 3]) -> f32 {
        let coord = i64::try_from(world[0])
            .ok()
            .zip(i64::try_from(world[2]).ok());
        self.seed.zip(coord).map_or(0.5, |(seed, (x, z))| {
            f32::from(terrain_moisture(seed, x, z)) / 255.0
        })
    }
}

/// A corner is owned by its 2x2x2 cell neighborhood rather than any one tile.
/// Authored structures and ore faces remain exact and pin adjoining terrain.
struct TerrainCorner {
    solid: u8,
    natural: u8,
    soil: u8,
    direction: [f64; 3],
    pinned: bool,
}

impl TerrainCorner {
    fn gather(volume: &PaddedVolume, corner: [i64; 3]) -> Self {
        let mut result = Self {
            solid: 0,
            natural: 0,
            soil: 0,
            direction: [0.0; 3],
            pinned: false,
        };
        for x in [-1, 0] {
            for y in [-1, 0] {
                for z in [-1, 0] {
                    let offset = [x, y, z];
                    let cell = std::array::from_fn(|i| corner[i] + offset[i]);
                    if volume.is_opaque(cell) {
                        result.add(volume.state(cell), offset);
                    }
                }
            }
        }
        result
    }

    fn add(&mut self, state: BlockStateId, offset: [i64; 3]) {
        self.solid += 1;
        match TerrainMaterial::of(state) {
            Some(material) => {
                self.natural += 1;
                self.soil += u8::from(material == TerrainMaterial::Soil);
            }
            None => self.pinned = true,
        }
        for (value, offset) in self.direction.iter_mut().zip(offset) {
            *value += if offset == 0 { 1.0 } else { -1.0 };
        }
    }

    fn soil_fraction(&self) -> f32 {
        f32::from(self.soil) / f32::from(self.natural.max(1))
    }

    fn normal(&self) -> Option<[f32; 3]> {
        let length = self.direction.iter().map(|v| v * v).sum::<f64>().sqrt();
        (!self.pinned && length > 0.0).then(|| self.direction.map(|v| (-v / length) as f32))
    }

    fn displacement(&self, variation: f32) -> [f64; 3] {
        if self.pinned {
            return [0.0; 3];
        }
        let round = match self.solid {
            1..=3 => 0.42 / f64::from(self.solid),
            5..=7 => -0.42 / f64::from(8 - self.solid),
            _ => 0.0,
        };
        let rough = f64::from(variation) * (0.07 - 0.035 * f64::from(self.soil_fraction()));
        let normal = self.normal().unwrap_or([0.0; 3]);
        std::array::from_fn(|i| {
            (self.direction[i] * round + f64::from(normal[i]) * rough).clamp(-0.46, 0.46)
        })
    }
}

fn noise(world: [i128; 3], salt: u64) -> f32 {
    let mut hash = salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for (coordinate, multiplier) in world.into_iter().zip([
        0xa24b_aed4_963e_e407,
        0x9fb2_1c65_1e98_df25,
        0xd6e8_feb8_6659_fd93,
    ]) {
        hash ^= (coordinate as u64).wrapping_mul(multiplier);
    }
    hash ^= hash >> 30;
    hash = hash.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    hash ^= hash >> 27;
    hash = hash.wrapping_mul(0x94d0_49bb_1331_11eb);
    hash ^= hash >> 31;
    (hash >> 40) as f32 / 8_388_608.0 - 1.0
}

fn field_noise(world: [i128; 3], salt: u64, span: i128) -> f32 {
    let base = world.map(|value| value.div_euclid(span));
    let fraction = world.map(|value| {
        let t = value.rem_euclid(span) as f32 / span as f32;
        t * t * (3.0 - 2.0 * t)
    });
    let mut result = 0.0;
    for i in 0..8 {
        let offset = [i & 1, (i >> 1) & 1, (i >> 2) & 1];
        let cell = std::array::from_fn(|axis| base[axis] + offset[axis]);
        let weight = (0..3)
            .map(|axis| {
                if offset[axis] == 0 {
                    1.0 - fraction[axis]
                } else {
                    fraction[axis]
                }
            })
            .product::<f32>();
        result += noise(cell, salt) * weight;
    }
    result
}

fn terrain_tint(soil: f32, normal: Option<[f32; 3]>, moisture: f32, variation: f32) -> [f32; 4] {
    let upward = normal.map_or(0.0, |n| n[1].max(0.0));
    let cover = (moisture * (0.30 + upward * 0.70) + variation * 0.12).clamp(0.0, 1.0);
    let stone = [
        0.76 - moisture * 0.18,
        0.73 - moisture * 0.10,
        0.68 - moisture * 0.03,
    ];
    let earth = [
        0.88 - cover * 0.69,
        0.72 + cover * 0.10,
        0.57 - cover * 0.34,
    ];
    let shade = 0.90 + variation * 0.19;
    let color: [f32; 3] =
        std::array::from_fn(|i| (stone[i] * (1.0 - soil) + earth[i] * soil) * shade);
    [color[0], color[1], color[2], 1.0]
}
