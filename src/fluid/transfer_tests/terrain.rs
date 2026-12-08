//! A downward pour is not permission to pass through unknown or solid terrain.

use super::*;
use crate::content::BLOCK_STATE_STONE;
use crate::fluid::{player_fluid_transfer_options, validate_gravity_feed_fluid_to_lower_store};
use crate::logistics::{FluidStorePlacementCommitError, FluidStorePlacementError};
use crate::world::{
    BlockStateId, ChunkCoord, ChunkGenerationError, WORLD_MIN_Y, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk,
};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0xF17D_F10D_2026);

#[test]
fn carried_jar_terrace_pour_requires_clear_terrain_and_conserves_volume() {
    use crate::content::{FORM_FIRED_CROCK, MATERIAL_CLAY};
    use crate::energy::calculate_explicit_energy_accounting;
    use crate::fluid::{WATER_JAR_BODY_MASS, WaterJarAction, validate_water_jar_action};
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::relocate_player_for_test;
    use crate::material::CommodityKey;

    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        SEED,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let upper = VoxelCoord::new(8, 40, 8);
    let lower = VoxelCoord::new(9, 39, 8);
    let reach = VoxelCoord::new(9, 40, 8);
    for (voxel, block) in [
        (VoxelCoord::new(8, 39, 8), BLOCK_STATE_STONE),
        (VoxelCoord::new(9, 38, 8), BLOCK_STATE_STONE),
        (upper, BlockStateId::AIR),
        (VoxelCoord::new(8, 41, 8), BlockStateId::AIR),
        (lower, BlockStateId::AIR),
        (reach, BlockStateId::AIR),
        (VoxelCoord::new(9, 41, 8), BlockStateId::AIR),
    ] {
        set_generated_block_for_test(registries.world(), &mut state, voxel, block);
    }
    let spring = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(1_000_000),
        FLUID_WATER,
        Volume::from_microliters(750_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let dest = add_fluid_store(&mut state, Volume::from_microliters(500_000)).unwrap();
    for (store, pos) in [(spring, upper), (dest, lower)] {
        validate_place_fluid_store(&state, store, pos)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let pack = validate_admit_player(&registries, &state, upper)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
        WATER_JAR_BODY_MASS,
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let jar = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, spring, jar)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar))
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let routes = player_fluid_transfer_routes(&registries, &state).unwrap();
    assert!(
        routes
            .iter()
            .all(|r| r.route() != PlayerFluidTransferRoute::AdjacentTerraceScoop)
    );
    let route = routes
        .into_iter()
        .find(|r| r.route() == PlayerFluidTransferRoute::AdjacentTerraceDown)
        .unwrap();
    // Reversing a lower ordinary vessel is not permission to scoop from it.
    assert_eq!(
        validate_transfer_fluid(
            &registries,
            &state,
            dest,
            jar,
            None,
            TransferGeometry::TerraceScoop
        )
        .err(),
        Some(FluidTransferError::ScoopRequiresNaturalSpring)
    );
    assert_eq!((route.source(), route.destination()), (jar, dest));
    let before = state.clone();
    let options =
        player_fluid_transfer_options(&registries, &state, Volume::from_microliters(125_000))
            .unwrap();
    assert!(
        options
            .iter()
            .any(|o| o.route() == PlayerFluidTransferRoute::AdjacentTerraceDown && o.is_ready())
    );
    assert_eq!(state, before);

    let plan = route.validate(&registries, &state, None).unwrap();
    assert_eq!(plan.volume().microliters(), 500_000);
    let mut blocked = state.clone();
    set_generated_block_for_test(registries.world(), &mut blocked, reach, BLOCK_STATE_STONE);
    let blocked_before = blocked.clone();
    assert_eq!(
        route.validate(&registries, &blocked, None).err(),
        Some(FluidTransferError::BlockedDownhillPath { position: reach })
    );
    assert!(
        player_fluid_transfer_routes(&registries, &blocked)
            .unwrap()
            .iter()
            .all(|r| r.route() != PlayerFluidTransferRoute::AdjacentTerraceDown)
    );
    assert!(plan.commit(&mut blocked).is_err());
    assert_eq!(blocked, blocked_before);

    let mut moved = state.clone();
    relocate_player_for_test(&mut moved, lower);
    assert!(route.validate(&registries, &moved, None).is_err());
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let energy = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .total()
        .unwrap();
    let _ = route
        .validate(&registries, &state, None)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume()
            .microliters(),
        250_000
    );
    assert_eq!(
        state
            .fluid()
            .get_store(dest)
            .unwrap()
            .stored_volume()
            .microliters(),
        500_000
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .total()
            .unwrap(),
        energy
    );
    validate_loaded_state(&registries, &state).unwrap();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
}

