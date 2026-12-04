//! Scout contact, visibility, and terrain obstruction contracts.

use super::*;

/// Move incidental opening opportunities into explicit test custody before
/// forcing a terrain obstruction that must not strand unrelated parcels.
fn collect_fixture_opportunities_at(
    registries: &crate::Registries,
    state: &mut AppState,
    position: VoxelCoord,
) {
    let matter = calculate_matter_accounting(state).unwrap().total();
    let parcels: Vec<_> = state
        .surface()
        .available_resources_at(Some(position))
        .filter(|resource| resource.kind() == SurfaceResourceKind::Opportunity)
        .map(|resource| {
            assert!(!resource.rooted_biomass_occupies_site());
            (
                resource.id(),
                resource.remaining_mass(),
                resource.commodity(),
                resource.temperature(),
                resource.composition().clone(),
            )
        })
        .collect();
    for (id, mass, commodity, temperature, composition) in parcels {
        let storage = crate::inventory::add_solid_stockpile_for_test(state, mass).unwrap();
        crate::inventory::deposit_composed_lot_for_test(
            registries,
            state,
            storage,
            commodity,
            mass,
            temperature,
            composition,
        )
        .unwrap();
        let tick = state.tick();
        let revision = state.surface().revision() + 1;
        state
            .surface_state_mut()
            .apply_gathering(id, mass, tick, revision);
    }
    assert_eq!(calculate_matter_accounting(state).unwrap().total(), matter);
}

/// The unsupported cargo fixture bypasses normal terrain removal admission.
/// Only the repaired, physically valid branch may resume from a trusted save.
fn repair_parcel_footing_and_load_replay(
    registries: &crate::Registries,
    state: &mut AppState,
    floor: VoxelCoord,
    substrate: crate::world::BlockStateId,
) -> AppState {
    let expected = crate::core::state::validate_loaded_state(registries, state).unwrap_err();
    assert!(matches!(
        expected,
        crate::core::state::StateValidationError::Surface(
            crate::surface::SurfaceResourceValidationError::RequiresFixedFloor { voxel, .. }
        ) if voxel == VoxelCoord::new(floor.x(), floor.y() + 1, floor.z())
    ));
    let invalid = serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&invalid)
            .unwrap()
            .into_state(registries),
        Err(crate::persistence::LoadError::InvalidState(expected))
    );
    crate::world::set_generated_block_for_test(registries.world(), state, floor, substrate);
    assert_eq!(
        crate::core::state::validate_loaded_state(registries, state),
        Ok(())
    );
    let saved = serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(registries)
        .unwrap();
    assert_eq!(&replay, state);
    replay
}

