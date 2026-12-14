//! Conservation, exposure, port contention and continuation for wind capture.

use super::*;
use crate::content::{
    BLOCK_STATE_STONE, ENERGY_ELECTRICAL_BUFFER, ENERGY_MECHANICAL_SMALL_DRIVE, build_registries,
};
use crate::core::quantity::Temperature;
use crate::equipment::{validate_assemble_equipment, validate_machine_clutch};
use crate::inventory::{StockpileId, deposit_lot_for_test};
use crate::logistics::{place_energy_store_for_fixture, relocate_player_for_test};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope, validate_persistable_state};
use crate::player::validate_admit_player;
use crate::simulation::advance_control_tick;
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk, weather_at,
};

const SITE: VoxelCoord = VoxelCoord::new(8, 40, 8);

fn next_flows(registries: &Registries, state: &mut AppState) -> Vec<WindCapture> {
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick(registries, state).unwrap();
        if let Some(slow) = outcome.simulation() {
            return slow.wind_captures().to_vec();
        }
    }
    panic!("expected simulation boundary");
}

fn build_drive(registries: &Registries, state: &mut AppState, pack: StockpileId) -> EquipmentId {
    let definition = registries
        .equipment()
        .get_equipment(EQUIPMENT_TIMBER_WIND_DRIVE)
        .unwrap();
    for input in definition.assembly_profile().unwrap().inputs() {
        deposit_lot_for_test(
            registries,
            state,
            pack,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let before = calculate_matter_accounting(state).unwrap().total();
    let drive = validate_assemble_equipment(registries, state, EQUIPMENT_TIMBER_WIND_DRIVE, pack)
        .unwrap()
        .commit(state)
        .unwrap();
    assert_eq!(calculate_matter_accounting(state).unwrap().total(), before);
    drive
}

fn wind_site(wind: WindCondition) -> (Registries, AppState) {
    let registries = build_registries();
    let seed = (1..100)
        .find(|&seed| weather_at(&registries, seed, SITE, SimulationTick::new(0)).wind() == wind)
        .unwrap();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(seed),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for x in 7..=9 {
        for z in 7..=9 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, 39, z),
                BLOCK_STATE_STONE,
            );
            for y in 40..=42 {
                set_generated_block_for_test(
                    registries.world(),
                    &mut state,
                    VoxelCoord::new(x, y, z),
                    BlockStateId::AIR,
                );
            }
        }
    }
    assert!(has_open_sky(&registries, &state, SITE));
    (registries, state)
}

fn admit(registries: &Registries, state: &mut AppState) -> StockpileId {
    validate_admit_player(registries, state, SITE)
        .unwrap()
        .commit(state)
        .unwrap()
        .carried_stockpile()
}

