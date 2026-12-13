//! Slow passive sensible cooling of solid material in exposed stationary custody.
//!
//! This is a bounded lumped-temperature model, not a heat diffusion solver. The
//! environment is an unmodeled energy sink, like passive energy-store dissipation.
//! No energy is credited to stores or to the player.

use crate::core::quantity::Temperature;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::material::{CommodityKey, MAX_HAND_SAFE_MATERIAL_TEMPERATURE, MaterialPhase};
use crate::registry::Registries;

use super::{MaterialLotId, StockpileId};

/// 20 slow ticks = 72 seconds. Reduce the positive temperature excess by
/// 1/30 per interval (roughly 25 minutes half-life). Quantization rounds the
/// decrement upward to one millikelvin near equilibrium, never below the target.
const INTERVAL: u64 = 20;
const EXCESS_DIVISOR: u32 = 30;
/// Raw gathering and ordinary production deliver nominal 20 C stock. This
/// bounded excess-heat model stops at that baseline; general sub-ambient
/// material heat exchange needs a two-way model and physical mixing rules.
const NOMINAL_STOCK_TEMPERATURE: Temperature = Temperature::from_millikelvin(293_150);

fn passively_cools(registries: &Registries, commodity: CommodityKey) -> bool {
    registries
        .materials()
        .get_form(commodity.form())
        .is_some_and(|form| form.phase() == MaterialPhase::Solid)
}

fn cooling_target(ambient: Temperature) -> Temperature {
    ambient.max(NOMINAL_STOCK_TEMPERATURE)
}

fn cooled_temperature(current: Temperature, ambient: Temperature) -> Temperature {
    let target = cooling_target(ambient);
    let excess = current.millikelvin().saturating_sub(target.millikelvin());
    Temperature::from_millikelvin(current.millikelvin() - excess.div_ceil(EXCESS_DIVISOR))
}

pub(crate) fn ambient_at_ground(
    registries: &Registries,
    state: &AppState,
    stockpile: StockpileId,
    at: SimulationTick,
) -> Option<Temperature> {
    let store = state.inventory().get_stockpile(stockpile)?;
    if store.enclosure().is_some() || store.supported_by().is_some() {
        return None;
    }
    let position = state.logistics().stationary_stockpile_position(stockpile)?;
    Some(crate::world::generated_air_at(registries, state, position, at)?.ambient_temperature())
}

/// Exact-local hottest passively cooling solid temperature and a conditional handling horizon.
/// The horizon assumes unchanged ambient air and uninterrupted cooling pulses;
/// it is a projection, never an authorization to transfer hot matter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSolidCoolingProjection {
    hottest: Temperature,
    ambient: Temperature,
    handling_horizon: Option<TickSpan>,
    ready_horizon: Option<TickSpan>,
    contains_food: bool,
}

impl AmbientSolidCoolingProjection {
    #[must_use]
    pub const fn hottest(self) -> Temperature {
        self.hottest
    }
    #[must_use]
    pub const fn ambient(self) -> Temperature {
        self.ambient
    }

    /// Lower bound of the one-way excess-heat cooling model, not a warming target.
    #[must_use]
    pub fn cooling_floor(self) -> Temperature {
        cooling_target(self.ambient)
    }
    #[must_use]
    pub const fn handling_horizon(self) -> Option<TickSpan> {
        self.handling_horizon
    }

    /// Time until all solids are hand-safe and foods are below their upper intake limit.
    pub const fn ready_horizon(self) -> Option<TickSpan> {
        self.ready_horizon
    }

    pub const fn contains_food(self) -> bool {
        self.contains_food
    }
}

fn handling_horizon(
    hottest: Temperature,
    ambient: Temperature,
    at: SimulationTick,
) -> Option<TickSpan> {
    horizon_to_limit(hottest, ambient, at, MAX_HAND_SAFE_MATERIAL_TEMPERATURE)
}

fn horizon_to_limit(
    mut hottest: Temperature,
    ambient: Temperature,
    at: SimulationTick,
    maximum: Temperature,
) -> Option<TickSpan> {
    if hottest <= maximum {
        return Some(TickSpan::ZERO);
    }
    if cooling_target(ambient) > maximum {
        return None;
    }
    let mut pulses = 0_u64;
    while hottest > maximum {
        hottest = cooled_temperature(hottest, ambient);
        pulses += 1;
    }
    Some(TickSpan::new(pulses * INTERVAL - at.value() % INTERVAL))
}

/// Observe solids only in the standing player's open ground stockpile.
pub fn project_player_ambient_solid_cooling(
    registries: &Registries,
    state: &AppState,
    stockpile: StockpileId,
) -> Option<AmbientSolidCoolingProjection> {
    let position = state.player_observation_position()?;
    if state.logistics().stationary_stockpile_position(stockpile) != Some(position) {
        return None;
    }
    let ambient = ambient_at_ground(registries, state, stockpile, state.tick())?;
    let solids = || {
        state
            .inventory()
            .lot_ids(stockpile)
            .filter_map(|id| state.inventory().get_lot(id))
            .filter(|lot| passively_cools(registries, lot.commodity()))
    };
    let hottest = solids().map(|lot| lot.temperature()).max()?;
    let handling = handling_horizon(hottest, ambient, state.tick());
    let mut contains_food = false;
    let mut ready = handling;
    for lot in solids() {
        if let Some(food) = registries.survival().get_food(lot.commodity()) {
            contains_food = true;
            let intake = horizon_to_limit(
                lot.temperature(),
                ambient,
                state.tick(),
                food.consumption_temperature().maximum(),
            );
            ready = ready.zip(intake).map(|(a, b)| a.max(b));
        }
    }
    Some(AmbientSolidCoolingProjection {
        hottest,
        ambient,
        handling_horizon: handling,
        ready_horizon: ready,
        contains_food,
    })
}

fn changes(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> Vec<(MaterialLotId, Temperature)> {
    state
        .inventory()
        .lots()
        .filter_map(|lot| {
            if lot.temperature() <= NOMINAL_STOCK_TEMPERATURE
                || !passively_cools(registries, lot.commodity())
                || lot.latest_created_at() >= at
            {
                return None;
            }
            let ambient = ambient_at_ground(registries, state, lot.stockpile(), at)?;
            let target = cooled_temperature(lot.temperature(), ambient);
            (target < lot.temperature()).then_some((lot.id(), target))
        })
        .collect()
}

/// Run only after other inventory writers have settled, before committing the
/// clock. Incoming products do not cool on its creation tick; admitted work's
/// future revisions remain reserved. No lot identity, mass, form or history changes.
pub(crate) fn apply_ambient_solid_cooling(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if !at.value().is_multiple_of(INTERVAL) || !state.can_spend_inventory_revisions(1) {
        return;
    }
    let changes = changes(registries, state, at);
    if changes.is_empty() {
        return;
    }
    let inventory = state.inventory_state_mut();
    for (id, temperature) in changes {
        let lot = inventory.lots.get_mut(&id).expect("planned cooling lot");
        lot.profile.temperature = temperature;
    }
    inventory.apply_revision(inventory.revision() + 1);
}

#[cfg(test)]
#[path = "ambient_cooling_tests.rs"]
mod tests;
