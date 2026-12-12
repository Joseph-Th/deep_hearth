//! Construction, conservation, structural-load, and persistence contracts for storage enclosures.

use std::num::NonZeroU64;

use super::*;

use crate::content::{
    FORM_BOARD, FORM_BULK_CRATE_BODY, FORM_CHEST_BODY, FORM_CHIP, FORM_FOOD,
    FORM_INSULATED_PANTRY_BODY, FORM_LOG, FORM_LUMP, FORM_ROUGH_BOX_BODY, MATERIAL_BERRIES,
    MATERIAL_GRAIN, MATERIAL_STONE, MATERIAL_WOOD, PROCESS_ASSEMBLE_ROUGH_TIMBER_FIELD_BOX,
    PROCESS_SHAPE_STONE_PROVISIONS_CROCK, PROCESS_SHAPE_WOOD_BOARDS,
    STORAGE_BULK_TIMBER_PROVISIONS_CRATE, STORAGE_CARVED_STONE_PROVISIONS_CROCK,
    STORAGE_CLAY_LINED_SPOIL_BAY, STORAGE_INSULATED_TIMBER_PANTRY, STORAGE_ROUGH_TIMBER_FIELD_BOX,
    STORAGE_TIMBER_PROVISIONS_CHEST, STRUCTURAL_PROFILE_AXIAL_COMPRESSION, build_registries,
};
use crate::core::quantity::{AggregateMass, Area, Length, Mass, Temperature};
use crate::core::state::{AppState, StateValidationError, validate_loaded_state};
use crate::core::time::TickSpan;
use crate::crafting::{
    ManualCraftStartRequest, plan_manual_craft_from_stockpile, validate_start_manual_craft,
    validate_start_player_manual_craft,
};
use crate::energy::calculate_explicit_energy_accounting;
use crate::inventory::{
    MaterialLotId, MaterialLotSelection, MaterialRelocationError, MaterialRelocationTestError,
    StockpileStorageError, StorageEnclosureValidationError, add_solid_stockpile_for_test,
    deposit_lot_for_test, validate_material_relocation_for_test, validate_mount_stockpile,
};
use crate::logistics::{
    PlayerStockpileAccessError, validate_allocate_ground_stockpile,
    validate_initialize_player_logistics, validate_place_ground_stockpile,
};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope};
use crate::registry::Registries;
use crate::simulation::advance_tick;
use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::structural::{
    StructuralElementId, StructuralLoadKind, add_structural_element,
    calculate_aggregate_weight_force_ceiling, materialize_structural_element_for_test,
    validate_activate_structural_element,
};
use crate::surface::{exposed_residue_compact_depth_um, validate_drop_player_material};
use crate::survival::{FoodFreshness, assess_food_freshness, initialize_player_survival};
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk,
};

const TEMPERATURE: Temperature = Temperature::from_millikelvin(293_150);
const CHEST_MASS: Mass = Mass::from_milligrams(2_400_000);

#[test]
fn local_stockpile_placement_is_atomic_and_binds_source_custody() {
    use crate::content::STORAGE_PRIMITIVE_FUELWOOD_RACK;
    use crate::logistics::{relocate_player_for_test, validate_allocate_player_ground_stockpile};
    use crate::player::validate_admit_player;
    let registries = build_registries();
    let mut state = AppState::new();
    let origin = VoxelCoord::new(0, 0, 0);
    let pack = validate_admit_player(&registries, &state, origin)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let source = validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let definition = registries
        .storage()
        .get(STORAGE_PRIMITIVE_FUELWOOD_RACK)
        .unwrap();
    for input in definition.assembly_profile().inputs() {
        let _ = deposit_lot_for_test(
            &registries,
            &mut state,
            source,
            input.commodity(),
            input.mass(),
            TEMPERATURE,
        )
        .unwrap();
    }
    let capacity = state.inventory().get_stockpile(pack).unwrap().capacity();
    let _ = deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        capacity,
        TEMPERATURE,
    )
    .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let plan =
        validate_place_player_storage_from(&registries, &state, definition.id(), source).unwrap();
    relocate_player_for_test(&mut state, VoxelCoord::new(1, 0, 0));
    let remote = state.clone();
    assert!(matches!(
        validate_place_player_storage_from(&registries, &state, definition.id(), source),
        Err(PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::SourceAccess(_)
        ))
    ));
    assert!(plan.commit(&mut state).is_err());
    assert_eq!(state, remote);
    relocate_player_for_test(&mut state, origin);
    let placed = validate_place_player_storage_from(&registries, &state, definition.id(), source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_ne!(source, placed);
    let record = state.inventory().get_stockpile(placed).unwrap();
    assert_eq!(record.capacity(), definition.maximum_stockpile_capacity());
    assert_eq!(record.enclosure().unwrap().definition(), definition.id());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_BOARD)),
        Mass::ZERO
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn owner_level_storage_placement_cannot_enclose_living_tree_root_or_trunk() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::player::validate_admit_player;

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
    let upper = VoxelCoord::new(root.x(), root.y() + 1, root.z());
    assert_eq!(state.world().block_at(root), Some(BlockStateId::AIR));
    assert_eq!(state.world().block_at(upper), Some(BlockStateId::AIR));
    let spawn = VoxelCoord::new(100, 100, 100);
    let carried = validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    for input in definition.assembly_profile().inputs() {
        let _ = deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            input.commodity(),
            input.mass(),
            TEMPERATURE,
        )
        .unwrap();
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let total = calculate_matter_accounting(&state).unwrap().total();
    let unchanged = state.clone();
    for voxel in [root, upper] {
        assert_eq!(
            validate_place_player_storage_at(
                &registries,
                &state,
                STORAGE_ROUGH_TIMBER_FIELD_BOX,
                voxel,
            )
            .err(),
            Some(PlayerStoragePlacementError::Construction(
                StorageEnclosureConstructionError::GeneratedSolidTerrain { position: voxel },
            )),
        );
        assert_eq!(state, unchanged);
    }
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn prepared_weapon_blocks_new_and_existing_storage_construction_without_spending_matter() {
    use crate::combat::{validate_cancel_primitive_preparation, validate_prepare_primitive_strike};
    use crate::content::EQUIPMENT_WOODEN_CLUB;
    use crate::equipment::validate_assemble_equipment;
    use crate::logistics::{
        PlayerActiveSelection, validate_pickup_equipment, validate_set_active_selection,
    };
    use crate::player::validate_admit_player;
    use crate::spatial::ViewDirection;

    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(0, 0, 0);
    let carried = validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let target =
        add_solid_stockpile_for_test(&mut state, definition.maximum_stockpile_capacity()).unwrap();
    validate_place_ground_stockpile(&state, target, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for input in definition.assembly_profile().inputs() {
        let twice = input.mass().checked_add(input.mass()).unwrap();
        let _ = deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            input.commodity(),
            twice,
            TEMPERATURE,
        )
        .unwrap();
    }
    let club_assembly = registries
        .equipment()
        .get_equipment(EQUIPMENT_WOODEN_CLUB)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .clone();
    for input in club_assembly.inputs() {
        let _ = deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            input.commodity(),
            input.mass(),
            TEMPERATURE,
        )
        .unwrap();
    }
    let club = validate_assemble_equipment(&registries, &state, EQUIPMENT_WOODEN_CLUB, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_pickup_equipment(&registries, &state, club)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::equipment(club)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let placement =
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX).unwrap();
    let enclosure = validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        target,
        carried,
    )
    .unwrap();
    let expected = state.combat().revision();
    let _ = validate_prepare_primitive_strike(
        &registries,
        &state,
        ViewDirection::new(1_000_000, 0, 0).unwrap(),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let actual = state.combat().revision();
    let total = calculate_matter_accounting(&state).unwrap().total();
    let prepared = state.clone();
    assert_eq!(
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX).err(),
        Some(PlayerStoragePlacementError::PreparedStrikeActive)
    );
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            target,
            carried,
        )
        .err(),
        Some(StorageEnclosureConstructionError::PreparedStrikeActive)
    );
    assert_eq!(
        placement.commit(&mut state),
        Err(PlayerStoragePlacementCommitError::StaleCombatRevision { expected, actual })
    );
    assert_eq!(
        enclosure.commit(&mut state),
        Err(StorageEnclosureCommitError::StaleCombatRevision { expected, actual })
    );
    assert_eq!(state, prepared);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let serialized = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&serialized)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for game in [&mut state, &mut replay] {
        let _ = validate_cancel_primitive_preparation(game)
            .unwrap()
            .commit(game)
            .unwrap();
        validate_build_storage_enclosure(
            &registries,
            game,
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            target,
            carried,
        )
        .unwrap()
        .commit(game)
        .unwrap();
        let _ = validate_place_player_storage(&registries, game, STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap()
            .commit(game)
            .unwrap();
        assert_eq!(calculate_matter_accounting(game).unwrap().total(), total);
        assert_eq!(validate_loaded_state(&registries, game), Ok(()));
    }
    assert_eq!(replay, state);
}

