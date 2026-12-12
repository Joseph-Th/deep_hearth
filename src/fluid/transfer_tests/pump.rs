//! Ordinary assembly and finite mechanical energy across a one-voxel lift.

use super::channel::{channel_world, stationary_reservoir};
use super::*;
use crate::content::{
    BLOCK_STATE_STONE, BasicStructuralMember, ENERGY_MECHANICAL_SMALL_DRIVE,
    EQUIPMENT_COPPER_LIFT_PUMP, FORM_FIRED_CROCK, MATERIAL_CLAY,
};
use crate::core::quantity::{Energy, Mass};
use crate::energy::{
    EnergyStoreId, add_energy_store_with_initial_for_fixture, calculate_explicit_energy_accounting,
};
use crate::equipment::{EquipmentId, validate_assemble_equipment};
use crate::fluid::{
    IncomingWaterFeed, WaterJarAction, WaterLiftFlow, player_incoming_water_feeds,
    player_water_lift_status, validate_water_jar_action,
};
use crate::inventory::deposit_lot_for_test;
use crate::logistics::{
    place_energy_store_for_fixture, project_player_inventory, relocate_player_for_test,
};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::simulation::{advance_control_tick, validate_start_player_member_at};
use crate::structural::{StructuralElementId, validate_channel_gate_change};
use crate::world::{BlockStateId, set_generated_block_for_test};

const LOWER: VoxelCoord = VoxelCoord::new(11, 39, 8);
const UPPER: VoxelCoord = VoxelCoord::new(10, 40, 8);
const RISER: VoxelCoord = VoxelCoord::new(11, 40, 8);

fn next_flow(registries: &Registries, state: &mut AppState) -> Vec<WaterLiftFlow> {
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick(registries, state).unwrap();
        if let Some(slow) = outcome.simulation() {
            return slow.water_lift_flows().to_vec();
        }
    }
    panic!("expected slow boundary");
}

const REMOTE: VoxelCoord = VoxelCoord::new(8, 39, 8);
const WORKSITE: VoxelCoord = VoxelCoord::new(9, 40, 9);
const CHANNEL_CELLS: [VoxelCoord; 2] = [VoxelCoord::new(9, 40, 8), UPPER];

struct LiftFixture {
    registries: Registries,
    state: AppState,
    pump: EquipmentId,
    source: FluidStoreId,
    destination: FluidStoreId,
    drive: EnergyStoreId,
}

fn prepare_channel_terrain(registries: &Registries, state: &mut AppState) {
    set_generated_block_for_test(registries.world(), state, REMOTE, BlockStateId::AIR);
    set_generated_block_for_test(
        registries.world(),
        state,
        VoxelCoord::new(8, 38, 8),
        BLOCK_STATE_STONE,
    );
    set_generated_block_for_test(
        registries.world(),
        state,
        VoxelCoord::new(9, 39, 9),
        BLOCK_STATE_STONE,
    );
    for y in 40..=42 {
        set_generated_block_for_test(
            registries.world(),
            state,
            VoxelCoord::new(9, y, 9),
            BlockStateId::AIR,
        );
    }
}

