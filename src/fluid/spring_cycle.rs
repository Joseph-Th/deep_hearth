//! Conserved exchange of standing water and finite shallow catchment moisture.

use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::world::{SpringMoistureFlux, WEATHER_FRONT_TICKS, spring_moisture_flux};

use super::catchment::CatchmentWater;
#[cfg(test)]
use super::catchment::largest_exact_mixing_exchange;
use super::soil_pores::spring_soil_capacity;
use super::state::SpringSoilExchange;

const WATER_PER_FRONT: Volume = Volume::from_microliters(250_000);

/// Checked finite-water exchange resolved against the final same-tick roof and world state.
pub(crate) struct NaturalWaterCyclePlan {
    changes: Vec<SpringSoilExchange>,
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
    if !at.value().is_multiple_of(WEATHER_FRONT_TICKS) {
        return Ok(None);
    }
    let changes = state
        .fluid()
        .spring_soil()
        .filter_map(|(id, _)| {
            let mut water = CatchmentWater::observe(state, id)?;
            if water.is_empty() {
                return None;
            }
            let direction = spring_moisture_flux(registries, state, water.position, at);
            let moved = match direction {
                SpringMoistureFlux::Drying => {
                    let pores = spring_soil_capacity(registries.world(), state, water.position);
                    water.infiltrate(WATER_PER_FRONT, pores)
                }
                SpringMoistureFlux::Returning => water.discharge(WATER_PER_FRONT),
                SpringMoistureFlux::Balanced => Volume::ZERO,
            };
            (!moved.is_zero()).then(|| water.settle())
        })
        .collect::<Vec<_>>();
    if changes.is_empty() {
        return Ok(None);
    }
    let next_revision = state
        .fluid()
        .revision()
        .checked_add(1)
        .ok_or(NaturalWaterCycleError::RevisionExhausted)?;
    Ok(Some(NaturalWaterCyclePlan {
        changes,
        next_revision,
    }))
}

pub(crate) fn apply_natural_water_cycle(state: &mut AppState, plan: Option<NaturalWaterCyclePlan>) {
    if let Some(plan) = plan {
        state
            .fluid_state_mut()
            .apply_spring_soil_exchange(plan.changes, plan.next_revision);
    }
}

#[cfg(test)]
#[path = "spring_cycle_tests.rs"]
mod tests;
