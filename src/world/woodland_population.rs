//! Bounded natural woodland recruitment and mortality on calendar fronts.
//!
//! Standing biomass uses the ordinary woodland owner. Natural death moves
//! the whole tree into real loose timber, and recruitment records explicit
//! environmental input rather than silently resetting a felled seed identity.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::content::{BLOCK_STATE_SOIL, FORM_LOG, MATERIAL_WOOD};
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, MaterialComposition};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceSpec,
    validate_create_surface_resources_after_tree_felling_at,
};

use super::generation::{HabitatKind, habitat_at, rooting_soil, terrain_height};
use super::trees::{TreeIdentity, TreeRecord, TreeSpecies, WOODLAND_SEASON_TICKS};
use super::{WorldGenerationProfile, WorldGenerationSeed, WorldValidationError};

pub(super) const POPULATION_TICKS: u64 = super::decomposition::DECOMPOSITION_TICKS;
pub(super) const RECRUITMENT_TICKS: u64 = WOODLAND_SEASON_TICKS * 4;
pub(super) const RECRUIT_WOOD: Mass = Mass::from_milligrams(1_000_000);
const CRITICAL_SOIL_PPM: u32 = 100_000;
const STRESS_TICKS: u64 = WOODLAND_SEASON_TICKS;
const PARENT_SOIL_PPM: u32 = 500_000;
const REPRODUCTIVE_WOOD_MG: u64 = 150_000_000;
const CROWN_CLEARANCE: i64 = 3;
const DISPERSAL_RADIUS: i64 = 8;
const DISPERSAL_SIDE: usize = (2 * DISPERSAL_RADIUS + 1) as usize;
const DISPERSAL_CELLS: usize = DISPERSAL_SIDE * DISPERSAL_SIDE;

/// A full permutation of the bounded 17 by 17 footprint. A stride of
/// 37 is coprime to 289, so no lattice residue class is permanently sterile.
fn dispersal_offset(start: usize, step: usize) -> (i64, i64) {
    let index = (start + step * 37) % DISPERSAL_CELLS;
    (
        (index % DISPERSAL_SIDE) as i64 - DISPERSAL_RADIUS,
        (index / DISPERSAL_SIDE) as i64 - DISPERSAL_RADIUS,
    )
}

