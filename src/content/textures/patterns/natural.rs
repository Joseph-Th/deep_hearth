//! Natural terrain and living-vegetation texture patterns.

use crate::texture::TEXTURE_SIDE;

use super::{TexturePattern, hash_2d, packed, varied_shade};

/// Toroidal squared distance keeps every procedural feature seamless across tile edges.
fn wrapped_squared_distance(x: usize, y: usize, center_x: usize, center_y: usize) -> usize {
    let dx = x.abs_diff(center_x);
    let dy = y.abs_diff(center_y);
    let dx = dx.min(TEXTURE_SIDE - dx);
    let dy = dy.min(TEXTURE_SIDE - dy);
    dx * dx + dy * dy
}

/// Seamless interpolated lattice noise, with independent horizontal and vertical scales.
fn periodic_noise(seed: u32, x: usize, y: usize, sx: usize, sy: usize) -> i32 {
    let (gx, gy) = (x / sx, y / sy);
    let (px, py) = (TEXTURE_SIDE / sx, TEXTURE_SIDE / sy);
    let (fx, fy) = ((x % sx) as i32, (y % sy) as i32);
    let (sx, sy) = (sx as i32, sy as i32);
    let sample = |a: usize, b: usize| (hash_2d(seed, a % px, b % py) & 255) as i32;
    let north = sample(gx, gy) * (sx - fx) + sample(gx + 1, gy) * fx;
    let south = sample(gx, gy + 1) * (sx - fx) + sample(gx + 1, gy + 1) * fx;
    (north * (sy - fy) + south * fy) / (sx * sy)
}

/// Weathered bedrock with mineral grains and broken bedding rather than polygon outlines.
pub(in crate::content::textures) fn host_rock_pattern() -> TexturePattern {
    std::array::from_fn(|index| {
        let (x, y) = (index % TEXTURE_SIDE, index / TEXTURE_SIDE);
        let broad = periodic_noise(0x4b1d_9e27, x, y, 16, 8);
        let bands = periodic_noise(0x77e1_2a0b, x, y, 8, 2);
        let grain = hash_2d(0x3d9a_6c51, x, y);
        let seam = (y as i32 * 3 + x as i32 + broad / 24).rem_euclid(32);
        let shade = (8 + (broad - 128) / 50 + (bands - 128) / 48 + (grain % 5) as i32 - 2)
            .clamp(2, 14) as u8;
        if seam < 2 && bands < 135 {
            packed(1, varied_shade(7, 2, grain))
        } else {
            packed(0, shade)
        }
    })
}

/// Weathered soil with irregular clods, fine grains and sparse embedded grit.
pub(in crate::content::textures) fn soil_pattern() -> TexturePattern {
    std::array::from_fn(|index| {
        let (x, y) = (index % TEXTURE_SIDE, index / TEXTURE_SIDE);
        let broad = periodic_noise(0x1ed9_4bc7, x, y, 16, 16);
        let clods = periodic_noise(0x38af_47d9, x, y, 4, 4);
        let grain = hash_2d(0x8c5e_218f, x, y);
        let shade = (8 + (broad - 128) / 52 + (clods - 128) / 43 + (grain % 5) as i32 - 2)
            .clamp(2, 14) as u8;
        if clods > 215 && grain.is_multiple_of(3) {
            packed(1, varied_shade(7, 2, grain >> 8))
        } else {
            packed(0, shade)
        }
    })
}

/// Overlapping leaf clusters with open sky between them. Slot 0 is the transparent ramp.
pub(in crate::content::textures) fn foliage_pattern() -> TexturePattern {
    const CLUSTERS: usize = 22;
    let clusters: [(usize, usize, usize); CLUSTERS] = std::array::from_fn(|index| {
        let hash = hash_2d(0x5f0e_a7c3, index, 3);
        let x = hash as usize % TEXTURE_SIDE;
        let y = (hash >> 8) as usize % TEXTURE_SIDE;
        let radius = 3 + (hash >> 16) as usize % 3;
        (x, y, radius)
    });
    std::array::from_fn(|index| {
        let x = index % TEXTURE_SIDE;
        let y = index / TEXTURE_SIDE;
        let fine = hash_2d(0x9a4c_1e83, x, y);
        let covering = clusters
            .iter()
            .filter_map(|&(center_x, center_y, radius)| {
                let distance = wrapped_squared_distance(x, y, center_x, center_y);
                (distance <= radius * radius).then_some((distance, radius))
            })
            .min_by_key(|&(distance, radius)| distance * 16 / (radius * radius));
        match covering {
            Some((distance, radius)) => {
                // Cluster centers catch more light than their shaded rims.
                let rim = (distance * 6 / (radius * radius)) as u8;
                packed(1, varied_shade(11_u8.saturating_sub(rim), 2, fine))
            }
            None => packed(0, 0),
        }
    })
}
