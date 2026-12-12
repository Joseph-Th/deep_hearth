//! Performs exhaustive trusted-load validation across the root runtime graph.

use crate::energy::validate_loaded_energy;
use crate::equipment::validate_loaded_equipment;
use crate::fluid::{
    validate_loaded_fluid, validate_loaded_natural_spring_locations,
    validate_loaded_water_jar_custody,
};
use crate::geology::{validate_loaded_geological_knowledge, validate_loaded_geology};
use crate::inventory::validate_loaded_inventory;
use crate::kobolds::validate_loaded_kobolds;
use crate::labor::validate_loaded_player_work;
use crate::logistics::validate_loaded_logistics;
use crate::mining::{validate_loaded_mining, validate_loaded_mining_jobs};
use crate::production::{validate_loaded_production, validate_loaded_production_schedule_history};
use crate::registry::Registries;
use crate::structural::validate_loaded_structure;
use crate::surface::validate_loaded_surface_resources;
use crate::survival::{validate_loaded_survival, validate_player_reserves};
use crate::world::validate_loaded_world;

use super::AppState;

mod error;
mod inventory;
mod production;
mod reservations;
mod structural;

pub use error::StateValidationError;
use inventory::validate_inventory_references;
use production::validate_production_references;
use reservations::validate_reserved_inbound;
use structural::validate_structural_integrations;

/// Validates decoded persistent state before it can re-enter the runtime.
pub fn validate_loaded_state(
    registries: &Registries,
    state: &AppState,
) -> Result<(), StateValidationError> {
    if state.control_tick() > crate::core::time::ControlTick::MAX_COMPLETE {
        return Err(StateValidationError::ControlTickPastFinalBoundary {
            control: state.control_tick(),
            maximum: crate::core::time::ControlTick::MAX_COMPLETE,
        });
    }
    let derived_simulation = state.control_tick().simulation_tick();
    if derived_simulation != state.tick() {
        return Err(StateValidationError::ClockMismatch {
            control: state.control_tick(),
            stored_simulation: state.tick(),
            derived_simulation,
        });
    }
    validate_loaded_energy(
        registries.energy(),
        registries.materials(),
        &state.systems.energy,
        state.tick(),
    )
    .map_err(StateValidationError::Energy)?;
    validate_loaded_fluid(
        registries.fluid(),
        registries.materials(),
        &state.systems.fluid,
        state.tick(),
    )
    .map_err(StateValidationError::Fluid)?;
    validate_loaded_equipment(
        registries.equipment(),
        registries.materials(),
        &state.systems.equipment,
        state.tick(),
    )
    .map_err(StateValidationError::Equipment)?;
    validate_loaded_structure(
        registries.structural(),
        registries.materials(),
        &state.systems.structures,
        state.tick(),
        registries.core().gravity(),
    )
    .map_err(StateValidationError::Structure)?;
    validate_loaded_world(registries.world(), &state.systems.world)
        .map_err(StateValidationError::World)?;
    validate_loaded_surface_resources(registries, state).map_err(StateValidationError::Surface)?;
    validate_loaded_kobolds(registries, state).map_err(StateValidationError::Kobolds)?;
    state
        .combat()
        .validate(registries.equipment(), state.control_tick())
        .map_err(StateValidationError::Combat)?;
    validate_loaded_inventory(
        registries.materials(),
        &state.systems.inventory,
        state.tick(),
    )
    .map_err(StateValidationError::Inventory)?;
    validate_loaded_logistics(registries, state).map_err(StateValidationError::Logistics)?;
    validate_loaded_water_jar_custody(state).map_err(StateValidationError::Fluid)?;
    validate_loaded_natural_spring_locations(registries.world(), state)
        .map_err(StateValidationError::Fluid)?;
    validate_tree_integrations(registries, state)?;
    crate::combat::validate_loaded_combat_references(registries.equipment(), state)
        .map_err(StateValidationError::Combat)?;

    // Validate trace-backed enclosure matter before cross-owner structural accounting derives its
    // mass. This keeps malformed decoded trace sums on the validation-error path rather than the
    // runtime-invariant panic path used by already trusted state.
    validate_inventory_references(registries, state)?;
    if let Some(position) = state
        .surface()
        .perennial_resources()
        .filter(|source| source.rooted_biomass_occupies_site())
        .map(|source| source.position())
        .find(|position| state.has_enclosed_stockpile_at(*position))
    {
        return Err(StateValidationError::EnclosureOverlapsRootedForage { position });
    }
    validate_structural_integrations(registries, state)?;
    validate_loaded_geology(registries.materials(), &state.systems.geology, state.tick())
        .map_err(StateValidationError::Geology)?;
    validate_loaded_geological_knowledge(
        registries.materials(),
        &state.systems.geological_knowledge,
        state.tick(),
    )
    .map_err(StateValidationError::GeologicalKnowledge)?;
    crate::geology::validate_loaded_geological_evidence_against_world(
        registries.labor(),
        &state.systems.geology,
        &state.systems.geological_knowledge,
    )
    .map_err(StateValidationError::GeologicalKnowledge)?;
    validate_loaded_production(&state.systems.production, state.tick())
        .map_err(StateValidationError::Production)?;
    validate_loaded_mining(&state.systems.mining, state.tick())
        .map_err(StateValidationError::Mining)?;
    validate_loaded_survival(
        registries.survival(),
        registries.materials(),
        registries.fluid(),
        &state.systems.survival,
        state.tick(),
    )
    .map_err(StateValidationError::Survival)?;

    let expected_reservations = validate_production_references(registries, state)?;
    crate::production::validate_loaded_reaction_order(registries, state)
        .map_err(StateValidationError::Production)?;
    validate_loaded_production_schedule_history(&state.systems.production, state.tick())
        .map_err(StateValidationError::Production)?;
    validate_loaded_mining_jobs(registries, state).map_err(StateValidationError::MiningJob)?;
    validate_reserved_inbound(state, expected_reservations)?;
    validate_loaded_player_work(registries, state, &state.systems.player_work)
        .map_err(StateValidationError::PlayerWork)?;
    validate_shared_future_capacity(state)?;
    // This is a load-only conservation check, not a per-control-tick scan.
    // Malformed external-biomass ledgers must not become trusted arithmetic state.
    let atmospheric_input = state.world().assimilated_wood_at(state.tick());
    if atmospheric_input.is_none()
        || ((state.world().trees().next().is_some()
            || atmospheric_input != Some(crate::core::quantity::AggregateMass::ZERO))
            && crate::matter::calculate_matter_accounting(state).is_err())
    {
        return Err(StateValidationError::World(
            crate::world::WorldValidationError::InvalidPhotosyntheticAccounting,
        ));
    }

    Ok(())
}

