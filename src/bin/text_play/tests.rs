//! Scriptable play boundary regressions against actual production simulation.

use super::*;

#[path = "alignment_tests.rs"]
mod alignment_tests;
#[path = "craft_route_tests.rs"]
mod craft_route_tests;
#[path = "first_day_tests.rs"]
mod first_day_tests;
#[path = "haul_tests.rs"]
mod haul_tests;
#[path = "provisions_play_tests.rs"]
mod provisions_play_tests;
#[path = "shaft_tests.rs"]
mod shaft_tests;
#[path = "stewardship_tests.rs"]
mod stewardship_tests;
#[path = "thermal_tests.rs"]
mod thermal_tests;
#[path = "workshop_tests.rs"]
mod workshop_tests;
#[path = "worksite_tests.rs"]
mod worksite_tests;
use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
use deep_hearth::labor::PlayerWork;
use deep_hearth::logistics::{HorizontalControlInput, PlayerControlInput};
use deep_hearth::persistence::validate_persistable_state;
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::surface::player_surface_gathering_options;
use deep_hearth::survival::{ThermalComfortState, assess_survival};

fn snapshot(session: &Session) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
}

#[test]
fn natural_rain_refuge_under_living_canopy_reduces_but_does_not_stop_wetting() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::world::{Precipitation, assess_player_weather};
    let mut session = Session::new_natural(8_204_581_432_056_463_438).unwrap();
    let weather = assess_player_weather(&session.registries, &session.state).unwrap();
    assert_eq!(weather.precipitation(), Precipitation::Rain);
    assert_eq!(
        weather.precipitation_interception_ppm(&session.registries, &session.state),
        0
    );
    let open_before = session.state.survival().player().unwrap().wetness_ppm();
    session.command("wait 720").unwrap();
    assert_eq!(
        session.state.survival().player().unwrap().wetness_ppm() - open_before,
        10_000
    );
    // Recreate the same natural opening and walk to a visible pinyon crown.
    let mut session = Session::new_natural(8_204_581_432_056_463_438).unwrap();
    for command in [
        "trek via w 3 s 8 rugged",
        "trek w 1 rugged steady",
        "wait boundary",
    ] {
        session
            .command(command)
            .unwrap_or_else(|e| panic!("{command}: {e}"));
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-149, -1, -149)
    );
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Open)
    );
    let weather = assess_player_weather(&session.registries, &session.state).unwrap();
    assert_eq!(weather.precipitation(), Precipitation::Rain);
    assert_eq!(
        weather.precipitation_interception_ppm(&session.registries, &session.state),
        100_000
    );
    assert!(
        weather.felt_cooling_multiplier_ppm(&session.registries, &session.state)
            < weather.projected_cooling_multiplier_ppm(&session.registries, &session.state, true)
    );
    let checkpoint = snapshot(&session);
    assert!(
        session
            .command("look")
            .unwrap()
            .0
            .contains("Living canopy: 10% precipitation intercepted; partial refuge")
    );
    assert_eq!(snapshot(&session), checkpoint);
    let before = session.state.survival().player().unwrap().wetness_ppm();
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = session.command("wait 720").unwrap().0;
    assert_eq!(
        session.state.survival().player().unwrap().wetness_ppm() - before,
        9_000
    );
    assert_eq!(receipt, replay.command("wait 720").unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    // Leaving the crown restores full precipitation exposure.
    session.command("trek e 1 rugged steady").unwrap();
    assert_eq!(
        assess_player_weather(&session.registries, &session.state)
            .unwrap()
            .precipitation_interception_ppm(&session.registries, &session.state),
        0
    );
}

#[test]
fn natural_sleep_receipt_warns_of_unheated_cold_within_requested_rest() {
    use deep_hearth::world::HabitatKind;

    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DampGrove)).unwrap();
    let before = snapshot(&session);
    let short = session.command("sleep 1").unwrap().0;
    assert!(!short.contains("Warning: without local heat"), "{short}");
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let long = session.command("sleep 480").unwrap().0;
    let forecast = deep_hearth::survival::assess_player_unheated_comfort_runway(
        &session.registries,
        &session.state,
    )
    .unwrap();
    let timing = view::runway_label(Some(forecast.current().unwrap().value()));
    assert!(
        long.contains(&format!("cold warning in about {timing}")),
        "{long}"
    );
    assert!(long.contains("Weather may change"), "{long}");
    let report = session.command("wait finish").unwrap().0;
    assert!(report.contains("Warnings: cold exposure"), "{report}");
}

#[test]
fn thermal_search_does_not_advertise_below_fusion_infrastructure() {
    let mut session = Session::new_natural(13272638487779952663).unwrap();
    let before = snapshot(&session);
    let report = session.command("thermal find remelt iron").unwrap().0;
    assert!(report.contains("1537.85 C"), "{report}");
    assert!(
        report.contains("graphite refractory arc furnace (assemble 66)"),
        "{report}"
    );
    assert!(report.contains("Needs a local liquid vessel rated at least 1537.85 C: graphite refractory molten metal vessel (place-store 15)"), "{report}");
    for invalid in ["assemble 42", "assemble 46", "place-store 13"] {
        assert!(!report.contains(invalid), "{report}");
    }
    let casting = session.command("thermal find cast iron ingot").unwrap().0;
    assert!(
        casting.contains("graphite refractory ingot mold (assemble 67)"),
        "{casting}"
    );
    let copper = session.command("thermal find melt pure copper").unwrap().0;
    assert!(copper.contains("assemble 42"), "{copper}");
    assert!(copper.contains("place-store 13"), "{copper}");
    assert_eq!(before, snapshot(&session));
}

#[test]
fn smelt_repeat_rejects_invalid_counts_without_admitting_work() {
    let mut session = Session::new_natural(13272638487779952663).unwrap();
    let before = snapshot(&session);
    for prefix in ["smelt", "begin smelt"] {
        for mode in ["repeat", "queue"] {
            for count in ["0", "33", "1.5"] {
                let command = format!("{prefix} iron 1 2 1 1 1 2 {mode} {count}");
                let error = session.command(&command).unwrap_err();
                assert!(error.contains("repeat count"), "{error}");
                assert!(snapshot(&session) == before, "{command} changed state");
            }
        }
    }
    assert!(
        session
            .command("smelt order")
            .unwrap()
            .0
            .contains("No assigned reaction order")
    );
    for command in [
        "smelt resume",
        "smelt cancel",
        "smelt iron 1 2 1 1 1 2 queue 2",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    assert!(session.command("smelt iron 1 2 1 1 1 2 repeat 2").is_err());
    assert!(snapshot(&session) == before);
    // The existing begin contract deliberately completes clock alignment
    // even when a captured order fails, but starts no work.
    let mut manual = Session::new_natural(13272638487779952663).unwrap();
    session.command("wait 1").unwrap();
    manual.command("wait 1").unwrap();
    manual.command("wait boundary").unwrap();
    let error = session
        .command("begin smelt iron 1 2 1 1 1 2 repeat 33")
        .unwrap_err();
    assert!(error.contains("rejected after advancing"), "{error}");
    assert!(error.contains("repeat count"), "{error}");
    assert!(snapshot(&session) == snapshot(&manual));
    assert!(session.state.production().jobs().next().is_none());
}

#[test]
fn smelting_catalog_exposes_requirements_without_mutating_world() {
    let mut session = Session::new_natural(13272638487779952663).unwrap();
    let before = snapshot(&session);
    let report = session.command("smelt").unwrap().0;
    assert!(report.contains("47.852 g pure crushed galena"), "{report}");
    assert!(report.contains("106237.8"), "{report}");
    assert!(report.contains("build-power 18"), "{report}");
    assert!(report.contains("No matching reactant stacks"), "{report}");
    assert!(
        report.contains("No complete local charge route"),
        "{report}"
    );
    assert!(!report.contains("| ready"), "{report}");
    assert!(report.contains("Needs both pure reactants"), "{report}");
    assert!(
        report.contains("Needs local product destination"),
        "{report}"
    );
    assert!(
        report.contains("Needs local residue destination"),
        "{report}"
    );
    for undersized in ["build-power 10", "build-power 12", "build-power 15"] {
        assert!(!report.contains(undersized), "{report}");
    }
    assert!(report.contains("build-power 19"), "{report}");
    assert!(session.command("smelt 1 2 1 1 1 2").is_err());
    let tin = session.command("smelt tin").unwrap().0;
    assert!(tin.contains("75.354 g"), "{tin}");
    assert!(tin.contains("235885.5"), "{tin}");
    assert!(tin.contains("build-power 19"), "{tin}");
    assert!(tin.contains("place-store 14"), "{tin}");
    assert!(tin.contains("No complete local charge route"), "{tin}");
    assert!(session.command("smelt tin 1 2 1 1 1 2").is_err());
    let iron = session.command("smelt iron").unwrap().0;
    assert!(iron.contains("53.229 g pure crushed hematite"), "{iron}");
    assert!(iron.contains("37.23 g direct-reduced iron bloom"), "{iron}");
    assert!(iron.contains("176148"), "{iron}");
    assert!(iron.contains("open ground"), "{iron}");
    assert!(iron.contains("No complete local charge route"), "{iron}");
    assert!(
        iron.contains("Needs local residue destination rated for hot captured carbon monoxide"),
        "{iron}"
    );
    for report in [&tin, &iron] {
        for undersized in [
            "build-power 10",
            "build-power 12",
            "build-power 15",
            "build-power 18",
        ] {
            assert!(!report.contains(undersized), "{report}");
        }
        assert!(report.contains("build-power 19"), "{report}");
    }
    assert!(session.command("smelt iron 1 2 1 1 1 2").is_err());
    assert_eq!(snapshot(&session), before);
    session.command("wait 1").unwrap();
    let before = snapshot(&session);
    for command in [
        "begin smelt iron",
        "begin crush find copper",
        "begin separate find iron",
        "begin screen find stone",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    assert!(
        session
            .command("begin smelt iron 1 2 1 1 1 2")
            .unwrap_err()
            .contains("rejected after advancing")
    );
    assert!(session.state.production().jobs().next().is_none());
}

#[test]
fn natural_camp_assembles_sleep_platform_and_recovers_it_after_rest() {
    use deep_hearth::content::{
        EQUIPMENT_BEDDED_SLEEP_PLATFORM, EQUIPMENT_TIMBER_SLEEP_PLATFORM, FORM_BEDDING_TRAY,
        FORM_BOARD, FORM_CHIP, FORM_LOG, MATERIAL_WOOD,
    };
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::labor::{SleepSurface, local_sleep_platform, local_sleep_surface};
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = natural_camp_after_felling();
    for command in [
        "trek w 1 steady",
        "gather 1 5000 repeat 4",
        "begin craft 14 6 with 1",
        "wait finish",
        "wait boundary",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let catalog = session.command("gear find sleeping platform").unwrap().0;
    assert!(
        catalog.contains("68. timber sleeping platform"),
        "{catalog}"
    );
    session.command("assemble 68").unwrap();
    let bed = local_sleep_platform(&session.state).expect("assembled bed is placed");
    let record = session.state.equipment().get_equipment(bed).unwrap();
    assert_eq!(record.definition(), EQUIPMENT_TIMBER_SLEEP_PLATFORM);
    assert_eq!(record.embodied_mass().milligrams(), 6_800_000);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let index = super::equipment::local_stationary(&session.state)
        .iter()
        .position(|id| *id == bed)
        .unwrap()
        + 1;
    let saved = snapshot(&session);
    assert!(
        session
            .command("sleep")
            .unwrap()
            .0
            .contains("Timber sleeping platform here")
    );
    assert_eq!(snapshot(&session), saved);
    let before = *session.state.survival().player().unwrap();
    assert!(before.wake_debt_ticks() >= 150);
    session.command("sleep 3").unwrap();
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for _ in 0..8 {
        if session.state.player_work().active().is_none() {
            break;
        }
        assert_eq!(
            session.command("wait finish").unwrap(),
            replay.command("wait finish").unwrap()
        );
    }
    assert!(session.state.player_work().active().is_none());
    assert_eq!(snapshot(&session), snapshot(&replay));
    let after = *session.state.survival().player().unwrap();
    assert_eq!(after.wake_debt_ticks(), before.wake_debt_ticks() - 150);
    assert_eq!(
        before
            .hydration()
            .checked_sub(after.hydration())
            .unwrap()
            .microliters(),
        50 * 125
    );
    assert!(after.metabolic_energy() < before.metabolic_energy());

    // A missing consolidated tray cannot be bypassed with loose chips,
    // and a successful upgrade preserves the existing equipment identity.
    let upgrade = format!("upgrade {index} 69");
    let before_missing = snapshot(&session);
    assert!(session.command(&upgrade).is_err());
    assert_eq!(snapshot(&session), before_missing);
    let pack = session
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let logs = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let tray = CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY);
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let log_mass = session
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(logs);
    assert!(
        session
            .command("recipes find bedding tray")
            .unwrap()
            .0
            .contains("119")
    );
    session.command("begin craft 119").unwrap();
    session.command("wait finish").unwrap();
    session.command("wait boundary").unwrap();
    let inventory = session.state.inventory().get_stockpile(pack).unwrap();
    assert_eq!(
        log_mass.checked_sub(inventory.get_mass(logs)),
        Some(Mass::from_milligrams(2_000_000))
    );
    assert_eq!(inventory.get_mass(tray), Mass::from_milligrams(2_000_000));
    session.command(&upgrade).unwrap();
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(tray),
        Mass::ZERO
    );
    assert_eq!(local_sleep_platform(&session.state), Some(bed));
    assert_eq!(
        local_sleep_surface(&session.state),
        SleepSurface::BeddedPlatform
    );
    let record = session.state.equipment().get_equipment(bed).unwrap();
    assert_eq!(record.definition(), EQUIPMENT_BEDDED_SLEEP_PLATFORM);
    assert_eq!(record.embodied_mass().milligrams(), 8_800_000);
    let before = *session.state.survival().player().unwrap();
    let expected_reduction = (1_000_000 - before.wetness_ppm()) / 40_000;
    let sleep_report = session.command("sleep").unwrap().0;
    assert!(sleep_report.contains("removes 4 wake-debt ticks per tick"));
    assert!(sleep_report.contains(&format!(
        "generated-air cooling reduced by {expected_reduction}%"
    )));
    let awake_forecast = deep_hearth::survival::assess_player_unheated_comfort_runway(
        &session.registries,
        &session.state,
    )
    .unwrap();
    assert!(before.wake_debt_ticks() >= 200);
    session.command("sleep 3").unwrap();
    let asleep_forecast = deep_hearth::survival::assess_player_unheated_comfort_runway(
        &session.registries,
        &session.state,
    )
    .unwrap();
    if let Some(awake) = awake_forecast.current() {
        assert!(
            asleep_forecast
                .current()
                .is_none_or(|asleep| asleep.value() >= awake.value())
        );
    } else {
        assert!(asleep_forecast.current().is_none());
    }
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for _ in 0..8 {
        if session.state.player_work().active().is_none() {
            break;
        }
        assert_eq!(
            session.command("wait finish").unwrap(),
            replay.command("wait finish").unwrap()
        );
    }
    assert!(session.state.player_work().active().is_none());
    assert_eq!(snapshot(&session), snapshot(&replay));
    let after = *session.state.survival().player().unwrap();
    assert_eq!(after.wake_debt_ticks(), before.wake_debt_ticks() - 200);
    assert_eq!(
        before
            .hydration()
            .checked_sub(after.hydration())
            .unwrap()
            .microliters(),
        50 * 125
    );
    assert!(after.metabolic_energy() < before.metabolic_energy());
    session.command(&format!("take {index}")).unwrap();
    assert!(local_sleep_platform(&session.state).is_none());
    assert_eq!(local_sleep_surface(&session.state), SleepSurface::Ground);
    assert!(session.command("sleep").unwrap().0.contains("Bare ground"));
    // Placing the carried platform again restores the benefit; recovery then
    // returns the complete embodied input through ordinary equipment custody.
    let carried = session
        .state
        .logistics()
        .carried_equipment()
        .position(|id| id == bed)
        .unwrap()
        + 1;
    session.command(&format!("equip {carried}")).unwrap();
    session.command("drop").unwrap();
    assert_eq!(local_sleep_platform(&session.state), Some(bed));
    let index = super::equipment::local_stationary(&session.state)
        .iter()
        .position(|id| *id == bed)
        .unwrap()
        + 1;
    session.command(&format!("recover {index}")).unwrap();
    assert!(local_sleep_platform(&session.state).is_none());
    let inventory = session.state.inventory().get_stockpile(pack).unwrap();
    assert_eq!(inventory.get_mass(tray), Mass::from_milligrams(2_000_000));
    let board_mass = inventory.get_mass(boards);
    let chip_mass = inventory.get_mass(chips);
    session.command("begin craft 120").unwrap();
    session.command("wait finish").unwrap();
    let inventory = session.state.inventory().get_stockpile(pack).unwrap();
    assert_eq!(inventory.get_mass(tray), Mass::ZERO);
    assert_eq!(
        inventory.get_mass(boards).checked_sub(board_mass),
        Some(Mass::from_milligrams(800_000))
    );
    assert_eq!(
        inventory.get_mass(chips).checked_sub(chip_mass),
        Some(Mass::from_milligrams(1_200_000))
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_camp_sleep_spends_provisions_recovers_debt_and_replays() {
    use deep_hearth::matter::calculate_matter_accounting;
    let mut session = natural_camp_after_felling();
    session.command("wait boundary").unwrap();
    let before = *session.state.survival().player().unwrap();
    assert!(before.wake_debt_ticks() > 100);
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let saved = snapshot(&session);
    for command in ["sleep 0", "sleep 481", "wake"] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), saved);
    }
    let report = session.command("sleep 3").unwrap().0;
    assert!(report.contains("Sleeping for 3m"), "{report}");
    assert!(matches!(
        session.state.player_work().active(),
        Some(PlayerWork::Sleeping { .. })
    ));
    let checkpoint = snapshot(&session);
    assert!(session.command("trek e 1").is_err());
    assert_eq!(snapshot(&session), checkpoint);
    let encoded: serde_json::Value = serde_json::from_slice(&checkpoint).unwrap();
    let mut forged_debt = encoded.clone();
    forged_debt["state"]["systems"]["survival"]["player"]["wake_debt_ticks"] =
        serde_json::json!(deep_hearth::survival::MAX_WAKE_DEBT_TICKS + 1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged_debt)
            .unwrap()
            .into_state(&session.registries)
            .is_err()
    );
    let mut forged_schedule = encoded;
    forged_schedule["state"]["systems"]["player_work"]["active"]["Sleeping"]["work"]["completes_at"] =
        serde_json::json!(session.state.tick().value() + deep_hearth::labor::MAX_SLEEP_TICKS + 1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged_schedule)
            .unwrap()
            .into_state(&session.registries)
            .is_err()
    );
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for _ in 0..8 {
        if session.state.player_work().active().is_none() {
            break;
        }
        assert_eq!(
            session.command("wait finish").unwrap(),
            replay.command("wait finish").unwrap()
        );
    }
    assert!(session.state.player_work().active().is_none());
    assert_eq!(snapshot(&session), snapshot(&replay));
    let after = *session.state.survival().player().unwrap();
    assert_eq!(after.wake_debt_ticks(), before.wake_debt_ticks() - 100);
    assert_eq!(
        before
            .hydration()
            .checked_sub(after.hydration())
            .unwrap()
            .microliters(),
        50 * 125
    );
    assert!(after.metabolic_energy() < before.metabolic_energy());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    session.command("sleep 3").unwrap();
    session.command("wait 72").unwrap();
    let before_wake = *session.state.survival().player().unwrap();
    let tick = session.state.control_tick();
    session.command("wake").unwrap();
    assert!(session.state.player_work().active().is_none());
    assert_eq!(session.state.control_tick(), tick);
    assert_eq!(*session.state.survival().player().unwrap(), before_wake);
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

