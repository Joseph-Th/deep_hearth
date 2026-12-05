//! Shared-lattice terrain shape and continuous natural-material inputs.

use std::cell::Cell;

use crate::content::{BLOCK_STATE_SOIL, BLOCK_STATE_STONE};
use crate::world::{BlockStateId, WorldGenerationSeed, WorldState, terrain_moisture};

use super::quad::SurfaceSample;
use super::volume::{PaddedVolume, SIDE};

const CORNER_SIDE: usize = SIDE + 1;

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

pub(super) struct TerrainSurface<'a> {
    volume: &'a PaddedVolume,
    minimum: [i64; 3],
    base: [f64; 3],
    seed: Option<WorldGenerationSeed>,
    corners: Box<[Cell<Option<SurfaceSample>>]>,
}

impl<'a> TerrainSurface<'a> {
    pub(super) fn new(
        volume: &'a PaddedVolume,
        world: &WorldState,
        minimum: [i64; 3],
        base: [f64; 3],
    ) -> Self {
        Self {
            volume,
            minimum,
            base,
            seed: world.generation_profile().map(|profile| profile.seed()),
            corners: vec![Cell::new(None); CORNER_SIDE.pow(3)].into_boxed_slice(),
        }
    }

    pub(super) fn sample(&self, position: [f64; 3], material: TerrainMaterial) -> SurfaceSample {
        let local = std::array::from_fn(|i| (position[i] - self.base[i]) as i64);
        let index = local.map(|v| usize::try_from(v).ok().filter(|&v| v < CORNER_SIDE));
        let mut sample = if let [Some(x), Some(y), Some(z)] = index {
            let cached = &self.corners[(y * CORNER_SIDE + z) * CORNER_SIDE + x];
            if let Some(sample) = cached.get() {
                sample
            } else {
                let sample = self.sample_corner(position, local);
                cached.set(Some(sample));
                sample
            }
        } else {
            self.sample_corner(position, local)
        };
        if material == TerrainMaterial::Soil {
            sample.secondary_weight = 1.0 - sample.uv[0];
        }
        sample
    }

    fn sample_corner(&self, position: [f64; 3], local: [i64; 3]) -> SurfaceSample {
        let world = std::array::from_fn(|i| i128::from(self.minimum[i]) + i128::from(local[i]));
        let corner = TerrainCorner::gather(self.volume, local);
        let soil = corner.soil_fraction();
        let normal = corner.smoothed_normal(self.volume, local);
        let displacement = corner.displacement(world);
        let position = std::array::from_fn(|i| position[i] + displacement[i]);
        // The natural-material path uses the UV lanes for continuous soil fraction
        // and moisture instead of repeating a two-dimensional tile.
        let uv = [soil, self.moisture(world)];
        let tint = [1.0; 4];
        let secondary_weight = soil;
        SurfaceSample {
            position,
            uv,
            tint,
            normal,
            secondary_weight,
            shade: Some(corner.shade()),
        }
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
    occupied: u8,
    natural: u8,
    soil: u8,
    direction: [f64; 3],
    pinned: bool,
    open_sky: u16,
    open_cells: u8,
}

impl TerrainCorner {
    fn gather(volume: &PaddedVolume, corner: [i64; 3]) -> Self {
        let mut result = Self {
            solid: 0,
            occupied: 0,
            natural: 0,
            soil: 0,
            direction: [0.0; 3],
            pinned: false,
            open_sky: 0,
            open_cells: 0,
        };
        for x in [-1, 0] {
            for y in [-1, 0] {
                for z in [-1, 0] {
                    let offset = [x, y, z];
                    let cell = std::array::from_fn(|i| corner[i] + offset[i]);
                    if volume.is_opaque(cell) {
                        result.add(volume.state(cell), offset);
                    } else {
                        result.open_sky += u16::from(volume.sky(cell));
                        result.open_cells += 1;
                    }
                }
            }
        }
        result
    }

