//! Finite organic substrate turnover by living soil-connected fungal colonies.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::content::{
    BLOCK_STATE_SOIL, FORM_BOARD, FORM_CHIP, FORM_LOG, FORM_SCRAP, MATERIAL_EDIBLE_FUNGI,
    MATERIAL_GRAIN, MATERIAL_HUMUS, MATERIAL_LEGUMES, MATERIAL_WILD_NUTS, MATERIAL_WILD_TUBERS,
    MATERIAL_WOOD,
};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, MaterialComposition};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceRecord, SurfaceResourceSpec,
    resource_reserved_for_player_gathering, validate_create_surface_resources_at,
};

use super::WorldState;
use super::forage_cycle::moisture::{rooted_soil_footprint, soil_step_cost};
use super::generation::{HabitatKind, habitat_at};
use super::validation::soil_history::SoilHistory;
use super::weather::weather_at;

/// A monthly decomposition front, rather than per-tick scans of all logs.
pub(crate) const DECOMPOSITION_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY * 30;
const MYCELIUM_REACH: u8 = 6;
const ASSIMILATED_DIVISOR: u64 = 8;

/// The consumed organic parcel funds two real surface-owned outputs:
/// living fungal reserve and loose organic residue. No external mass input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OrganicDecayReceipt {
    pub(crate) wood: SurfaceResourceId,
    pub(crate) fungus: SurfaceResourceId,
    pub(crate) humus: SurfaceResourceId,
    pub(crate) at: SimulationTick,
    /// Surface revision at which the donor and recipient were observed.
    pub(crate) observed_revision: u64,
    pub(crate) decomposed: Mass,
    pub(crate) wood_before: Mass,
    pub(crate) root_before: Mass,
    pub(crate) fruit_before: Mass,
    pub(crate) free_capacity: Mass,
}

impl OrganicDecayReceipt {
    pub(crate) fn assimilated(self) -> Mass {
        Mass::from_milligrams(self.decomposed.milligrams() / ASSIMILATED_DIVISOR)
            .min(self.free_capacity)
    }

    pub(crate) fn residue(self) -> Mass {
        self.decomposed
            .checked_sub(self.assimilated())
            .expect("bounded organic split")
    }
}

pub(crate) const DECOMPOSITION_HUMUS: CommodityKey = CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP);

/// Authored commodity eligibility shared with the definition-level handbook.
pub(crate) fn is_decay_commodity(commodity: CommodityKey) -> bool {
    match commodity.material() {
        MATERIAL_WOOD => matches!(
            commodity.form(),
            FORM_LOG | FORM_BOARD | FORM_CHIP | FORM_SCRAP
        ),
        MATERIAL_GRAIN | MATERIAL_LEGUMES | MATERIAL_WILD_NUTS | MATERIAL_WILD_TUBERS => {
            commodity.form() == FORM_CHIP
        }
        _ => false,
    }
}

/// Exposed pure timber and rejected food-preparation fragments are organic
/// substrates. Edible stock, living roots, installed equipment, enclosed
/// inventory and mixed/composite matter are not decomposed by this path.
pub(crate) fn is_decay_substrate(source: &SurfaceResourceRecord) -> bool {
    is_decay_commodity(source.commodity())
        && source.perennial.is_none()
        && source
            .composition()
            .parts_per_million(source.commodity().material())
            == 1_000_000
}

/// Fragmented material has more accessible surface per unit dry mass.
fn substrate_rate(source: &SurfaceResourceRecord) -> u64 {
    // Plant-food fragments expose readily available organic matter, while
    // woody chips still require breaking down their tougher structure.
    if matches!(
        source.commodity().material(),
        MATERIAL_GRAIN | MATERIAL_LEGUMES | MATERIAL_WILD_NUTS | MATERIAL_WILD_TUBERS
    ) {
        return 300;
    }
    match source.commodity().form() {
        FORM_BOARD => 150,
        FORM_CHIP | FORM_SCRAP => 200,
        _ => 100,
    }
}

fn substrate_temperature_allows(source: &SurfaceResourceRecord) -> bool {
    (273_150..=310_150).contains(&source.temperature().millikelvin())
}