#[test]
fn undermined_generated_den_preserves_fresh_ration_until_scout_has_footing() {
    use crate::content::{BLOCK_STATE_STONE, FORM_FOOD, MATERIAL_BERRIES};
    use crate::core::quantity::Temperature;
    use crate::core::state::validate_loaded_state;
    use crate::material::{CommodityKey, MaterialComposition};
    use crate::surface::{
        SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources,
    };
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    let [den, junction, _] = colony(&state).route;
    let den_floor = VoxelCoord::new(den.x(), den.y() - 1, den.z());
    let junction_floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), den)
    );
    // Keep the scout home until the first scheduled meal by blocking its
    // departure at the junction, without changing the den's own footing.
    collect_fixture_opportunities_at(&registries, &mut state, junction);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BlockStateId::AIR,
    );
    advance_to_tick(&registries, &mut state, 579);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).next_meal_at.value(), 580);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BLOCK_STATE_STONE,
    );
    let ration = Mass::from_milligrams(20_000);
    let food = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        den,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        ration,
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    let creation = validate_create_surface_resources(&registries, &state, [food]).unwrap();
    let parcel = creation.first_resource_id();
    creation.commit(&mut state).unwrap();
    let total = calculate_matter_accounting(&state).unwrap().total();

    let mut supported = state.clone();
    advance_to_tick(&registries, &mut supported, 580);
    assert_eq!(
        supported.surface().get(parcel).unwrap().remaining_mass(),
        Mass::ZERO,
        "standing scout can consume its actual scheduled 20 g ration"
    );
    assert!(!colony(&supported).hungry);
    assert_eq!(
        calculate_matter_accounting(&supported).unwrap().total(),
        total
    );

    let original_floor = state.world().block_at(den_floor).unwrap();
    set_generated_block_for_test(registries.world(), &mut state, den_floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), den)
    );
    let unsupported_total = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 580);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(
        state.surface().get(parcel).unwrap().remaining_mass(),
        ration,
        "no food may disappear into the den consumption ledger from an unsupported worksite"
    );
    assert!(colony(&state).hungry);
    assert_eq!(colony(&state).next_meal_at.value(), 980);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        unsupported_total
    );
    let mut replay =
        repair_parcel_footing_and_load_replay(&registries, &mut state, den_floor, original_floor);
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, 585);
        assert_eq!(
            actor.surface().get(parcel).unwrap().remaining_mass(),
            Mass::ZERO
        );
        assert!(!colony(actor).hungry);
    }
    assert_eq!(state, replay);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn undermined_generated_scout_cannot_consume_local_water_until_footing_returns() {
    use crate::content::FLUID_WATER;
    use crate::core::quantity::{Temperature, Volume};
    use crate::core::state::validate_loaded_state;
    use crate::fluid::{
        GeneratedFluidStoreSpec, calculate_fluid_volume_accounting, validate_generate_fluid_store,
    };
    use crate::kobolds::SCOUT_DRINK_VOLUME;
    use crate::logistics::validate_place_fluid_store;
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    advance_to_tick(&registries, &mut state, 975);
    let current = colony(&state).scout_position();
    assert_eq!(colony(&state).next_drink_at.value(), 980);
    assert_eq!(colony(&state).next_step_at.value(), 980);
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), current)
    );
    let water = validate_generate_fluid_store(
        &registries,
        &state,
        GeneratedFluidStoreSpec::new(
            SCOUT_DRINK_VOLUME,
            FLUID_WATER,
            SCOUT_DRINK_VOLUME,
            Temperature::from_millikelvin(293_150),
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    validate_place_fluid_store(&state, water, current)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let fluid_before = calculate_fluid_volume_accounting(&state).unwrap();
    let mut grounded = state.clone();
    advance_to_tick(&registries, &mut grounded, 980);
    assert_eq!(
        grounded.fluid().get_store(water).unwrap().stored_volume(),
        Volume::ZERO,
        "a supported resident drinks its due 60 mL from the actual local vessel"
    );
    let floor = VoxelCoord::new(current.x(), current.y() - 1, current.z());
    let original_floor = state.world().block_at(floor).unwrap();
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), current)
    );
    let stranded_matter = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 980);
    assert_eq!(colony(&state).scout_position(), current);
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        SCOUT_DRINK_VOLUME,
        "the unsupported scout cannot withdraw real water while suspended over an empty floor"
    );
    assert_eq!(colony(&state).next_drink_at.value(), 980);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        stranded_matter
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        fluid_before
    );
    let mut replay =
        repair_parcel_footing_and_load_replay(&registries, &mut state, floor, original_floor);
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, 985);
        assert_eq!(
            actor.fluid().get_store(water).unwrap().stored_volume(),
            Volume::ZERO,
            "repairing the scout's floor permits the previously due physical water visit"
        );
    }
    assert_eq!(state, replay);
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        fluid_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn undermined_generated_junction_cannot_fit_a_pry_tool_until_footing_returns() {
    use crate::content::{FORM_HANDLE, FORM_INGOT, MATERIAL_COPPER, MATERIAL_WOOD};
    use crate::core::quantity::Temperature;
    use crate::core::state::validate_loaded_state;
    use crate::material::{CommodityKey, MaterialComposition};
    use crate::surface::{
        SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources,
    };
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    advance_to_tick(&registries, &mut state, 180);
    assert_eq!(colony(&state).scout_step, 1);
    let junction = colony(&state).route[1];
    let floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), junction)
    );
    let parts =
        [(MATERIAL_WOOD, FORM_HANDLE), (MATERIAL_COPPER, FORM_INGOT)].map(|(material, form)| {
            SurfaceResourceSpec::new(
                SurfaceResourceKind::Drop,
                junction,
                CommodityKey::new(material, form),
                Mass::from_milligrams(50_000),
                Temperature::from_millikelvin(293_150),
                MaterialComposition::pure(material),
            )
            .unwrap()
        });
    validate_create_surface_resources(&registries, &state, parts)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let mut supported = state.clone();
    advance_to_tick(&registries, &mut supported, 185);
    assert!(
        colony(&supported).pry_fitting.is_some(),
        "an actual grounded junction work visit starts the tool fitting"
    );

    let original_floor = state.world().block_at(floor).unwrap();
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), junction)
    );
    let matter_stranded = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 185);
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(
        colony(&state).pry_fitting,
        None,
        "a scout stranded without floor cannot perform a new physical fitting work slot"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_stranded
    );
    let mut replay =
        repair_parcel_footing_and_load_replay(&registries, &mut state, floor, original_floor);
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, 190);
        assert!(colony(actor).pry_fitting.is_some());
        assert!(
            crate::kobolds::scrap_tools::current_junction_scrap_lever(actor, colony(actor))
                .is_none(),
            "an unfinished metal fitting is not a functional tool"
        );
        advance_to_tick(&registries, actor, 195);
        assert!(
            crate::kobolds::scrap_tools::current_junction_scrap_lever(actor, colony(actor))
                .is_some(),
            "two grounded fitting visits finish the original metal tool"
        );
    }
    assert_eq!(replay, state);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn undermined_populated_worksite_is_invalid_and_repair_preserves_raid_continuation() {
    use crate::content::{
        BLOCK_STATE_STONE, ENERGY_ELECTRICAL_BUFFER, FORM_REINFORCEMENT, MATERIAL_COPPER,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
    };
    use crate::core::quantity::{Energy, Temperature};
    use crate::core::state::validate_loaded_state;
    use crate::energy::add_energy_store_with_initial_for_fixture;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{place_energy_store_for_fixture, validate_allocate_ground_stockpile};
    use crate::material::CommodityKey;
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    let [den, junction, _] = colony(&state).route;
    let source = validate_allocate_ground_stockpile(
        &state,
        junction,
        registries
            .storage()
            .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap()
            .maximum_stockpile_capacity(),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let commodity = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);
    let total = Mass::from_milligrams(600_000);
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        total,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let machine = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, machine, junction);
    advance_to_tick(&registries, &mut state, 195);
    assert_eq!(colony(&state).scout_position(), den);
    assert!(colony(&state).mobilized_at.is_some());
    // A provisioned watchman or a raid detour can delay this return trip.
    // Set the test boundary at the scout's actual unladen junction arrival.
    let arrived_at = (200..=300)
        .step_by(5)
        .find(|&tick| {
            advance_to_tick(&registries, &mut state, tick);
            let resident = colony(&state);
            resident.scout_position() == junction
                && !resident.returning
                && resident.scavenged_drop.is_none()
        })
        .expect("an informed scout eventually returns to the clear work junction");
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(commodity),
        total
    );
    let raid_tick = arrived_at + 5;
    collect_fixture_opportunities_at(&registries, &mut state, junction);
    let mut grounded = state.clone();
    advance_to_tick(&registries, &mut grounded, raid_tick);
    assert!(
        grounded
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(commodity)
            < total,
        "a mobilized scout at a grounded exposed worksite can extract real inventory"
    );

    let floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), junction)
    );
    let matter_stranded = calculate_matter_accounting(&state).unwrap().total();
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(commodity),
        total,
        "removing the floor in the fixture must not change inventory"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_stranded
    );
    assert_eq!(
        validate_loaded_state(&registries, &state),
        Err(crate::core::state::StateValidationError::Logistics(
            crate::logistics::LogisticsValidationError::GroundMatterRequiresFixedFloor {
                stockpile: source,
                voxel: junction
            }
        ))
    );
    let invalid = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&invalid)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    set_generated_block_for_test(registries.world(), &mut state, floor, BLOCK_STATE_STONE);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, raid_tick);
        assert!(
            actor
                .inventory()
                .get_stockpile(source)
                .unwrap()
                .get_mass(commodity)
                < total,
            "restoring physical footing resumes real stockpile theft"
        );
    }
    assert_eq!(state, replay);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn opening_scout_cannot_walk_from_an_excavated_unsupported_floor() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::core::state::validate_loaded_state;
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    advance_to_tick(&registries, &mut state, 180);
    assert_eq!(colony(&state).scout_step, 1);
    let junction = colony(&state).route[1];
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), junction),
        "generated scout patrol begins with a supported junction"
    );
    collect_fixture_opportunities_at(&registries, &mut state, junction);
    let mut supported = state.clone();
    advance_to_tick(&registries, &mut supported, 185);
    assert_ne!(
        colony(&supported).scout_position(),
        junction,
        "an ordinary supported scout should leave the junction on schedule"
    );

    let floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), junction)
    );
    advance_to_tick(&registries, &mut state, 185);
    assert_eq!(
        colony(&state).scout_position(),
        junction,
        "an unsupported resident cannot take a normal grounded patrol step"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);

    // Restoring real support lets the same persisted resident resume, rather
    // than teleporting it to its den or deleting its cargo and history.
    set_generated_block_for_test(registries.world(), &mut state, floor, BLOCK_STATE_STONE);
    advance_to_tick(&registries, &mut state, 190);
    assert_ne!(colony(&state).scout_position(), junction);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn embodied_structural_floor_restores_grounded_scout_movement_but_blueprints_do_not() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS, FORM_BOARD,
        MATERIAL_WOOD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::core::state::validate_loaded_state;
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
        validate_activate_structural_element,
    };
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    advance_to_tick(&registries, &mut state, 180);
    assert_eq!(colony(&state).scout_step, 1);
    let [_, junction, tip] = colony(&state).route;
    let mut members = Vec::new();
    for standing in [junction, tip] {
        let floor = VoxelCoord::new(standing.x(), standing.y() - 1, standing.z());
        set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
        assert!(
            !state
                .world()
                .has_standing_clearance(registries.world(), standing)
        );
        let geometry = StructuralElementGeometry::new(
            VoxelBounds::new(
                floor,
                VoxelCoord::new(floor.x() + 1, floor.y() + 1, floor.z() + 1),
            )
            .unwrap(),
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap();
        let member = add_structural_element(
            &registries,
            &mut state,
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            geometry,
            true,
        )
        .unwrap();
        members.push(member);
    }
    assert!(!crate::kobolds::patrol::opening_resident_can_depart(
        &registries,
        &state,
        junction,
    ));
    assert!(!crate::kobolds::patrol::scout_can_enter(
        &registries,
        &state,
        tip,
        None,
    ));

    for member in members {
        materialize_structural_element_for_test(&registries, &mut state, member, FORM_BOARD);
        let _ = validate_activate_structural_element(&registries, &state, member)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    assert!(crate::kobolds::patrol::opening_resident_can_depart(
        &registries,
        &state,
        junction,
    ));
    assert!(crate::kobolds::patrol::scout_can_enter(
        &registries,
        &state,
        tip,
        None,
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, 185);
        assert_ne!(colony(actor).scout_position(), junction);
        assert_eq!(validate_loaded_state(&registries, actor), Ok(()));
        assert_eq!(calculate_matter_accounting(actor).unwrap().total(), matter);
    }
    assert_eq!(state, replay);
}

#[test]
fn scout_cannot_acquire_a_floor_reserved_for_structural_dismantling() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS, BLOCK_STATE_STONE,
        FORM_BOARD, MATERIAL_WOOD, STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::core::state::validate_loaded_state;
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
        validate_activate_structural_element, validate_start_player_structural_dismantling,
    };
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    let [den, junction, tip] = colony(&state).route;
    advance_to_tick(&registries, &mut state, 179);
    // Isolate the scout's prospective footing claim without advancing patrol time.
    collect_fixture_opportunities_at(&registries, &mut state, junction);
    let floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    let member = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(
                floor,
                VoxelCoord::new(floor.x() + 1, floor.y() + 1, floor.z() + 1),
            )
            .unwrap(),
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap(),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(&registries, &mut state, member, FORM_BOARD);
    let _ = validate_activate_structural_element(&registries, &state, member)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    // Work from the level beside the panel, one metre below the patrol.
    // Both branches have the same player and collision truth; fear of a
    // same-level player cannot explain a difference in the scout's step.
    let player_at = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .map(|(dx, dz)| VoxelCoord::new(floor.x() + dx, floor.y(), floor.z() + dz))
        .find(|position| {
            let upper = VoxelCoord::new(position.x(), junction.y(), position.z());
            upper != den
                && upper != tip
                && state.world().has_generated_terrain_at(*position)
                && [*position, upper].into_iter().all(|voxel| {
                    state.world().tree_trunk_at(voxel).is_none()
                        && !state.logistics().has_stationary_occupant_at(voxel)
                        && state
                            .surface()
                            .available_resources_at(Some(voxel))
                            .next()
                            .is_none()
                        && !state.surface().rooted_biomass_occupies_voxel(voxel)
                })
        })
        .expect("adjacent unoccupied work column");
    for (dy, block) in [
        (-1, BLOCK_STATE_STONE),
        (0, BlockStateId::AIR),
        (1, BlockStateId::AIR),
    ] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(player_at.x(), player_at.y() + dy, player_at.z()),
            block,
        );
    }
    validate_admit_player(&registries, &state, player_at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let mut open = state.clone();
    let work = validate_start_player_structural_dismantling(
        &registries,
        &state,
        member,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert!(work.completes_at().value() > 180);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    advance_to_tick(&registries, &mut open, 180);
    assert_eq!(colony(&open).scout_position(), junction);
    assert_eq!(
        advance_tick(&registries, &mut state).unwrap(),
        advance_tick(&registries, &mut replay).unwrap(),
    );
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(state, replay);
    assert!(state.structures().get_element(member).is_some());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn unsupported_scout_retains_exact_stolen_cargo_until_its_real_return_edge_is_restored() {
    use crate::core::state::validate_loaded_state;
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    let [den, junction, tip] = colony(&state).route;
    let parcel = place_loose_stone_drop(&registries, &mut state, tip);
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(colony(&state).scavenged_drop, Some(parcel));
    assert_eq!(state.surface().get(parcel).unwrap().position(), junction);

    let floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    let original_floor = state.world().block_at(floor).unwrap();
    set_generated_block_for_test(registries.world(), &mut state, floor, BlockStateId::AIR);
    // The test-only terrain mutation intentionally removes the stone's represented
    // mass. Compare the same physical world while the floor stays excavated.
    let matter_without_floor = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 195);
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(colony(&state).scavenged_drop, Some(parcel));
    assert_eq!(state.surface().get(parcel).unwrap().position(), junction);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_without_floor
    );
    let mut replay =
        repair_parcel_footing_and_load_replay(&registries, &mut state, floor, original_floor);
    advance_to_tick(&registries, &mut state, 200);
    advance_to_tick(&registries, &mut replay, 200);
    assert_eq!(replay, state);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).scavenged_drop, None);
    assert_eq!(state.surface().get(parcel).unwrap().position(), den);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn undermined_generated_den_cannot_discard_food_across_an_unwalkable_exit() {
    use crate::content::{BLOCK_STATE_STONE, FORM_FOOD, MATERIAL_BERRIES};
    use crate::core::quantity::Temperature;
    use crate::core::state::validate_loaded_state;
    use crate::material::{CommodityKey, MaterialComposition};
    use crate::surface::{
        SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources,
    };
    use crate::world::{BlockStateId, set_generated_block_for_test};

    let (registries, mut state, _) = generated_terrain_scout_opening();
    let [den, junction, _] = colony(&state).route;
    let den_floor = VoxelCoord::new(den.x(), den.y() - 1, den.z());
    let junction_floor = VoxelCoord::new(junction.x(), junction.y() - 1, junction.z());
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), den)
    );
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), junction)
    );
    // Cold, inedible berries are finite den custody. Den care will physically
    // discard them toward the junction on the first missed meal deadline.
    let food = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        den,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(30_000),
        Temperature::from_millikelvin(270_000),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    let plan = validate_create_surface_resources(&registries, &state, [food]).unwrap();
    let parcel = plan.first_resource_id();
    plan.commit(&mut state).unwrap();

    // Keep the scout at home until care is due, then uncover its walking exit
    // while undermining only the den. The destination is entirely passable.
    collect_fixture_opportunities_at(&registries, &mut state, junction);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BlockStateId::AIR,
    );
    assert_eq!(colony(&state).next_meal_at.value(), 580);
    advance_to_tick(&registries, &mut state, 579);
    assert_eq!(colony(&state).scout_position(), den);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BLOCK_STATE_STONE,
    );
    let mut supported = state.clone();
    advance_to_tick(&registries, &mut supported, 580);
    assert_eq!(
        supported.surface().get(parcel).unwrap().position(),
        junction,
        "ordinary den care should discard the real inedible parcel over its clear exit"
    );

    let original_floor = state.world().block_at(den_floor).unwrap();
    set_generated_block_for_test(registries.world(), &mut state, den_floor, BlockStateId::AIR);
    assert!(
        !state
            .world()
            .has_standing_clearance(registries.world(), den)
    );
    let stranded_mass = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 580);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(
        state.surface().get(parcel).unwrap().position(),
        den,
        "unsupported scout must not discard matter through an exit it cannot walk"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        stranded_mass
    );
    let mut replay =
        repair_parcel_footing_and_load_replay(&registries, &mut state, den_floor, original_floor);
    for actor in [&mut state, &mut replay] {
        advance_to_tick(&registries, actor, 585);
    }
    assert_eq!(replay, state);
    assert_eq!(
        state.surface().get(parcel).unwrap().position(),
        junction,
        "restoring the den floor must permit the same physical food discard"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

/// Physical sight is not player-visible identity without local illumination.
/// Scout perception and custody stay unchanged when the player cannot see.
#[test]
fn generated_night_conceals_residents_until_finite_light_restores_sight() {
    use crate::content::{
        BLOCK_STATE_STONE, CAMPFIRE_FUEL_MASS, ENERGY_STONE_RING_CAMPFIRE, FORM_LOG, FORM_LUMP,
        MATERIAL_STONE, MATERIAL_WOOD,
    };
    use crate::core::state::apply_clock_advance;
    use crate::core::time::SimulationTick;
    use crate::energy::{
        assess_local_illumination, validate_assemble_energy_store, validate_combust_fuel,
    };
    use crate::inventory::deposit_bulk_for_test;
    use crate::material::CommodityKey;
    use crate::world::{
        BlockStateId, ChunkCoord, assess_generated_skylight, validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x534B_594C_4947_4854);
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    // The same unobstructed surface cell used by the sky contract. The
    // authored route fixture cannot supply generated-world light semantics.
    let floor = (-20..=8)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(2, y, 2))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let den = VoxelCoord::new(2, floor + 1, 2);
    assert_eq!(state.world().block_at(den), Some(BlockStateId::AIR));
    state.kobold_state_mut().apply_opening_colony([
        den,
        VoxelCoord::new(3, den.y(), 2),
        VoxelCoord::new(4, den.y(), 2),
    ]);
    let carried = validate_admit_player(&registries, &state, den)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let observed = |state: &AppState| {
        available_nearby_kobold_scouts(&registries, state)
            .map(|resident| resident.role())
            .collect::<Vec<_>>()
    };
    assert_eq!(assess_generated_skylight(&registries, &state, den), 9);
    assert!(observed(&state).contains(&crate::kobolds::KoboldRole::Scout));
    assert!(observed(&state).contains(&crate::kobolds::KoboldRole::Watchman));
    let unchanged_colony = state.kobold_state().clone();
    let day_ticks = registries.core().calendar().ticks_per_day();
    apply_clock_advance(&mut state, SimulationTick::new(3 * day_ticks / 4));
    assert_eq!(assess_generated_skylight(&registries, &state, den), 0);
    assert_eq!(
        assess_local_illumination(&registries, &state, den).level(),
        0
    );
    assert!(
        observed(&state).is_empty(),
        "unlit residents must not be visible"
    );
    assert_eq!(state.kobold_state(), &unchanged_colony);

    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_000_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            CAMPFIRE_FUEL_MASS,
        ),
    ] {
        deposit_bulk_for_test(&registries, &mut state, carried, commodity, mass).unwrap();
    }
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    validate_combust_fuel(&registries, &state, fire, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(assess_local_illumination(&registries, &state, den).level() > 0);
    assert!(observed(&state).contains(&crate::kobolds::KoboldRole::Scout));
    assert!(observed(&state).contains(&crate::kobolds::KoboldRole::Watchman));
    assert_eq!(state.kobold_state(), &unchanged_colony);
}