#[test]
fn enclosure_tokens_reject_intervening_control_time_before_spending_construction_matter() {
    use crate::core::time::ControlTick;
    use crate::player::validate_admit_player;
    use crate::simulation::advance_control_tick;

    let registries = build_registries();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let commodity = definition.assembly_profile().inputs()[0].commodity();
    let mass = definition.assembly_profile().input_mass();

    let mut headless = AppState::new();
    let target =
        add_solid_stockpile_for_test(&mut headless, definition.maximum_stockpile_capacity())
            .unwrap();
    let source = add_solid_stockpile_for_test(&mut headless, mass).unwrap();
    deposit_lot_for_test(
        &registries,
        &mut headless,
        source,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let prepared = validate_build_storage_enclosure(
        &registries,
        &headless,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        target,
        source,
    )
    .unwrap();
    let _ = advance_control_tick(&registries, &mut headless).unwrap();
    let unchanged = headless.clone();
    assert_eq!(
        prepared.commit(&mut headless),
        Err(StorageEnclosureCommitError::StaleControlTick {
            expected: ControlTick::new(0),
            actual: ControlTick::new(1),
        })
    );
    assert_eq!(headless, unchanged);

    let mut player = AppState::new();
    validate_admit_player(&registries, &player, VoxelCoord::new(0, 0, 0))
        .unwrap()
        .commit(&mut player)
        .unwrap();
    let carried = player.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut player,
        carried,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let prepared =
        validate_place_player_storage(&registries, &player, STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap();
    let _ = advance_control_tick(&registries, &mut player).unwrap();
    let unchanged = player.clone();
    assert_eq!(
        prepared.commit(&mut player),
        Err(PlayerStoragePlacementCommitError::StaleControlTick {
            expected: ControlTick::new(0),
            actual: ControlTick::new(1),
        })
    );
    assert_eq!(player, unchanged);
    assert_eq!(validate_loaded_state(&registries, &player), Ok(()));
}

#[test]
fn enclosure_owner_rejects_constructing_persistent_matter_inside_a_living_kobold() {
    use crate::logistics::add_traversable_edge_for_test;
    use crate::player::validate_admit_player;

    let registries = build_registries();
    let mut state = AppState::new();
    let den = VoxelCoord::new(-1, 0, 0);
    let junction = VoxelCoord::new(0, 0, 0);
    let tip = VoxelCoord::new(1, 0, 0);
    for (from, to) in [(den, junction), (junction, tip)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let target =
        add_solid_stockpile_for_test(&mut state, definition.maximum_stockpile_capacity()).unwrap();
    let source =
        add_solid_stockpile_for_test(&mut state, definition.assembly_profile().input_mass())
            .unwrap();
    for stockpile in [target, source] {
        validate_place_ground_stockpile(&state, stockpile, den)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let commodity = definition.assembly_profile().inputs()[0].commodity();
    let mass = definition.assembly_profile().input_mass();
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let before = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            target,
            source
        )
        .err(),
        Some(StorageEnclosureConstructionError::ResidentOccupiesSite { position: den }),
        "in-place assembly must not create a box around the scout or den watchman",
    );
    assert_eq!(
        state, before,
        "rejected construction must preserve every owner"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    validate_admit_player(&registries, &state, tip)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let before = state.clone();
    assert_eq!(
        validate_place_player_storage_at(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX, den)
            .err(),
        Some(PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::ResidentOccupiesSite { position: den }
        )),
        "owner-level direct placement must also exclude occupied actor cells",
    );
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn player_storage_placement_rejects_hot_construction_body_before_allocating_target() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let carried = validate_initialize_player_logistics(
        &state,
        VoxelCoord::new(0, 0, 0),
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap()
    .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let commodity = definition.assembly_profile().inputs()[0].commodity();
    let hot = Temperature::from_millikelvin(400_000);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        definition.assembly_profile().input_mass(),
        hot,
    )
    .unwrap();
    let before = state.clone();
    assert_eq!(
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX).err(),
        Some(PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::ConstructionMaterialTooHot {
                commodity,
                temperature: hot,
                maximum: Temperature::from_millikelvin(353_150),
            }
        ))
    );
    assert_eq!(
        state, before,
        "rejected placement must not allocate a stockpile or spend matter"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn storage_placement_prefers_cool_body_over_older_hot_stock_and_conserves_matter() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let carried = validate_initialize_player_logistics(
        &state,
        VoxelCoord::new(0, 0, 0),
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap()
    .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let commodity = definition.assembly_profile().inputs()[0].commodity();
    let mass = definition.assembly_profile().input_mass();
    let hot = Temperature::from_millikelvin(400_000);
    let older_hot =
        deposit_lot_for_test(&registries, &mut state, carried, commodity, mass, hot).unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let target = validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(state.inventory().get_lot(older_hot).unwrap().mass(), mass);
    let enclosure = state
        .inventory()
        .get_stockpile(target)
        .unwrap()
        .enclosure()
        .unwrap();
    assert_eq!(enclosure.embodied_mass(), mass);
    assert!(
        enclosure
            .embodied_material()
            .iter()
            .all(|trace| trace.profile().temperature() == TEMPERATURE)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn in_place_enclosure_build_uses_cool_material_when_older_cohort_is_hot() {
    let registries = build_registries();
    let mut state = AppState::new();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let target =
        add_solid_stockpile_for_test(&mut state, definition.maximum_stockpile_capacity()).unwrap();
    let source =
        add_solid_stockpile_for_test(&mut state, definition.maximum_stockpile_capacity()).unwrap();
    let commodity = definition.assembly_profile().inputs()[0].commodity();
    let mass = definition.assembly_profile().input_mass();
    let hot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        mass,
        Temperature::from_millikelvin(400_000),
    )
    .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        target,
        source,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(state.inventory().get_lot(hot).unwrap().mass(), mass);
    assert!(
        state
            .inventory()
            .get_stockpile(target)
            .unwrap()
            .enclosure()
            .unwrap()
            .embodied_material()
            .iter()
            .all(|trace| trace.profile().temperature() == TEMPERATURE)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn located_enclosure_construction_rejects_generated_rock_and_stale_world_truth() {
    let registries = build_registries();
    let mut state = AppState::new();
    // Use a generated cell above the world's lower boundary so a real floor
    // can support the enclosure once its obstructing rock is excavated.
    let position = VoxelCoord::new(5, crate::world::WORLD_MIN_Y + 1, 5);
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    let target =
        add_solid_stockpile_for_test(&mut state, definition.maximum_stockpile_capacity()).unwrap();
    validate_place_ground_stockpile(&state, target, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    // Only an empty location marker can receive terrain in the same cell.
    // Clear that voxel before introducing physical timber; subsequent solid
    // overlaps are deliberately forged to exercise the defensive validator.
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(78),
        ChunkCoord::containing(position),
        crate::content::BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
        definition.assembly_profile().input_mass(),
        TEMPERATURE,
    )
    .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        floor,
        crate::content::BLOCK_STATE_STONE,
    );
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        position,
        crate::content::BLOCK_STATE_STONE,
    );
    let before = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            target,
            target
        )
        .err(),
        Some(StorageEnclosureConstructionError::GeneratedSolidTerrain { position })
    );
    assert_eq!(state, before);

    set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    let prepared = validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        target,
        target,
    )
    .unwrap();
    let expected = state.world().revision();
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        position,
        crate::content::BLOCK_STATE_STONE,
    );
    let unchanged = state.clone();
    assert_eq!(
        prepared.commit(&mut state),
        Err(StorageEnclosureCommitError::StaleWorldRevision {
            expected,
            actual: state.world().revision()
        })
    );
    assert_eq!(state, unchanged);
    assert!(
        state
            .inventory()
            .get_stockpile(target)
            .unwrap()
            .enclosure()
            .is_none()
    );
    set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn player_storage_placement_rejects_generated_rock_and_stale_world_truth() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let carried = validate_initialize_player_logistics(
        &state,
        VoxelCoord::new(5, 100, 5),
        Mass::from_milligrams(5_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap()
    .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
        definition.assembly_profile().input_mass(),
        TEMPERATURE,
    )
    .unwrap();
    // Clear a cell with a solid floor, so the stale-world test reaches commit.
    let position = VoxelCoord::new(6, crate::world::WORLD_MIN_Y + 1, 5);
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(79),
        ChunkCoord::containing(position),
        crate::content::BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(
        validate_place_player_storage_at(
            &registries,
            &state,
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            position
        )
        .err(),
        Some(PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::GeneratedSolidTerrain { position }
        ))
    );

    set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    let prepared = validate_place_player_storage_at(
        &registries,
        &state,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        position,
    )
    .unwrap();
    let expected = state.world().revision();
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        position,
        crate::content::BLOCK_STATE_STONE,
    );
    let before = state.clone();
    assert_eq!(
        prepared.commit(&mut state),
        Err(PlayerStoragePlacementCommitError::WorldRevisionChanged {
            expected,
            actual: state.world().revision()
        })
    );
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn carried_storage_enclosure_cannot_materialize_inside_a_living_tree() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let carried = validate_initialize_player_logistics(
        &state,
        VoxelCoord::new(32, 100, 32),
        Mass::from_milligrams(5_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap()
    .carried_stockpile();
    let definition = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
        definition.assembly_profile().input_mass(),
        TEMPERATURE,
    )
    .unwrap();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(0, 0),
        crate::content::BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let root = state.world().trees().next().unwrap().root();
    let original = state.clone();
    for position in [root, VoxelCoord::new(root.x(), root.y() + 1, root.z())] {
        assert_eq!(state.world().block_at(position), Some(BlockStateId::AIR));
        assert_eq!(
            validate_place_player_storage_at(
                &registries,
                &state,
                STORAGE_ROUGH_TIMBER_FIELD_BOX,
                position,
            )
            .err(),
            Some(PlayerStoragePlacementError::Construction(
                StorageEnclosureConstructionError::GeneratedSolidTerrain { position }
            )),
        );
        assert_eq!(state, original);
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn carried_storage_placement_cannot_bypass_exclusive_work() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("busy storage player survival failed: {error}"));
    let position = VoxelCoord::new(0, 0, 0);
    let carried =
        validate_initialize_player_logistics(&state, position, Mass::from_milligrams(25_000_000))
            .unwrap_or_else(|error| panic!("busy storage player logistics failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("busy storage player admission failed: {error}"))
            .carried_stockpile();
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
            Mass::from_milligrams(1_600_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            Mass::from_milligrams(3_000_000),
        ),
    ] {
        let _ = deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            mass,
            TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("busy storage material setup failed: {error}"));
    }
    let ready = validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap_or_else(|error| panic!("busy storage pre-work placement failed: {error}"));
    let work = validate_start_player_manual_craft(
        &registries,
        &state,
        PROCESS_SHAPE_WOOD_BOARDS,
        NonZeroU64::new(1).unwrap_or_else(|| panic!("one batch must exist")),
        None,
    )
    .unwrap_or_else(|error| panic!("busy storage woodworking admission failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("busy storage woodworking commit failed: {error}"));
    let before = state.clone();
    assert_eq!(
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX).err(),
        Some(PlayerStoragePlacementError::PlayerBusy)
    );
    assert_eq!(
        ready.commit(&mut state),
        Err(PlayerStoragePlacementCommitError::PlayerBecameBusy)
    );
    assert_eq!(state, before);
    let total = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("busy storage matter baseline failed: {error}"))
        .total();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("busy storage save failed: {error}"));
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&bytes)
        .unwrap_or_else(|error| panic!("busy storage decode failed: {error}"));
    let mut replay = loaded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("busy storage trusted load failed: {error}"));
    let completes_at = state
        .production()
        .get_job(work)
        .unwrap_or_else(|| panic!("busy storage woodworking job disappeared"))
        .completes_at();
    while state.tick() < completes_at {
        let next = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("busy storage woodworking tick failed: {error}"));
        let replayed = advance_tick(&registries, &mut replay)
            .unwrap_or_else(|error| panic!("busy storage replay failed: {error}"));
        assert_eq!(next, replayed);
    }
    assert_eq!(state, replay);
    assert!(state.player_work().active().is_none());
    let created =
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap_or_else(|error| panic!("idle storage placement failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("idle storage placement commit failed: {error}"));
    assert_eq!(
        state.logistics().stationary_stockpile_position(created),
        Some(position)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("post-work storage matter accounting failed: {error}"))
            .total(),
        total
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn exposed_woodworking_residue_obstructs_storage_footing_until_player_clears_it() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("footing player physiology failed: {error}"));
    let position = VoxelCoord::new(2, 0, 3);
    let carried =
        validate_initialize_player_logistics(&state, position, Mass::from_milligrams(25_000_000))
            .unwrap_or_else(|error| panic!("footing player admission failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("footing player admission commit failed: {error}"))
            .carried_stockpile();
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let body = CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY);
    for temperature in [
        Temperature::from_millikelvin(290_000),
        Temperature::from_millikelvin(300_000),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            chips,
            Mass::from_milligrams(10_000_000),
            temperature,
        )
        .unwrap_or_else(|error| panic!("footing real chips failed: {error}"));
    }
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        body,
        Mass::from_milligrams(1_600_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("footing box body failed: {error}"));
    let total_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("footing matter audit failed: {error}"))
        .total();
    assert_eq!(
        exposed_residue_compact_depth_um(&registries, &state, position),
        0
    );
    // Authorize placement while the ground is still clear; a later real drop must invalidate it.
    let old_token =
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap_or_else(|error| panic!("clear-ground storage plan rejected: {error}"));
    let dropped = validate_drop_player_material(&registries, &state, chips)
        .unwrap_or_else(|error| panic!("player chip spill rejected: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("player chip spill commit failed: {error}"));
    assert_eq!(dropped.resources().len(), 2);
    let depth = exposed_residue_compact_depth_um(&registries, &state, position);
    assert_eq!(
        depth, 30_769,
        "split wood-chip parcels must share one physical footprint"
    );
    let spill_save = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("exposed spoil save failed: {error}"));
    let spill_loaded: LoadedSaveEnvelope = serde_json::from_slice(&spill_save)
        .unwrap_or_else(|error| panic!("exposed spoil load failed: {error}"));
    assert_eq!(
        spill_loaded
            .into_state(&registries)
            .unwrap_or_else(|error| panic!("exposed spoil trusted load failed: {error}")),
        state,
        "the spilled material and its obstructing footprint must survive save/load"
    );
    assert!(matches!(
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX),
        Err(PlayerStoragePlacementError::Construction(StorageEnclosureConstructionError::LooseResidueFooting { position: at, compact_depth_um }))
            if at == position && compact_depth_um == depth
    ));
    let before_stale = state.clone();
    assert!(matches!(
        old_token.commit(&mut state),
        Err(PlayerStoragePlacementCommitError::SurfaceRevisionChanged { .. })
    ));
    assert_eq!(
        state, before_stale,
        "stale foundation must not consume timber or create storage"
    );
    // The canonical drop pickup owns the recovery and waits out the self-pickup delay. Neither
    // the material nor the physical obstruction disappears simply because placement was refused.
    for _ in 0..40 {
        let _ = crate::simulation::advance_control_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("footing debris recovery tick failed: {error}"));
    }
    assert_eq!(
        exposed_residue_compact_depth_um(&registries, &state, position),
        15_384
    );
    assert!(
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX).is_ok(),
        "retrieving one physical lot restores firm footing without deleting the other"
    );
    let _ = crate::simulation::advance_control_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remaining exposed chip pickup failed: {error}"));
    assert_eq!(
        exposed_residue_compact_depth_um(&registries, &state, position),
        0
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap_or_else(|| panic!("footing carrier disappeared"))
            .get_mass(chips),
        Mass::from_milligrams(20_000_000)
    );
    let placed = validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap_or_else(|error| panic!("debris-cleared placement still rejected: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("debris-cleared placement commit failed: {error}"));
    assert_eq!(
        state.logistics().stationary_stockpile_position(placed),
        Some(position)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("debris-cleared matter audit failed: {error}"))
            .total(),
        total_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("debris-cleared save failed: {error}"));
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&saved)
        .unwrap_or_else(|error| panic!("debris-cleared load failed: {error}"));
    assert_eq!(
        loaded
            .into_state(&registries)
            .unwrap_or_else(|error| panic!("debris-cleared restore failed: {error}")),
        state
    );
}

