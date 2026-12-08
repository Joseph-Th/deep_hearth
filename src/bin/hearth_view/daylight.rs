//! Sun path and atmosphere colors derived from the simulation day cycle.
//!
//! The simulation day starts at dawn; its first three quarters are daylight phases and the last
//! quarter is night (`world::sky`). The sun therefore crosses the sky over the first 75% of the
//! day and stays below the horizon for the final quarter.

use crate::scene::Scene;
use deep_hearth::world::{Precipitation, assess_player_weather};
use glam::Vec3;

/// Continuous adapter-local time of day; never quantized to simulation ticks.
pub(super) struct DisplayClock {
    hours: f64,
}

impl DisplayClock {
    pub(super) fn new(day_fraction: f32) -> Self {
        Self {
            hours: f64::from(day_fraction) * 24.0,
        }
    }

    pub(super) fn shift_hours(&mut self, hours: f64) {
        self.hours = (self.hours + hours).rem_euclid(24.0);
    }

    pub(super) fn day_fraction(&self) -> f32 {
        (self.hours / 24.0) as f32
    }
}

#[cfg(test)]
#[path = "daylight_tests.rs"]
mod tests;

pub struct Daylight {
    /// Unit vector from the ground toward the sun.
    pub to_sun: Vec3,
    /// Normalized 0..1 direct-sun strength (drives palette shading and shadow use).
    pub sun_intensity: f32,
    /// Linear HDR sun radiance color.
    pub sun_color: Vec3,
    pub sky_ambient: Vec3,
    pub zenith: Vec3,
    pub horizon: Vec3,
    pub night: f32,
    pub cloudiness: f32,
    /// Scene exposure: a fixed stand-in for eye adaptation between noon and moonlight.
    pub exposure: f32,
    /// Color saturation; dim scenes lose color as scotopic vision does.
    pub saturation: f32,
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Daylight {
    /// Live sky color tracks the same authoritative front as falling particles.
    pub fn for_scene(scene: &Scene, fraction: f32) -> Self {
        let kind = if scene.live {
            assess_player_weather(&scene.registries, &scene.state)
                .map_or(Precipitation::Dry, |weather| weather.precipitation())
        } else {
            Precipitation::Dry
        };
        Self::at(fraction).with_precipitation(kind)
    }

    fn with_precipitation(mut self, kind: Precipitation) -> Self {
        let strength = match kind {
            Precipitation::Dry => return self,
            Precipitation::Rain => 0.55,
            Precipitation::Downpour => 0.83,
            Precipitation::Snow => 0.62,
        };
        self.cloudiness = strength;
        let cloud_light = 0.019 + (1.0 - self.night) * 0.31;
        let grey = Vec3::new(0.87, 0.94, 1.0) * cloud_light;
        self.zenith = self.zenith.lerp(grey, strength);
        self.horizon = self.horizon.lerp(grey * 1.20, strength);
        self.sun_intensity *= 1.0 - strength * 0.88;
        self.sun_color *= 1.0 - strength * 0.88;
        self.sky_ambient *= 1.0 - strength * 0.23;
        self.saturation *= 1.0 - strength * 0.25;
        self
    }

    pub fn at(day_fraction: f32) -> Self {
        let fraction = day_fraction.rem_euclid(1.0);
        let angle = if fraction < 0.75 {
            fraction / 0.75 * std::f32::consts::PI
        } else {
            std::f32::consts::PI * (1.0 + (fraction - 0.75) / 0.25)
        };
        // East to west, leaning south so midday shadows are never perfectly vertical.
        let to_sun = Vec3::new(angle.cos(), angle.sin() * 0.92, 0.38).normalize();
        let elevation = to_sun.y;
        let day = smoothstep(-0.10, 0.20, elevation);
        // The sky retains twilight after the landscape loses direct sunlight.
        let sky_day = smoothstep(-0.23, 0.12, elevation);
        // Capped below 1 so full sun lifts palette shades by one step rather than bleaching them.
        let sun_intensity = smoothstep(-0.02, 0.16, elevation) * 0.7;
        let warm = Vec3::new(1.0, 0.46, 0.20);
        let white = Vec3::new(1.0, 0.94, 0.84);
        // Fades through twilight so clouds and the sun glow do not stay lit after sunset.
        let twilight = smoothstep(-0.16, 0.04, elevation);
        let sun_color = warm.lerp(white, smoothstep(0.02, 0.45, elevation)) * 2.2 * twilight;
        let sunset = (-(elevation / 0.15).powi(2)).exp() * sky_day;
        let zenith = Vec3::new(0.005, 0.009, 0.025).lerp(Vec3::new(0.055, 0.20, 0.53), sky_day);
        let horizon = Vec3::new(0.020, 0.025, 0.040)
            .lerp(Vec3::new(0.46, 0.65, 0.84), sky_day)
            .lerp(Vec3::new(0.31, 0.18, 0.20), sunset * 0.72);
        // Night keeps a dim cool moonlit ambient so terrain stays legible without a light source.
        let sky_ambient = Vec3::new(0.085, 0.095, 0.125).lerp(Vec3::new(0.53, 0.59, 0.66), day);
        Self {
            to_sun,
            sun_intensity,
            sun_color,
            sky_ambient,
            zenith,
            horizon,
            night: 1.0 - sky_day,
            cloudiness: 0.0,
            exposure: 0.86 + (1.0 - sky_day) * 2.1,
            saturation: 0.45 + sky_day * 0.62,
        }
    }
}
