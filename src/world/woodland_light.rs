//! Monthly crown exposure, sampled prospectively from physical woodland.
//!
//! A sample changes the future growth clock, never the wood that already
//! exists. All trees in a front observe the same pre-transition snapshot.

use serde::{Deserialize, Serialize};

use crate::core::state::AppState;
use crate::core::time::{CalendarDefinition, Season, SimulationTick};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::WorldValidationError;
use super::sky::{
    MAX_CANOPY_RADIUS, MAX_SKYLIGHT_LEVEL, daylight_exposure_after_canopy, has_open_sky,
    seasonal_crown_shade,
};
use super::trees::{TreeIdentity, TreeRecord};

pub(super) const LIGHT_TICKS: u64 = super::woodland_population::POPULATION_TICKS;
const FULL_LIGHT: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CrownWitness {
    pub(crate) identity: TreeIdentity,
    pub(crate) root: VoxelCoord,
    pub(crate) radius: u8,
    pub(crate) evergreen: bool,
}

impl CrownWitness {
    fn of(tree: TreeRecord, at: SimulationTick) -> Self {
        Self {
            identity: tree.identity(),
            root: tree.root(),
            radius: tree.canopy_radius_voxels(at),
            evergreen: tree.species().evergreen(),
        }
    }

    pub(super) fn matches(self, tree: TreeRecord, at: SimulationTick) -> bool {
        self == Self::of(tree, at)
    }

    fn crown_y(self) -> Option<i64> {
        (self.radius <= MAX_CANOPY_RADIUS as u8)
            .then_some(())
            .and_then(|()| self.root.y().checked_add(2 + i64::from(self.radius)))
    }

