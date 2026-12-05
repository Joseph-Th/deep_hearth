//! Tests for quantized passive ceramic cooling.

use super::*;

#[test]
fn ambient_cooling_is_monotone_quantized_and_never_warms_or_overshoots() {
    let air = Temperature::from_millikelvin(280_000);
    let hot = Temperature::from_millikelvin(1_100_000);
    assert_eq!(
        cooled_temperature(hot, air),
        Temperature::from_millikelvin(1_072_666)
    );
    assert_eq!(
        cooled_temperature(Temperature::from_millikelvin(280_001), air),
        air
    );
    let cold = Temperature::from_millikelvin(270_000);
    assert_eq!(cooled_temperature(cold, air), cold);
    let mut temperature = hot;
    for _ in 0..1000 {
        let next = cooled_temperature(temperature, air);
        assert!(next <= temperature && next >= air);
        temperature = next;
    }
    assert_eq!(temperature, air);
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
