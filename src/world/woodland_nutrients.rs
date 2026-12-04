//! Finite woodland nutrition: mineral release from organic surface matter.
//!
//! Humus is a physical substrate. Its authored available mineral fraction is
//! transferred into growing wood; the rest is retained as a distinct spent
//! material. The additional wood not supplied by minerals is counted only as
//! external assimilation, just like ordinary dry growth.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::content::{BLOCK_STATE_SOIL, FORM_CHIP, MATERIAL_HUMUS, MATERIAL_SPENT_HUMUS};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, MaterialComposition};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    OrganicTransfer, OrganicTransferAudit, SurfaceResourceId, SurfaceResourceKind,
    SurfaceResourceRecord, SurfaceResourceSpec, resource_reserved_for_player_gathering,
    validate_create_surface_resources_at,
};

use super::forage_cycle::moisture::{rooted_soil_footprint, soil_step_cost};
use super::{TreeRecord, WorldValidationError};

pub(super) const WOODLAND_NUTRIENT_TICKS: u64 = super::decomposition::DECOMPOSITION_TICKS;
pub(super) const NUTRIENT_REACH: u8 = 6;
// A deliberately coarse 1% plant-available mineral fraction of organic
// humus, not an assay of separately tracked nitrogen, phosphorus or potassium.
const HUMUS_PER_MINERAL_MG: u64 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WoodlandNutrientReceipt {
    pub(crate) origin: VoxelCoord,
    pub(crate) born: SimulationTick,
    pub(crate) root: VoxelCoord,
    pub(crate) site: VoxelCoord,
    pub(crate) source: SurfaceResourceId,
    pub(crate) residue: SurfaceResourceId,
    pub(crate) at: SimulationTick,
    pub(crate) observed_revision: u64,
    pub(crate) source_before: Mass,
    pub(crate) minerals: Mass,
}

impl WoodlandNutrientReceipt {
    pub(super) fn identity(self) -> super::trees::TreeIdentity {
        super::trees::TreeIdentity::new(self.origin, self.born)
    }

    pub(crate) fn processed(self) -> Option<Mass> {
        self.minerals
            .milligrams()
            .checked_mul(HUMUS_PER_MINERAL_MG)
            .map(Mass::from_milligrams)
    }

    fn spent(self) -> Option<Mass> {
        self.processed()?.checked_sub(self.minerals)
    }

    pub(super) fn error(self) -> WorldValidationError {
        WorldValidationError::InvalidTreeNutrientUptake {
            origin: self.origin,
        }
    }
}

pub(crate) fn is_nutrient_substrate(source: &SurfaceResourceRecord) -> bool {
    source.commodity() == CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP)
        && source.perennial.is_none()
        && source.composition().parts_per_million(MATERIAL_HUMUS) == 1_000_000
}

fn climate_allows(
    registries: &Registries,
    state: &AppState,
    root: VoxelCoord,
    at: SimulationTick,
) -> bool {
    state.world().generation_profile().is_some_and(|profile| {
        (278_150..=310_150).contains(
            &super::weather::weather_at(registries, profile.seed().value(), root, at)
                .ambient_temperature()
                .millikelvin(),
        )
    })
}

fn substrate_is_mature(source: &SurfaceResourceRecord, at: SimulationTick) -> bool {
    source.remaining_mass().milligrams() >= HUMUS_PER_MINERAL_MG
        && at.value().saturating_sub(source.created_at().value()) >= WOODLAND_NUTRIENT_TICKS
        && (273_150..=310_150).contains(&source.temperature().millikelvin())
}

pub(super) fn nutrient_path_ppm(cost: u8) -> u32 {
    u32::from(NUTRIENT_REACH + 1 - cost) * 1_000_000 / u32::from(NUTRIENT_REACH)
}

fn eligible_source(state: &AppState, source: &SurfaceResourceRecord, at: SimulationTick) -> bool {
    substrate_is_mature(source, at)
        && !resource_reserved_for_player_gathering(state, source.id())
        && !state.has_enclosed_stockpile_at(source.position())
}

fn local_humus<'a>(
    registries: &Registries,
    state: &'a AppState,
    root: VoxelCoord,
    at: SimulationTick,
    reserved: &BTreeSet<SurfaceResourceId>,
) -> Option<(&'a SurfaceResourceRecord, u8)> {
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)?;
    let footprint = rooted_soil_footprint(root, NUTRIENT_REACH, &|cell| {
        soil_step_cost(registries.world(), state.world(), full, cell)
    });
    footprint
        .into_iter()
        .filter_map(|(floor, distance)| {
            let site = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
            let source = state
                .surface()
                .available_resources_at(Some(site))
                .filter(|source| {
                    is_nutrient_substrate(source)
                        && !reserved.contains(&source.id())
                        && eligible_source(state, source, at)
                })
                .min_by_key(|source| source.id())?;
            Some((source, distance))
        })
        .min_by_key(|(source, distance)| (*distance, source.id()))
}

struct NutrientPlan {
    tree: TreeRecord,
    source: SurfaceResourceId,
    site: VoxelCoord,
    source_before: Mass,
    minerals: Mass,
    residue: SurfaceResourceSpec,
}

