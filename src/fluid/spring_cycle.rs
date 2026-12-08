//! Conserved exchange of standing water and two physical soil horizons.

use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::world::{SpringMoistureFlux, WEATHER_FRONT_TICKS, spring_moisture_flux};

use super::catchment::CatchmentWater;
#[cfg(test)]
use super::catchment::largest_exact_mixing_exchange;
use super::rain_collection::{RainfallPlan, decide_rainfall};
use super::soil_pores::{deep_soil_capacity, spring_soil_capacity};
use super::state::SpringSoilExchange;

const WATER_PER_FRONT: Volume = Volume::from_microliters(250_000);
const DEEP_WATER_PER_FRONT: Volume = Volume::from_microliters(62_500);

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
    let rainfall = decide_rainfall(registries, state, at);
    let changes = if at.value().is_multiple_of(WEATHER_FRONT_TICKS) {
        state
            .fluid()
            .spring_soil()
            .filter_map(|(id, _)| {
                let mut water = CatchmentWater::observe(state, id)?;
                if water.is_empty() {
                    return None;
                }
                let direction = spring_moisture_flux(registries, state, water.position, at);
                exchange_horizons(registries, state, &mut water, direction).then(|| water.settle())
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
