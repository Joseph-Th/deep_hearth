//! Pointed construction distinguishes slender post overlap from full-cell obstruction.

use super::*;
use crate::content::{FORM_BOARD, FORM_CHIP, FORM_HANDLE, MATERIAL_STONE};
use crate::logistics::{PlayerActiveSelection, validate_set_active_selection};
use crate::material::MaterialComposition;
use crate::matter::calculate_matter_accounting;
use crate::surface::{SurfaceResourceKind, SurfaceResourceSpec, insert_surface_resource_for_test};

#[test]
fn timber_gate_reorients_conserved_collision_and_rejects_occupied_swing() {
    use crate::content::BasicStructuralMember;
    use crate::inventory::project_material_stacks;
    use crate::structural::{MemberControlError, validate_timber_gate_change};
    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y, 0);
    for x in 0..=2 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, foot_y - 1, 0),
            BLOCK_STATE_STONE,
        );
        for y in foot_y..=foot_y + 3 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 0),
                BlockStateId::AIR,
            );
        }
    }
    let kind = BasicStructuralMember::GateZ;
    let mass = kind.required_mass(registries.materials()).unwrap();
    assert_eq!(mass.milligrams(), 6_435_000);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        kind.commodity(),
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let id =
        validate_start_player_oriented_member_at(&registries, &state, &stack, destination, kind)
            .unwrap()
            .commit(&mut state)
            .unwrap()
            .element();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let closed = [(0, 10_000_000), (0, 990_000_000)];
    let opened = [(0, 990_000_000), (0, 10_000_000)];
    assert_eq!(
        state
            .structures()
            .get_element(id)
            .unwrap()
            .partial_horizontal_offsets(),
        Some(closed)
    );
    let stale = validate_timber_gate_change(&registries, &state, id, true).unwrap();
    // A real empty-hand press strikes the closed leaf, not the space behind it.
    let aim = crate::world::aim_player_at_voxel_end(
        &registries,
        &state,
        destination,
        crate::spatial::CubeFace::Bottom,
    )
    .unwrap();
    let press =
        PlayerDirectControlInput::NEUTRAL.with_secondary(SecondaryControlIntent::use_active(aim));
    let outcome = advance_control_tick_with_direct_input(&registries, &mut state, press).unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::TimberGateChanged {
            element: id,
            open: true
        })
    );
    assert_eq!(
        state
            .structures()
            .get_element(id)
            .unwrap()
            .partial_horizontal_offsets(),
        Some(opened)
    );
    let snapshot = state.clone();
    assert_eq!(stale.commit(&mut state), Err(MemberControlError::Stale));
    assert_eq!(state, snapshot);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    validate_timber_gate_change(&registries, &state, id, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let east = PlayerDirectControlInput::new(PlayerControlInput::new(
        HorizontalControlInput::new(1_000_000, 0).unwrap(),
    ));
    for _ in 0..40 {
        let _ = advance_control_tick_with_direct_input(&registries, &mut state, east).unwrap();
    }
    assert_eq!(
        state.logistics().player().unwrap().position().x(),
        0,
        "closed leaf stops motion"
    );
    validate_timber_gate_change(&registries, &state, id, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..40 {
        let _ = advance_control_tick_with_direct_input(&registries, &mut state, east).unwrap();
        if state.logistics().player().unwrap().position().x() == 1 {
            break;
        }
    }
    assert_eq!(
        state.logistics().player().unwrap().position().x(),
        1,
        "open leaf leaves a walkable passage"
    );
    let occupied = state.clone();
    assert_eq!(
        validate_timber_gate_change(&registries, &state, id, false).err(),
        Some(MemberControlError::NotReachable)
    );
    assert_eq!(state, occupied);
    for _ in 0..10 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let marker = crate::logistics::validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(
        state.logistics().stationary_stockpile_position(marker),
        Some(destination)
    );
    for _ in 0..40 {
        let _ = advance_control_tick_with_direct_input(&registries, &mut state, east).unwrap();
        if state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position()
            .x_nanometers()
            >= 2_350_000_000
        {
            break;
        }
    }
    for _ in 0..10 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(state.logistics().player().unwrap().position().x(), 2);
    assert_gate_swing_custody(&registries, &state, id, marker, kind.commodity());
    validate_timber_gate_change(&registries, &state, id, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state
            .structures()
            .get_element(id)
            .unwrap()
            .partial_horizontal_offsets(),
        Some(closed)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

/// A swept cell's empty ground marker does not hold physical matter; a
/// newly filled marker must invalidate a previously admitted movement.
fn assert_gate_swing_custody(
    registries: &Registries,
    state: &AppState,
    gate: crate::structural::StructuralElementId,
    marker: crate::inventory::StockpileId,
    commodity: CommodityKey,
) {
    use crate::structural::{MemberControlError, validate_timber_gate_change};
    let pending = validate_timber_gate_change(registries, state, gate, false)
        .expect("an empty unenclosed designation is not a swing obstacle");
    let mut filled = state.clone();
    deposit_lot_for_test(
        registries,
        &mut filled,
        marker,
        commodity,
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    assert_eq!(state.logistics().revision(), filled.logistics().revision());
    let before = filled.clone();
    assert_eq!(pending.commit(&mut filled), Err(MemberControlError::Stale));
    assert_eq!(filled, before);
    assert_eq!(
        validate_timber_gate_change(registries, &filled, gate, false).err(),
        Some(MemberControlError::GateSwingOccupied)
    );
    assert_eq!(filled, before);
}

#[test]
fn selected_boards_prioritize_physical_cover_over_storage() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
        validate_activate_structural_element,
    };

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y + 1, 0);
    let support_cell = VoxelCoord::new(2, foot_y + 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(2, foot_y, 0),
        BLOCK_STATE_STONE,
    );
    for position in [destination, support_cell] {
        set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    }
    let support = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(support_cell, VoxelCoord::new(3, foot_y + 2, 1)).unwrap(),
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap(),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(&registries, &mut state, support, FORM_BOARD);
    let _ = validate_activate_structural_element(&registries, &state, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        boards,
        Mass::from_milligrams(6_500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(boards)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let direction = ViewDirection::new(1_000_000, 0, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction),
        Ok(None)
    );
    let mut outcome = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::use_active(direction)),
    )
    .unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        outcome = advance_control_tick(&registries, &mut state).unwrap();
    }
    let Some(SecondaryActionOutcome::StructuralConstructionStarted(work)) =
        outcome.secondary_action()
    else {
        panic!(
            "pointed cover did not take priority: {:?}",
            outcome.secondary_action()
        );
    };
    assert_eq!(
        state
            .structures()
            .get_element(work.element())
            .unwrap()
            .bounds()
            .min(),
        destination
    );
    assert_eq!(
        state
            .structures()
            .supports(work.element())
            .unwrap()
            .collect::<Vec<_>>(),
        vec![support]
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
fn selected_boards_use_terrain_for_fuel_rack_placement() {
    use crate::content::STORAGE_PRIMITIVE_FUELWOOD_RACK;

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let ground = VoxelCoord::new(1, foot_y - 1, 0);
    let destination = VoxelCoord::new(1, foot_y, 0);
    set_generated_block_for_test(registries.world(), &mut state, ground, BLOCK_STATE_STONE);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        destination,
        BlockStateId::AIR,
    );
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        boards,
        Mass::from_milligrams(2_400_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(boards)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let direction = ViewDirection::new(600_000, -800_000, 0).unwrap();
    assert!(
        crate::world::raycast_player_block(&registries, &state, direction)
            .unwrap()
            .is_some()
    );
    let outcome = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::use_active(direction)),
    )
    .unwrap();
    assert!(
        matches!(
            outcome.secondary_action(),
            Some(SecondaryActionOutcome::StoragePlaced { definition, .. })
                if *definition == STORAGE_PRIMITIVE_FUELWOOD_RACK
        ),
        "terrain-directed boards did not place storage: {:?}",
        outcome.secondary_action()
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
fn boards_without_a_construction_target_can_fuel_the_local_fire() {
    use crate::content::{
        CAMPFIRE_BOARD_FUEL_MASS, CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY, ENERGY_STONE_RING_CAMPFIRE,
        FORM_LUMP,
    };
    use crate::energy::validate_assemble_energy_store;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let (registries, mut state, _) = generated_grounded_player_at(0, 0);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let logs = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_000_000),
        ),
        (boards, Mass::from_milligrams(750_000)),
        (logs, Mass::from_milligrams(1_000_000)),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(boards)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(0, 1_000_000, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction),
        Ok(None)
    );
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let structure_revision = state.structures().revision();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    for game in [&mut state, &mut replay] {
        let outcome = advance_control_tick_with_direct_input(&registries, game, input).unwrap();
        assert_eq!(
            outcome.secondary_action(),
            Some(&SecondaryActionOutcome::CombustionFuelAdded {
                store: fire,
                released: CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY,
            }),
        );
        let stock = game.inventory().get_stockpile(carried).unwrap();
        assert_eq!(
            stock.get_mass(boards),
            Mass::from_milligrams(750_000)
                .checked_sub(CAMPFIRE_BOARD_FUEL_MASS)
                .unwrap()
        );
        assert_eq!(stock.get_mass(logs), Mass::from_milligrams(1_000_000));
        assert_eq!(
            game.energy().get_store(fire).unwrap().stored(),
            CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY
        );
        assert_eq!(game.structures().revision(), structure_revision);
        assert!(game.player_work().active().is_none());
        assert!(game.logistics().pending_secondary_use().is_none());
        assert_eq!(
            calculate_matter_accounting(game).unwrap().total(),
            conserved
        );
        assert_eq!(
            crate::core::state::validate_loaded_state(&registries, game),
            Ok(())
        );
    }
    assert_eq!(state, replay);
}

