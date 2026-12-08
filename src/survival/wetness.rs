//! Normalized dampness and drying. This is an exposure index, not a fluid store.

use crate::core::arithmetic::{NORMALIZED_PARTS_PER_MILLION, scaled_ratio_floor_saturating};
use crate::core::quantity::Energy;
use crate::core::time::TickSpan;
use crate::world::Precipitation;

use super::{ThermalComfortDefinition, ThermalExposure};

const SCALE: u32 = NORMALIZED_PARTS_PER_MILLION;
const DRYING_PER_TICK: u32 = 1_500;
const MAX_FIRE_DRYING_PER_TICK: u32 = 4_500;

/// Falling precipitation builds dampness only in the exposed body.
/// In dry air or under cover, passive drying and actual local heat remove it.
/// Heat is the same finite, distance-attenuated heat used by survival.
pub(super) fn settle_wetness(
    before: u32,
    precipitation: Precipitation,
    local_heat: Energy,
    thermal: ThermalComfortDefinition,
) -> u32 {
    let incoming = match precipitation {
        Precipitation::Dry => 0,
        Precipitation::Rain => 1_000,
        Precipitation::Downpour => 2_500,
        Precipitation::Snow => 500,
    };
    let maximum = thermal.local_heat_for_maximum_gain().nanojoules();
    let fire_drying = if local_heat.is_zero() {
        0
    } else {
        scaled_ratio_floor_saturating(
            local_heat.nanojoules().min(maximum),
            maximum,
            MAX_FIRE_DRYING_PER_TICK,
        ) as u32
    };
    if incoming == 0 {
        before.saturating_sub(DRYING_PER_TICK + fire_drying)
    } else if incoming > fire_drying {
        before.saturating_add(incoming - fire_drying).min(SCALE)
    } else {
        before.saturating_sub(fire_drying - incoming)
    }
}

/// Retained dampness adds up to 20% to existing generated-air cooling.
/// This persists even under a roof; neutral warm air remains neutral.
pub(super) fn with_wetness(exposure: ThermalExposure, wetness: u32) -> ThermalExposure {
    let adjust = |cooling: u32| {
        (u64::from(cooling) + u64::from(cooling) * u64::from(wetness) / (5 * u64::from(SCALE)))
            .min(2_500_000)
            .max(u64::from(cooling)) as u32
    };
    match exposure {
        ThermalExposure::GeneratedOpen {
            cooling_multiplier_ppm,
        } => ThermalExposure::GeneratedOpen {
            cooling_multiplier_ppm: adjust(cooling_multiplier_ppm),
        },
        ThermalExposure::GeneratedOverheadCover {
            cooling_multiplier_ppm,
        } => ThermalExposure::GeneratedOverheadCover {
            cooling_multiplier_ppm: adjust(cooling_multiplier_ppm),
        },
        other => other,
    }
}

/// Exact conditional unheated runway with constant weather. Walk only the
/// bounded transient dampness interval, then reuse the existing equilibrium
/// projection when wetness has stabilized.
pub(super) fn unheated_runway(
    thermal: ThermalComfortDefinition,
    mut comfort: u32,
    mut wetness: u32,
    exposure: ThermalExposure,
    precipitation: Precipitation,
) -> Option<TickSpan> {
    let floor = thermal.warning_below_ppm().max(1);
    let mut elapsed = 0;
    loop {
        if comfort < floor {
            return Some(TickSpan::new(elapsed));
        }
        let adjusted = with_wetness(exposure, wetness);
        let next = settle_wetness(wetness, precipitation, Energy::ZERO, thermal);
        if wetness == next {
            return thermal
                .ticks_until_unheated_discomfort(comfort, adjusted)
                .map(|remaining| TickSpan::new(elapsed + remaining.value()));
        }
        let loss = thermal.exposure_loss_ppm_per_tick(adjusted);
        let gain = thermal.resting_warmth_gain_ppm_per_tick(adjusted, comfort);
        comfort = comfort
            .saturating_sub(loss)
            .saturating_add(gain.saturating_sub(loss.saturating_sub(comfort)))
            .min(SCALE);
        wetness = next;
        elapsed += 1;
    }
}

#[cfg(test)]
#[path = "wetness_tests.rs"]
mod tests;
