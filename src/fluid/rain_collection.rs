//! Finite aperture capture from the external precipitation boundary.
//! The atmosphere is not a persistent fluid store: every admitted microliter
//! has an explicit cumulative ingress receipt and exact incoming temperature.

use std::collections::BTreeSet;

use crate::content::FLUID_WATER;
use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::world::{Precipitation, generated_air_at, has_open_sky};

use super::catchment::largest_exact_mixing_exchange;
use super::physics::exact_mixed_temperature;
use super::{FluidContents, FluidStoreId, FluidStoreRecord};

/// A 0.02 m² mouth intercepts 5 or 25 mm/hour over a 3.6-second tick.
pub(super) const MAX_RAIN_PER_TICK_UL: u64 = 500;

pub(super) fn rate(kind: Precipitation) -> u64 {
    match kind {
        Precipitation::Rain => 100,
        Precipitation::Downpour => MAX_RAIN_PER_TICK_UL,
        Precipitation::Dry | Precipitation::Snow => 0,
    }
}

/// Atmospheric intake ceiling for one exposed collection aperture per slow tick.
/// Actual capture can be less because of finite capacity, exact temperature
/// mixing, and competition with other eligible jars in the same column.
#[must_use]
pub fn rain_collection_aperture_per_tick(kind: Precipitation) -> Volume {
    Volume::from_microliters(rate(kind))
}

fn capture(
    store: &FluidStoreRecord,
    maximum: Volume,
    temperature: crate::core::quantity::Temperature,
) -> Option<(FluidContents, Volume)> {
    let space = store.capacity().checked_sub(store.stored_volume())?;
    let incoming = maximum.min(space);
    let existing = store
        .contents()
        .map_or((Volume::ZERO, temperature), |contents| {
            (contents.volume(), contents.temperature())
        });
    let amount = largest_exact_mixing_exchange(existing, temperature, incoming)?;
    let combined = existing.0.checked_add(amount)?;
    let mixed = exact_mixed_temperature(existing, (amount, temperature), combined).ok()?;
    Some((
        FluidContents {
            fluid: FLUID_WATER,
            volume: combined,
            temperature: mixed,
        },
        amount,
    ))
}

pub(super) struct RainfallPlan {
    pub(super) changes: Vec<(FluidStoreId, FluidContents)>,
    pub(super) received: u128,
}

pub(super) fn decide_rainfall(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> RainfallPlan {
    let fluid = state.fluid();
    let mut plan = RainfallPlan {
        changes: Vec::new(),
        received: fluid.rainwater_received_ul(),
    };
    // The coarse collection aperture is allocated to at most one eligible
    // jar per horizontal column per tick, in stable store identity order.
    let mut used = BTreeSet::new();
    for (&id, &activated) in &fluid.rain_collectors {
        if at <= activated {
            continue;
        }
        let Some(position) = state.logistics().fluid_store_position(id) else {
            continue;
        };
        let column = (position.x(), position.z());
        if used.contains(&column) {
            continue;
        }
        let Some(weather) = generated_air_at(registries, state, position, at) else {
            continue;
        };
        let maximum = rain_collection_aperture_per_tick(weather.precipitation()).microliters();
        if maximum == 0 || !has_open_sky(registries, state, position) {
            continue;
        }
        let Some(store) = fluid.get_store(id) else {
            continue;
        };
        let headroom = (u128::MAX - plan.received).min(u128::from(maximum)) as u64;
        if let Some((contents, amount)) = capture(
            store,
            Volume::from_microliters(headroom),
            weather.ambient_temperature(),
        ) {
            plan.received += u128::from(amount.microliters());
            plan.changes.push((id, contents));
            used.insert(column);
        }
    }
    plan
}

#[cfg(test)]
#[path = "rain_collection_tests.rs"]
mod tests;