/// Cross-owner tree clearance cannot be established from the isolated world snapshot.
/// Trusted loads must reject trees moved into actors, built infrastructure, loose matter,
/// or timestamps that claim biomass growth before the sapling existed.
fn validate_tree_integrations(
    registries: &Registries,
    state: &AppState,
) -> Result<(), StateValidationError> {
    crate::world::validate_woodland_water_custody(state).map_err(StateValidationError::World)?;
    crate::world::validate_woodland_nutrient_custody(registries, state)
        .map_err(StateValidationError::World)?;
    crate::world::validate_woodland_population_custody(state)
        .map_err(StateValidationError::World)?;
    crate::world::validate_woodland_hydric_observations(state)
        .map_err(StateValidationError::World)?;
    crate::world::validate_woodland_light_observations(registries, state)
        .map_err(StateValidationError::World)?;
    for cut in state.world().soil_cuts() {
        if cut.at > state.tick() {
            return Err(StateValidationError::World(
                crate::world::WorldValidationError::InvalidSoilCutHistory { cell: cut.cell },
            ));
        }
    }
    for transplant in state.world().transplants() {
        if transplant.transplanted_at() > state.tick() {
            return Err(StateValidationError::World(
                crate::world::WorldValidationError::InvalidTreeTransplant {
                    origin: transplant.origin(),
                },
            ));
        }
    }
    for felled in state.world().felled_trees() {
        if felled.felled_at() > state.tick() {
            return Err(StateValidationError::World(
                crate::world::WorldValidationError::InvalidFelledTree {
                    root: felled.root(),
                },
            ));
        }
    }
    for tree in state.world().trees() {
        let root = tree.root();
        let head = root
            .y()
            .checked_add(1)
            .map(|y| crate::spatial::VoxelCoord::new(root.x(), y, root.z()));
        let invalid = tree.sprouted_at() > state.tick()
            || [Some(root), head].into_iter().flatten().any(|voxel| {
                state.structures().has_embodied_member_at(voxel)
                    || state.logistics().has_stationary_occupant_at(voxel)
                    || state
                        .surface()
                        .available_resources_at(Some(voxel))
                        .next()
                        .is_some()
                    || state.surface().rooted_biomass_occupies_voxel(voxel)
                    || crate::logistics::player_body_occupies_voxel(registries, state, voxel)
                    || crate::kobolds::opening_kobold_occupies_voxel(state, voxel)
                    || crate::kobolds::temple_caste_occupies_voxel(registries, state, voxel)
            });
        if invalid {
            return Err(StateValidationError::World(
                crate::world::WorldValidationError::InvalidStandingTree { root },
            ));
        }
    }
    Ok(())
}

