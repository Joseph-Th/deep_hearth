//! Plant dry staple seed from carried custody into a finite local annual plot.

use crate::content::{FORM_FOOD, MATERIAL_GRAIN, MATERIAL_LEGUMES};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::inventory::{
    MaterialIngressEntry, MaterialStackProjection, MaterialStorageHistory, ValidatedMaterialEgress,
    ValidatedMaterialIngress, apply_material_egress, apply_material_ingress,
    project_material_stacks, validate_explicit_consumption_selection,
    validate_material_egress_from_selection, validate_material_ingress,
};
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::{HorizontalVelocity, VoxelCoord};
use crate::survival::{FoodFreshness, assess_food_stack_freshness};

use super::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceSpec, ValidatedSurfaceResourceCreation,
    validate_create_surface_resources,
};

pub const ANNUAL_SEED_MASS: Mass = Mass::from_milligrams(100_000);
pub(crate) const ANNUAL_MAX_CROP: Mass = Mass::from_milligrams(400_000);
pub(crate) const ANNUAL_DRY_CROP: Mass = Mass::from_milligrams(320_000);
pub(crate) const ANNUAL_RECOVERY_TICKS: u64 = 10 * crate::content::DEFAULT_TICKS_PER_DAY;
const FULL_FERTILITY_PPM: u32 = 1_000_000;
const MIN_FERTILITY_PPM: u32 = 400_000;
const FALLOW_RECOVERY_TICKS: u64 = 30 * crate::content::DEFAULT_TICKS_PER_DAY;

/// A bounded productivity index, not a second owner of soil or nutrients.
/// Recover only while the plot is unoccupied, using persisted harvest history.
fn recover_fertility(ppm: u32, elapsed: u64) -> u32 {
    let gain =
        elapsed.min(FALLOW_RECOVERY_TICKS) * u64::from(FULL_FERTILITY_PPM) / FALLOW_RECOVERY_TICKS;
    (ppm + gain as u32).min(FULL_FERTILITY_PPM)
}

fn harvest_fertility(ppm: u32, commodity: CommodityKey) -> u32 {
    let cost = if commodity.material() == MATERIAL_LEGUMES {
        125_000
    } else {
        250_000
    };
    ppm.saturating_sub(cost).max(MIN_FERTILITY_PPM)
}

/// Fertility at sowing, fixed for the crop's growing interval. Earlier annual
/// records at this site must have been fully harvested before another sowing.
/// Identity order is authoritative; reject overlapping or reversed histories.
pub(crate) fn annual_fertility_at(
    state: &AppState,
    site: VoxelCoord,
    before: Option<SurfaceResourceId>,
    at: SimulationTick,
) -> Option<u32> {
    let mut ppm = FULL_FERTILITY_PPM;
    let mut cleared = SimulationTick::ZERO;
    for record in state
        .surface()
        .perennial_resources_at(site)
        .take_while(|record| before.is_none_or(|id| record.id() < id))
        .filter(|record| record.is_planted_annual())
    {
        let plant = record.perennial?;
        let elapsed = record.created_at().value().checked_sub(cleared.value())?;
        let harvested = record.depleted_at()?;
        if record.rooted_biomass_occupies_site() || harvested < plant.ripened_at || harvested > at {
            return None;
        }
        ppm = recover_fertility(ppm, elapsed);
        if !plant.assimilated.is_zero() {
            ppm = harvest_fertility(ppm, record.commodity());
        }
        cleared = harvested;
    }
    Some(recover_fertility(
        ppm,
        at.value().checked_sub(cleared.value())?,
    ))
}

pub(crate) fn annual_crop_fertility(
    state: &AppState,
    source: &super::SurfaceResourceRecord,
) -> Option<u32> {
    annual_fertility_at(
        state,
        source.position(),
        Some(source.id()),
        source.created_at(),
    )
}

pub(crate) fn fertility_scaled_crop(open_crop: Mass, ppm: u32) -> Mass {
    Mass::from_milligrams(open_crop.milligrams() * u64::from(ppm) / u64::from(FULL_FERTILITY_PPM))
}

#[cfg(test)]
#[path = "cultivation_tests.rs"]
mod fertility_tests;

pub(crate) fn is_annual_seed(commodity: CommodityKey) -> bool {
    commodity.form() == FORM_FOOD
        && matches!(commodity.material(), MATERIAL_GRAIN | MATERIAL_LEGUMES)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnualPlantingError {
    PlayerUnavailable,
    PlayerOccupied,
    UnstableBody,
    NoNaturalWorld,
    DestinationBlocked,
    InvalidSeed,
    SourceNotCarried,
    InsufficientSeed,
    NoDormantSeed,
    SeedRecoveryCapacity,
    StaleSeed,
    CapacityExhausted,
}

impl std::fmt::Display for AnnualPlantingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerUnavailable => "a living admitted player is required",
            Self::PlayerOccupied => "finish work and lower any prepared weapon",
            Self::UnstableBody => "stand still on fixed ground",
            Self::NoNaturalWorld => "planting requires generated natural terrain",
            Self::DestinationBlocked => {
                "choose clear rootable soil beside you within one metre of your footing"
            }
            Self::InvalidSeed => {
                "plant fresh, pure grain or legumes in food form at a safe temperature"
            }
            Self::SourceNotCarried => "carry the selected seed stack before planting",
            Self::InsufficientSeed => "one plot needs 100 g of seed",
            Self::NoDormantSeed => "no dormant annual seed at the selected local plot",
            Self::SeedRecoveryCapacity => "the pack cannot receive all 100 g of seed",
            Self::StaleSeed => "the selected seed stack changed; inspect inventory again",
            Self::CapacityExhausted => {
                "inventory or surface custody cannot reserve another mutation"
            }
        })
    }
}
impl std::error::Error for AnnualPlantingError {}