#[test]
fn impossible_timber_use_rejects_on_input_tick_instead_of_queuing() {
    for form in [FORM_LOG, FORM_BOARD, FORM_HANDLE] {
        let (registries, mut state, _) = generated_grounded_player_at(0, 0);
        let commodity = CommodityKey::new(MATERIAL_WOOD, form);
        let carried = state.logistics().player().unwrap().carried_stockpile();
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            Mass::from_milligrams(6_500_000),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
        validate_set_active_selection(
            &registries,
            &state,
            Some(PlayerActiveSelection::material(commodity)),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let upward = ViewDirection::new(0, 1_000_000, 0).unwrap();
        assert_eq!(
            crate::world::raycast_player_block(&registries, &state, upward).unwrap(),
            None,
            "the aim must not hit a real world surface"
        );
        let outcome = advance_control_tick_with_direct_input(
            &registries,
            &mut state,
            PlayerDirectControlInput::NEUTRAL
                .with_secondary(SecondaryControlIntent::use_active(upward)),
        )
        .unwrap();
        assert_eq!(
            outcome.secondary_action(),
            Some(&SecondaryActionOutcome::NoStructuralPlacementTarget),
            "impossible timber placement must not reserve a future action for {form:?}"
        );
        assert!(state.logistics().pending_secondary_use().is_none());
        assert_eq!(
            crate::core::state::validate_loaded_state(&registries, &state),
            Ok(())
        );
    }
}

#[test]
fn side_wall_fire_refueling_uses_multiple_valid_timber_lots_without_placement_ambiguity() {
    use crate::content::{CAMPFIRE_FUEL_THERMAL_ENERGY, ENERGY_STONE_RING_CAMPFIRE, FORM_LUMP};
    use crate::energy::validate_assemble_energy_store;
    use crate::inventory::project_material_stacks;

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let wall = VoxelCoord::new(2, foot_y + 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(1, foot_y + 1, 0),
        BlockStateId::AIR,
    );
    set_generated_block_for_test(registries.world(), &mut state, wall, BLOCK_STATE_STONE);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    for temperature in [293_150, 303_150] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            timber,
            Mass::from_milligrams(500_000),
            Temperature::from_millikelvin(temperature),
        )
        .unwrap();
    }
    assert_eq!(
        project_material_stacks(&registries, &state, carried)
            .unwrap()
            .into_iter()
            .filter(|stack| stack.commodity() == timber)
            .count(),
        2
    );
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(timber)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let direction = ViewDirection::new(1_000_000, 0, 0).unwrap();
    let mut result = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::use_active(direction)),
    )
    .unwrap();
    assert_eq!(
        result.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        result = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(
        result.secondary_action(),
        Some(&SecondaryActionOutcome::CombustionFuelAdded {
            store: fire,
            released: CAMPFIRE_FUEL_THERMAL_ENERGY,
        })
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn pointed_supported_post_retains_priority_over_local_refueling() {
    use crate::content::{CAMPFIRE_FUEL_MASS, ENERGY_STONE_RING_CAMPFIRE, FORM_LUMP};
    use crate::energy::validate_assemble_energy_store;

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let ground = VoxelCoord::new(1, foot_y - 1, 0);
    set_generated_block_for_test(registries.world(), &mut state, ground, BLOCK_STATE_STONE);
    for y in foot_y..=foot_y + 1 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(1, y, 0),
            BlockStateId::AIR,
        );
    }
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        timber,
        Mass::from_milligrams(6_500_000)
            .checked_add(CAMPFIRE_FUEL_MASS)
            .unwrap(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(timber)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(600_000, -800_000, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction)
            .unwrap()
            .map(|target| (target.voxel(), target.face())),
        Some((ground, crate::spatial::CubeFace::Top))
    );
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    let first = advance_control_tick_with_direct_input(&registries, &mut state, input).unwrap();
    assert_eq!(
        first.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    let mut completed = first;
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        completed = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(matches!(
        completed.secondary_action(),
        Some(SecondaryActionOutcome::StructuralConstructionStarted(_))
    ));
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        Energy::ZERO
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
fn pointed_stone_column_does_not_fall_back_to_campfire() {
    use crate::content::{BasicStructuralMember, FORM_LUMP};

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y, 0);
    let floor = VoxelCoord::new(1, foot_y - 1, 0);
    set_generated_block_for_test(registries.world(), &mut state, floor, BLOCK_STATE_STONE);
    for y in foot_y..=foot_y + 1 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(1, y, 0),
            BlockStateId::AIR,
        );
    }
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        stone,
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(stone)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(600_000, -800_000, 0).unwrap();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    assert_eq!(
        project_pointed_stone_column_target(&registries, &state, direction),
        Some(destination)
    );
    let initial_inventory = state.inventory().clone();
    let mut short = state.clone();
    assert_eq!(
        advance_control_tick_with_direct_input(&registries, &mut short, input)
            .unwrap()
            .secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    let mut rejected = None;
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        rejected = advance_control_tick(&registries, &mut short)
            .unwrap()
            .secondary_action()
            .cloned();
    }
    assert!(
        matches!(
            rejected,
            Some(SecondaryActionOutcome::StructuralPlacementRejected(_))
        ),
        "{rejected:?}"
    );
    assert_eq!(short.inventory(), &initial_inventory);
    assert!(short.energy().stores().next().is_none());
    assert!(short.structures().elements().next().is_none());

    let needed = BasicStructuralMember::StoneColumn
        .required_mass(registries.materials())
        .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        stone,
        needed
            .checked_sub(Mass::from_milligrams(1_000_000))
            .unwrap(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    assert_eq!(
        advance_control_tick_with_direct_input(&registries, &mut state, input)
            .unwrap()
            .secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let mut blocked = state.clone();
    set_generated_block_for_test(
        registries.world(),
        &mut blocked,
        destination,
        BLOCK_STATE_STONE,
    );
    let mut completed = None;
    let mut invalidated = None;
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let receipt = advance_control_tick(&registries, &mut state).unwrap();
        assert_eq!(
            receipt,
            advance_control_tick(&registries, &mut replay).unwrap()
        );
        completed = receipt.secondary_action().cloned();
        invalidated = advance_control_tick(&registries, &mut blocked)
            .unwrap()
            .secondary_action()
            .cloned();
    }
    assert_eq!(state, replay);
    assert_eq!(
        invalidated,
        Some(SecondaryActionOutcome::BufferedContextChanged)
    );
    assert!(blocked.energy().stores().next().is_none());
    assert!(blocked.structures().elements().next().is_none());
    let Some(SecondaryActionOutcome::StructuralConstructionStarted(work)) = completed else {
        panic!("pointed column did not start: {completed:?}");
    };
    let member = state.structures().get_element(work.element()).unwrap();
    assert_eq!(member.bounds().min(), destination);
    assert_eq!(member.embodied_mass(), needed);
    assert!(state.energy().stores().next().is_none());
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
fn stone_and_timber_uprights_block_motion_and_support_real_landings() {
    use crate::content::BasicStructuralMember;
    for (kind, width) in [
        (BasicStructuralMember::StoneColumn, 54_772_256),
        (BasicStructuralMember::Post, 70_710_679),
    ] {
        exercise_upright_collision(kind, width);
    }
}

#[test]
fn oriented_timber_walls_block_motion_and_support_real_landings() {
    use crate::content::BasicStructuralMember;
    for (kind, width) in [
        (BasicStructuralMember::WallX, NANOMETERS_PER_VOXEL),
        (BasicStructuralMember::WallZ, 10_000_000),
    ] {
        exercise_upright_collision(kind, width);
    }
}

fn exercise_upright_collision(kind: crate::content::BasicStructuralMember, expected_width: i64) {
    use crate::content::STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER;
    use crate::inventory::project_material_stacks;
    use crate::logistics::{
        player_body_floor_structures, player_body_has_fixed_floor,
        player_body_stands_above_structure,
    };
    use crate::structural::validate_start_player_structural_dismantling;

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y, 0);
    for x in 0..=2 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, foot_y - 1, 0),
            BLOCK_STATE_STONE,
        );
        for y in foot_y..=foot_y + 3 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 0),
                BlockStateId::AIR,
            );
        }
    }
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let mass = kind.required_mass(registries.materials()).unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        kind.commodity(),
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let placement = if kind.is_wall() {
        validate_start_player_oriented_member_at(&registries, &state, &stack, destination, kind)
    } else {
        validate_start_player_member_at(&registries, &state, &stack, destination)
    };
    let work = placement.unwrap().commit(&mut state).unwrap();
    let id = work.element();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let member = state.structures().get_element(id).unwrap();
    let [(low, high), _] = member.partial_horizontal_offsets().unwrap();
    assert_eq!(high - low, expected_width);
    let width = registries
        .survival()
        .physiology()
        .locomotion()
        .body_width()
        .micrometers() as i64
        * 1000;
    let contact = NANOMETERS_PER_VOXEL + low - (width - width / 2);
    let input = PlayerDirectControlInput::new(PlayerControlInput::new(
        HorizontalControlInput::new(1_000_000, 0).unwrap(),
    ));
    for _ in 0..40 {
        let _ = advance_control_tick_with_direct_input(&registries, &mut state, input).unwrap();
    }
    assert_eq!(
        state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position()
            .x_nanometers(),
        contact
    );
    assert!(!crate::logistics::project_player_standing_space(
        &registries,
        &state,
        destination
    ));
    // Isolate the vertical contact from horizontal jump timing using the
    // existing controlled body-position fixture. Gravity and landing still
    // execute through the ordinary control-rate owner.
    crate::logistics::relocate_player_for_test(&mut state, VoxelCoord::new(1, foot_y + 2, 0));
    assert!(!player_body_has_fixed_floor(&registries, &state));
    for _ in 0..60 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
        if player_body_floor_structures(&registries, &state).contains(&id)
            && player_body_has_fixed_floor(&registries, &state)
        {
            break;
        }
    }
    assert!(player_body_stands_above_structure(&registries, &state, id));
    assert!(player_body_has_fixed_floor(&registries, &state));
    assert_eq!(
        state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position()
            .y_nanometers(),
        (foot_y + 1) * NANOMETERS_PER_VOXEL
    );
    // Settle horizontal momentum with neutral input before admitting work.
    for _ in 0..20 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(player_body_has_fixed_floor(&registries, &state));
    assert!(player_body_floor_structures(&registries, &state).contains(&id));
    while !state.control_tick().is_simulation_boundary() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    let recovery = validate_start_player_structural_dismantling(
        &registries,
        &state,
        id,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    while state.tick().value() + 1 < recovery.completes_at().value() {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    let before_removal = state.clone();
    assert_eq!(
        advance_tick(&registries, &mut state),
        Err(TickError::ControlSteppingRequired {
            current: before_removal.control_tick()
        })
    );
    assert_eq!(state, before_removal);
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(state.structures().get_element(id).is_none());
    assert!(
        state
            .logistics()
            .player()
            .unwrap()
            .body()
            .vertical_velocity()
            .nanometers_per_second()
            < 0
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
fn pointed_embodied_support_takes_priority_over_local_fire() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS,
        ENERGY_STONE_RING_CAMPFIRE, FORM_LUMP, STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::energy::validate_assemble_energy_store;
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
        validate_activate_structural_element,
    };

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y + 1, 0);
    let support_cell = VoxelCoord::new(2, foot_y + 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(2, foot_y, 0),
        BLOCK_STATE_STONE,
    );
    for cell in [destination, support_cell] {
        set_generated_block_for_test(registries.world(), &mut state, cell, BlockStateId::AIR);
    }
    let support = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(support_cell, VoxelCoord::new(3, foot_y + 2, 1)).unwrap(),
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap(),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(&registries, &mut state, support, FORM_BOARD);
    let _ = validate_activate_structural_element(&registries, &state, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        timber,
        Mass::from_milligrams(6_500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(timber)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(1_000_000, 0, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction),
        Ok(None)
    );
    assert_eq!(
        project_pointed_structural_break_target(&registries, &state, direction),
        Ok(Some(support))
    );
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    let first = advance_control_tick_with_direct_input(&registries, &mut state, input).unwrap();
    assert_eq!(
        first.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    let mut outcome = first;
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        outcome = advance_control_tick(&registries, &mut state).unwrap();
    }
    let Some(SecondaryActionOutcome::StructuralConstructionStarted(work)) =
        outcome.secondary_action()
    else {
        panic!(
            "expected supported post, got {:?}",
            outcome.secondary_action()
        );
    };
    assert_eq!(
        state
            .structures()
            .get_element(work.element())
            .unwrap()
            .bounds()
            .min(),
        destination
    );
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn explicit_supported_timber_distinguishes_slender_and_full_footprint_occupancy() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::inventory::project_material_stacks;
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
        validate_activate_structural_element,
    };

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let destination = VoxelCoord::new(1, foot_y + 1, 0);
    let support_cell = VoxelCoord::new(2, foot_y + 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(2, foot_y, 0),
        BLOCK_STATE_STONE,
    );
    for cell in [destination, support_cell] {
        set_generated_block_for_test(registries.world(), &mut state, cell, BlockStateId::AIR);
    }
    let support = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(support_cell, VoxelCoord::new(3, foot_y + 2, 1)).unwrap(),
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap(),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(&registries, &mut state, support, FORM_BOARD);
    let _ = validate_activate_structural_element(&registries, &state, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(destination.x(), destination.y() - 1, destination.z()),
        BLOCK_STATE_STONE,
    );
    let drop = insert_surface_resource_for_test(
        &registries,
        &mut state,
        SurfaceResourceSpec::new(
            SurfaceResourceKind::Drop,
            destination,
            CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
            Mass::from_milligrams(50_000),
            Temperature::from_millikelvin(293_150),
            MaterialComposition::pure(MATERIAL_STONE),
        )
        .unwrap(),
    )
    .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    for form in [FORM_BOARD, FORM_LOG] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            CommodityKey::new(MATERIAL_WOOD, form),
            Mass::from_milligrams(6_500_000),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let stacks = project_material_stacks(&registries, &state, carried).unwrap();
    let board = stacks
        .iter()
        .find(|stack| stack.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_BOARD))
        .unwrap();
    let log = stacks
        .iter()
        .find(|stack| stack.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
        .unwrap();
    let before = state.clone();
    assert!(matches!(
        crate::simulation::validate_start_player_member_at(
            &registries, &state, board, destination
        ),
        Err(SecondaryActionOutcome::StructuralPlacementLocationOccupied { position }) if position == destination
    ));
    assert_eq!(state, before);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let work =
        crate::simulation::validate_start_player_member_at(&registries, &state, log, destination)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        state
            .structures()
            .get_element(work.element())
            .unwrap()
            .bounds()
            .min(),
        destination
    );
    assert_eq!(
        state.surface().get(drop).unwrap().remaining_mass(),
        Mass::from_milligrams(50_000)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn direct_timber_post_can_share_a_cell_with_loose_matter() {
    for occupied in [false, true] {
        let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
        let ground = VoxelCoord::new(1, foot_y - 1, 0);
        let destination = VoxelCoord::new(1, foot_y, 0);
        set_generated_block_for_test(registries.world(), &mut state, ground, BLOCK_STATE_STONE);
        for y in foot_y..=foot_y + 1 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(1, y, 0),
                BlockStateId::AIR,
            );
        }
        let loose = occupied.then(|| {
            let spec = SurfaceResourceSpec::new(
                SurfaceResourceKind::Drop,
                destination,
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(50_000),
                Temperature::from_millikelvin(293_150),
                MaterialComposition::pure(MATERIAL_STONE),
            )
            .unwrap();
            insert_surface_resource_for_test(&registries, &mut state, spec).unwrap()
        });
        let carried = state.logistics().player().unwrap().carried_stockpile();
        let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            timber,
            Mass::from_milligrams(6_500_000),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
        validate_set_active_selection(
            &registries,
            &state,
            Some(PlayerActiveSelection::material(timber)),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let direction = ViewDirection::new(600_000, -800_000, 0).unwrap();
        assert_eq!(
            crate::world::raycast_player_block(&registries, &state, direction)
                .unwrap()
                .map(|target| (target.voxel(), target.face())),
            Some((ground, crate::spatial::CubeFace::Top))
        );
        let matter_before = calculate_matter_accounting(&state).unwrap().total();
        let surface_before = state.surface().clone();
        let mut outcome = advance_control_tick_with_direct_input(
            &registries,
            &mut state,
            PlayerDirectControlInput::NEUTRAL
                .with_secondary(SecondaryControlIntent::use_active(direction)),
        )
        .unwrap();
        assert_eq!(
            outcome.secondary_action(),
            Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
        );
        for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
            outcome = advance_control_tick(&registries, &mut state).unwrap();
        }
        assert!(
            matches!(
                outcome.secondary_action(),
                Some(SecondaryActionOutcome::StructuralConstructionStarted(_))
            ),
            "slender post did not start construction: {:?}",
            outcome.secondary_action()
        );
        assert_eq!(state.surface(), &surface_before);
        if let Some(resource) = loose {
            assert_eq!(
                state.surface().get(resource).unwrap().remaining_mass(),
                Mass::from_milligrams(50_000)
            );
        }
        assert_eq!(
            calculate_matter_accounting(&state).unwrap().total(),
            matter_before
        );
        assert_eq!(
            crate::core::state::validate_loaded_state(&registries, &state),
            Ok(())
        );
    }
}