    fn shade_on(self, column: VoxelCoord, season: Season) -> u8 {
        if self.crown_y().is_none_or(|top| top < column.y()) {
            return 0;
        }
        let distance = self
            .root
            .x()
            .abs_diff(column.x())
            .max(self.root.z().abs_diff(column.z()));
        seasonal_crown_shade(self.radius, distance, self.evergreen, season)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TreeLightReceipt {
    pub(crate) identity: TreeIdentity,
    pub(crate) root: VoxelCoord,
    pub(crate) at: SimulationTick,
    pub(crate) crown_radius: u8,
    /// Canonical row-major square of crown columns, up to 49 bits.
    pub(crate) blocked_columns: u64,
    pub(crate) neighbors: Vec<CrownWitness>,
    pub(crate) light_ppm: u32,
}

impl TreeLightReceipt {
    pub(super) fn error(&self) -> WorldValidationError {
        WorldValidationError::InvalidTreeLightHistory {
            origin: self.identity.origin,
        }
    }

    pub(super) fn valid_transition(&self) -> bool {
        self.at.value() != 0
            && self.at.value().is_multiple_of(LIGHT_TICKS)
            && self.at >= self.identity.born
            && self.crown_radius <= MAX_CANOPY_RADIUS as u8
            && self.light_ppm <= FULL_LIGHT
    }

    fn exposure(&self, calendar: CalendarDefinition) -> Option<u32> {
        let columns = crown_columns(self.root, self.crown_radius)?;
        if self.blocked_columns >> columns.len() != 0 {
            return None;
        }
        let season = calendar.date_at(self.at).season();
        let mut previous = None;
        let mut shades = [0_u8; 49];
        for neighbor in &self.neighbors {
            if neighbor.identity == self.identity
                || neighbor.identity.born > self.at
                || previous.is_some_and(|last| last >= neighbor.identity)
            {
                return None;
            }
            let mut contributes = false;
            for (index, column) in columns.iter().enumerate() {
                if self.blocked_columns & (1 << index) != 0 {
                    continue;
                }
                let contribution = neighbor.shade_on(*column, season);
                contributes |= contribution != 0;
                shades[index] = shades[index]
                    .saturating_add(contribution)
                    .min(MAX_SKYLIGHT_LEVEL);
            }
            if !contributes {
                return None;
            }
            previous = Some(neighbor.identity);
        }
        let full = daylight_exposure_after_canopy(calendar, 0) * columns.len() as u128;
        let exposures = std::array::from_fn::<_, 16, _>(|shade| {
            daylight_exposure_after_canopy(calendar, shade as u8)
        });
        let available = shades[..columns.len()]
            .iter()
            .enumerate()
            .filter(|(index, _)| self.blocked_columns & (1 << index) == 0)
            .map(|(_, shade)| exposures[usize::from(*shade)])
            .sum::<u128>();
        u32::try_from(available * u128::from(FULL_LIGHT) / full).ok()
    }

    pub(super) fn replay(&self, tree: TreeRecord) -> Result<TreeRecord, WorldValidationError> {
        if self.identity != tree.identity()
            || self.root != tree.root()
            || self.crown_radius != tree.canopy_radius_voxels(self.at)
        {
            return Err(self.error());
        }
        tree.with_light(self.at, self.light_ppm)
            .ok_or_else(|| self.error())
    }
}

/// Observe the top of each column in the same bounded crown footprint.
/// Coordinates outside the world envelope cannot count as direct light.
fn crown_columns(root: VoxelCoord, radius: u8) -> Option<Vec<VoxelCoord>> {
    if radius > MAX_CANOPY_RADIUS as u8 {
        return None;
    }
    let y = root.y().checked_add(2 + i64::from(radius))?;
    let r = i64::from(radius);
    let mut columns = Vec::new();
    for dx in -r..=r {
        for dz in -r..=r {
            columns.push(VoxelCoord::new(
                root.x().checked_add(dx)?,
                y,
                root.z().checked_add(dz)?,
            ));
        }
    }
    Some(columns)
}

fn sample_tree(
    registries: &Registries,
    state: &AppState,
    tree: TreeRecord,
    at: SimulationTick,
) -> Option<TreeLightReceipt> {
    let root = tree.root();
    let radius = tree.canopy_radius_voxels(at);
    let columns = crown_columns(root, radius)?;
    let blocked_columns = columns
        .iter()
        .enumerate()
        .fold(0_u64, |mask, (index, column)| {
            if has_open_sky(registries, state, *column) {
                mask
            } else {
                mask | (1 << index)
            }
        });
    let calendar = registries.core().calendar();
    let season = calendar.date_at(at).season();
    let mut neighbors = Vec::new();
    // Exclude the focal tree. Shorter crowns do not intercept the top
    // of a taller crown. Overlapping edges compete even when the focal
    // trunk's center remains entirely unshaded.
    if blocked_columns != (1 << columns.len()) - 1 {
        neighbors = state
            .world()
            .trees_near_horizontal(root, MAX_CANOPY_RADIUS + i64::from(radius))
            .filter(|other| other.identity() != tree.identity())
            .map(|other| CrownWitness::of(*other, at))
            .filter(|other| {
                columns.iter().enumerate().any(|(index, column)| {
                    blocked_columns & (1 << index) == 0 && other.shade_on(*column, season) != 0
                })
            })
            .collect();
        neighbors.sort_unstable_by_key(|witness| witness.identity);
    }
    let mut receipt = TreeLightReceipt {
        identity: tree.identity(),
        root,
        at,
        crown_radius: radius,
        blocked_columns,
        neighbors,
        light_ppm: FULL_LIGHT,
    };
    receipt.light_ppm = receipt
        .exposure(calendar)
        .expect("canonical physical light sample");
    (receipt.light_ppm != tree.light_ppm()).then_some(receipt)
}

/// Monthly prospective sampling keeps ordinary biomass evaluation analytic.
/// Active chopping retains its admitted yield, and one batch never spends
/// revision capacity reserved by outstanding player work.
pub(crate) fn apply_natural_woodland_light_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if at.value() == 0
        || !at.value().is_multiple_of(LIGHT_TICKS)
        || !state.can_spend_world_revisions(1)
        || state
            .world()
            .woodland_light()
            .last()
            .is_some_and(|receipt| receipt.at >= at)
    {
        return;
    }
    let chopping = state
        .player_work()
        .active()
        .and_then(crate::labor::PlayerWork::tree_felling)
        .map(|work| work.root());
    let mut receipts = state
        .world()
        .trees()
        .copied()
        .filter(|tree| chopping != Some(tree.root()))
        .filter_map(|tree| sample_tree(registries, state, tree, at))
        .collect::<Vec<_>>();
    if receipts.is_empty() {
        return;
    }
    receipts.sort_unstable_by_key(|receipt| (receipt.at, receipt.root));
    let revision = state.world().revision() + 1;
    state
        .world_state_mut()
        .apply_woodland_light(receipts, revision);
}

/// The calendar and recorded optical witnesses define the exact light
/// fraction. World validation separately replays the focal and witness
/// trees' residence and biomass. Overhead obstruction is a sampled fact:
/// the structure owner does not preserve complete historical roof geometry.
pub(crate) fn validate_woodland_light_observations(
    registries: &Registries,
    state: &AppState,
) -> Result<(), WorldValidationError> {
    let calendar = registries.core().calendar();
    for receipt in state.world().woodland_light() {
        if receipt.at > state.tick()
            || !receipt.valid_transition()
            || receipt.exposure(calendar) != Some(receipt.light_ppm)
        {
            return Err(receipt.error());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "woodland_light_tests.rs"]
mod tests;