#[test]
fn spoil_bay_admits_only_real_residue_and_enforces_finite_capacity_across_load() {
    let registries = build_registries();
    let mut state = AppState::new();
    let capacity = Mass::from_milligrams(80_000_000);
    let spoil = add_solid_stockpile_for_test(&mut state, capacity)
        .unwrap_or_else(|error| panic!("spoil site fixture failed: {error}"));
    let initial_waste_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        spoil,
        CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
        Mass::from_milligrams(70_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("spoil site waste seed failed: {error}"));
    let materials = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(7_200_000))
        .unwrap_or_else(|error| panic!("spoil site construction storage failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
            Mass::from_milligrams(3_200_000),
        ),
        (
            CommodityKey::new(
                crate::content::MATERIAL_CLAY,
                crate::content::FORM_PACKED_CLAY_BINDER,
            ),
            Mass::from_milligrams(4_000_000),
        ),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            materials,
            commodity,
            mass,
            TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("spoil site structure material seed failed: {error}"));
    }
    let invalid = add_solid_stockpile_for_test(&mut state, capacity)
        .unwrap_or_else(|error| panic!("usable-stock target fixture failed: {error}"));
    let invalid_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        invalid,
        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
        Mass::from_milligrams(1_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("usable-stock target material failed: {error}"));
    let before_rejected_construction = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_CLAY_LINED_SPOIL_BAY,
            invalid,
            materials,
        )
        .err(),
        Some(
            StorageEnclosureConstructionError::TargetContentsIncompatible {
                lot: invalid_lot,
                error: StockpileStorageError::NonResidualInSpoilBay {
                    stockpile: invalid,
                    commodity: CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                },
            }
        )
    );
    assert_eq!(state, before_rejected_construction);
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("spoil site matter setup failed: {error}"))
        .total();
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_CLAY_LINED_SPOIL_BAY,
        spoil,
        materials,
    )
    .unwrap_or_else(|error| panic!("spoil bay construction rejected: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("spoil bay construction commit failed: {error}"));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(spoil)
            .unwrap_or_else(|| panic!("spoil bay disappeared"))
            .enclosure()
            .map(|enclosure| enclosure.definition()),
        Some(STORAGE_CLAY_LINED_SPOIL_BAY)
    );
    let supply = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(20_001_000))
        .unwrap_or_else(|error| panic!("spoil transfer source failed: {error}"));
    let residue = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let ordinary = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    for (commodity, mass) in [
        (residue, Mass::from_milligrams(10_001_000)),
        (ordinary, Mass::from_milligrams(10_000_000)),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            supply,
            commodity,
            mass,
            TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("spoil transfer feed failed: {error}"));
    }
    let before_rejection = state.clone();
    assert!(matches!(
        validate_material_relocation_for_test(
            &registries, &state, supply, spoil, ordinary, Mass::from_milligrams(1_000_000),
        ),
        Err(MaterialRelocationTestError::Relocation(
            MaterialRelocationError::DestinationStorage(
                StockpileStorageError::NonResidualInSpoilBay { stockpile, commodity }
            )
        )) if stockpile == spoil && commodity == ordinary
    ));
    assert_eq!(state, before_rejection);
    validate_material_relocation_for_test(
        &registries,
        &state,
        supply,
        spoil,
        residue,
        Mass::from_milligrams(10_000_000),
    )
    .unwrap_or_else(|error| panic!("spoil receipt rejected: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("spoil receipt commit failed: {error}"));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(spoil)
            .unwrap_or_else(|| panic!("spoil bay disappeared after receipt"))
            .stored_mass(),
        capacity
    );
    assert!(
        matches!(
            validate_material_relocation_for_test(
                &registries, &state, supply, spoil, residue, Mass::from_milligrams(1_000),
            ),
            Err(MaterialRelocationTestError::Relocation(
                MaterialRelocationError::DestinationCapacityExceeded {
                    stockpile, capacity: limit, committed, requested,
                }
            )) if stockpile == spoil && limit == capacity && committed == capacity
                && requested == Mass::from_milligrams(1_000)
        ),
        "full spoil bay must reject even legitimate extra residue"
    );
    // Waste is retained inventory, not permanently deleted. Recovering stone chips into an
    // ordinary work stockpile frees real bay capacity for later residue.
    validate_material_relocation_for_test(
        &registries,
        &state,
        spoil,
        supply,
        CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
        Mass::from_milligrams(1_000_000),
    )
    .unwrap_or_else(|error| panic!("waste reclamation rejected: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("waste reclamation commit failed: {error}"));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(spoil)
            .unwrap_or_else(|| panic!("spoil bay lost after recovery"))
            .available_capacity(),
        Mass::from_milligrams(1_000_000)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("spoil matter audit failed: {error}"))
            .total(),
        matter_before
            .checked_add(crate::core::quantity::AggregateMass::from_mass(
                Mass::from_milligrams(20_001_000)
            ))
            .unwrap_or_else(|| panic!("spoil matter expectation overflowed"))
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("spoil save failed: {error}"));
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("spoil save decode failed: {error}"));
    let replay = loaded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("trusted spoil load rejected: {error}"));
    assert_eq!(replay, state);
    // A forged save that reclassifies the existing stone-chip lot as usable stone blocks must
    // fail even if it also rewrites the stockpile's indexed commodity totals consistently.
    let mut forged = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("forged spoil save setup failed: {error}"));
    let chips = CommodityKey::new(MATERIAL_STONE, FORM_CHIP);
    let blocks = CommodityKey::new(MATERIAL_STONE, crate::content::FORM_BLOCK);
    forged["state"]["systems"]["inventory"]["lots"][initial_waste_lot.value().to_string()]["profile"]
        ["commodity"] = serde_json::json!(blocks.value());
    let contents = forged["state"]["systems"]["inventory"]["stockpiles"][spoil.value().to_string()]
        ["contents"]
        .as_object_mut()
        .unwrap_or_else(|| panic!("spoil stockpile contents were not encoded as an object"));
    let mass = contents
        .remove(&chips.value().to_string())
        .unwrap_or_else(|| panic!("encoded stone chips were lost"));
    contents.insert(blocks.value().to_string(), mass);
    let tampered: LoadedSaveEnvelope = serde_json::from_value(forged)
        .unwrap_or_else(|error| panic!("forged spoil state failed to decode: {error}"));
    assert_eq!(
        tampered.into_state(&registries),
        Err(LoadError::InvalidState(
            StateValidationError::StorageEnclosure(
                StorageEnclosureValidationError::NonResidualContents {
                    stockpile: spoil,
                    lot: initial_waste_lot,
                    commodity: blocks,
                },
            )
        ))
    );
}

