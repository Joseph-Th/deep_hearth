//! Normalized dampness and drying. This is an exposure index, not a fluid store.

use crate::core::arithmetic::{NORMALIZED_PARTS_PER_MILLION, scaled_ratio_floor_saturating};
use crate::core::quantity::Energy;
use crate::core::time::TickSpan;
use crate::labor::SleepSurface;

use super::{ThermalComfortDefinition, ThermalExposure};

const SCALE: u32 = NORMALIZED_PARTS_PER_MILLION;
const DRYING_PER_TICK: u32 = 1_500;
const MAX_FIRE_DRYING_PER_TICK: u32 = 4_500;

/// Falling precipitation builds dampness only in the exposed body.
/// In dry air or under cover, passive drying and actual local heat remove it.
/// Heat is the same finite, distance-attenuated heat used by survival.
pub(super) fn settle_wetness(
    before: u32,
    incoming: u32,
    local_heat: Energy,
    thermal: ThermalComfortDefinition,
) -> u32 {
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

/// Apply dampness and any active sleep-surface insulation to generated-air
/// cooling. Dampness adds up to 20% even under a roof; insulation retains
/// heat, never generates it. Unknown world exposure remains conservative.
pub(super) fn body_exposure(
    exposure: ThermalExposure,
    wetness: u32,
    sleep_surface: SleepSurface,
) -> ThermalExposure {
    let adjust = |cooling: u32| {
        let damp = (u64::from(cooling)
            + u64::from(cooling) * u64::from(wetness) / (5 * u64::from(SCALE)))
        .min(2_500_000)
        .max(u64::from(cooling));
        let retained = SCALE - sleep_surface.cooling_reduction_ppm(wetness);
        (damp * u64::from(retained) / u64::from(SCALE)) as u32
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

/// Exact conditional unheated runway with constant weather. Walk the bounded
/// dampness and active sleep intervals, then reuse the equilibrium projection
/// when wetness has stabilized and the player is awake.
pub(super) fn unheated_runway(
    thermal: ThermalComfortDefinition,
    mut comfort: u32,
    mut wetness: u32,
    exposure: ThermalExposure,
    incoming: u32,
    sleep: Option<(SleepSurface, TickSpan)>,
) -> Option<TickSpan> {
    let floor = thermal.warning_below_ppm().max(1);
    let (surface, duration) = sleep.unwrap_or((SleepSurface::Ground, TickSpan::ZERO));
    let sleep_ticks = if surface == SleepSurface::Ground {
        0
    } else {
        duration.value()
    };
    let mut elapsed = 0;
    loop {
        if comfort < floor {
            return Some(TickSpan::new(elapsed));
        }
        let sleeping = elapsed < sleep_ticks;
        let adjusted = body_exposure(
            exposure,
            wetness,
            if sleeping {
                surface
            } else {
                SleepSurface::Ground
            },
        );
        let next = settle_wetness(wetness, incoming, Energy::ZERO, thermal);
        if wetness == next && !sleeping {
            return thermal
                .ticks_until_unheated_discomfort(comfort, adjusted)
                .map(|remaining| TickSpan::new(elapsed + remaining.value()));
        }
        let loss = thermal.exposure_loss_ppm_per_tick(adjusted);
        let gain = thermal.resting_warmth_gain_ppm_per_tick(adjusted, comfort);
        let next_comfort = comfort
            .saturating_sub(loss)
            .saturating_add(gain.saturating_sub(loss.saturating_sub(comfort)))
            .min(SCALE);
        if sleeping && next == wetness && next_comfort == comfort {
            // The constant-weather recurrence reached an exact fixed point.
            // No sleeping tick can change either value until insulation ends.
            elapsed = sleep_ticks;
            continue;
        }
        comfort = next_comfort;
        wetness = next;
        elapsed += 1;
    }
}

#[cfg(test)]
#[path = "wetness_tests.rs"]
mod tests;
