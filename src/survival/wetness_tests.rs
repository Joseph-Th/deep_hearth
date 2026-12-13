//! Exact dampness settlement and conditional warmth projection tests.

use super::*;
use crate::world::Precipitation;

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
    for (exposure, incoming) in [
        (
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: 1_200_000,
            },
            Precipitation::Rain.body_wetting_ppm(),
        ),
        (
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: 1_100_000,
            },
            500, // half the precipitation reaches the body under a crown
        ),
        (
            ThermalExposure::GeneratedOverheadCover {
                cooling_multiplier_ppm: 2_100_000,
            },
            0,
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
            incoming,
            None,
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
                    body_wetting_ppm: incoming,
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
        settle_wetness(
            0,
            Precipitation::Rain.body_wetting_ppm(),
            Energy::ZERO,
            thermal
        ),
        1_000
    );
    assert_eq!(
        settle_wetness(
            999_000,
            Precipitation::Downpour.body_wetting_ppm(),
            Energy::ZERO,
            thermal
        ),
        SCALE
    );
    assert_eq!(
        settle_wetness(
            500_000,
            Precipitation::Snow.body_wetting_ppm(),
            Energy::ZERO,
            thermal
        ),
        500_500
    );
    assert_eq!(
        settle_wetness(
            500_000,
            Precipitation::Dry.body_wetting_ppm(),
            Energy::ZERO,
            thermal
        ),
        498_500
    );
    assert_eq!(
        settle_wetness(
            500_000,
            Precipitation::Dry.body_wetting_ppm(),
            maximum,
            thermal
        ),
        494_000
    );
    assert_eq!(
        settle_wetness(
            1_000,
            Precipitation::Dry.body_wetting_ppm(),
            maximum,
            thermal
        ),
        0
    );
    assert_eq!(
        settle_wetness(
            500_000,
            Precipitation::Rain.body_wetting_ppm(),
            maximum,
            thermal
        ),
        496_500
    );
    assert_eq!(
        body_exposure(
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: 1_000_000
            },
            SCALE,
            SleepSurface::Ground,
        ),
        ThermalExposure::GeneratedOpen {
            cooling_multiplier_ppm: 1_200_000
        }
    );
}

#[test]
fn sleep_insulation_is_bounded_by_surface_and_dampness() {
    let exposure = ThermalExposure::GeneratedOpen {
        cooling_multiplier_ppm: 1_000_000,
    };
    for (surface, wetness, multiplier) in [
        (SleepSurface::Ground, 0, 1_000_000),
        (SleepSurface::Platform, 0, 900_000),
        (SleepSurface::BeddedPlatform, 0, 750_000),
        (SleepSurface::BeddedPlatform, 500_000, 962_500),
        (SleepSurface::BeddedPlatform, SCALE, 1_200_000),
    ] {
        assert_eq!(
            body_exposure(exposure, wetness, surface),
            ThermalExposure::GeneratedOpen {
                cooling_multiplier_ppm: multiplier,
            }
        );
    }
    assert_eq!(
        body_exposure(ThermalExposure::Open, 0, SleepSurface::BeddedPlatform),
        ThermalExposure::Open
    );
    let warm_air = ThermalExposure::GeneratedOverheadCover {
        cooling_multiplier_ppm: 0,
    };
    assert_eq!(
        body_exposure(warm_air, 0, SleepSurface::BeddedPlatform),
        warm_air
    );
}

#[test]
fn stationary_bedding_equilibrium_preserves_the_exact_warning_after_waking() {
    let registries = crate::content::build_registries();
    let thermal = registries.survival().physiology().thermal_comfort();
    let exposure = ThermalExposure::GeneratedOverheadCover {
        cooling_multiplier_ppm: 800_000,
    };
    let initial = 820_000;
    let insulated = body_exposure(exposure, 0, SleepSurface::BeddedPlatform);
    assert_eq!(thermal.exposure_loss_ppm_per_tick(insulated), 180);
    assert_eq!(
        thermal.resting_warmth_gain_ppm_per_tick(insulated, initial),
        180
    );
    let awake = thermal
        .ticks_until_unheated_discomfort(initial, exposure)
        .unwrap();
    for duration in [0, 1, 8_000, 100_000_000] {
        assert_eq!(
            unheated_runway(
                thermal,
                initial,
                0,
                exposure,
                0,
                Some((SleepSurface::BeddedPlatform, TickSpan::new(duration)))
            ),
            Some(TickSpan::new(duration + awake.value()))
        );
    }
}