#[test]
fn generated_world_bottom_cannot_gravity_feed_into_unknown_vertical_space() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        SEED,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let source_position = VoxelCoord::new(0, WORLD_MIN_Y, 0);
    let destination_position = VoxelCoord::new(0, WORLD_MIN_Y - 1, 0);
    for y in WORLD_MIN_Y..=WORLD_MIN_Y + 2 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(0, y, 0),
            BlockStateId::AIR,
        );
    }
    let source = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(1_000_000),
        FLUID_WATER,
        Volume::from_microliters(500_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let destination = add_fluid_store(&mut state, Volume::from_microliters(1_000_000)).unwrap();
    for (store, position) in [
        (source, source_position),
        (destination, destination_position),
    ] {
        validate_place_fluid_store(&state, store, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&registries, &state, source_position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state.world().block_at(source_position),
        Some(BlockStateId::AIR)
    );
    assert_eq!(state.world().block_at(destination_position), None);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let options =
        player_fluid_transfer_options(&registries, &state, Volume::from_microliters(10_000))
            .unwrap();
    assert_eq!(options.len(), 1);
    assert_eq!(options[0].source(), source);
    assert_eq!(options[0].destination(), destination);
    assert_eq!(
        options[0].blocker(),
        Some(&FluidTransferError::UnknownGravityTerrain {
            destination_position
        })
    );
    let before = state.clone();
    assert_eq!(
        validate_gravity_feed_fluid_to_lower_store(
            &registries,
            &state,
            source,
            destination,
            Volume::from_microliters(10_000),
        )
        .err(),
        Some(FluidTransferError::UnknownGravityTerrain {
            destination_position
        }),
    );
    assert_eq!(state, before);
}

#[test]
fn fluid_bootstrap_rejects_both_living_trunk_cells_and_world_change_before_commit() {
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(41);
    let mut state = AppState::new();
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
    let root = state
        .world()
        .trees()
        .next()
        .expect("seed must grow a tree")
        .root();
    let upper = VoxelCoord::new(root.x(), root.y() + 1, root.z());
    let air = VoxelCoord::new(root.x(), root.y() + 2, root.z());
    let store = add_fluid_store(&mut state, Volume::from_microliters(1_000_000)).unwrap();
    for position in [root, upper] {
        assert_eq!(state.world().block_at(position), Some(BlockStateId::AIR));
        let before = state.clone();
        assert_eq!(
            validate_place_fluid_store(&state, store, position).err(),
            Some(FluidStorePlacementError::StandingTreeOccupied { position }),
        );
        assert_eq!(state, before);
    }
    assert_eq!(state.world().block_at(air), Some(BlockStateId::AIR));
    validate_place_fluid_store(&state, store, air)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // A pending placement in ungenerated space cannot silently survive the
    // chunk transaction that materializes a living trunk at its destination.
    let mut ungenerated = AppState::new();
    let unlocated = add_fluid_store(&mut ungenerated, Volume::from_microliters(1)).unwrap();
    let token = validate_place_fluid_store(&ungenerated, unlocated, root).unwrap();
    let expected = ungenerated.world().revision();
    validate_generate_chunk(
        &registries,
        &ungenerated,
        seed,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut ungenerated)
    .unwrap();
    let actual = ungenerated.world().revision();
    let before = ungenerated.clone();
    assert_eq!(
        token.commit(&mut ungenerated),
        Err(FluidStorePlacementCommitError::StaleWorldRevision { expected, actual }),
    );
    assert_eq!(ungenerated, before);
    assert_eq!(
        validate_place_fluid_store(&ungenerated, unlocated, root).err(),
        Some(FluidStorePlacementError::StandingTreeOccupied { position: root }),
    );
    assert_eq!(validate_loaded_state(&registries, &ungenerated), Ok(()));

    // The reverse order is symmetric: a previously located vessel prevents
    // generating the seeded trunk through its existing physical custody.
    let mut occupied = AppState::new();
    let vessel = add_fluid_store(&mut occupied, Volume::from_microliters(1)).unwrap();
    validate_place_fluid_store(&occupied, vessel, root)
        .unwrap()
        .commit(&mut occupied)
        .unwrap();
    let before = occupied.clone();
    assert_eq!(
        validate_generate_chunk(
            &registries,
            &occupied,
            seed,
            ChunkCoord::new(0, 0),
            BLOCK_STATE_STONE,
        )
        .err(),
        Some(ChunkGenerationError::TreePlacementObstructed { voxel: root }),
    );
    assert_eq!(occupied, before);
    assert_eq!(validate_loaded_state(&registries, &occupied), Ok(()));
}

#[test]
fn known_generated_stone_blocks_gravity_delivery_without_consuming_water() {
    let registries = build_registries();
    let mut state = AppState::new();
    let _ = validate_generate_chunk(
        &registries,
        &state,
        SEED,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let (source_position, destination_position) = (-20..20)
        .rev()
        .find_map(|y| {
            let ground = VoxelCoord::new(0, y, 0);
            let feet = VoxelCoord::new(0, y + 1, 0);
            let head = VoxelCoord::new(0, y + 2, 0);
            (state
                .world()
                .block_at(ground)
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
                && state.world().block_at(feet) == Some(BlockStateId::AIR)
                && state.world().block_at(head) == Some(BlockStateId::AIR))
            .then_some((feet, ground))
        })
        .expect("seeded column should have a stone floor with standing clearance");
    let source = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(1_000_000),
        FLUID_WATER,
        Volume::from_microliters(500_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let destination = add_fluid_store(&mut state, Volume::from_microliters(1_000_000)).unwrap();
    // Place both vessels into clear terrain. The solid blocker is deliberately
    // forged afterward to exercise the defensive gravity gate, not a legal world.
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        destination_position,
        BlockStateId::AIR,
    );
    for (store, position) in [
        (source, source_position),
        (destination, destination_position),
    ] {
        validate_place_fluid_store(&state, store, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&registries, &state, source_position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        destination_position,
        BLOCK_STATE_STONE,
    );
    assert_eq!(
        validate_loaded_state(&registries, &state),
        Err(crate::core::state::StateValidationError::Logistics(
            crate::logistics::LogisticsValidationError::LocatedFluidStoreIntersectsSolidTerrain {
                voxel: destination_position,
            },
        ))
    );
    let before = state.clone();
    assert_eq!(
        validate_gravity_feed_fluid_to_lower_store(
            &registries,
            &state,
            source,
            destination,
            Volume::from_microliters(10_000),
        )
        .err(),
        Some(FluidTransferError::BlockedGravityDestination {
            destination_position
        }),
    );
    assert_eq!(state, before);
}

#[test]
fn distant_terrain_change_stales_gravity_commit_without_blocking_ungenerated_local_pour() {
    let mut fixture = fixture_at(None, VoxelCoord::new(0, -1, 0));
    let token = validate_gravity_feed_fluid_to_lower_store(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(1),
    )
    .unwrap();
    let expected = fixture.state.world().revision();
    let _ = validate_generate_chunk(
        &fixture.registries,
        &fixture.state,
        SEED,
        ChunkCoord::new(10, 10),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut fixture.state)
    .unwrap();
    let actual = fixture.state.world().revision();
    let before = fixture.state.clone();
    assert_eq!(
        token.commit(&mut fixture.state),
        Err(FluidTransferCommitError::StaleWorldRevision { expected, actual }),
    );
    assert_eq!(fixture.state, before);
    assert!(
        fixture
            .state
            .world()
            .get_chunk(ChunkCoord::containing(VoxelCoord::new(0, -1, 0)))
            .is_none()
    );
    let before_fluid = calculate_fluid_volume_accounting(&fixture.state).unwrap();
    let transfer = validate_gravity_feed_fluid_to_lower_store(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(1),
    )
    .expect("distant generation cannot block a local ungenerated gravity pour");
    let _ = transfer.commit(&mut fixture.state).unwrap();
    assert_eq!(
        fixture
            .state
            .fluid()
            .get_store(fixture.source)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(999_999),
    );
    assert_eq!(
        fixture
            .state
            .fluid()
            .get_store(fixture.destination)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(1),
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&fixture.state).unwrap(),
        before_fluid
    );
    assert_eq!(
        validate_loaded_state(&fixture.registries, &fixture.state),
        Ok(())
    );
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&fixture.registries, &fixture.state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&fixture.registries)
        .unwrap();
    assert_eq!(loaded, fixture.state);
}
