//! Replay resource-funded woodland growth in chronological settlement order.

use std::collections::BTreeMap;

use crate::core::time::SimulationTick;
use crate::spatial::VoxelCoord;

use super::super::forage_cycle::moisture::{
    BASIN_ROOT_REACH_VOXELS, BASIN_ROOT_VERTICAL_REACH_VOXELS, RootMoisture, RootMoistureSurvey,
    rooted_soil_footprint,
};
use super::super::trees::{TreeIdentity, WOODLAND_WATER_TICKS};
use super::super::woodland_drought::HydricReceipt;
use super::super::woodland_light::TreeLightReceipt;
use super::super::woodland_nutrients::{
    NUTRIENT_REACH, WOODLAND_NUTRIENT_TICKS, WoodlandNutrientReceipt, nutrient_path_ppm,
};
use super::super::woodland_water::WoodlandWaterReceipt;
use super::super::{TreeRecord, WorldRegistry, WorldState};
use super::WorldValidationError;
use super::soil_history::SoilHistory;

#[derive(Clone, Copy)]
enum PaidGrowth<'a> {
    Water(&'a WoodlandWaterReceipt),
    Nutrient(&'a WoodlandNutrientReceipt),
    Hydric(&'a HydricReceipt),
    Light(&'a TreeLightReceipt),
}

impl PaidGrowth<'_> {
    fn key(self) -> (SimulationTick, u8) {
        match self {
            Self::Water(receipt) => (receipt.at, 0),
            Self::Nutrient(receipt) => (receipt.at, 1),
            Self::Hydric(receipt) => (receipt.at, 2),
            Self::Light(receipt) => (receipt.at, 3),
        }
    }

    fn error(self) -> WorldValidationError {
        match self {
            Self::Water(receipt) => WorldValidationError::InvalidTreeWaterUptake {
                origin: receipt.origin,
            },
            Self::Nutrient(receipt) => receipt.error(),
            Self::Hydric(receipt) => receipt.error(),
            Self::Light(receipt) => receipt.error(),
        }
    }

    fn replay(
        self,
        tree: TreeRecord,
        soil_ppm: u32,
        path_ppm: u32,
    ) -> Result<TreeRecord, WorldValidationError> {
        let error = self.error();
        let scale = u128::from(soil_ppm) * u128::from(path_ppm);
        match self {
            Self::Water(receipt) => {
                let max =
                    u128::from(tree.daily_water_ceiling(receipt.at)) * scale / 1_000_000_000_000;
                if receipt.root != tree.root()
                    || u128::from(receipt.water.microliters()) > max
                    || tree.wood_at(receipt.at).milligrams() >= 1_600_000_000
                {
                    return Err(error);
                }
                tree.with_water_uptake(receipt.at, receipt.water)
                    .ok_or(error)
            }
            Self::Nutrient(receipt) => {
                let max = u128::from(tree.monthly_nutrient_ceiling(receipt.at)) * scale
                    / 1_000_000_000_000;
                if receipt.root != tree.root() || u128::from(receipt.minerals.milligrams()) > max {
                    return Err(error);
                }
                tree.with_nutrient_uptake(receipt.at, receipt.minerals)
                    .ok_or(error)
            }
            Self::Hydric(receipt) => receipt.replay(tree),
            Self::Light(receipt) => receipt.replay(tree),
        }
    }
}

struct AuditedReceipt<'a> {
    record: PaidGrowth<'a>,
    maximum_path_ppm: u32,
}

pub(super) struct GrowthHistory<'a> {
    receipts: BTreeMap<TreeIdentity, Vec<AuditedReceipt<'a>>>,
}

impl<'a> GrowthHistory<'a> {
    pub(super) fn validate(
        registry: &WorldRegistry,
        state: &'a WorldState,
        soil: &SoilHistory<'_>,
    ) -> Result<Self, WorldValidationError> {
        let mut receipts = BTreeMap::<TreeIdentity, Vec<AuditedReceipt<'a>>>::new();
        let mut previous = None;
        // Historical path caches live only for one terrain epoch. A later
        // cut may destroy a route without invalidating its earlier uptake.
        let mut cuts = state.soil_cuts().peekable();
        let mut surveys = BTreeMap::<VoxelCoord, RootMoistureSurvey>::new();
        for receipt in state.woodland_water() {
            let order = (receipt.at, receipt.root);
            let history = receipts.entry(receipt.identity()).or_default();
            if receipt.at.value() == 0
                || !receipt.at.value().is_multiple_of(WOODLAND_WATER_TICKS)
                || receipt.water.is_zero()
                || receipt.store.value() == 0
                || previous.is_some_and(|prior| prior >= order)
                || history
                    .last()
                    .is_some_and(|prior| prior.record.key().0 >= receipt.at)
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
                record: PaidGrowth::Water(receipt),
                maximum_path_ppm: fraction_ppm,
            });
            previous = Some(order);
        }
        audit_nutrients(registry, state, soil, &mut receipts)?;
        audit_hydric(registry, state, soil, &mut receipts)?;
        let mut previous_light = None;
        for receipt in state.woodland_light() {
            let order = (receipt.at, receipt.root);
            if !receipt.valid_transition() || previous_light.is_some_and(|prior| prior >= order) {
                return Err(receipt.error());
            }
            receipts
                .entry(receipt.identity)
                .or_default()
                .push(AuditedReceipt {
                    record: PaidGrowth::Light(receipt),
                    maximum_path_ppm: 0,
                });
            previous_light = Some(order);
        }
        // Water and mineral uptake settle before hydric stress, population and light.
        for history in receipts.values_mut() {
            history.sort_unstable_by_key(|receipt| receipt.record.key());
            for pair in history.windows(2) {
                if pair[0].record.key() >= pair[1].record.key() {
                    return Err(pair[1].record.error());
                }
            }
        }
        Ok(Self { receipts })
    }

    pub(super) fn origins(&self) -> impl Iterator<Item = &TreeIdentity> {
        self.receipts.keys()
    }

    pub(super) fn orphan_error(&self, origin: TreeIdentity) -> WorldValidationError {
        self.receipts[&origin][0].record.error()
    }

    pub(super) fn last_at(&self, origin: TreeIdentity) -> SimulationTick {
        self.receipts
            .get(&origin)
            .and_then(|history| history.last())
            .map_or(SimulationTick::ZERO, |receipt| receipt.record.key().0)
    }

    /// Pulse settlement precedes direct actions at the same slow tick. Soil
    /// cuts can complete before the pulse or on later control substeps;
    /// reconstruct the earlier soil fraction as a conservative upper bound.
    /// Cross-owner custody separately verifies the exact physical transfers.
    pub(super) fn replay(
        &self,
        mut tree: TreeRecord,
        soil: &SoilHistory<'_>,
        until: SimulationTick,
    ) -> Result<TreeRecord, WorldValidationError> {
        let origin = tree.identity();
        if let Some(history) = self.receipts.get(&origin) {
            let last = (tree.last_water_at(), 0)
                .max((tree.last_nutrient_at(), 1))
                .max((tree.last_hydric_at(), 2))
                .max((tree.last_light_at(), 3));
            let start = history.partition_point(|receipt| receipt.record.key() <= last);
            let end = history.partition_point(|receipt| receipt.record.key().0 <= until);
            if start < end {
                for audited in &history[start..end] {
                    let at = audited.record.key().0;
                    tree = soil.replay(tree, at);
                    let before = SimulationTick::new(at.value() - 1);
                    tree = audited.record.replay(
                        tree,
                        soil.fraction_at(tree.root(), before),
                        audited.maximum_path_ppm,
                    )?;
                }
            }
        }
        Ok(soil.replay(tree, until))
    }
}

