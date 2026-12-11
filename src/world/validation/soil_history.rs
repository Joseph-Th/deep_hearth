//! Reconstruct the soil mass seen by living and previously felled woodland.
//! A cut receipt is a physical mass change, not a free-form growth multiplier.

use crate::content::BLOCK_STATE_SOIL;
use crate::core::quantity::Mass;
use crate::core::time::SimulationTick;
use crate::spatial::VoxelCoord;
use std::collections::BTreeMap;

use super::super::state::SoilCutRecord;
use super::super::trees::root_soil_fraction;
use super::super::{BlockStateId, TreeRecord, WorldRegistry, WorldState};
use super::WorldValidationError;

pub(in crate::world) struct SoilHistory<'a> {
    full: Mass,
    cuts: BTreeMap<VoxelCoord, Vec<&'a SoilCutRecord>>,
}

fn floor(root: VoxelCoord) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        root.x(),
        root.y().checked_sub(1)?,
        root.z(),
    ))
}

impl<'a> SoilHistory<'a> {
    pub(in crate::world) fn validate(
        registry: &WorldRegistry,
        state: &'a WorldState,
    ) -> Result<Self, WorldValidationError> {
        let full = registry
            .represented_mass_for_state(BLOCK_STATE_SOIL)
            .unwrap_or(Mass::ZERO);
        let mut cuts = BTreeMap::<VoxelCoord, Vec<&SoilCutRecord>>::new();
        let mut previous_tick = None;
        for cut in state.soil_cuts() {
            let history = cuts.entry(cut.cell).or_default();
            let before = history.last().map_or(full, |last| last.remaining);
            if cut.before != before
                || cut.before.is_zero()
                || cut.remaining == cut.before
                || cut.remaining > full
                || cut
                    .remaining
                    .checked_sub(cut.before)
                    .is_some_and(|added| added > super::super::backfill::BACKFILL_BATCH)
                || previous_tick.is_some_and(|previous| previous > cut.at)
            {
                return Err(WorldValidationError::InvalidSoilCutHistory { cell: cut.cell });
            }
            history.push(cut);
            previous_tick = Some(cut.at);
        }
        for (&cell, history) in &cuts {
            let remaining = history.last().expect("nonempty cut history").remaining;
            let expected = if remaining.is_zero() {
                BlockStateId::AIR
            } else {
                BLOCK_STATE_SOIL
            };
            if state.block_at(cell) != Some(expected)
                || state.represented_mass_at(registry, cell) != Some(remaining)
            {
                return Err(WorldValidationError::InvalidSoilCutHistory { cell });
            }
        }
        Ok(Self { full, cuts })
    }

    pub(super) fn fraction_at(&self, root: VoxelCoord, at: SimulationTick) -> u32 {
        let remaining = floor(root)
            .and_then(|cell| self.cuts.get(&cell))
            .and_then(|history| {
                let end = history.partition_point(|cut| cut.at <= at);
                history.get(end.checked_sub(1)?).map(|cut| cut.remaining)
            })
            .unwrap_or(self.full);
        root_soil_fraction(remaining, self.full)
    }

    /// Recover the represented soil mass before a historical cut or backfill,
    /// even if that cell is now air. Unknown or rock cells
    /// without a soil removal record remain nonconductive.
    pub(in crate::world) fn historical_resistance(
        &self,
        registry: &WorldRegistry,
        state: &WorldState,
        cell: VoxelCoord,
        at: SimulationTick,
    ) -> Option<u8> {
        let remaining = if let Some(history) = self.cuts.get(&cell) {
            let end = history.partition_point(|cut| cut.at <= at);
            end.checked_sub(1)
                .map_or(self.full, |index| history[index].remaining)
        } else {
            if state.block_at(cell) != Some(BLOCK_STATE_SOIL) {
                return None;
            }
            state.represented_mass_at(registry, cell)?
        };
        super::super::forage_cycle::moisture::soil_resistance(self.full, remaining)
    }

    pub(super) fn actual_fraction(
        &self,
        registry: &WorldRegistry,
        state: &WorldState,
        root: VoxelCoord,
    ) -> u32 {
        let remaining = floor(root)
            .filter(|&cell| state.block_at(cell) == Some(BLOCK_STATE_SOIL))
            .and_then(|cell| state.represented_mass_at(registry, cell))
            .unwrap_or(Mass::ZERO);
        root_soil_fraction(remaining, self.full)
    }

    /// Only cuts during this tree's residence can change its growth clock.
    /// Same slow-tick transitions integrate zero elapsed growth regardless
    /// of their control-substep order. Current root support is checked separately.
    pub(super) fn replay(&self, mut tree: TreeRecord, until: SimulationTick) -> TreeRecord {
        if let Some(history) = floor(tree.root()).and_then(|cell| self.cuts.get(&cell)) {
            let start = history.partition_point(|cut| cut.at < tree.growth_checkpoint());
            let end = history.partition_point(|cut| cut.at <= until);
            if start < end {
                for cut in &history[start..end] {
                    tree =
                        tree.with_root_soil(root_soil_fraction(cut.remaining, self.full), cut.at);
                }
            }
        }
        tree
    }
}