#[test]
fn dedicated_ore_bin_enforces_feedstock_custody_and_finite_capacity_across_load() {
    use crate::content::{
        FORM_CONCENTRATE, FORM_CRUSHED, FORM_INGOT, FORM_ORE, MATERIAL_COPPER,
        STORAGE_STONE_ORE_BIN,
    };
    let reg = build_registries();
    let mut state = AppState::new();
    let capacity = Mass::from_milligrams(300_000_000);
    let bin = add_solid_stockpile_for_test(&mut state, capacity).unwrap();
    let invalid = add_solid_stockpile_for_test(&mut state, capacity).unwrap();
    let supply = add_solid_stockpile_for_test(
        &mut state,
        capacity
            .checked_add(Mass::from_milligrams(20_000_000))
            .unwrap(),
    )
    .unwrap();
    let definition = reg.storage().get(STORAGE_STONE_ORE_BIN).unwrap();
    assert_eq!(definition.maximum_stockpile_capacity(), capacity);
    assert_eq!(
        definition.storage_profile().preservation_multiplier_ppm(),
        1_000_000
    );
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let crushed = CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED);
    let concentrate = CommodityKey::new(MATERIAL_COPPER, FORM_CONCENTRATE);
    let ingot = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let invalid_lot = deposit_lot_for_test(
        &reg,
        &mut state,
        invalid,
        boards,
        Mass::from_milligrams(1_000),
        TEMPERATURE,
    )
    .unwrap();
    for input in definition.assembly_profile().inputs() {
        deposit_lot_for_test(
            &reg,
            &mut state,
            supply,
            input.commodity(),
            input.mass(),
            TEMPERATURE,
        )
        .unwrap();
    }
    let initial_lot = deposit_lot_for_test(
        &reg,
        &mut state,
        bin,
        ore,
        Mass::from_milligrams(298_000_000),
        TEMPERATURE,
    )
    .unwrap();
    for commodity in [ore, ingot, boards] {
        deposit_lot_for_test(
            &reg,
            &mut state,
            supply,
            commodity,
            Mass::from_milligrams(1_000_000),
            TEMPERATURE,
        )
        .unwrap();
    }
    for commodity in [crushed, concentrate] {
        let spec = crate::material::MaterialLotSpec::with_composition_and_particle_size(
            commodity,
            Mass::from_milligrams(1_000_000),
            TEMPERATURE,
            crate::material::MaterialComposition::pure(MATERIAL_COPPER),
            crate::material::ParticleSizeRange::new(
                Length::from_micrometers(500),
                Length::from_micrometers(2_000),
            )
            .unwrap(),
        )
        .unwrap();
        crate::inventory::deposit_lot_spec_for_test(&reg, &mut state, supply, spec).unwrap();
    }
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let before = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(&reg, &state, STORAGE_STONE_ORE_BIN, invalid, supply)
            .err(),
        Some(
            StorageEnclosureConstructionError::TargetContentsIncompatible {
                lot: invalid_lot,
                error: StockpileStorageError::NonOreInOreBin {
                    stockpile: invalid,
                    commodity: boards
                },
            }
        )
    );
    assert_eq!(state, before);
    validate_build_storage_enclosure(&reg, &state, STORAGE_STONE_ORE_BIN, bin, supply)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before = state.clone();
    for commodity in [ingot, boards] {
        assert!(
            matches!(validate_material_relocation_for_test(&reg, &state, supply, bin, commodity, Mass::from_milligrams(1_000)),
            Err(MaterialRelocationTestError::Relocation(MaterialRelocationError::DestinationStorage(
                StockpileStorageError::NonOreInOreBin { stockpile, commodity: rejected }
            ))) if stockpile == bin && rejected == commodity)
        );
        assert_eq!(state, before);
    }
    for commodity in [crushed, concentrate] {
        validate_material_relocation_for_test(
            &reg,
            &state,
            supply,
            bin,
            commodity,
            Mass::from_milligrams(1_000_000),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
    }
    assert_eq!(
        state.inventory().get_stockpile(bin).unwrap().stored_mass(),
        capacity
    );
    assert!(matches!(
        validate_material_relocation_for_test(
            &reg,
            &state,
            supply,
            bin,
            ore,
            Mass::from_milligrams(1_000)
        ),
        Err(MaterialRelocationTestError::Relocation(
            MaterialRelocationError::DestinationCapacityExceeded { .. }
        ))
    ));
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
    let mut forged = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    let replay = serde_json::from_value::<LoadedSaveEnvelope>(forged.clone())
        .unwrap()
        .into_state(&reg)
        .unwrap();
    assert_eq!(state, replay);
    forged["state"]["systems"]["inventory"]["lots"][initial_lot.value().to_string()]["profile"]["commodity"] =
        serde_json::json!(ingot.value());
    let contents =
        forged["state"]["systems"]["inventory"]["stockpiles"][bin.value().to_string()]["contents"]
            .as_object_mut()
            .unwrap();
    let mass = contents.remove(&ore.value().to_string()).unwrap();
    contents.insert(ingot.value().to_string(), mass);
    let rejected = serde_json::from_value::<LoadedSaveEnvelope>(forged)
        .unwrap()
        .into_state(&reg);
    assert_eq!(
        rejected,
        Err(LoadError::InvalidState(
            StateValidationError::StorageEnclosure(
                StorageEnclosureValidationError::NonOreContents {
                    stockpile: bin,
                    lot: initial_lot,
                    commodity: ingot
                }
            )
        ))
    );
}