fn audit_hydric<'a>(
    registry: &WorldRegistry,
    state: &'a WorldState,
    soil: &SoilHistory<'_>,
    receipts: &mut BTreeMap<TreeIdentity, Vec<AuditedReceipt<'a>>>,
) -> Result<(), WorldValidationError> {
    let mut previous = None;
    let mut cuts = state.soil_cuts().peekable();
    let mut surveys = BTreeMap::new();
    for receipt in state.woodland_hydric() {
        let order = (receipt.at, receipt.root);
        if !receipt.valid_transition() || previous.is_some_and(|prior| prior >= order) {
            return Err(receipt.error());
        }
        while cuts.peek().is_some_and(|cut| cut.at < receipt.at) {
            let _ = cuts.next();
            surveys.clear();
        }
        if let Some(source) = receipt.source {
            let before = SimulationTick::new(receipt.at.value() - 1);
            let survey = surveys
                .entry((source.basin, source.available_ppm))
                .or_insert_with(|| {
                    RootMoistureSurvey::from_springs([(source.basin, source.available_ppm)])
                });
            let (RootMoisture::Basin { fraction_ppm }, Some(_)) = survey
                .best_with_cost(receipt.root, |cell| {
                    soil.historical_resistance(registry, state, cell, before)
                })
            else {
                return Err(receipt.error());
            };
            if source.delivered_ppm > fraction_ppm {
                return Err(receipt.error());
            }
        }
        receipts
            .entry(receipt.identity)
            .or_default()
            .push(AuditedReceipt {
                record: PaidGrowth::Hydric(receipt),
                maximum_path_ppm: 0,
            });
        previous = Some(order);
    }
    Ok(())
}

fn audit_nutrients<'a>(
    registry: &WorldRegistry,
    state: &'a WorldState,
    soil: &SoilHistory<'_>,
    receipts: &mut BTreeMap<TreeIdentity, Vec<AuditedReceipt<'a>>>,
) -> Result<(), WorldValidationError> {
    let mut previous = None;
    let mut cuts = state.soil_cuts().peekable();
    let mut footprints = BTreeMap::new();
    for receipt in state.woodland_nutrients() {
        let order = (receipt.at, receipt.root);
        let record = PaidGrowth::Nutrient(receipt);
        if receipt.at.value() == 0
            || !receipt.at.value().is_multiple_of(WOODLAND_NUTRIENT_TICKS)
            || receipt.minerals.is_zero()
            || receipt
                .processed()
                .is_none_or(|processed| processed > receipt.source_before)
            || previous.is_some_and(|prior| prior >= order)
            || !state.has_generated_terrain_at(receipt.site)
        {
            return Err(record.error());
        }
        while cuts.peek().is_some_and(|cut| cut.at < receipt.at) {
            let _ = cuts.next();
            footprints.clear();
        }
        let before = SimulationTick::new(receipt.at.value() - 1);
        let footprint = footprints.entry(receipt.root).or_insert_with(|| {
            rooted_soil_footprint(receipt.root, NUTRIENT_REACH, &|cell| {
                soil.historical_resistance(registry, state, cell, before)
            })
        });
        let y = receipt
            .site
            .y()
            .checked_sub(1)
            .ok_or_else(|| record.error())?;
        let cost = footprint
            .get(&VoxelCoord::new(receipt.site.x(), y, receipt.site.z()))
            .ok_or_else(|| record.error())?;
        receipts
            .entry(receipt.identity())
            .or_default()
            .push(AuditedReceipt {
                record,
                maximum_path_ppm: nutrient_path_ppm(*cost),
            });
        previous = Some(order);
    }
    Ok(())
}
