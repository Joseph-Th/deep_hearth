//! Verify ordinary assembly, finite work, custody, and deterministic continuation.

use super::*;
use crate::content::{
    BLOCK_STATE_STONE, ENERGY_ELECTRICAL_BUFFER, ENERGY_MECHANICAL_SMALL_DRIVE, build_registries,
};
use crate::core::state::validate_loaded_state;
use crate::equipment::validate_assemble_equipment;
use crate::inventory::StockpileId;
use crate::inventory::deposit_lot_for_test;
use crate::logistics::{
    place_energy_store_for_fixture, relocate_player_for_test, validate_pickup_equipment,
};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_control_tick;
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk,
};

use super::super::{
    add_energy_store_with_initial_for_fixture, calculate_explicit_energy_accounting,
};

const SITE: VoxelCoord = VoxelCoord::new(8, 40, 8);
const NEAR: VoxelCoord = VoxelCoord::new(9, 40, 8);

fn next_flows(registries: &Registries, state: &mut AppState) -> Vec<ConversionFlow> {
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick(registries, state).unwrap();
        if let Some(slow) = outcome.simulation() {
            return slow.conversion_flows().to_vec();
        }
    }
    panic!("expected simulation boundary");
}

#[test]
fn conversion_exactly_inverts_quantized_loss_without_overdrawing() {
    assert_eq!(bounded_conversion(ConversionKind::Dynamo, 0, 100), None);
    assert_eq!(bounded_conversion(ConversionKind::Dynamo, 100, 0), None);
    assert_eq!(bounded_conversion(ConversionKind::Dynamo, 1, 100), None);
    assert_eq!(
        bounded_conversion(ConversionKind::Dynamo, 4, 100),
        Some((4, 3))
    );
    assert_eq!(
        bounded_conversion(ConversionKind::Dynamo, 4, 1),
        Some((2, 1))
    );
    assert_eq!(
        bounded_conversion(ConversionKind::Dynamo, u128::MAX, 1),
        Some((2, 1))
    );
    for input in 0..100 {
        for cap in 0..100 {
            if let Some((draw, delivery)) = bounded_conversion(ConversionKind::Dynamo, input, cap) {
                assert!(draw <= input && delivery <= cap);
                assert_eq!(delivery, draw * 3 / 4);
                assert!((draw - 1) * 3 / 4 < delivery);
            }
        }
    }
}

fn converter_world() -> (Registries, AppState) {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0xD1A0_2026),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for x in [8, 9] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, 39, 8),
            BLOCK_STATE_STONE,
        );
        for y in 40..=42 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 8),
                BlockStateId::AIR,
            );
        }
    }
    (registries, state)
}