#[test]
fn bedding_runway_matches_physiology_through_scheduled_waking() {
    use crate::content::{EQUIPMENT_BEDDED_SLEEP_PLATFORM, build_registries};
    use crate::core::quantity::Temperature;
    use crate::core::state::{AppState, apply_clock_advance};
    use crate::core::time::SimulationTick;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::labor::{local_sleep_surface, validate_start_player_sleep, wake_player};
    use crate::player::validate_admit_player;
    use crate::spatial::VoxelCoord;
    use crate::survival::{
        SurvivalExertion, SurvivalTickEnvironment, apply_survival_tick,
        decide_survival_tick_with_local_heat,
    };

    let registries = build_registries();
    let thermal = registries.survival().physiology().thermal_comfort();
    let mut base = AppState::new();
    let pack = validate_admit_player(&registries, &base, VoxelCoord::new(0, 0, 0))
        .unwrap()
        .commit(&mut base)
        .unwrap()
        .carried_stockpile();
    for input in registries
        .equipment()
        .get_equipment(EQUIPMENT_BEDDED_SLEEP_PLATFORM)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .inputs()
    {
        deposit_lot_for_test(
            &registries,
            &mut base,
            pack,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_assemble_equipment(&registries, &base, EQUIPMENT_BEDDED_SLEEP_PLATFORM, pack)
        .unwrap()
        .commit(&mut base)
        .unwrap();
    assert_eq!(local_sleep_surface(&base), SleepSurface::BeddedPlatform);
    let duration = TickSpan::new(60);
    let exposure = ThermalExposure::GeneratedOpen {
        cooling_multiplier_ppm: 2_000_000,
    };
    for (initial_wetness, precipitation, first_sleep_loss, first_awake_loss) in [
        (0, Precipitation::Dry, 1500, 2000),
        (500_000, Precipitation::Rain, 1925, 2200),
        (SCALE, Precipitation::Downpour, 2400, 2400),
    ] {
        let mut state = base.clone();
        let initial = state
            .survival()
            .player()
            .unwrap()
            .with_wetness(initial_wetness);
        let rev = state.survival().revision();
        state
            .survival_state_mut()
            .apply_player(rev, rev + 1, initial);
        let mut awake = state.clone();
        validate_start_player_sleep(&registries, &state, duration)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let forecast = unheated_runway(
            thermal,
            initial.thermal_comfort_ppm(),
            initial_wetness,
            exposure,
            precipitation.body_wetting_ppm(),
            Some((SleepSurface::BeddedPlatform, duration)),
        );
        let settle = |state: &mut AppState, elapsed| {
            let tick = SimulationTick::new(elapsed);
            let plan = decide_survival_tick_with_local_heat(
                &registries,
                state,
                SurvivalExertion::REST,
                tick,
                SurvivalTickEnvironment {
                    local_heat: Energy::ZERO,
                    thermal_exposure: exposure,
                    body_wetting_ppm: precipitation.body_wetting_ppm(),
                    fall_vitality_loss_ppm: 0,
                },
            )
            .unwrap();
            let assessment = apply_survival_tick(state, plan).unwrap();
            apply_clock_advance(state, tick);
            assessment
        };
        let awake_after = settle(&mut awake, 1);
        assert_eq!(
            initial.thermal_comfort_ppm() - awake_after.thermal_comfort_ppm(),
            first_awake_loss
        );
        let asleep_after = settle(&mut state, 1);
        assert_eq!(
            initial.thermal_comfort_ppm() - asleep_after.thermal_comfort_ppm(),
            first_sleep_loss
        );
        assert_eq!(awake_after.hydration(), asleep_after.hydration());
        assert_eq!(
            awake_after.metabolic_energy(),
            asleep_after.metabolic_energy()
        );
        let mut observed = None;
        for elapsed in 2..=1000 {
            let assessment = settle(&mut state, elapsed);
            if elapsed == duration.value() {
                wake_player(&mut state).unwrap();
            }
            if assessment.thermal_comfort_ppm() < thermal.warning_below_ppm() {
                observed = Some(TickSpan::new(elapsed));
                break;
            }
        }
        assert_eq!(observed, forecast);
        assert!(observed.unwrap().value() > duration.value());
    }
}