fn natural_adze_materials() -> Session {
    let mut session = Session::new_natural(2937288351431155260).unwrap();
    for command in [
        "trek e 5 steady",
        "trek s 4 steady",
        "trek w 4 steady",
        "trek s 3 steady",
        "begin gather 1 3000",
        "wait finish",
        "trek e 9 steady",
        "descend s",
        "trek s 5 steady",
        "begin gather 1 3000",
        "wait finish",
        "begin craft 7",
        "wait finish",
        "begin craft 8",
        "wait finish",
    ] {
        session
            .command(command)
            .unwrap_or_else(|err| panic!("{command}: {err:?}"));
    }
    session
}

#[test]
fn assemble_equip_matches_explicit_custody_and_selection() {
    let mut combined = natural_adze_materials();
    let before = snapshot(&combined);
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&combined.registries)
            .unwrap(),
        seed: None,
    };
    for invalid in [
        "assemble 0 equip",
        "assemble 23 equip extra",
        "assemble 23 from 0 equip",
    ] {
        assert!(combined.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&combined), before);
    }
    let receipt = combined.command("assemble 23 equip").unwrap().0;
    assert!(receipt.contains("Assembled and picked up"), "{receipt}");
    assert!(receipt.contains("Holding"), "{receipt}");
    for command in ["assemble 23", "take 1", "equip 1"] {
        manual.command(command).unwrap();
    }
    assert_eq!(snapshot(&combined), snapshot(&manual));
    validate_persistable_state(&combined.registries, &combined.state).unwrap();
}

fn natural_camp_after_felling() -> Session {
    let mut session = natural_adze_materials();
    for command in [
        "assemble 23 equip",
        "build-fire",
        "feed-fire 1 4",
        "trek w 1 steady",
    ] {
        session
            .command(command)
            .unwrap_or_else(|err| panic!("{command}: {err:?}"));
    }
    let before_preview = snapshot(&session);
    let report = session.command("look at -308 0 -109").unwrap().0;
    assert!(report.contains("Break target: standing tree"), "{report}");
    assert!(report.contains("Felling preview: ready"), "{report}");
    let wood = session
        .state
        .world()
        .tree_at(VoxelCoord::new(-308, 0, -109))
        .unwrap()
        .wood_at(session.state.tick());
    assert!(
        report.contains(&format!("{} g current standing timber", view::grams(wood))),
        "{report}"
    );
    assert_eq!(snapshot(&session), before_preview);
    let duration = report
        .lines()
        .find_map(|line| line.strip_prefix("Felling preview: ready | "))
        .and_then(|line| line.split_once(" | "))
        .expect("validated felling duration")
        .0;
    let report = session.command("break at -308 0 -109").unwrap().0;
    assert!(
        matches!(
            session.state.player_work().active(),
            Some(PlayerWork::TreeFelling { .. })
        ),
        "{report}"
    );
    let Some(PlayerWork::TreeFelling { work }) = session.state.player_work().active() else {
        panic!("expected active tree felling");
    };
    let scheduled = work
        .completes_at()
        .checked_duration_since(work.started_at());
    assert_eq!(
        duration,
        view::runway_label(scheduled.map(|span| span.value()))
    );
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);
    let report = session.command("wait finish").unwrap().0;
    assert!(report.contains("Tree felled"), "{report}");
    assert!(
        report.contains("Use 'trek toward -308 0 -109' to approach the pile"),
        "{report}"
    );
    assert!(session.state.player_work().active().is_none());
    let report = session.command("look at -308 0 -109").unwrap().0;
    assert!(!report.contains("Break target: standing tree"), "{report}");
    session
}

#[test]
fn natural_tree_sighting_offers_exact_aim_when_footing_is_higher() {
    let mut session = Session::new_natural(9_763_642_500_226_466_864).unwrap();
    for command in [
        "trek e 10 rugged steady",
        "trek s 3 rugged steady",
        "trek w 16 rugged steady",
        "trek s 12 rugged steady",
        "trek w 7 rugged steady",
        "trek e 2 rugged steady",
        "trek s 1 rugged steady",
    ] {
        session.command(command).unwrap();
    }
    let before = snapshot(&session);
    let report = session.command("look").unwrap().0;
    assert!(
        report.contains(
            "Visible pinyon pine 1 south, 1 down at (51,0,-55) (aim at trunk: 'look at 51 0 -55'"
        ),
        "{report}"
    );
    let aimed = session.command("look at 51 0 -55").unwrap().0;
    assert!(aimed.contains("Break target: standing tree"), "{aimed}");
    assert!(aimed.contains("gear find adze"), "{aimed}");
    assert_eq!(snapshot(&session), before);
}