fn build_channel(
    registries: &Registries,
    state: &mut AppState,
    pack: crate::inventory::StockpileId,
) {
    relocate_player_for_test(state, WORKSITE);
    let channel = BasicStructuralMember::Channel;
    deposit_lot_for_test(
        registries,
        state,
        pack,
        channel.commodity(),
        Mass::from_milligrams(896_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    for position in CHANNEL_CELLS {
        let inventory = project_player_inventory(registries, state).unwrap();
        let stock = inventory
            .carried()
            .stacks()
            .iter()
            .find(|stack| stack.commodity() == channel.commodity())
            .unwrap();
        let _ = validate_start_player_member_at(registries, state, stock, position)
            .unwrap()
            .commit(state)
            .unwrap();
        for _ in 0..300 {
            if state.player_work().active().is_none() {
                break;
            }
            assert!(next_flow(registries, state).is_empty());
        }
        assert!(state.player_work().active().is_none());
    }
    validate_channel_gate_change(registries, state, first_gate(state), true)
        .unwrap()
        .commit(state)
        .unwrap();
}

fn first_gate(state: &AppState) -> StructuralElementId {
    state
        .structures()
        .elements()
        .find(|record| record.bounds().min() == CHANNEL_CELLS[0])
        .unwrap()
        .id()
}

fn lift_fixture(channel: bool) -> LiftFixture {
    let (registries, mut state) = channel_world();
    let receiver = if channel {
        prepare_channel_terrain(&registries, &mut state);
        REMOTE
    } else {
        UPPER
    };
    let inlet = stationary_reservoir(&registries, &mut state, LOWER, 750_000);
    let outlet = stationary_reservoir(&registries, &mut state, receiver, 985_123);
    let drive = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(2_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, drive, LOWER);
    let pack = validate_admit_player(&registries, &state, receiver)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
        Mass::from_milligrams(3_200_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let destination = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, outlet, destination)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    if channel {
        build_channel(&registries, &mut state, pack);
    }
    relocate_player_for_test(&mut state, LOWER);
    let source = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, inlet, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let definition = registries
        .equipment()
        .get_equipment(EQUIPMENT_COPPER_LIFT_PUMP)
        .unwrap();
    for input in definition.assembly_profile().unwrap().inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            pack,
            input.commodity(),
            input.mass(),
            ROOM_TEMPERATURE,
        )
        .unwrap();
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let pump = validate_assemble_equipment(&registries, &state, EQUIPMENT_COPPER_LIFT_PUMP, pack)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state.logistics().stationary_equipment_position(pump),
        Some(LOWER)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);

    LiftFixture {
        registries,
        state,
        pump,
        source,
        destination,
        drive,
    }
}

#[test]
fn mechanical_lift_refills_natural_basin_with_exact_work_and_finite_water() {
    use super::channel::{
        IRRIGATION_BASIN, IRRIGATION_PUMP, irrigation_world, take_irrigation_water,
    };
    use crate::fluid::player_water_collection_status;
    let (registries, mut state, basin) = irrigation_world();
    let drive = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(2_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, drive, IRRIGATION_PUMP);
    let pack = validate_admit_player(&registries, &state, IRRIGATION_BASIN)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let source = take_irrigation_water(&registries, &mut state, basin, pack, IRRIGATION_PUMP);
    let definition = registries
        .equipment()
        .get_equipment(EQUIPMENT_COPPER_LIFT_PUMP)
        .unwrap();
    for input in definition.assembly_profile().unwrap().inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            pack,
            input.commodity(),
            input.mass(),
            ROOM_TEMPERATURE,
        )
        .unwrap();
    }
    let pump = validate_assemble_equipment(&registries, &state, EQUIPMENT_COPPER_LIFT_PUMP, pack)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let expected = WaterLiftFlow {
        pump,
        source,
        destination: basin,
        drive,
        volume: Volume::from_microliters(10_000),
        spent: Energy::from_nanojoules(1_000_000_000),
        channel_segments: 0,
    };
    let before = state.clone();
    assert_eq!(
        player_water_lift_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert!(player_incoming_water_feeds(&registries, &state, basin).is_empty());
    assert_eq!(state, before);
    relocate_player_for_test(&mut state, IRRIGATION_BASIN);
    let before = state.clone();
    assert_eq!(
        player_incoming_water_feeds(&registries, &state, basin),
        vec![IncomingWaterFeed::Pump(expected)]
    );
    let status = player_water_collection_status(&registries, &state, basin).unwrap();
    assert!(status.natural_basin && status.connected);
    assert_eq!(state, before);
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let thermal = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let last = WaterLiftFlow {
        volume: Volume::from_microliters(4_877),
        spent: Energy::from_nanojoules(487_700_000),
        ..expected
    };
    for branch in [&mut state, &mut replay] {
        assert_eq!(next_flow(&registries, branch), vec![expected]);
        assert_eq!(next_flow(&registries, branch), vec![last]);
        assert!(next_flow(&registries, branch).is_empty());
        assert_eq!(
            branch.fluid().get_store(basin).unwrap().stored_volume(),
            status
                .stored
                .checked_add(Volume::from_microliters(14_877))
                .unwrap()
        );
        assert_eq!(
            branch.fluid().get_store(source).unwrap().stored_volume(),
            Volume::ZERO
        );
        assert_eq!(
            branch.energy().get_store(drive).unwrap().stored(),
            Energy::from_nanojoules(512_300_000)
        );
        assert_eq!(
            branch
                .equipment()
                .get_equipment(pump)
                .unwrap()
                .condition()
                .parts_per_million(),
            999_998
        );
        assert_eq!(calculate_fluid_volume_accounting(branch).unwrap(), water);
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), matter);
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, branch)
                .unwrap()
                .fluid_material_thermal(),
            thermal
        );
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
}

