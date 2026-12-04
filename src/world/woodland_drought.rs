//! Monthly hydric stress from demonstrated access to finite spring water.
//!
//! The dry-site baseline is not a water ledger. Only trees observed with
//! adequate soil-connected spring supply become dependent on this modeled
//! source. There is no invented rainfall or depletion of unowned water.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::fluid::{FluidStoreId, root_water_sources};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::WorldValidationError;
use super::forage_cycle::moisture::{RootMoisture, RootMoistureSurvey};
use super::trees::{TreeIdentity, TreeRecord, TreeSpecies, WOODLAND_SEASON_TICKS};
use super::woodland_population::POPULATION_TICKS;

const LETHAL_STRESS: u8 = 8;
const FULL_PPM: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HydricState {
    pub(super) reliant: bool,
    pub(super) stress: u8,
}

impl HydricState {
    pub(super) const UNOBSERVED: Self = Self {
        reliant: false,
        stress: 0,
    };

    pub(super) const fn valid(self) -> bool {
        self.stress <= LETHAL_STRESS && (self.reliant || self.stress == 0)
    }

    pub(super) const fn productivity_ppm(self) -> u32 {
        (LETHAL_STRESS.saturating_sub(self.stress) as u32) * FULL_PPM / LETHAL_STRESS as u32
    }

    pub(super) const fn is_lethal(self) -> bool {
        self.stress == LETHAL_STRESS
    }

    pub(super) const fn can_reproduce(self) -> bool {
        self.stress <= 2
    }

    fn observe(self, demand: u32, delivered: u32) -> Self {
        if demand == 0 {
            // Dormancy does not constitute either drought or rehydration.
            return self;
        }
        if delivered >= demand {
            return Self {
                reliant: true,
                stress: self.stress.saturating_sub(2),
            };
        }
        if !self.reliant {
            return self;
        }
        let increment = if delivered < demand / 4 { 2 } else { 1 };
        Self {
            reliant: true,
            stress: self.stress.saturating_add(increment).min(LETHAL_STRESS),
        }
    }
}

/// Authored tolerance bands on the same normalized soil-path saturation
/// scale as the existing growth-water survey, not liters per tree or a
/// calibrated hydraulic pressure. Summer is more demanding; deciduous
/// trees do not accrue stress in winter dormancy.
pub(super) fn demand_ppm(species: TreeSpecies, at: SimulationTick) -> u32 {
    let base = match species {
        TreeSpecies::Willow => 300_000,
        TreeSpecies::Alder => 250_000,
        TreeSpecies::Birch => 180_000,
        TreeSpecies::Oak => 140_000,
        TreeSpecies::Pioneer => 60_000,
        TreeSpecies::Pinyon => 50_000,
        TreeSpecies::Juniper => 40_000,
    };
    match (at.value() / WOODLAND_SEASON_TICKS) % 4 {
        1 => base * 3 / 2,
        3 if species.evergreen() => base / 2,
        3 => 0,
        _ => base,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpringWitness {
    pub(crate) store: FluidStoreId,
    pub(crate) basin: VoxelCoord,
    pub(crate) available_ppm: u32,
    pub(crate) delivered_ppm: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HydricReceipt {
    pub(crate) identity: TreeIdentity,
    pub(crate) root: VoxelCoord,
    pub(crate) at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(crate) source: Option<SpringWitness>,
    pub(super) next: HydricState,
}

impl HydricReceipt {
    pub(super) fn error(self) -> WorldValidationError {
        WorldValidationError::InvalidTreeHydricHistory {
            origin: self.identity.origin,
        }
    }

    pub(super) fn valid_transition(self) -> bool {
        self.at.value() != 0
            && self.at.value().is_multiple_of(POPULATION_TICKS)
            && self.at > self.identity.born
            && self.next.valid()
            && self.source.is_none_or(|source| {
                source.store.value() != 0
                    && source.available_ppm <= FULL_PPM
                    && source.delivered_ppm <= source.available_ppm
            })
    }

    pub(super) fn replay(self, tree: TreeRecord) -> Result<TreeRecord, WorldValidationError> {
        let delivered = self.source.map_or(0, |source| source.delivered_ppm);
        let next = tree
            .hydric()
            .observe(demand_ppm(tree.species(), self.at), delivered);
        if !self.valid_transition()
            || tree.identity() != self.identity
            || tree.root() != self.root
            || next != self.next
        {
            return Err(self.error());
        }
        tree.with_hydric(self.at, next).ok_or_else(|| self.error())
    }
}

pub(crate) fn apply_natural_woodland_hydric_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if !super::woodland_population::is_population_front(at)
        || !state.can_spend_world_revisions(1)
        || state
            .world()
            .woodland_hydric()
            .last()
            .is_some_and(|receipt| receipt.at >= at)
    {
        return;
    }
    // One immutable post-growth survey. A depleted but connected source
    // is deliberately retained, and loss of connectivity cannot erase
    // a previously established dependency.
    let sources = root_water_sources(state).collect::<BTreeMap<_, _>>();
    let ids = state
        .fluid()
        .spring_soil()
        .map(|(id, soil)| (soil.position, id))
        .collect::<BTreeMap<_, _>>();
    let survey = RootMoistureSurvey::from_springs(sources.iter().map(|(root, ppm)| (*root, *ppm)));
    let chopping = state
        .player_work()
        .active()
        .and_then(crate::labor::PlayerWork::tree_felling)
        .map(|work| work.root());
    let mut receipts = Vec::new();
    for tree in state.world().trees().copied() {
        let root = tree.root();
        let demand = demand_ppm(tree.species(), at);
        if chopping == Some(root) || demand == 0 || at <= tree.sprouted_at() {
            continue;
        }
        let source = match survey.best_at(registries.world(), state.world(), root) {
            (RootMoisture::Basin { fraction_ppm }, Some(basin)) => Some(SpringWitness {
                store: ids[&basin],
                basin,
                available_ppm: sources[&basin],
                delivered_ppm: fraction_ppm,
            }),
            _ => None,
        };
        let next = tree
            .hydric()
            .observe(demand, source.map_or(0, |source| source.delivered_ppm));
        if next != tree.hydric() {
            receipts.push(HydricReceipt {
                identity: tree.identity(),
                root,
                at,
                source,
                next,
            });
        }
    }
    if !receipts.is_empty() {
        receipts.sort_unstable_by_key(|receipt| receipt.root);
        let revision = state.world().revision() + 1;
        state
            .world_state_mut()
            .apply_woodland_hydric(receipts, revision);
    }
}

/// The actual liquid owner supplies the identity and creation date of
/// observed sources. Historical saturation is an observation, not a
/// complete replay of all intervening fluid transfers; the world audit
/// separately bounds delivery by the reconstructed soil path.
pub(crate) fn validate_woodland_hydric_observations(
    state: &AppState,
) -> Result<(), WorldValidationError> {
    let basins = state.fluid().spring_soil().collect::<BTreeMap<_, _>>();
    for receipt in state.world().woodland_hydric() {
        if receipt.at > state.tick() || !receipt.valid_transition() {
            return Err(receipt.error());
        }
        if let Some(source) = receipt.source {
            if basins
                .get(&source.store)
                .is_none_or(|soil| soil.position != source.basin)
                || state
                    .fluid()
                    .get_store(source.store)
                    .is_none_or(|store| store.created_at() > receipt.at)
            {
                return Err(receipt.error());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "woodland_drought_tests.rs"]
mod tests;
