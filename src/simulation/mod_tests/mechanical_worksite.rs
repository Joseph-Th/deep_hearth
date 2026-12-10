//! Material-built workshop power path through ordinary pointed construction.

#[path = "mechanical_worksite_processing.rs"]
mod processing;
#[path = "mechanical_worksite_real.rs"]
mod real;
#[path = "mechanical_worksite_shaft.rs"]
mod shaft;

use super::*;
use crate::content::{
    ENERGY_MECHANICAL_LARGE_DRIVE, ENERGY_MECHANICAL_SMALL_DRIVE, ENERGY_STONE_FLYWHEEL_DRIVE,
    EQUIPMENT_STONE_HAND_CRANK, FORM_HANDLE, MANUAL_POWER_HAND_CRANK,
    STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER, STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
};
use crate::core::quantity::Mass;
use crate::core::quantity::{Area, Length};
use crate::energy::{
    EnergyStoreId, add_energy_store_with_initial_for_fixture, validate_assemble_energy_store,
};
use crate::equipment::{EquipmentDefinitionId, EquipmentId, validate_assemble_equipment};
use crate::inventory::{
    add_solid_stockpile_for_test, deposit_lot_for_test, project_material_stacks,
};
use crate::labor::{ManualPowerRequest, PlayerWork, validate_start_manual_power};
use crate::logistics::{
    PlayerActiveSelection, place_energy_store_for_fixture, validate_set_active_selection,
};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::spatial::VoxelBounds;
use crate::structural::{
    GroundedStructuralElementPlan, StructuralElementGeometry, StructuralLifecycle,
    validate_start_player_grounded_structural_construction_from_stack,
};

fn assemble_from_materials(
    registries: &Registries,
    state: &mut AppState,
    definition: crate::energy::EnergyStoreDefinitionId,
) -> EnergyStoreId {
    let profile = registries
        .energy()
        .get_store(definition)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let stockpile = add_solid_stockpile_for_test(state, profile.input_mass()).unwrap();
    for input in profile.inputs() {
        deposit_lot_for_test(
            registries,
            state,
            stockpile,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_assemble_energy_store(registries, state, definition, stockpile)
        .unwrap()
        .commit(state)
        .unwrap()
}

fn assemble_crank(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let definition: EquipmentDefinitionId = EQUIPMENT_STONE_HAND_CRANK;
    let profile = registries
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let stockpile = add_solid_stockpile_for_test(state, profile.input_mass()).unwrap();
    for input in profile.inputs() {
        deposit_lot_for_test(
            registries,
            state,
            stockpile,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_assemble_equipment(registries, state, definition, stockpile)
        .unwrap()
        .commit(state)
        .unwrap()
}

fn test_worksite(
    real_flywheels: bool,
) -> (
    Registries,
    AppState,
    EnergyStoreId,
    EnergyStoreId,
    VoxelCoord,
    Option<EquipmentId>,
) {
    test_worksite_with_distance(real_flywheels, 2)
}

fn test_worksite_with_distance(
    real_flywheels: bool,
    distance: i64,
) -> (
    Registries,
    AppState,
    EnergyStoreId,
    EnergyStoreId,
    VoxelCoord,
    Option<EquipmentId>,
) {
    test_worksite_with_initial_energy(real_flywheels, distance, None)
}

fn test_worksite_with_initial_energy(
    real_flywheels: bool,
    distance: i64,
    initial_energy: Option<(Energy, Energy)>,
) -> (
    Registries,
    AppState,
    EnergyStoreId,
    EnergyStoreId,
    VoxelCoord,
    Option<EquipmentId>,
) {
    test_worksite_with_stores(
        real_flywheels,
        distance,
        initial_energy,
        (ENERGY_MECHANICAL_SMALL_DRIVE, ENERGY_MECHANICAL_LARGE_DRIVE),
    )
}

fn test_worksite_with_stores(
    real_flywheels: bool,
    distance: i64,
    initial_energy: Option<(Energy, Energy)>,
    definitions: (
        crate::energy::EnergyStoreDefinitionId,
        crate::energy::EnergyStoreDefinitionId,
    ),
) -> (
    Registries,
    AppState,
    EnergyStoreId,
    EnergyStoreId,
    VoxelCoord,
    Option<EquipmentId>,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x5152_4D45),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|y| {
            state
                .world()
                .block_at(VoxelCoord::new(1, *y, 0))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let player_y = surface_y + 1;
    let source_position = VoxelCoord::new(0, player_y, 2);
    let dest_position = VoxelCoord::new(distance, player_y, 2);
    let roller_position = VoxelCoord::new(1, player_y, 2);
    for x in 0..=distance {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, player_y - 1, 2),
            BLOCK_STATE_STONE,
        );
        for y in player_y..=player_y + 2 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 2),
                BlockStateId::AIR,
            );
        }
    }
    let (source, destination, crank) = if real_flywheels {
        (
            assemble_from_materials(&registries, &mut state, ENERGY_STONE_FLYWHEEL_DRIVE),
            assemble_from_materials(&registries, &mut state, ENERGY_STONE_FLYWHEEL_DRIVE),
            Some(assemble_crank(&registries, &mut state)),
        )
    } else {
        let (source_stored, destination_stored) =
            initial_energy.unwrap_or((Energy::from_nanojoules(100_000_000_000), Energy::ZERO));
        (
            add_energy_store_with_initial_for_fixture(
                &registries,
                &mut state,
                definitions.0,
                source_stored,
            )
            .unwrap(),
            add_energy_store_with_initial_for_fixture(
                &registries,
                &mut state,
                definitions.1,
                destination_stored,
            )
            .unwrap(),
            None,
        )
    };
    place_energy_store_for_fixture(&mut state, source, source_position);
    place_energy_store_for_fixture(&mut state, destination, dest_position);
    if let Some(crank) = crank {
        crate::logistics::place_equipment_for_fixture(&mut state, crank, source_position);
    }
    let spawn = if real_flywheels {
        source_position
    } else {
        VoxelCoord::new(1, player_y, 0)
    };
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    (
        registries,
        state,
        source,
        destination,
        roller_position,
        crank,
    )
}

