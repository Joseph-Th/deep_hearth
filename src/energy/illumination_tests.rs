//! Contracts for finite renderer-neutral local illumination.

use crate::content::{
    BLOCK_STATE_STONE, CAMPFIRE_CHIP_FUEL_MASS, CAMPFIRE_FUEL_MASS, ENERGY_STONE_RING_CAMPFIRE,
    FORM_CHIP, FORM_LOG, FORM_LUMP, MATERIAL_STONE, MATERIAL_WOOD, build_registries,
    make_test_registries_with_energy_store,
};
use crate::core::quantity::{Energy, Mass, Power};
use crate::core::state::{AppState, validate_loaded_state};
use crate::energy::{
    EnergyCarrier, EnergyStoreDefinition, EnergyStoreDefinitionId,
    add_energy_store_with_initial_for_fixture, passive_dissipation_ticks_until_empty,
    validate_assemble_energy_store, validate_combust_fuel, validate_combust_selected_fuel,
};
use crate::inventory::deposit_bulk_for_test;
use crate::logistics::{place_energy_store_for_fixture, relocate_player_for_test};
use crate::material::CommodityKey;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;
use crate::world::{
    BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk,
};

use super::{assess_local_illumination, project_local_light_sources, voxel_transmits_light};

#[test]
fn clear_generated_light_routes_match_detour_search() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    // This is a kernel fixture, not a new floating energy-store admission.
    // Query a generated, open volume safely above the terrain and tree crowns.
    let origin = VoxelCoord::new(8, 100, 8);
    let source = super::LocalLightSourceProjection {
        store: crate::energy::EnergyStoreId::new(1),
        position: origin,
        level: 7,
    };
    let mut targets = Vec::new();
    for dx in -3..=3 {
        for dy in -3..=3 {
            for dz in -3..=3 {
                let target = VoxelCoord::new(origin.x() + dx, origin.y() + dy, origin.z() + dz);
                let distance = super::manhattan_distance(origin, target);
                if distance > 0 && distance < u128::from(source.level()) {
                    assert!(super::clear_shortest_light_route(
                        &registries,
                        &state,
                        origin,
                        target,
                        true
                    ));
                    targets.push((target, source.level() - distance as u8));
                }
            }
        }
    }
    // Compare the prior graph-search kernel with its allocation-free fast
    // path on the same inputs without introducing wall-clock dependencies.
    let reference: Vec<_> = targets
        .iter()
        .map(|&(target, _)| super::search_light_detours(&registries, &state, source, target, true))
        .collect();
    let optimized: Vec<_> = targets
        .iter()
        .map(|&(target, _)| super::propagated_light_level(&registries, &state, source, target))
        .collect();
    assert_eq!(reference, optimized);
    assert_eq!(
        optimized,
        targets.iter().map(|&(_, level)| level).collect::<Vec<_>>()
    );
    assert_eq!(targets.len(), 262);
}