#[test]
fn assembled_dynamo_converts_real_work_with_exact_capacity_loss_and_save_replay() {
    let (registries, mut state) = converter_world();
    let initial_charge = Energy::from_nanojoules(1_000_000_000_000);
    let capacity = registries
        .energy()
        .get_store(ENERGY_ELECTRICAL_BUFFER)
        .unwrap()
        .capacity();
    let initial_sink = capacity
        .checked_sub(Energy::from_nanojoules(405_000_000_001))
        .unwrap();
    let source = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        initial_charge,
    )
    .unwrap();
    let destination = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        initial_sink,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, source, SITE);
    place_energy_store_for_fixture(&mut state, destination, SITE);
    let pack = validate_admit_player(&registries, &state, SITE)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let definition = registries
        .equipment()
        .get_equipment(EQUIPMENT_SHAFT_DYNAMO)
        .unwrap();
    for input in definition.assembly_profile().unwrap().inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            pack,
            input.commodity(),
            input.mass(),
            crate::core::quantity::Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let dynamo = validate_assemble_equipment(&registries, &state, EQUIPMENT_SHAFT_DYNAMO, pack)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    let expected = ConversionFlow {
        machine: dynamo,
        kind: ConversionKind::Dynamo,
        source,
        destination,
        drawn: Energy::from_nanojoules(540_000_000_000),
        delivered: Energy::from_nanojoules(405_000_000_000),
    };
    let initial = state.clone();
    assert_eq!(
        player_conversion_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert_eq!(initial, state);
    let mut away = state.clone();
    relocate_player_for_test(&mut away, NEAR);
    assert!(player_conversion_status(&registries, &away).is_empty());
    assert_eq!(next_flows(&registries, &mut away), vec![expected]);
    let mut disconnected = state.clone();
    validate_pickup_equipment(&registries, &disconnected, dynamo)
        .unwrap()
        .commit(&mut disconnected)
        .unwrap();
    assert!(next_flows(&registries, &mut disconnected).is_empty());
    assert_eq!(
        disconnected.energy().get_store(source).unwrap().stored(),
        initial_charge
    );
    let stored = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .stored();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);
    assert_eq!(next_flows(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    let last = ConversionFlow {
        drawn: Energy::from_nanojoules(2),
        delivered: Energy::from_nanojoules(1),
        ..expected
    };
    assert_eq!(next_flows(&registries, &mut state), vec![last]);
    assert!(next_flows(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(destination).unwrap().stored(),
        capacity
    );
    assert_eq!(
        state.energy().get_store(source).unwrap().stored(),
        initial_charge
            .checked_sub(expected.drawn)
            .unwrap()
            .checked_sub(last.drawn)
            .unwrap()
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .stored(),
        stored
            .checked_sub(expected.lost())
            .unwrap()
            .checked_sub(last.lost())
            .unwrap()
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(dynamo)
            .unwrap()
            .condition()
            .parts_per_million(),
        999_998
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
fn build_converter(
    registries: &Registries,
    state: &mut AppState,
    pack: StockpileId,
    definition: EquipmentDefinitionId,
) -> EquipmentId {
    for input in registries
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .inputs()
    {
        deposit_lot_for_test(
            registries,
            state,
            pack,
            input.commodity(),
            input.mass(),
            crate::core::quantity::Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let matter = calculate_matter_accounting(state).unwrap().total();
    let machine = validate_assemble_equipment(registries, state, definition, pack)
        .unwrap()
        .commit(state)
        .unwrap();
    assert_eq!(calculate_matter_accounting(state).unwrap().total(), matter);
    machine
}

#[test]
fn motor_respects_receiver_input_limit_and_opposed_converter_interlock() {
    let (registries, mut state) = converter_world();
    let initial = Energy::from_nanojoules(500_000_000_000);
    let source = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        initial,
    )
    .unwrap();
    let destination = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::ZERO,
    )
    .unwrap();
    for id in [source, destination] {
        place_energy_store_for_fixture(&mut state, id, SITE);
    }
    let pack = validate_admit_player(&registries, &state, SITE)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let motor = build_converter(&registries, &mut state, pack, EQUIPMENT_SHAFT_MOTOR);
    let dynamo = build_converter(&registries, &mut state, pack, EQUIPMENT_SHAFT_DYNAMO);
    let statuses = player_conversion_status(&registries, &state);
    assert_eq!(statuses.len(), 2);
    assert!(
        statuses
            .iter()
            .all(|status| status.flow.is_none() && status.readiness.contains("opposed"))
    );
    assert!(next_flows(&registries, &mut state).is_empty());
    assert_eq!(state.energy().get_store(source).unwrap().stored(), initial);
    assert_eq!(
        state.energy().get_store(destination).unwrap().stored(),
        Energy::ZERO
    );
    use crate::equipment::{MachineClutchError, validate_machine_clutch};
    let before = state.clone();
    let mut remote = state.clone();
    relocate_player_for_test(&mut remote, NEAR);
    assert!(matches!(
        validate_machine_clutch(&registries, &remote, dynamo, true),
        Err(MachineClutchError::NotLocalMachine)
    ));
    let stale = validate_machine_clutch(&registries, &state, dynamo, true).unwrap();
    validate_machine_clutch(&registries, &state, dynamo, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(stale.commit(&mut state), Err(MachineClutchError::Stale));
    assert!(matches!(
        validate_machine_clutch(&registries, &state, dynamo, true),
        Err(MachineClutchError::Unchanged)
    ));
    assert_eq!(state.energy(), before.energy());
    assert_eq!(
        state.equipment().get_equipment(dynamo).unwrap().condition(),
        before
            .equipment()
            .get_equipment(dynamo)
            .unwrap()
            .condition()
    );
    assert_eq!(state.logistics(), before.logistics());
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        calculate_matter_accounting(&before).unwrap().total()
    );
    let mut interlocked = state.clone();
    validate_machine_clutch(&registries, &interlocked, dynamo, false)
        .unwrap()
        .commit(&mut interlocked)
        .unwrap();
    assert!(next_flows(&registries, &mut interlocked).is_empty());
    assert_eq!(
        interlocked.energy().get_store(source).unwrap().stored(),
        initial
    );

    let mut paused = state.clone();
    validate_machine_clutch(&registries, &paused, motor, true)
        .unwrap()
        .commit(&mut paused)
        .unwrap();
    assert!(next_flows(&registries, &mut paused).is_empty());
    assert_eq!(paused.energy().get_store(source).unwrap().stored(), initial);
    assert_eq!(
        paused.equipment().get_equipment(motor).unwrap().condition(),
        Condition::PRISTINE
    );

    let expected = ConversionFlow {
        machine: motor,
        kind: ConversionKind::Motor,
        source,
        destination,
        drawn: Energy::from_nanojoules(225_000_000_000),
        delivered: Energy::from_nanojoules(180_000_000_000),
    };
    let before = state.clone();
    assert_eq!(
        player_conversion_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert_eq!(before, state);
    assert!(
        player_conversion_status(&registries, &state)
            .iter()
            .any(|status| status.machine == dynamo
                && status.flow.is_none()
                && status.readiness == "clutch disengaged")
    );
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert!(
        replay
            .equipment()
            .get_equipment(dynamo)
            .unwrap()
            .clutch_disengaged()
    );
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);
    assert_eq!(next_flows(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);
    let last = ConversionFlow {
        drawn: Energy::from_nanojoules(50_000_000_000),
        delivered: Energy::from_nanojoules(40_000_000_000),
        ..expected
    };
    assert_eq!(next_flows(&registries, &mut state), vec![last]);
    assert!(next_flows(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(source).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        state.energy().get_store(destination).unwrap().stored(),
        Energy::from_nanojoules(400_000_000_000)
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(motor)
            .unwrap()
            .condition()
            .parts_per_million(),
        999_997
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn motor_charges_larger_bank_instead_of_refilling_small_flywheel_loss() {
    use crate::content::{
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE, ENERGY_TIMBER_FRAME_FLYWHEEL_BANK,
    };

    let (registries, mut state) = converter_world();
    let initial = Energy::from_nanojoules(5_000_000_000_000);
    let small_definition = registries
        .energy()
        .get_store(ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE)
        .unwrap();
    let small_capacity = small_definition.capacity();
    let small_loss = integrate_power_or_saturate(
        small_definition.passive_dissipation_power(),
        TickSpan::new(1),
        registries.core().physical_tick_duration(),
    );
    let source = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        initial,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, source, SITE);
    let pack = validate_admit_player(&registries, &state, SITE)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let assemble = |state: &mut AppState, definition| {
        for input in registries
            .energy()
            .get_store(definition)
            .unwrap()
            .assembly_profile()
            .unwrap()
            .inputs()
        {
            deposit_lot_for_test(
                &registries,
                state,
                pack,
                input.commodity(),
                input.mass(),
                crate::core::quantity::Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
        super::super::validate_assemble_energy_store(&registries, state, definition, pack)
            .unwrap()
            .commit(state)
            .unwrap()
    };
    let small = assemble(&mut state, ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE);
    let motor = build_converter(&registries, &mut state, pack, EQUIPMENT_SHAFT_MOTOR);
    for _ in 0..2 {
        assert_eq!(next_flows(&registries, &mut state)[0].destination, small);
    }
    assert_eq!(
        state.energy().get_store(small).unwrap().stored(),
        small_capacity
    );
    let bank = assemble(&mut state, ENERGY_TIMBER_FRAME_FLYWHEEL_BANK);
    let other_bank = assemble(&mut state, ENERGY_TIMBER_FRAME_FLYWHEEL_BANK);
    let initial = state.energy().get_store(source).unwrap().stored();
    let expected = ConversionFlow {
        machine: motor,
        kind: ConversionKind::Motor,
        source,
        destination: bank,
        drawn: Energy::from_nanojoules(675_000_000_000),
        delivered: Energy::from_nanojoules(540_000_000_000),
    };
    let before = state.clone();
    assert_eq!(
        player_conversion_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert_eq!(state, before);
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);
    assert_eq!(next_flows(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    assert_eq!(
        state.energy().get_store(small).unwrap().stored(),
        small_capacity.checked_sub(small_loss).unwrap()
    );
    assert_eq!(
        state.energy().get_store(bank).unwrap().stored(),
        expected.delivered
    );
    assert_eq!(
        state.energy().get_store(other_bank).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        state.energy().get_store(source).unwrap().stored(),
        initial.checked_sub(expected.drawn).unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        calculate_matter_accounting(&before).unwrap().total()
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn motor_and_dynamo_round_trip_cannot_amplify_work() {
    for draw in 0..1000 {
        let Some((_, mechanical)) = bounded_conversion(ConversionKind::Motor, draw, u128::MAX)
        else {
            continue;
        };
        if let Some((_, electrical)) =
            bounded_conversion(ConversionKind::Dynamo, mechanical, u128::MAX)
        {
            assert!(electrical < draw);
            assert!(electrical <= draw * 3 / 5);
        }
    }
}