#[test]
fn natural_flint_component_search_reveals_its_assembly_route() {
    let mut session = Session::new_natural(4_756_008_237_565_420_688).unwrap();
    for command in [
        "trek w 6 rugged steady",
        "trek n 1 rugged steady",
        "begin gather 1 300",
        "wait finish",
        "craft 99",
        "wait finish",
    ] {
        session.command(command).unwrap();
    }
    let before = snapshot(&session);
    let catalog = session
        .command("gear find KNAPPED FLINT CUTTING HEAD")
        .unwrap()
        .0;
    assert!(
        catalog.contains("58. hafted flint woodworking knife"),
        "{catalog}"
    );
    assert!(
        catalog.contains("needs 200 g wood handle (have 0 g)"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    for command in [
        "trek w 5 rugged steady",
        "trek n 1 steady",
        "begin gather 1 3000",
        "wait finish",
        "craft 8",
        "wait finish",
    ] {
        session.command(command).unwrap();
    }
    let before = snapshot(&session);
    let catalog = session
        .command("gear find knapped flint cutting head")
        .unwrap()
        .0;
    assert!(
        catalog.contains("58. hafted flint woodworking knife | 420 g | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let assembled = session.command("assemble 58").unwrap().0;
    assert!(assembled.contains("Assembled hafted flint woodworking knife"));
}

#[test]
fn natural_stone_adze_fells_reachable_tree_on_raised_ground() {
    let mut session = natural_camp_after_felling();
    session.command("trek toward -308 0 -109").unwrap();
    let before = snapshot(&session);
    let report = session.command("gather").unwrap().0;
    assert!(report.contains("Bulk source:"), "{report}");
    assert!(
        report.contains("haul gather N TOTAL_GRAMS LOAD_GRAMS"),
        "{report}"
    );
    assert_eq!(snapshot(&session), before);
}

#[test]
fn recipe_catalog_projects_equipped_work_and_exposes_missing_tool() {
    let mut session = natural_camp_after_felling();
    for command in ["trek w 1 steady", "begin gather 1 5000", "wait finish"] {
        session.command(command).unwrap();
    }
    let before = snapshot(&session);
    let recipes = session
        .command("recipes find shape timber boards")
        .unwrap()
        .0;
    let projection = recipes
        .lines()
        .find_map(|line| line.split_once("; with 1: ").map(|(_, time)| time))
        .expect("equipped adze duration");
    assert!(recipes.contains("Projected work per batch: by hand: "));
    assert_ne!(projection, "not projected");
    let unavailable = session.command("recipes find rip timber boards").unwrap().0;
    assert!(unavailable.contains("materials for "));
    assert!(unavailable.contains("blocked: no suitable local or carried equipment"));
    assert!(!unavailable.contains("Projected work per batch"));
    assert_eq!(snapshot(&session), before);

    let started = session.command("begin craft 14 with 1").unwrap().0;
    assert!(
        started.contains(&format!("scheduled completion in {projection}")),
        "{started}"
    );
}

#[test]
fn natural_post_mounts_equipment_and_storage_with_conserved_loads() {
    use deep_hearth::core::quantity::{Force, Mass};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::{
        PlayerSupportTarget, StructuralLoadKind, calculate_weight_force_ceiling,
        player_structural_support_options,
    };

    let mut session = natural_camp_after_felling();
    let run = |session: &mut Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|e| panic!("{command}: {e}"))
            .0
    };
    for command in [
        "trek w 1 steady",
        "begin gather 1 5000",
        "wait finish",
        "begin build-at 2 -309 0 -109",
        "wait finish",
        // Approach the post off-center. The former centered trek now
        // legitimately targets its top instead of walking through it.
        "n 2",
        "wait 10",
        "w 20",
        "wait 10",
        "ground",
        "stash 1 stone 500",
        "drop",
    ] {
        run(&mut session, command);
    }
    let before = snapshot(&session);
    let catalog = run(&mut session, "structures");
    assert!(
        catalog.contains("Mount equipment #1 on member #1 | ready"),
        "{catalog}"
    );
    assert!(
        catalog.contains("Mount storage #2 on member #1 | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let options = player_structural_support_options(&session.registries, &session.state);
    assert_eq!(options.len(), 2);
    let equipment_option = options[0].clone();
    let PlayerSupportTarget::Equipment(equipment) = equipment_option.target() else {
        panic!("expected equipment");
    };
    let PlayerSupportTarget::Stockpile(storage) = options[1].target() else {
        panic!("expected storage");
    };
    let member = equipment_option.member();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let gravity = session.registries.core().gravity();
    let weight =
        |grams: u64| calculate_weight_force_ceiling(Mass::from_milligrams(grams * 1000), gravity);
    let load = |session: &Session, kind| {
        session
            .state
            .structures()
            .get_element(member)
            .unwrap()
            .load(kind)
    };

    run(&mut session, "support 1");
    let mounted = snapshot(&session);
    assert!(
        equipment_option
            .execute(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), mounted);
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(equipment)
            .unwrap()
            .supported_by(),
        Some(member)
    );
    assert_eq!(load(&session, StructuralLoadKind::Equipment), weight(1000));
    run(&mut session, "support 2");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(storage)
            .unwrap()
            .supported_by(),
        Some(member)
    );
    assert_eq!(
        load(&session, StructuralLoadKind::StoredMatter),
        weight(500)
    );
    run(&mut session, "stash 1 stone 250");
    assert_eq!(
        load(&session, StructuralLoadKind::StoredMatter),
        weight(750)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);

    let unload = player_structural_support_options(&session.registries, &session.state)[0].clone();
    // Keep the clear side approach for the return. Move the whole body
    // outside the post cell before testing distant dismantling admission.
    for command in ["e 20", "wait 10", "e 2", "wait 10"] {
        run(&mut session, command);
    }
    run(&mut session, "wait boundary");
    assert!(player_structural_support_options(&session.registries, &session.state).is_empty());
    let away = snapshot(&session);
    assert!(
        unload
            .execute(&session.registries, &mut session.state)
            .is_err()
    );
    let blocked = session.command("dismantle-member 1").unwrap_err();
    assert!(
        blocked.contains("still carries external loads"),
        "{blocked}"
    );
    assert_eq!(snapshot(&session), away);
    run(&mut session, "w 20");
    run(&mut session, "wait 10");
    run(&mut session, "support 1");
    run(&mut session, "support 2");
    assert_eq!(load(&session, StructuralLoadKind::Equipment), Force::ZERO);
    assert_eq!(
        load(&session, StructuralLoadKind::StoredMatter),
        Force::ZERO
    );
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(equipment)
            .unwrap()
            .supported_by(),
        None
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(storage)
            .unwrap()
            .supported_by(),
        None
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_camp_reconfigures_supports_and_recovers_redundant_post() {
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::{
        PlayerSupportTarget, StructuralElementId, StructuralLifecycle,
        player_structural_support_options,
    };

    let mut session = natural_camp_after_felling();
    for command in [
        "trek w 1 steady",
        "gather 1 5000 repeat 4",
        "wait boundary",
        "build-at 2 -309 0 -109",
        "wait finish",
        "build-at 2 -308 0 -108",
        "wait finish",
        "build-at 2 -309 0 -108",
        "wait finish",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let first = StructuralElementId::new(1);
    let second = StructuralElementId::new(2);
    let joint = StructuralElementId::new(3);
    let supports = |session: &Session| {
        session
            .state
            .structures()
            .supports(joint)
            .unwrap()
            .collect::<Vec<_>>()
    };
    assert_eq!(supports(&session), vec![first, second]);
    assert!(session.command("dismantle-member 1").is_err());
    let option = |session: &Session, bearing, linking| {
        player_structural_support_options(&session.registries, &session.state)
            .into_iter()
            .enumerate()
            .find(|(_, option)| {
                option.target() == PlayerSupportTarget::Member(joint)
                    && option.member() == bearing
                    && option.mounting() == linking
            })
            .unwrap_or_else(|| panic!("missing load path: {bearing:?}, link={linking}"))
    };
    let before = snapshot(&session);
    let catalog = session.command("structures").unwrap().0;
    assert!(
        catalog.contains("Detach member #3 from member #1 | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let (index, stale) = option(&session, first, false);
    assert!(stale.collapse_label().is_none());
    assert!(
        session
            .command(&format!("support {} collapse", index + 1))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    session.command(&format!("support {}", index + 1)).unwrap();
    assert_eq!(supports(&session), vec![second]);
    let detached = snapshot(&session);
    assert!(
        stale
            .execute(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), detached);
    let (index, blocked) = option(&session, second, false);
    assert!(blocked.assessment().is_err());
    assert!(session.command(&format!("support {}", index + 1)).is_err());
    assert_eq!(snapshot(&session), detached);
    let (index, relink) = option(&session, first, true);
    assert!(relink.assessment().is_ok());
    session.command(&format!("support {}", index + 1)).unwrap();
    assert_eq!(supports(&session), vec![first, second]);
    let restored = snapshot(&session);
    assert!(
        blocked
            .execute_collapse(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), restored);
    let (index, _) = option(&session, first, false);
    session.command(&format!("support {}", index + 1)).unwrap();
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    session.command("dismantle-member 1").unwrap();
    replay.command("dismantle-member 1").unwrap();
    let report = session.command("wait finish").unwrap().0;
    assert!(report.contains("Recovered 3250 g"), "{report}");
    assert_eq!(report, replay.command("wait finish").unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(session.state.structures().get_element(first).is_none());
    assert_eq!(supports(&session), vec![second]);
    assert_eq!(
        session
            .state
            .structures()
            .get_element(joint)
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Active
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let (index, destructive) = option(&session, second, false);
    assert_eq!(
        destructive.collapse_label().as_deref(),
        Some("Collapse member #3 from member #2 | WARNING: fail #3")
    );
    let before_collapse = snapshot(&session);
    assert!(
        session
            .command("structures")
            .unwrap()
            .0
            .contains("WARNING: fail #3")
    );
    assert_eq!(snapshot(&session), before_collapse);
    let command = format!("support {} collapse", index + 1);
    let report = session.command(&command).unwrap().0;
    assert!(
        report.contains("Completed: Collapse member #3 from member #2 | WARNING: fail #3"),
        "{report}"
    );
    assert_eq!(report, replay.command(&command).unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(supports(&session).is_empty());
    assert_eq!(
        session
            .state
            .structures()
            .get_element(joint)
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Failed
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    let collapsed = snapshot(&session);
    replay.state = serde_json::from_slice::<LoadedSaveEnvelope>(&collapsed)
        .unwrap()
        .into_state(&replay.registries)
        .unwrap();
    assert!(
        destructive
            .execute_collapse(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), collapsed);
    for id in [2, 3] {
        let command = format!("dismantle-member {id}");
        session.command(&command).unwrap();
        replay.command(&command).unwrap();
        assert_eq!(
            session.command("wait finish").unwrap().0,
            replay.command("wait finish").unwrap().0
        );
    }
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(session.state.structures().elements().count(), 0);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_camp_builds_and_recovers_grounded_board_panel() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::logistics::project_player_standing_space;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::StructuralLifecycle;

    let mut session = natural_camp_after_felling();
    for command in [
        "trek w 1 steady",
        "gather 1 5000 repeat 4",
        "begin craft 14 9 with 1",
        "wait finish",
        "wait boundary",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let before = snapshot(&session);
    let preview = session.command("plan-at 5 -309 0 -109").unwrap().0;
    assert!(
        preview.contains("Ready: grounded timber panel"),
        "{preview}"
    );
    assert!(preview.contains("Requires 6500 g"), "{preview}");
    assert!(session.command("plan-at 5 -309 2 -109").is_err());
    assert_eq!(snapshot(&session), before);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let panel = VoxelCoord::new(-309, 0, -109);
    let above = VoxelCoord::new(-309, 1, -109);
    assert!(project_player_standing_space(
        &session.registries,
        &session.state,
        panel
    ));
    assert!(!project_player_standing_space(
        &session.registries,
        &session.state,
        above
    ));

    // Use exact-local supply rather than hauling it back into the pack.
    session.command("ground").unwrap();
    session.command("stash 1 5 6500").unwrap();
    let preview = session.command("plan-at 1:1 -309 0 -109").unwrap().0;
    assert!(
        preview.contains("Ready: grounded timber panel"),
        "{preview}"
    );
    session.command("build-at 1:1 -309 0 -109").unwrap();
    let member = session.state.structures().elements().next().unwrap();
    let id = member.id();
    assert!(member.is_grounded());
    assert_eq!(member.embodied_mass(), Mass::from_milligrams(6_500_000));
    assert_eq!(member.bounds().min(), panel);
    assert_eq!(member.lifecycle(), StructuralLifecycle::Planned);
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let result = session.command("wait finish").unwrap().0;
    assert!(result.contains("now load-bearing"), "{result}");
    assert_eq!(result, replay.command("wait finish").unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        session
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Active
    );
    assert!(!project_player_standing_space(
        &session.registries,
        &session.state,
        panel
    ));
    assert!(project_player_standing_space(
        &session.registries,
        &session.state,
        above
    ));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    session
        .command(&format!("dismantle-member {} to 1", id.value()))
        .unwrap();
    let result = session.command("wait finish").unwrap().0;
    assert!(
        result.contains("Recovered 6500 g of structural materials"),
        "{result}"
    );
    assert!(session.state.structures().get_element(id).is_none());
    assert!(project_player_standing_space(
        &session.registries,
        &session.state,
        panel
    ));
    assert!(!project_player_standing_space(
        &session.registries,
        &session.state,
        above
    ));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].mass(),
        Mass::from_milligrams(6_500_000)
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_camp_builds_grounded_shelter_from_felled_timber() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = natural_camp_after_felling();
    for command in [
        "trek w 1 steady",
        "gather 1 5000 repeat 4",
        "begin craft 14 9 with 1",
        "wait finish",
    ] {
        session
            .command(command)
            .unwrap_or_else(|err| panic!("{command}: {err:?}"));
    }
    session.command("wait 1").unwrap();
    let off_boundary = snapshot(&session);
    for command in ["plan-at 2 -309 0 -109", "build-at 2 -309 0 -109"] {
        let error = session.command(command).unwrap_err();
        assert!(
            error.contains("Run 'wait boundary', then retry."),
            "{error}"
        );
        assert_eq!(snapshot(&session), off_boundary);
    }
    session.command("wait boundary").unwrap();
    let before = snapshot(&session);
    let catalog = session.command("plan-at").unwrap().0;
    assert!(
        catalog.contains("2. timber log | posts and framing"),
        "{catalog}"
    );
    assert!(
        catalog.contains("5. timber board | grounded and supported panels"),
        "{catalog}"
    );
    assert!(catalog.contains("recipes find timber board"), "{catalog}");
    assert_eq!(snapshot(&session), before);
    assert!(session.command("plan-at 2 -309 2 -109").is_err());
    assert_eq!(snapshot(&session), before);
    let preview = session.command("plan-at 2 -309 0 -109").unwrap().0;
    assert!(preview.contains("Ready: grounded timber post"), "{preview}");
    assert!(
        preview.contains("Requires 3250 g from stack 2"),
        "{preview}"
    );
    assert!(preview.contains("scheduled work 1m 59s"), "{preview}");
    assert_eq!(snapshot(&session), before);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    for command in [
        "build-at 2 -309 0 -109",
        "build-at 2 -309 1 -109",
        "build-at 2 -309 2 -109",
        "build-at 5 -308 2 -109",
    ] {
        let before = snapshot(&session);
        let preview = session
            .command(&command.replace("build-at", "plan-at"))
            .unwrap()
            .0;
        let duration = preview
            .split_once("scheduled work ")
            .unwrap()
            .1
            .split('.')
            .next()
            .unwrap();
        assert_eq!(snapshot(&session), before);
        let report = session.command(command).unwrap().0;
        assert!(
            report.contains(&format!("scheduled completion in {duration}")),
            "{report}"
        );
        assert!(
            report.contains("Structural construction started"),
            "{report}"
        );
        let report = session.command("wait finish").unwrap().0;
        assert!(report.contains("now load-bearing"), "{report}");
    }
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    exercise_timber_post_contact(&mut session);
    session.command("ground").unwrap();
    let before = snapshot(&session);
    let catalog = session.command("structures").unwrap().0;
    assert!(catalog.contains("Active at (-308,2,-109)"), "{catalog}");
    assert!(catalog.contains("dismantle-member 4 | ready"), "{catalog}");
    assert!(
        catalog.contains("dismantle-member 4 to 1 | ready"),
        "{catalog}"
    );
    assert!(
        catalog.contains("still supports dependent members"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    for command in [
        "dismantle-member 0",
        "dismantle-member 999999",
        "dismantle-member 3",
        "finish-member 4",
        "cancel-plan 4",
        "dismantle-member 4 to 999",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    assert!(
        session
            .command("dismantle-member 4 to 1")
            .unwrap()
            .0
            .contains("Started structural dismantling #4")
    );
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let result = session.command("wait finish").unwrap().0;
    assert!(
        result.contains("Recovered 6500 g of structural materials into local stockpile"),
        "{result}"
    );
    assert_eq!(result, replay.command("wait finish").unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Open)
    );
    assert_eq!(session.state.structures().elements().count(), 3);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].mass(),
        deep_hearth::core::quantity::Mass::from_milligrams(6_500_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

/// Branch from the ordinarily built shelter, not a provisioned body fixture.
fn exercise_timber_post_contact(session: &mut Session) {
    use deep_hearth::spatial::NANOMETERS_PER_VOXEL;
    let before = snapshot(session);
    let here = session.player_position().unwrap();
    let post = deep_hearth::spatial::VoxelCoord::new(-309, 0, -109);
    assert_eq!(here.x(), post.x() + 1);
    assert_eq!(here.y(), post.y());
    assert_eq!(here.z(), post.z());
    assert!(!deep_hearth::logistics::project_player_standing_space(
        &session.registries,
        &session.state,
        post,
    ));
    session.command("center").unwrap();
    session.command("w 20").unwrap();
    session.command("wait 10").unwrap();
    let width = session
        .registries
        .survival()
        .physiology()
        .locomotion()
        .body_width()
        .micrometers() as i64
        * 1000;
    let expected = post.x() * NANOMETERS_PER_VOXEL + 535_355_339 + width / 2;
    let body = session.state.logistics().player().unwrap().body();
    assert_eq!(body.foot_position().x_nanometers(), expected);
    // Recovery of a valid stopped contact must not introduce a penetration.
    let contact = snapshot(session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&contact)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(session), contact);
    session.command("e 20").unwrap();
    session.command("wait 10").unwrap();
    assert!(
        session
            .state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position()
            .x_nanometers()
            > expected
    );
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(session), before);
}

#[test]
fn gathering_catalog_matches_the_reserve_limited_default_command() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::labor::PlayerWorkStartError;
    use deep_hearth::surface::{
        SurfaceGatheringError, assess_affordable_player_gathering_mass,
        assess_player_surface_gathering_option_admission,
    };

    let mut session = Session::new(24318).unwrap();
    for _ in 0..3 {
        session.command("e 20").unwrap();
        session.command("wait 10").unwrap();
    }
    let option = player_surface_gathering_options(&session.registries, &session.state).unwrap()[0];
    let ceiling = option.suggested_mass_at(&session.state);
    let mut saved: serde_json::Value = serde_json::from_slice(&snapshot(&session)).unwrap();
    let player = &mut saved["state"]["systems"]["survival"]["player"];
    player["metabolic_energy"] = serde_json::json!(0);
    let depleted = serde_json::from_value::<LoadedSaveEnvelope>(saved.clone())
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let Err(SurfaceGatheringError::PlayerWork(PlayerWorkStartError::InsufficientMetabolicEnergy {
        required,
        ..
    })) = assess_player_surface_gathering_option_admission(
        &session.registries,
        &depleted,
        option,
        ceiling,
    )
    else {
        panic!("stone gathering should require metabolic reserves");
    };
    saved["state"]["systems"]["survival"]["player"]["metabolic_energy"] =
        serde_json::json!(required.nanojoules() / 2);
    session.state = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let expected = assess_affordable_player_gathering_mass(
        &session.registries,
        &session.state,
        option,
        ceiling,
    )
    .unwrap();
    assert!(expected > Mass::ZERO && expected < ceiling);
    let before = snapshot(&session);
    let catalog = session.command("gather").unwrap().0;
    assert!(
        catalog.contains(&format!("default {} g", view::grams(expected))),
        "{catalog}"
    );
    assert!(
        !catalog.contains("Default batch currently blocked"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let mut maximum = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let report = session.command("gather 1").unwrap().0;
    let Some(PlayerWork::SurfaceGathering { work }) = session.state.player_work().active() else {
        panic!("{report}");
    };
    assert_eq!(work.gathered_mass(), expected);
    let max_report = maximum.command("gather 1 max").unwrap().0;
    let Some(PlayerWork::SurfaceGathering { work }) = maximum.state.player_work().active() else {
        panic!("{max_report}");
    };
    assert_eq!(work.gathered_mass(), expected);
    assert_eq!(snapshot(&maximum), snapshot(&session));
}

#[test]
fn eating_at_slow_boundary_refreshes_the_exact_selected_cohort() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait work",
        "wait boundary",
    ] {
        session.command(command).unwrap();
    }
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK - 1 {
        session
            .step(PlayerDirectControlInput::NEUTRAL, &mut String::new())
            .unwrap();
    }
    assert!(
        session
            .state
            .control_tick()
            .checked_next()
            .unwrap()
            .is_simulation_boundary()
    );
    let (report, _) = session.command("eat 1").unwrap();
    assert!(report.contains("Eating started:"), "{report}");
    assert!(!report.contains("became stale"), "{report}");
    assert!(matches!(
        session.state.player_work().active(),
        Some(PlayerWork::Eating { .. })
    ));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

/// Arrange a real slow-boundary warning without replacing runtime stepping.
fn prepare_thirst_warning_boundary() -> Session {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait work",
        "wait boundary",
    ] {
        session.command(command).unwrap();
    }
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK - 1 {
        session
            .step(PlayerDirectControlInput::NEUTRAL, &mut String::new())
            .unwrap();
    }
    assert!(
        session
            .state
            .control_tick()
            .checked_next()
            .unwrap()
            .is_simulation_boundary()
    );
    let mut saved: serde_json::Value = serde_json::from_slice(&snapshot(&session)).unwrap();
    saved["state"]["systems"]["survival"]["player"]["hydration"] = serde_json::json!(
        session
            .registries
            .survival()
            .physiology()
            .thirsty_below()
            .microliters()
    );
    session.state = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    session
}

#[test]
fn eating_alignment_does_not_continue_past_a_new_survival_warning() {
    let mut session = prepare_thirst_warning_boundary();
    let before = session.state.control_tick();
    let output = session.command("eat 1").unwrap().0;
    assert_eq!(
        session.state.control_tick(),
        before.checked_next().unwrap(),
        "{output}"
    );
    assert!(session.state.player_work().active().is_none(), "{output}");
}

#[test]
fn repeated_gathering_does_not_wait_through_a_warning_on_its_admission_frame() {
    let mut session = prepare_thirst_warning_boundary();
    let before = session.state.control_tick();
    let output = session.command("gather 1 100 repeat 2").unwrap().0;
    assert_eq!(
        session.state.control_tick(),
        before.checked_next().unwrap(),
        "{output}"
    );
    assert!(output.contains("0 batches completed"), "{output}");
}

#[test]
fn work_gather_does_not_wait_through_a_warning_during_alignment() {
    let mut session = prepare_thirst_warning_boundary();
    let before = session.state.control_tick();
    let output = session.command("work gather 1 100").unwrap().0;
    assert_eq!(
        session.state.control_tick(),
        before.checked_next().unwrap(),
        "{output}"
    );
    assert!(output.contains("Begin interrupted"), "{output}");
    assert!(session.state.player_work().active().is_none());
}

#[test]
fn named_food_selection_matches_numbered_cohort_without_guessing_a_different_material() {
    let mut by_name = Session::new(24318).unwrap();
    let mut by_row = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 500", "wait work"] {
        by_name.command(command).unwrap();
        by_row.command(command).unwrap();
    }
    let before = snapshot(&by_name);
    assert_eq!(snapshot(&by_row), before);
    assert!(
        by_name.command("eat crushed stone").is_err(),
        "a missing named material must not select an unrelated food"
    );
    assert_eq!(snapshot(&by_name), before);
    let (named, _) = by_name.command("eat BERRIES").unwrap();
    let (numbered, _) = by_row.command("eat 1").unwrap();
    assert!(named.contains("Eating started:"), "{named}");
    assert!(numbered.contains("Eating started:"), "{numbered}");
    assert_eq!(snapshot(&by_name), snapshot(&by_row));
    by_name.command("wait finish").unwrap();
    by_row.command("wait finish").unwrap();
    assert_eq!(snapshot(&by_name), snapshot(&by_row));
}

#[test]
fn gathering_total_matches_manual_batches_and_reports_shortfall() {
    let mut target = Session::new_natural(5_459_525_605_727_333_736).unwrap();
    let mut manual = Session::new_natural(5_459_525_605_727_333_736).unwrap();
    for session in [&mut target, &mut manual] {
        session.command("trek toward 123 -11 -159").unwrap();
        session.command("wait boundary").unwrap();
    }
    let before = snapshot(&target);
    for invalid in [
        "gather 1 total 0",
        "gather 1 total 5 repeat 2",
        "work gather 1 total 5",
    ] {
        assert!(target.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&target), before);
    }
    let output = target.command("gather 1 total 5500.125").unwrap().0;
    assert!(
        output.contains("Gather total: 5500.125 of 5500.125 g collected (0 g remaining)."),
        "{output}"
    );
    for command in ["gather 1 5000 repeat 1", "gather 1 500.125 repeat 1"] {
        manual.command(command).unwrap();
    }
    assert_eq!(snapshot(&target), snapshot(&manual));
    let output = target.command("gather 1 total 500").unwrap().0;
    assert!(
        output.contains("Gather total: 268.204 of 500 g collected (231.796 g remaining)."),
        "{output}"
    );
    manual.command("gather 1 max repeat 1").unwrap();
    assert_eq!(snapshot(&target), snapshot(&manual));
    validate_persistable_state(&target.registries, &target.state).unwrap();
}

#[test]
fn gathering_total_stages_exact_mass_without_using_pack() {
    let mut target = Session::new_natural(5_459_525_605_727_333_736).unwrap();
    let mut manual = Session::new_natural(5_459_525_605_727_333_736).unwrap();
    for session in [&mut target, &mut manual] {
        for command in ["trek toward 123 -11 -159", "ground", "wait boundary"] {
            session.command(command).unwrap();
        }
    }
    let output = target.command("gather 1 total 5500.125 to 1").unwrap().0;
    assert!(
        output.contains("Gather total: 5500.125 of 5500.125 g collected (0 g remaining)."),
        "{output}"
    );
    for command in [
        "gather 1 5000 repeat 1 to 1",
        "gather 1 500.125 repeat 1 to 1",
    ] {
        manual.command(command).unwrap();
    }
    assert_eq!(snapshot(&target), snapshot(&manual));
    let inventory = project_player_inventory(&target.registries, &target.state).unwrap();
    assert!(inventory.carried().stacks().is_empty());
    assert_eq!(
        inventory.local_containers()[0].stacks()[0]
            .mass()
            .milligrams(),
        5_500_125
    );
}

#[test]
fn repeated_gathering_matches_explicit_authoritative_batches() {
    let mut repeated = Session::new(24318).unwrap();
    let mut manual = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10"] {
        repeated.command(command).unwrap();
        manual.command(command).unwrap();
    }
    let (output, _) = repeated.command("gather 1 100 repeat 3").unwrap();
    assert!(
        output.contains("Gather repeat: 3 batches completed."),
        "{output}"
    );
    assert_eq!(
        output.matches("Gathered: 100 g collected").count(),
        3,
        "{output}"
    );
    assert_eq!(
        output.matches("Visible surface resources").count(),
        1,
        "repeating an ordinary batch must not print a full look for every batch"
    );
    for _ in 0..3 {
        manual.command("gather 1 100").unwrap();
        manual.command("wait work").unwrap();
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&repeated.registries, &repeated.state),
        Ok(())
    );
}

#[test]
fn explicit_gathering_above_default_matches_repeated_batches() {
    let mut repeated = Session::new(24318).unwrap();
    let mut manual = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "e 20", "wait 10", "e 20", "wait 10"] {
        repeated.command(command).unwrap();
        manual.command(command).unwrap();
    }
    let option =
        player_surface_gathering_options(&repeated.registries, &repeated.state).unwrap()[0];
    let mass = option
        .direct_batch_mass()
        .checked_add(option.direct_batch_mass())
        .unwrap();
    assert!(mass <= option.maximum_mass_at(&repeated.state));
    let grams = view::grams(mass);
    let (output, _) = repeated
        .command(&format!("gather 1 {grams} repeat 2"))
        .unwrap();
    assert!(
        output.contains("Gather repeat: 2 batches completed."),
        "{output}"
    );
    for _ in 0..2 {
        manual.command(&format!("gather 1 {grams}")).unwrap();
        manual.command("wait work").unwrap();
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
}

#[test]
fn maximum_gathering_drains_fractional_remainder_without_switching_sources() {
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::surface::assess_affordable_player_gathering_mass;

    let mut repeated = Session::new(24318).unwrap();
    let mut manual = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "e 20", "wait 10"] {
        repeated.command(command).unwrap();
        manual.command(command).unwrap();
    }
    let original = player_surface_gathering_options(&manual.registries, &manual.state).unwrap()[0];
    let conserved = calculate_matter_accounting(&manual.state).unwrap().total();
    let (output, _) = repeated.command("gather 1 max repeat 32").unwrap();
    assert!(
        output.contains("Gather repeat: source depleted"),
        "{output}"
    );
    let mut count = 0;
    while let Some(option) = original.refresh(&manual.registries, &manual.state).unwrap() {
        let mass = assess_affordable_player_gathering_mass(
            &manual.registries,
            &manual.state,
            option,
            option.maximum_mass_at(&manual.state),
        )
        .unwrap();
        manual
            .command(&format!("gather 1 {}", view::grams(mass)))
            .unwrap();
        manual.command("wait work").unwrap();
        count += 1;
        assert!(count <= 32);
    }
    assert!(count > 1);
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&repeated.state)
            .unwrap()
            .total(),
        conserved
    );
    validate_persistable_state(&repeated.registries, &repeated.state).unwrap();
}

#[test]
fn repeated_gathering_stops_without_retargeting_a_depleted_source() {
    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "e 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let options = player_surface_gathering_options(&session.registries, &session.state).unwrap();
    let original = options[0];
    let (output, _) = session.command("gather 1 repeat 32").unwrap();
    assert!(
        output.contains("Gather repeat: source depleted after "),
        "{output}"
    );
    let current = player_surface_gathering_options(&session.registries, &session.state).unwrap();
    assert!(
        current
            .iter()
            .all(|option| option.resource() != original.resource()),
        "repeat must stop on the original source rather than using a new row"
    );
}

#[test]
fn repeated_gathering_stays_warm_during_paid_exertion_and_stops_at_finite_supply() {
    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let (output, _) = session.command("gather 1 500 repeat 32").unwrap();
    assert!(
        output.contains("Gather repeat: insufficient remaining source or carrying space")
            && output.contains("11 batches completed")
            && !output.contains("Warnings: cold exposure"),
        "{output}"
    );
    assert!(session.state.player_work().active().is_none());
    let runway = deep_hearth::survival::assess_player_unheated_comfort_runway(
        &session.registries,
        &session.state,
    )
    .unwrap();
    assert!(
        runway.current().is_some(),
        "work-produced warmth should not erase future rest-time cold risk"
    );
}

#[test]
fn full_pack_gathering_explains_and_executes_direct_ground_staging() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["trek e 1 steady", "trek e 1 steady", "trek s 1 steady"] {
        session.command(command).unwrap();
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let report = session.command("gather 1 max repeat 6").unwrap().0;
    assert!(report.contains("5 batches completed"), "{report}");
    assert!(report.contains("gather N max to CONTAINER"), "{report}");
    let before = snapshot(&session);
    for command in ["gather", "look"] {
        let catalog = session.command(command).unwrap().0;
        assert!(catalog.contains("no carrying space"), "{catalog}");
        assert!(catalog.contains("Use 'ground'"), "{catalog}");
    }
    for command in ["gather 1 max", "gather 1 max repeat 2", "gather 1 100"] {
        let error = session.command(command).unwrap_err();
        assert!(error.contains("No destination space"), "{error}");
        assert!(error.contains("Use 'ground'"), "{error}");
    }
    assert_eq!(snapshot(&session), before);
    session.command("ground").unwrap();
    let catalog = session.command("gather").unwrap().0;
    assert!(
        catalog.contains("gather 1 max to 1 | up to 5000 g now"),
        "{catalog}"
    );
    session.command("gather 1 max to 1").unwrap();
    session.command("wait finish").unwrap();
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.carried().stacks()[0].mass(),
        Mass::from_milligrams(25_000_000)
    );
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].mass(),
        Mass::from_milligrams(5_000_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn consumption_catalogs_disclose_authored_exact_portion_limits() {
    let mut session = Session::new(24318).unwrap();
    let direct = session
        .registries
        .survival()
        .physiology()
        .direct_consumption();
    let food = session.command("eat").unwrap().0;
    assert!(
        food.contains(&format!(
            "Meal total: {}-{} g",
            view::grams(direct.minimum_meal_mass()),
            view::grams(direct.maximum_meal_mass())
        )),
        "{food}"
    );
    for command in ["trek e 1 steady", "trek s 1 steady"] {
        session.command(command).unwrap();
    }
    let before = snapshot(&session);
    let water = session.command("drink").unwrap().0;
    assert!(
        water.contains(&format!(
            "Drink portion: {}-{} mL",
            view::milliliters(direct.minimum_drink_volume()),
            view::milliliters(direct.maximum_drink_volume())
        )),
        "{water}"
    );
    assert!(water.contains("smaller sip must empty"), "{water}");
    assert_eq!(snapshot(&session), before);
}

#[test]
fn gathering_reprojects_the_same_rooted_source_after_automatic_loose_pickup() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::core::state::validate_loaded_state;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 0.125", "wait work", "select 1"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let (dropped, _) = session.command("drop").unwrap();
    assert!(dropped.contains("Dropped 0.125 g berries"), "{dropped}");
    // Player drops have a real 40-control-tick grace interval. Advance to
    // one tick before reacquisition so that the next gather input encounters
    // a same-frame automatic pickup and the source revision genuinely shifts.
    let (grace, _) = session.command("wait 39").unwrap();
    assert!(!grace.contains("Picked up:"), "{grace}");
    let options = player_surface_gathering_options(&session.registries, &session.state).unwrap();
    let original_index = options
        .iter()
        .position(|option| option.source_mass() > Mass::from_milligrams(100_000))
        .unwrap_or_else(|| panic!("rooted berries disappeared after the drop"))
        + 1;
    let matter_before = calculate_matter_accounting(&session.state).unwrap().total();
    let original = options[original_index - 1];
    let mass = original.maximum_batch_mass();
    assert!(mass > original.direct_batch_mass());
    let grams = view::grams(mass);
    let (begun, _) = session
        .command(&format!("gather {original_index} {grams}"))
        .unwrap();
    assert!(begun.contains("Picked up: 0.125 g berries"), "{begun}");
    assert!(
        begun.contains(&format!("Gathering started: {grams} g")),
        "{begun}"
    );
    assert!(!begun.contains("surface revision"), "{begun}");
    for _ in 0..20 {
        if session.state.player_work().active().is_none() {
            break;
        }
        session.command("wait work").unwrap();
    }
    assert!(session.state.player_work().active().is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter_before
    );
    assert_eq!(
        validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    let saved = snapshot(&session);
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &replay)).unwrap(),
        saved
    );
}

fn prepare_timber_panel_materials(session: &mut Session) {
    for command in [
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "w 20",
        "wait 10",
        "gather 1 1000 repeat 14",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "feed-fire 1 1",
        "select 1",
        "use e-down",
        "wait boundary",
        "wait work",
        "craft 14 9",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    for _ in 0..8 {
        if session.state.player_work().active().is_none() {
            break;
        }
        session.command("wait work").unwrap();
    }
    assert!(session.state.player_work().active().is_none());
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("timber board | 7200 g"), "{inventory}");
}

#[test]
fn ordinary_timber_gate_opens_passage_and_recovers_exact_boards() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    let mut session = Session::new(80705).unwrap();
    let run = |session: &mut Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    for command in [
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "w 20",
        "wait 10",
        "gather 1 1000 repeat 14",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "feed-fire 1 1",
        "craft 14 9",
        "wait finish",
        "center",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(8, -1, 11)
    );
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let catalog = run(&mut session, "plan-at");
    let ready = catalog
        .lines()
        .find_map(|line| {
            let (command, status) = line.trim().split_once(" | ")?;
            (command.ends_with(" 9 -1 11 gate-z") && status == "ready")
                .then_some(command.to_owned())
        })
        .unwrap_or_else(|| panic!("missing gate placement: {catalog}"));
    let before = snapshot(&session);
    let preview = run(&mut session, &ready.replacen("build-at", "plan-at", 1));
    assert!(preview.contains("Requires 6435 g"), "{preview}");
    assert_eq!(snapshot(&session), before);
    run(&mut session, &ready);
    run(&mut session, "wait finish");
    let member = session
        .state
        .structures()
        .elements()
        .find(|member| member.timber_gate_kind() == Some(BasicStructuralMember::GateZ))
        .unwrap();
    let id = member.id();
    assert!(!member.timber_gate_open());
    assert_eq!(member.embodied_mass().milligrams(), 6_435_000);
    run(&mut session, "e 20");
    run(&mut session, "wait 10");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(8, -1, 11)
    );
    let open = format!("gate {} open", id.value());
    assert!(run(&mut session, "structures").contains(&open));
    assert!(run(&mut session, &open).contains("opened"));
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);
    run(&mut session, "e 20");
    run(&mut session, "wait 10");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(9, -1, 11)
    );
    let occupied = snapshot(&session);
    let close = format!("gate {} close", id.value());
    assert!(session.command(&close).is_err());
    assert_eq!(snapshot(&session), occupied);
    run(&mut session, "ground");
    run(&mut session, "stash 1 timber board 100");
    for command in ["e 20", "wait 10", "center", "wait boundary"] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(10, -1, 11)
    );
    let filled = snapshot(&session);
    let error = session.command(&close).unwrap_err();
    assert!(error.contains("clear the gate cell"), "{error}");
    assert_eq!(snapshot(&session), filled);
    for command in ["w 20", "wait 10", "center", "wait boundary"] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(9, -1, 11)
    );
    run(&mut session, "withdraw 1 timber board 100");
    for command in ["e 20", "wait 10", "center", "wait boundary"] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(10, -1, 11)
    );
    assert!(run(&mut session, &close).contains("closed"));
    run(&mut session, &format!("dismantle-member {}", id.value()));
    assert!(run(&mut session, "wait finish").contains("Recovered 6435 g"));
    assert!(session.state.structures().get_element(id).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn ordinary_terrain_span_bridges_a_natural_depression_and_recovers_boards() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    let mut session = Session::new(80705).unwrap();
    prepare_timber_panel_materials(&mut session);
    for command in ["w 20", "wait 10", "w 20", "wait 10", "wait boundary"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(6, -1, 11)
    );
    let before = snapshot(&session);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let (catalog, _) = session.command("plan-at").unwrap();
    let ready = catalog
        .lines()
        .find_map(|line| {
            let (command, status) = line.trim().split_once(" | ")?;
            (command.ends_with(" 5 -2 11 span-x") && status == "ready")
                .then_some(command.to_owned())
        })
        .unwrap_or_else(|| panic!("natural depression absent from catalog: {catalog}"));
    let preview = ready.replacen("build-at", "plan-at", 1);
    let report = session.command(&preview).unwrap().0;
    assert!(
        report.contains("Ready: timber terrain span east-west")
            && report.contains("Requires 6500 g"),
        "{report}"
    );
    assert!(
        session
            .command(&preview.replace("span-x", "span-z"))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    session.command(&ready).unwrap();
    let pending = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), pending);
    session.command("wait finish").unwrap();
    let member = session
        .state
        .structures()
        .elements()
        .find(|member| member.terrain_span_kind() == Some(BasicStructuralMember::SpanX))
        .unwrap();
    let id = member.id();
    assert_eq!(
        member.lifecycle(),
        deep_hearth::structural::StructuralLifecycle::Active
    );
    assert_eq!(member.embodied_mass().milligrams(), 6_500_000);
    assert!(deep_hearth::logistics::project_player_standing_space(
        &session.registries,
        &session.state,
        VoxelCoord::new(5, -1, 11)
    ));
    for command in ["w 20", "wait 10", "w 20", "wait 10", "wait boundary"] {
        session.command(command).unwrap();
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(4, -1, 11)
    );
    session
        .command(&format!("dismantle-member {}", id.value()))
        .unwrap();
    let receipt = session.command("wait finish").unwrap().0;
    assert!(receipt.contains("Recovered 6500 g"), "{receipt}");
    assert!(session.state.structures().get_element(id).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn ordinary_wall_sections_stack_and_recover_exact_boards() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::StructuralLifecycle;

    let mut session = Session::new(80705).unwrap();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let run = |session: &mut Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    for command in [
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "w 20",
        "wait 10",
        "gather 1 1000 repeat 22",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "feed-fire 1 1",
        "craft 14 17",
        "wait finish",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    let boards = |session: &Session| {
        let inventory =
            deep_hearth::logistics::project_player_inventory(&session.registries, &session.state)
                .unwrap();
        inventory
            .carried()
            .stacks()
            .iter()
            .position(|stack| stack.commodity() == BasicStructuralMember::Panel.commodity())
            .unwrap()
            + 1
    };
    let before = snapshot(&session);
    let choice = boards(&session);
    let catalog = run(&mut session, "plan-at");
    assert!(
        catalog.contains(&format!("build-at {choice} 9 -1 11 wall-z | ready")),
        "{catalog}"
    );
    let preview = run(&mut session, &format!("plan-at {choice} 9 -1 11 wall-z"));
    assert!(
        preview.contains("Ready: timber wall north-south") && preview.contains("Requires 6500 g"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, &format!("build-at {choice} 9 -1 11 wall-z"));
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);
    assert!(run(&mut session, "wait finish").contains("Construction finished"));
    let first = session.state.structures().elements().next().unwrap().id();
    let choice = boards(&session);
    let before_upper = snapshot(&session);
    assert!(
        session
            .command(&format!("plan-at {choice} 9 0 11 wall-x"))
            .is_err()
    );
    assert_eq!(snapshot(&session), before_upper);
    run(
        &mut session,
        &format!("begin build-at {choice} 9 0 11 wall-z"),
    );
    assert!(run(&mut session, "wait finish").contains("Construction finished"));
    let members = session.state.structures().elements().collect::<Vec<_>>();
    assert_eq!(members.len(), 2);
    assert!(members.iter().all(|member| {
        member.wall_kind() == Some(BasicStructuralMember::WallZ)
            && member.lifecycle() == StructuralLifecycle::Active
            && !member.geometry().covers_horizontal_footprint()
            && member.embodied_mass().milligrams() == 6_500_000
    }));
    let upper = members[1].id();
    assert_eq!(
        session
            .state
            .structures()
            .supports(upper)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![first]
    );
    assert!(run(&mut session, "look at 9 0 11").contains("Break target: timber wall north-south"));
    let before_block = snapshot(&session);
    assert!(
        session
            .command(&format!("dismantle-member {}", first.value()))
            .unwrap_err()
            .contains("dependent")
    );
    assert_eq!(snapshot(&session), before_block);
    for id in [upper, first] {
        run(&mut session, &format!("dismantle-member {}", id.value()));
        assert!(run(&mut session, "wait finish").contains("Recovered 6500 g"));
    }
    assert_eq!(session.state.structures().elements().count(), 0);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn exact_top_aim_completes_an_overhead_timber_cover_on_the_played_seed() {
    use deep_hearth::core::state::validate_loaded_state;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(80705).unwrap();
    let original_matter = calculate_matter_accounting(&session.state).unwrap().total();
    prepare_timber_panel_materials(&mut session);
    session.command("select 3").unwrap();
    let before_preview = snapshot(&session);
    let (preview, _) = session.command("look at 9 -1 11 top").unwrap();
    assert!(
        preview.contains("Cover preview: panel would occupy (9,0,11)"),
        "a player must see the real panel destination before committing materials: {preview}"
    );
    assert!(
        preview.contains("(9,-2,11)"),
        "the preview must describe the standing-height space below the panel: {preview}"
    );
    assert_eq!(
        snapshot(&session),
        before_preview,
        "preview must be read-only"
    );
    let (started, _) = session.command("use at 9 -1 11 top").unwrap();
    assert!(started.contains("Action queued"), "{started}");
    assert!(started.contains("Queued interaction:"), "{started}");
    let before_wait = snapshot(&session);
    let mut reference = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_wait)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (admission, _) = reference.command("wait work").unwrap();
    assert!(
        admission.contains("Structural construction started"),
        "{admission}"
    );
    assert!(
        admission.contains("Nearby panel: axial compression at (9,0,11) | Planned | 6500 g"),
        "{admission}"
    );
    assert!(
        reference.state.player_work().active().is_some(),
        "wait work must stop after admission, before construction finishes"
    );
    let (completed_in_one, _) = session.command("wait finish").unwrap();
    let (completed_in_two, _) = reference.command("wait finish").unwrap();
    assert!(
        completed_in_one.contains("Structural construction started"),
        "{completed_in_one}"
    );
    assert!(
        completed_in_one.contains("Construction finished"),
        "{completed_in_one}"
    );
    assert!(
        completed_in_two.contains("Construction finished"),
        "{completed_in_two}"
    );
    assert!(
        completed_in_one.contains("The built member is now load-bearing."),
        "{completed_in_one}"
    );
    assert_eq!(
        snapshot(&session),
        snapshot(&reference),
        "one wait finish must settle exactly the same canonical ticks as admission plus completion"
    );
    let (look, _) = session.command("look").unwrap();
    assert!(
        look.contains("Nearby panel: axial compression at (9,0,11) | Active | 6500 g"),
        "{look}"
    );
    assert!(
        look.contains("Nearby roof does not cover your standing position"),
        "the completed panel must not be mistaken for usable shelter: {look}"
    );
    assert!(
        deep_hearth::logistics::project_player_standing_space(
            &session.registries,
            &session.state,
            VoxelCoord::new(9, 1, 11),
        ),
        "the completed panel is a physical floor above which the player can stand"
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        original_matter
    );
    assert_eq!(
        validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn upward_aim_extends_a_real_walkable_shelter_over_lower_ground() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(80705).unwrap();
    let original_matter = calculate_matter_accounting(&session.state).unwrap().total();
    // Build a post and a cap on the high side of the ledge, using ordinary
    // finite gathering, crafting, fuel and construction, not fixture placement.
    for command in [
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "w 20",
        "wait 10",
        "gather 1 1000 repeat 22",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "feed-fire 1 1",
        "craft 14 17",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let checkpoint = snapshot(&session);
    let mut reference = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (finished, _) = session.command("wait finish").unwrap();
    assert!(finished.contains("Craft completed"), "{finished}");
    for _ in 0..9 {
        reference.command("wait work").unwrap();
    }
    assert_eq!(
        snapshot(&session),
        snapshot(&reference),
        "long wait must settle the same work and every physical tick"
    );
    assert!(session.state.player_work().active().is_none());
    for command in [
        "n 20",
        "wait 10",
        "n 20",
        "wait 10",
        "select 1",
        "use n-down",
        "wait boundary",
        "wait work",
        "select 3",
        "use at 8 -1 8 top",
        "wait boundary",
        "wait work",
        // Approach the far side of the ledge; retain actual continuous motion.
        "w 20",
        "wait 10",
        "w 20",
        "wait 10",
        "n 20",
        "wait 10",
        "n 20",
        "wait 10",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(8, -2, 5)
    );
    let before = snapshot(&session);
    let (preview, _) = session.command("look s-up").unwrap();
    assert!(preview.contains("panel would occupy (8,0,7)"), "{preview}");
    assert!(
        preview.contains("Potential standing space at (8,-2,7)"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), before);
    for command in [
        "use s-up",
        "wait boundary",
        "wait work",
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "center",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(8, -2, 7)
    );
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    assert!(
        session
            .command("look")
            .unwrap()
            .0
            .contains("cover: Covered")
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        original_matter
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn natural_woodland_camp_builds_shelter_from_felled_and_hauled_timber() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::world::HabitatKind;

    let mut session = Session::new_natural_in_habitat(
        3_487_037_793_321_849_878,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    let run = |session: &mut Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    let before = snapshot(&session);
    let catalog = run(&mut session, "plan-at");
    for cost in [
        "3250 g of timber log",
        "6500 g of timber board",
        "195 g per roller",
    ] {
        assert!(catalog.contains(cost), "{catalog}");
    }
    assert_eq!(snapshot(&session), before);
    for command in [
        "trek n 9 rugged steady",
        "trek w 1 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "trek e 5 rugged steady",
        "trek n 5 rugged steady",
        "descend n",
        "trek n 3 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 6",
        "build-fire",
        "feed-fire 1 3",
        "craft 14 2",
        "wait finish",
        "craft 27",
        "wait finish",
        "place-store 5",
        "stash 1 stone 1000",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 23",
        "take 2",
        "equip 1",
        "trek w 1 rugged steady",
        "trek n 3 rugged steady",
        "break at -104 -3 -359",
    ] {
        run(&mut session, command);
    }
    assert!(run(&mut session, "wait finish").contains("Tree felled"));
    for command in [
        "trek w 1 rugged steady",
        "begin gather 1 5000 repeat 4",
        "trek e 1 rugged steady",
        "trek s 3 rugged steady",
        "trek e 1 rugged steady",
        "center",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-102, -1, -356)
    );
    let original = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let catalog = run(&mut session, "plan-at");
    assert!(catalog.contains("20000 g | enough mass for 6 whole pieces"));
    assert!(catalog.contains("three stacked post pieces"), "{catalog}");
    assert!(
        catalog.contains("build-at 4 -101 -1 -356 | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    for command in [
        "build-at 4 -101 -1 -356",
        "wait finish",
        "build-at 4 -101 0 -356",
        "wait finish",
        "build-at 4 -101 1 -356",
        "wait finish",
        "craft 14 9 with 1",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    let catalog = run(&mut session, "plan-at");
    assert!(
        catalog.contains("1250 g | enough mass for 0 whole pieces"),
        "{catalog}"
    );
    assert!(
        catalog.contains("7200 g | enough mass for 1 whole pieces"),
        "{catalog}"
    );
    assert!(
        catalog.contains("build-at 5 -102 1 -356 | ready | overhead cover at current standing position when completed"),
        "{catalog}"
    );
    let before = snapshot(&session);
    let preview = run(&mut session, "plan-at 5 -102 1 -356");
    assert!(preview.contains("Requires 6500 g"), "{preview}");
    assert!(
        preview.contains("above the entire current standing footprint"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "build-at 5 -102 1 -356");
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Open)
    );
    assert!(run(&mut session, "wait finish").contains("Construction finished"));
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        original
    );
    assert!(run(&mut session, "look").contains("cover: Covered"));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn exact_supported_placement_builds_usable_shelter_on_level_ground() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::matter::calculate_matter_accounting;
    let mut session = Session::new(80705).unwrap();
    let original = calculate_matter_accounting(&session.state).unwrap().total();
    for command in [
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "w 20",
        "wait 10",
        "gather 1 1000 repeat 22",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "feed-fire 1 1",
        "select 1",
        "use e-down",
        "wait boundary",
        "wait finish",
        "craft 14 9",
        "wait finish",
        "center",
        "wait boundary",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let here = VoxelCoord::new(8, -1, 11);
    assert_eq!(session.player_position().unwrap(), here);
    let before = snapshot(&session);
    for rejected in [
        "build-at 1 7 1 11",
        "build-at 1 8 -1 11",
        "build-at 1 8 -2 11",
        "build-at 1 8000 0 11",
        "build-at 2 9 0 11",
        "look at 9223372036854775807 0 0",
    ] {
        assert!(session.command(rejected).is_err(), "{rejected}");
        assert_eq!(snapshot(&session), before);
    }
    for (plan, build) in [
        ("plan-at 1 9 0 11", "build-at 1 9 0 11"),
        ("plan-at 1 9 1 11", "build-at 1 9 1 11"),
        ("plan-at 1:1 8 1 11", "build-at 1:1 8 1 11"),
    ] {
        if plan.starts_with("plan-at 1:1") {
            session.command("ground").unwrap();
            session.command("stash 1 3").unwrap();
            let catalog = session.command("plan-at").unwrap().0;
            assert!(
                catalog.contains("1:1. timber board | grounded and supported panels"),
                "{catalog}"
            );
        }
        let before = snapshot(&session);
        let (preview, _) = session.command(plan).unwrap();
        assert!(preview.contains("Ready:"), "{preview}");
        if plan.starts_with("plan-at 1:1") {
            assert!(
                preview.contains("above the entire current standing footprint"),
                "the supported panel must be previewed as a prospective roof: {preview}"
            );
            assert!(preview.contains("wind from the sides"), "{preview}");
        }
        assert_eq!(snapshot(&session), before, "preview is read-only");
        let report = if plan.starts_with("plan-at 1:1") {
            session.command("wait 1").unwrap();
            let mut manual = Session {
                registries: build_registries(),
                state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
                    .unwrap()
                    .into_state(&session.registries)
                    .unwrap(),
                seed: None,
            };
            manual.command("wait boundary").unwrap();
            manual.command(build).unwrap();
            let report = session.command(&format!("begin {build}")).unwrap().0;
            assert_eq!(snapshot(&session), snapshot(&manual));
            report
        } else {
            session.command(build).unwrap().0
        };
        assert!(
            report.contains("Structural construction started"),
            "{report}"
        );
        assert_eq!(
            assess_player_overhead_cover(&session.registries, &session.state),
            Some(PlayerOverheadCoverAssessment::Open),
            "unfinished pieces grant no cover"
        );
        assert!(
            session
                .command("wait finish")
                .unwrap()
                .0
                .contains("Construction finished")
        );
        assert_eq!(session.player_position().unwrap(), here);
    }
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(
        inventory
            .carried()
            .stacks()
            .iter()
            .all(|stack| stack.commodity().form() != deep_hearth::content::FORM_BOARD)
    );
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].mass(),
        deep_hearth::core::quantity::Mass::from_milligrams(700_000)
    );
    let before = snapshot(&session);
    let (pointed, _) = session.command("look at 8 1 11").unwrap();
    assert!(
        pointed.contains("Break target: panel at (8,1,11)"),
        "{pointed}"
    );
    assert_eq!(snapshot(&session), before);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        original
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    // A real jump into the finished roof stops upward motion before landing.
    // Zero vertical velocity at ceiling contact is not a settled stance.
    let floor = session
        .state
        .logistics()
        .player()
        .unwrap()
        .body()
        .foot_position();
    let _ = session.command("jump").unwrap();
    for _ in 0..20 {
        let body = session.state.logistics().player().unwrap().body();
        if body.vertical_velocity().nanometers_per_second() == 0 {
            break;
        }
        let _ = session.command("wait 1").unwrap();
    }
    let body = session.state.logistics().player().unwrap().body();
    assert_eq!(body.vertical_velocity().nanometers_per_second(), 0);
    assert!(body.foot_position().y_nanometers() > floor.y_nanometers());
    let before = snapshot(&session);
    let look = session.command("look").unwrap().0;
    assert!(look.contains("Airborne: gravity is active"), "{look}");
    assert!(!look.contains("Nearby footing"), "{look}");
    for command in ["trek s 1 steady", "descend s", "center"] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let landed = session.command("wait 20").unwrap().0;
    assert!(!landed.contains("Airborne: gravity is active"), "{landed}");
    assert!(landed.contains("Nearby footing"), "{landed}");
}

#[test]
fn eat_rejects_shifted_non_food_inventory_rows_without_spending_time() {
    use deep_hearth::content::{FORM_WINTER_PROVISIONS, MATERIAL_WILD_NUTS};
    use deep_hearth::material::CommodityKey;

    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 2 300",
        "wait work",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let (index, stack) = inventory
        .carried()
        .stacks()
        .iter()
        .enumerate()
        .find(|(_, stack)| {
            session
                .registries
                .survival()
                .get_food(stack.commodity())
                .is_none()
        })
        .expect("opening stone/flint should not be edible");
    let name = session
        .registries
        .materials()
        .commodity_name(stack.commodity())
        .unwrap()
        .to_owned();
    let before = snapshot(&session);
    let error = session.command(&format!("eat {}", index + 1)).unwrap_err();
    assert!(
        error.contains(&format!("({name}) is not edible")),
        "{error}"
    );
    assert_eq!(snapshot(&session), before);

    // Edibility is defined by the survival registry, not by the FORM_FOOD
    // label alone: preserved winter provisions must remain valid food.
    assert!(
        session
            .registries
            .survival()
            .get_food(CommodityKey::new(
                MATERIAL_WILD_NUTS,
                FORM_WINTER_PROVISIONS
            ))
            .is_some()
    );
}

#[test]
fn centering_consumes_real_control_ticks_and_keeps_the_current_cell() {
    use deep_hearth::spatial::{HorizontalVelocity, WorldPoint};
    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let here = session.player_position().unwrap();
    let target = WorldPoint::centered_on_voxel_floor(here).unwrap();
    let before = session.state.control_tick();
    let (report, _) = session.command("center").unwrap();
    assert!(report.contains("Centred in the current cell"), "{report}");
    assert!(session.state.control_tick() > before);
    assert_eq!(session.player_position().unwrap(), here);
    let body = session.state.logistics().player().unwrap().body();
    assert!(
        body.foot_position()
            .x_nanometers()
            .abs_diff(target.x_nanometers())
            <= 30_000_000
    );
    assert!(
        body.foot_position()
            .z_nanometers()
            .abs_diff(target.z_nanometers())
            <= 30_000_000
    );
    assert_eq!(body.horizontal_velocity(), HorizontalVelocity::ZERO);
    let settled = snapshot(&session);
    session.command("center").unwrap();
    assert_eq!(snapshot(&session), settled);
}

#[test]
fn directional_jump_can_regain_a_one_voxel_ledge_on_the_played_seed() {
    let mut session = Session::new(80705).unwrap();
    for command in [
        "s 20", "wait 10", "w 20", "wait 10", "w 20", "wait 10", "w 20", "wait 10",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(5, -2, 9)
    );
    let (jump, _) = session.command("jump e 40").unwrap();
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(6, -1, 9),
        "directional jump should clear the one-voxel rise toward the flint outcrop: {jump}"
    );
}

#[test]
fn directional_jump_rebuilds_velocity_after_blocked_launch_and_matches_one_impulse() {
    let mut played = Session::new(24318).unwrap();
    let mut reference = Session::new(24318).unwrap();
    for _ in 0..7 {
        played.command("n 240").unwrap();
        reference.command("n 240").unwrap();
    }
    let before = played.player_position().unwrap();
    let (report, _) = played.command("jump n 240").unwrap();
    let after = played.player_position().unwrap();
    assert_eq!(
        after.z(),
        before.z() - 1,
        "the jump must cross the previously blocked ledge: {report}"
    );
    assert_eq!(
        after.y(),
        before.y() + 1,
        "the ledge must really be cleared, not tunneled through: {report}"
    );
    let elapsed: u64 = report
        .lines()
        .find_map(|line| line.strip_prefix("Advanced "))
        .and_then(|line| line.split_whitespace().next())
        .unwrap()
        .parse()
        .unwrap();
    assert!(elapsed > 1 && elapsed < 240, "{report}");
    let north = HorizontalControlInput::new(0, -1_000_000).unwrap();
    for step in 0..elapsed {
        reference
            .step(
                PlayerDirectControlInput::new(PlayerControlInput::new(north).with_jump(step == 0)),
                &mut String::new(),
            )
            .unwrap();
    }
    assert_eq!(snapshot(&played), snapshot(&reference));
}

#[test]
fn newly_built_fire_receipt_uses_local_fuel_selection_not_store_identity() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "trek e 2 steady",
        "begin gather 1 2000",
        "wait finish",
        "build-fire",
        "trek w 1 steady",
        "trek s 1 steady",
        "begin gather 1 500",
        "wait finish",
    ] {
        session.command(command).unwrap();
    }
    let built = session.command("build-fire").unwrap().0;
    assert!(
        built.contains("Built a stone-ring campfire (local fire 1)."),
        "{built}"
    );
    assert!(built.contains("feed-fire 1 1 (500 g, 6.000 MJ)"), "{built}");
    let before = snapshot(&session);
    let error = session.command("feed-fire 2 1").unwrap_err();
    assert!(
        error.contains("use 'fire' for current local fire numbers"),
        "{error}"
    );
    assert_eq!(snapshot(&session), before);
    let fueled = session.command("feed-fire 1 1").unwrap().0;
    assert!(fueled.contains("Burned 500 g timber log"), "{fueled}");
    assert!(fueled.contains("6.000 MJ"), "{fueled}");
}