#[test]
fn wind_capture_is_exact_capacity_bounded_and_replays_without_player_labor() {
    let (registries, mut state) = wind_site(WindCondition::Breeze);
    let capacity = registries
        .energy()
        .get_store(ENERGY_MECHANICAL_SMALL_DRIVE)
        .unwrap()
        .capacity();
    let initial = capacity
        .checked_sub(Energy::from_nanojoules(28_800_000_001))
        .unwrap();
    let destination = super::super::add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        initial,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, destination, SITE);
    let electrical = super::super::add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, electrical, SITE);
    let pack = admit(&registries, &mut state);
    let drive = build_drive(&registries, &mut state, pack);
    let second = build_drive(&registries, &mut state, pack);
    let expected = WindCapture {
        machine: drive,
        destination,
        energy: Energy::from_nanojoules(28_800_000_000),
    };
    let before = state.clone();
    assert_eq!(
        player_wind_drive_status(&registries, &state)[0].flow,
        Some(expected)
    );
    assert_eq!(
        super::super::player_passive_charge_status(&registries, &state, destination)
            .unwrap()
            .net_gain,
        expected.energy
    );
    assert_eq!(state, before);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);
    assert_eq!(next_flows(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    assert_eq!(
        next_flows(&registries, &mut state),
        vec![WindCapture {
            energy: Energy::from_nanojoules(1),
            ..expected
        }]
    );
    assert!(next_flows(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(destination).unwrap().stored(),
        capacity
    );
    assert_eq!(
        state.energy().get_store(electrical).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(drive)
            .unwrap()
            .condition()
            .parts_per_million(),
        999_998
    );
    assert_eq!(
        state.equipment().get_equipment(second).unwrap().condition(),
        Condition::PRISTINE
    );
    assert!(state.player_work().active().is_none());
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    validate_persistable_state(&registries, &state).unwrap();
}

#[test]
fn wind_capture_obeys_clutch_shelter_calm_and_local_observation() {
    let (registries, mut state) = wind_site(WindCondition::Gusting);
    let store = super::super::add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, store, SITE);
    let pack = admit(&registries, &mut state);
    let drive = build_drive(&registries, &mut state, pack);
    let expected = WindCapture {
        machine: drive,
        destination: store,
        energy: Energy::from_nanojoules(86_400_000_000),
    };
    let mut away = state.clone();
    relocate_player_for_test(&mut away, VoxelCoord::new(9, 40, 8));
    assert!(player_wind_drive_status(&registries, &away).is_empty());
    assert_eq!(next_flows(&registries, &mut away), vec![expected]);
    let mut roofed = state.clone();
    set_generated_block_for_test(
        registries.world(),
        &mut roofed,
        VoxelCoord::new(8, 42, 8),
        BLOCK_STATE_STONE,
    );
    assert!(next_flows(&registries, &mut roofed).is_empty());
    let mut blocked = state.clone();
    let weather =
        crate::world::generated_air_at(&registries, &blocked, SITE, state.tick()).unwrap();
    let (dx, dz) = weather.wind_direction().unwrap().delta();
    set_generated_block_for_test(
        registries.world(),
        &mut blocked,
        VoxelCoord::new(8 - dx, 40, 8 - dz),
        BLOCK_STATE_STONE,
    );
    assert!(next_flows(&registries, &mut blocked).is_empty());
    validate_machine_clutch(&registries, &state, drive, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut state = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert!(next_flows(&registries, &mut state).is_empty());
    assert_eq!(
        state.energy().get_store(store).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        state.equipment().get_equipment(drive).unwrap().condition(),
        Condition::PRISTINE
    );
    validate_machine_clutch(&registries, &state, drive, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(next_flows(&registries, &mut state), vec![expected]);

    let (registries, mut calm) = wind_site(WindCondition::Calm);
    let store = super::super::add_energy_store_with_initial_for_fixture(
        &registries,
        &mut calm,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut calm, store, SITE);
    let pack = admit(&registries, &mut calm);
    let _drive = build_drive(&registries, &mut calm, pack);
    assert!(next_flows(&registries, &mut calm).is_empty());
    let status = super::super::player_passive_charge_status(&registries, &calm, store).unwrap();
    assert!(status.can_watch());
    assert!(status.wind_backed);
    assert_eq!(status.net_gain, Energy::ZERO);
}

#[test]
fn wind_backed_electrical_charge_watch_tracks_alternating_physical_ports() {
    use super::super::player_passive_charge_status;
    use crate::content::EQUIPMENT_SHAFT_DYNAMO;
    for wind in [WindCondition::Calm, WindCondition::Breeze] {
        let (registries, mut state) = wind_site(wind);
        let add_store = |state: &mut AppState, definition| {
            let id = super::super::add_energy_store_with_initial_for_fixture(
                &registries,
                state,
                definition,
                Energy::ZERO,
            )
            .unwrap();
            place_energy_store_for_fixture(state, id, SITE);
            id
        };
        let mechanical = add_store(&mut state, ENERGY_MECHANICAL_SMALL_DRIVE);
        let electrical = add_store(&mut state, ENERGY_ELECTRICAL_BUFFER);
        let pack = admit(&registries, &mut state);
        let drive = build_drive(&registries, &mut state, pack);
        assert!(
            !player_passive_charge_status(&registries, &state, electrical)
                .unwrap()
                .can_watch()
        );
        for input in registries
            .equipment()
            .get_equipment(EQUIPMENT_SHAFT_DYNAMO)
            .unwrap()
            .assembly_profile()
            .unwrap()
            .inputs()
        {
            deposit_lot_for_test(
                &registries,
                &mut state,
                pack,
                input.commodity(),
                input.mass(),
                Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
        let dynamo = validate_assemble_equipment(&registries, &state, EQUIPMENT_SHAFT_DYNAMO, pack)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let before = state.clone();
        let initial = player_passive_charge_status(&registries, &state, electrical).unwrap();
        assert!(initial.wind_backed && initial.can_watch());
        assert_eq!(initial.net_gain, Energy::ZERO);
        assert_eq!(state, before);
        let first = next_flows(&registries, &mut state);
        let charged = player_passive_charge_status(&registries, &state, electrical).unwrap();
        assert!(charged.can_watch());
        if wind == WindCondition::Breeze {
            assert_eq!(first[0].destination, mechanical);
            assert!(!charged.net_gain.is_zero());
            // The dynamo claims this flywheel next tick, so the rotor cannot
            // concurrently refill that same port.
            let mechanical_status =
                player_passive_charge_status(&registries, &state, mechanical).unwrap();
            assert_eq!(mechanical_status.net_gain, Energy::ZERO);
            let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
            let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
                .unwrap()
                .into_state(&registries)
                .unwrap();
            assert!(next_flows(&registries, &mut state).is_empty());
            assert!(next_flows(&registries, &mut replay).is_empty());
            assert_eq!(state, replay);
            assert_eq!(
                state.energy().get_store(electrical).unwrap().stored(),
                charged.net_gain
            );
        } else {
            assert!(first.is_empty());
            assert_eq!(charged.net_gain, Energy::ZERO);
        }
        let mut roofed = state.clone();
        set_generated_block_for_test(
            registries.world(),
            &mut roofed,
            VoxelCoord::new(8, 42, 8),
            BLOCK_STATE_STONE,
        );
        assert!(
            !player_passive_charge_status(&registries, &roofed, electrical)
                .unwrap()
                .wind_backed
        );
        let mut isolated = state.clone();
        validate_machine_clutch(&registries, &isolated, dynamo, true)
            .unwrap()
            .commit(&mut isolated)
            .unwrap();
        assert!(
            !player_passive_charge_status(&registries, &isolated, electrical)
                .unwrap()
                .can_watch()
        );
        validate_machine_clutch(&registries, &state, drive, true)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        assert!(
            !player_passive_charge_status(&registries, &state, electrical)
                .unwrap()
                .can_watch()
        );
        relocate_player_for_test(&mut state, VoxelCoord::new(9, 40, 8));
        assert!(player_passive_charge_status(&registries, &state, electrical).is_none());
        validate_persistable_state(&registries, &state).unwrap();
    }
}