fn construction_fixture(
    target_capacity: Mass,
) -> (
    Registries,
    AppState,
    StockpileId,
    StockpileId,
    MaterialLotId,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    let target = add_solid_stockpile_for_test(&mut state, target_capacity)
        .unwrap_or_else(|error| panic!("preservation target fixture failed: {error}"));
    let food = deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("preservation food fixture failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, CHEST_MASS)
        .unwrap_or_else(|error| panic!("preservation construction source failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
        CHEST_MASS,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("preservation chest-body fixture failed: {error}"));
    (registries, state, target, source, food)
}

#[test]
fn storage_construction_rejects_remote_target_even_with_carried_material() {
    let registries = build_registries();
    let mut state = AppState::new();
    let player_position = VoxelCoord::new(0, 0, 0);
    let carried = validate_initialize_player_logistics(
        &state,
        player_position,
        Mass::from_milligrams(5_000_000),
    )
    .unwrap_or_else(|error| panic!("remote storage logistics setup failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote storage logistics commit failed: {error}"))
    .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
        CHEST_MASS,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("remote storage chest body failed: {error}"));
    let target_position = VoxelCoord::new(1, 0, 0);
    let target = validate_allocate_ground_stockpile(
        &state,
        target_position,
        Mass::from_milligrams(5_000_000),
    )
    .unwrap_or_else(|error| panic!("remote storage target allocation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote storage target allocation commit failed: {error}"));
    let before = state.clone();

    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            carried,
        )
        .err(),
        Some(StorageEnclosureConstructionError::TargetAccess(
            PlayerStockpileAccessError::RemoteKnownStockpile {
                stockpile: target,
                stockpile_position: target_position,
                player_position,
            },
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn located_storage_target_accepts_carried_material_at_same_voxel() {
    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(3, 0, -2);
    let carried =
        validate_initialize_player_logistics(&state, position, Mass::from_milligrams(5_000_000))
            .unwrap_or_else(|error| panic!("local storage logistics setup failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("local storage logistics commit failed: {error}"))
            .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
        CHEST_MASS,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("local storage chest body failed: {error}"));
    let target =
        validate_allocate_ground_stockpile(&state, position, Mass::from_milligrams(5_000_000))
            .unwrap_or_else(|error| panic!("local storage target allocation failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| {
                panic!("local storage target allocation commit failed: {error}")
            });

    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        carried,
    )
    .unwrap_or_else(|error| panic!("same-voxel storage construction failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("same-voxel storage construction commit failed: {error}"));

    assert_eq!(
        state
            .inventory()
            .get_stockpile(target)
            .and_then(|record| record.enclosure())
            .map(|enclosure| enclosure.definition()),
        Some(STORAGE_TIMBER_PROVISIONS_CHEST)
    );
    assert_eq!(
        state.logistics().stationary_stockpile_position(target),
        Some(position)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.stored_mass()),
        Some(Mass::ZERO)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn storage_construction_token_rejects_world_location_change_before_commit() {
    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    let validated = validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("stale-location storage validation failed: {error}"));
    validate_place_ground_stockpile(&state, target, VoxelCoord::new(4, 0, 0))
        .unwrap_or_else(|error| panic!("stale-location target placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stale-location target placement commit failed: {error}"));
    let before = state.clone();

    assert_eq!(
        validated.commit(&mut state),
        Err(StorageEnclosureCommitError::StaleLogisticsRevision {
            expected: 0,
            actual: 1,
        })
    );
    assert_eq!(state, before);
    assert!(
        state
            .inventory()
            .get_stockpile(target)
            .is_some_and(|record| record.enclosure().is_none())
    );
}

#[test]
fn raw_timber_in_carried_custody_becomes_a_placed_field_box_at_player_voxel() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("field-box survival setup failed: {error}"));
    let position = VoxelCoord::new(2, 0, 3);
    let carried =
        validate_initialize_player_logistics(&state, position, Mass::from_milligrams(4_000_000))
            .unwrap_or_else(|error| panic!("field-box logistics setup failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("field-box logistics commit failed: {error}"))
            .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(2_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("field-box raw timber fixture failed: {error}"));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("field-box matter-before audit failed: {error}"))
        .total();

    let boards = plan_manual_craft_from_stockpile(
        &registries,
        &state,
        PROCESS_SHAPE_WOOD_BOARDS,
        carried,
        NonZeroU64::new(2).unwrap_or_else(|| unreachable!()),
    )
    .unwrap_or_else(|error| panic!("field-box board planning failed: {error}"));
    let board_job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::in_place(boards),
    )
    .unwrap_or_else(|error| panic!("field-box board start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("field-box board commit failed: {error}"));
    while state.production().get_job(board_job).is_some() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("field-box board work failed: {error}"));
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_BOARD))),
        Some(Mass::from_milligrams(1_600_000))
    );

    let body = plan_manual_craft_from_stockpile(
        &registries,
        &state,
        PROCESS_ASSEMBLE_ROUGH_TIMBER_FIELD_BOX,
        carried,
        NonZeroU64::new(1).unwrap_or_else(|| unreachable!()),
    )
    .unwrap_or_else(|error| panic!("field-box body planning failed: {error}"));
    let body_job =
        validate_start_manual_craft(&registries, &state, ManualCraftStartRequest::in_place(body))
            .unwrap_or_else(|error| panic!("field-box body start failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("field-box body commit failed: {error}"));
    while state.production().get_job(body_job).is_some() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("field-box body work failed: {error}"));
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY))),
        Some(Mass::from_milligrams(1_600_000))
    );

    let placement =
        validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .unwrap_or_else(|error| panic!("field-box placement validation failed: {error}"));
    let target = placement
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("field-box placement commit failed: {error}"));

    let target_record = state
        .inventory()
        .get_stockpile(target)
        .unwrap_or_else(|| panic!("field-box target disappeared"));
    assert_eq!(
        target_record
            .enclosure()
            .map(|enclosure| enclosure.definition()),
        Some(STORAGE_ROUGH_TIMBER_FIELD_BOX)
    );
    assert_eq!(
        target_record.capacity(),
        registries
            .storage()
            .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
            .map(|definition| definition.maximum_stockpile_capacity())
            .unwrap_or_else(|| panic!("field-box definition disappeared"))
    );
    assert_eq!(
        state.logistics().stationary_stockpile_position(target),
        Some(position)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_CHIP))),
        Some(Mass::from_milligrams(400_000))
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("field-box matter-after audit failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn player_carried_stockpile_cannot_be_upgraded_into_stationary_storage() {
    let registries = build_registries();
    let mut state = AppState::new();
    let target = validate_initialize_player_logistics(
        &state,
        VoxelCoord::new(0, 0, 0),
        Mass::from_milligrams(5_000_000),
    )
    .unwrap_or_else(|error| panic!("carried-storage logistics setup failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("carried-storage logistics commit failed: {error}"))
    .carried_stockpile();
    let source = add_solid_stockpile_for_test(&mut state, CHEST_MASS)
        .unwrap_or_else(|error| panic!("carried-storage source failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
        CHEST_MASS,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("carried-storage chest body failed: {error}"));

    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            source,
        )
        .err(),
        Some(StorageEnclosureConstructionError::PlayerCarriedTarget { stockpile: target })
    );
    assert!(
        state
            .inventory()
            .get_stockpile(target)
            .is_some_and(|record| record.enclosure().is_none())
    );
}

#[test]
fn bulk_crate_encloses_large_reserve_that_standard_chest_cannot() {
    let registries = build_registries();
    let mut state = AppState::new();
    let target = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(40_000_000))
        .unwrap_or_else(|error| panic!("bulk crate target fixture failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD),
        Mass::from_milligrams(30_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("bulk crate grain reserve failed: {error}"));
    let body_mass = Mass::from_milligrams(3_200_000);
    let source = add_solid_stockpile_for_test(&mut state, body_mass)
        .unwrap_or_else(|error| panic!("bulk crate construction source failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
        body_mass,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("bulk crate body fixture failed: {error}"));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("bulk crate matter-before audit failed: {error}"))
        .total();

    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            source,
        )
        .err(),
        Some(StorageEnclosureConstructionError::TargetCapacityTooLarge {
            stockpile: target,
            capacity: Mass::from_milligrams(40_000_000),
            maximum: Mass::from_milligrams(20_000_000),
        })
    );

    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_BULK_TIMBER_PROVISIONS_CRATE,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("bulk crate construction validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("bulk crate construction commit failed: {error}"));
    let target_record = state
        .inventory()
        .get_stockpile(target)
        .unwrap_or_else(|| panic!("bulk crate target disappeared"));
    assert_eq!(target_record.capacity(), Mass::from_milligrams(40_000_000));
    assert_eq!(
        target_record.stored_mass(),
        Mass::from_milligrams(30_000_000)
    );
    assert_eq!(
        target_record
            .storage_profile()
            .preservation_multiplier_ppm(),
        1_500_000
    );
    assert_eq!(target_record.embodied_mass(), body_mass);
    assert_eq!(
        target_record
            .enclosure()
            .map(|enclosure| enclosure.definition()),
        Some(STORAGE_BULK_TIMBER_PROVISIONS_CRATE)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("bulk crate matter-after audit failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn raw_stone_can_be_shaped_into_a_timber_free_preservation_crock() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("stone crock survival setup failed: {error}"));
    let raw_source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(3_000_000))
        .unwrap_or_else(|error| panic!("stone crock raw source failed: {error}"));
    let raw_stone = deposit_lot_for_test(
        &registries,
        &mut state,
        raw_source,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(3_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("stone crock raw material failed: {error}"));
    let shaped = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(3_000_000))
        .unwrap_or_else(|error| panic!("stone crock shaped destination failed: {error}"));
    let craft = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_SHAPE_STONE_PROVISIONS_CROCK,
            raw_source,
            MaterialLotSelection::new(raw_stone, Mass::from_milligrams(3_000_000)),
            shaped,
        ),
    )
    .unwrap_or_else(|error| panic!("stone crock shaping validation failed: {error}"));
    let craft_ticks = registries
        .crafting()
        .get_manual(PROCESS_SHAPE_STONE_PROVISIONS_CROCK)
        .map(|definition| definition.duration().value())
        .unwrap_or_else(|| panic!("stone crock shaping definition disappeared"));
    assert_eq!(craft_ticks, 180);
    craft
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stone crock shaping commit failed: {error}"));
    advance_exact(&registries, &mut state, craft_ticks);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(shaped)
            .map(|stockpile| stockpile.stored_mass()),
        Some(Mass::from_milligrams(3_000_000))
    );

    let target = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(5_000_000))
        .unwrap_or_else(|error| panic!("stone crock food target failed: {error}"));
    let food = deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("stone crock food fixture failed: {error}"));
    advance_exact(&registries, &mut state, 100);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(100)
    ));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("stone crock matter-before audit failed: {error}"))
        .total();

    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_CARVED_STONE_PROVISIONS_CROCK,
        target,
        shaped,
    )
    .unwrap_or_else(|error| panic!("stone crock construction validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("stone crock construction commit failed: {error}"));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(shaped)
            .map(|stockpile| stockpile.stored_mass()),
        Some(Mass::from_milligrams(600_000)),
        "stone shaping chips must remain represented after the crock body is installed"
    );
    assert_eq!(
        state.inventory().get_stockpile(target).map(|record| (
            record.storage_profile().preservation_multiplier_ppm(),
            record.embodied_mass(),
        )),
        Some((2_500_000, Mass::from_milligrams(2_400_000)))
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("stone crock matter-after audit failed: {error}"))
            .total(),
        matter_before
    );

    advance_exact(&registries, &mut state, 100);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(140)
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn insulated_pantry_slows_only_future_food_age_four_to_one() {
    let registries = build_registries();
    let mut state = AppState::new();
    let target = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(5_000_000))
        .unwrap_or_else(|error| panic!("insulated pantry target fixture failed: {error}"));
    let food = deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("insulated pantry food fixture failed: {error}"));
    let body_mass = Mass::from_milligrams(4_800_000);
    let source = add_solid_stockpile_for_test(&mut state, body_mass)
        .unwrap_or_else(|error| panic!("insulated pantry source fixture failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_INSULATED_PANTRY_BODY),
        body_mass,
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("insulated pantry body fixture failed: {error}"));

    advance_exact(&registries, &mut state, 80);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(80)
    ));
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_INSULATED_TIMBER_PANTRY,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("insulated pantry construction validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("insulated pantry construction commit failed: {error}"));
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(80)
    ));

    advance_exact(&registries, &mut state, 80);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(100)
    ));
    assert_eq!(
        state.inventory().get_stockpile(target).map(|record| (
            record.storage_profile().preservation_multiplier_ppm(),
            record.embodied_mass(),
        )),
        Some((4_000_000, body_mass))
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

fn advance_exact(registries: &Registries, state: &mut AppState, ticks: u64) {
    for _ in 0..ticks {
        let _ = advance_tick(registries, state)
            .unwrap_or_else(|error| panic!("preservation fixture tick failed: {error}"));
    }
}

fn active_support(registries: &Registries, state: &mut AppState) -> StructuralElementId {
    let bounds = VoxelBounds::new(VoxelCoord::new(0, 0, 0), VoxelCoord::new(1, 1, 1))
        .unwrap_or_else(|error| panic!("preservation support bounds failed: {error}"));
    let support = add_structural_element(
        registries,
        state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        crate::structural::make_test_structural_geometry(
            bounds,
            Length::from_micrometers(1),
            Area::from_square_millimeters(1_000),
        ),
        true,
    )
    .unwrap_or_else(|error| panic!("preservation support allocation failed: {error}"));
    materialize_structural_element_for_test(registries, state, support, FORM_LOG);
    let _ = validate_activate_structural_element(registries, state, support)
        .unwrap_or_else(|error| panic!("preservation support activation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("preservation support activation commit failed: {error}"));
    support
}

#[test]
fn built_preservation_enclosure_conserves_matter_and_only_slows_future_spoilage() {
    let (registries, mut state, target, source, food) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    advance_exact(&registries, &mut state, 100);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(100)
    ));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("preservation matter-before audit failed: {error}"));
    let energy_before = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap_or_else(|error| panic!("preservation energy-before audit failed: {error}"))
        .total();

    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("preservation enclosure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("preservation enclosure commit failed: {error}"));

    let target_record = state
        .inventory()
        .get_stockpile(target)
        .unwrap_or_else(|| panic!("preservation target disappeared after construction"));
    assert_eq!(
        target_record
            .storage_profile()
            .preservation_multiplier_ppm(),
        2_000_000
    );
    assert_eq!(target_record.embodied_mass(), CHEST_MASS);
    assert_eq!(
        target_record.enclosure().map(|record| record.definition()),
        Some(STORAGE_TIMBER_PROVISIONS_CHEST)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .map(|record| record.stored_mass()),
        Some(Mass::ZERO)
    );
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(100)
    ));
    let matter_after = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("preservation matter-after audit failed: {error}"));
    assert_eq!(matter_after.total(), matter_before.total());
    assert_eq!(
        matter_after.storage_infrastructure(),
        AggregateMass::from_mass(CHEST_MASS)
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap_or_else(|error| panic!("preservation energy-after audit failed: {error}"))
            .total(),
        energy_before
    );

    advance_exact(&registries, &mut state, 100);
    assert!(matches!(
        assess_food_freshness(&registries, &state, food),
        Ok(FoodFreshness::Fresh { age, .. }) if age == TickSpan::new(150)
    ));
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("preservation final state audit failed: {error}"));
}

