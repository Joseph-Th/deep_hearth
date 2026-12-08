//! Tests for quantized passive solid cooling.

use super::*;

#[test]
fn ambient_cooling_is_monotone_quantized_and_never_warms_or_overshoots() {
    let cold_air = Temperature::from_millikelvin(280_000);
    let hot = Temperature::from_millikelvin(1_100_000);
    assert_eq!(
        cooled_temperature(hot, cold_air),
        Temperature::from_millikelvin(1_073_105)
    );
    let cold = Temperature::from_millikelvin(270_000);
    assert_eq!(cooled_temperature(cold, cold_air), cold);
    for (air, target) in [
        (cold_air, Temperature::from_millikelvin(293_150)),
        (
            Temperature::from_millikelvin(300_000),
            Temperature::from_millikelvin(300_000),
        ),
    ] {
        assert_eq!(
            cooled_temperature(Temperature::from_millikelvin(target.millikelvin() + 1), air),
            target
        );
        let mut temperature = hot;
        for _ in 0..1000 {
            let next = cooled_temperature(temperature, air);
            assert!(next <= temperature && next >= target);
            temperature = next;
        }
        assert_eq!(temperature, target);
    }
}

#[test]
fn handling_horizon_matches_discrete_pulses_at_every_boundary_offset() {
    let air = Temperature::from_millikelvin(283_150);
    let hot = Temperature::from_millikelvin(1_100_000);
    for offset in 0..INTERVAL {
        let at = SimulationTick::new(100 * INTERVAL + offset);
        let horizon = handling_horizon(hot, air, at).unwrap().value();
        assert_eq!((at.value() + horizon) % INTERVAL, 0);
        let pulses = (horizon + offset) / INTERVAL;
        let mut temperature = hot;
        for _ in 1..pulses {
            temperature = cooled_temperature(temperature, air);
        }
        assert!(temperature > MAX_HAND_SAFE_MATERIAL_TEMPERATURE);
        assert!(cooled_temperature(temperature, air) <= MAX_HAND_SAFE_MATERIAL_TEMPERATURE);
    }
    assert_eq!(
        handling_horizon(
            MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
            air,
            SimulationTick::new(0)
        ),
        Some(TickSpan::ZERO)
    );
    assert_eq!(
        handling_horizon(
            hot,
            Temperature::from_millikelvin(353_151),
            SimulationTick::new(0)
        ),
        None
    );
}

#[test]
fn generated_ground_cools_solids_without_cooling_molten_or_gas() {
    use crate::content::{
        FORM_CAPTURED_GAS, FORM_INGOT, FORM_LUMP, FORM_MATTE, FORM_MOLTEN, FORM_REDUCED_BLOOM,
        MATERIAL_CARBON_MONOXIDE, MATERIAL_COPPER, MATERIAL_IRON, MATERIAL_IRON_SULFIDE,
        MATERIAL_STONE, MATERIAL_TIN, build_registries,
    };
    use crate::core::quantity::Mass;
    use crate::inventory::{deposit_lot_for_test, project_material_stacks};
    use crate::logistics::validate_allocate_player_ground_stockpile;
    use crate::matter::calculate_matter_accounting;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::player::validate_admit_player;
    use crate::simulation::advance_neutral_control_span;
    use crate::world::{WorldGenerationSeed, generate_natural_world_start};
    let reg = build_registries();
    let (mut state, spawn) =
        generate_natural_world_start(&reg, WorldGenerationSeed::new(12646958650778695116), None)
            .unwrap();
    validate_admit_player(&reg, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let ground =
        validate_allocate_player_ground_stockpile(&reg, &state, Mass::from_milligrams(100_000))
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let bloom = CommodityKey::new(MATERIAL_IRON, FORM_REDUCED_BLOOM);
    let matte = CommodityKey::new(MATERIAL_IRON_SULFIDE, FORM_MATTE);
    let copper = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let hot = Temperature::from_millikelvin(1_325_000);
    let warm = Temperature::from_millikelvin(400_000);
    let room = Temperature::from_millikelvin(293_150);
    let solids = [(bloom, hot), (matte, hot), (copper, warm), (stone, room)];
    for (commodity, temperature) in solids {
        deposit_lot_for_test(
            &reg,
            &mut state,
            ground,
            commodity,
            Mass::from_milligrams(10_000),
            temperature,
        )
        .unwrap();
    }
    let pack = state.logistics().player().unwrap().carried_stockpile();
    let carried = deposit_lot_for_test(
        &reg,
        &mut state,
        pack,
        copper,
        Mass::from_milligrams(10_000),
        warm,
    )
    .unwrap();
    assert!(!passively_cools(
        &reg,
        CommodityKey::new(MATERIAL_TIN, FORM_MOLTEN)
    ));
    assert!(!passively_cools(
        &reg,
        CommodityKey::new(MATERIAL_CARBON_MONOXIDE, FORM_CAPTURED_GAS)
    ));
    assert!(project_player_ambient_solid_cooling(&reg, &state, pack).is_none());
    let before = project_player_ambient_solid_cooling(&reg, &state, ground).unwrap();
    assert_eq!(before.hottest(), hot);
    assert!(before.handling_horizon().unwrap().value() > INTERVAL);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&reg, &state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&reg)
        .unwrap();
    let target = state.tick().value() + INTERVAL;
    let limit =
        std::num::NonZeroU64::new(crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK).unwrap();
    while state.tick().value() < target {
        let _ = advance_neutral_control_span(&reg, &mut state, limit).unwrap();
        let _ = advance_neutral_control_span(&reg, &mut resumed, limit).unwrap();
    }
    assert_eq!(state, resumed);
    let air = ambient_at_ground(&reg, &state, ground, state.tick()).unwrap();
    let stacks = project_material_stacks(&reg, &state, ground).unwrap();
    for (commodity, temperature) in solids {
        let stack = stacks.iter().find(|s| s.commodity() == commodity).unwrap();
        assert_eq!(stack.temperature(), cooled_temperature(temperature, air));
        assert_eq!(stack.mass(), Mass::from_milligrams(10_000));
    }
    assert_eq!(
        stacks
            .iter()
            .find(|s| s.commodity() == stone)
            .unwrap()
            .temperature(),
        room
    );
    assert_eq!(
        state.inventory().get_lot(carried).unwrap().temperature(),
        warm
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        crate::core::state::validate_loaded_state(&reg, &state),
        Ok(())
    );
}