#[test]
fn logistics_only_actor_can_inspect_local_custody_but_not_living_residents() {
    use crate::logistics::validate_initialize_player_logistics;

    let registries = build_registries();
    let mut state = AppState::new();
    let den = VoxelCoord::new(0, 0, 0);
    let junction = VoxelCoord::new(1, 0, 0);
    let tip = VoxelCoord::new(2, 0, 0);
    crate::logistics::add_traversable_edge_for_test(&mut state, den, junction);
    crate::logistics::add_traversable_edge_for_test(&mut state, junction, tip);
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    validate_initialize_player_logistics(&state, den, Mass::from_milligrams(25_000_000))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(state.player_observation_position(), Some(den));
    assert_eq!(state.available_adjacent_traversal_destinations().count(), 1);
    assert!(
        available_nearby_kobold_scouts(&registries, &state)
            .next()
            .is_none(),
        "logistics-only fixture cannot fabricate an alive observer of resident entities"
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn death_closes_kobold_sight_sound_and_step_reports_until_respawn() {
    use crate::core::state::validate_loaded_state;
    use crate::kobolds::{
        available_nearby_kobold_footfalls, available_nearby_kobold_junk_relay,
        available_nearby_kobold_junk_rig, available_nearby_kobold_pry_work,
        available_nearby_kobold_scrap_lever, available_nearby_kobold_tracks,
    };
    use crate::player::validate_respawn_player;
    use crate::survival::{Vitality, player_record_with_thermal_comfort};

    let (registries, mut state, _) = generated_opening();
    let den = colony(&state).route[0];
    advance_to_tick(&registries, &mut state, 185);
    validate_admit_player(&registries, &state, den)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(
        available_nearby_kobold_scouts(&registries, &state)
            .next()
            .is_some(),
        "a living observer must see the actual nearby resident"
    );
    assert!(
        available_nearby_kobold_tracks(&registries, &state)
            .next()
            .is_some(),
        "the same observer must see the real recent trail"
    );

    let before = state.survival().player().copied().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            before.metabolic_energy(),
            before.hydration(),
            Vitality::ZERO,
            before.nutrition(),
            before.vitality_recovery_remainder(),
            before.thermal_comfort_ppm(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let assert_no_observation = |state: &AppState| {
        assert_eq!(
            available_nearby_kobold_scouts(&registries, state).count(),
            0
        );
        assert_eq!(
            available_nearby_kobold_tracks(&registries, state).count(),
            0
        );
        assert!(available_nearby_kobold_footfalls(&registries, state).is_empty());
        assert!(available_nearby_kobold_junk_rig(&registries, state).is_none());
        assert!(available_nearby_kobold_junk_relay(&registries, state).is_none());
        assert!(available_nearby_kobold_pry_work(&registries, state).is_none());
        assert!(available_nearby_kobold_scrap_lever(&registries, state).is_none());
    };
    assert_no_observation(&state);

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_no_observation(&replay);
    for _ in 0..5 {
        let tick = advance_tick(&registries, &mut state).unwrap();
        assert!(
            tick.kobold_scout().is_none(),
            "a dead observer must not receive the scout's subsequent step report"
        );
        assert_eq!(tick, advance_tick(&registries, &mut replay).unwrap());
    }
    assert_eq!(state, replay);
    assert_no_observation(&state);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let _ = validate_respawn_player(&registries, &state)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(
        available_nearby_kobold_scouts(&registries, &state)
            .next()
            .is_some(),
        "resumed living observation must use the new player's physical position"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn grounded_player_fast_forward_matches_neutral_controls_across_scout_steps_and_load() {
    let (registries, mut fast, spawn) = generated_opening();
    advance_to_tick(&registries, &mut fast, 179);
    validate_admit_player(&registries, &fast, spawn)
        .unwrap()
        .commit(&mut fast)
        .unwrap();
    let mut direct = fast.clone();
    let conserved = calculate_matter_accounting(&fast).unwrap().total();

    for step in 0..21 {
        let fast_result = advance_tick(&registries, &mut fast).unwrap();
        let direct_result = loop {
            let control = advance_control_tick(&registries, &mut direct).unwrap();
            assert_eq!(
                control.surface_drop_pickup(),
                None,
                "safe neutral skip unexpectedly hid an automatic pickup"
            );
            if let Some(simulation) = control.simulation() {
                break simulation.clone();
            }
        };
        assert_eq!(
            fast_result, direct_result,
            "slow outcome diverged at step {step}"
        );
        assert_eq!(fast, direct, "runtime diverged at step {step}");
        if step == 9 {
            let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &fast)).unwrap();
            fast = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
                .unwrap()
                .into_state(&registries)
                .unwrap();
            assert_eq!(fast, direct);
        }
    }
    assert_eq!(
        calculate_matter_accounting(&fast).unwrap().total(),
        conserved
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &fast),
        Ok(())
    );

    // A newly available exact-local parcel changes the control contract:
    // fast-forward must now reject without modifying any owner, since a
    // neutral control step will collect it before the next slow boundary.
    let resource = place_loose_stone_drop(&registries, &mut fast, spawn);
    assert_eq!(
        resource,
        place_loose_stone_drop(&registries, &mut direct, spawn)
    );
    let matter_with_drop = calculate_matter_accounting(&fast).unwrap().total();
    let before_rejected_skip = fast.clone();
    assert!(matches!(
        advance_tick(&registries, &mut fast),
        Err(crate::simulation::TickError::ControlSteppingRequired { .. })
    ));
    assert_eq!(fast, before_rejected_skip);
    let control = advance_control_tick(&registries, &mut fast).unwrap();
    assert_eq!(
        control,
        advance_control_tick(&registries, &mut direct).unwrap()
    );
    assert_eq!(
        control
            .surface_drop_pickup()
            .map(|picked| picked.resource()),
        Some(resource)
    );
    assert_eq!(fast, direct);
    assert_eq!(
        calculate_matter_accounting(&fast).unwrap().total(),
        matter_with_drop
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &fast),
        Ok(())
    );

    // The pickup has left us one control tick past the previous slow boundary.
    // Fast-forward may skip only the remaining neutral controls, not a full 72
    // extra steps or a duplicate slow settlement.
    let next_slow = advance_tick(&registries, &mut fast).unwrap();
    let replayed_slow = loop {
        let outcome = advance_control_tick(&registries, &mut direct).unwrap();
        if let Some(slow) = outcome.simulation() {
            break slow.clone();
        }
    };
    assert_eq!(next_slow, replayed_slow);
    assert_eq!(fast, direct);
}

#[test]
fn approaching_a_loaded_scout_forces_it_to_abandon_recoverable_material() {
    let (registries, mut state, _) = generated_opening();
    let [den, junction, tip] = colony(&state).route;
    let drop = place_loose_stone_drop(&registries, &mut state, tip);
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scavenged_drop, Some(drop));
    assert_eq!(state.surface().get(drop).unwrap().position(), junction);

    validate_admit_player(&registries, &state, tip)
        .expect("player can intercept adjacent to the carrying scout")
        .commit(&mut state)
        .expect("interception admission failed");
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&encoded).unwrap();
    let mut replay = loaded
        .into_state(&registries)
        .expect("carrying scout saved");
    for _ in 0..5 {
        let a = advance_tick(&registries, &mut state).unwrap();
        let b = advance_tick(&registries, &mut replay).unwrap();
        assert_eq!(a.kobold_scout(), b.kobold_scout());
        if state.tick().value() == 195 {
            let event = a.kobold_scout().expect("retreat is locally observable");
            assert!(event.fled_player());
            assert_eq!(event.abandoned_drop(), Some(drop));
            assert_eq!(event.relocated_drop(), None);
        }
    }
    assert_eq!(state, replay);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).scavenged_drop, None);
    assert_eq!(state.surface().get(drop).unwrap().position(), junction);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn scout_event_at_dusk_does_not_use_the_previous_ticks_daylight() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::core::state::validate_loaded_state;
    use crate::logistics::add_traversable_edge_for_test;
    use crate::world::{
        BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let anchor = VoxelCoord::new(6, 0, 6);
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x4455_534B_5343_4F55),
        ChunkCoord::containing(anchor),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let floor_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(6, y, 6))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let standing_y = floor_y + 1;
    let den = VoxelCoord::new(6, standing_y, 6);
    let junction = VoxelCoord::new(7, standing_y, 6);
    let tip = VoxelCoord::new(8, standing_y, 6);
    let observer = VoxelCoord::new(7, standing_y, 8);
    for position in [den, junction, tip, observer] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(position.x(), standing_y - 1, position.z()),
            BLOCK_STATE_STONE,
        );
        for y in standing_y..=standing_y + 1 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(position.x(), y, position.z()),
                BlockStateId::AIR,
            );
        }
    }
    add_traversable_edge_for_test(&mut state, den, junction);
    add_traversable_edge_for_test(&mut state, junction, tip);
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    // A real lost floor keeps the scout at the den through the previous
    // phases. Advance every slow tick so its meal and patrol schedules remain
    // valid, then repair the route immediately before night falls.
    let junction_floor = VoxelCoord::new(junction.x(), standing_y - 1, junction.z());
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BlockStateId::AIR,
    );
    let dusk = registries.core().calendar().ticks_per_day() * 3 / 4;
    assert!(dusk.is_multiple_of(super::super::SCOUT_STEP_TICKS));
    advance_to_tick(&registries, &mut state, dusk - 1);
    assert_eq!(colony(&state).scout_position(), den);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_floor,
        BLOCK_STATE_STONE,
    );
    validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert!(
        crate::world::player_can_see_from_eye(&registries, &state, observer, junction),
        "the preceding dusk phase still provides real sky light"
    );

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(outcome, advance_tick(&registries, &mut replay).unwrap());
    assert_eq!(state, replay);
    assert_eq!(state.tick(), SimulationTick::new(dusk));
    assert_eq!(colony(&state).scout_position(), junction);
    assert!(
        !crate::world::player_can_see_from_eye(&registries, &state, observer, junction),
        "the settled night phase has no daylight or artificial illumination"
    );
    assert_eq!(
        outcome.kobold_scout(),
        None,
        "the incoming night tick must not report a scout seen only in yesterday's daylight"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn visible_scout_return_does_not_expose_cargo_abandoned_outside_sight() {
    let (registries, mut state, _) = generated_opening();
    let [den, junction, tip] = colony(&state).route;
    let cargo = place_loose_stone_drop(&registries, &mut state, tip);
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scavenged_drop, Some(cargo));
    assert_eq!(state.surface().get(cargo).unwrap().position(), junction);

    // The den fills while the scout is carrying a parcel elsewhere. Returning
    // home releases the parcel at the junction rather than moving it into den.
    for _ in 0..2 {
        place_loose_stone_drop(&registries, &mut state, den);
    }
    assert_eq!(
        crate::kobolds::scavenging::den_cache_space(&state, den),
        Mass::ZERO
    );
    let observer = VoxelCoord::new(
        den.x() + 2 * (den.x() - junction.x()),
        den.y(),
        den.z() + 2 * (den.z() - junction.z()),
    );
    validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(crate::world::player_can_see_from_eye(
        &registries,
        &state,
        observer,
        den,
    ));
    assert!(!crate::world::player_can_see_from_eye(
        &registries,
        &state,
        observer,
        junction,
    ));
    advance_to_tick(&registries, &mut state, 194);
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(outcome, advance_tick(&registries, &mut replay).unwrap());
    let event = outcome
        .kobold_scout()
        .expect("returning scout is visible at the den");
    assert_eq!(event.position(), den);
    assert_eq!(
        event.abandoned_drop(),
        None,
        "the junction parcel is unseen"
    );
    assert_eq!(event.relocated_drop(), None);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).scavenged_drop, None);
    assert_eq!(state.surface().get(cargo).unwrap().position(), junction);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(state, replay);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn witnessed_abandoned_cargo_remains_reported_when_scout_retires_out_of_sight() {
    let (registries, mut state, _) = generated_opening();
    let [den, junction, tip] = colony(&state).route;
    let cargo = place_loose_stone_drop(&registries, &mut state, tip);
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scavenged_drop, Some(cargo));
    assert_eq!(state.surface().get(cargo).unwrap().position(), junction);

    // A full den forces an actual cargo release on the scout's return.
    for _ in 0..2 {
        place_loose_stone_drop(&registries, &mut state, den);
    }
    assert_eq!(
        crate::kobolds::scavenging::den_cache_space(&state, den),
        Mass::ZERO
    );
    let observer = VoxelCoord::new(
        junction.x() + 2 * (junction.x() - den.x()),
        junction.y(),
        junction.z() + 2 * (junction.z() - den.z()),
    );
    validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(crate::world::player_can_see_from_eye(
        &registries,
        &state,
        observer,
        junction,
    ));
    assert!(!crate::world::player_can_see_from_eye(
        &registries,
        &state,
        observer,
        den,
    ));
    advance_to_tick(&registries, &mut state, 194);

    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(outcome, advance_tick(&registries, &mut replay).unwrap());
    let event = outcome
        .kobold_scout()
        .expect("the abandoned parcel was released in the observer's sight");
    assert_eq!(event.position(), junction);
    assert_eq!(event.abandoned_drop(), Some(cargo));
    assert_eq!(event.relocated_drop(), None);
    assert!(!event.fled_player());
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).scavenged_drop, None);
    assert_eq!(state.surface().get(cargo).unwrap().position(), junction);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(state, replay);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn blocked_flight_releases_material_without_moving_or_multiplying_it() {
    let (registries, mut state, _) = generated_opening();
    let [den, junction, tip] = colony(&state).route;
    let drop = place_loose_stone_drop(&registries, &mut state, tip);
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scavenged_drop, Some(drop));
    validate_admit_player(&registries, &state, den)
        .expect("player can guard the only retreat cell")
        .commit(&mut state)
        .expect("guard must enter authoritative world");
    advance_to_tick(&registries, &mut state, 194);
    let event = advance_tick(&registries, &mut state)
        .expect("blocked retreat must still complete slow tick")
        .kobold_scout()
        .expect("abandoned cargo should be observable near the player");
    assert!(
        !event.fled_player(),
        "no false movement through the occupied den"
    );
    assert_eq!(event.abandoned_drop(), Some(drop));
    assert_eq!(event.relocated_drop(), None);
    assert_eq!(event.position(), junction);
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(colony(&state).scavenged_drop, None);
    assert_eq!(state.surface().get(drop).unwrap().position(), junction);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn tampered_scavenged_parcel_identity_is_rejected_on_load() {
    let (registries, mut state, _) = generated_opening();
    let tip = colony(&state).route[2];
    let drop = place_loose_stone_drop(&registries, &mut state, tip);
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scavenged_drop, Some(drop));
    let mut tampered = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    tampered["state"]["systems"]["kobolds"]["colony"]["scavenged_drop"] = serde_json::json!(999999);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(tampered).unwrap();
    assert!(decoded.into_state(&registries).is_err());
}