    fn add(&mut self, state: BlockStateId, offset: [i64; 3]) {
        self.solid += 1;
        let bit = ((offset[0] + 1) * 4 + (offset[1] + 1) * 2 + offset[2] + 1) as u32;
        self.occupied |= 1 << bit;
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

    // A shared corner has one illumination, regardless of which face reaches it.
    // Convex shoulders retain light; enclosed corners keep their contact shading.
    fn shade(&self) -> [f32; 2] {
        let sky = f32::from(self.open_sky) / (15.0 * f32::from(self.open_cells.max(1)));
        let ao = 1.0 - f32::from(self.solid.saturating_sub(4)) * 0.085;
        [sky, ao]
    }

    fn normal(&self) -> Option<[f32; 3]> {
        let length = self.direction.iter().map(|v| v * v).sum::<f64>().sqrt();
        (!self.pinned && length > 0.0).then(|| self.direction.map(|v| (-v / length) as f32))
    }

    // Filter the occupancy gradient over a four-cell-wide neighborhood. Adjacent
    // terraces then share the hillside's general slope instead of alternating
    // between steep voxel-corner normals. The existing padded volume supplies
    // the same samples on both sides of a section seam.
    fn smoothed_normal(&self, volume: &PaddedVolume, corner: [i64; 3]) -> Option<[f32; 3]> {
        let local = self.normal()?;
        let weights = [1.0_f32, 3.0, 3.0, 1.0];
        let derivatives = [-1.0_f32, -2.0, 2.0, 1.0];
        let mut gradient = [0.0_f32; 3];
        for x in 0..4 {
            for y in 0..4 {
                for z in 0..4 {
                    let cell = [x, y, z];
                    if !volume.is_opaque(std::array::from_fn(|i| corner[i] + cell[i] as i64 - 2)) {
                        continue;
                    }
                    for axis in 0..3 {
                        gradient[axis] -= derivatives[cell[axis]]
                            * weights[cell[(axis + 1) % 3]]
                            * weights[cell[(axis + 2) % 3]];
                    }
                }
            }
        }
        let length = gradient.iter().map(|v| v * v).sum::<f32>().sqrt();
        if length <= 0.01 {
            return Some(local);
        }
        let broad = gradient.map(|v| v / length);
        // A thin ridge or cave wall can oppose the broader slope. Never flip its
        // normal into the solid; retain the local contour when the hints disagree.
        if local.iter().zip(broad).map(|(a, b)| a * b).sum::<f32>() <= 0.0 {
            return Some(local);
        }
        let blend = 0.28 + self.soil_fraction() * 0.52;
        let normal: [f32; 3] = std::array::from_fn(|i| local[i] * (1.0 - blend) + broad[i] * blend);
        let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
        Some(normal.map(|v| v / length))
    }

    fn displacement(&self, world: [i128; 3]) -> [f64; 3] {
        if self.pinned {
            return [0.0; 3];
        }
        // Locate the shared contour at the centroid of the local solid/air
        // crossings, not at the corner of a cube. This also handles nonplanar
        // four-cell neighborhoods where occupancy-count rounding did nothing.
        let mut contour = [0.0; 3];
        let mut crossings = 0;
        for axis in 0..3 {
            let step = 1 << (2 - axis);
            for cell in 0..8 {
                if cell & step != 0
                    || (self.occupied >> cell ^ self.occupied >> (cell | step)) & 1 == 0
                {
                    continue;
                }
                crossings += 1;
                for (tangent, component) in contour.iter_mut().enumerate() {
                    if tangent != axis {
                        *component += if cell & (1 << (2 - tangent)) == 0 {
                            -0.5
                        } else {
                            0.5
                        };
                    }
                }
            }
        }
        let soil = f64::from(self.soil_fraction());
        let normal = self.normal().unwrap_or([0.0; 3]);
        // Favor vertical beveling of soil steps over lateral pinching. Flat
        // shelves have a zero crossing centroid and remain nearly flat.
        let crossings = f64::from(crossings.max(1));
        let rough = f64::from(noise(world, 10)) * (0.012 - 0.008 * soil);
        std::array::from_fn(|i| {
            let round = if i == 1 {
                0.65 + soil * 0.85
            } else {
                0.42 + soil * 0.18
            } / crossings;
            let warp = f64::from(coherent_noise(world, 21 + i as u64)) * (0.035 - 0.015 * soil);
            (contour[i] * round + f64::from(normal[i]) * rough + warp).clamp(-0.46, 0.46)
        })
    }
}

fn coherent_noise(world: [i128; 3], salt: u64) -> f32 {
    let cell = world.map(|v| v.div_euclid(6));
    let t = world.map(|v| {
        let f = v.rem_euclid(6) as f32 / 6.0;
        f * f * (3.0 - 2.0 * f)
    });
    (0..8)
        .map(|i| {
            let offset = [i & 1, (i >> 1) & 1, (i >> 2) & 1];
            let sample = std::array::from_fn(|a| cell[a] + offset[a]);
            let weight = (0..3)
                .map(|a| if offset[a] == 0 { 1.0 - t[a] } else { t[a] })
                .product::<f32>();
            noise(sample, salt) * weight
        })
        .sum()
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
