//! Conserved exchange of standing water and two physical soil horizons.

use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::world::{
    Precipitation, SpringMoistureFlux, WEATHER_FRONT_TICKS, generated_air_at, has_open_sky,
    spring_moisture_flux,
};

use super::catchment::CatchmentWater;
#[cfg(test)]
use super::catchment::largest_exact_mixing_exchange;
use super::rain_collection::{RainfallPlan, decide_rainfall, rate};
use super::soil_pores::{deep_soil_capacity, spring_soil_capacity};
use super::state::SpringSoilExchange;

const WATER_PER_FRONT: Volume = Volume::from_microliters(250_000);
const DEEP_WATER_PER_FRONT: Volume = Volume::from_microliters(62_500);
pub(super) const SNOW_PER_FRONT: Volume = Volume::from_microliters(20_000);

fn exchange_horizons(
    registries: &Registries,
    state: &AppState,
    water: &mut CatchmentWater,
    direction: SpringMoistureFlux,
) -> bool {
    match direction {
        SpringMoistureFlux::Drying => {
            let shallow = spring_soil_capacity(registries.world(), state, water.position);
            let deep = deep_soil_capacity(registries.world(), state, water.position);
            let percolated = water.percolate(DEEP_WATER_PER_FRONT, WATER_PER_FRONT, deep);
            let infiltrated = water.infiltrate(WATER_PER_FRONT, shallow);
            !percolated.is_zero() || !infiltrated.is_zero()
        }
        SpringMoistureFlux::Returning => {
            let shallow = spring_soil_capacity(registries.world(), state, water.position);
            let discharged = water.discharge(WATER_PER_FRONT);
            let recharged = water.recharge(DEEP_WATER_PER_FRONT, shallow);
            !discharged.is_zero() || !recharged.is_zero()
        }
        SpringMoistureFlux::Balanced => false,
    }
}

/// A discrete front pulse uses the final same-tick exposure and a separate
/// effective 0.02 m² catchment aperture, not unbounded runoff. No historical
/// catch-up for a basin that has not existed for the preceding interval.
fn capture_front_rain(
    registries: &Registries,
    state: &AppState,
    id: super::FluidStoreId,
    water: &mut CatchmentWater,
    at: SimulationTick,
    received: u128,
) -> Volume {
    let Some(previous) = at.value().checked_sub(WEATHER_FRONT_TICKS) else {
        return Volume::ZERO;
    };
    if state
        .fluid()
        .get_store(id)
        .is_none_or(|store| store.created_at().value() > previous)
        || !has_open_sky(registries, state, water.position)
    {
        return Volume::ZERO;
    }
    let Some(weather) = generated_air_at(registries, state, water.position, at) else {
        return Volume::ZERO;
    };
    let maximum = u128::from(rate(weather.precipitation()) * WEATHER_FRONT_TICKS)
        .min(u128::MAX - received) as u64;
    if maximum == 0 {
        return Volume::ZERO;
    }
    let shallow = spring_soil_capacity(registries.world(), state, water.position);
    water.capture_rain(
        Volume::from_microliters(maximum),
        weather.ambient_temperature(),
        shallow,
    )
}

/// Sampled phase exchange. Snow is represented at its melting point; a
/// positive air-temperature excess provides a bounded latent-heat budget.
fn settle_snow(
    registries: &Registries,
    state: &AppState,
    id: super::FluidStoreId,
    water: &mut CatchmentWater,
    at: SimulationTick,
) -> bool {
    let Some(weather) = generated_air_at(registries, state, water.position, at) else {
        return false;
    };
    if weather.precipitation() == Precipitation::Snow {
        let Some(previous) = at.value().checked_sub(WEATHER_FRONT_TICKS) else {
            return false;
        };
        if state
            .fluid()
            .get_store(id)
            .is_none_or(|store| store.created_at().value() > previous)
            || !has_open_sky(registries, state, water.position)
        {
            return false;
        }
        return !water.capture_snow(SNOW_PER_FRONT).is_zero();
    }
    let excess = weather
        .ambient_temperature()
        .millikelvin()
        .saturating_sub(crate::content::WATER_MELTING_POINT.millikelvin());
    let maximum = Volume::from_microliters((u64::from(excess) * 20).min(100_000));
    let shallow = spring_soil_capacity(registries.world(), state, water.position);
    !water.melt_snow(maximum, shallow).is_zero()
}

/// Checked finite-water exchange resolved against the final same-tick roof and world state.
pub(crate) struct NaturalWaterCyclePlan {
    changes: Vec<SpringSoilExchange>,
    rainfall: RainfallPlan,
    next_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NaturalWaterCycleError {
    RevisionExhausted,
}

pub(crate) fn decide_natural_water_cycle(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> Result<Option<NaturalWaterCyclePlan>, NaturalWaterCycleError> {
    let mut rainfall = decide_rainfall(registries, state, at);
    let changes = if at.value().is_multiple_of(WEATHER_FRONT_TICKS) {
        state
            .fluid()
            .spring_soil()
            .filter_map(|(id, _)| {
                let mut water = CatchmentWater::observe(state, id)?;
                let direction = spring_moisture_flux(registries, state, water.position, at);
                let exchanged = !water.is_empty()
                    && exchange_horizons(registries, state, &mut water, direction);
                let admitted =
                    capture_front_rain(registries, state, id, &mut water, at, rainfall.received);
                rainfall.received += u128::from(admitted.microliters());
                let snow_changed = settle_snow(registries, state, id, &mut water, at);
                (exchanged || !admitted.is_zero() || snow_changed).then(|| water.settle())
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if changes.is_empty() && rainfall.changes.is_empty() {
        return Ok(None);
    }
    let next_revision = state
        .fluid()
        .revision()
        .checked_add(1)
        .ok_or(NaturalWaterCycleError::RevisionExhausted)?;
    Ok(Some(NaturalWaterCyclePlan {
        changes,
        rainfall,
        next_revision,
    }))
}

pub(crate) fn apply_natural_water_cycle(state: &mut AppState, plan: Option<NaturalWaterCyclePlan>) {
    if let Some(plan) = plan {
        state.fluid_state_mut().apply_natural_water_exchange(
            plan.changes,
            plan.rainfall.changes,
            plan.rainfall.received,
            plan.next_revision,
        );
    }
}

#[cfg(test)]
#[path = "spring_cycle_tests.rs"]
mod tests;