#[test]
fn opaque_terrain_conceals_a_close_scout_until_line_of_sight_is_cleared() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::world::{
        BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x5749_4C44_4552_4E53);
    let anchor = VoxelCoord::new(8, 0, 8);
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::containing(anchor),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(anchor.x(), y, anchor.z()))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .expect("generated stone floor exists");
    let spawn = VoxelCoord::new(anchor.x(), surface_y + 1, anchor.z());
    validate_generate_initial_wilderness(&registries, &state, seed, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let [den, junction, tip] = colony(&state).route;
    advance_to_tick(&registries, &mut state, 185);
    assert_eq!(colony(&state).scout_position(), tip);
    assert_eq!(state.world().block_at(junction), Some(BlockStateId::AIR));
    validate_admit_player(&registries, &state, den)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let visible = available_nearby_kobold_scouts(&registries, &state)
        .next()
        .expect("unobstructed scout is visible at two voxels");
    assert_eq!(visible.position(), tip);
    let conserved = calculate_matter_accounting(&state).unwrap().total();

    let junction_head = VoxelCoord::new(junction.x(), junction.y() + 1, junction.z());
    set_generated_block_for_test(registries.world(), &mut state, junction, BLOCK_STATE_STONE);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_head,
        BLOCK_STATE_STONE,
    );
    let hidden_scout = available_nearby_kobold_scouts(&registries, &state).collect::<Vec<_>>();
    assert!(
        hidden_scout
            .iter()
            .all(|resident| resident.role() != crate::kobolds::KoboldRole::Scout),
        "a full two-high stone wall must conceal the scout across the junction"
    );
    assert!(
        hidden_scout.iter().any(|resident| {
            resident.role() == crate::kobolds::KoboldRole::Watchman && resident.position() == den
        }),
        "the original den resident remains physically visible beside the player"
    );

    set_generated_block_for_test(registries.world(), &mut state, junction, BlockStateId::AIR);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        junction_head,
        BlockStateId::AIR,
    );
    assert_eq!(
        available_nearby_kobold_scouts(&registries, &state)
            .next()
            .unwrap()
            .position(),
        tip
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );

    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scout_position(), junction);
    assert!(
        available_nearby_kobold_scouts(&registries, &state)
            .next()
            .is_some()
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn opaque_wall_hides_a_moving_scout_event_without_blocking_its_actual_route() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::world::{
        BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, set_generated_block_for_test,
        validate_generate_chunk,
    };
    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x5749_4C44_4552_4E53);
    let anchor = VoxelCoord::new(8, 0, 8);
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::containing(anchor),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(anchor.x(), y, anchor.z()))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let spawn = VoxelCoord::new(anchor.x(), surface_y + 1, anchor.z());
    validate_generate_initial_wilderness(&registries, &state, seed, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let [den, junction, tip] = colony(&state).route;
    let (mid, observer) = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .find_map(|(dx, dz)| {
            let mid = VoxelCoord::new(junction.x() + dx, junction.y(), junction.z() + dz);
            let observer = VoxelCoord::new(mid.x() + dx, mid.y(), mid.z() + dz);
            (mid != den
                && mid != tip
                && state.world().block_at(mid) == Some(BlockStateId::AIR)
                && state.world().block_at(observer) == Some(BlockStateId::AIR))
            .then_some((mid, observer))
        })
        .expect("opening terrain includes one clear off-route two-voxel sightline");
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    crate::logistics::relocate_player_for_test(&mut state, observer);
    advance_to_tick(&registries, &mut state, 179);
    let cargo = place_loose_stone_drop(&registries, &mut state, junction);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let mut waist_screen = state.clone();
    let mut concealed = state.clone();
    let mid_head = VoxelCoord::new(mid.x(), mid.y() + 1, mid.z());
    set_generated_block_for_test(
        registries.world(),
        &mut waist_screen,
        mid,
        BLOCK_STATE_STONE,
    );
    set_generated_block_for_test(registries.world(), &mut concealed, mid, BLOCK_STATE_STONE);
    set_generated_block_for_test(
        registries.world(),
        &mut concealed,
        mid_head,
        BLOCK_STATE_STONE,
    );
    let waist_matter = calculate_matter_accounting(&waist_screen).unwrap().total();
    let concealed_matter = calculate_matter_accounting(&concealed).unwrap().total();
    let clear_event = advance_tick(&registries, &mut state).unwrap();
    let clear = clear_event.kobold_scout().unwrap();
    assert_eq!(clear.position(), junction);
    assert!(clear.discovered_player_drop());
    let waist_event = advance_tick(&registries, &mut waist_screen).unwrap();
    let waist = waist_event
        .kobold_scout()
        .expect("a visible head witnesses the patrol");
    assert_eq!(waist.position(), junction);
    assert!(
        !waist.discovered_player_drop(),
        "seeing the head must not reveal a loose parcel hidden at its feet"
    );
    assert_eq!(waist.relocated_drop(), None);
    assert_eq!(
        state.surface().get(cargo),
        waist_screen.surface().get(cargo)
    );
    assert_eq!(
        calculate_matter_accounting(&waist_screen).unwrap().total(),
        waist_matter
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    let concealed_event = advance_tick(&registries, &mut concealed).unwrap();
    assert_eq!(
        calculate_matter_accounting(&concealed).unwrap().total(),
        concealed_matter
    );
    assert!(
        concealed_event.kobold_scout().is_none(),
        "the same moving scout must not leak through a nearby opaque wall"
    );
    assert_eq!(
        colony(&state).scout_position(),
        colony(&concealed).scout_position(),
        "sight occlusion must not stop or teleport the actual scout"
    );
    assert!(
        available_nearby_kobold_scouts(&registries, &concealed)
            .next()
            .is_none()
    );
    set_generated_block_for_test(registries.world(), &mut concealed, mid, BlockStateId::AIR);
    set_generated_block_for_test(
        registries.world(),
        &mut concealed,
        mid_head,
        BlockStateId::AIR,
    );
    assert_eq!(
        available_nearby_kobold_scouts(&registries, &concealed)
            .next()
            .unwrap()
            .position(),
        junction
    );
}

#[test]
fn a_diagonal_scout_sighting_does_not_peek_through_an_opaque_corner() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::world::{
        BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x5749_4C44_4552_4E53);
    let anchor = VoxelCoord::new(8, 0, 8);
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::containing(anchor),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(anchor.x(), y, anchor.z()))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let spawn = VoxelCoord::new(anchor.x(), surface_y + 1, anchor.z());
    validate_generate_initial_wilderness(&registries, &state, seed, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let scout = colony(&state).route[1];
    let diagonal = VoxelCoord::new(scout.x() + 1, scout.y(), scout.z() + 1);
    let x_leg = VoxelCoord::new(diagonal.x(), scout.y(), scout.z());
    let z_leg = VoxelCoord::new(scout.x(), scout.y(), diagonal.z());
    for voxel in [scout, diagonal, x_leg, z_leg] {
        assert_eq!(state.world().block_at(voxel), Some(BlockStateId::AIR));
    }
    assert!(crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        scout,
        diagonal
    ));
    for occlusion in [x_leg, z_leg] {
        set_generated_block_for_test(registries.world(), &mut state, occlusion, BLOCK_STATE_STONE);
        assert!(
            !crate::kobolds::visibility::scout_visible_from(&registries, &state, scout, diagonal),
            "a solid wall on either side of a corner conceals the scout"
        );
        set_generated_block_for_test(registries.world(), &mut state, occlusion, BlockStateId::AIR);
    }
    assert!(crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        scout,
        diagonal
    ));
}