#[test]
fn finite_local_light_cannot_pass_through_a_living_tree_trunk() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let root = state.world().trees().next().unwrap().root();
    let trunk = VoxelCoord::new(root.x(), root.y() + 1, root.z());
    // Assemble the light source on a real floor beside the living trunk.
    let source = (root.y() - 2..=root.y() + 1)
        .rev()
        .map(|y| VoxelCoord::new(root.x() - 1, y, root.z()))
        .find(|&cell| {
            state.world().block_at(cell) == Some(BlockStateId::AIR)
                && state
                    .world()
                    .block_at(VoxelCoord::new(cell.x(), cell.y() - 1, cell.z()))
                    .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .expect("generated tree has nearby solid ground for the light fixture");
    assert_eq!(state.world().block_at(trunk), Some(BlockStateId::AIR));
    assert_eq!(state.world().block_at(source), Some(BlockStateId::AIR));
    assert!(state.world().tree_trunk_at(trunk).is_some());

    let carried = validate_admit_player(&registries, &state, source)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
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
    let emitter =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    validate_combust_fuel(&registries, &state, emitter, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(voxel_transmits_light(&registries, &state, source));
    assert!(!voxel_transmits_light(&registries, &state, trunk));
    assert!(assess_local_illumination(&registries, &state, source).level() > 0);
    assert_eq!(
        assess_local_illumination(&registries, &state, trunk).level(),
        0
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    assert_eq!(
        assess_local_illumination(&registries, &loaded, trunk).level(),
        0
    );
}

#[test]
fn ungenerated_opening_light_reaches_nearby_cells_and_replays() {
    use crate::content::{FORM_BOARD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION};
    use crate::core::quantity::{Area, Length};
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let source = VoxelCoord::new(0, 0, 0);
    let carried = validate_admit_player(&registries, &state, source)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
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
    assert!(state.world().generation_profile().is_none());
    let at = |state: &AppState, x| {
        assess_local_illumination(&registries, state, VoxelCoord::new(x, 0, 0))
    };
    assert_eq!(at(&state, 0).level(), 7);
    assert_eq!(at(&state, 1).level(), 6);
    assert_eq!(at(&state, 5).level(), 2);
    assert_eq!(at(&state, 7).level(), 0);
    assert_eq!(at(&state, 1).strongest_source(), Some(fire));

    // Generated terrain only has physical authority in its own columns.
    // Streaming a remote column cannot put out a nearby finite campfire.
    let mut remote = state.clone();
    validate_generate_chunk(
        &registries,
        &remote,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(20, 20),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut remote)
    .unwrap();
    assert!(remote.world().generation_profile().is_some());
    assert!(remote.world().block_at(source).is_none());
    assert_eq!(project_local_light_sources(&registries, &remote).len(), 1);
    for x in 0..=7 {
        assert_eq!(at(&remote, x), at(&state, x));
    }

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for x in 0..=7 {
        assert_eq!(at(&state, x), at(&loaded, x));
    }

    // A physical wall in the opening graph has the same optical authority as
    // a generated wall: no light inside the panel, but a longer open-air detour
    // can still illuminate the position beyond it.
    let wall = VoxelCoord::new(1, 0, 0);
    let member = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(wall, VoxelCoord::new(2, 1, 1)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(1_000_000),
        )
        .unwrap(),
        true,
    )
    .unwrap();
    assert_eq!(at(&state, 2).level(), 5, "an unbuilt plan casts no shadow");
    materialize_structural_element_for_test(&registries, &mut state, member, FORM_BOARD);
    assert_eq!(at(&state, 1).level(), 0);
    assert_eq!(at(&state, 2).level(), 3);
    assert_eq!(at(&state, 2).strongest_source(), Some(fire));
    let wall_saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let wall_loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&wall_saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, wall_loaded);
    assert_eq!(at(&state, 2), at(&wall_loaded, 2));

    // An existing located emitter buried by later construction keeps its
    // finite charge, but must stop advertising light from inside the solid.
    let stored_before = state.energy().get_store(fire).unwrap().stored();
    relocate_player_for_test(&mut state, VoxelCoord::new(4, 0, 0));
    let enclosing = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(source, VoxelCoord::new(1, 1, 1)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(1_000_000),
        )
        .unwrap(),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(&registries, &mut state, enclosing, FORM_BOARD);
    assert!(project_local_light_sources(&registries, &state).is_empty());
    assert_eq!(at(&state, 0).level(), 0);
    assert_eq!(at(&state, 2).level(), 0);
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        stored_before
    );
}

#[test]
fn generated_stone_cannot_bury_a_material_built_campfire() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = VoxelCoord::new(8, -10, 8);
    let carried = validate_admit_player(&registries, &state, source)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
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
    let stored_charge = state.energy().get_store(fire).unwrap().stored();
    // The finite campfire is embodied stone and cannot be overwritten when
    // its formerly ungenerated column receives authoritative terrain.
    relocate_player_for_test(&mut state, VoxelCoord::new(24, -10, 8));
    let before = state.clone();
    assert_eq!(
        validate_generate_chunk(
            &registries,
            &state,
            WorldGenerationSeed::new(0x4C49_4748_545F_534F),
            ChunkCoord::containing(source),
            BLOCK_STATE_STONE,
        )
        .err(),
        Some(crate::world::ChunkGenerationError::EnergyStoreBuriedByTerrain { voxel: source })
    );
    assert_eq!(state, before);
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        stored_charge
    );
    assert!(
        project_local_light_sources(&registries, &state)
            .iter()
            .any(|emitter| emitter.store() == fire)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
}

