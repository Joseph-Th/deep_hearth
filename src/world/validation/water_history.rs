//! Validate paid biological time against immutable daily residence evidence.

use std::collections::BTreeMap;

use crate::core::time::SimulationTick;
use crate::spatial::VoxelCoord;

use super::super::forage_cycle::moisture::{
    BASIN_ROOT_REACH_VOXELS, BASIN_ROOT_VERTICAL_REACH_VOXELS, RootMoisture, RootMoistureSurvey,
};
use super::super::trees::WOODLAND_WATER_TICKS;
use super::super::woodland_water::WoodlandWaterReceipt;
use super::super::{TreeRecord, WorldRegistry, WorldState};
use super::WorldValidationError;
use super::soil_history::SoilHistory;

struct AuditedReceipt<'a> {
    record: &'a WoodlandWaterReceipt,
    maximum_path_ppm: u32,
}

pub(super) struct WaterHistory<'a> {
    receipts: BTreeMap<VoxelCoord, Vec<AuditedReceipt<'a>>>,
}

impl<'a> WaterHistory<'a> {
    pub(super) fn validate(
        registry: &WorldRegistry,
        state: &'a WorldState,
        soil: &SoilHistory<'_>,
    ) -> Result<Self, WorldValidationError> {
        let mut receipts = BTreeMap::<VoxelCoord, Vec<AuditedReceipt<'a>>>::new();
        let mut previous = None;
        // Historical path caches live only for one terrain epoch. A later
        // cut may destroy a route without invalidating its earlier uptake.
        let mut cuts = state.soil_cuts().peekable();
        let mut surveys = BTreeMap::<VoxelCoord, RootMoistureSurvey>::new();
        for receipt in state.woodland_water() {
            let order = (receipt.at, receipt.root);
            let history = receipts.entry(receipt.origin).or_default();
            if receipt.at.value() == 0
                || !receipt.at.value().is_multiple_of(WOODLAND_WATER_TICKS)
                || receipt.water.is_zero()
                || receipt.store.value() == 0
                || previous.is_some_and(|prior| prior >= order)
                || history
                    .last()
                    .is_some_and(|prior| prior.record.at >= receipt.at)
                || receipt.root.y().abs_diff(receipt.basin.y()) > BASIN_ROOT_VERTICAL_REACH_VOXELS
                || receipt
                    .root
                    .x()
                    .abs_diff(receipt.basin.x())
                    .checked_add(receipt.root.z().abs_diff(receipt.basin.z()))
                    .is_none_or(|distance| distance > BASIN_ROOT_REACH_VOXELS)
                || !state.has_generated_terrain_at(receipt.basin)
            {
                return Err(WorldValidationError::InvalidTreeWaterUptake {
                    origin: receipt.origin,
                });
            }
            while cuts.peek().is_some_and(|cut| cut.at < receipt.at) {
                let _ = cuts.next();
                surveys.clear();
            }
            let before = SimulationTick::new(receipt.at.value() - 1);
            let survey = surveys
                .entry(receipt.basin)
                .or_insert_with(|| RootMoistureSurvey::from_springs([(receipt.basin, 1_000_000)]));
            let (RootMoisture::Basin { fraction_ppm }, Some(_)) = survey
                .best_with_cost(receipt.root, |cell| {
                    soil.historical_resistance(registry, state, cell, before)
                })
            else {
                return Err(WorldValidationError::InvalidTreeWaterUptake {
                    origin: receipt.origin,
                });
            };
            history.push(AuditedReceipt {
                record: receipt,
                maximum_path_ppm: fraction_ppm,
            });
            previous = Some(order);
        }
        Ok(Self { receipts })
    }

    pub(super) fn origins(&self) -> impl Iterator<Item = &VoxelCoord> {
        self.receipts.keys()
    }

    pub(super) fn last_at(&self, origin: VoxelCoord) -> SimulationTick {
        self.receipts
            .get(&origin)
            .and_then(|history| history.last())
            .map_or(SimulationTick::ZERO, |receipt| receipt.record.at)
    }

    /// Pulse settlement precedes direct actions at the same slow tick. Soil
    /// cuts can complete before the pulse or on later control substeps;
    /// reconstruct the earlier soil fraction as a conservative upper bound.
    /// The separate fluid ledger verifies the exact actual withdrawal.
    pub(super) fn replay(
        &self,
        mut tree: TreeRecord,
        soil: &SoilHistory<'_>,
        until: SimulationTick,
    ) -> Result<TreeRecord, WorldValidationError> {
        let origin = tree.origin_root();
        if let Some(history) = self.receipts.get(&origin) {
            let start =
                history.partition_point(|receipt| receipt.record.at <= tree.last_water_at());
            let end = history.partition_point(|receipt| receipt.record.at <= until);
            if start < end {
                for audited in &history[start..end] {
                    let receipt = audited.record;
                    tree = soil.replay(tree, receipt.at);
                    let before = SimulationTick::new(receipt.at.value() - 1);
                    let max = u128::from(tree.daily_water_ceiling(receipt.at))
                        * u128::from(soil.fraction_at(tree.root(), before))
                        * u128::from(audited.maximum_path_ppm)
                        / 1_000_000_000_000;
                    if receipt.root != tree.root()
                        || u128::from(receipt.water.microliters()) > max
                        || tree.wood_at(receipt.at).milligrams() >= 1_600_000_000
                    {
                        return Err(WorldValidationError::InvalidTreeWaterUptake { origin });
                    }
                    tree = tree
                        .with_water_uptake(receipt.at, receipt.water)
                        .ok_or(WorldValidationError::InvalidTreeWaterUptake { origin })?;
                }
            }
        }
        Ok(soil.replay(tree, until))
    }
}
