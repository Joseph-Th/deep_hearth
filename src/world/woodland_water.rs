//! Daily, physically funded woodland growth through the shared root-water system.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::fluid::{FluidStoreId, RootWaterAllocation, root_water_sources};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::WorldValidationError;
use super::forage_cycle::moisture::{BASIN_ROOT_REACH_VOXELS, RootMoisture, RootMoistureSurvey};
use super::trees::WOODLAND_WATER_TICKS;

/// Only actual funded uptake creates a receipt. The paired fluid-owner
/// cumulative withdrawal is audited separately from conserved liquid volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WoodlandWaterReceipt {
    pub(crate) origin: VoxelCoord,
    pub(crate) born: SimulationTick,
    pub(crate) root: VoxelCoord,
    pub(crate) basin: VoxelCoord,
    pub(crate) store: FluidStoreId,
    pub(crate) at: SimulationTick,
    pub(crate) water: Volume,
}

impl WoodlandWaterReceipt {
    pub(super) fn identity(self) -> super::trees::TreeIdentity {
        super::trees::TreeIdentity::new(self.origin, self.born)
    }
}

/// Once per day, after the weather exchange and forage settlement, living
/// trees compete in stable root order for remaining reachable spring water.
/// No future water is assumed; baseline dry growth remains analytic.
pub(crate) fn apply_natural_woodland_water_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if at.value() == 0
        || !at.value().is_multiple_of(WOODLAND_WATER_TICKS)
        || !state.can_spend_world_revisions(1)
        || state.fluid().revision() == u64::MAX
        || state.world().woodland_water_settled_at_or_after(at)
    {
        return;
    }
    let sources = root_water_sources(state)
        .filter(|(_, ppm)| *ppm != 0)
        .collect::<Vec<_>>();
    if sources.is_empty() {
        return;
    }
    // Bound candidates by the existing indexed basin footprints, rather
    // than traversing every tree in the explored world.
    let roots = sources
        .iter()
        .flat_map(|(basin, _)| {
            state
                .world()
                .trees_near_horizontal(*basin, BASIN_ROOT_REACH_VOXELS as i64)
                .map(|tree| tree.root())
        })
        .collect::<BTreeSet<_>>();
    let mut survey = RootMoistureSurvey::from_springs(sources);
    let mut allocation = RootWaterAllocation::default();
    let chopping = state
        .player_work()
        .active()
        .and_then(crate::labor::PlayerWork::tree_felling)
        .map(|work| work.root());
    let mut receipts = Vec::new();
    for root in roots {
        let tree = *state.world().tree_at(root).expect("indexed living tree");
        // Active chopping was admitted against the start-time tree mass.
        // Optional uptake must not change that historical work contract.
        if chopping == Some(root) || tree.wanted_water(at, 1_000_000).is_zero() {
            continue;
        }
        let Some(crown_y) = root.y().checked_add(2) else {
            continue;
        };
        if !super::sky::has_open_sky(
            registries,
            state,
            VoxelCoord::new(root.x(), crown_y, root.z()),
        ) {
            continue;
        }
        let (RootMoisture::Basin { fraction_ppm }, Some(basin)) =
            survey.best_at(registries.world(), state.world(), root)
        else {
            continue;
        };
        let wanted = tree.wanted_water(at, fraction_ppm);
        let Some((store, water, remaining_ppm)) = allocation.draw_woodland(state, basin, wanted)
        else {
            continue;
        };
        survey.record_draw(basin, remaining_ppm);
        if !water.is_zero() {
            receipts.push(WoodlandWaterReceipt {
                origin: tree.origin_root(),
                born: tree.sprouted_at(),
                root,
                basin,
                store,
                at,
                water,
            });
        }
    }
    if !receipts.is_empty() {
        let revision = state
            .world()
            .revision()
            .checked_add(1)
            .expect("reserved world revision");
        allocation.apply(state);
        state
            .world_state_mut()
            .apply_woodland_water(receipts, revision);
    }
}

/// Both owner histories must describe the same actual withdrawals. A
/// historical basin need not still have standing water or an intact path.
pub(crate) fn validate_woodland_water_custody(
    state: &AppState,
) -> Result<(), WorldValidationError> {
    let basins = state.fluid().spring_soil().collect::<BTreeMap<_, _>>();
    let mut totals = BTreeMap::<FluidStoreId, u128>::new();
    let mut day = None;
    let mut daily = BTreeMap::<FluidStoreId, Volume>::new();
    for receipt in state.world().woodland_water() {
        let error = WorldValidationError::InvalidTreeWaterUptake {
            origin: receipt.origin,
        };
        let Some(soil) = basins.get(&receipt.store) else {
            return Err(error);
        };
        let Some(store) = state.fluid().get_store(receipt.store) else {
            return Err(error);
        };
        if receipt.at > state.tick()
            || receipt.at < store.created_at()
            || receipt.basin != soil.position
            || receipt.water > store.capacity()
        {
            return Err(error);
        }
        if day != Some(receipt.at) {
            daily.clear();
            day = Some(receipt.at);
        }
        let day_total = daily.entry(receipt.store).or_insert(Volume::ZERO);
        *day_total = day_total
            .checked_add(receipt.water)
            .ok_or_else(|| error.clone())?;
        if *day_total > store.capacity() {
            return Err(error);
        }
        let total = totals.entry(receipt.store).or_default();
        *total = total
            .checked_add(u128::from(receipt.water.microliters()))
            .ok_or(error)?;
    }
    for (store, soil) in basins {
        if totals.get(&store).copied().unwrap_or_default() != soil.woodland_withdrawn_ul {
            return Err(WorldValidationError::InvalidTreeWaterUptake {
                origin: soil.position,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "woodland_water_tests.rs"]
mod tests;
