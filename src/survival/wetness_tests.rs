//! Exact dampness settlement and conditional warmth projection tests.

use super::*;

#[test]
fn dampness_runway_matches_canonical_settlement_at_warning() {
    use crate::core::state::AppState;
    use crate::core::time::SimulationTick;
    use crate::survival::{
        SurvivalExertion, SurvivalTickEnvironment, apply_survival_tick,
        decide_survival_tick_with_local_heat,
    };
    let reg = crate::content::build_registries();
    let thermal = reg.survival().physiology().thermal_comfort();
    for (exposure, precipitation) in [
        (
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: 1_200_000,
            },
            Precipitation::Rain,
        ),
        (
            ThermalExposure::GeneratedOverheadCover {
                cooling_multiplier_ppm: 2_100_000,
            },
            Precipitation::Dry,
        ),
    ] {
        let mut state = AppState::new();
        crate::survival::initialize_player_survival(&reg, &mut state).unwrap();
        let player = *state.survival().player().unwrap();
        let initial = player.with_wetness(500_000);
        let revision = state.survival().revision();
        state
            .survival_state_mut()
            .apply_player(revision, revision + 1, initial);
        let expected = unheated_runway(
            thermal,
            initial.thermal_comfort_ppm(),
            initial.wetness_ppm(),
            exposure,
            precipitation,
        );
        let mut observed = None;
        for elapsed in 1..=10_000 {
            let tick = SimulationTick::new(elapsed);
            let plan = decide_survival_tick_with_local_heat(
                &reg,
                &state,
                SurvivalExertion::REST,
                tick,
                SurvivalTickEnvironment {
                    local_heat: Energy::ZERO,
                    thermal_exposure: exposure,
                    precipitation,
                    fall_vitality_loss_ppm: 0,
                },
            )
            .unwrap();
            let assessment = apply_survival_tick(&mut state, plan).unwrap();
            crate::core::state::apply_clock_advance(&mut state, tick);
            if assessment.thermal_comfort_ppm() < thermal.warning_below_ppm().max(1) {
                observed = Some(TickSpan::new(elapsed));
                break;
            }
        }
        assert_eq!(observed, expected);
    }
}

#[test]
fn dampness_has_bounded_accumulation_and_heat_dependent_drying() {
    let reg = crate::content::build_registries();
    let thermal = reg.survival().physiology().thermal_comfort();
    let maximum = thermal.local_heat_for_maximum_gain();
    assert_eq!(
        settle_wetness(0, Precipitation::Rain, Energy::ZERO, thermal),
        1_000
    );
    assert_eq!(
        settle_wetness(999_000, Precipitation::Downpour, Energy::ZERO, thermal),
        SCALE
    );
    assert_eq!(
        settle_wetness(500_000, Precipitation::Snow, Energy::ZERO, thermal),
        500_500
    );
    assert_eq!(
        settle_wetness(500_000, Precipitation::Dry, Energy::ZERO, thermal),
        498_500
    );
    assert_eq!(
        settle_wetness(500_000, Precipitation::Dry, maximum, thermal),
        494_000
    );
    assert_eq!(
        settle_wetness(1_000, Precipitation::Dry, maximum, thermal),
        0
    );
    assert_eq!(
        settle_wetness(500_000, Precipitation::Rain, maximum, thermal),
        496_500
    );
    assert_eq!(
        with_wetness(
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: 1_000_000
            },
            SCALE
        ),
        ThermalExposure::GeneratedOpen {
            cooling_multiplier_ppm: 1_200_000
        }
    );
}