#[test]
fn corrupted_stone_overlap_rejects_embodied_campfire_save_without_losing_heat() {
    let registries = build_registries();
    let mut state = AppState::new();
    // Establish a physically supported, unobstructed source before assembly.
    // The fixture subsequently forges only the solid overlap under test.
    let source = VoxelCoord::new(8, 100, 8);
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x4C49_4748_545F_534F),
        ChunkCoord::containing(source),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(8, 99, 8),
        BLOCK_STATE_STONE,
    );
    let carried = validate_admit_player(&registries, &state, source)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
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
    let heat = state.energy().get_store(fire).unwrap().stored();
    relocate_player_for_test(&mut state, VoxelCoord::new(24, 100, 8));
    assert_eq!(state.world().block_at(source), Some(BlockStateId::AIR));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let valid = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&valid)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);

    // Forge an impossible overlap through the explicit test-only mutation.
    // It must suppress projected light and fail typed trusted-load validation.
    set_generated_block_for_test(registries.world(), &mut state, source, BLOCK_STATE_STONE);
    assert!(project_local_light_sources(&registries, &state).is_empty());
    assert_eq!(state.energy().get_store(fire).unwrap().stored(), heat);
    assert_eq!(
        validate_loaded_state(&registries, &state),
        Err(crate::core::state::StateValidationError::Logistics(
            crate::logistics::LogisticsValidationError::LocatedEnergyStoreIntersectsSolidTerrain {
                voxel: source,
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
}

#[test]
fn finite_campfire_light_appears_only_while_stored_heat_exists() {
    let registries = build_registries();
    let mut state = AppState::new();
    let horizontal = VoxelCoord::new(8, 0, 8);
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x4C49_4748_545F_5445),
        ChunkCoord::containing(horizontal),
        BLOCK_STATE_STONE,
    )
    .unwrap_or_else(|error| panic!("light fixture terrain generation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("light fixture terrain commit failed: {error}"));
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(horizontal.x(), y, horizontal.z()))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap_or_else(|| panic!("light fixture generated column has no surface"));
    let origin = VoxelCoord::new(horizontal.x(), surface_y + 1, horizontal.z());
    for x in origin.x()..=origin.x() + 7 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, origin.y() - 1, origin.z()),
            BLOCK_STATE_STONE,
        );
        for y in origin.y()..=origin.y() + 1 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, origin.z()),
                BlockStateId::AIR,
            );
        }
    }
    validate_admit_player(&registries, &state, origin)
        .unwrap_or_else(|error| panic!("light fixture player admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("light fixture player admission commit failed: {error}"));
    let carried = state
        .logistics()
        .player()
        .map(|player| player.carried_stockpile())
        .unwrap_or_else(|| panic!("light fixture player disappeared"));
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
        deposit_bulk_for_test(&registries, &mut state, carried, commodity, mass)
            .unwrap_or_else(|error| panic!("light fixture material setup failed: {error}"));
    }
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap_or_else(|error| panic!("light fixture campfire assembly failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("light fixture campfire commit failed: {error}"));

    assert!(project_local_light_sources(&registries, &state).is_empty());
    assert_eq!(
        assess_local_illumination(&registries, &state, origin).level(),
        0
    );
    validate_combust_fuel(&registries, &state, fire, carried)
        .unwrap_or_else(|error| panic!("light fixture combustion failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("light fixture combustion commit failed: {error}"));

    let at_fire = assess_local_illumination(&registries, &state, origin);
    let sources = project_local_light_sources(&registries, &state);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].store(), fire);
    assert_eq!(sources[0].position(), origin);
    assert_eq!(sources[0].level(), 7);
    assert_eq!(at_fire.level(), 7);
    assert_eq!(at_fire.strongest_source(), Some(fire));
    let one_away = VoxelCoord::new(origin.x() + 1, origin.y(), origin.z());
    let two_away = VoxelCoord::new(origin.x() + 2, origin.y(), origin.z());
    let six_away = VoxelCoord::new(origin.x() + 6, origin.y(), origin.z());
    let seven_away = VoxelCoord::new(origin.x() + 7, origin.y(), origin.z());
    assert_eq!(
        assess_local_illumination(&registries, &state, one_away).level(),
        6
    );
    assert_eq!(
        assess_local_illumination(&registries, &state, six_away).level(),
        1
    );
    assert_eq!(
        assess_local_illumination(&registries, &state, seven_away).level(),
        0
    );

    set_generated_block_for_test(registries.world(), &mut state, one_away, BLOCK_STATE_STONE);
    assert_eq!(
        assess_local_illumination(&registries, &state, one_away).level(),
        0,
        "an opaque world cell must not carry local block light"
    );
    assert_eq!(
        assess_local_illumination(&registries, &state, two_away).level(),
        3,
        "local block light should route around one opaque cell with the longer path cost"
    );
    set_generated_block_for_test(registries.world(), &mut state, one_away, BlockStateId::AIR);

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("lit campfire save failed: {error}"));
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("lit campfire decode failed: {error}"));
    let loaded = loaded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("lit campfire replay failed: {error}"));
    assert_eq!(
        assess_local_illumination(&registries, &loaded, origin),
        at_fire,
        "local illumination must derive identically from trusted loaded energy/location state"
    );
    assert_eq!(project_local_light_sources(&registries, &loaded), sources);

    let stored = state
        .energy()
        .get_store(fire)
        .map(|record| record.stored())
        .unwrap_or_else(|| panic!("lit campfire disappeared before burn-down"));
    let horizon =
        passive_dissipation_ticks_until_empty(&registries, ENERGY_STONE_RING_CAMPFIRE, stored)
            .unwrap_or_else(|error| panic!("campfire light horizon projection failed: {error}"))
            .unwrap_or_else(|| {
                panic!("campfire light source must have finite passive dissipation")
            });
    let halfway = horizon.value() / 2;
    for tick in 1..=horizon.value() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("campfire light burn-down tick failed: {error}"));
        if tick == halfway {
            let dimmed = assess_local_illumination(&registries, &state, origin);
            assert!(dimmed.level() > 0 && dimmed.level() < at_fire.level());
            let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
                .unwrap_or_else(|error| panic!("dim fire save failed: {error}"));
            let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
                .unwrap_or_else(|error| panic!("dim fire decode failed: {error}"));
            let loaded = decoded
                .into_state(&registries)
                .unwrap_or_else(|error| panic!("dim fire load failed: {error}"));
            assert_eq!(
                assess_local_illumination(&registries, &loaded, origin),
                dimmed
            );
        }
    }
    assert!(
        state
            .energy()
            .get_store(fire)
            .is_some_and(|record| record.stored().is_zero())
    );
    assert!(project_local_light_sources(&registries, &state).is_empty());
    assert_eq!(
        assess_local_illumination(&registries, &state, origin).level(),
        0
    );

    // Recoverable fabrication chips produce a shorter, dimmer but still useful light
    // source, rather than the same full-brightness flame as an intact log charge.
    deposit_bulk_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
        CAMPFIRE_CHIP_FUEL_MASS,
    )
    .unwrap_or_else(|error| panic!("chip-light fuel material failed: {error}"));
    validate_combust_selected_fuel(
        &registries,
        &state,
        fire,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
    )
    .unwrap_or_else(|error| panic!("chip-light fuel validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("chip-light fuel commit failed: {error}"));
    let chip_light = assess_local_illumination(&registries, &state, origin);
    assert_eq!(chip_light.strongest_source(), Some(fire));
    assert!(chip_light.level() > 0 && chip_light.level() < at_fire.level());
    assert_eq!(
        project_local_light_sources(&registries, &state)[0].level(),
        chip_light.level()
    );
}

#[test]
fn local_light_index_excludes_remote_emitters_rebuilds_and_preserves_stable_ties() {
    let definition = EnergyStoreDefinitionId::new(930_405);
    let registries = make_test_registries_with_energy_store(
        EnergyStoreDefinition::new_with_transfer_limits(
            definition,
            "bounded resident light",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(1_000),
            Power::ZERO,
            Power::from_microwatts(10),
        )
        .with_passive_dissipation_power(Power::from_microwatts(1))
        .with_local_light_source(15),
    );
    let mut state = AppState::new();
    let center = VoxelCoord::new(0, 0, 0);
    let placements = [
        center,
        VoxelCoord::new(14, 0, 0),
        VoxelCoord::new(15, 0, 0),
        center,
        VoxelCoord::new(-15, 0, 0),
        VoxelCoord::new(900_000, 0, 0),
        VoxelCoord::new(i64::MAX, 0, 0),
        VoxelCoord::new(0, 0, -15),
        VoxelCoord::new(0, 0, 15),
        VoxelCoord::new(0, -15, 0),
        VoxelCoord::new(0, 15, 0),
        VoxelCoord::new(0, 0, 900_000),
    ];
    let mut ids = Vec::new();
    for position in placements {
        let store = add_energy_store_with_initial_for_fixture(
            &registries,
            &mut state,
            definition,
            Energy::from_nanojoules(1_000),
        )
        .unwrap();
        place_energy_store_for_fixture(&mut state, store, position);
        ids.push(store);
    }
    let nearby = state
        .logistics()
        .energy_store_locations_near(center, 14)
        .into_iter()
        .map(|(store, _)| store)
        .collect::<Vec<_>>();
    assert_eq!(nearby, [ids[0], ids[1], ids[3]]);
    assert!(state.logistics().has_valid_energy_position_index());
    assert_eq!(
        project_local_light_sources(&registries, &state).len(),
        placements.len()
    );
    let before = assess_local_illumination(&registries, &state, center);
    assert_eq!(before.level(), 15);
    assert_eq!(before.strongest_source(), Some(ids[0]));

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert!(
        !String::from_utf8_lossy(&saved).contains("energy_stores_by_position"),
        "location index must not become independent persistent world truth"
    );
    let envelope: LoadedSaveEnvelope = serde_json::from_slice(&saved).unwrap();
    let mut loaded = envelope.into_state(&registries).unwrap();
    assert_eq!(state, loaded);
    let chunks = [
        ChunkCoord::containing(placements[6]),
        ChunkCoord::containing(center),
        ChunkCoord::containing(placements[4]),
        ChunkCoord::containing(center),
    ];
    for branch in [&state, &loaded] {
        let expected = project_local_light_sources(&registries, branch)
            .into_iter()
            .filter(|source| chunks.contains(&ChunkCoord::containing(source.position())))
            .collect::<Vec<_>>();
        assert_eq!(
            super::project_local_light_sources_in_chunks(&registries, branch, &chunks),
            expected,
        );
        assert!(super::project_local_light_sources_in_chunks(&registries, branch, &[]).is_empty());
    }
    assert_eq!(
        loaded
            .logistics()
            .energy_store_locations_near(center, 14)
            .len(),
        3
    );
    assert_eq!(
        assess_local_illumination(&registries, &loaded, center),
        before
    );

    let old_revision = loaded.logistics().revision();
    loaded
        .logistics_state_mut()
        .apply_energy_store_location_removal(old_revision, old_revision + 1, ids[0], center);
    assert!(loaded.logistics().has_valid_energy_position_index());
    assert_eq!(
        assess_local_illumination(&registries, &loaded, center).strongest_source(),
        Some(ids[3]),
        "removing the oldest co-located emitter must preserve the next stable winner"
    );
    let revision = loaded.logistics().revision();
    loaded
        .logistics_state_mut()
        .apply_energy_store_location_removal(revision, revision + 1, ids[3], center);
    assert!(loaded.logistics().has_valid_energy_position_index());
    assert_eq!(
        loaded.logistics().energy_store_locations_near(center, 0),
        Vec::new(),
        "removing the last colocated source removes its empty position bucket"
    );
    let residual = assess_local_illumination(&registries, &loaded, center);
    assert_eq!(residual.level(), 1);
    assert_eq!(
        residual.strongest_source(),
        Some(ids[1]),
        "after colocated light is removed the real 14-voxel source still contributes one level"
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &loaded),
        Ok(())
    );
}
