//! Woodland generation, calendar growth, atomic felling, and trusted replay.

use super::felling::validate_fell_tree;
use super::sky::assess_generated_skylight;
use super::*;
use crate::content::{BLOCK_STATE_STONE, FORM_LOG, MATERIAL_WOOD, build_registries};
use crate::core::quantity::Mass;
use crate::core::state::{AppState, StateValidationError, validate_loaded_state};
use crate::core::time::SimulationTick;
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;

fn standing_tree_fixture() -> (crate::registry::Registries, AppState, VoxelCoord) {
    let registries = build_registries();
    // Select level neighboring ground so a control step tests lateral sub-voxel motion,
    // not the player falling from a pre-generation spawn suspended above terrain.
    let (seed, root) = (1..100)
        .find_map(|value| {
            let seed = WorldGenerationSeed::new(value);
            let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
            let (x, z) = trees::seeded_tree_column(profile, ChunkCoord::new(0, 0))?;
            let root_y = generation::terrain_height(seed, x, z).checked_add(1)?;
            let near_x = x.checked_sub(1)?;
            (generation::terrain_height(seed, near_x, z) == root_y - 1)
                .then_some((seed, VoxelCoord::new(x, root_y, z)))
        })
        .expect("test woodland must admit a neighbor without carving terrain");
    let mut state = AppState::new();
    validate_admit_player(
        &registries,
        &state,
        VoxelCoord::new(root.x() - 1, root.y(), root.z()),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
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
    assert!(state.world().tree_at(root).is_some());
    (registries, state, root)
}

#[test]
fn generated_stone_worlds_admit_players_and_trusted_load_across_distinct_seeds() {
    let registries = build_registries();
    let chunks = [
        ChunkCoord::new(-1, 0),
        ChunkCoord::new(0, -1),
        ChunkCoord::new(0, 0),
        ChunkCoord::new(1, 0),
    ];
    for seed_value in 0..256_u64 {
        let seed = WorldGenerationSeed::new(seed_value);
        let mut state = AppState::new();
        for chunk in chunks {
            validate_generate_chunk(&registries, &state, seed, chunk, BLOCK_STATE_STONE)
                .unwrap_or_else(|error| panic!("seed {seed_value}: {error}"))
                .commit(&mut state)
                .unwrap_or_else(|error| panic!("seed {seed_value}: {error}"));
        }
        let ground_y = generation::terrain_height(seed, 0, 0);
        let spawn = VoxelCoord::new(0, ground_y + 1, 0);
        assert!(
            state
                .world()
                .has_standing_clearance(registries.world(), spawn),
            "seed {seed_value} does not support the ordinary spawn",
        );
        validate_admit_player(&registries, &state, spawn)
            .unwrap_or_else(|error| panic!("seed {seed_value}: admission {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("seed {seed_value}: admission commit {error}"));
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("seed {seed_value}: slow tick {error}"));
        assert_eq!(
            validate_loaded_state(&registries, &state),
            Ok(()),
            "generated seed {seed_value} cannot be trusted",
        );
        if seed_value.is_multiple_of(32) {
            let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
                .unwrap_or_else(|error| panic!("seed {seed_value}: encode {error}"));
            let mut loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
                .unwrap_or_else(|error| panic!("seed {seed_value}: decode {error}"))
                .into_state(&registries)
                .unwrap_or_else(|error| panic!("seed {seed_value}: load {error}"));
            assert_eq!(loaded, state, "seed {seed_value} changes during save/load");
            let original_outcome = advance_tick(&registries, &mut state)
                .unwrap_or_else(|error| panic!("seed {seed_value}: continued tick {error}"));
            let replay_outcome = advance_tick(&registries, &mut loaded)
                .unwrap_or_else(|error| panic!("seed {seed_value}: replay tick {error}"));
            assert_eq!(
                replay_outcome, original_outcome,
                "seed {seed_value} changes outcomes after reload",
            );
            assert_eq!(loaded, state, "seed {seed_value} diverges after reload");
        }
    }
}

#[test]
fn multi_chunk_woodland_is_seed_deterministic_independent_of_generation_order() {
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(41);
    let coordinates = [
        ChunkCoord::new(0, 0),
        ChunkCoord::new(-1, 1),
        ChunkCoord::new(1, 0),
        ChunkCoord::new(0, -1),
        ChunkCoord::new(-2, 0),
    ];
    let mut forward = AppState::new();
    let mut reverse = AppState::new();
    for coord in coordinates {
        validate_generate_chunk(&registries, &forward, seed, coord, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut forward)
            .unwrap();
    }
    for coord in coordinates.into_iter().rev() {
        validate_generate_chunk(&registries, &reverse, seed, coord, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut reverse)
            .unwrap();
    }
    assert_eq!(forward.world(), reverse.world());
    let forward_json = serde_json::to_value(SaveEnvelope::new(&registries, &forward)).unwrap();
    let reverse_json = serde_json::to_value(SaveEnvelope::new(&registries, &reverse)).unwrap();
    let forward_world = &forward_json["state"]["systems"]["world"];
    assert_eq!(forward_world, &reverse_json["state"]["systems"]["world"]);
    assert!(
        forward_world["trees"].is_array(),
        "save uses arrays, not JSON map keys"
    );
    assert!(forward_world["felled_trees"].is_array());
    assert!(forward.world().trees().count() >= 2);
    for tree in forward.world().trees() {
        assert_eq!(forward.world().tree_at(tree.root()), Some(tree));
        assert!(forward.world().tree_trunk_at(tree.root()).is_some());
    }
    assert_eq!(validate_loaded_state(&registries, &forward), Ok(()));
}

#[test]
fn generated_full_cell_collision_distinguishes_trunks_rock_air_and_unknown_space() {
    let (registries, mut state, root) = standing_tree_fixture();
    let registry = registries.world();
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let upper = VoxelCoord::new(root.x(), root.y() + 1, root.z());
    let clear = VoxelCoord::new(root.x(), root.y() + 2, root.z());
    let unknown = VoxelCoord::new(100, root.y(), 100);
    let check = |state: &AppState, tree_standing| {
        assert_eq!(
            state.world().full_cell_collision_at(registry, root),
            Some(tree_standing)
        );
        assert_eq!(
            state.world().full_cell_collision_at(registry, upper),
            Some(tree_standing)
        );
        assert_eq!(
            state.world().full_cell_collision_at(registry, floor),
            Some(true)
        );
        assert_eq!(
            state.world().full_cell_collision_at(registry, clear),
            Some(false)
        );
        assert_eq!(
            state.world().full_cell_collision_at(registry, unknown),
            None
        );
        assert_eq!(
            state.world().full_cell_collision_at(
                registry,
                VoxelCoord::new(root.x(), crate::world::WORLD_MAX_Y_EXCLUSIVE, root.z())
            ),
            None
        );
    };
    assert_eq!(state.world().block_at(root), Some(BlockStateId::AIR));
    check(&state, true);
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    check(&loaded, true);

    let _ = validate_fell_tree(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    check(&state, false);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn mature_summer_canopy_conceals_food_at_dusk_until_real_tree_is_felled() {
    use crate::content::{FORM_FOOD, MATERIAL_BERRIES};
    use crate::core::quantity::Temperature;
    use crate::core::state::apply_clock_advance;
    use crate::material::{CommodityKey, MaterialComposition};
    use crate::surface::{
        AdjacentSurfaceResource, SurfaceResourceKind, SurfaceResourceSpec,
        validate_create_surface_resources,
    };

    let (registries, mut state, root) = standing_tree_fixture();
    let position = state.logistics().player().unwrap().position();
    let calendar = registries.core().calendar();
    let season_span = calendar.ticks_per_day()
        * u64::from(calendar.days_per_month())
        * u64::from(calendar.months_per_year() / 4);
    let calendar_year = season_span * 4;
    apply_clock_advance(
        &mut state,
        SimulationTick::new(calendar_year * 80 + season_span + calendar.ticks_per_day() / 2),
    );
    assert_eq!(
        calendar.date_at(state.tick()).season(),
        crate::core::time::Season::Summer
    );
    assert_eq!(
        state
            .world()
            .tree_at(root)
            .unwrap()
            .canopy_radius_voxels(state.tick()),
        3
    );
    assert_eq!(assess_generated_skylight(&registries, &state, position), 0);
    let food = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        position,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(300_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    let creation = validate_create_surface_resources(&registries, &state, [food]).unwrap();
    let food_id = creation.resource_ids().next().unwrap();
    creation.commit(&mut state).unwrap();
    let visible = |state: &AppState| {
        AdjacentSurfaceResource::visible_in_generated_world(&registries, state)
            .any(|resource| resource.resource() == food_id)
    };
    assert!(
        !visible(&state),
        "mature deciduous shade can hide real understory food at dusk"
    );
    let mass_before = calculate_matter_accounting(&state).unwrap().total();
    let logs = validate_fell_tree(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(!logs.wood().is_zero());
    assert_eq!(assess_generated_skylight(&registries, &state, position), 6);
    assert!(
        visible(&state),
        "actual removal of the canopy restores daylight and resource sight"
    );
    assert_eq!(
        state.surface().get(food_id).unwrap().remaining_mass(),
        Mass::from_milligrams(300_000)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        mass_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert!(visible(&restored));
}

#[test]
fn felling_a_growing_crown_restores_sunlight_with_exact_wood_custody() {
    use crate::core::state::apply_clock_advance;

    let (registries, mut state, root) = standing_tree_fixture();
    let observer = state.logistics().player().unwrap().position();
    let tree = *state.world().tree_at(root).unwrap();
    let calendar = registries.core().calendar();
    let season_span = calendar.ticks_per_day()
        * u64::from(calendar.days_per_month())
        * u64::from(calendar.months_per_year() / 4);
    let calendar_year = season_span * 4;
    apply_clock_advance(
        &mut state,
        SimulationTick::new(calendar_year * 4 + season_span),
    );
    assert_eq!(
        calendar.date_at(state.tick()).season(),
        crate::core::time::Season::Summer
    );
    assert!(tree.canopy_radius_voxels(state.tick()) > 0);
    let before_light = assess_generated_skylight(&registries, &state, observer);
    assert!(
        before_light < 9,
        "live tree crown should shade the adjacent player"
    );
    let total_before = calculate_matter_accounting(&state).unwrap().total();
    let felling = validate_fell_tree(&registries, &state, root).unwrap();
    let outcome = felling.commit(&mut state).unwrap();
    assert_eq!(outcome.wood(), tree.wood_at(state.tick()));
    assert_eq!(assess_generated_skylight(&registries, &state, observer), 9);
    assert!(state.world().tree_at(root).is_none());
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        total_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert_eq!(
        assess_generated_skylight(&registries, &restored, observer),
        9
    );
}

#[test]
fn trunk_bounds_queries_find_exact_cells_and_stop_after_felling() {
    let (registries, mut state, root) = standing_tree_fixture();
    let lower = crate::spatial::VoxelBounds::new(
        root,
        VoxelCoord::new(root.x() + 1, root.y() + 1, root.z() + 1),
    )
    .unwrap();
    let upper = crate::spatial::VoxelBounds::new(
        VoxelCoord::new(root.x(), root.y() + 1, root.z()),
        VoxelCoord::new(root.x() + 1, root.y() + 2, root.z() + 1),
    )
    .unwrap();
    let adjacent = crate::spatial::VoxelBounds::new(
        VoxelCoord::new(root.x() + 1, root.y(), root.z()),
        VoxelCoord::new(root.x() + 2, root.y() + 2, root.z() + 1),
    )
    .unwrap();
    assert_eq!(state.world().first_tree_trunk_in_bounds(lower), Some(root));
    assert_eq!(
        state.world().first_tree_trunk_in_bounds(upper),
        Some(VoxelCoord::new(root.x(), root.y() + 1, root.z()))
    );
    assert_eq!(state.world().first_tree_trunk_in_bounds(adjacent), None);
    let felling = validate_fell_tree(&registries, &state, root).unwrap();
    let _ = felling.commit(&mut state).unwrap();
    assert_eq!(state.world().first_tree_trunk_in_bounds(lower), None);
    assert_eq!(state.world().first_tree_trunk_in_bounds(upper), None);
}

#[test]
fn standing_tree_soil_damage_checkpoints_growth_and_felled_biomass() {
    use crate::content::{
        BLOCK_STATE_SOIL, EQUIPMENT_STONE_PICK, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE,
        MINING_METHOD_HAND_PICK,
    };
    use crate::core::quantity::Temperature;
    use crate::core::state::apply_clock_advance;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{PlayerControlInput, validate_pickup_equipment};
    use crate::simulation::advance_control_tick_with_input;

    let registries = build_registries();
    // A lower adjacent cell exposes the side of the tree's physical floor
    // to a crouched actor, rather than aiming through the standing trunk.
    let (mut state, root, floor, aim) = (0..512_u64)
        .find_map(|number| {
            let seed = WorldGenerationSeed::new(number);
            let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
            let tree = trees::seeded_tree_identity(profile, ChunkCoord::new(0, 0))?;
            let root = tree.root();
            let neighbors = [(-1, 0), (1, 0), (0, -1), (0, 1)];
            if !neighbors.into_iter().any(|(dx, dz)| {
                generation::terrain_height(seed, root.x() + dx, root.z() + dz) == root.y() - 1
            }) {
                return None;
            }
            let neighbor =
                neighbors.into_iter().find_map(|(dx, dz)| {
                    let x = root.x() + dx;
                    let z = root.z() + dz;
                    (generation::terrain_height(seed, x, z) == root.y() - 2)
                        .then_some(VoxelCoord::new(x, root.y() - 1, z))
                })?;
            let mut state = AppState::new();
            validate_generate_chunk(
                &registries,
                &state,
                seed,
                ChunkCoord::new(0, 0),
                BLOCK_STATE_STONE,
            )
            .ok()?
            .commit(&mut state)
            .ok()?;
            state.world().tree_at(root)?;
            validate_admit_player(&registries, &state, neighbor)
                .ok()?
                .commit(&mut state)
                .ok()?;
            apply_clock_advance(
                &mut state,
                SimulationTick::new(trees::WOODLAND_SEASON_TICKS / 4),
            );
            let _ = advance_control_tick_with_input(
                &registries,
                &mut state,
                PlayerControlInput::NEUTRAL.with_crouch(true),
            )
            .ok()?;
            let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
            let aim = aim_player_at_voxel(&registries, &state, floor).ok()?;
            (raycast_player_block(&registries, &state, aim)
                .ok()??
                .voxel()
                == floor)
                .then_some((state, root, floor, aim))
        })
        .expect("a natural tree floor must have an accessible exposed side");
    // Return to a slow boundary with crouch retained before starting timed work.
    while !state.control_tick().is_simulation_boundary() {
        let _ = advance_control_tick_with_input(
            &registries,
            &mut state,
            PlayerControlInput::NEUTRAL.with_crouch(true),
        )
        .unwrap();
    }
    let original = *state.world().tree_at(root).unwrap();
    let full = state
        .world()
        .represented_mass_at(registries.world(), floor)
        .unwrap();
    assert_eq!(state.world().block_at(floor), Some(BLOCK_STATE_SOIL));
    let carried = state.logistics().player().unwrap().carried_stockpile();
    for (commodity, mass) in [
        (CommodityKey::new(MATERIAL_STONE, FORM_TOOL), 800_000),
        (CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE), 200_000),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            Mass::from_milligrams(mass),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let pick = validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_PICK, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_pickup_equipment(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before_matter = calculate_matter_accounting(&state).unwrap().total();
    let before_assimilation = state.world().assimilated_wood_at(state.tick()).unwrap();
    let amount = Mass::from_milligrams(200_000);
    let start = validate_start_player_block_excavation(
        &registries,
        &state,
        BlockExcavationRequest::new(aim, MINING_METHOD_HAND_PICK, pick, amount),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(start.target(), floor);
    assert_eq!(state.world().tree_at(root), Some(&original));
    // Settle through the actual control-rate work boundary, then audit the
    // exact soil and wood ledgers rather than relying on a mock growth rate.
    while state.control_tick() < start.completes_at() {
        let _ = advance_control_tick_with_input(
            &registries,
            &mut state,
            PlayerControlInput::NEUTRAL.with_crouch(true),
        )
        .unwrap();
    }
    let cut = *state.world().soil_cuts().last().unwrap();
    assert_eq!(cut.cell, floor);
    assert_eq!(cut.before, full);
    assert_eq!(cut.remaining, full.checked_sub(amount).unwrap());
    assert_eq!(cut.at, state.tick());
    let damaged = *state.world().tree_at(root).unwrap();
    assert_eq!(damaged.wood_at(cut.at), original.wood_at(cut.at));
    assert!(damaged.root_soil_ppm() < original.root_soil_ppm());
    let assimilation = state.world().assimilated_wood_at(state.tick()).unwrap();
    assert!(assimilation > before_assimilation);
    // The conservation total already deducts photosynthetic input.
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        before_matter
    );
    let later = SimulationTick::new(cut.at.value() + BIOLOGICAL_YEAR_TICKS);
    assert!(damaged.wood_at(later) < original.wood_at(later));
    assert!(damaged.wood_at(later) > damaged.wood_at(cut.at));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    for field in ["before", "remaining", "at"] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["soil_cuts"][0][field] = serde_json::json!(u64::MAX);
        let decoded: LoadedSaveEnvelope = serde_json::from_value(forged).unwrap();
        assert!(
            decoded.into_state(&registries).is_err(),
            "forged soil cut {field}"
        );
    }
    let mut missing = saved.clone();
    missing["state"]["systems"]["world"]["soil_cuts"] = serde_json::json!([]);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(missing)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut replay = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);

    // Repair the same excavated soil using its recovered inventory matter.
    // The original branch retains the damaged-root history for later felling.
    let mut repaired = state.clone();
    let soil = crate::inventory::project_material_stacks(&registries, &repaired, carried)
        .unwrap()
        .into_iter()
        .find(|stack| {
            stack.commodity()
                == CommodityKey::new(crate::content::MATERIAL_SOIL, crate::content::FORM_CHIP)
        })
        .expect("excavation recovered soil fragments");
    let receipt =
        super::backfill_terrain_from_stack(&registries, &mut repaired, &soil, aim, None).unwrap();
    assert_eq!(receipt.target, floor);
    assert_eq!(receipt.added, amount);
    assert!(receipt.remaining_deficit.is_zero());
    assert_eq!(
        repaired
            .world()
            .represented_mass_at(registries.world(), floor),
        Some(full)
    );
    assert_eq!(
        repaired.world().tree_at(root).unwrap().root_soil_ppm(),
        original.root_soil_ppm()
    );
    assert_eq!(
        calculate_matter_accounting(&repaired).unwrap().total(),
        before_matter
    );
    assert_eq!(validate_loaded_state(&registries, &repaired), Ok(()));
    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &repaired)).unwrap();
    let loaded = serde_json::from_value::<LoadedSaveEnvelope>(encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, repaired);
    assert_eq!(
        super::backfill_terrain_from_stack(&registries, &mut repaired, &soil, aim, None),
        Err(super::TerrainBackfillError::IntactTerrain)
    );
    assert_eq!(loaded, repaired);

    // Felling needs same-height reach. Move the test actor onto a real
    // neighboring level cell, then settle the grown timber canonically.
    let position = [(-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
        .find(|&position| {
            state
                .world()
                .has_standing_clearance(registries.world(), position)
        });
    let position = position.expect("fixture has a level felling approach");
    for branch in [&mut state, &mut replay] {
        apply_clock_advance(branch, later);
        crate::logistics::relocate_player_for_test(branch, position);
        let matter = calculate_matter_accounting(branch).unwrap().total();
        let receipt = validate_fell_tree(&registries, branch, root)
            .unwrap()
            .commit(branch)
            .unwrap();
        assert_eq!(receipt.wood(), damaged.wood_at(later));
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), matter);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
}

#[test]
fn woodland_growth_is_lazy_deterministic_bounded_and_not_control_rate() {
    let root = VoxelCoord::new(12, 1, 12);
    let tree = TreeRecord::new(
        root,
        Mass::from_milligrams(300_000),
        trees::SiteGrowth::Favorable,
    );
    assert_eq!(tree.wood_at(SimulationTick::ZERO), tree.initial_wood());
    assert_eq!(
        tree.wood_at(SimulationTick::new(BIOLOGICAL_YEAR_TICKS)),
        Mass::from_milligrams(4_327_397)
    );
    assert_eq!(
        tree.wood_at(SimulationTick::new(BIOLOGICAL_YEAR_TICKS / 2)),
        Mass::from_milligrams(3_286_301)
    );
    assert_eq!(
        tree.wood_at(SimulationTick::new(u64::MAX)),
        Mass::from_milligrams(1_600_000_000)
    );
    assert_eq!(tree.canopy_radius_voxels(SimulationTick::ZERO), 0);
    assert_eq!(
        tree.canopy_radius_voxels(SimulationTick::new(BIOLOGICAL_YEAR_TICKS)),
        0
    );
    assert!(tree.occupies_trunk(root));
    assert!(tree.occupies_trunk(VoxelCoord::new(12, 2, 12)));
    assert!(!tree.occupies_trunk(VoxelCoord::new(13, 1, 12)));
}

#[test]
fn woodland_stage_growth_crosses_thresholds_continuously_and_slows_with_maturity() {
    let origin = VoxelCoord::new(1, 2, 3);
    let sapling = TreeRecord::new(
        origin,
        Mass::from_milligrams(8_000_000),
        trees::SiteGrowth::Favorable,
    );
    assert_eq!(
        sapling.wood_at(SimulationTick::new(BIOLOGICAL_YEAR_TICKS)),
        Mass::from_milligrams(19_123_287)
    );
    assert_eq!(
        sapling.canopy_radius_voxels(SimulationTick::new(BIOLOGICAL_YEAR_TICKS)),
        1
    );
    let pole = TreeRecord::new(
        origin,
        Mass::from_milligrams(300_000_000),
        trees::SiteGrowth::Favorable,
    );
    assert_eq!(pole.species(), TreeSpecies::Oak);
    assert_eq!(
        pole.wood_at(SimulationTick::new(BIOLOGICAL_YEAR_TICKS)),
        Mass::from_milligrams(330_205_479)
    );
    let near_mature = TreeRecord::new(
        origin,
        Mass::from_milligrams(599_999_999),
        trees::SiteGrowth::Favorable,
    );
    assert_eq!(near_mature.species(), TreeSpecies::Alder);
    let at = SimulationTick::new(BIOLOGICAL_YEAR_TICKS);
    assert_eq!(near_mature.wood_at(at).milligrams(), 627_688_355);
    for candidate in [sapling, pole, near_mature] {
        let checkpoints = [
            0,
            1,
            20,
            10_000,
            BIOLOGICAL_YEAR_TICKS / 2,
            BIOLOGICAL_YEAR_TICKS,
            40 * BIOLOGICAL_YEAR_TICKS,
            u64::MAX,
        ];
        let mut previous = 0;
        for instant in checkpoints {
            let mass = candidate.wood_at(SimulationTick::new(instant)).milligrams();
            assert!(mass >= previous, "growth must never consume standing wood");
            assert!(
                mass <= 1_600_000_000,
                "standing biomass has a biological ceiling"
            );
            previous = mass;
        }
    }
}

#[test]
fn woodland_stage_transition_preserves_fractional_tick_growth_in_the_next_stage() {
    let sapling = TreeRecord::new(
        VoxelCoord::new(1, 2, 3),
        Mass::from_milligrams(8_000_000),
        trees::SiteGrowth::Favorable,
    );
    // The effective growth clock needs half a biological year followed by
    // 70/9 years. Eight full 360-day calendar cycles pass first; the
    // remaining effective time accrues at 3/2 speed in spring and summer.
    // Retain the exact ninth-tick fraction when locating the boundary.
    let elapsed = 8 * 4 * trees::WOODLAND_SEASON_TICKS;
    let needed_ninths = 9 * BIOLOGICAL_YEAR_TICKS / 2 + 70 * BIOLOGICAL_YEAR_TICKS;
    let remaining_ninths = needed_ninths - elapsed * 9;
    let transition = elapsed + (remaining_ninths * 2).div_ceil(27);
    assert_eq!(
        sapling.wood_at(SimulationTick::new(transition)),
        Mass::from_milligrams(150_000_005),
        "stage transition must not erase a fractional tick of photosynthetic mass"
    );
    assert_eq!(
        sapling.wood_at(SimulationTick::new(transition - 1)),
        Mass::from_milligrams(149_999_999),
    );
}

#[test]
fn generated_tree_is_solid_and_felling_moves_exact_wood_without_creating_matter() {
    let (registries, mut state, root) = standing_tree_fixture();
    assert!(state.world().tree_trunk_at(root).is_some());
    assert_eq!(
        state
            .available_adjacent_trees()
            .map(|tree| tree.root())
            .collect::<Vec<_>>(),
        vec![root]
    );
    let total_before = calculate_matter_accounting(&state).unwrap().total();
    let tree_mass = state.world().tree_at(root).unwrap().wood_at(state.tick());
    let validated = validate_fell_tree(&registries, &state, root).unwrap();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    let outcome = validated.commit(&mut state).unwrap();
    assert_eq!(outcome.root(), root);
    assert_eq!(outcome.wood(), tree_mass);
    assert!(state.world().tree_at(root).is_none());
    let logs = state.surface().get(outcome.drop()).unwrap();
    assert_eq!(logs.position(), root);
    assert_eq!(logs.remaining_mass(), tree_mass);
    assert_eq!(logs.commodity(), CommodityKey::new(MATERIAL_WOOD, FORM_LOG));
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        total_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
    assert!(matches!(
        validate_fell_tree(&registries, &state, root),
        Err(TreeFellingError::TreeUnavailable { .. })
    ));
}

#[test]
fn tree_felling_rejects_stale_world_without_losing_or_doubling_wood() {
    let (registries, mut state, root) = standing_tree_fixture();
    let first = validate_fell_tree(&registries, &state, root).unwrap();
    let second = validate_fell_tree(&registries, &state, root).unwrap();
    let _ = first.commit(&mut state).unwrap();
    let after = state.clone();
    assert!(matches!(
        second.commit(&mut state),
        Err(TreeFellingCommitError::StaleWorldRevision { .. })
    ));
    assert_eq!(after, state);
}

#[test]
fn validated_felling_cannot_commit_after_sub_voxel_player_movement() {
    use crate::logistics::{HorizontalControlInput, PlayerControlInput};
    use crate::simulation::{PlayerDirectControlInput, advance_control_tick_with_direct_input};
    use crate::spatial::VIEW_DIRECTION_PARTS_PER_MILLION;

    let (registries, mut state, root) = standing_tree_fixture();
    let origin = state.logistics().player().unwrap().body().foot_position();
    let planned = validate_fell_tree(&registries, &state, root).unwrap();
    let movement = PlayerDirectControlInput::new(PlayerControlInput::new(
        HorizontalControlInput::new(VIEW_DIRECTION_PARTS_PER_MILLION, 0).unwrap(),
    ));
    let _ = advance_control_tick_with_direct_input(&registries, &mut state, movement).unwrap();
    let moved = state.logistics().player().unwrap().body().foot_position();
    assert_ne!(moved, origin);
    assert_eq!(moved.containing_voxel(), origin.containing_voxel());
    let after_movement = state.clone();
    assert!(matches!(
        planned.commit(&mut state),
        Err(TreeFellingCommitError::StaleLogisticsRevision { .. }
            | TreeFellingCommitError::PlayerPositionChanged)
    ));
    assert_eq!(state, after_movement);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn generated_tree_refuses_to_materialize_through_an_admitted_player() {
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(7);
    let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
    let (x, z) = trees::seeded_tree_column(profile, ChunkCoord::new(0, 0)).unwrap();
    let root = VoxelCoord::new(x, generation::terrain_height(seed, x, z) + 1, z);
    let mut state = AppState::new();
    validate_admit_player(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        validate_generate_chunk(
            &registries,
            &state,
            seed,
            ChunkCoord::new(0, 0),
            BLOCK_STATE_STONE
        )
        .err(),
        Some(ChunkGenerationError::TreePlacementObstructed { voxel: root })
    );
    assert!(state.world().trees().next().is_none());
}

#[test]
fn woodland_position_changes_with_seed_without_rng_order_dependence() {
    let mut positions = std::collections::BTreeSet::new();
    for seed_value in 1..=32 {
        let profile =
            WorldGenerationProfile::new(WorldGenerationSeed::new(seed_value), BLOCK_STATE_STONE);
        let position = trees::seeded_tree_column(profile, ChunkCoord::new(2, -3)).unwrap();
        positions.insert(position);
        assert_eq!(
            trees::seeded_tree_column(profile, ChunkCoord::new(2, -3)),
            Some(position)
        );
    }
    assert!(
        positions.len() > 8,
        "forest tree locations cannot form a fixed grid"
    );
}

#[test]
fn external_biomass_ledger_is_preserved_when_a_grown_tree_is_felled() {
    let (_, mut state, root) = standing_tree_fixture();
    let future = SimulationTick::new(BIOLOGICAL_YEAR_TICKS);
    let before = state.world().assimilated_wood_at(future).unwrap();
    assert!(before.milligrams() > 0);
    let revision = state.world().revision();
    state
        .world_state_mut()
        .remove_felled_tree(root, revision, revision + 1, future);
    assert!(state.world().tree_at(root).is_none());
    assert_eq!(state.world().assimilated_wood_at(future), Some(before));
}

#[test]
fn trusted_load_rejects_forged_tree_origin_and_initial_biomass() {
    let (registries, state, root) = standing_tree_fixture();
    for mutation in ["initial_wood", "root"] {
        let mut value = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
        if mutation == "initial_wood" {
            // Still nonzero, still below the biological cap; only seed provenance catches it.
            value["state"]["systems"]["world"]["trees"][0]["initial_wood"] =
                serde_json::json!(175_000_000u64);
        } else {
            value["state"]["systems"]["world"]["trees"][0]["root"]["x"] =
                serde_json::json!(root.x() + 1);
        }
        let decoded: LoadedSaveEnvelope = serde_json::from_value(value).unwrap();
        assert!(matches!(
            decoded.into_state(&registries),
            Err(crate::persistence::LoadError::InvalidState(
                StateValidationError::World(WorldValidationError::InvalidStandingTree { .. })
            ))
        ));
    }
}

#[test]
fn trusted_load_rejects_forged_felling_receipts_and_future_felling() {
    let (registries, mut state, root) = standing_tree_fixture();
    let felled = validate_fell_tree(&registries, &state, root).unwrap();
    let _ = felled.commit(&mut state).unwrap();
    assert_eq!(state.world().felled_trees().count(), 1);
    let baseline = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let original = trees::seeded_tree_identity(
        state.world().generation_profile().unwrap(),
        ChunkCoord::containing(root),
    )
    .unwrap();
    let future_growth = original.wood_at(SimulationTick::new(1)).milligrams()
        - original.initial_wood().milligrams();
    for mutation in ["root", "future", "duplicate"] {
        let mut value = baseline.clone();
        let history = &mut value["state"]["systems"]["world"]["felled_trees"];
        match mutation {
            "root" => history[0]["root"]["x"] = serde_json::json!(root.x() + 1),
            "future" => history[0]["felled_at"] = serde_json::json!(1u64),
            "duplicate" => {
                let duplicate = history[0].clone();
                history.as_array_mut().unwrap().push(duplicate);
            }
            _ => unreachable!(),
        }
        if mutation == "future" {
            // Preserve the exact seed-derived ledger, isolating the future-time rejection.
            value["state"]["systems"]["world"]["assimilated_wood_milligrams"] =
                serde_json::json!(future_growth);
        }
        let decoded = serde_json::from_value::<LoadedSaveEnvelope>(value);
        if mutation == "duplicate" {
            assert!(
                decoded.is_err(),
                "duplicate history must fail during ordered-index decoding"
            );
            continue;
        }
        let result = decoded.unwrap().into_state(&registries);
        assert!(
            matches!(
                result,
                Err(crate::persistence::LoadError::InvalidState(
                    StateValidationError::World(WorldValidationError::InvalidFelledTree { .. })
                ))
            ),
            "mutation {mutation}: {result:?}"
        );
    }
}

#[test]
fn trusted_load_rejects_forged_photosynthetic_input() {
    let (registries, state, _) = standing_tree_fixture();
    for forgery in [1u64, u64::MAX] {
        let mut value = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
        value["state"]["systems"]["world"]["assimilated_wood_milligrams"] =
            serde_json::json!(forgery);
        let decoded: LoadedSaveEnvelope = serde_json::from_value(value).unwrap();
        assert!(matches!(
            decoded.into_state(&registries),
            Err(crate::persistence::LoadError::InvalidState(
                StateValidationError::World(WorldValidationError::InvalidPhotosyntheticAccounting)
            ))
        ));
    }
}

#[test]
fn trusted_load_rejects_malformed_tree_mass_and_unsupported_roots() {
    let (registries, state, root) = standing_tree_fixture();
    for forged_mass in [true, false] {
        let mut value = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
        if forged_mass {
            value["state"]["systems"]["world"]["trees"][0]["initial_wood"] = serde_json::json!(0);
        } else {
            value["state"]["systems"]["world"]["trees"][0]["root"]["y"] =
                serde_json::json!(root.y() + 20);
        }
        let decoded: LoadedSaveEnvelope = serde_json::from_value(value).unwrap();
        assert!(matches!(
            decoded.into_state(&registries),
            Err(crate::persistence::LoadError::InvalidState(
                StateValidationError::World(WorldValidationError::InvalidStandingTree { .. })
            ))
        ));
    }
}

#[test]
fn juvenile_wood_growth_crosses_stage_exactly_and_saturates_at_max_clock() {
    let tree = trees::TreeRecord::new(
        VoxelCoord::new(0, 1, 0),
        Mass::from_milligrams(8_000_000),
        trees::SiteGrowth::Favorable,
    );
    let quarter_year = BIOLOGICAL_YEAR_TICKS / 4;
    // The first two seasons grow at 3/2 of the average annual rate.
    let transition = BIOLOGICAL_YEAR_TICKS / 3;
    for (tick, expected) in [
        (0, 8_000_000),
        (quarter_year, 9_500_000),
        (transition - 1, 9_999_999),
        (transition, 10_000_000),
        (transition + 1, 10_000_003),
        (BIOLOGICAL_YEAR_TICKS, 19_123_287),
    ] {
        assert_eq!(
            tree.wood_at(SimulationTick::new(tick)),
            Mass::from_milligrams(expected),
            "exact stage transition at tick {tick}"
        );
    }
    let checkpoints = [
        0,
        quarter_year,
        BIOLOGICAL_YEAR_TICKS,
        BIOLOGICAL_YEAR_TICKS * 10,
        BIOLOGICAL_YEAR_TICKS * 100,
        BIOLOGICAL_YEAR_TICKS * 1_000,
        u64::MAX,
    ];
    let mut previous = Mass::ZERO;
    for tick in checkpoints {
        let actual = tree.wood_at(SimulationTick::new(tick));
        assert!(actual >= previous, "wood declined at tick {tick}");
        assert!(actual <= Mass::from_milligrams(1_600_000_000));
        previous = actual;
    }
    assert_eq!(previous, Mass::from_milligrams(1_600_000_000));
}

#[test]
fn grown_tree_felling_preserves_exact_external_biomass_after_save_and_load() {
    use crate::core::state::apply_clock_advance;

    let (registries, mut state, root) = standing_tree_fixture();
    let initial = state.world().tree_at(root).unwrap().initial_wood();
    let at = SimulationTick::new(BIOLOGICAL_YEAR_TICKS * 2);
    apply_clock_advance(&mut state, at);
    let grown = state.world().tree_at(root).unwrap().wood_at(state.tick());
    assert!(grown > initial);
    let ambient = state.world().assimilated_wood_at(at).unwrap();
    let accounting_before = calculate_matter_accounting(&state).unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let harvested = validate_fell_tree(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(harvested.wood(), grown);
    assert_eq!(
        state
            .surface()
            .get(harvested.drop())
            .unwrap()
            .remaining_mass(),
        grown
    );
    assert!(state.world().tree_at(root).is_none());
    assert_eq!(state.world().assimilated_wood_at(at), Some(ambient));
    let accounting_after = calculate_matter_accounting(&state).unwrap();
    assert_eq!(accounting_after.total(), accounting_before.total());
    assert_eq!(
        accounting_after.surface().milligrams(),
        accounting_before.surface().milligrams() + u128::from(grown.milligrams())
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    assert_eq!(loaded.world().assimilated_wood_at(at), Some(ambient));
}