fn climate_limit(
    registries: &Registries,
    world: &WorldState,
    root: VoxelCoord,
    at: SimulationTick,
) -> Option<u64> {
    let seed = world.generation_profile()?.seed();
    let temperature = weather_at(registries, seed.value(), root, at)
        .ambient_temperature()
        .millikelvin();
    // Below freezing and extreme heat suspend this bounded decomposer.
    if !(273_150..=310_150).contains(&temperature) {
        return None;
    }
    Some(match habitat_at(seed, root.x(), root.z()) {
        HabitatKind::DampGrove => 250_000,
        HabitatKind::MixedWoodland => 125_000,
        HabitatKind::DryScrub => 62_500,
    })
}

fn path_limit(climate: u64, cost: u8, source: &SurfaceResourceRecord) -> Mass {
    Mass::from_milligrams(
        climate * substrate_rate(source) * u64::from(MYCELIUM_REACH + 1 - cost)
            / (100 * u64::from(MYCELIUM_REACH)),
    )
}

fn floor(root: VoxelCoord) -> Option<VoxelCoord> {
    Some(VoxelCoord::new(
        root.x(),
        root.y().checked_sub(1)?,
        root.z(),
    ))
}

fn headroom(fungus: &SurfaceResourceRecord) -> Option<Mass> {
    let plant = fungus.perennial?;
    if fungus.commodity().material() != MATERIAL_EDIBLE_FUNGI || plant.root_reserve.is_zero() {
        return None;
    }
    let live = plant.root_reserve.checked_add(fungus.remaining_mass())?;
    fungus.initial_mass().checked_sub(live)
}

/// Choose one source deterministically by shortest intact soil path and ID.
/// Only an exposed physical substrate resting on reachable soil can be digested.
fn local_substrate<'a>(
    registries: &Registries,
    state: &'a AppState,
    root: VoxelCoord,
    at: SimulationTick,
    reserved: &BTreeSet<SurfaceResourceId>,
) -> Option<(&'a SurfaceResourceRecord, u8)> {
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)?;
    let footprint = rooted_soil_footprint(root, MYCELIUM_REACH, &|cell| {
        soil_step_cost(registries.world(), state.world(), full, cell)
    });
    footprint
        .into_iter()
        .filter_map(|(cell, distance)| {
            let position = VoxelCoord::new(cell.x(), cell.y().checked_add(1)?, cell.z());
            // Soil beneath a solid/buried cell cannot expose substrate.
            let source = state
                .surface()
                .available_resources_at(Some(position))
                .filter(|source| {
                    is_decay_substrate(source)
                        && substrate_temperature_allows(source)
                        && at.value().saturating_sub(source.created_at().value())
                            >= DECOMPOSITION_TICKS
                        && !reserved.contains(&source.id())
                        && !resource_reserved_for_player_gathering(state, source.id())
                        && !state.has_enclosed_stockpile_at(position)
                })
                .min_by_key(|source| source.id())?;
            Some((source, distance))
        })
        .min_by_key(|(source, distance)| (*distance, source.id()))
}

struct DecayPlan {
    fungus: SurfaceResourceId,
    wood: SurfaceResourceId,
    amount: Mass,
    wood_before: Mass,
    root_before: Mass,
    fruit_before: Mass,
    free_capacity: Mass,
    humus: SurfaceResourceSpec,
}

