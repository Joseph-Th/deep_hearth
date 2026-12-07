//! Slow passive cooling of fired ware and selected solid reaction products in exposed stationary custody.
//!
//! This is a bounded lumped-temperature model, not a heat diffusion solver. The
//! environment is an unmodeled energy sink, like passive energy-store dissipation.
//! No energy is credited to stores or to the player.

use crate::content::{
    FORM_FIRED_CROCK, FORM_FIRED_INGOT_MOLD, FORM_MATTE, FORM_REDUCED_BLOOM, MATERIAL_CLAY,
    MATERIAL_IRON, MATERIAL_IRON_SULFIDE,
};
use crate::core::quantity::Temperature;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::material::{CommodityKey, MAX_HAND_SAFE_MATERIAL_TEMPERATURE};
use crate::registry::Registries;

use super::{MaterialLotId, StockpileId};

/// 20 slow ticks = 72 seconds. Reduce the positive temperature excess by
/// 1/30 per interval (roughly 25 minutes half-life). Quantization rounds the
/// decrement upward to one millikelvin near equilibrium, never below ambient.
const INTERVAL: u64 = 20;
const EXCESS_DIVISOR: u32 = 30;

fn passively_cools(commodity: CommodityKey) -> bool {
    matches!(
        (commodity.material(), commodity.form()),
        (MATERIAL_CLAY, FORM_FIRED_CROCK | FORM_FIRED_INGOT_MOLD)
            | (MATERIAL_IRON, FORM_REDUCED_BLOOM)
            | (MATERIAL_IRON_SULFIDE, FORM_MATTE)
    )
}

fn cooled_temperature(current: Temperature, ambient: Temperature) -> Temperature {
    let excess = current.millikelvin().saturating_sub(ambient.millikelvin());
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
    #[must_use]
    pub const fn handling_horizon(self) -> Option<TickSpan> {
        self.handling_horizon
    }
}

fn handling_horizon(
    mut hottest: Temperature,
    ambient: Temperature,
    at: SimulationTick,
) -> Option<TickSpan> {
    if hottest <= MAX_HAND_SAFE_MATERIAL_TEMPERATURE {
        return Some(TickSpan::ZERO);
    }
    if ambient > MAX_HAND_SAFE_MATERIAL_TEMPERATURE {
        return None;
    }
    let mut pulses = 0_u64;
    while hottest > MAX_HAND_SAFE_MATERIAL_TEMPERATURE {
        hottest = cooled_temperature(hottest, ambient);
        pulses += 1;
    }
    Some(TickSpan::new(pulses * INTERVAL - at.value() % INTERVAL))
}

/// Observe supported passive-cooling commodities only in the standing player's open ground stockpile.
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
    let hottest = state
        .inventory()
        .lot_ids(stockpile)
        .filter_map(|id| state.inventory().get_lot(id))
        .filter(|lot| passively_cools(lot.commodity()))
        .map(|lot| lot.temperature())
        .max()?;
    Some(AmbientSolidCoolingProjection {
        hottest,
        ambient,
        handling_horizon: handling_horizon(hottest, ambient, state.tick()),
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
            if !passively_cools(lot.commodity()) || lot.latest_created_at() >= at {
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