fn validate_shared_future_capacity(state: &AppState) -> Result<(), StateValidationError> {
    let world_required = state
        .checked_future_world_revision_demand()
        .ok_or(StateValidationError::FutureWorldRevisionDemandOverflow)?;
    let world_revision = state.world().revision();
    if world_revision.checked_add(world_required).is_none() {
        return Err(StateValidationError::FutureWorldRevisionCapacityExhausted {
            revision: world_revision,
            required: world_required,
        });
    }
    let logistics_required = state.future_logistics_revision_demand();
    let logistics_revision = state.logistics().revision();
    if logistics_revision.checked_add(logistics_required).is_none() {
        return Err(
            StateValidationError::FutureLogisticsRevisionCapacityExhausted {
                revision: logistics_revision,
                required: logistics_required,
            },
        );
    }
    let surface_resource_ids_required = state
        .checked_future_surface_resource_id_demand()
        .ok_or(StateValidationError::FutureSurfaceResourceIdDemandOverflow)?;
    let next_surface_resource_id = state.surface().next_resource_id();
    if next_surface_resource_id
        .checked_add(surface_resource_ids_required)
        .is_none()
    {
        return Err(
            StateValidationError::FutureSurfaceResourceIdCapacityExhausted {
                next_resource_id: next_surface_resource_id,
                required: surface_resource_ids_required,
            },
        );
    }
    let material_lot_ids_required = state
        .checked_future_material_lot_id_demand()
        .ok_or(StateValidationError::FutureMaterialLotIdDemandOverflow)?;
    let next_material_lot_id = state.inventory().next_lot_id();
    if next_material_lot_id
        .checked_add(material_lot_ids_required)
        .is_none()
    {
        return Err(StateValidationError::FutureMaterialLotIdCapacityExhausted {
            next_lot_id: next_material_lot_id,
            required: material_lot_ids_required,
        });
    }
    let inventory_required = state
        .checked_future_inventory_revision_demand()
        .ok_or(StateValidationError::FutureInventoryRevisionDemandOverflow)?;
    let inventory_revision = state.inventory().revision();
    if inventory_revision.checked_add(inventory_required).is_none() {
        return Err(
            StateValidationError::FutureInventoryRevisionCapacityExhausted {
                revision: inventory_revision,
                required: inventory_required,
            },
        );
    }
    let energy_required = state
        .checked_future_energy_revision_demand()
        .ok_or(StateValidationError::FutureEnergyRevisionDemandOverflow)?;
    let energy_revision = state.energy().revision();
    if energy_revision.checked_add(energy_required).is_none() {
        return Err(
            StateValidationError::FutureEnergyRevisionCapacityExhausted {
                revision: energy_revision,
                required: energy_required,
            },
        );
    }
    let equipment_required = state
        .checked_future_equipment_revision_demand()
        .ok_or(StateValidationError::FutureEquipmentRevisionDemandOverflow)?;
    let equipment_revision = state.equipment().revision();
    if equipment_revision.checked_add(equipment_required).is_none() {
        return Err(
            StateValidationError::FutureEquipmentRevisionCapacityExhausted {
                revision: equipment_revision,
                required: equipment_required,
            },
        );
    }
    let surface_required = state
        .checked_future_surface_revision_demand()
        .ok_or(StateValidationError::FutureSurfaceRevisionDemandOverflow)?;
    let surface_revision = state.surface().revision();
    if surface_revision.checked_add(surface_required).is_none() {
        return Err(
            StateValidationError::FutureSurfaceRevisionCapacityExhausted {
                revision: surface_revision,
                required: surface_required,
            },
        );
    }
    let mining_required = state
        .checked_future_mining_revision_demand()
        .ok_or(StateValidationError::FutureMiningRevisionDemandOverflow)?;
    let mining_revision = state.mining().revision();
    if mining_revision.checked_add(mining_required).is_none() {
        return Err(
            StateValidationError::FutureMiningRevisionCapacityExhausted {
                revision: mining_revision,
                required: mining_required,
            },
        );
    }
    let structure_required = state
        .checked_future_structure_revision_demand()
        .ok_or(StateValidationError::FutureStructureRevisionDemandOverflow)?;
    let structure_revision = state.structures().revision();
    if structure_revision.checked_add(structure_required).is_none() {
        return Err(
            StateValidationError::FutureStructureRevisionCapacityExhausted {
                revision: structure_revision,
                required: structure_required,
            },
        );
    }
    Ok(())
}

