//! Read-only, world-anchored falling precipitation from the active regional front.

use deep_hearth::spatial::VoxelCoord;
use deep_hearth::world::{
    Precipitation, WindCondition, WindDirection, assess_player_weather, has_open_sky,
};
use glam::Vec3;

use crate::renderer::FrameInput;
use crate::smoke::{Particle, hash};

const RADIUS: i64 = 10;
const COLUMN_COUNT: usize = ((2 * RADIUS + 1) * (2 * RADIUS + 1)) as usize;
pub(super) const MAX_PARTICLES: usize = COLUMN_COUNT * 2;
const HEIGHT: f32 = 14.0;

#[derive(Clone, Copy)]
struct FallStyle {
    layers: usize,
    speed: f32,
    width: f32,
    length: f32,
    alpha: f32,
    snow: bool,
}

impl FallStyle {
    fn for_weather(kind: Precipitation) -> Option<Self> {
        let (layers, speed, width, length, alpha, snow) = match kind {
            Precipitation::Dry => return None,
            Precipitation::Rain => (1, 7.5, 0.017, 0.27, 0.68, false),
            Precipitation::Downpour => (2, 9.5, 0.022, 0.36, 0.75, false),
            Precipitation::Snow => (1, 1.15, 0.045, 0.045, 0.75, true),
        };
        Some(Self {
            layers,
            speed,
            width,
            length,
            alpha,
            snow,
        })
    }
}

fn wind_vector(wind: WindCondition, direction: Option<WindDirection>) -> Vec3 {
    let speed = match wind {
        WindCondition::Calm => 0.0,
        WindCondition::Breeze => 1.2,
        WindCondition::Gusting => 2.8,
    };
    match direction {
        Some(WindDirection::East) => Vec3::X * speed,
        Some(WindDirection::West) => -Vec3::X * speed,
        Some(WindDirection::North) => -Vec3::Z * speed,
        Some(WindDirection::South) => Vec3::Z * speed,
        None => Vec3::ZERO,
    }
}

fn column_seed(x: i64, z: i64, layer: usize) -> u32 {
    (x as u64)
        .wrapping_mul(0x9e3779b97f4a7c15)
        .wrapping_add((z as u64).wrapping_mul(0xbf58476d1ce4e5b9))
        .rotate_left(17)
        .wrapping_add(layer as u64 * 0x85ebca6b) as u32
}

fn world_cell(origin: VoxelCoord, relative: Vec3) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        origin.x().checked_add(relative.x.floor() as i64)?,
        origin.y().checked_add(relative.y.floor() as i64)?,
        origin.z().checked_add(relative.z.floor() as i64)?,
    ))
}

/// Conservatively cover the entire billboard's possible footprint, regardless
/// of camera orientation. Testing only the tips can skip a roof column crossed
/// by a slanted drop. Unknown terrain never supplies open sky.
fn sky_clear(frame: &FrameInput<'_>, p: Vec3, radius: f32) -> bool {
    let origin = frame.scene.origin;
    let Some(low) = world_cell(origin, p - Vec3::splat(radius)) else {
        return false;
    };
    let Some(high) = world_cell(origin, p + Vec3::splat(radius)) else {
        return false;
    };
    for x in low.x()..=high.x() {
        for z in low.z()..=high.z() {
            if !has_open_sky(
                &frame.scene.registries,
                &frame.scene.state,
                VoxelCoord::new(x, low.y(), z),
            ) {
                return false;
            }
        }
    }
    true
}

/// Samples a fixed nearby world grid; camera rotation never moves the drops.
/// The horizontal motion follows the front, and the visible streak is the
/// camera-plane projection of its world-space velocity.
fn falling_particles(frame: &FrameInput<'_>, style: FallStyle, wind: Vec3) -> Vec<Particle> {
    let camera = frame.camera;
    let origin = frame.scene.origin;
    let velocity = wind - Vec3::Y * style.speed;
    let axis = -velocity.normalize();
    let (_, right) = camera.ground_axes();
    let up = right.cross(camera.forward()).normalize();
    let angle = (-axis.dot(right)).atan2(axis.dot(up));
    let projected = axis.dot(right).hypot(axis.dot(up)).max(0.12);
    let length = style.length * if style.snow { 1.0 } else { projected };
    let time = frame.time_seconds;
    let Some(center) = world_cell(origin, camera.position) else {
        return Vec::new();
    };
    let floor = (camera.position.y / 4.0).floor() * 4.0 - 4.0;
    let mut output = Vec::with_capacity(COLUMN_COUNT * style.layers);
    for dx in -RADIUS..=RADIUS {
        for dz in -RADIUS..=RADIUS {
            let (Some(x), Some(z)) = (center.x().checked_add(dx), center.z().checked_add(dz))
            else {
                continue;
            };
            for layer in 0..style.layers {
                let seed = column_seed(x, z, layer);
                let phase = (hash(seed) * HEIGHT - time * style.speed).rem_euclid(HEIGHT);
                let cycle = phase / style.speed;
                let p = Vec3::new(
                    (x - origin.x()) as f32 + hash(seed ^ 0x3a7b),
                    floor + phase,
                    (z - origin.z()) as f32 + hash(seed ^ 0x9f62),
                ) - wind * cycle;
                let distance = p.distance(camera.position);
                if !(0.65..=15.0).contains(&distance) {
                    continue;
                }
                if !sky_clear(frame, p, style.length.hypot(style.width)) {
                    continue;
                }
                let fade = ((distance - 0.65) / 1.1).clamp(0.0, 1.0)
                    * ((15.0 - distance) / 4.0).clamp(0.0, 1.0);
                let light = 0.24 + frame.daylight.sun_intensity.clamp(0.0, 1.0) * 0.46;
                output.push(Particle {
                    center_age: [p.x, p.y, p.z, if style.snow { -2.0 } else { -1.0 }],
                    size_rotation_seed: [style.width, length, angle, hash(seed ^ 0x72c3)],
                    color: [light * 0.83, light * 0.94, light, style.alpha * fade],
                });
            }
        }
    }
    output
}

pub(super) fn particles(frame: &FrameInput<'_>) -> Vec<Particle> {
    let Some(weather) = assess_player_weather(&frame.scene.registries, &frame.scene.state) else {
        return Vec::new();
    };
    let Some(style) = FallStyle::for_weather(weather.precipitation()) else {
        return Vec::new();
    };
    falling_particles(
        frame,
        style,
        wind_vector(weather.wind(), weather.wind_direction()),
    )
}

#[cfg(test)]
#[path = "precipitation_tests.rs"]
mod tests;