#[test]
fn water_lift_clutch_is_local_persisted_and_stops_work_without_moving_machinery() {
    use crate::equipment::{MachineClutchError, validate_machine_clutch};
    let LiftFixture {
        registries,
        mut state,
        pump,
        source,
        destination,
        drive,
    } = lift_fixture(false);
    let initial = state.clone();
    let expected = player_water_lift_status(&registries, &state)[0]
        .flow
        .unwrap();
    let mut remote = state.clone();
    relocate_player_for_test(&mut remote, UPPER);
    assert!(matches!(
        validate_machine_clutch(&registries, &remote, pump, true),
        Err(MachineClutchError::NotLocalMachine)
    ));
    let plan = validate_machine_clutch(&registries, &state, pump, true).unwrap();
    let stale = validate_machine_clutch(&registries, &state, pump, true).unwrap();
    assert_eq!(state, initial);
    plan.commit(&mut state).unwrap();
    assert_eq!(stale.commit(&mut state), Err(MachineClutchError::Stale));
    assert!(matches!(
        validate_machine_clutch(&registries, &state, pump, true),
        Err(MachineClutchError::Unchanged)
    ));
    assert_eq!(state.fluid(), initial.fluid());
    assert_eq!(state.energy(), initial.energy());
    assert_eq!(state.logistics(), initial.logistics());
    assert_eq!(state.control_tick(), initial.control_tick());
    assert_eq!(
        player_water_lift_status(&registries, &state)[0].readiness,
        "clutch disengaged"
    );
    assert!(
        player_water_lift_status(&registries, &state)[0]
            .flow
            .is_none()
    );
    let mut at_receiver = state.clone();
    relocate_player_for_test(&mut at_receiver, UPPER);
    assert!(player_incoming_water_feeds(&registries, &at_receiver, destination).is_empty());
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap(),
    )
    .unwrap()
    .into_state(&registries)
    .unwrap();
    assert_eq!(state, replay);
    for branch in [&mut state, &mut replay] {
        assert!(next_flow(&registries, branch).is_empty());
        assert!(next_flow(&registries, branch).is_empty());
        assert_eq!(
            branch.fluid().get_store(source).unwrap(),
            initial.fluid().get_store(source).unwrap()
        );
        assert_eq!(
            branch.fluid().get_store(destination).unwrap(),
            initial.fluid().get_store(destination).unwrap()
        );
        assert_eq!(
            branch.energy().get_store(drive).unwrap().stored(),
            initial.energy().get_store(drive).unwrap().stored()
        );
        assert_eq!(
            branch.equipment().get_equipment(pump).unwrap().condition(),
            initial.equipment().get_equipment(pump).unwrap().condition()
        );
        validate_machine_clutch(&registries, branch, pump, false)
            .unwrap()
            .commit(branch)
            .unwrap();
        assert_eq!(
            player_water_lift_status(&registries, branch)[0].flow,
            Some(expected)
        );
        assert_eq!(next_flow(&registries, branch), vec![expected]);
        assert_eq!(
            calculate_matter_accounting(branch).unwrap().total(),
            calculate_matter_accounting(&initial).unwrap().total()
        );
        assert_eq!(
            calculate_fluid_volume_accounting(branch).unwrap(),
            calculate_fluid_volume_accounting(&initial).unwrap()
        );
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
}

