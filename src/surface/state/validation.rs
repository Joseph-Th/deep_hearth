//! Trusted-load validation for finite loose surface-resource state.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::state::AppState;
use crate::core::time::{ControlTick, SimulationTick};
use crate::material::{
    MaterialPhase, MaterialRegistry, validate_material_particle_size_state,
    validate_material_phase_state,
};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::material_drop::PLAYER_MATERIAL_DROP_PICKUP_DELAY_CONTROL_TICKS;
use crate::world::{BlockCollisionShape, ChunkCoord, WorldRegistry, WorldState};

use super::{SurfaceResourceId, SurfaceResourceLifecycle, SurfaceResourceRecord};

mod errors;
pub use errors::SurfaceResourceValidationError;

fn validate_material_profile(
    materials: &MaterialRegistry,
    resource: SurfaceResourceId,
    record: &SurfaceResourceRecord,
) -> Result<(), SurfaceResourceValidationError> {
    let commodity = record.commodity();
    if materials.get_material(commodity.material()).is_none() {
        return Err(SurfaceResourceValidationError::UnknownMaterial {
            resource,
            material: commodity.material(),
        });
    }
    let Some(form) = materials.get_form(commodity.form()) else {
        return Err(SurfaceResourceValidationError::UnknownForm {
            resource,
            form: commodity.form(),
        });
    };
    if !materials.has_commodity(commodity) {
        return Err(SurfaceResourceValidationError::UnsupportedCommodity {
            resource,
            commodity,
        });
    }
    if form.phase() != MaterialPhase::Solid {
        return Err(SurfaceResourceValidationError::UnsupportedPhase {
            resource,
            form: commodity.form(),
            phase: form.phase(),
        });
    }
    for component in record.composition().components() {
        if materials.get_material(component.material()).is_none() {
            return Err(SurfaceResourceValidationError::UnknownCompositionMaterial {
                resource,
                material: component.material(),
            });
        }
    }
    validate_material_phase_state(
        materials,
        commodity,
        record.composition(),
        record.temperature(),
    )
    .map_err(|error| SurfaceResourceValidationError::InvalidPhaseState { resource, error })?;
    validate_material_particle_size_state(
        materials,
        commodity,
        record.material_profile().particle_size_distribution(),
    )
    .map_err(|error| SurfaceResourceValidationError::InvalidParticleSizeState { resource, error })
}

fn validate_resource_identity_and_mass(
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
) -> Result<(), SurfaceResourceValidationError> {
    if key.value() == 0 || record.id.value() == 0 {
        return Err(SurfaceResourceValidationError::ZeroResourceId);
    }
    if key != record.id {
        return Err(SurfaceResourceValidationError::IdMismatch {
            key,
            record: record.id,
        });
    }
    if record.initial_mass().is_zero() {
        return Err(SurfaceResourceValidationError::ZeroInitialMass { resource: key });
    }
    if record.remaining_mass() > record.initial_mass() && !record.is_planted_annual() {
        return Err(SurfaceResourceValidationError::RemainingMassExceedsInitial { resource: key });
    }
    Ok(())
}