/// Debug-asserts runtime invariants after one authoritative simulation mutation.
///
/// Compact generated-world storage is comparatively expensive to replay. World ownership is
/// revisioned, so callers provide the revision observed before the mutation and this audit replays
/// full world validation only when that owner actually changed. Trusted-load validation remains
/// exhaustive regardless of revision history.
pub(crate) fn debug_assert_runtime_invariants(
    registries: &Registries,
    state: &AppState,
    world_revision_before: u64,
) {
    debug_assert!(
        state.control_tick() <= crate::core::time::ControlTick::MAX_COMPLETE
            && state.control_tick().simulation_tick() == state.tick(),
        "Runtime Invariant 6 (Lifecycle Validity): control and slow-simulation clocks must remain synchronized"
    );
    debug_assert!(
        state.systems.mining.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): mining job ID cursor must remain above every allocated job"
    );
    // This traverses the entire cross-owner logistics graph. Keep the
    // validation itself debug-only, not just the assertion on its result:
    // this helper runs after every 20 Hz control step in release builds too.
    #[cfg(debug_assertions)]
    {
        let logistics_validation = validate_loaded_logistics(registries, state);
        debug_assert!(
            logistics_validation.is_ok(),
            "Runtime Invariants 6/8: logistics state must remain valid: {logistics_validation:?}"
        );
    }
    debug_assert!(
        state.systems.energy.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): energy store ID cursor must remain valid"
    );
    debug_assert!(
        state.systems.fluid.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): fluid store ID cursor must remain valid"
    );
    debug_assert!(
        state.systems.equipment.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): equipment ID cursor must remain valid"
    );
    debug_assert!(
        state.systems.structures.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): structural ID cursor must remain valid"
    );
    if state.world().revision() != world_revision_before {
        debug_assert!(
            validate_loaded_world(registries.world(), &state.systems.world).is_ok(),
            "Runtime Invariants 6/8: generated world chunks must retain valid compact block-state storage"
        );
    }
    debug_assert!(
        state.systems.surface.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): surface resource ID cursor must remain above every allocated resource"
    );
    debug_assert!(
        state.systems.geology.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): geological deposit ID cursor must remain above every allocated deposit"
    );
    debug_assert!(
        state.systems.geological_knowledge.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): geological observation ID cursor must remain above every allocated observation"
    );
    debug_assert!(
        state.systems.inventory.has_valid_id_cursors(),
        "Runtime Invariant 8 (No Lost Runtime State): inventory ID cursors must remain above every allocated stockpile and lot"
    );
    debug_assert!(
        state.systems.production.has_valid_id_cursor(),
        "Runtime Invariant 8 (No Lost Runtime State): production job ID cursor must remain above every allocated job"
    );
    debug_assert!(
        state
            .systems
            .production
            .earliest_due_tick()
            .is_none_or(|due| due > state.tick()),
        "Runtime Invariant 6 (Lifecycle Validity): no active production job may remain due"
    );
    debug_assert!(
        state
            .systems
            .mining
            .earliest_due_tick()
            .is_none_or(|due| due > state.tick()),
        "Runtime Invariant 6 (Lifecycle Validity): no working mining job may remain due"
    );
    debug_assert!(
        state
            .systems
            .player_work
            .has_valid_inline_schedule(state.tick()),
        "Runtime Invariant 6 (Lifecycle Validity): active inline player work must have a current unfinished schedule"
    );
    debug_assert!(
        state
            .systems
            .player_work
            .has_valid_control_schedule(state.control_tick()),
        "Runtime Invariant 6 (Lifecycle Validity): active control-rate player work must have a current unfinished schedule"
    );
    debug_assert!(
        state.survival().player().is_none_or(|player| {
            validate_player_reserves(registries.survival().physiology(), player).is_ok()
        }),
        "Runtime Invariant 6 (Lifecycle Validity): player survival quantities must remain within authored bounds"
    );
}