fn plan_decomposition(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> Vec<DecayPlan> {
    let mut reserved = BTreeSet::new();
    let mut plans = Vec::new();
    for fungus in state.surface().perennial_resources() {
        let Some(missing) = headroom(fungus) else {
            continue;
        };
        let Some(climate) = climate_limit(registries, state.world(), fungus.position(), at) else {
            continue;
        };
        if resource_reserved_for_player_gathering(state, fungus.id())
            || state.has_enclosed_stockpile_at(fungus.position())
        {
            continue;
        }
        let Some((wood, distance)) =
            local_substrate(registries, state, fungus.position(), at, &reserved)
        else {
            continue;
        };
        let amount = path_limit(climate, distance, wood).min(wood.remaining_mass());
        if amount.is_zero() {
            continue;
        }
        // Full colonies can still digest substrate. Carbon-rich residue
        // remains on the ground rather than minting more living biomass.
        let assimilated =
            Mass::from_milligrams(amount.milligrams() / ASSIMILATED_DIVISOR).min(missing);
        let residue = amount
            .checked_sub(assimilated)
            .expect("bounded organic partition");
        let humus = SurfaceResourceSpec::new(
            SurfaceResourceKind::Opportunity,
            wood.position(),
            DECOMPOSITION_HUMUS,
            residue,
            wood.temperature(),
            MaterialComposition::pure(MATERIAL_HUMUS),
        )
        .expect("positive organic residue is a valid material");
        reserved.insert(wood.id());
        plans.push(DecayPlan {
            fungus: fungus.id(),
            wood: wood.id(),
            amount,
            wood_before: wood.remaining_mass(),
            root_before: fungus.perennial_root_mass(),
            fruit_before: fungus.remaining_mass(),
            free_capacity: missing,
            humus,
        });
    }
    plans
}

/// Natural decomposition is optional. Both surface revisions and all new
/// parcel identities are reserved before either the donor or recipient
/// changes. The creation validator is shared with ordinary loose custody.
pub(crate) fn apply_natural_decomposition_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) {
    if at.value() == 0
        || !at.value().is_multiple_of(DECOMPOSITION_TICKS)
        || !state.can_spend_surface_revisions(2)
        || state
            .surface()
            .decomposition_receipts()
            .last()
            .is_some_and(|receipt| receipt.at >= at)
    {
        return;
    }
    let plans = plan_decomposition(registries, state, at);
    if plans.is_empty()
        || !u32::try_from(plans.len())
            .is_ok_and(|count| state.has_surface_resource_id_headroom(count))
    {
        return;
    }
    let Ok(creation) = validate_create_surface_resources_at(
        registries,
        state,
        plans.iter().map(|plan| plan.humus.clone()),
        at,
    ) else {
        return;
    };
    let receipts = plans
        .iter()
        .zip(creation.resource_ids())
        .map(|(plan, humus)| OrganicDecayReceipt {
            wood: plan.wood,
            fungus: plan.fungus,
            humus,
            at,
            observed_revision: state.surface().revision(),
            decomposed: plan.amount,
            wood_before: plan.wood_before,
            root_before: plan.root_before,
            fruit_before: plan.fruit_before,
            free_capacity: plan.free_capacity,
        })
        .collect::<Vec<_>>();
    let revision = state
        .surface()
        .revision()
        .checked_add(2)
        .expect("reserved surface revisions");
    creation
        .precheck(state)
        .expect("one immutable organic decay plan");
    creation.apply(state);
    state
        .surface_state_mut()
        .apply_organic_decay(receipts, revision);
}

/// Audit earlier physical soil connectivity using the same resistance
/// solver as runtime. Later excavation can sever a formerly valid route.
/// The prior slow tick is a conservative upper bound when a cut and decay
/// share the same slow tick but different control phases.
pub(crate) fn validate_decay_path_history(
    registries: &Registries,
    state: &AppState,
    receipts: &[OrganicDecayReceipt],
) -> Result<(), SurfaceResourceId> {
    let Some(first) = receipts.first() else {
        return Ok(());
    };
    let soil =
        SoilHistory::validate(registries.world(), state.world()).map_err(|_| first.fungus)?;
    let mut cuts = state.world().soil_cuts().peekable();
    let mut footprints = BTreeMap::new();
    for receipt in receipts {
        let root = state
            .surface()
            .get(receipt.fungus)
            .ok_or(receipt.fungus)?
            .shrub_position_at_revision(receipt.observed_revision);
        let wood = state.surface().get(receipt.wood).ok_or(receipt.wood)?;
        let wood_floor =
            floor(wood.organic_position_at(receipt.observed_revision)).ok_or(receipt.wood)?;
        while cuts.peek().is_some_and(|cut| cut.at < receipt.at) {
            let _ = cuts.next();
            footprints.clear();
        }
        let before = SimulationTick::new(receipt.at.value().checked_sub(1).ok_or(receipt.fungus)?);
        let path = footprints.entry(root).or_insert_with(|| {
            rooted_soil_footprint(root, MYCELIUM_REACH, &|cell| {
                soil.historical_resistance(registries.world(), state.world(), cell, before)
            })
        });
        let cost = *path.get(&wood_floor).ok_or(receipt.wood)?;
        let climate =
            climate_limit(registries, state.world(), root, receipt.at).ok_or(receipt.fungus)?;
        if !substrate_temperature_allows(wood)
            || receipt.decomposed > path_limit(climate, cost, wood)
        {
            return Err(receipt.wood);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "decomposition_tests.rs"]
mod tests;