fn plan_nutrients(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> Vec<NutrientPlan> {
    // Start from live substrate footprints. Trees outside any such bounded
    // footprint do not need a soil traversal or monthly world mutation.
    let roots = state
        .surface()
        .available_humus()
        .filter(|source| eligible_source(state, source, at))
        .flat_map(|source| {
            state
                .world()
                .trees_near_horizontal(source.position(), i64::from(NUTRIENT_REACH))
                .map(|tree| tree.root())
        })
        .collect::<BTreeSet<_>>();
    let chopping = state
        .player_work()
        .active()
        .and_then(crate::labor::PlayerWork::tree_felling)
        .map(|work| work.root());
    let mut reserved = BTreeSet::new();
    let mut plans = Vec::new();
    for root in roots {
        let tree = *state.world().tree_at(root).expect("indexed living tree");
        if chopping == Some(root)
            || tree.wanted_nutrients(at, 1_000_000).is_zero()
            || !climate_allows(registries, state, root, at)
        {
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
        let Some((source, cost)) = local_humus(registries, state, root, at, &reserved) else {
            continue;
        };
        let minerals =
            tree.wanted_nutrients(at, nutrient_path_ppm(cost))
                .min(Mass::from_milligrams(
                    source.remaining_mass().milligrams() / HUMUS_PER_MINERAL_MG,
                ));
        if tree.with_nutrient_uptake(at, minerals).is_none() {
            continue;
        }
        let processed = minerals.milligrams() * HUMUS_PER_MINERAL_MG;
        let residue = SurfaceResourceSpec::new(
            SurfaceResourceKind::Opportunity,
            source.position(),
            CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP),
            Mass::from_milligrams(processed - minerals.milligrams()),
            source.temperature(),
            MaterialComposition::pure(MATERIAL_SPENT_HUMUS),
        )
        .expect("positive mineralized residue");
        reserved.insert(source.id());
        plans.push(NutrientPlan {
            tree,
            source: source.id(),
            site: source.position(),
            source_before: source.remaining_mass(),
            minerals,
            residue,
        });
    }
    plans
}

pub(crate) fn apply_natural_woodland_nutrient_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if at.value() == 0
        || !at.value().is_multiple_of(WOODLAND_NUTRIENT_TICKS)
        || !state.can_spend_world_revisions(1)
        || !state.can_spend_surface_revisions(2)
        || state
            .world()
            .woodland_nutrients()
            .last()
            .is_some_and(|receipt| receipt.at >= at)
    {
        return;
    }
    let plans = plan_nutrients(registries, state, at);
    if plans.is_empty()
        || !u32::try_from(plans.len())
            .is_ok_and(|count| state.has_surface_resource_id_headroom(count))
    {
        return;
    }
    let Ok(creation) = validate_create_surface_resources_at(
        registries,
        state,
        plans.iter().map(|plan| plan.residue.clone()),
        at,
    ) else {
        return;
    };
    let surface_revision = state.surface().revision();
    let world_revision = state.world().revision();
    let receipts = plans
        .iter()
        .zip(creation.resource_ids())
        .map(|(plan, residue)| WoodlandNutrientReceipt {
            origin: plan.tree.origin_root(),
            born: plan.tree.sprouted_at(),
            root: plan.tree.root(),
            site: plan.site,
            source: plan.source,
            residue,
            at,
            observed_revision: surface_revision,
            source_before: plan.source_before,
            minerals: plan.minerals,
        })
        .collect::<Vec<_>>();
    creation
        .precheck(state)
        .expect("one immutable nutrient plan");
    creation.apply(state);
    state
        .surface_state_mut()
        .apply_woodland_nutrient_consumption(&receipts, surface_revision + 2);
    state
        .world_state_mut()
        .apply_woodland_nutrients(receipts, world_revision + 1);
}

/// Cross-owner audit. The world reconstructs the tree and soil path; the
/// surface owner supplies the corresponding physical loss and residue.
pub(crate) fn validate_woodland_nutrient_custody(
    registries: &Registries,
    state: &AppState,
) -> Result<(), WorldValidationError> {
    let mut custody = OrganicTransferAudit::default();
    for receipt in state.world().woodland_nutrients() {
        let error = receipt.error();
        let source = state
            .surface()
            .get(receipt.source)
            .ok_or_else(|| error.clone())?;
        let residue = state
            .surface()
            .get(receipt.residue)
            .ok_or_else(|| error.clone())?;
        let processed = receipt.processed().ok_or_else(|| error.clone())?;
        if !is_nutrient_substrate(source)
            || receipt
                .at
                .value()
                .saturating_sub(source.created_at().value())
                < WOODLAND_NUTRIENT_TICKS
            || !(273_150..=310_150).contains(&source.temperature().millikelvin())
            || !climate_allows(registries, state, receipt.root, receipt.at)
            || source.organic_position_at(receipt.observed_revision) != receipt.site
            || residue.kind() != SurfaceResourceKind::Opportunity
            || residue.commodity() != CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP)
            || residue
                .composition()
                .parts_per_million(MATERIAL_SPENT_HUMUS)
                != 1_000_000
            || residue.perennial.is_some()
            || residue.created_at() != receipt.at
            || residue.position() != receipt.site
            || residue.temperature() != source.temperature()
            || Some(residue.initial_mass()) != receipt.spent()
            || !custody.observe(
                source,
                OrganicTransfer {
                    at: receipt.at,
                    observed_revision: receipt.observed_revision,
                    output: receipt.residue,
                    source_before: receipt.source_before,
                    consumed: processed,
                },
                state.tick(),
                state.surface().revision(),
            )
        {
            return Err(error);
        }
    }
    for source in state.surface().resources() {
        if source.kind() == SurfaceResourceKind::Opportunity
            && source.commodity().material() == MATERIAL_SPENT_HUMUS
            && !custody.contains_output(source.id())
        {
            return Err(WorldValidationError::InvalidTreeNutrientUptake {
                origin: source.position(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "woodland_nutrient_tests.rs"]
mod tests;