#[test]
fn terrain_barrier_after_first_patrol_step_sends_scout_home_without_teleportation() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::world::{BlockStateId, set_generated_block_for_test};
    let (registries, mut state, spawn) = generated_terrain_scout_opening();
    let [den, junction, tip] = colony(&state).route;
    advance_to_tick(&registries, &mut state, 180);
    assert_eq!(colony(&state).scout_position(), junction);
    assert_eq!(state.world().block_at(tip), Some(BlockStateId::AIR));

    // The observer beyond the den now actually guards the return edge.
    // An obstructed scout must wait at the junction until both the route
    // and the visible threat allow it to reach home.
    let beyond = VoxelCoord::new(
        den.x() + (den.x() - junction.x()),
        den.y(),
        den.z() + (den.z() - junction.z()),
    );
    validate_admit_player(&registries, &state, beyond)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before = calculate_matter_accounting(&state).unwrap().total();
    // Block standing head clearance without burying the finite natural
    // opportunity already present on the trail floor at tip.
    let tip_head = VoxelCoord::new(tip.x(), tip.y() + 1, tip.z());
    set_generated_block_for_test(registries.world(), &mut state, tip_head, BLOCK_STATE_STONE);
    advance_to_tick(&registries, &mut state, 184);
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(colony(&state).scout_position(), junction);
    assert!(!colony(&state).returning);
    assert_eq!(colony(&state).route, [den, junction, tip]);
    assert_eq!(outcome.kobold_scout(), None);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&saved).unwrap();
    let mut loaded = decoded.into_state(&registries).unwrap();
    assert_eq!(state, loaded);
    crate::logistics::relocate_player_for_test(&mut state, spawn);
    crate::logistics::relocate_player_for_test(&mut loaded, spawn);
    advance_to_tick(&registries, &mut state, 190);
    advance_to_tick(&registries, &mut loaded, 190);
    assert_eq!(state, loaded);
    assert_eq!(colony(&state).scout_position(), den);
    assert!(colony(&state).returning);
    set_generated_block_for_test(registries.world(), &mut state, tip_head, BlockStateId::AIR);
    set_generated_block_for_test(registries.world(), &mut loaded, tip_head, BlockStateId::AIR);
    advance_to_tick(&registries, &mut state, 200);
    advance_to_tick(&registries, &mut loaded, 200);
    assert_eq!(state, loaded);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(
        colony(&state).wary_until,
        Some(SimulationTick::new(230)),
        "the den watchman's physically delivered warning keeps the scout cautious after retreat"
    );
    advance_to_tick(&registries, &mut state, 235);
    advance_to_tick(&registries, &mut loaded, 235);
    assert_eq!(state, loaded);
    assert_eq!(colony(&state).scout_position(), tip);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn blocked_far_cache_goal_cancels_detour_and_preserves_original_parcel() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::world::{BlockStateId, set_generated_block_for_test};
    let (registries, mut state, spawn) = generated_terrain_scout_opening();
    let [den, junction, tip] = colony(&state).route;
    let cache = place_loose_stone_drop(&registries, &mut state, spawn);
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    advance_to_tick(&registries, &mut state, 185);
    assert_eq!(colony(&state).scout_step, 2);
    assert_eq!(colony(&state).detour_goal, Some(spawn));
    let branch = colony(&state).scout_position();
    // Keep the cache's real drop exposed while closing the headroom above it.
    let cache_head = VoxelCoord::new(spawn.x(), spawn.y() + 1, spawn.z());
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        cache_head,
        BLOCK_STATE_STONE,
    );
    advance_to_tick(&registries, &mut state, 190);
    assert_eq!(colony(&state).scout_position(), junction);
    assert!(colony(&state).returning);
    assert_eq!(state.surface().get(cache).unwrap().position(), spawn);
    advance_to_tick(&registries, &mut state, 195);
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(colony(&state).detour_goal, None);
    assert_eq!(colony(&state).detour, None);
    assert_eq!(colony(&state).route, [den, junction, tip]);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&saved).unwrap();
    let mut loaded = decoded.into_state(&registries).unwrap();
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        cache_head,
        BlockStateId::AIR,
    );
    set_generated_block_for_test(
        registries.world(),
        &mut loaded,
        cache_head,
        BlockStateId::AIR,
    );
    for _ in 0..30 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut loaded).unwrap()
        );
    }
    assert_eq!(state, loaded);
    assert_ne!(branch, spawn);
    assert_eq!(state.surface().get(cache).unwrap().position(), den);
    assert_eq!(
        state.surface().get(cache).unwrap().remaining_mass(),
        Mass::from_milligrams(250_000)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn terrain_scout_waits_for_floor_and_head_clearance_and_resumes_after_repair() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::core::state::validate_loaded_state;
    use crate::world::{
        BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let seed = WorldGenerationSeed::new(0x5749_4C44_4552_4E53);
    for block_floor in [true, false] {
        let registries = build_registries();
        let mut state = AppState::new();
        let horizontal = VoxelCoord::new(8, 0, 8);
        validate_generate_chunk(
            &registries,
            &state,
            seed,
            ChunkCoord::containing(horizontal),
            BLOCK_STATE_STONE,
        )
        .unwrap_or_else(|error| panic!("patrol terrain generation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("patrol terrain commit failed: {error}"));
        let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
            .rev()
            .find(|&y| {
                state
                    .world()
                    .block_at(VoxelCoord::new(horizontal.x(), y, horizontal.z()))
                    .is_some_and(crate::world::BlockStateId::is_natural_ground)
            })
            .unwrap_or_else(|| panic!("patrol terrain surface missing"));
        let spawn = VoxelCoord::new(horizontal.x(), surface_y + 1, horizontal.z());
        validate_generate_initial_wilderness(&registries, &state, seed, spawn)
            .unwrap_or_else(|error| panic!("terrain patrol opening rejected: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("terrain patrol opening commit failed: {error}"));
        validate_admit_player(&registries, &state, spawn)
            .unwrap_or_else(|error| panic!("terrain patrol player admission failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("terrain patrol player commit failed: {error}"));

        let [den, junction, _] = colony(&state).route;
        let blocked_y = if block_floor {
            junction.y() - 1
        } else {
            junction.y() + 1
        };
        let blocked = VoxelCoord::new(junction.x(), blocked_y, junction.z());
        let original = state
            .world()
            .block_at(blocked)
            .unwrap_or_else(|| panic!("patrol obstacle coordinate not generated"));
        let obstruction = if block_floor {
            BlockStateId::AIR
        } else {
            BLOCK_STATE_STONE
        };
        assert_ne!(original, obstruction);
        if block_floor {
            collect_fixture_opportunities_at(&registries, &mut state, junction);
        }
        set_generated_block_for_test(registries.world(), &mut state, blocked, obstruction);
        assert!(
            !state
                .world()
                .has_standing_clearance(registries.world(), junction)
        );

        for _ in 0..179 {
            let _ = advance_tick(&registries, &mut state)
                .unwrap_or_else(|error| panic!("obstructed patrol prelude failed: {error}"));
        }
        let blocked_step = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("obstructed patrol advance failed: {error}"));
        assert_eq!(blocked_step.kobold_scout(), None);
        assert_eq!(colony(&state).scout_position(), den);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

        let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
            .unwrap_or_else(|error| panic!("blocked patrol save failed: {error}"));
        let envelope: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
            .unwrap_or_else(|error| panic!("blocked patrol decode failed: {error}"));
        let mut loaded = envelope
            .into_state(&registries)
            .unwrap_or_else(|error| panic!("blocked patrol load failed: {error}"));
        assert_eq!(loaded, state);

        set_generated_block_for_test(registries.world(), &mut state, blocked, original);
        set_generated_block_for_test(registries.world(), &mut loaded, blocked, original);
        assert!(
            state
                .world()
                .has_standing_clearance(registries.world(), junction)
        );
        for _ in 0..5 {
            let original_step = advance_tick(&registries, &mut state)
                .unwrap_or_else(|error| panic!("repaired patrol advance failed: {error}"));
            let loaded_step = advance_tick(&registries, &mut loaded)
                .unwrap_or_else(|error| panic!("loaded repaired patrol advance failed: {error}"));
            assert_eq!(original_step.kobold_scout(), loaded_step.kobold_scout());
        }
        assert_eq!(colony(&state).scout_position(), junction);
        assert_eq!(loaded, state);
        assert_eq!(validate_loaded_state(&registries, &loaded), Ok(()));
    }
}

#[test]
fn kobold_invalid_colony_route_is_rejected_from_trusted_save() {
    let (registries, state, _) = generated_opening();
    let mut tampered = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    tampered["state"]["systems"]["kobolds"]["colony"]["scout_step"] = serde_json::json!(99);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(tampered).unwrap();
    assert!(decoded.into_state(&registries).is_err());
}

#[test]
fn kobold_invalid_patrol_schedule_is_rejected_from_trusted_save() {
    let (registries, state, _) = generated_opening();
    for due in [181_u64, 200_u64] {
        let mut tampered = serde_json::to_value(SaveEnvelope::new(&registries, &state))
            .unwrap_or_else(|error| panic!("patrol schedule fixture failed: {error}"));
        tampered["state"]["systems"]["kobolds"]["colony"]["next_step_at"] = serde_json::json!(due);
        let decoded: LoadedSaveEnvelope = serde_json::from_value(tampered)
            .unwrap_or_else(|error| panic!("patrol schedule fixture decode failed: {error}"));
        assert!(decoded.into_state(&registries).is_err());
    }
}

#[test]
fn kobold_scout_does_not_pass_through_the_player() {
    let (registries, mut state, _) = generated_opening();
    let [den, junction, _] = colony(&state).route;
    validate_admit_player(&registries, &state, junction)
        .expect("player should be admitted at the contested junction")
        .commit(&mut state)
        .expect("junction admission should commit");
    for _ in 0..179 {
        let _ = advance_tick(&registries, &mut state).expect("quiet opening should advance");
    }
    let outcome = advance_tick(&registries, &mut state).expect("blocked patrol should advance");
    assert!(outcome.kobold_scout().is_none());
    assert_eq!(colony(&state).scout_position(), den);
    assert_eq!(validate_loaded_kobolds(&registries, &state), Ok(()));
}
