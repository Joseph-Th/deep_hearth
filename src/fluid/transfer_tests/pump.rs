//! Ordinary assembly and finite mechanical energy across a one-voxel lift.

use super::channel::{channel_world, stationary_reservoir};
use super::*;
use crate::content::{
    BLOCK_STATE_STONE, ENERGY_MECHANICAL_SMALL_DRIVE, EQUIPMENT_COPPER_LIFT_PUMP, FORM_FIRED_CROCK,
    MATERIAL_CLAY,
};
use crate::core::quantity::{Energy, Mass};
use crate::energy::{
    add_energy_store_with_initial_for_fixture, calculate_explicit_energy_accounting,
};
use crate::equipment::validate_assemble_equipment;
use crate::fluid::{
    WaterJarAction, WaterLiftFlow, player_water_lift_status, validate_water_jar_action,
};
use crate::inventory::deposit_lot_for_test;
use crate::logistics::{place_energy_store_for_fixture, relocate_player_for_test};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::simulation::advance_control_tick;
use crate::world::set_generated_block_for_test;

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

#[test]
fn built_mechanical_lift_moves_finite_water_and_spends_exact_work() {
    let (registries, mut state) = channel_world();
    let inlet = stationary_reservoir(&registries, &mut state, LOWER, 750_000);
    let outlet = stationary_reservoir(&registries, &mut state, UPPER, 985_123);
    let drive = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(2_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, drive, LOWER);
    let pack = validate_admit_player(&registries, &state, UPPER)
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
        }
    );
    assert_eq!(state, preview);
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