#[test]
fn inert_blueprint_does_not_block_pointed_grounded_post_construction() {
    use crate::core::quantity::{Area, Length};
    use crate::core::state::validate_loaded_state;
    use crate::spatial::VoxelBounds;
    use crate::structural::{StructuralElementGeometry, add_structural_element};

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let planned_position = VoxelCoord::new(1, foot_y, 0);
    let terrain_target = VoxelCoord::new(1, foot_y - 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        planned_position,
        BlockStateId::AIR,
    );
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        terrain_target,
        BLOCK_STATE_STONE,
    );
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(1, foot_y + 1, 0),
        BlockStateId::AIR,
    );
    let blueprint = add_structural_element(
        &registries,
        &mut state,
        crate::content::STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(planned_position, VoxelCoord::new(2, foot_y + 1, 1)).unwrap(),
            Length::from_micrometers(2_000_000),
            Area::from_square_millimeters(5_000),
        )
        .unwrap(),
        true,
    )
    .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let commodity = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        Mass::from_milligrams(6_500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(commodity)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(600_000, -800_000, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction)
            .unwrap()
            .map(|target| (target.voxel(), target.face())),
        Some((terrain_target, crate::spatial::CubeFace::Top))
    );
    let before_mass = calculate_matter_accounting(&state).unwrap().total();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    let mut response =
        advance_control_tick_with_direct_input(&registries, &mut state, input).unwrap();
    assert_eq!(
        response.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        response = advance_control_tick(&registries, &mut state).unwrap();
    }
    let work = match response.secondary_action() {
        Some(SecondaryActionOutcome::StructuralConstructionStarted(work)) => *work,
        other => panic!("pointed terrain placement was obstructed by an inert plan: {other:?}"),
    };
    assert_ne!(work.element(), blueprint);
    assert!(
        state
            .structures()
            .get_element(blueprint)
            .unwrap()
            .embodied_material()
            .is_empty()
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        before_mass
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn impossible_side_wall_post_does_not_shadow_an_existing_local_fire() {
    use crate::content::{
        CAMPFIRE_FUEL_MASS, CAMPFIRE_FUEL_THERMAL_ENERGY, ENERGY_STONE_RING_CAMPFIRE, FORM_LUMP,
    };
    use crate::energy::validate_assemble_energy_store;

    let (registries, mut state, foot_y) = generated_grounded_player_at(0, 0);
    let wall = VoxelCoord::new(2, foot_y + 1, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(1, foot_y + 1, 0),
        BlockStateId::AIR,
    );
    set_generated_block_for_test(registries.world(), &mut state, wall, BLOCK_STATE_STONE);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        Energy::ZERO
    );
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        timber,
        CAMPFIRE_FUEL_MASS,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(timber)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();

    let direction = ViewDirection::new(1_000_000, 0, 0).unwrap();
    assert_eq!(
        crate::world::raycast_player_block(&registries, &state, direction)
            .unwrap()
            .map(|target| (target.voxel(), target.face())),
        Some((wall, crate::spatial::CubeFace::West))
    );
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let input = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    let mut outcome =
        advance_control_tick_with_direct_input(&registries, &mut state, input).unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    assert_eq!(
        outcome,
        advance_control_tick_with_direct_input(&registries, &mut replay, input).unwrap()
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        outcome = advance_control_tick(&registries, &mut state).unwrap();
        assert_eq!(
            outcome,
            advance_control_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::CombustionFuelAdded {
            store: fire,
            released: CAMPFIRE_FUEL_THERMAL_ENERGY,
        })
    );
    assert_eq!(
        state.energy().get_store(fire).unwrap().stored(),
        CAMPFIRE_FUEL_THERMAL_ENERGY
    );
    assert_eq!(state, replay);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}