#[test]
fn enclosure_rejects_oversized_or_already_improved_stockpile_without_mutation() {
    let (registries, state, target, source, _) =
        construction_fixture(Mass::from_milligrams(20_000_001));
    let before = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            source,
        )
        .err(),
        Some(StorageEnclosureConstructionError::TargetCapacityTooLarge {
            stockpile: target,
            capacity: Mass::from_milligrams(20_000_001),
            maximum: Mass::from_milligrams(20_000_000),
        })
    );
    assert_eq!(state, before);

    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("first enclosure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("first enclosure commit failed: {error}"));
    let after_first = state.clone();
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            source,
        )
        .err(),
        Some(StorageEnclosureConstructionError::AlreadyEnclosed {
            stockpile: target,
            definition: STORAGE_TIMBER_PROVISIONS_CHEST,
        })
    );
    assert_eq!(state, after_first);
}

#[test]
fn enclosure_rejects_existing_contents_outside_completed_profile_without_mutation() {
    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    let hot_temperature = Temperature::from_millikelvin(340_000);
    let hot_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(50_000),
        hot_temperature,
    )
    .unwrap_or_else(|error| panic!("hot provisions fixture failed: {error}"));
    let before = state.clone();

    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            source,
        )
        .err(),
        Some(
            StorageEnclosureConstructionError::TargetContentsIncompatible {
                lot: hot_lot,
                error: StockpileStorageError::TemperatureExceedsMaximum {
                    stockpile: target,
                    temperature: hot_temperature,
                    maximum: Temperature::from_millikelvin(333_150),
                },
            }
        )
    );
    assert_eq!(state, before);
}