fn within_dispersal(dx: u64, dz: u64) -> bool {
    (4..=DISPERSAL_RADIUS as u64).contains(&dx.max(dz))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum MortalityCause {
    RootLoss,
    Drought,
    Senescence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NaturalDeath {
    pub(crate) cause: MortalityCause,
    pub(crate) drop: SurfaceResourceId,
    pub(crate) wood: Mass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TreeBirthRecord {
    pub(crate) origin: VoxelCoord,
    pub(crate) parent: VoxelCoord,
    pub(crate) parent_born: SimulationTick,
    pub(crate) parent_root: VoxelCoord,
    pub(crate) at: SimulationTick,
    pub(crate) species: TreeSpecies,
}

impl TreeBirthRecord {
    pub(super) const fn identity(self) -> TreeIdentity {
        TreeIdentity::new(self.origin, self.at)
    }

    pub(super) const fn parent_identity(self) -> TreeIdentity {
        TreeIdentity::new(self.parent, self.parent_born)
    }

    pub(super) fn error(self) -> WorldValidationError {
        WorldValidationError::InvalidTreeBirth {
            origin: self.origin,
        }
    }

    pub(super) fn initial_tree(self, seed: WorldGenerationSeed) -> TreeRecord {
        TreeRecord::recruited(self.origin, self.species, seed, self.at)
    }
}

pub(super) fn is_population_front(at: SimulationTick) -> bool {
    at.value() != 0 && at.value().is_multiple_of(POPULATION_TICKS)
}

pub(super) fn is_recruitment_front(at: SimulationTick) -> bool {
    at.value() != 0 && at.value().is_multiple_of(RECRUITMENT_TICKS)
}

/// Authored lifetimes in 360-day calendar years. Seeded mature trees have
/// an approximate initial age of one year per 20 kg of their starting wood.
/// Recruits have an explicit birth date and no implied pre-world age.
fn lifespan_years(tree: TreeRecord) -> u64 {
    let base = match tree.species() {
        TreeSpecies::Willow => 80,
        TreeSpecies::Birch => 90,
        TreeSpecies::Alder => 120,
        TreeSpecies::Oak => 220,
        TreeSpecies::Pinyon => 180,
        TreeSpecies::Juniper => 300,
        TreeSpecies::Pioneer => 70,
    };
    let root = tree.origin_root();
    let variation = super::generation::terrain::mix64(
        (root.x() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ root.z() as u64,
    ) % 21;
    base * (90 + variation) / 100
}

pub(super) fn death_is_due(tree: TreeRecord, at: SimulationTick, cause: MortalityCause) -> bool {
    if !is_population_front(at) || at <= tree.sprouted_at() {
        return false;
    }
    match cause {
        MortalityCause::RootLoss => {
            tree.root_soil_ppm() <= CRITICAL_SOIL_PPM
                && at.value().saturating_sub(tree.root_changed_at().value()) >= STRESS_TICKS
        }
        MortalityCause::Drought => tree.hydric().is_lethal(),
        MortalityCause::Senescence => {
            let initial_years = if tree.sprouted_at() == SimulationTick::ZERO {
                tree.initial_wood().milligrams() / 20_000_000
            } else {
                0
            };
            let years = at.value().saturating_sub(tree.sprouted_at().value()) / RECRUITMENT_TICKS;
            years.saturating_add(initial_years) >= lifespan_years(tree)
        }
    }
}

fn due_cause(tree: TreeRecord, at: SimulationTick) -> Option<MortalityCause> {
    [
        MortalityCause::RootLoss,
        MortalityCause::Drought,
        MortalityCause::Senescence,
    ]
    .into_iter()
    .find(|cause| death_is_due(tree, at, *cause))
}

fn active_chopping(state: &AppState, root: VoxelCoord) -> bool {
    state
        .player_work()
        .active()
        .and_then(crate::labor::PlayerWork::tree_felling)
        .is_some_and(|work| work.root() == root)
}

fn settle_death(
    registries: &Registries,
    state: &mut AppState,
    tree: TreeRecord,
    at: SimulationTick,
    cause: MortalityCause,
) {
    let root = tree.root();
    if active_chopping(state, root)
        || super::tree_has_fixed_footing_claim(state, root)
        || !state.can_spend_world_revisions(1)
        || !state.can_spend_surface_revisions(1)
        || !state.has_surface_resource_id_headroom(1)
        || state.world().assimilated_wood_at(at).is_none()
    {
        return;
    }
    let wood = tree.wood_at(at);
    let spec = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        root,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        wood,
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_WOOD),
    )
    .expect("living wood has valid physical custody");
    let Ok(creation) = validate_create_surface_resources_after_tree_felling_at(
        registries,
        state,
        [spec],
        at,
        root,
    ) else {
        return;
    };
    let death = NaturalDeath {
        cause,
        drop: creation.first_resource_id(),
        wood,
    };
    let revision = state.world().revision();
    creation
        .precheck(state)
        .expect("immutable natural death plan");
    state
        .world_state_mut()
        .remove_tree_into_surface(root, revision, revision + 1, at, Some(death));
    creation.apply(state);
}

/// A rooted adult must have a minimum viable site and wood reserve. Seed
/// recruitment represents newly synthesized reproductive matter, not an
/// arbitrary new mature tree or conversion of already accounted timber.
pub(super) fn reproductive_parent(tree: TreeRecord, at: SimulationTick, soil_ppm: u32) -> bool {
    is_recruitment_front(at)
        && at.value().saturating_sub(tree.sprouted_at().value()) >= RECRUITMENT_TICKS
        && soil_ppm >= PARENT_SOIL_PPM
        && tree.hydric().can_reproduce()
        && tree.wood_at(at).milligrams() >= REPRODUCTIVE_WOOD_MG
}

fn species_fits(species: TreeSpecies, habitat: HabitatKind) -> bool {
    match species {
        TreeSpecies::Alder | TreeSpecies::Willow => habitat == HabitatKind::DampGrove,
        TreeSpecies::Oak | TreeSpecies::Birch => habitat != HabitatKind::DryScrub,
        TreeSpecies::Pinyon | TreeSpecies::Juniper => habitat != HabitatKind::DampGrove,
        TreeSpecies::Pioneer => true,
    }
}

fn surface_candidate(
    seed: WorldGenerationSeed,
    parent_root: VoxelCoord,
    offset: (i64, i64),
) -> Option<VoxelCoord> {
    let x = parent_root.x().checked_add(offset.0)?;
    let z = parent_root.z().checked_add(offset.1)?;
    let y = terrain_height(seed, x, z).checked_add(1)?;
    Some(VoxelCoord::new(x, y, z))
}

/// Immutable birth-site eligibility, also reused by trusted replay. The
/// birth date distinguishes successive generations at one physical site.
pub(super) fn valid_birth_site(profile: WorldGenerationProfile, birth: TreeBirthRecord) -> bool {
    let seed = profile.seed();
    let root = birth.origin;
    birth.parent_born < birth.at
        && species_fits(birth.species, habitat_at(seed, root.x(), root.z()))
        && rooting_soil(seed, root.x(), root.z()).is_some()
        && within_dispersal(
            root.x().abs_diff(birth.parent_root.x()),
            root.z().abs_diff(birth.parent_root.z()),
        )
        && terrain_height(seed, root.x(), root.z()).checked_add(1) == Some(root.y())
}

fn physical_birth_site(
    registries: &Registries,
    state: &AppState,
    root: VoxelCoord,
    planned: &BTreeSet<VoxelCoord>,
) -> bool {
    if !super::transplant::destination_clear(registries, state, root)
        || !super::sky::has_open_sky(registries, state, root)
        || state
            .world()
            .trees_near_horizontal(root, CROWN_CLEARANCE)
            .next()
            .is_some()
        || planned.iter().any(|other| {
            other.x().abs_diff(root.x()) <= CROWN_CLEARANCE as u64
                && other.z().abs_diff(root.z()) <= CROWN_CLEARANCE as u64
        })
    {
        return false;
    }
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    state.world().represented_mass_at(registries.world(), floor)
        == registries
            .world()
            .represented_mass_for_state(BLOCK_STATE_SOIL)
        && !super::fixed_floor_reserved_for_removal(state, floor)
}

fn choose_birth(
    registries: &Registries,
    state: &AppState,
    profile: WorldGenerationProfile,
    parent: TreeRecord,
    at: SimulationTick,
    planned: &BTreeSet<VoxelCoord>,
) -> Option<TreeBirthRecord> {
    let root = parent.root();
    let crown = VoxelCoord::new(root.x(), root.y().checked_add(2)?, root.z());
    if !reproductive_parent(parent, at, parent.root_soil_ppm())
        || !super::sky::has_open_sky(registries, state, crown)
    {
        return None;
    }
    let origin = parent.origin_root();
    let offset = super::generation::terrain::mix64(
        profile.seed().value()
            ^ at.value()
            ^ parent.sprouted_at().value().rotate_left(19)
            ^ (origin.x() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
            ^ origin.z() as u64,
    ) as usize
        % DISPERSAL_CELLS;
    let mut fallback = None;
    let preferred = (0..DISPERSAL_CELLS).find_map(|step| {
        let candidate = dispersal_offset(offset, step);
        if !within_dispersal(candidate.0.unsigned_abs(), candidate.1.unsigned_abs()) {
            return None;
        }
        let site = surface_candidate(profile.seed(), root, candidate)?;
        let birth = TreeBirthRecord {
            origin: site,
            parent: origin,
            parent_born: parent.sprouted_at(),
            parent_root: root,
            at,
            species: parent.species(),
        };
        let proven = state.world().previously_wooded_origin(site);
        if (proven || fallback.is_none())
            && state.world().birth_at(birth.identity()).is_none()
            && valid_birth_site(profile, birth)
            && physical_birth_site(registries, state, site, planned)
        {
            if proven {
                return Some(birth);
            }
            fallback = Some(birth);
        }
        None
    });
    preferred.or(fallback)
}

fn settle_recruitment(registries: &Registries, state: &mut AppState, at: SimulationTick) {
    if !is_recruitment_front(at) || !state.can_spend_world_revisions(1) {
        return;
    }
    let Some(profile) = state.world().generation_profile() else {
        return;
    };
    let previous = state
        .world()
        .woodland_births()
        .filter(|birth| birth.at == at)
        .map(|birth| birth.parent_identity())
        .collect::<BTreeSet<_>>();
    let mut planned = BTreeSet::new();
    let mut births = Vec::new();
    // Spatial order makes competition for one eligible clearing deterministic.
    for parent in state.world().trees().copied() {
        if previous.contains(&parent.identity()) || active_chopping(state, parent.root()) {
            continue;
        }
        if let Some(birth) = choose_birth(registries, state, profile, parent, at, &planned) {
            planned.insert(birth.origin);
            births.push(birth);
        }
    }
    if births.is_empty()
        || state.world().assimilated_wood_at(at).is_none_or(|input| {
            input
                .milligrams()
                .checked_add(births.len() as u128 * u128::from(RECRUIT_WOOD.milligrams()))
                .is_none()
        })
    {
        return;
    }
    let revision = state.world().revision() + 1;
    state
        .world_state_mut()
        .apply_woodland_births(births, revision);
}

/// Monthly mortality settles after funded growth; spring recruitment uses
/// the surviving adult population. No per-physics-frame forest traversal.
pub(crate) fn apply_natural_woodland_population_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if !is_population_front(at) {
        return;
    }
    let deaths = state
        .world()
        .trees()
        .copied()
        .filter_map(|tree| due_cause(tree, at).map(|cause| (tree, cause)))
        .collect::<Vec<_>>();
    for (tree, cause) in deaths {
        settle_death(registries, state, tree, at, cause);
    }
    settle_recruitment(registries, state, at);
}

/// Cross-owner natural mortality evidence. Deadwood may subsequently be
/// gathered, digested or dragged, but its initial mass and creation site
/// remain auditable. Ordinary felling retains its existing contract.
pub(crate) fn validate_woodland_population_custody(
    state: &AppState,
) -> Result<(), WorldValidationError> {
    let mut drops = BTreeSet::new();
    for record in state.world().felled_trees() {
        let Some(death) = record.natural_death() else {
            continue;
        };
        let error = WorldValidationError::InvalidNaturalTreeDeath {
            root: record.root(),
        };
        let source = state
            .surface()
            .get(death.drop)
            .ok_or_else(|| error.clone())?;
        if !drops.insert(death.drop)
            || source.kind() != SurfaceResourceKind::Drop
            || !super::is_decay_substrate(source)
            || source.commodity() != CommodityKey::new(MATERIAL_WOOD, FORM_LOG)
            || source.organic_position_at(0) != record.root()
            || source.created_at() != record.felled_at()
            || source.initial_mass() != death.wood
            || source.temperature() != Temperature::from_millikelvin(293_150)
        {
            return Err(error);
        }
    }
    for birth in state.world().woodland_births() {
        if birth.at > state.tick() {
            return Err(birth.error());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "woodland_population_tests.rs"]
mod tests;