#[test]
fn fire_command_consumes_the_exact_gathered_stack_and_conserves_matter() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::core::state::validate_loaded_state;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;

    fn finish_work(session: &mut Session) {
        for _ in 0..20 {
            if session.state.player_work().active().is_none() {
                break;
            }
            session.command("wait work").unwrap();
        }
        assert!(session.state.player_work().active().is_none());
    }

    let mut session = Session::new(24318).unwrap();
    // Reach the stone source along the real opening trail and construct a fire.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    finish_work(&mut session);
    let (built, _) = session.command("build-fire").unwrap();
    assert!(built.contains("Built a stone-ring campfire"), "{built}");

    // Bring back a half charge and burn it without waiting for a full log.
    for command in ["w 20", "wait 10", "s 20", "wait 10", "gather 1 500"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    finish_work(&mut session);
    for command in ["n 20", "wait 10", "e 20", "wait 10"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let projected = project_player_inventory(&session.registries, &session.state).unwrap();
    let source = projected.carried().stockpile();
    let wood = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let short_index = projected
        .carried()
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == wood)
        .unwrap_or_else(|| panic!("ordinary gathered timber must be carried"))
        + 1;
    let catalog = session.command("fire").unwrap().0;
    assert!(
        catalog.contains(&format!("feed-fire 1 {short_index} (500 g, 6.000 MJ)")),
        "{catalog}"
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let (first, _) = session
        .command(&format!("feed-fire 1 {short_index}"))
        .unwrap();
    assert!(first.contains("Burned 500 g timber log"), "{first}");
    assert!(first.contains("6.000 MJ"), "{first}");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(wood),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );

    // The next half charge is gathered rather than borrowed from another cohort.
    for command in ["w 20", "wait 10", "s 20", "wait 10", "gather 1 500"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    finish_work(&mut session);
    for command in ["n 20", "wait 10", "e 20", "wait 10"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let projection = project_player_inventory(&session.registries, &session.state).unwrap();
    let index = projection
        .carried()
        .stacks()
        .iter()
        .position(|stack| {
            stack.commodity() == wood && stack.mass() == Mass::from_milligrams(500_000)
        })
        .unwrap_or_else(|| panic!("the second half charge must be carried"))
        + 1;
    let catalog = session.command("fire").unwrap().0;
    assert!(
        catalog.contains(&format!("feed-fire 1 {index}")),
        "{catalog}"
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let (receipt, _) = session.command(&format!("feed-fire 1 {index}")).unwrap();
    assert!(receipt.contains("Burned 500 g timber log"), "{receipt}");
    // The first charge has dissipated some heat during the second gathering trip.
    assert!(receipt.contains("thermal store now has "), "{receipt}");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(wood),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    let saved = snapshot(&session);
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &replay)).unwrap(),
        saved
    );
}