/// An annual plot has exactly one seed investment and one bounded growth settlement.
fn validate_annual_budget(
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
    current: SimulationTick,
    plant: super::PerennialForage,
) -> Result<(), SurfaceResourceValidationError> {
    use crate::surface::{ANNUAL_MAX_CROP, ANNUAL_RECOVERY_TICKS, ANNUAL_SEED_MASS};
    let invalid = || SurfaceResourceValidationError::InvalidPerennialBudget { resource: key };
    if record.kind() != super::SurfaceResourceKind::Opportunity
        || record.initial_mass() != ANNUAL_SEED_MASS
        || plant.original_fruit != ANNUAL_MAX_CROP
        || record.composition().pure_material() != Some(record.commodity().material())
        || !record.shrub_moves.is_empty()
        || !record.organic_moves.is_empty()
        || record.automatic_pickup_delay_started_at().is_some()
    {
        return Err(invalid());
    }
    if plant.assimilated.is_zero() {
        let dormant = plant.root_reserve == ANNUAL_SEED_MASS
            && plant.harvested.is_zero()
            && record.depleted_at() == Some(record.created_at());
        let recovered = plant.root_reserve.is_zero()
            && plant.harvested == ANNUAL_SEED_MASS
            && record
                .depleted_at()
                .is_some_and(|at| at >= record.created_at());
        if !(dormant || recovered)
            || !record.remaining_mass().is_zero()
            || plant.ripened_at != record.created_at()
        {
            return Err(invalid());
        }
    } else {
        let produced = ANNUAL_SEED_MASS
            .checked_add(plant.assimilated)
            .ok_or_else(invalid)?;
        if produced > ANNUAL_MAX_CROP
            || !plant.root_reserve.is_zero()
            || plant.harvested.checked_add(record.remaining_mass()) != Some(produced)
            || plant.ripened_at > current
            || plant
                .ripened_at
                .value()
                .saturating_sub(record.created_at().value())
                < ANNUAL_RECOVERY_TICKS
            || !plant
                .ripened_at
                .value()
                .is_multiple_of(crate::world::WEATHER_FRONT_TICKS)
            || record.depleted_at().is_some_and(|at| at < plant.ripened_at)
        {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Perennial shrub roots or fungal mycelium, fruit and clocks share a finite budget.
fn validate_perennial_budget(
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
    current: SimulationTick,
) -> Result<(), SurfaceResourceValidationError> {
    if let Some(plant) = record.perennial {
        if record.is_planted_annual() {
            return validate_annual_budget(key, record, current, plant);
        }
        let original = plant.original_fruit.milligrams();
        let expected_total = original.checked_add(original / 2);
        if record.kind() != super::SurfaceResourceKind::Opportunity
            || record.commodity().form() != crate::content::FORM_FOOD
            || !matches!(
                record.commodity().material(),
                crate::content::MATERIAL_BERRIES
                    | crate::content::MATERIAL_WILD_NUTS
                    | crate::content::MATERIAL_EDIBLE_FUNGI
                    | crate::content::MATERIAL_WILD_TUBERS
            )
            || record.created_at() != SimulationTick::ZERO
            || original == 0
            || expected_total != Some(record.initial_mass().milligrams())
            || (record.commodity().material() != crate::content::MATERIAL_EDIBLE_FUNGI
                && !plant.assimilated.is_zero())
            || u128::from(plant.harvested.milligrams())
                + u128::from(plant.root_reserve.milligrams())
                + u128::from(record.remaining_mass().milligrams())
                != u128::from(record.initial_mass().milligrams())
                    + u128::from(plant.assimilated.milligrams())
            || plant.root_reserve > record.initial_mass()
            || record.remaining_mass().milligrams() > original
            || record
                .remaining_mass()
                .milligrams()
                .checked_add(plant.root_reserve.milligrams())
                .is_none_or(|sum| sum > record.initial_mass().milligrams())
            || plant.ripened_at < record.created_at()
            || plant.ripened_at > current
            || !plant
                .ripened_at
                .value()
                .is_multiple_of(crate::world::WEATHER_FRONT_TICKS)
            || record
                .depleted_at()
                .is_some_and(|depleted| plant.ripened_at > depleted)
            || record.ambient_age_parts_at_created_at() != 0
        {
            return Err(SurfaceResourceValidationError::InvalidPerennialBudget { resource: key });
        }
    }
    Ok(())
}

/// Relocation history is bounded by original seed geometry, time and owner revisions.
fn validate_shrub_history(
    app: &AppState,
    record: &SurfaceResourceRecord,
    transplant_revisions: &mut BTreeSet<u64>,
) -> Result<(), SurfaceResourceValidationError> {
    let invalid = || SurfaceResourceValidationError::InvalidPerennialBudget {
        resource: record.id(),
    };
    if record.shrub_moves.is_empty() {
        return Ok(());
    }
    let plant = record.perennial.ok_or_else(invalid)?;
    if !matches!(
        record.commodity().material(),
        crate::content::MATERIAL_BERRIES
            | crate::content::MATERIAL_WILD_NUTS
            | crate::content::MATERIAL_EDIBLE_FUNGI
            | crate::content::MATERIAL_WILD_TUBERS
    ) {
        return Err(invalid());
    }
    let mut previous = record.perennial_origin();
    let mut revision = 0;
    let mut at = record.created_at();
    for movement in &record.shrub_moves {
        if movement.from != previous
            || !super::super::shrub::is_local_shrub_step(movement.from, movement.to)
            || movement.revision <= revision
            || movement.revision > app.surface().revision()
            || !transplant_revisions.insert(movement.revision)
            || movement.at < at
            || movement.at > app.tick()
            || !app.world().has_generated_terrain_at(movement.from)
            || !app.world().has_generated_terrain_at(movement.to)
        {
            return Err(invalid());
        }
        previous = movement.to;
        revision = movement.revision;
        at = movement.at;
    }
    if previous != record.position() {
        return Err(invalid());
    }
    if plant.ripened_at > at {
        let profile = app.world().generation_profile().ok_or_else(invalid)?;
        let recovery = crate::world::rooted_crop_recovery_at(
            profile.seed(),
            record.position(),
            record.commodity(),
        );
        if plant.ripened_at.value() - at.value() < recovery {
            return Err(invalid());
        }
    } else if record.lifecycle() != SurfaceResourceLifecycle::Depleted
        || record.depleted_at().is_none_or(|depleted| depleted > at)
    {
        return Err(invalid());
    }
    Ok(())
}

fn validate_resource_lifecycle_and_clocks(
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
    current: SimulationTick,
    current_control: ControlTick,
) -> Result<(), SurfaceResourceValidationError> {
    match record.lifecycle {
        SurfaceResourceLifecycle::Available if record.remaining_mass.is_zero() => {
            return Err(SurfaceResourceValidationError::AvailableWithoutMass { resource: key });
        }
        SurfaceResourceLifecycle::Depleted if !record.remaining_mass.is_zero() => {
            return Err(SurfaceResourceValidationError::DepletedWithRemainingMass {
                resource: key,
            });
        }
        SurfaceResourceLifecycle::Available | SurfaceResourceLifecycle::Depleted => {}
    }
    if record.created_at > current {
        return Err(SurfaceResourceValidationError::CreatedInFuture { resource: key });
    }
    if let Some(started_at) = record.automatic_pickup_delay_started_at() {
        if started_at.simulation_tick() != record.created_at() {
            return Err(SurfaceResourceValidationError::PickupDelayTickMismatch { resource: key });
        }
        if started_at > current_control {
            return Err(SurfaceResourceValidationError::PickupDelayStartedInFuture {
                resource: key,
            });
        }
        if started_at
            .checked_add_steps(PLAYER_MATERIAL_DROP_PICKUP_DELAY_CONTROL_TICKS)
            .is_none()
        {
            return Err(
                SurfaceResourceValidationError::PickupDelayScheduleOverflow { resource: key },
            );
        }
    }
    match (record.lifecycle, record.depleted_at) {
        (SurfaceResourceLifecycle::Available, Some(_)) => {
            return Err(SurfaceResourceValidationError::AvailableHasDepletionTick {
                resource: key,
            });
        }
        (SurfaceResourceLifecycle::Depleted, None) => {
            return Err(
                SurfaceResourceValidationError::DepletedMissingDepletionTick { resource: key },
            );
        }
        (SurfaceResourceLifecycle::Depleted, Some(at)) if at < record.created_at => {
            return Err(SurfaceResourceValidationError::DepletionBeforeCreation { resource: key });
        }
        (SurfaceResourceLifecycle::Depleted, Some(at)) if at > current => {
            return Err(SurfaceResourceValidationError::DepletedInFuture { resource: key });
        }
        _ => {}
    }
    Ok(())
}

fn validate_resource_material_history(
    materials: &MaterialRegistry,
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
) -> Result<(), SurfaceResourceValidationError> {
    let latest_created_at = record.material_provenance().latest_created_at();
    if latest_created_at > record.created_at() {
        return Err(
            SurfaceResourceValidationError::ProvenanceAfterSurfaceCreation {
                resource: key,
                latest_created_at,
                surface_created_at: record.created_at(),
            },
        );
    }
    if !crate::inventory::MaterialStorageHistory::with_ambient_age_parts(
        record.ambient_age_parts_at_created_at(),
        record.created_at(),
    )
    .has_reachable_accumulated_age()
    {
        return Err(SurfaceResourceValidationError::UnreachableAmbientAge { resource: key });
    }
    record.composition().validate().map_err(|error| {
        SurfaceResourceValidationError::InvalidComposition {
            resource: key,
            error,
        }
    })?;
    if record
        .composition()
        .parts_per_million(record.commodity().material())
        == 0
    {
        return Err(SurfaceResourceValidationError::CompositionMissingHost {
            resource: key,
            host: record.commodity().material(),
        });
    }
    validate_material_profile(materials, key, record)
}

/// Validates identity, finite biomass, lifecycle, time and physical composition in stable
/// rejection order. Runtime creation and trusted-load replay share this exact contract.
pub(in crate::surface) fn validate_surface_resource_record(
    materials: &MaterialRegistry,
    key: SurfaceResourceId,
    record: &SurfaceResourceRecord,
    current: SimulationTick,
    current_control: ControlTick,
) -> Result<(), SurfaceResourceValidationError> {
    validate_resource_identity_and_mass(key, record)?;
    validate_perennial_budget(key, record, current)?;
    validate_resource_lifecycle_and_clocks(key, record, current, current_control)?;
    validate_resource_material_history(materials, key, record)
}

/// Tree trunks occupy cells whose underlying terrain block is still air.
/// A missing world column is not yet solid authority.
fn surface_position_has_solid_world_after_felling(
    world_registry: &WorldRegistry,
    world: &WorldState,
    position: VoxelCoord,
    felled_root: Option<VoxelCoord>,
) -> bool {
    // A validated atomic felling removes only the named root before its log
    // parcel lands. The adjacent upper trunk and all other trees remain solid.
    if felled_root == Some(position) && world.tree_at(position).is_some() {
        return world
            .block_at(position)
            .and_then(|block| world_registry.block_for_state(block))
            .is_some_and(|block| block.collision() == BlockCollisionShape::FullCube);
    }
    world.full_cell_collision_at(world_registry, position) == Some(true)
}

/// Creation, relocation and trusted load share one physical custody admission.
pub(in crate::surface) fn validate_surface_resource_site(
    registries: &Registries,
    state: &AppState,
    resource: SurfaceResourceId,
    voxel: VoxelCoord,
    felled_root: Option<VoxelCoord>,
) -> Result<(), SurfaceResourceValidationError> {
    if surface_position_has_solid_world_after_felling(
        registries.world(),
        state.world(),
        voxel,
        felled_root,
    ) {
        return Err(SurfaceResourceValidationError::EmbeddedInSolidWorld { resource, voxel });
    }
    if state.structures().blocks_full_cell(voxel) {
        return Err(SurfaceResourceValidationError::EmbeddedInSolidStructure { resource, voxel });
    }
    if crate::world::generated_position_lacks_fixed_footing(registries, state, voxel) {
        return Err(SurfaceResourceValidationError::RequiresFixedFloor { resource, voxel });
    }
    Ok(())
}

pub(in crate::surface) fn validate_surface_resource_physical_position(
    registries: &Registries,
    state: &AppState,
    record: &SurfaceResourceRecord,
    felled_root: Option<VoxelCoord>,
) -> Result<(), SurfaceResourceValidationError> {
    if record.lifecycle() == SurfaceResourceLifecycle::Available
        || record.rooted_biomass_occupies_site()
    {
        validate_surface_resource_site(
            registries,
            state,
            record.id(),
            record.position(),
            felled_root,
        )?;
        // Prospective generation checks the incoming chunk itself. Existing
        // terrain must already contain a rootable floor; trusted load also
        // separately requires a generated origin for every perennial.
        if record.rooted_biomass_occupies_site()
            && state.world().has_generated_terrain_at(record.position())
            && !state.world().has_rootable_soil_floor(record.position())
        {
            return Err(SurfaceResourceValidationError::PerennialRequiresSoil {
                resource: record.id(),
                position: record.position(),
            });
        }
    }
    Ok(())
}

fn validate_rooted_origin(
    registries: &Registries,
    app: &AppState,
    record: &SurfaceResourceRecord,
    origin: VoxelCoord,
    plant: super::PerennialForage,
    seeded: &mut BTreeMap<(ChunkCoord, bool), SurfaceResourceId>,
) -> Result<(), SurfaceResourceValidationError> {
    let invalid = || SurfaceResourceValidationError::InvalidPerennialBudget {
        resource: record.id(),
    };
    let profile = app.world().generation_profile().ok_or_else(invalid)?;
    if record.is_planted_annual() {
        let food = registries
            .survival()
            .get_food(record.commodity())
            .ok_or_else(invalid)?;
        let fertility = crate::surface::annual_crop_fertility(app, record).ok_or_else(invalid)?;
        let maximum =
            crate::surface::fertility_scaled_crop(crate::surface::ANNUAL_MAX_CROP, fertility);
        if crate::surface::ANNUAL_SEED_MASS
            .checked_add(plant.assimilated)
            .is_none_or(|mass| mass > maximum)
        {
            return Err(invalid());
        }
        if !food
            .consumption_temperature()
            .contains(record.temperature())
            || record.ambient_age_parts_at_created_at()
                >= u128::from(food.shelf_life().value())
                    * crate::inventory::STORAGE_AGE_PARTS_PER_TICK
        {
            return Err(invalid());
        }
        return Ok(());
    }
    if !crate::world::seeded_perennial_matches(
        profile,
        origin,
        record.commodity(),
        plant.original_fruit,
    ) {
        return Err(invalid());
    }
    let chunk = ChunkCoord::containing(origin);
    let understory = matches!(
        record.commodity().material(),
        crate::content::MATERIAL_EDIBLE_FUNGI | crate::content::MATERIAL_WILD_TUBERS
    );
    if let Some(previous) = seeded.insert((chunk, understory), record.id()) {
        return Err(SurfaceResourceValidationError::DuplicateSeededPerennial {
            resource: record.id(),
            previous,
            chunk,
        });
    }
    Ok(())
}

pub(crate) fn validate_loaded_surface_resources(
    registries: &Registries,
    app: &AppState,
) -> Result<(), SurfaceResourceValidationError> {
    let state = app.surface();
    let world = app.world();
    if state.next_resource_id == 0 {
        return Err(SurfaceResourceValidationError::ZeroNextResourceId);
    }
    if let Some(highest) = state.resources.keys().next_back().copied()
        && state.next_resource_id <= highest.value()
    {
        return Err(SurfaceResourceValidationError::NextIdNotAfterExisting {
            next: state.next_resource_id,
            highest,
        });
    }
    // Each selected 32 m district independently permits one shrub and one
    // fungus colony. Two alternate candidate sites of the *same* family
    // cannot both be loaded, even when each is individually seed-plausible.
    let mut perennial_by_chunk = BTreeMap::<(ChunkCoord, bool), SurfaceResourceId>::new();
    let mut living_sites = BTreeMap::<VoxelCoord, SurfaceResourceId>::new();
    let mut transplant_revisions = BTreeSet::new();
    for (key, record) in &state.resources {
        validate_surface_resource_record(
            registries.materials(),
            *key,
            record,
            app.tick(),
            app.control_tick(),
        )?;
        validate_shrub_history(app, record, &mut transplant_revisions)?;
        if let Some(plant) = record.perennial {
            // Natural biomass enters custody only with the terrain chunk that
            // generated it. A seed-plausible site in an unexplored chunk is
            // not an actual plant and must not become trusted on save load.
            if !world.has_generated_terrain_at(record.position()) {
                return Err(SurfaceResourceValidationError::PerennialSiteNotGenerated {
                    resource: *key,
                    position: record.position(),
                });
            }
            let origin = record.perennial_origin();
            if !world.has_generated_terrain_at(origin) {
                return Err(SurfaceResourceValidationError::PerennialSiteNotGenerated {
                    resource: *key,
                    position: origin,
                });
            }
            if record.rooted_biomass_occupies_site()
                && living_sites.insert(record.position(), *key).is_some()
            {
                return Err(SurfaceResourceValidationError::InvalidPerennialBudget {
                    resource: *key,
                });
            }
            validate_rooted_origin(
                registries,
                app,
                record,
                origin,
                plant,
                &mut perennial_by_chunk,
            )?;
        }
        validate_surface_resource_physical_position(registries, app, record, None)?;
    }
    super::decomposition::validate_decomposition_history(registries, app)?;
    if !state.has_valid_derived_indexes() {
        return Err(SurfaceResourceValidationError::InvalidLocationIndex);
    }
    Ok(())
}

#[cfg(test)]
#[path = "validation_perennial_tests.rs"]
mod perennial_tests;