/// Exact seed custody transfer. No terrain, time, or inventory changes on rejection.
/// A mature annual is harvested once; reserve part of its crop for the next planting.
pub fn plant_annual_crop(
    registries: &Registries,
    state: &mut AppState,
    stack: &MaterialStackProjection,
    destination: VoxelCoord,
) -> Result<SurfaceResourceId, AnnualPlantingError> {
    let (egress, creation) = plan_annual_crop(registries, state, stack, destination)?;
    creation
        .precheck(state)
        .map_err(|_| AnnualPlantingError::StaleSeed)?;
    let id = creation.first_resource_id();
    apply_material_egress(state.inventory_state_mut(), egress);
    creation.apply(state);
    Ok(id)
}

fn ready_gardener(registries: &Registries, state: &AppState) -> Result<(), AnnualPlantingError> {
    use AnnualPlantingError as E;
    crate::player::validate_player_action(state).map_err(|_| E::PlayerUnavailable)?;
    if state.player_work().active().is_some()
        || state.logistics().has_pending_direct_action()
        || state.combat().has_prepared_strike()
    {
        return Err(E::PlayerOccupied);
    }
    let player = state.logistics().player().ok_or(E::PlayerUnavailable)?;
    if !crate::logistics::player_body_is_grounded(registries, state)
        || player.body().horizontal_velocity() != HorizontalVelocity::ZERO
        || player.body().vertical_velocity().nanometers_per_second() != 0
    {
        return Err(E::UnstableBody);
    }
    if state.world().generation_profile().is_none() {
        return Err(E::NoNaturalWorld);
    }
    Ok(())
}

fn plan_annual_crop(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    destination: VoxelCoord,
) -> Result<(ValidatedMaterialEgress, ValidatedSurfaceResourceCreation), AnnualPlantingError> {
    use AnnualPlantingError as E;
    ready_gardener(registries, state)?;
    let player = state.logistics().player().ok_or(E::PlayerUnavailable)?;
    let from = player.position();
    if from
        .x()
        .abs_diff(destination.x())
        .checked_add(from.z().abs_diff(destination.z()))
        != Some(1)
        || from.y().abs_diff(destination.y()) > 1
        || !state.world().has_generated_terrain_at(destination)
        || !crate::world::rooted_transplant_destination_clear(registries, state, destination)
        || annual_fertility_at(state, destination, None, state.tick()).is_none()
    {
        return Err(E::DestinationBlocked);
    }
    let pack = player.carried_stockpile();
    if stack.stockpile() != pack {
        return Err(E::SourceNotCarried);
    }
    if !is_annual_seed(stack.commodity())
        || stack.composition().pure_material() != Some(stack.commodity().material())
        || !registries
            .survival()
            .get_food(stack.commodity())
            .is_some_and(|food| food.consumption_temperature().contains(stack.temperature()))
    {
        return Err(E::InvalidSeed);
    }
    if stack.mass() < ANNUAL_SEED_MASS {
        return Err(E::InsufficientSeed);
    }
    let freshness =
        assess_food_stack_freshness(registries, state, stack).map_err(|_| E::StaleSeed)?;
    if !matches!(freshness, FoodFreshness::Fresh { .. }) {
        return Err(E::InvalidSeed);
    }
    if !state.can_spend_inventory_revisions(1)
        || !state.can_spend_surface_revisions(1)
        || !state.has_surface_resource_id_headroom(1)
    {
        return Err(E::CapacityExhausted);
    }
    let slices = stack
        .selections_for_mass(state, pack, ANNUAL_SEED_MASS)
        .map_err(|_| E::StaleSeed)?;
    let selection = validate_explicit_consumption_selection(state.inventory(), pack, &slices)
        .map_err(|_| E::StaleSeed)?;
    let traces = selection.consumed_inputs();
    let first = traces.first().ok_or(E::StaleSeed)?;
    let provenance = traces
        .iter()
        .map(|trace| trace.provenance())
        .reduce(|a, b| a.merged(b))
        .ok_or(E::StaleSeed)?;
    let spec = SurfaceResourceSpec::from_existing_material(
        SurfaceResourceKind::Opportunity,
        destination,
        ANNUAL_SEED_MASS,
        first.profile().clone(),
        provenance,
        stack.ambient_storage_age_parts(),
    )
    .map_err(|_| E::InvalidSeed)?
    .with_annual_seed();
    let creation = validate_create_surface_resources(registries, state, [spec])
        .map_err(|_| E::DestinationBlocked)?;
    let egress = validate_material_egress_from_selection(state.inventory(), selection)
        .map_err(|_| E::StaleSeed)?;
    Ok((egress, creation))
}