#[test]
fn dropped_material_is_visibly_distinct_from_natural_supply_and_conserves_matter() {
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 0.125", "wait work", "select 1"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    let (drop, _) = session.command("drop").unwrap();
    assert!(
        drop.contains("Drop: Dropped 0.125 g berries at (9,2,8)."),
        "{drop}"
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    let (look, _) = session.command("look").unwrap();
    assert!(look.contains("  berries here at (9,2,8)"), "{look}");
    assert!(
        look.contains("  berries (loose drop) here at (9,2,8) | 0.125 g | "),
        "{look}"
    );
    assert!(look.contains("self-pickup delay active"), "{look}");
    assert_eq!(look.matches("berries (loose drop)").count(), 1, "{look}");

    // This is the genuine delayed control-rate pickup, not a synthesized
    // transcript. It must stop the wait at the first eligible frame and say
    // what arrived, not expose surface or inventory lot identities.
    let (picked, _) = session.command("wait 60").unwrap();
    assert!(
        picked.contains("Picked up: 0.125 g berries entered your pack."),
        "{picked}"
    );
    assert!(picked.contains("Advanced 40 control ticks"), "{picked}");
    for private_type in [
        "SurfaceDropPickupOutcome",
        "MaterialLotId",
        "SurfaceResourceId",
    ] {
        assert!(!picked.contains(private_type), "{picked}");
    }
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("berries | 0.125 g"), "{inventory}");
    let (look, _) = session.command("look").unwrap();
    assert!(!look.contains("berries (loose drop)"), "{look}");
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn exact_loose_drop_retains_food_and_replays_delayed_pickup() {
    use deep_hearth::matter::calculate_matter_accounting;
    let run = |session: &mut Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "gather 1 500",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for invalid in ["drop 1 0", "drop 1 1000.001", "drop 0 1", "drop 1:1 1"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let tick = session.state.control_tick();
    let report = run(&mut session, "drop 1 100.125");
    assert!(report.contains("Dropped 100.125 g berries"), "{report}");
    assert_eq!(session.state.control_tick(), tick);
    assert!(run(&mut session, "inventory").contains("berries | 899.875 g"));
    let look = run(&mut session, "look");
    assert!(
        look.contains("berries (loose drop) here at (9,2,8) | 100.125 g"),
        "{look}"
    );
    assert!(look.contains("self-pickup delay active"));
    let mut copy = Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for branch in [&mut session, &mut copy] {
        let almost = run(branch, "wait 39");
        assert!(!almost.contains("Picked up:"), "{almost}");
        let picked = run(branch, "wait 1");
        assert!(picked.contains("Picked up: 100.125 g berries"), "{picked}");
        assert!(run(branch, "inventory").contains("berries | 1000 g"));
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&copy));
}

#[test]
fn pickup_receipt_preserves_commodity_when_same_frame_drop_removes_its_lot() {
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 0.125", "wait work", "select 1"] {
        session.command(command).unwrap();
    }
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    session.command("drop").unwrap();
    let (almost, _) = session.command("wait 39").unwrap();
    assert!(!almost.contains("Picked up:"), "{almost}");

    // The pickup precedes direct actions in the same canonical control frame.
    // Its material name must survive the immediate re-drop of the new lot.
    let (both, _) = session.command("drop").unwrap();
    assert!(
        both.contains("Picked up: 0.125 g berries entered your pack."),
        "{both}"
    );
    assert!(both.contains("Drop: Dropped 0.125 g berries"), "{both}");
    assert!(
        both.find("Picked up:").unwrap() < both.find("Drop:").unwrap(),
        "same-frame feedback must follow physical event order: {both}"
    );
    assert!(!both.contains("0.125 g material"), "{both}");
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried matter: 0 g"), "{inventory}");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn gathering_completion_precedes_pickup_released_by_that_completion() {
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 100", "wait work", "select 1"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    session.command("drop").unwrap();
    let (started, _) = session.command("gather 1 100").unwrap();
    assert!(started.contains("Gathering started"), "{started}");
    let (report, _) = session.command("wait finish").unwrap();
    let gathered = report.find("Gathered:").expect(&report);
    let pickup = report.find("Picked up:").expect(&report);
    assert!(gathered < pickup, "{report}");
    assert!(session.state.player_work().active().is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn eating_completion_is_reported_before_pickup_released_by_that_completion() {
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 100",
        "wait finish",
        "select 2",
        "drop",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    let (started, _) = session.command("eat berries").unwrap();
    assert!(started.contains("Eating started:"), "{started}");
    let (report, _) = session.command("wait finish").unwrap();
    let ended = report.find("Work ended: Eating").expect(&report);
    let pickup = report.find("Picked up: 100 g stone").expect(&report);
    assert!(ended < pickup, "{report}");
    assert!(session.state.player_work().active().is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

/// Gather and start a real recipe at the spawn, then use a trusted injury
/// checkpoint to exercise fatal suspension at an exact remaining-work boundary.
fn suspended_craft_after_respawn(
    remaining_ticks: u64,
) -> (Session, deep_hearth::production::ProductionJobId) {
    let mut session = Session::new(24318).unwrap();
    let spawn = session.player_position().unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait finish",
        "w 20",
        "wait 10",
        "w 20",
        "wait 10",
        "w 20",
        "wait 10",
        "wait boundary",
        "craft 7",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    assert_eq!(session.player_position().unwrap(), spawn);
    let Some(PlayerWork::ManualProduction { job }) = session.state.player_work().active() else {
        panic!("expected admitted craft");
    };
    let due = session
        .state
        .production()
        .get_job(job)
        .unwrap()
        .completes_at()
        .value();
    assert!(due > session.state.tick().value() + remaining_ticks + 1);
    while session.state.tick().value() + remaining_ticks + 1 < due {
        let _ =
            deep_hearth::simulation::advance_tick(&session.registries, &mut session.state).unwrap();
    }
    let mut saved =
        serde_json::to_value(SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    saved["state"]["systems"]["survival"]["player"]["vitality"] = serde_json::json!(1);
    saved["state"]["systems"]["logistics"]["player"]["pending_fall_vitality_loss_ppm"] =
        serde_json::json!(100);
    session.state = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let _ = session.command("wait 72").unwrap();
    assert_eq!(
        session.state.survival().player().unwrap().vitality(),
        deep_hearth::survival::Vitality::ZERO
    );
    assert_eq!(
        session
            .state
            .production()
            .get_job(job)
            .unwrap()
            .suspension()
            .unwrap()
            .remaining_active_time()
            .value(),
        remaining_ticks
    );
    session.command("respawn").unwrap();
    assert_eq!(session.player_position().unwrap(), spawn);
    (session, job)
}

#[test]
fn resumed_manual_craft_interrupts_wait_on_the_resume_boundary() {
    let (mut session, job) = suspended_craft_after_respawn(3);
    let suspended = snapshot(&session);
    let status = session.command("status").unwrap().0;
    assert!(status.contains("Local production:"), "{status}");
    assert!(status.contains("suspended awaiting recovery"), "{status}");
    assert!(!status.contains("scheduled completion in"), "{status}");
    assert!(session.command("wait finish").is_err());
    assert_eq!(snapshot(&session), suspended);
    let before = session.state.tick();
    let (report, _) = session.command("wait 7200").unwrap();
    assert!(report.contains("Work resumed:"), "{report}");
    assert_eq!(session.state.tick().value(), before.value() + 1);
    assert_eq!(
        session.state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    let status = session.command("status").unwrap().0;
    assert!(status.contains("Work:"), "{status}");
    assert!(!status.contains("Local production:"), "{status}");
    let (done, _) = session.command("wait finish").unwrap();
    assert!(done.contains("Craft completed:"), "{done}");
}

#[test]
fn manual_craft_resuming_on_its_final_tick_reports_real_output() {
    let (mut session, job) = suspended_craft_after_respawn(1);
    let before = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let tick = session.state.tick();
    let (report, _) = session.command("wait 7200").unwrap();
    assert!(report.contains("Craft completed:"), "{report}");
    assert!(report.contains("Received "), "{report}");
    assert_eq!(session.state.tick().value(), tick.value() + 1);
    assert!(session.state.production().get_job(job).is_none());
    assert!(session.state.player_work().active().is_none());
    assert_eq!(report, replay.command("wait 7200").unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        before
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn direct_action_rejections_and_hotbar_changes_are_plain_language() {
    let mut session = Session::new(24318).unwrap();
    for (command, expected, forbidden) in [
        ("slot 2", "Slot: 2 (empty)", "PlayerQuickAccessSlot"),
        (
            "use",
            "Use: Nothing usable is selected here.",
            "NoActiveSelection",
        ),
        (
            "break",
            "Primary: Block breaking requires a carried tool selected in the hotbar.",
            "BlockExcavationRejected",
        ),
        (
            "drop",
            "Drop: Nothing is selected to drop.",
            "NoActiveSelection",
        ),
    ] {
        let (response, _) = session.command(command).unwrap();
        assert!(response.contains(expected), "{command}: {response}");
        assert!(!response.contains(forbidden), "{command}: {response}");
    }
}

#[test]
fn decimal_gather_amounts_are_exact_and_reject_unrepresentable_inputs() {
    use deep_hearth::core::quantity::Mass;

    for (text, milligrams) in [
        ("0.001", 1),
        ("0.01", 10),
        ("0.1", 100),
        ("3", 3_000),
        ("3.2", 3_200),
        ("3.020", 3_020),
        ("3.002", 3_002),
        ("18446744073709551.615", u64::MAX),
    ] {
        assert_eq!(
            quantity::parse_decimal_grams(text, "gather quantity"),
            Ok(Mass::from_milligrams(milligrams)),
            "{text}"
        );
    }
    for text in [
        "",
        ".",
        ".001",
        "1.",
        "+1",
        "-1",
        "1e3",
        "1.0000",
        "1..0",
        "1.2.3",
        " 1",
        "18446744073709551.616",
        "18446744073709551616",
    ] {
        assert!(
            quantity::parse_decimal_grams(text, "gather quantity").is_err(),
            "{text}"
        );
    }
}

#[test]
fn fractional_gathering_conserves_the_actual_requested_milligrams() {
    use deep_hearth::logistics::project_player_inventory;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in ["e 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    let (started, _) = session.command("gather 1 0.125").unwrap();
    assert!(started.contains("Gathering started: 0.125 g"), "{started}");
    let (completed, _) = session.command("wait work").unwrap();
    assert!(
        completed.contains("Gathered: 0.125 g collected"),
        "{completed}"
    );
    let carried = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        carried
            .carried()
            .stacks()
            .iter()
            .map(|s| s.mass().milligrams())
            .sum::<u64>(),
        125
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("berries | 0.125 g"), "{inventory}");

    // Out-of-range and nonrepresentable input cannot spend control time or
    // mutate the physical source, even after an earlier legal collection.
    let saved = snapshot(&session);
    for input in ["gather 1 0.0001", "gather 1 -1"] {
        assert!(session.command(input).is_err(), "{input}");
    }
    for input in ["gather 1 99999999", "gather 1 99999999 repeat 2"] {
        let error = session.command(input).unwrap_err();
        assert!(
            error.contains("requested 99999999 g")
                && error.contains("at most ")
                && error.contains("'gather N max'"),
            "{error}"
        );
    }
    assert_eq!(snapshot(&session), saved);
}

#[test]
fn explicit_food_and_water_commands_use_the_observed_player_view() {
    use deep_hearth::core::quantity::{Mass, Volume};
    use deep_hearth::logistics::project_player_inventory;

    assert_eq!(view::grams(Mass::from_milligrams(1)), "0.001");
    assert_eq!(view::milliliters(Volume::from_microliters(1)), "0.001");
    let mut session = Session::new(24318).unwrap();
    let initial = snapshot(&session);
    let sources =
        deep_hearth::survival::available_local_drink_sources(&session.registries, &session.state)
            .count();
    let initial_stacks = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stacks()
        .len();
    let (drink_catalog, _) = session.command("drink").unwrap();
    assert_eq!(drink_catalog.contains("No drinkable source"), sources == 0);
    for invalid in [
        "eat 0".to_owned(),
        format!("eat {}", initial_stacks + 1),
        "drink 0".to_owned(),
        format!("drink {}", sources + 1),
    ] {
        assert!(session.command(&invalid).is_err(), "{invalid}");
    }
    assert_eq!(
        snapshot(&session),
        initial,
        "listing and invalid choices are read-only"
    );

    for command in ["e 20", "wait 10", "gather 1 500"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let ticks = activity::remaining_work_control_ticks(&session.state).unwrap();
    for _ in 0..ticks {
        session
            .step(PlayerDirectControlInput::NEUTRAL, &mut String::new())
            .unwrap();
        if session.state.player_work().active().is_none() {
            break;
        }
    }
    assert!(session.state.player_work().active().is_none());
    let projected = project_player_inventory(&session.registries, &session.state).unwrap();
    let berries = projected
        .carried()
        .stacks()
        .iter()
        .enumerate()
        .find(|(_, stack)| {
            session
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some("berries")
        })
        .map(|(index, _)| index + 1)
        .expect("ordinary gathered berries are present in carried inventory");
    let (meal, _) = session.command(&format!("eat {berries}")).unwrap();
    assert!(
        meal.contains("Eating started") || meal.contains("AlreadySatisfied"),
        "explicit food choice must produce a canonical intake result: {meal}"
    );
    assert!(!meal.contains("MaterialLotId"));
    assert!(!meal.contains("AggregateVolume"));
    assert!(!meal.contains("Energy("));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn active_gathering_status_names_its_reserved_source() {
    let mut session = Session::new(24318).unwrap();
    assert!(
        deep_hearth::surface::active_player_surface_gathering_commodity(&session.state).is_none()
    );
    for command in ["e 20", "wait 10", "gather 1 500"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let work = session
        .state
        .player_work()
        .active()
        .expect("gathering started");
    let commodity = deep_hearth::surface::active_player_surface_gathering_commodity(&session.state)
        .expect("active gathering must expose its own material");
    assert_eq!(
        session.registries.materials().commodity_name(commodity),
        Some("berries")
    );
    let label = activity::label(&session.registries, &session.state, work);
    assert!(label.contains("berries"), "active work label: {label}");
    assert!(label.contains("500 g"), "active work label: {label}");
    let status = session.command("status").unwrap().0;
    assert!(
        status.contains(&label),
        "status must show the same work label"
    );
    let ticks = activity::remaining_work_control_ticks(&session.state).unwrap();
    for _ in 0..ticks {
        session
            .step(PlayerDirectControlInput::NEUTRAL, &mut String::new())
            .unwrap();
        if session.state.player_work().active().is_none() {
            break;
        }
    }
    assert!(session.state.player_work().active().is_none());
    assert!(
        deep_hearth::surface::active_player_surface_gathering_commodity(&session.state).is_none()
    );
}

fn stone_campfire_from_wilderness() -> Session {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    session
}

fn split_single_stack_into_thermal_cohorts(session: &mut Session) {
    // Preserve the gathered mass but model two distinct thermal cohorts in a
    // current-schema save, then admit it through the normal load boundary.
    let mut saved: serde_json::Value = serde_json::from_slice(&snapshot(&session)).unwrap();
    let inventory = &mut saved["state"]["systems"]["inventory"];
    let next = inventory["next_lot_id"].as_u64().unwrap();
    let lots = inventory["lots"].as_object_mut().unwrap();
    assert_eq!(lots.len(), 1);
    let original = lots.values_mut().next().unwrap();
    let mass = original["mass"].as_u64().unwrap();
    let mut second = original.clone();
    original["mass"] = serde_json::json!(1);
    second["mass"] = serde_json::json!(mass - 1);
    second["id"] = serde_json::json!(next);
    second["profile"]["temperature"] = serde_json::json!(280_000);
    lots.insert(next.to_string(), second);
    inventory["next_lot_id"] = serde_json::json!(next + 1);
    session.state = serde_json::from_value::<LoadedSaveEnvelope>(saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
}

#[test]
fn named_storage_transfers_preserve_distinct_thermal_cohorts() {
    let mut session = stone_campfire_from_wilderness();
    session.command("ground").unwrap();
    split_single_stack_into_thermal_cohorts(&mut session);
    let before = snapshot(&session);
    for command in [
        "stash 1 timber log",
        "stash 1 timber log 0.001",
        "stash 1 stone",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let mut bulk = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for invalid in [
        "stash 1 all",
        "stash 1 all stone",
        "stash 1 all timber log 1",
    ] {
        assert!(bulk.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&bulk), before);
    }
    let catalog = bulk.command("storage").unwrap().0;
    assert!(catalog.contains("'all NAME'"), "{catalog}");
    let report = bulk.command("stash 1 all TIMBER LOG").unwrap().0;
    assert!(report.contains("1000 g TIMBER LOG in 2 moves"), "{report}");
    assert!(report.contains("All matching material moved"), "{report}");
    session.command("stash 1 1").unwrap();
    session.command("stash 1 timber log").unwrap();
    let stored = snapshot(&session);
    assert_eq!(snapshot(&bulk), stored);
    let error = session.command("withdraw 1 timber log").unwrap_err();
    assert!(error.contains("multiple stacks"), "{error}");
    assert_eq!(snapshot(&session), stored);
    let report = bulk.command("withdraw 1 all timber log").unwrap().0;
    assert!(report.contains("1000 g timber log in 2 moves"), "{report}");
    session.command("withdraw 1 1").unwrap();
    session.command("withdraw 1 timber log").unwrap();
    assert_eq!(snapshot(&bulk), snapshot(&session));
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(inventory.carried().stacks().len(), 2);
    assert!(inventory.local_containers()[0].stacks().is_empty());
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn bulk_local_transfer_reports_partial_capacity_and_retains_remaining_cohort() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::logistics::validate_allocate_player_ground_stockpile;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = stone_campfire_from_wilderness();
    session.command("ground").unwrap();
    split_single_stack_into_thermal_cohorts(&mut session);
    session.command("stash 1 all timber log").unwrap();
    let target = validate_allocate_player_ground_stockpile(
        &session.registries,
        &session.state,
        Mass::from_milligrams(500_000),
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(inv.local_containers()[1].stockpile(), target);
    let before = snapshot(&session);
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let report = session.command("transfer 1 2 all timber log").unwrap().0;
    assert!(report.contains("500 g timber log in 2 moves"), "{report}");
    assert!(report.contains("Stopped after a partial move"), "{report}");
    manual.command("transfer 1 2 1").unwrap();
    manual.command("transfer 1 2 1").unwrap();
    assert_eq!(snapshot(&session), snapshot(&manual));
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.local_containers()[0].stored(),
        Mass::from_milligrams(500_000)
    );
    assert_eq!(
        inv.local_containers()[1].stored(),
        Mass::from_milligrams(500_000)
    );
    assert_eq!(inv.local_containers()[1].stacks().len(), 2);
    let before = snapshot(&session);
    assert!(session.command("transfer 1 2 all timber log").is_err());
    assert_eq!(snapshot(&session), before);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn campfire_catalog_lists_each_physical_fuel_cohort() {
    let mut session = stone_campfire_from_wilderness();
    split_single_stack_into_thermal_cohorts(&mut session);
    let before = snapshot(&session);
    let (catalog, _) = session.command("fire").unwrap();
    assert!(catalog.contains("feed-fire 1 1 ("), "{catalog}");
    assert!(catalog.contains("feed-fire 1 2 ("), "{catalog}");
    assert!(catalog.contains("0.001 g, 0.000012 MJ"), "{catalog}");
    assert_eq!(snapshot(&session), before);
    let (burned, _) = session.command("feed-fire 1 1").unwrap();
    assert!(burned.contains("Burned"), "{burned}");
    let (remaining, _) = session.command("fire").unwrap();
    assert!(remaining.contains("feed-fire 1 1 ("), "{remaining}");
    assert!(!remaining.contains("feed-fire 1 2 ("), "{remaining}");
}

#[test]
fn finite_campfire_fuel_warms_player_and_preserves_terminal_matter() {
    let mut empty = Session::new(24318).unwrap();
    let before = snapshot(&empty);
    let (fire, _) = empty.command("fire").unwrap();
    assert!(fire.contains("Requires 1000 g stone"));
    assert!(fire.contains("none at your current location"));
    for invalid in [
        "build-fire",
        "feed-fire 1 1",
        "feed-fire 0 1",
        "feed-fire 1 0",
    ] {
        assert!(empty.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&empty), before);

    let mut session = stone_campfire_from_wilderness();
    let (catalog, _) = session.command("fire").unwrap();
    assert!(catalog.contains("stone-ring campfire | 0.000 MJ stored"));
    assert!(catalog.contains("Fuel: up to 1000 g timber log per charge"));
    assert!(catalog.contains("Fuel: up to 500 g wood chips per charge"));
    assert!(catalog.contains("feed-fire 1 1"));
    let before_invalid = snapshot(&session);
    let bad_fuel = session.command("feed-fire 1 2").unwrap_err();
    assert!(bad_fuel.contains("selection 2 is not available (1..=1)"));
    assert_eq!(snapshot(&session), before_invalid);

    // In mild weather paid construction can leave the survivor fully warm.
    // Observe real unfueled cooling before testing recovery from a fuel charge.
    for _ in 0..12 {
        if session
            .state
            .survival()
            .player()
            .unwrap()
            .thermal_comfort_ppm()
            < 990_000
        {
            break;
        }
        session.command("wait 7200").unwrap();
    }
    assert!(
        session
            .state
            .survival()
            .player()
            .unwrap()
            .thermal_comfort_ppm()
            < 1_000_000,
        "the unfueled worksite must lose some comfort before the recovery comparison"
    );

    let total_before = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let warmth_before = session
        .state
        .survival()
        .player()
        .unwrap()
        .thermal_comfort_ppm();
    let (burned, _) = session.command("feed-fire 1 1").unwrap();
    assert!(burned.contains("Burned 1000 g timber log in the campfire"));
    assert!(burned.contains("12.000 MJ"));
    let (status, _) = session.command("status").unwrap();
    assert!(status.contains("Local warmth: stone-ring campfire | 12.000 MJ stored"));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        total_before,
    );
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (first, _) = session.command("wait 7200").unwrap();
    let (replay, _) = restored.command("wait 7200").unwrap();
    assert_eq!(first, replay);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(
        session
            .state
            .survival()
            .player()
            .unwrap()
            .thermal_comfort_ppm()
            > warmth_before
    );
    let (fire_after, _) = session.command("fire").unwrap();
    let fire_stored = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .stored();
    assert!(fire_stored > deep_hearth::core::quantity::Energy::ZERO);
    assert!(fire_stored < deep_hearth::content::CAMPFIRE_FUEL_THERMAL_ENERGY);
    assert!(fire_after.contains(&format!(
        "{} stored",
        super::fire::energy_label(fire_stored)
    )));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        total_before,
    );
    session.command("w 20").unwrap();
    session.command("wait 10").unwrap();
    assert!(
        session
            .command("fire")
            .unwrap()
            .0
            .contains("none at your current location")
    );
    let remote_snapshot = snapshot(&session);
    assert!(session.command("feed-fire 1 1").is_err());
    assert_eq!(snapshot(&session), remote_snapshot);
}

#[test]
fn campfire_accepts_woodworking_byproduct_as_distinct_finite_fuel() {
    let mut session = prepared_flint_and_handle();
    for command in [
        "n 20",
        "wait 10",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("wood chips | 800 g"));
    assert!(inventory.contains("flint flakes | 80 g"));
    let before = snapshot(&session);
    let wrong_fuel = session.command("feed-fire 1 2").unwrap_err();
    assert!(wrong_fuel.contains("use 'fire' to see eligible local and carried stacks"));
    assert_eq!(snapshot(&session), before);
    let accounting = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let (result, _) = session.command("feed-fire 1 1").unwrap();
    assert!(result.contains("Burned 500 g wood chips"));
    assert!(result.contains("5.000 MJ"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("wood chips | 300 g"));
    // The combustion owner accepts a bounded partial fuel charge, so the
    // remaining 300 g of conserved chips can be burned rather than discarded.
    assert!(
        session
            .command("fire")
            .unwrap()
            .0
            .contains("5.000 MJ stored")
    );
    let (second, _) = session.command("feed-fire 1 1").unwrap();
    assert!(second.contains("Burned 300 g wood chips"), "{second}");
    let after_two_charges = snapshot(&session);
    assert!(session.command("feed-fire 1 1").is_err());
    assert_eq!(snapshot(&session), after_two_charges);
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        accounting,
    );
    assert!(
        session
            .command("fire")
            .unwrap()
            .0
            .contains("8.000 MJ stored")
    );
}

#[test]
fn angled_pointing_constructs_real_timber_post_with_local_visibility_and_replay() {
    let mut session = Session::new(24318).unwrap();
    let original = snapshot(&session);
    assert!(session.command("sprint e-down 3").is_err());
    assert!(session.command("jump s-down 10").is_err());
    let (initial, _) = session.command("look e-down").unwrap();
    assert!(initial.contains("Pointed at"));
    assert!(!initial.contains("Nearby framing"));
    assert_eq!(snapshot(&session), original);
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 3250",
        "wait work",
        "select 1",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let target = session.command("look e-down").unwrap().0;
    assert!(
        target.contains("Pointed at weathered soil at (11,1,9), face Top"),
        "{target}"
    );
    let total = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let (queued, _) = session.command("use e-down").unwrap();
    assert!(queued.contains("Action queued for the next simulation boundary."));
    let (admitted, _) = session.command("wait 72").unwrap();
    assert!(admitted.contains("Structural construction started."));
    let checkpoint = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (finished, _) = session.command("wait work").unwrap();
    let (replayed, _) = restored.command("wait work").unwrap();
    assert_eq!(finished, replayed);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(finished.contains("Construction finished"));
    let (look, _) = session.command("look").unwrap();
    assert!(look.contains("Nearby framing: axial compression at (11,2,9) | Active | 3250 g"));
    let (aimed, _) = session.command("look at 11 2 9").unwrap();
    assert!(
        aimed.contains("Break target: framing at (11,2,9) | 3250 g."),
        "the pointed look must identify the structural break target: {aimed}"
    );
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        total,
    );
    session.command("empty").unwrap();
    let (broken, _) = session.command("break at 11 2 9").unwrap();
    assert!(broken.contains("Action queued"), "{broken}");
    let (started, _) = session.command("wait boundary").unwrap();
    assert!(
        started.contains("Structural dismantling started"),
        "{started}"
    );
    let (recovered, _) = session.command("wait work").unwrap();
    assert!(
        recovered.contains(
            "Dismantling finished: Recovered 3250 g of structural materials into your pack."
        ),
        "{recovered}"
    );
    session.command("w 20").unwrap();
    session.command("wait 10").unwrap();
    let (remote, _) = session.command("look").unwrap();
    assert!(!remote.contains("Nearby framing"));
}

#[test]
fn sprint_sneak_crouch_and_jump_use_authoritative_body_motion() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    for invalid in [
        "sprint",
        "sneak",
        "sprint up",
        "sneak down",
        "sprint e 0",
        "sneak e 241",
        "jump up",
        "jump 10",
        "jump n 241",
        "crouch 0",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);

    let (crouched, _) = session.command("crouch").unwrap();
    assert!(crouched.contains("Body: Crouching"));
    assert_eq!(session.state.control_tick().value(), 1);
    let (released, _) = session.command("wait 1").unwrap();
    assert!(released.contains("Body: Standing"));
    let (jump, _) = session.command("jump").unwrap();
    assert!(jump.contains("Airborne: gravity is active"));
    assert!(
        session
            .state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position()
            .y_nanometers()
            > 2_000_000_000
    );
    let midair = snapshot(&session);
    let mut resumed = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&midair)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (first, _) = session.command("wait 10").unwrap();
    let (second, _) = resumed.command("wait 10").unwrap();
    assert_eq!(first, second);
    assert_eq!(snapshot(&session), snapshot(&resumed));

    let mut walking = Session::new(24318).unwrap();
    let mut sprinting = Session::new(24318).unwrap();
    let east = PlayerControlInput::new(HorizontalControlInput::new(1_000_000, 0).unwrap());
    for _ in 0..12 {
        walking
            .step(PlayerDirectControlInput::new(east), &mut String::new())
            .unwrap();
        sprinting
            .step(
                PlayerDirectControlInput::new(east.with_sprint(true)),
                &mut String::new(),
            )
            .unwrap();
    }
    let walk_x = walking
        .state
        .logistics()
        .player()
        .unwrap()
        .body()
        .foot_position()
        .x_nanometers();
    let sprint_x = sprinting
        .state
        .logistics()
        .player()
        .unwrap()
        .body()
        .foot_position()
        .x_nanometers();
    assert!(
        sprint_x > walk_x,
        "sprinting must move farther through production kinematics"
    );
    assert_eq!(walking.state.control_tick(), sprinting.state.control_tick());
    let mut sneaking = Session::new(24318).unwrap();
    let (sneak, _) = sneaking.command("sneak e 3").unwrap();
    assert!(sneak.contains("Body: Crouching"));
    let (running, _) = Session::new(24318).unwrap().command("sprint e 3").unwrap();
    assert!(running.contains("Advanced 3 control ticks"));
}

#[test]
fn trek_distinguishes_new_sightings_from_changes_in_observation_range() {
    let mut session = Session::new(24318).unwrap();
    let (approach, _) = session.command("trek e 1 steady").unwrap();
    assert_eq!(session.state.tick().value(), 0);
    assert!(approach.contains("Trekked 1 of 1 cells"), "{approach}");
    assert!(
        !approach.contains("resident has approached"),
        "the resident did not take a simulation step: {approach}"
    );
    let (travel, _) = session.command("trek s 2").unwrap();
    assert!(travel.contains("Trekked 2 of 2 cells"), "{travel}");
}

#[test]
fn natural_visible_one_metre_descent_accepts_explicit_descent() {
    let mut session = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    let look = session.opening();
    assert!(look.contains("E down 1m"), "{look}");
    let before = snapshot(&session);
    let level = session.command("descend s").unwrap().0;
    assert!(level.contains("Trekked 0 of 1 cells"), "{level}");
    assert_eq!(snapshot(&session), before);

    let descent = session.command("descend e").unwrap().0;
    assert!(descent.contains("Trekked 1 of 1 cells"), "{descent}");
    assert!(descent.contains("At (-315,5,-122)"), "{descent}");
    assert!(descent.contains("vitality 100%"), "{descent}");
}

#[test]
fn rugged_trek_matches_explicit_two_metre_maneuvers_on_natural_terrain() {
    let mut rugged = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    for command in [
        "trek e 5 steady",
        "trek s 4 steady",
        "trek w 4 steady",
        "trek s 3 steady",
        "trek e 9 steady",
        "descend s",
        "trek s 5 steady",
        "trek e 9 steady",
    ] {
        rugged.command(command).unwrap();
    }
    assert_eq!(
        rugged.player_position().unwrap(),
        VoxelCoord::new(-297, -3, -109)
    );
    assert!(
        rugged
            .command("look")
            .unwrap()
            .0
            .contains("E up 2m (climb)")
    );
    let before = snapshot(&rugged);
    for command in ["trek e 1 steady", "trek e 1 rugged rugged"] {
        let result = rugged.command(command);
        if command.ends_with("steady") {
            assert!(result.unwrap().0.contains("Trekked 0 of 1 cells"));
        } else {
            assert!(result.is_err());
        }
        assert_eq!(snapshot(&rugged), before);
    }
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&rugged.registries)
            .unwrap(),
        seed: None,
    };
    for (automatic, deliberate) in [
        ("trek e 1 rugged steady", "climb e"),
        ("trek w 1 steady rugged", "descend w"),
    ] {
        let report = rugged.command(automatic).unwrap().0;
        assert!(report.contains("Trekked 1 of 1 cells"), "{report}");
        let report = manual.command(deliberate).unwrap().0;
        assert!(report.contains("Trekked 1 of 1 cells"), "{report}");
        assert_eq!(snapshot(&rugged), snapshot(&manual));
    }
    assert_eq!(
        rugged.player_position().unwrap(),
        VoxelCoord::new(-297, -3, -109)
    );
    validate_persistable_state(&rugged.registries, &rugged.state).unwrap();
}

#[test]
fn natural_opening_lists_visible_resources_nearest_first() {
    let session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let before = snapshot(&session);
    let opening = session.opening();
    let mut resources = opening
        .lines()
        .filter(|line| line.starts_with("Distant visible resource:"));
    assert_eq!(
        resources.next(),
        Some(
            "Distant visible resource: stone 6 west, 4 south, 1 down at (-223,-9,-255) (approach with 'trek toward -223 -9 -255')"
        )
    );
    assert!(resources.any(|line| line.contains("(-239,-11,-259)")));
    assert_eq!(snapshot(&session), before);
}

#[test]
fn natural_landmark_approach_command_reaches_gatherable_stone() {
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let before = snapshot(&session);
    let opening = session.opening();
    let command = opening
        .lines()
        .find(|line| line.starts_with("Distant visible resource: stone"))
        .unwrap()
        .split_once("(approach with '")
        .unwrap()
        .1
        .strip_suffix("')")
        .unwrap();
    assert_eq!(snapshot(&session), before);
    let report = session.command(command).unwrap().0;
    assert!(
        report.contains("Destination reached: (-223,-9,-255)"),
        "{report}"
    );
    assert!(
        report.contains("stone here at (-223,-9,-255)\n"),
        "{report}"
    );
    assert!(report.contains("1. stone | available"), "{report}");
    let gathered = session.command("gather 1 total 5000").unwrap().0;
    assert!(gathered.contains("5000 of 5000 g collected"), "{gathered}");
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn natural_campaign_trek_reaches_finite_wood_and_stone_without_injury() {
    let mut session = Session::new_natural(4_909_227_005_684_505_656).unwrap();
    assert!(
        session
            .opening()
            .contains("Distant visible resource: timber log")
    );
    let before = snapshot(&session);
    for invalid in [
        "trek up",
        "trek e 0",
        "trek n 33",
        "trek",
        "trek steady",
        "descend up",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);
    let mut north = Session::new_natural(4_909_227_005_684_505_656).unwrap();
    let (cliff, _) = north.command("trek n 8 steady").unwrap();
    assert!(cliff.contains("Trekked 5 of 8 cells"), "{cliff}");
    assert!(
        cliff.contains("no clear level or one-metre foothold"),
        "{cliff}"
    );
    let stopped = snapshot(&north);
    assert!(
        north
            .command("trek n 8 steady")
            .unwrap()
            .0
            .contains("Trekked 0 of 8 cells in 0 control ticks")
    );
    assert_eq!(snapshot(&north), stopped);
    let (frame, _) = session.command("trek s 6").unwrap();
    assert!(frame.contains("Trekked 4 of 6 cells"), "{frame}");
    assert!(
        frame.contains("A new loose resource is visible."),
        "{frame}"
    );
    for command in [
        "trek s 2 steady",
        "trek w 1",
        "trek s 1",
        "begin gather 1 3000",
        "wait work",
    ] {
        session.command(command).unwrap();
    }
    let (pack, _) = session.command("inventory").unwrap();
    assert!(pack.contains("timber log | 3000 g"), "{pack}");
    for command in ["trek n 2 steady", "trek w 4 steady", "wait boundary"] {
        session.command(command).unwrap();
    }
    let (frame, _) = session.command("look").unwrap();
    assert!(frame.contains("stone here at (-367,9,-205)"), "{frame}");
    assert!(frame.contains("available 2770.529 g"), "{frame}");
    let replay_bytes = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&replay_bytes)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for command in ["gather 1 2000", "wait work", "inventory", "fire"] {
        let live = session.command(command).unwrap();
        assert_eq!(live, replay.command(command).unwrap());
    }
    assert_eq!(snapshot(&session), snapshot(&replay));
    let (pack, _) = session.command("inventory").unwrap();
    assert!(pack.contains("stone | 2000 g"), "{pack}");
    assert!(
        session
            .command("fire")
            .unwrap()
            .0
            .contains("Campfire construction (build-fire): ready")
    );
    for command in [
        "build-fire",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 6",
        "take 1",
        "feed-fire 1 1",
    ] {
        let live = session.command(command).unwrap();
        assert_eq!(live, replay.command(command).unwrap());
    }
    assert_eq!(snapshot(&session), snapshot(&replay));
    let pack = session.command("inventory").unwrap().0;
    assert!(
        pack.contains("Carried equipment 1: knapped stone pick | 1000 g"),
        "{pack}"
    );
    let fire = session.command("fire").unwrap().0;
    assert!(fire.contains("12.000 MJ stored"), "{fire}");
    assert_eq!(
        session.state.survival().player().unwrap().vitality(),
        deep_hearth::survival::Vitality::MAXIMUM
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn natural_look_identifies_only_actually_visible_tree_species() {
    let first = Session::new_natural(4).unwrap();
    let second = Session::new_natural(4).unwrap();
    let look = first.opening();
    assert!(
        look.contains("Visible juniper"),
        "real seed 4 has an illuminated, unobstructed nearby juniper: {look}",
    );
    assert_eq!(
        look,
        second.opening(),
        "the observed species must replay from the seed"
    );
    assert!(
        !look.contains("TreeRecord"),
        "the player should see species names rather than debug identities",
    );
}

#[test]
fn natural_worlds_replay_across_seeds_without_a_scripted_starter_trail() {
    use deep_hearth::content::{FORM_NATIVE_METAL, MATERIAL_COPPER};
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::world::{HabitatKind, assess_player_habitat};

    let mut habitats = [false; 3];
    let mut sites = std::collections::BTreeSet::new();
    let mut negative = false;
    let mut positive = false;
    for seed in 0..32_u64 {
        let first = Session::new_natural(seed).unwrap();
        let second = Session::new_natural(seed).unwrap();
        assert_eq!(
            snapshot(&first),
            snapshot(&second),
            "seed {seed} must fully replay"
        );
        assert_eq!(
            first
                .state
                .available_adjacent_traversal_destinations()
                .count(),
            0,
            "natural world must not inject the seven-cell tutorial graph"
        );
        assert!(first.state.world().chunks().count() >= 9);
        assert!(
            first.state.available_surface_resources().all(|source| {
                source.commodity() != CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL)
            }),
            "natural start must not inject free metal"
        );
        let at = first.player_position().unwrap();
        sites.insert((at.x(), at.y(), at.z()));
        negative |= at.x() < 0 || at.z() < 0;
        positive |= at.x() > 0 || at.z() > 0;
        let kind = assess_player_habitat(&first.state).expect("generated ground has habitat");
        habitats[match kind {
            HabitatKind::DampGrove => 0,
            HabitatKind::MixedWoodland => 1,
            HabitatKind::DryScrub => 2,
        }] = true;
        assert_eq!(
            deep_hearth::core::state::validate_loaded_state(&first.registries, &first.state),
            Ok(())
        );
        assert!(calculate_matter_accounting(&first.state).is_ok());
    }
    assert_eq!(
        habitats, [true; 3],
        "32 natural starts must span all three ecological pressures"
    );
    assert!(
        negative && positive,
        "seeded spawns must exercise signed-world coordinates"
    );
    assert!(
        sites.len() >= 24,
        "seeds must not merely rotate one authored clearing"
    );
}

#[test]
fn requested_habitats_select_real_standing_ground_and_survive_save_replay() {
    use deep_hearth::world::{HabitatKind, assess_player_habitat};
    for habitat in [
        HabitatKind::DryScrub,
        HabitatKind::MixedWoodland,
        HabitatKind::DampGrove,
    ] {
        let first = Session::new_natural_in_habitat(1_837_596_006, Some(habitat)).unwrap();
        let second = Session::new_natural_in_habitat(1_837_596_006, Some(habitat)).unwrap();
        assert_eq!(snapshot(&first), snapshot(&second));
        assert_eq!(assess_player_habitat(&first.state), Some(habitat));
        let body = first.player_position().unwrap();
        assert_eq!(first.state.world().block_at(body), Some(BlockStateId::AIR));
        // A valid spawn can stand on generated soil as well as exposed rock.
        // Test actual fixed support and body grounding rather than a particular terrain material.
        assert!(deep_hearth::logistics::player_body_has_fixed_floor(
            &first.registries,
            &first.state
        ));
        assert!(deep_hearth::logistics::player_body_is_grounded(
            &first.registries,
            &first.state
        ));
        let bytes = snapshot(&first);
        let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
            .unwrap()
            .into_state(&first.registries)
            .unwrap();
        assert_eq!(
            serde_json::to_vec(&SaveEnvelope::new(&first.registries, &restored)).unwrap(),
            bytes
        );
    }
}

#[test]
fn seeded_opening_is_replayable_and_uses_authoritative_admission() {
    let first = Session::new(24318).unwrap();
    let second = Session::new(24318).unwrap();
    assert_eq!(snapshot(&first), snapshot(&second));
    assert!(first.state.survival().player().is_some());
    assert!(first.state.world().chunks().count() >= 9);
    assert!(first.opening().contains("seed 24318"));
    assert!(first.opening().contains("Condition: vitality"));
    assert!(first.opening().contains("berries 1 east at (9,2,8)"));
    assert!(first.opening().contains("Visible water 1 east, 1 south"));
    assert!(first.opening().contains("Hand: empty"));
    assert!(first.opening().contains("13 C"));
}

#[test]
fn text_commands_execute_real_multirate_control_ticks() {
    let mut session = Session::new(24318).unwrap();
    let start = snapshot(&session);
    let (frame, continue_playing) = session.command("wait 72").unwrap();
    assert!(continue_playing);
    assert!(frame.contains("Advanced 72 control ticks"));
    assert_eq!(
        session.state.control_tick().value(),
        CONTROL_TICKS_PER_SIMULATION_TICK
    );
    assert_eq!(session.state.tick().value(), 1);
    assert_ne!(snapshot(&session), start);

    let (frame, _) = session.command("use down").unwrap();
    assert!(frame.contains("Use:"));
    assert_eq!(
        session.state.control_tick().value(),
        CONTROL_TICKS_PER_SIMULATION_TICK + 1
    );
}

#[test]
fn walking_to_berries_and_gathering_reaches_real_carried_inventory() {
    let mut session = Session::new(24318).unwrap();
    let (moving, _) = session.command("e 20").unwrap();
    assert!(moving.contains("Still moving: wait 10"));
    assert!(moving.contains("berries here"));
    let (settled, _) = session.command("wait 10").unwrap();
    assert!(!settled.contains("Still moving"));
    assert!(settled.contains("Food: Fruit, fresh; estimated spoilage in"));
    assert!(!settled.contains("TickSpan("));
    let (began, _) = session.command("gather 1").unwrap();
    assert!(began.contains("Gathering started"));
    assert!(began.contains("Work: Gathering 500 g of berries"));
    assert!(began.contains("scheduled completion in"));
    let (finished, _) = session.command("wait 1600").unwrap();
    assert!(finished.contains("Gathered:"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("berries | 500 g"));
}

#[test]
fn progression_catalog_search_exposes_missing_inputs_without_mutation() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    let (gear, _) = session.command("gear find woodworking adze").unwrap();
    assert!(gear.contains("23. hafted stone woodworking adze"));
    assert!(gear.contains("Requires 200 g wood handle"));
    assert!(gear.contains("shape wood handle (8)"), "{gear}");
    assert!(gear.contains("knap stone tool (7)"), "{gear}");
    assert!(gear.contains("recipes find wood handle"), "{gear}");
    assert!(!gear.contains("knapped stone pick"));
    let (assembly_search, _) = session.command("recipes find ADZE").unwrap();
    assert!(
        assembly_search.contains("hafted stone woodworking adze (assemble 23)"),
        "{assembly_search}"
    );
    assert!(
        assembly_search.contains("gear find adze"),
        "{assembly_search}"
    );
    let error = session.command("assemble 23").unwrap_err();
    assert!(
        error.contains("need 200 g wood handle (0 g available in selected source)"),
        "{error}"
    );
    let (recipes, _) = session.command("recipes find WOOD HANDLE").unwrap();
    assert!(recipes.contains("8. shape wood handle"));
    assert!(recipes.contains("1000 g timber log | materials for 0 batches"));
    assert!(
        recipes.contains("Input sources: 'materials timber log'"),
        "{recipes}"
    );
    assert!(recipes.contains("Projected work per batch: by hand: 2m 24s"));
    assert!(!recipes.contains("knap stone tool"));
    let (boards, _) = session.command("recipes find shape timber boards").unwrap();
    assert!(boards.contains("Optional construction choices: "));
    assert!(boards.contains("hafted stone woodworking adze (assemble 23)"));
    assert!(boards.contains("by-hand work remains available if admitted"));
    assert!(boards.contains("Projected work per batch: by hand: "));
    assert!(!boards.contains("blocked: no suitable"));
    let error = session.command("craft 8").unwrap_err();
    assert!(
        error.contains("need 1000 g timber log (0 g available in selected source)"),
        "{error}"
    );
    assert!(error.contains("'materials timber log'"), "{error}");
    let (missing, _) = session.command("recipes find nonexistent").unwrap();
    assert!(missing.contains("No manual recipes match"));
    let (missing, _) = session.command("gear find nonexistent").unwrap();
    assert!(missing.contains("No assembly definitions match"));
    assert!(missing.contains("recipes find nonexistent"), "{missing}");
    for (command, catalog) in [("gather 1", "'gather'"), ("drink 1", "'drink'")] {
        let error = session.command(command).unwrap_err();
        assert!(error.contains(catalog), "{error}");
    }
    assert_eq!(snapshot(&session), before);
}

#[test]
fn gathered_flint_can_be_crafted_through_ordinary_carried_recipe() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    let (empty, _) = session.command("recipes").unwrap();
    assert!(empty.contains("No recipes have enough carried or local stored input"));
    let (all, _) = session.command("recipes all").unwrap();
    assert!(all.contains("99. knap flint cutting head"));
    for invalid in [
        "craft 0",
        "craft 99",
        "craft 99 0",
        "craft 99 1 with 1",
        "craft 99 1 from 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);

    for command in ["e 20", "wait 10", "s 20", "wait 10", "s 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let (available, _) = session.command("gather").unwrap();
    assert!(available.contains("2. flint nodule"));
    let (started, _) = session.command("gather 2 300").unwrap();
    assert!(started.contains("Gathering started"));
    let (gathered, _) = session.command("wait work").unwrap();
    assert!(gathered.contains("Gathered:"));
    let (recipes, _) = session.command("recipes").unwrap();
    assert!(recipes.contains("99. knap flint cutting head"));
    assert!(recipes.contains("materials for 1 batch | by hand"));
    assert!(recipes.contains("Recipes without sufficient input are hidden."));
    assert!(recipes.contains("'recipes find NAME' or 'recipes all'"));
    assert!(recipes.contains("Projected work per batch: by hand: 1m 48s"));
    let before_rejection = snapshot(&session);
    let error = session.command("craft 99 2").unwrap_err();
    assert!(
        error.contains("need 600 g flint nodule (300 g available in selected source)"),
        "{error}"
    );
    assert!(session.command("craft 99 from 1").is_err());
    assert_eq!(snapshot(&session), before_rejection);
    let (started, _) = session.command("craft 99").unwrap();
    assert!(started.contains("Started knap flint cutting head"));
    assert!(started.contains("scheduled completion in 1m 48s"));
    let (finished, _) = session.command("wait work").unwrap();
    assert!(finished.contains("Craft completed: knap flint cutting head"));
    assert!(finished.contains("Received 220 g knapped flint cutting head (carried)"));
    assert!(finished.contains("Received 80 g flint flakes (carried)"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried matter: 300 g / 25000 g"));
    assert!(inventory.contains("knapped flint cutting head | 220 g"));
    assert!(inventory.contains("flint flakes | 80 g | 20 C"));
}

#[test]
fn manual_crafting_continues_deterministically_after_trusted_save_load() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 2 300",
        "wait work",
        "craft 99",
    ] {
        session.command(command).unwrap();
    }
    let saved = snapshot(&session);
    let envelope: LoadedSaveEnvelope = serde_json::from_slice(&saved).unwrap();
    let restored_state = envelope.into_state(&session.registries).unwrap();
    let mut restored = Session {
        registries: build_registries(),
        state: restored_state,
        seed: None,
    };
    assert_eq!(snapshot(&session), snapshot(&restored));
    let (original_finished, _) = session.command("wait work").unwrap();
    let (restored_finished, _) = restored.command("wait work").unwrap();
    assert_eq!(original_finished, restored_finished);
    assert!(original_finished.contains("Received 220 g knapped flint cutting head"));
    assert_eq!(snapshot(&session), snapshot(&restored));
}

fn prepared_flint_and_handle() -> Session {
    let mut session = Session::new(24318).unwrap();
    // Follow visible opening resources, not test-only material insertion.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "craft 8",
        "wait work",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 2 300",
        "wait work",
        "craft 99",
        "wait work",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    session
}

#[test]
fn pointed_equipment_placement_reuses_real_custody_and_replays() {
    use deep_hearth::logistics::{
        PlayerActiveSelection, PlayerEquipmentPlacementError, validate_place_carried_equipment,
    };
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::spatial::VoxelCoord;
    use deep_hearth::world::aim_player_at_voxel;
    let mut session = prepared_flint_and_handle();
    for command in ["assemble 58", "take 1", "equip 1"] {
        session.command(command).unwrap();
    }
    let Some(PlayerActiveSelection::Equipment(equipment)) =
        session.state.logistics().active_selection()
    else {
        panic!("carried knife must be selected");
    };
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let position = session.player_position().unwrap();
    let (walk, destination, ground, aim) = [("w", -1, 0), ("n", 0, -1), ("s", 0, 1), ("e", 1, 0)]
        .into_iter()
        .find_map(|(walk, dx, dz)| {
            let ground = VoxelCoord::new(position.x() + dx, position.y() - 1, position.z() + dz);
            let destination = VoxelCoord::new(ground.x(), ground.y() + 1, ground.z());
            let aim = aim_player_at_voxel(&session.registries, &session.state, ground).ok()?;
            let plan = validate_place_carried_equipment(
                &session.registries,
                &session.state,
                equipment,
                aim,
            )
            .ok()?;
            (plan.destination() == destination).then_some((walk, destination, ground, aim))
        })
        .expect("a reachable clear adjacent terrain top");
    let before = snapshot(&session);
    assert!(
        matches!(validate_place_carried_equipment(&session.registries, &session.state, equipment, deep_hearth::spatial::ViewDirection::new(0,-1_000_000,0).unwrap()), Err(PlayerEquipmentPlacementError::DestinationBlocked { position: blocked }) if blocked == position)
    );
    let report = session
        .command(&format!(
            "look at {} {} {}",
            ground.x(),
            ground.y(),
            ground.z()
        ))
        .unwrap()
        .0;
    assert!(report.contains("Equipment placement: ready"), "{report}");
    assert_eq!(snapshot(&session), before);
    assert!(matches!(
        validate_place_carried_equipment(
            &session.registries,
            &session.state,
            equipment,
            deep_hearth::spatial::ViewDirection::new(0, 1_000_000, 0).unwrap()
        ),
        Err(PlayerEquipmentPlacementError::NoTarget | PlayerEquipmentPlacementError::Target(_))
    ));
    assert_eq!(snapshot(&session), before);
    let stale =
        validate_place_carried_equipment(&session.registries, &session.state, equipment, aim)
            .unwrap();
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let command = format!("use at {} {} {}", ground.x(), ground.y(), ground.z());
    let report = session.command(&command).unwrap().0;
    assert!(report.contains("Placed equipment"), "{report}");
    assert_eq!(report, replay.command(&command).unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    let placed = snapshot(&session);
    assert!(
        stale
            .commit(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), placed);
    assert_eq!(session.player_position().unwrap(), position);
    assert_eq!(
        session
            .state
            .logistics()
            .stationary_equipment_position(equipment),
        Some(destination)
    );
    assert_eq!(session.state.logistics().active_selection(), None);
    assert!(session.command("take 1").is_err());
    assert_eq!(snapshot(&session), placed);
    let pickup_aim = aim_player_at_voxel(&session.registries, &session.state, destination).unwrap();
    let pickup_preview = format!(
        "look at {} {} {}",
        destination.x(),
        destination.y(),
        destination.z()
    );
    assert!(
        session
            .command(&pickup_preview)
            .unwrap()
            .0
            .contains("Equipment pickup: ready")
    );
    assert_eq!(snapshot(&session), placed);
    let stale_pickup = deep_hearth::logistics::validate_pointed_equipment_pickup(
        &session.registries,
        &session.state,
        pickup_aim,
    )
    .unwrap();
    let pickup_command = format!(
        "use at {} {} {}",
        destination.x(),
        destination.y(),
        destination.z()
    );
    let report = session.command(&pickup_command).unwrap().0;
    assert!(report.contains("Picked up equipment"), "{report}");
    assert_eq!(report, replay.command(&pickup_command).unwrap().0);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(session.player_position().unwrap(), position);
    assert!(session.state.logistics().is_equipment_carried(equipment));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let picked = snapshot(&session);
    assert!(
        stale_pickup
            .commit(&session.registries, &mut session.state)
            .is_err()
    );
    assert_eq!(snapshot(&session), picked);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&placed)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    replay.state = serde_json::from_slice::<LoadedSaveEnvelope>(&placed)
        .unwrap()
        .into_state(&replay.registries)
        .unwrap();
    for branch in [&mut session, &mut replay] {
        branch.command(&format!("trek {walk} 1 steady")).unwrap();
        assert_eq!(branch.player_position().unwrap(), destination);
        branch.command("take 1").unwrap();
        assert!(branch.state.logistics().is_equipment_carried(equipment));
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        validate_persistable_state(&branch.registries, &branch.state).unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&replay));
}

#[test]
fn equipment_catalog_reports_live_action_blockers_without_mutating_state() {
    let mut session = prepared_flint_and_handle();
    session.command("gather 1 100").unwrap();
    let before = snapshot(&session);
    let (gear, _) = session.command("gear").unwrap();
    assert!(gear.contains("58. hafted flint woodworking knife | 420 g | blocked: Finish the current task with 'wait finish'"));
    for command in ["assemble 58", "build-fire"] {
        let error = session.command(command).unwrap_err();
        assert!(error.contains("wait finish"), "{command}: {error}");
    }
    let fire = session.command("fire").unwrap().0;
    assert!(
        fire.contains("Campfire construction (build-fire): blocked: Finish the current task with 'wait finish'"),
        "{fire}"
    );
    assert_eq!(snapshot(&session), before);

    session.command("wait work").unwrap();
    assert!(
        session
            .command("gear")
            .unwrap()
            .0
            .contains("58. hafted flint woodworking knife | 420 g | ready")
    );
    session.command("assemble 58").unwrap();
    let (gear, _) = session.command("gear").unwrap();
    assert!(gear.contains("take 1: ready"));
    assert!(gear.contains("recover 1: ready"));

    session.command("gather 1 100").unwrap();
    let before = snapshot(&session);
    let (gear, _) = session.command("gear").unwrap();
    assert!(gear.contains("take 1: blocked:"));
    assert!(gear.contains("recover 1: blocked:"));
    assert!(session.command("take 1").is_err());
    assert!(session.command("recover 1").is_err());
    assert_eq!(snapshot(&session), before);
    session.command("wait work").unwrap();
    let (gear, _) = session.command("gear").unwrap();
    assert!(gear.contains("take 1: ready"));
    assert!(gear.contains("recover 1: ready"));
    session.command("take 1").unwrap();
}

#[test]
fn flint_knife_assembly_local_pickup_and_disassembly_conserve_player_matter() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    let (all, _) = session.command("gear all").unwrap();
    assert!(all.contains("58. hafted flint woodworking knife"));
    assert!(all.contains("Requires 220 g knapped flint cutting head"));
    let (ready, _) = session.command("gear").unwrap();
    assert!(ready.contains("None available from carried or local stored materials"));
    for invalid in [
        "assemble 58",
        "assemble 0",
        "take 1",
        "recover 1",
        "equip 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);

    let mut session = prepared_flint_and_handle();
    let before_catalog = snapshot(&session);
    let (ready, _) = session.command("gear").unwrap();
    assert!(ready.contains("58. hafted flint woodworking knife | 420 g | ready"));
    assert!(ready.contains("Assemblies without sufficient usable materials are hidden."));
    assert!(ready.contains("'gear find NAME' or 'gear all'"));
    assert_eq!(snapshot(&session), before_catalog);
    let (assembled, _) = session.command("assemble 58").unwrap();
    assert!(assembled.contains("Assembled hafted flint woodworking knife"));
    assert!(assembled.contains("not in your pack"));
    assert!(assembled.contains("Local gear 1: use 'take 1'"));
    assert!(session.command("equip 1").is_err());
    let (local, _) = session.command("gear").unwrap();
    assert!(local.contains("1. hafted flint woodworking knife | 420 g | condition 100%"));
    let (recovered, _) = session.command("recover 1").unwrap();
    assert!(recovered.contains("Recovered hafted flint woodworking knife into carried materials"));
    let (materials, _) = session.command("inventory").unwrap();
    assert!(materials.contains("wood handle | 200 g"));
    assert!(materials.contains("knapped flint cutting head | 220 g"));
    assert!(materials.contains("Carried matter: 1300 g / 25000 g"));
    assert!(session.command("take 1").is_err());

    let (assembled, _) = session.command("assemble 58").unwrap();
    assert!(assembled.contains("Local gear 1: use 'take 1'"));
    let (picked_up, _) = session.command("take 1").unwrap();
    assert!(picked_up.contains("Picked up hafted flint woodworking knife"));
    assert!(picked_up.contains("Use 'equip 1'"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried equipment 1: hafted flint woodworking knife | 420 g"));
    assert!(inventory.contains("Carried matter: 880 g / 24580 g"));
    let (held, _) = session.command("equip 1").unwrap();
    assert!(held.contains("Holding hafted flint woodworking knife"));
    assert!(held.contains("Hand: hafted flint woodworking knife"));

    let saved = snapshot(&session);
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&saved).unwrap();
    let restored = Session {
        registries: build_registries(),
        state: decoded.into_state(&session.registries).unwrap(),
        seed: None,
    };
    assert_eq!(snapshot(&restored), saved);
    assert!(
        restored
            .opening()
            .contains("Hand: hafted flint woodworking knife")
    );
    let (dropped, _) = session.command("drop").unwrap();
    assert!(dropped.contains("Drop:"));
    let (local, _) = session.command("gear").unwrap();
    assert!(local.contains("1. hafted flint woodworking knife"));
    session.command("take 1").unwrap();
    assert!(session.command("equip 1").is_ok());
}

#[test]
fn carried_flint_knife_accelerates_timed_woodwork_and_survives_work_save() {
    let mut session = prepared_flint_and_handle();
    for command in [
        "assemble 58",
        "take 1",
        "equip 1",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let saved_before = snapshot(&session);
    let mut without_tool = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved_before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (bare, _) = without_tool.command("craft 14").unwrap();
    assert!(bare.contains("Work: shape timber boards; scheduled completion in 3m 0s"));
    let (with_tool, _) = session.command("craft 14 with 1").unwrap();
    assert!(with_tool.contains("Work: shape timber boards; scheduled completion in 1m 12s"));
    let started = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&started)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let (done, _) = session.command("wait work").unwrap();
    let (replayed, _) = restored.command("wait work").unwrap();
    assert_eq!(done, replayed);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(done.contains("Craft completed: shape timber boards"));
    assert!(done.contains("Received 800 g timber board (carried)"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried equipment 1: hafted flint woodworking knife"));
    assert!(inventory.contains("condition 98%"));
    assert!(inventory.contains("wood chips | 1000 g"));
    assert!(inventory.contains("timber board | 800 g"));
}

#[test]
fn local_crafting_uses_equipment_without_picking_it_up() {
    let mut session = prepared_flint_and_handle();
    for command in [
        "assemble 58",
        "take 1",
        "equip 1",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "drop",
        "wait boundary",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let (recipes, _) = session.command("recipes").unwrap();
    assert!(
        recipes.contains("at 1 (hafted flint woodworking knife)"),
        "{recipes}"
    );
    let before = snapshot(&session);
    assert!(session.command("craft 14 at 2").is_err());
    assert!(session.command("craft 14 with 1 at 1").is_err());
    assert_eq!(snapshot(&session), before);
    let (started, _) = session.command("craft 14 at 1").unwrap();
    assert!(
        started.contains("Work: shape timber boards; scheduled completion in 1m 12s"),
        "{started}"
    );
    let (done, _) = session.command("wait work").unwrap();
    assert!(
        done.contains("Received 800 g timber board (carried)"),
        "{done}"
    );
    let (gear, _) = session.command("gear").unwrap();
    assert!(gear.contains("hafted flint woodworking knife"), "{gear}");
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(
        !inventory.contains("Carried equipment 1: hafted flint woodworking knife"),
        "{inventory}"
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

fn field_box_body_from_wilderness() -> Session {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 2000",
        "wait work",
        "craft 14 2",
        "wait work",
        "craft 27",
        "wait work",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    session
}

#[test]
fn local_storage_placement_requires_real_ground_contact() {
    use deep_hearth::logistics::player_body_is_grounded;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = field_box_body_from_wilderness();
    for command in ["w 20", "wait 10", "s 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let position = session.player_position().unwrap();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(player_body_is_grounded(&session.registries, &session.state));
    session.command("jump").unwrap();
    assert_eq!(session.player_position().unwrap(), position);
    assert!(!player_body_is_grounded(
        &session.registries,
        &session.state
    ));
    let before = snapshot(&session);
    let catalog = session.command("storage all").unwrap().0;
    assert!(
        catalog.contains("stand on fixed ground before building storage"),
        "{catalog}"
    );
    assert!(session.command("place-store 5").is_err());
    assert_eq!(snapshot(&session), before);

    session.command("wait 60").unwrap();
    assert!(player_body_is_grounded(&session.registries, &session.state));
    assert_eq!(session.player_position().unwrap(), position);
    assert!(
        session
            .command("storage")
            .unwrap()
            .0
            .contains("5. rough timber field box | 10000 g capacity | ready")
    );
    assert!(
        session
            .command("place-store 5")
            .unwrap()
            .0
            .contains("Placed rough timber field box")
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn rough_field_box_placement_and_local_quick_moves_are_production_backed() {
    let mut empty = Session::new(24318).unwrap();
    let before = snapshot(&empty);
    let (catalog, _) = empty.command("storage all").unwrap();
    assert!(catalog.contains("5. rough timber field box"));
    assert!(catalog.contains("Requires 1600 g rough timber field box body"));
    assert!(empty.command("place-store 5").is_err());
    assert!(empty.command("stash 1 1").is_err());
    assert!(empty.command("withdraw 1 1").is_err());
    assert_eq!(snapshot(&empty), before);

    let mut session = field_box_body_from_wilderness();
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("rough timber field box body | 1600 g"));
    let before = snapshot(&session);
    assert!(session.command("place-store 5").is_err());
    let (blocked, _) = session.command("storage all").unwrap();
    assert!(blocked.contains("intersects an opening or temple resident"));
    assert_eq!(snapshot(&session), before);

    for command in ["w 20", "wait 10", "s 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let (ready, _) = session.command("storage").unwrap();
    assert!(ready.contains("5. rough timber field box | 10000 g capacity | ready"));
    let before_placement = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let (placed, _) = session.command("place-store 5").unwrap();
    assert!(placed.contains("Placed rough timber field box"));
    assert!(placed.contains("1. rough timber field box | 0 g / 10000 g"));
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried matter: 400 g / 25000 g"));
    assert!(inventory.contains("Local storage 1: rough timber field box | 0 g / 10000 g"));
    let before_rejections = snapshot(&session);
    for invalid in [
        "place-store 0",
        "stash 0 1",
        "stash 1 0",
        "withdraw 2 1",
        "withdraw 1 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before_rejections);

    assert!(session.command("stash 1 1 400.001").is_err());
    assert_eq!(snapshot(&session), before_rejections);
    let (partial, _) = session.command("stash 1 WOOD CHIPS 125.375").unwrap();
    assert!(
        partial.contains("Stashed 125.375 g wood chips"),
        "{partial}"
    );
    let before_partial_rejection = snapshot(&session);
    assert!(session.command("withdraw 1 1 125.376").is_err());
    assert_eq!(snapshot(&session), before_partial_rejection);
    let (partial, _) = session.command("withdraw 1 wood chips 125.375").unwrap();
    assert!(
        partial.contains("Withdrew 125.375 g wood chips"),
        "{partial}"
    );
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        before_placement
    );

    let (stashed, _) = session.command("stash 1 1").unwrap();
    assert!(stashed.contains("Stashed 400 g wood chips in rough timber field box"));
    assert!(stashed.contains("Local storage 1: rough timber field box | 400 g / 10000 g"));
    assert!(stashed.contains("Carried matter: 0 g / 25000 g"));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        before_placement,
    );
    session.command("ground").unwrap();
    let before = snapshot(&session);
    for invalid in ["transfer 1 1 1", "transfer 1 3 1", "transfer 1 2 1 400.001"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let report = session
        .command("transfer 1 2 wood chips 125.375")
        .unwrap()
        .0;
    assert!(
        report.contains("Transferred 125.375 g wood chips from container 1 to 2"),
        "{report}"
    );
    assert!(report.contains("Carried matter: 0 g / 25000 g"));
    let report = session.command("transfer 1 2 1").unwrap().0;
    assert!(
        report.contains("Transferred 274.625 g wood chips"),
        "{report}"
    );
    let report = session.command("transfer 2 1 1").unwrap().0;
    assert!(report.contains("Transferred 400 g wood chips"), "{report}");
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        before_placement
    );
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(snapshot(&restored), saved);
    let (withdrawn, _) = session.command("withdraw 1 wood chips").unwrap();
    let (replayed, _) = restored.command("withdraw 1 1").unwrap();
    assert_eq!(withdrawn, replayed);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(withdrawn.contains("Withdrew 400 g wood chips from rough timber field box"));
    assert!(withdrawn.contains("Carried matter: 400 g / 25000 g"));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        before_placement,
    );
    session.command("n 20").unwrap();
    session.command("wait 10").unwrap();
    let (remote, _) = session.command("storage").unwrap();
    assert!(remote.contains("Local containers"));
    assert!(remote.contains("(none)"));
    let before_remote = snapshot(&session);
    assert!(session.command("stash 1 1").is_err());
    assert_eq!(snapshot(&session), before_remote);
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    assert!(
        session
            .command("storage")
            .unwrap()
            .0
            .contains("rough timber field box | 0 g / 10000 g")
    );
}

#[test]
fn food_selection_and_contextual_drinking_are_explained_and_authoritative() {
    let mut session = Session::new(24318).unwrap();
    session.command("e 20").unwrap();
    session.command("wait 10").unwrap();
    session.command("gather 1").unwrap();
    session.command("wait 1600").unwrap();
    let (selected, _) = session.command("select 1").unwrap();
    assert!(selected.contains("Active hand: berries"));
    let (meal, _) = session.command("use").unwrap();
    assert!(meal.contains("Eating started"));
    assert!(meal.contains("Hand: berries"));
    assert!(meal.contains("Selected food: use eats it"));
    assert!(meal.contains("Work: Eating"));
    session.command("wait 220").unwrap();
    session.command("s 20").unwrap();
    session.command("wait 10").unwrap();
    let (empty, _) = session.command("empty").unwrap();
    assert!(empty.contains("Active hand: empty"));
    let (drinking, _) = session.command("use").unwrap();
    assert!(drinking.contains("Drinking started"));
    assert!(drinking.contains("Work: Drinking"));
}

#[test]
fn text_warmth_warning_uses_authored_survival_threshold() {
    let mut session = Session::new_natural_in_habitat(
        13_079_275_461_686_118_933,
        Some(deep_hearth::world::HabitatKind::DampGrove),
    )
    .unwrap();
    let threshold = session
        .registries
        .survival()
        .physiology()
        .thermal_comfort()
        .warning_below_ppm();
    let initial = view::urgency(&session.registries, &session.state);
    assert!(!initial.unwrap().requires_provisions_or_warmth());
    let mut reached = false;
    for _ in 0..120 {
        let assessment = assess_survival(&session.registries, &session.state).unwrap();
        if assessment.thermal_comfort_state() != ThermalComfortState::Comfortable {
            let comfort = assessment.thermal_comfort_ppm();
            assert!(comfort < threshold);
            assert!(
                view::urgency(&session.registries, &session.state)
                    .unwrap()
                    .requires_provisions_or_warmth()
            );
            assert!(view::urgency(&session.registries, &session.state) != initial);
            assert!(
                view::status(&session.registries, &session.state)
                    .contains("Warnings: cold exposure")
            );
            reached = true;
            break;
        }
        session.command("wait 7200").unwrap();
    }
    assert!(
        reached,
        "the exposed opening must eventually reach the authored cold warning"
    );
}

#[test]
fn work_boundary_rejection_explains_the_required_player_action() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "s 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 2 300",
        "wait work",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    session.command("wait 1").unwrap();
    let before = snapshot(&session);
    assert!(
        session
            .command("craft 99")
            .unwrap_err()
            .contains("Run 'wait boundary', then retry")
    );
    assert_eq!(snapshot(&session), before);
    session.command("wait boundary").unwrap();
    assert!(
        session
            .command("craft 99")
            .unwrap()
            .0
            .contains("Started knap flint cutting head")
    );
}

#[test]
fn invalid_commands_and_readouts_do_not_change_the_world() {
    let mut session = Session::new(123).unwrap();
    let before = snapshot(&session);
    assert!(session.command("n -1").is_err());
    assert!(session.command("gather 99").is_err());
    assert!(session.command("slot 0").is_err());
    assert!(session.command("select 1").is_err());
    assert!(session.command("wait work").is_err());
    assert!(session.command("respawn").is_err());
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("Carried matter"));
    let (look, _) = session.command("look e").unwrap();
    assert!(
        look.contains("Pointed at")
            || look.contains("No targetable block")
            || look.contains("Pointing unavailable")
    );
    assert_eq!(snapshot(&session), before);
}

#[test]
fn save_envelope_roundtrips_through_current_trusted_loader() {
    let mut session = Session::new(8).unwrap();
    session.command("e 20").unwrap();
    let encoded =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded).unwrap();
    let reloaded = decoded.into_state(&session.registries).unwrap();
    assert_eq!(
        snapshot(&session),
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &reloaded)).unwrap()
    );
}

#[test]
fn quitting_does_not_advance_simulation() {
    let mut session = Session::new(8).unwrap();
    let before = snapshot(&session);
    let (notice, continue_playing) = session.command("quit").unwrap();
    assert!(!continue_playing);
    assert!(notice.contains("ended"));
    assert_eq!(before, snapshot(&session));
}