#[test]
fn enclosure_allows_incompatible_construction_lot_when_target_source_consumes_it_fully() {
    let registries = build_registries();
    let mut state = AppState::new();
    let target = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(5_000_000))
        .unwrap_or_else(|error| panic!("self-enclosure target fixture failed: {error}"));
    let hot_temperature = Temperature::from_millikelvin(340_000);
    let construction_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        target,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
        CHEST_MASS,
        hot_temperature,
    )
    .unwrap_or_else(|error| panic!("self-enclosure construction lot failed: {error}"));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("self-enclosure matter-before audit failed: {error}"))
        .total();

    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        target,
    )
    .unwrap_or_else(|error| panic!("self-enclosure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("self-enclosure commit failed: {error}"));

    let record = state
        .inventory()
        .get_stockpile(target)
        .unwrap_or_else(|| panic!("self-enclosure target disappeared"));
    assert_eq!(record.stored_mass(), Mass::ZERO);
    assert_eq!(record.embodied_mass(), CHEST_MASS);
    assert!(state.inventory().get_lot(construction_lot).is_none());
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("self-enclosure matter-after audit failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn enclosure_rejects_storage_profile_change_while_inbound_output_is_reserved() {
    let (registries, mut state, target, enclosure_source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    let craft_source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("reserved-enclosure craft source failed: {error}"));
    let craft_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        craft_source,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(1_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("reserved-enclosure craft input failed: {error}"));
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("reserved-enclosure survival setup failed: {error}"));
    validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_SHAPE_WOOD_BOARDS,
            craft_source,
            MaterialLotSelection::new(craft_lot, Mass::from_milligrams(1_000_000)),
            target,
        ),
    )
    .unwrap_or_else(|error| panic!("reserved-enclosure craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("reserved-enclosure craft commit failed: {error}"));

    assert_eq!(
        state
            .inventory()
            .get_stockpile(target)
            .map(|record| record.reserved_inbound()),
        Some(Mass::from_milligrams(1_000_000))
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();

    // A live manual craft owns exclusive player attention. The player-facing action
    // must reject it before considering the underlying stockpile's capacity.
    assert_eq!(
        validate_build_storage_enclosure(
            &registries,
            &state,
            STORAGE_TIMBER_PROVISIONS_CHEST,
            target,
            enclosure_source,
        )
        .err(),
        Some(StorageEnclosureConstructionError::PlayerBusy)
    );
    // Reservation is still independently a hard enclosure constraint. Check it
    // at the authoritative target validator, without bypassing the action guard.
    assert_eq!(
        validate_enclosure_target(
            registries
                .storage()
                .get(STORAGE_TIMBER_PROVISIONS_CHEST)
                .unwrap(),
            state.inventory().get_stockpile(target).unwrap(),
            target,
            StockpileStorageProfile::unbounded_solid_only(),
        ),
        Err(
            StorageEnclosureConstructionError::TargetHasReservedInbound {
                stockpile: target,
                reserved: Mass::from_milligrams(1_000_000),
            }
        )
    );
    assert_eq!(state, before);
}

#[test]
fn mounting_enclosed_stockpile_loads_contents_and_enclosure_body() {
    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("supported enclosure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("supported enclosure commit failed: {error}"));
    let support = active_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, target, support)
        .unwrap_or_else(|error| panic!("enclosed stockpile mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("enclosed stockpile mount commit failed: {error}"));

    let supported_mass = CHEST_MASS
        .checked_add(Mass::from_milligrams(100_000))
        .unwrap_or_else(|| unreachable!("bounded preservation fixture mass cannot overflow"));
    let expected = calculate_aggregate_weight_force_ceiling(
        AggregateMass::from_mass(supported_mass),
        registries.core().gravity(),
    )
    .unwrap_or_else(|| panic!("enclosed stockpile expected weight overflowed"));
    assert_eq!(
        state
            .structures()
            .get_element(support)
            .map(|record| record.load(StructuralLoadKind::StoredMatter)),
        Some(expected)
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("supported enclosure state audit failed: {error}"));
}

#[test]
fn trusted_load_rejects_hot_embodiment_in_storage_enclosure() {
    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let maximum = crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE.millikelvin();
    encoded["state"]["systems"]["inventory"]["stockpiles"][target.value().to_string()]["enclosure"]
        ["embodied_material"][0]["profile"]["temperature"] = serde_json::json!(maximum);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded.clone())
            .unwrap()
            .into_state(&registries)
            .is_ok()
    );
    encoded["state"]["systems"]["inventory"]["stockpiles"][target.value().to_string()]["enclosure"]
        ["embodied_material"][0]["profile"]["temperature"] = serde_json::json!(maximum + 1);
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded)
            .unwrap()
            .into_state(&registries),
        Err(LoadError::InvalidState(
            StateValidationError::StorageEnclosure(
                StorageEnclosureValidationError::EmbodiedMaterialTooHot {
                    stockpile: target,
                    temperature: crate::core::quantity::Temperature::from_millikelvin(maximum + 1),
                    maximum: crate::core::quantity::Temperature::from_millikelvin(maximum),
                }
            )
        ))
    );
}