/// Recover a still-dormant annual's exact seed parcel without renewing its food age.
pub fn recover_annual_seed(
    registries: &Registries,
    state: &mut AppState,
    id: SurfaceResourceId,
) -> Result<(), AnnualPlantingError> {
    let ingress = plan_seed_recovery(registries, state, id)?;
    let at = state.tick();
    let next_revision = state
        .surface()
        .revision()
        .checked_add(1)
        .ok_or(AnnualPlantingError::CapacityExhausted)?;
    apply_material_ingress(state.inventory_state_mut(), ingress);
    state
        .surface_state_mut()
        .apply_annual_seed_recovery(id, at, next_revision);
    Ok(())
}

fn plan_seed_recovery(
    registries: &Registries,
    state: &AppState,
    id: SurfaceResourceId,
) -> Result<ValidatedMaterialIngress, AnnualPlantingError> {
    use AnnualPlantingError as E;
    ready_gardener(registries, state)?;
    let player = state.logistics().player().ok_or(E::PlayerUnavailable)?;
    let source = state
        .surface()
        .get(id)
        .filter(|source| {
            source.is_planted_annual()
                && source.perennial_root_mass() == ANNUAL_SEED_MASS
                && source.remaining_mass().is_zero()
        })
        .ok_or(E::NoDormantSeed)?;
    if source.position() != player.position()
        && !super::shrub::adjacent_sites(player.position()).any(|site| site == source.position())
    {
        return Err(E::NoDormantSeed);
    }
    if !state.can_spend_inventory_revisions(1) || !state.can_spend_surface_revisions(1) {
        return Err(E::CapacityExhausted);
    }
    let history = MaterialStorageHistory::with_ambient_age_parts(
        source.ambient_age_parts_at_created_at(),
        source.created_at(),
    )
    .rebase(
        state.tick(),
        crate::inventory::AMBIENT_PRESERVATION_MULTIPLIER_PPM,
    )
    .ok_or(E::CapacityExhausted)?;
    let entry = MaterialIngressEntry::from_surface_parcel(
        ANNUAL_SEED_MASS,
        source.material_profile().clone(),
        source.material_provenance(),
        history,
    );
    let ingress = validate_material_ingress(
        registries,
        state.inventory(),
        player.carried_stockpile(),
        [entry],
        state.tick(),
    )
    .map_err(|_| E::SeedRecoveryCapacity)?;
    if !state.has_material_lot_id_headroom_from(ingress.next_lot_id(), 0) {
        return Err(E::CapacityExhausted);
    }
    Ok(ingress)
}

pub struct AnnualRecoveryOption {
    pub resource: SurfaceResourceId,
    pub position: VoxelCoord,
    pub commodity: CommodityKey,
    pub blocker: Option<AnnualPlantingError>,
}

pub fn player_annual_recovery_options(
    registries: &Registries,
    state: &AppState,
) -> Vec<AnnualRecoveryOption> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    std::iter::once(player.position())
        .chain(super::shrub::adjacent_sites(player.position()))
        .flat_map(|site| state.surface().perennial_resources_at(site))
        .filter(|source| {
            source.is_planted_annual()
                && source.perennial_root_mass() == ANNUAL_SEED_MASS
                && source.remaining_mass().is_zero()
        })
        .map(|source| AnnualRecoveryOption {
            resource: source.id(),
            position: source.position(),
            commodity: source.commodity(),
            blocker: plan_seed_recovery(registries, state, source.id()).err(),
        })
        .collect()
}

/// Read-only local sowing rows use the same admission and exact carried cohort as execution.
pub struct AnnualPlantingOption {
    pub stack_index: usize,
    pub stack: MaterialStackProjection,
    pub position: VoxelCoord,
    pub fertility_ppm: u32,
    pub blocker: Option<AnnualPlantingError>,
}

pub fn player_annual_planting_options(
    registries: &Registries,
    state: &AppState,
) -> Vec<AnnualPlantingOption> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    let Ok(stacks) = project_material_stacks(registries, state, player.carried_stockpile()) else {
        return Vec::new();
    };
    let sites = super::shrub::adjacent_sites(player.position())
        .filter(|site| {
            state.world().has_generated_terrain_at(*site)
                && crate::world::rooted_transplant_destination_clear(registries, state, *site)
        })
        .collect::<Vec<_>>();
    let mut options = Vec::new();
    for (index, stack) in stacks
        .into_iter()
        .enumerate()
        .filter(|(_, stack)| is_annual_seed(stack.commodity()))
    {
        for &position in &sites {
            let Some(fertility_ppm) = annual_fertility_at(state, position, None, state.tick())
            else {
                continue;
            };
            options.push(AnnualPlantingOption {
                stack_index: index + 1,
                fertility_ppm,
                blocker: plan_annual_crop(registries, state, &stack, position).err(),
                stack: stack.clone(),
                position,
            });
        }
    }
    options
}
