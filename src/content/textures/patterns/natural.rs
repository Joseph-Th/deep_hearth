//! Natural terrain and living-vegetation texture patterns.

use crate::texture::TEXTURE_SIDE;

use super::{TexturePattern, hash_2d, packed, varied_shade};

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

/// One open leaf spray with pointed individual leaves. Each card is rotated in 3D;
/// transparent margins prevent rectangular silhouettes. Slot zero is transparent.
pub(in crate::content::textures) fn foliage_pattern() -> TexturePattern {
    const LEAVES: [(f32, f32, f32, f32, f32); 13] = [
        (0.48, 0.19, -0.20, 0.17, 0.100),
        (0.29, 0.29, -0.88, 0.17, 0.107),
        (0.69, 0.25, 0.64, 0.18, 0.104),
        (0.21, 0.48, -1.14, 0.16, 0.102),
        (0.76, 0.47, 1.09, 0.17, 0.105),
        (0.39, 0.43, -0.35, 0.16, 0.099),
        (0.59, 0.39, 0.47, 0.15, 0.091),
        (0.28, 0.66, -0.97, 0.18, 0.102),
        (0.70, 0.66, 1.10, 0.18, 0.100),
        (0.49, 0.59, -0.18, 0.15, 0.103),
        (0.37, 0.78, -0.65, 0.15, 0.089),
        (0.61, 0.79, 0.69, 0.15, 0.091),
        (0.49, 0.88, 0.05, 0.095, 0.063),
    ];
    std::array::from_fn(|index| {
        let ix = index % TEXTURE_SIDE;
        let iy = index / TEXTURE_SIDE;
        if ix == 0 || iy == 0 || ix + 1 == TEXTURE_SIDE || iy + 1 == TEXTURE_SIDE {
            return packed(0, 0);
        }
        let x = ix as f32 / TEXTURE_SIDE as f32;
        let y = iy as f32 / TEXTURE_SIDE as f32;
        let fine = hash_2d(0x9a4c_1e83, ix / 2, iy / 2);
        let mut shade = 0;
        for (cx, cy, angle, length, width) in LEAVES {
            let (sin, cos) = angle.sin_cos();
            let dx = x - cx;
            let dy = y - cy;
            let along = (dx * sin - dy * cos) / length;
            let across = (dx * cos + dy * sin) / width;
            // Elliptical lens with narrower tips and a subtle central vein.
            let shape = along.abs().powf(1.45) + across.abs().powf(2.1);
            if shape < 1.0 {
                let leaf = 8 + i32::from(across < -0.16) + i32::from(across.abs() < 0.12)
                    - i32::from(shape > 0.76) * 2
                    + (fine % 3) as i32
                    - 1;
                shade = shade.max(leaf);
            }
        }
        if shade > 0 {
            packed(1, shade as u8)
        } else if y > 0.15 && y < 0.96 && (x - 0.50 - (y - 0.50) * 0.04).abs() < 0.018 {
            packed(1, 4)
        } else {
            packed(0, 0)
        }
    })
}

/// A compact, forked evergreen spray. Needles form tapering fans rather than
/// the oval silhouettes of the deciduous material. Leave a transparent margin.
pub(in crate::content::textures) fn needle_pattern() -> TexturePattern {
    std::array::from_fn(|index| {
        let ix = index % TEXTURE_SIDE;
        let iy = index / TEXTURE_SIDE;
        if ix == 0 || iy == 0 || ix + 1 == TEXTURE_SIDE || iy + 1 == TEXTURE_SIDE {
            return packed(0, 0);
        }
        let x = ix as f32 / TEXTURE_SIDE as f32;
        let y = iy as f32 / TEXTURE_SIDE as f32;
        let fine = hash_2d(0x43ca_8f12, ix / 2, iy / 2);
        let mut shade = 0;
        for i in 0..11 {
            let base_y = 0.23 + i as f32 * 0.062;
            let reach = 0.14 + (i as f32 / 10.0 * std::f32::consts::PI).sin() * 0.29;
            for side in [-1.0_f32, 1.0] {
                let origin_x = 0.50 + (base_y - 0.50) * 0.07;
                let direction = [reach * side, -0.19 - reach * 0.18];
                let offset = [x - origin_x, y - base_y];
                let t = (offset[0] * direction[0] + offset[1] * direction[1])
                    / (direction[0] * direction[0] + direction[1] * direction[1]);
                let distance = (offset[0] - direction[0] * t).hypot(offset[1] - direction[1] * t);
                if (0.0..=1.0).contains(&t) && distance < 0.031 - t * 0.018 {
                    shade = shade.max(5 + (i % 4) as u8 + (fine % 4) as u8 + u8::from(t > 0.6));
                }
            }
        }
        if shade > 0 {
            packed(1, shade)
        } else if (0.15..0.94).contains(&y) && (x - 0.50 - (y - 0.50) * 0.07).abs() < 0.022 {
            packed(1, 4)
        } else {
            packed(0, 0)
        }
    })
}