fn check_pointed_conductor_control(
    registries: &Registries,
    initial: &AppState,
    id: crate::structural::StructuralElementId,
    direction: ViewDirection,
) {
    let mut state = initial.clone();
    validate_set_active_selection(registries, &state, None)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let press = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::use_active(direction));
    let hold = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::RepeatActive { direction });
    let energy = state.energy().clone();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let outcome = advance_control_tick_with_direct_input(registries, &mut state, press).unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::ConductorSwitchChanged {
            element: id,
            open: true
        })
    );
    let revision = state.structures().revision();
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick_with_direct_input(registries, &mut state, hold).unwrap();
        assert_eq!(outcome.secondary_action(), None);
        if let Some(slow) = outcome.simulation() {
            assert!(slow.electrical_transmissions().is_empty());
        }
    }
    assert_eq!(state.structures().revision(), revision);
    assert_eq!(state.energy(), &energy);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    let saved = serde_json::to_vec(&SaveEnvelope::new(registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(registries)
        .unwrap();
    for branch in [&mut state, &mut replay] {
        let outcome = advance_control_tick_with_direct_input(registries, branch, press).unwrap();
        assert_eq!(
            outcome.secondary_action(),
            Some(&SecondaryActionOutcome::ConductorSwitchChanged {
                element: id,
                open: false
            })
        );
    }
    assert_eq!(state, replay);
}

#[test]
fn ordinary_copper_conductor_transfers_electrical_charge_and_disconnects() {
    use crate::content::{
        ENERGY_ELECTRICAL_BUFFER, FORM_ELECTRICAL_WINDING, MATERIAL_COPPER,
        STRUCTURAL_PROFILE_COPPER_CONDUCTOR,
    };
    use crate::energy::EnergyCarrier;

    let (registries, mut state, source, destination, position, _) = test_worksite_with_stores(
        false,
        2,
        Some((Energy::from_nanojoules(100_000_000_000_000), Energy::ZERO)),
        (ENERGY_ELECTRICAL_BUFFER, ENERGY_ELECTRICAL_BUFFER),
    );
    let winding = CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        winding,
        Mass::from_milligrams(60_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let baseline = calculate_matter_accounting(&state).unwrap().total();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(winding)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(0, -600_000, 800_000).unwrap();
    let first = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::use_active(direction)),
    )
    .unwrap();
    assert_eq!(
        first.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let step = advance_control_tick(&registries, &mut state).unwrap();
        if let Some(slow) = step.simulation() {
            assert!(slow.electrical_transmissions().is_empty());
        }
    }
    let work = match state.player_work().active() {
        Some(PlayerWork::StructuralConstruction { work }) => work,
        other => panic!("winding did not start conductor construction: {other:?}"),
    };
    while state.tick() < work.completes_at() {
        for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
            let step = advance_control_tick(&registries, &mut state).unwrap();
            if let Some(slow) = step.simulation() {
                assert!(slow.electrical_transmissions().is_empty());
            }
        }
    }
    let conductor = state
        .structures()
        .elements()
        .find(|member| member.profile() == STRUCTURAL_PROFILE_COPPER_CONDUCTOR)
        .unwrap();
    let id = conductor.id();
    assert_eq!(conductor.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(conductor.bounds().min(), position);
    assert_eq!(conductor.embodied_mass(), Mass::from_milligrams(53_760));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(winding),
        Mass::from_milligrams(6_240)
    );

    use crate::structural::{
        MemberControlError, validate_channel_gate_change, validate_conductor_switch_change,
    };
    assert!(conductor.has_conductor_switch());
    assert!(!conductor.conductor_switch_open());
    check_pointed_conductor_control(&registries, &state, id, direction);
    assert_eq!(
        validate_channel_gate_change(&registries, &state, id, true).err(),
        Some(MemberControlError::NotUsableChannel)
    );
    let before_switch = state.clone();
    let open = validate_conductor_switch_change(&registries, &state, id, true).unwrap();
    let stale = validate_conductor_switch_change(&registries, &state, id, true).unwrap();
    assert_eq!(state, before_switch);
    open.commit(&mut state).unwrap();
    assert_eq!(
        state.structures().revision(),
        before_switch.structures().revision() + 1
    );
    assert_eq!(stale.commit(&mut state), Err(MemberControlError::Stale));
    assert_eq!(
        validate_conductor_switch_change(&registries, &state, id, true).err(),
        Some(MemberControlError::Unchanged)
    );
    assert!(
        state
            .structures()
            .get_element(id)
            .unwrap()
            .conductor_switch_open()
    );
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, replay);
    let isolated_energy = state.energy().clone();
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        let step = advance_control_tick(&registries, &mut state).unwrap();
        let replay_step = advance_control_tick(&registries, &mut replay).unwrap();
        assert_eq!(step.simulation(), replay_step.simulation());
        if let Some(slow) = step.simulation() {
            assert!(slow.electrical_transmissions().is_empty());
        }
    }
    assert_eq!(state, replay);
    assert_eq!(state.energy(), &isolated_energy);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        baseline
    );
    for branch in [&mut state, &mut replay] {
        validate_conductor_switch_change(&registries, branch, id, false)
            .unwrap()
            .commit(branch)
            .unwrap();
        assert!(
            !branch
                .structures()
                .get_element(id)
                .unwrap()
                .conductor_switch_open()
        );
    }
    assert_eq!(state, replay);
    let source_before = state.energy().get_store(source).unwrap().stored();
    let mut receipts = Vec::new();
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        let step = advance_control_tick(&registries, &mut state).unwrap();
        let replay_step = advance_control_tick(&registries, &mut replay).unwrap();
        assert_eq!(step.simulation(), replay_step.simulation());
        if let Some(slow) = step.simulation() {
            assert!(slow.mechanical_transmissions().is_empty());
            receipts.extend_from_slice(slow.electrical_transmissions());
        }
    }
    assert_eq!(state, replay);
    assert_eq!(receipts.len(), 1);
    let transfer = receipts[0];
    assert_eq!(transfer.carrier(), EnergyCarrier::Electrical);
    assert_eq!(transfer.coupling(), id);
    assert_eq!(transfer.source(), source);
    assert_eq!(transfer.destination(), destination);
    assert_eq!(
        transfer.delivered().nanojoules(),
        transfer.drawn().nanojoules() * 95 / 100
    );
    assert!(transfer.drawn().nanojoules() <= 2_160_000_000_000);
    assert_eq!(
        source_before.checked_sub(state.energy().get_store(source).unwrap().stored()),
        Some(transfer.drawn())
    );
    assert_eq!(
        state.energy().get_store(destination).unwrap().stored(),
        transfer.delivered()
    );
    let dismantling = crate::structural::validate_start_player_structural_dismantling(
        &registries,
        &state,
        id,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    while state.tick() < dismantling.completes_at() {
        for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
            let step = advance_control_tick(&registries, &mut state).unwrap();
            if let Some(slow) = step.simulation()
                && slow.tick() == dismantling.completes_at()
            {
                assert!(slow.electrical_transmissions().is_empty());
            }
        }
    }
    assert!(state.structures().get_element(id).is_none());
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        if let Some(slow) = advance_control_tick(&registries, &mut state)
            .unwrap()
            .simulation()
        {
            assert!(slow.electrical_transmissions().is_empty());
        }
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(winding),
        Mass::from_milligrams(60_000)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        baseline
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn ordinary_crafted_roller_really_transmits_limited_work_with_friction() {
    let (registries, mut state, source, destination, position, _crank) = test_worksite(false);
    let handle = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        handle,
        Mass::from_milligrams(200_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::material(handle)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let direction = ViewDirection::new(0, -600_000, 800_000).unwrap();
    let before_matter = calculate_matter_accounting(&state).unwrap().total();
    let first = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::use_active(direction)),
    )
    .unwrap();
    assert_eq!(
        first.secondary_action(),
        Some(&SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    );
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let work = match state.player_work().active() {
        Some(PlayerWork::StructuralConstruction { work }) => work,
        other => panic!("held handle did not start physical roller construction: {other:?}"),
    };
    while state.tick() < work.completes_at() {
        for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
            let _ = advance_control_tick(&registries, &mut state).unwrap();
        }
    }
    let roller = state
        .structures()
        .elements()
        .find(|member| member.profile() == STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING)
        .expect("a completed authored roller should exist");
    assert_eq!(roller.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(roller.bounds().min(), position);
    assert_eq!(roller.embodied_mass(), Mass::from_milligrams(195_000));
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        before_matter
    );

    let source_before = state.energy().get_store(source).unwrap().stored();
    let dest_before = state.energy().get_store(destination).unwrap().stored();
    let mut receipts = Vec::new();
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        let step = advance_control_tick(&registries, &mut state).unwrap();
        if let Some(slow) = step.simulation() {
            receipts.extend_from_slice(slow.mechanical_transmissions());
        }
    }
    assert_eq!(
        receipts.len(),
        1,
        "built roller should move stored work autonomously"
    );
    let transfer = receipts[0];
    assert_eq!(transfer.source(), source);
    assert_eq!(transfer.destination(), destination);
    assert!(
        !transfer.lost().is_zero(),
        "wood friction must lose real work"
    );
    assert_eq!(
        source_before.checked_sub(state.energy().get_store(source).unwrap().stored()),
        Some(transfer.drawn()),
    );
    assert_eq!(
        state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored()
            .checked_sub(dest_before),
        Some(transfer.delivered()),
    );
    assert!(transfer.drawn().nanojoules() <= 180_000_000_000);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state,
    );
}