#[test]
fn built_mechanical_lift_moves_finite_water_and_spends_exact_work() {
    let LiftFixture {
        registries,
        mut state,
        pump,
        source,
        destination,
        drive,
    } = lift_fixture(false);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let thermal = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let preview = state.clone();
    let expected = player_water_lift_status(&registries, &state)[0]
        .flow
        .unwrap();
    assert_eq!(
        expected,
        WaterLiftFlow {
            pump,
            source,
            destination,
            drive,
            volume: Volume::from_microliters(10_000),
            spent: Energy::from_nanojoules(1_000_000_000),
            channel_segments: 0,
        }
    );
    assert_eq!(state, preview);
    assert!(player_incoming_water_feeds(&registries, &state, destination).is_empty());
    let mut at_receiver = state.clone();
    relocate_player_for_test(&mut at_receiver, UPPER);
    let observed = at_receiver.clone();
    assert_eq!(
        player_incoming_water_feeds(&registries, &at_receiver, destination),
        vec![IncomingWaterFeed::Pump(expected)]
    );
    assert_eq!(observed, at_receiver);
    let mut obstructed = state.clone();
    relocate_player_for_test(&mut obstructed, UPPER);
    set_generated_block_for_test(
        registries.world(),
        &mut obstructed,
        RISER,
        BLOCK_STATE_STONE,
    );
    assert!(next_flow(&registries, &mut obstructed).is_empty());
    assert_eq!(
        obstructed.energy().get_store(drive).unwrap().stored(),
        Energy::from_nanojoules(2_000_000_000)
    );

    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(next_flow(&registries, &mut state), vec![expected]);
    assert_eq!(next_flow(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    let last = WaterLiftFlow {
        volume: Volume::from_microliters(4_877),
        spent: Energy::from_nanojoules(487_700_000),
        ..expected
    };
    assert_eq!(next_flow(&registries, &mut state), vec![last]);
    assert!(next_flow(&registries, &mut state).is_empty());
    assert_eq!(
        state
            .fluid()
            .get_store(destination)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(1_000_000)
    );
    assert_eq!(
        state.fluid().get_store(source).unwrap().stored_volume(),
        Volume::from_microliters(735_123)
    );
    assert_eq!(
        state.energy().get_store(drive).unwrap().stored(),
        Energy::from_nanojoules(512_300_000)
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(pump)
            .unwrap()
            .condition()
            .parts_per_million(),
        999_998
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        thermal
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn lift_pump_feeds_built_channel_only_when_gate_is_open() {
    let LiftFixture {
        registries,
        mut state,
        pump,
        source,
        destination,
        drive,
    } = lift_fixture(true);
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let thermal = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    assert!(
        player_water_lift_status(&registries, &state)[0]
            .flow
            .is_none()
    );
    assert!(next_flow(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(drive).unwrap().stored(),
        Energy::from_nanojoules(2_000_000_000)
    );

    relocate_player_for_test(&mut state, WORKSITE);
    let gate = first_gate(&state);
    validate_channel_gate_change(&registries, &state, gate, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, LOWER);
    let expected = WaterLiftFlow {
        pump,
        source,
        destination,
        drive,
        volume: Volume::from_microliters(10_000),
        spent: Energy::from_nanojoules(1_000_000_000),
        channel_segments: 2,
    };
    assert_eq!(
        player_water_lift_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert!(player_incoming_water_feeds(&registries, &state, destination).is_empty());
    relocate_player_for_test(&mut state, REMOTE);
    let observed = state.clone();
    assert_eq!(
        player_incoming_water_feeds(&registries, &state, destination),
        vec![IncomingWaterFeed::Pump(expected)]
    );
    assert_eq!(observed, state);
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(next_flow(&registries, &mut state), vec![expected]);
    assert_eq!(next_flow(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    relocate_player_for_test(&mut state, WORKSITE);
    validate_channel_gate_change(&registries, &state, gate, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(next_flow(&registries, &mut state).is_empty());
    assert_eq!(
        state
            .fluid()
            .get_store(destination)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(995_123)
    );
    relocate_player_for_test(&mut state, REMOTE);
    assert!(player_incoming_water_feeds(&registries, &state, destination).is_empty());
    relocate_player_for_test(&mut state, WORKSITE);
    validate_channel_gate_change(&registries, &state, gate, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let last = WaterLiftFlow {
        volume: Volume::from_microliters(4_877),
        spent: Energy::from_nanojoules(487_700_000),
        ..expected
    };
    assert_eq!(next_flow(&registries, &mut state), vec![last]);
    assert!(next_flow(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(drive).unwrap().stored(),
        Energy::from_nanojoules(512_300_000)
    );
    assert_eq!(
        state.fluid().get_store(source).unwrap().stored_volume(),
        Volume::from_microliters(735_123)
    );
    assert_eq!(
        state
            .fluid()
            .get_store(destination)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(1_000_000)
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        thermal
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
