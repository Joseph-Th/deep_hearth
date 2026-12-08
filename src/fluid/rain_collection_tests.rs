//! Exact atmospheric ingress, physical exposure, custody and continuation.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::quantity::Temperature;
use crate::core::state::apply_clock_advance;
use crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
use crate::fluid::water_jar::WATER_JAR_BODY;
use crate::fluid::{
    WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY, WaterJarAction, WaterJarError,
    calculate_fluid_volume_accounting, validate_water_jar_action,
};
use crate::inventory::deposit_lot_for_test;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_control_tick;
use crate::spatial::VoxelCoord;
use crate::world::{
    WEATHER_FRONT_TICKS, WorldGenerationSeed, generate_natural_world_start,
    set_generated_block_for_test,
};

fn advance(reg: &Registries, state: &mut AppState, count: u64) {
    for _ in 0..count * CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(reg, state).unwrap();
    }
}

fn action(reg: &Registries, state: &mut AppState, request: WaterJarAction) -> FluidStoreId {
    validate_water_jar_action(reg, state, request)
        .unwrap()
        .commit(state)
        .unwrap()
}

#[test]
fn captured_rain_is_exactly_accounted_and_respects_custody_and_cover() {
    let reg = build_registries();
    let (mut state, spawn) =
        generate_natural_world_start(&reg, WorldGenerationSeed::new(4), None).unwrap();
    let pack = validate_admit_player(&reg, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    assert!(has_open_sky(&reg, &state, spawn));
    let front = (0..40)
        .map(|index| SimulationTick::new(index * WEATHER_FRONT_TICKS))
        .find(|&at| {
            generated_air_at(&reg, &state, spawn, at)
                .unwrap()
                .precipitation()
                == Precipitation::Rain
        })
        .unwrap();
    apply_clock_advance(&mut state, front);
    for _ in 0..2 {
        deposit_lot_for_test(
            &reg,
            &mut state,
            pack,
            WATER_JAR_BODY,
            WATER_JAR_BODY_MASS,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let first = action(&reg, &mut state, WaterJarAction::Create);
    let second = action(&reg, &mut state, WaterJarAction::Create);
    let before = calculate_fluid_volume_accounting(&state).unwrap().total();
    let stale =
        validate_water_jar_action(&reg, &state, WaterJarAction::CollectRain(first)).unwrap();
    action(&reg, &mut state, WaterJarAction::CollectRain(first));
    assert_eq!(stale.commit(&mut state), Err(WaterJarError::StaleAction));
    action(&reg, &mut state, WaterJarAction::CollectRain(second));
    advance(&reg, &mut state, 10);
    let volume = |state: &AppState, id| {
        state
            .fluid()
            .get_store(id)
            .unwrap()
            .stored_volume()
            .microliters()
    };
    assert_eq!(volume(&state, first), 1000);
    assert_eq!(volume(&state, second), 0);
    assert_eq!(state.fluid().rainwater_received_ul(), 1000);
    assert_eq!(
        calculate_fluid_volume_accounting(&state)
            .unwrap()
            .total()
            .microliters(),
        before.microliters() + 1000
    );
    let saved = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    let mut forged = saved.clone();
    forged["state"]["systems"]["fluid"]["rainwater_received_ul"] = serde_json::json!(u64::MAX);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&reg)
            .is_err()
    );
    let mut replay = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&reg)
        .unwrap();
    for branch in [&mut state, &mut replay] {
        action(&reg, branch, WaterJarAction::Pickup(first));
        advance(&reg, branch, 5);
        assert_eq!(volume(branch, first), 1000);
        assert_eq!(volume(branch, second), 500);
        action(&reg, branch, WaterJarAction::Drop);
        let roof = VoxelCoord::new(spawn.x(), spawn.y() + 3, spawn.z());
        set_generated_block_for_test(reg.world(), branch, roof, BLOCK_STATE_STONE);
        advance(&reg, branch, 5);
        assert_eq!(branch.fluid().rainwater_received_ul(), 1500);
        action(&reg, branch, WaterJarAction::StopRain(first));
        action(&reg, branch, WaterJarAction::StopRain(second));
        assert!(!branch.fluid().has_rain_collectors());
        crate::persistence::validate_persistable_state(&reg, branch).unwrap();
    }
    assert_eq!(state, replay);
    assert_eq!(
        calculate_fluid_volume_accounting(&state)
            .unwrap()
            .total()
            .microliters(),
        before.microliters() + 1500
    );
}

#[test]
fn capture_never_overflows_or_rounds_a_temperature_blend() {
    let temp = Temperature::from_millikelvin(285_150);
    let mut store = FluidStoreRecord {
        id: FluidStoreId::new(1),
        capacity: WATER_JAR_CAPACITY,
        contents: Some(FluidContents {
            fluid: FLUID_WATER,
            volume: Volume::from_microliters(999_975),
            temperature: temp,
        }),
        supported_by: None,
        created_at: SimulationTick::ZERO,
        jar_body: None,
    };
    let (filled, amount) = capture(&store, Volume::from_microliters(500), temp).unwrap();
    assert_eq!(amount.microliters(), 25);
    assert_eq!(filled.volume(), WATER_JAR_CAPACITY);
    store.contents = Some(filled);
    assert!(capture(&store, Volume::from_microliters(500), temp).is_none());
    store.contents = Some(FluidContents {
        volume: Volume::from_microliters(250),
        ..filled
    });
    let cold = Temperature::from_millikelvin(280_150);
    let (mixed, amount) = capture(&store, Volume::from_microliters(500), cold).unwrap();
    assert_eq!(
        u128::from(mixed.volume().microliters()) * u128::from(mixed.temperature().millikelvin()),
        250 * u128::from(temp.millikelvin())
            + u128::from(amount.microliters()) * u128::from(cold.millikelvin())
    );
    assert!(amount.microliters() <= 500);
    assert_eq!(rate(Precipitation::Dry), 0);
    assert_eq!(rate(Precipitation::Snow), 0);
    assert_eq!(rate(Precipitation::Rain), 100);
    assert_eq!(rate(Precipitation::Downpour), 500);
}