#[test]
fn load_replays_storage_definition_profile_and_embodied_matter() {
    let (registries, mut state, target, source, _) =
        construction_fixture(Mass::from_milligrams(5_000_000));
    validate_build_storage_enclosure(
        &registries,
        &state,
        STORAGE_TIMBER_PROVISIONS_CHEST,
        target,
        source,
    )
    .unwrap_or_else(|error| panic!("persistence enclosure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("persistence enclosure commit failed: {error}"));

    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("enclosure serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded.clone())
        .unwrap_or_else(|error| panic!("enclosure decode failed: {error}"));
    assert_eq!(
        decoded
            .into_state(&registries)
            .unwrap_or_else(|error| panic!("enclosure round-trip load failed: {error}")),
        state
    );

    let target_key = target.value().to_string();
    let mut obsolete_mass = encoded.clone();
    obsolete_mass["state"]["systems"]["inventory"]["stockpiles"][&target_key]["enclosure"]["embodied_mass"] =
        serde_json::json!(2_300_000_u64);
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(obsolete_mass).is_err());

    let mut overflowed_traces = encoded.clone();
    let traces =
        overflowed_traces["state"]["systems"]["inventory"]["stockpiles"][&target_key]["enclosure"]
            ["embodied_material"]
            .as_array_mut()
            .unwrap_or_else(|| panic!("storage enclosure lost embodied trace array"));
    let mut duplicate = traces
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("storage enclosure lost embodied material"));
    traces[0]["mass"] = serde_json::json!(u64::MAX);
    duplicate["mass"] = serde_json::json!(u64::MAX);
    traces.push(duplicate);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(overflowed_traces)
        .unwrap_or_else(|error| panic!("enclosure trace-overflow decode failed: {error}"));
    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(
            StateValidationError::StorageEnclosure(
                StorageEnclosureValidationError::EmbodiedTraceMassOverflow { stockpile: target }
            )
        ))
    );

    let mut forged_profile = encoded;
    forged_profile["state"]["systems"]["inventory"]["stockpiles"][&target_key]["storage_profile"]
        ["preservation_multiplier_ppm"] = serde_json::json!(3_000_000_u32);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(forged_profile)
        .unwrap_or_else(|error| panic!("forged enclosure profile decode failed: {error}"));
    assert!(matches!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::StorageEnclosure(
            StorageEnclosureValidationError::StorageProfileMismatch { stockpile, .. }
        ))) if stockpile == target
    ));
}
