//! Food and water progression through the live graphical menus.

use super::*;
use deep_hearth::content::{
    FORM_FOOD, FORM_WINTER_PROVISIONS, MATERIAL_BERRIES, MATERIAL_WILD_NUTS,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::persistence::SaveEnvelope;
use deep_hearth::survival::{FoodCategory, assess_survival};

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

fn select_storage(live: &mut Live, scene: &mut Scene, predicate: impl Fn(&str) -> bool) {
    live.close_menu();
    live.key(scene, KeyCode::KeyT);
    live.key(scene, KeyCode::KeyB);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| predicate(row))
        .unwrap_or_else(|| panic!("missing storage choice: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    assert!(live.menu_open(), "{}", live.notice);
}

fn work(live: &mut Live, scene: &mut Scene, key: KeyCode, name: &str) {
    choose(live, scene, key, name);
    assert!(
        scene.state.player_work().active().is_some(),
        "{name}: no active work"
    );
    for _ in 0..60_000 {
        if scene.state.player_work().active().is_none() {
            return;
        }
        step(scene, 0, 0);
    }
    panic!(
        "{name}: work did not finish: {:?}",
        scene.state.player_work().active()
    );
}

fn mass_at(scene: &Scene, id: deep_hearth::inventory::StockpileId, key: CommodityKey) -> Mass {
    scene
        .state
        .inventory()
        .get_stockpile(id)
        .unwrap()
        .get_mass(key)
}

#[test]
fn graphical_den_cooperation_uses_real_food_and_visible_terms() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::kobolds::{assess_den_provision_offer, available_den_passage};

    let mut scene = opening_scene("den-cooperation");
    let mut live = Live::default();
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    walk_cell(&mut scene, 1_000_000, 0);
    work(&mut live, &mut scene, KeyCode::KeyH, "berries | 500 g");
    walk_cell(&mut scene, 1_000_000, 0);
    let early_rows = crafting::rows(&scene, Menu::Provisions);
    let refusal = early_rows
        .iter()
        .position(|row| {
            row.label
                .starts_with("Offer renewable provisions | blocked:")
        })
        .unwrap();
    assert!(early_rows[refusal].label.chars().count() <= 88);
    assert!(early_rows[refusal + 1].label.starts_with("   "));
    assert!(early_rows[refusal + 1].label.ends_with("offer."));
    let until = |scene: &mut Scene, tick: u64| {
        while scene.state.control_tick().value() < tick * CONTROL_TICKS_PER_SIMULATION_TICK {
            step(scene, 0, 0);
        }
    };
    until(&mut scene, 580);
    let before = snapshot(&scene);
    let blocked = crafting::rows(&scene, Menu::Provisions)
        .into_iter()
        .find(|row| row.label.starts_with("Offer stand-down"))
        .expect("visible den offer");
    assert!(blocked.label.contains("blocked"));
    assert!(blocked.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), before);

    walk_cell(&mut scene, 0, 1_000_000);
    live.key(&mut scene, KeyCode::KeyE);
    live.key(&mut scene, KeyCode::Enter);
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyQ);
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.051, true)
        .unwrap();
    live.key(&mut scene, KeyCode::KeyE);
    live.key(&mut scene, KeyCode::Digit2);
    live.close_menu();
    walk_cell(&mut scene, 0, -1_000_000);
    walk_cell(&mut scene, -1_000_000, 0);
    let expected = assess_den_provision_offer(&scene.registries, &scene.state).unwrap();
    let before = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Provisions);
    let stale = rows
        .into_iter()
        .find(|row| {
            row.label.starts_with("Offer renewable provisions") && row.label.ends_with("ready")
        })
        .expect("ready renewable agreement");
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyL);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|label| label == &stale.label)
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(
        live.notice.contains("Agreement accepted"),
        "{}",
        live.notice
    );
    assert_eq!(
        available_den_passage(&scene.registries, &scene.state),
        Some(expected)
    );
    let accepted = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), accepted);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );

    until(&mut scene, 600);
    // Weather-dependent braking may leave the continuous body overlapping
    // the scout's neighboring edge. Center in the same observation cell
    // using ordinary low-amplitude movement; do not leave negotiation range.
    let request = crafting::rows(&scene, Menu::Provisions)
        .into_iter()
        .find(|row| row.label.starts_with("Request forage"))
        .unwrap();
    if request.label.contains("occupied, blocked, unsupported") {
        let blocked = snapshot(&scene);
        assert!(request.execute(&mut scene).is_err());
        assert_eq!(snapshot(&scene), blocked);
        let origin = scene.state.logistics().player().unwrap().position();
        let center = deep_hearth::spatial::WorldPoint::centered_on_voxel_floor(origin).unwrap();
        for _ in 0..80 {
            let foot = scene
                .state
                .logistics()
                .player()
                .unwrap()
                .body()
                .foot_position();
            let dx = center.x_nanometers() - foot.x_nanometers();
            let dz = center.z_nanometers() - foot.z_nanometers();
            if dx.abs() > 30_000_000 {
                step(&mut scene, 100_000 * dx.signum() as i32, 0);
            } else if dz.abs() > 30_000_000 {
                step(&mut scene, 0, 100_000 * dz.signum() as i32);
            } else {
                break;
            }
        }
        for _ in 0..10 {
            step(&mut scene, 0, 0);
        }
        assert_eq!(scene.state.logistics().player().unwrap().position(), origin);
        let foot = scene
            .state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position();
        assert!(foot.x_nanometers().abs_diff(center.x_nanometers()) <= 30_000_000);
        assert!(foot.z_nanometers().abs_diff(center.z_nanometers()) <= 30_000_000);
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyL,
        "Request forage | meal already paid",
    );
    assert!(live.notice.contains("Duty accepted"), "{}", live.notice);
    assert!(
        available_den_passage(&scene.registries, &scene.state)
            .unwrap()
            .forage()
            .is_some()
    );
    let before = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Provisions);
    let duplicate = rows
        .into_iter()
        .find(|row| row.label.starts_with("Request haul"))
        .unwrap();
    assert!(duplicate.label.contains("already paid"));
    assert!(duplicate.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), before);
    choose(&mut live, &mut scene, KeyCode::KeyL, "End agreement");
    assert!(available_den_passage(&scene.registries, &scene.state).is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_sleep_choices_and_receipt_share_unheated_cold_forecast() {
    use deep_hearth::core::time::TickSpan;
    use deep_hearth::survival::{
        assess_player_sleep_cold_warning, assess_player_unheated_comfort_runway,
    };
    use deep_hearth::world::HabitatKind;

    let mut scene = Scene::generate(&Options {
        play: true,
        seed: 1837596006,
        habitat: Some(HabitatKind::DampGrove),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let duration = TickSpan::new(1000);
    let before = snapshot(&scene);
    let horizon =
        assess_player_sleep_cold_warning(&scene.registries, &scene.state, duration).unwrap();
    assert!(horizon.value() > 1 && horizon.value() < duration.value());
    assert_eq!(
        assess_player_sleep_cold_warning(&scene.registries, &scene.state, TickSpan::new(1)),
        None
    );
    let rows = crafting::rows(&scene, Menu::Provisions);
    let one_hour = rows
        .iter()
        .find(|row| row.label.starts_with("Sleep 1h | ready"))
        .unwrap();
    let warning = one_hour.label.split(" | unheated cold").nth(1).unwrap();
    assert!(warning.starts_with(" in ~"), "{}", one_hour.label);
    assert_eq!(snapshot(&scene), before);
    let mut live = Live::default();
    choose(&mut live, &mut scene, KeyCode::KeyL, "Sleep 1h | ready");
    assert!(
        live.notice.contains(&format!("unheated cold{warning}")),
        "{}",
        live.notice
    );
    assert_eq!(
        assess_player_unheated_comfort_runway(&scene.registries, &scene.state)
            .unwrap()
            .current(),
        Some(horizon)
    );
    let clock = scene.state.control_tick();
    choose(&mut live, &mut scene, KeyCode::KeyL, "Wake from sleep");
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(scene.state.control_tick(), clock);
}

#[test]
fn graphical_daylight_watch_uses_the_exact_calendar_boundary() {
    use deep_hearth::core::time::{CONTROL_TICKS_PER_SIMULATION_TICK, DayPhase};
    use deep_hearth::persistence::LoadedSaveEnvelope;
    use deep_hearth::simulation::advance_neutral_control_span;
    use std::num::NonZeroU64;

    let mut scene = opening_scene("daylight-watch");
    let calendar = scene.registries.core().calendar();
    let duration = calendar
        .ticks_until_day_phase(scene.state.tick(), DayPhase::Afternoon)
        .unwrap();
    let target = scene
        .state
        .tick()
        .checked_add_executable_span(duration)
        .unwrap();
    let deadline = ControlTick::from_simulation_tick(target).unwrap();
    let initial = snapshot(&scene);
    let mut live = Live::default();
    let rows = crafting::rows(&scene, Menu::Provisions);
    let morning = rows
        .iter()
        .find(|row| row.label.starts_with("Watch until Morning"))
        .unwrap();
    assert!(morning.label.ends_with("already here"));
    assert!(morning.daylight_watch_phase().is_none());
    let afternoon = rows
        .iter()
        .find(|row| row.daylight_watch_phase() == Some(DayPhase::Afternoon))
        .unwrap();
    assert!(!afternoon.needs_boundary());
    assert!(afternoon.execute(&mut scene).is_err());
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyL,
        "Watch until Afternoon",
    );
    assert_eq!(live.local_watch.as_ref().unwrap().deadline, deadline);
    assert!(
        live.watch_label(&scene)
            .unwrap()
            .contains("Morning > Afternoon")
    );
    assert_eq!(snapshot(&scene), initial);
    live.key(&mut scene, KeyCode::KeyL);
    assert!(live.watch_label(&scene).is_none());
    live.close_menu();

    // Build a real campfire and retain its remaining fuel for the last part
    // of the morning. Unheated waiting would leave this player too cold.
    let (mut scene, mut live) =
        super::thermal_menu_tests::camp_with_small_fire("daylight-boundary");
    while scene.state.tick().value() + 400 < target.value() {
        let _ = advance_neutral_control_span(
            &scene.registries,
            &mut scene.state,
            NonZeroU64::new(CONTROL_TICKS_PER_SIMULATION_TICK).unwrap(),
        )
        .unwrap();
    }
    live.key(&mut scene, KeyCode::KeyK);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("Fuel H") && row.contains("timber log"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(&mut live, &mut scene, "990");
    assert!(live.notice.contains("Fueled"), "{}", live.notice);
    live.close_menu();
    // Reach the final slow tick through ordinary neutral simulation. Arming
    // the watch off-boundary must not settle, consume reserves or schedule work.
    while scene.state.tick().value() + 1 < target.value() {
        let _ = advance_neutral_control_span(
            &scene.registries,
            &mut scene.state,
            NonZeroU64::new(CONTROL_TICKS_PER_SIMULATION_TICK).unwrap(),
        )
        .unwrap();
    }
    step(&mut scene, 0, 0);
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyL);
    select_menu_row(&mut live, &mut scene, "Watch until Afternoon");
    assert!(!live.menu_open(), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    assert_eq!(live.local_watch.as_ref().unwrap().deadline, deadline);
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    live.advance(&mut scene, &mut camera, &keys, 0.25, false)
        .unwrap();
    assert_eq!(snapshot(&scene), before);
    live.advance(&mut scene, &mut camera, &keys, 0.25, true)
        .unwrap();
    assert_eq!(scene.state.control_tick(), deadline);
    assert_eq!(scene.state.tick(), target);
    assert!(
        live.notice.contains("Daylight target reached"),
        "{}",
        live.notice
    );
    assert!(live.watch_label(&scene).is_none());
    assert!(!live.accelerated_work());
    assert!(scene.state.player_work().active().is_none());
    while replay.control_tick() < deadline {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        snapshot(&scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
}

#[test]
fn graphical_sleep_choices_and_receipt_warn_before_thirst() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::simulation::advance_neutral_control_span;
    use deep_hearth::survival::{Vitality, assess_player_resting_provision_runway};
    use std::num::NonZeroU64;

    let mut scene = opening_scene("sleep-provision-runway");
    // Consume original reserves through ordinary neutral simulation, not a
    // modified survival record. No extra labor or intake.
    while scene.state.tick().value() < 18_000 {
        let _ = advance_neutral_control_span(
            &scene.registries,
            &mut scene.state,
            NonZeroU64::new(CONTROL_TICKS_PER_SIMULATION_TICK).unwrap(),
        )
        .unwrap();
    }
    let runway = assess_player_resting_provision_runway(&scene.registries, &scene.state).unwrap();
    let thirst = runway.thirsty_in().unwrap().value();
    assert!(thirst > 4_000 && thirst <= 8_000);
    assert_eq!(
        scene.state.survival().player().unwrap().vitality(),
        Vitality::MAXIMUM
    );
    let before = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Provisions);
    let long = rows
        .iter()
        .find(|row| row.label.starts_with("Sleep 8h | ready"))
        .unwrap();
    assert!(long.label.contains("thirst in "), "{}", long.label);
    assert!(rows.iter().any(|row| {
        row.label.starts_with("Sleep 4h | ready") && !row.label.contains("thirst in ")
    }));
    assert_eq!(snapshot(&scene), before);
    let mut live = Live::default();
    choose(&mut live, &mut scene, KeyCode::KeyL, "Sleep 8h | ready");
    assert!(live.notice.contains("thirst in "), "{}", live.notice);
    assert_eq!(
        assess_player_resting_provision_runway(&scene.registries, &scene.state).unwrap(),
        runway
    );
    let physiology = *scene.state.survival().player().unwrap();
    let clock = scene.state.control_tick();
    choose(&mut live, &mut scene, KeyCode::KeyL, "Wake from sleep");
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(*scene.state.survival().player().unwrap(), physiology);
    assert_eq!(scene.state.control_tick(), clock);
}

#[test]
fn graphical_sleep_platform_assembled_from_gathered_wood_improves_rest() {
    use deep_hearth::content::{
        EQUIPMENT_BEDDED_SLEEP_PLATFORM, FORM_BEDDING_TRAY, FORM_BOARD, FORM_LOG, MATERIAL_WOOD,
    };
    use deep_hearth::labor::{SleepSurface, local_sleep_platform, local_sleep_surface};
    let mut scene = opening_scene("sleep-platform");
    let mut live = Live::default();
    for _ in 0..2 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    walk_cell(&mut scene, 0, 1_000_000);
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let logs = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    for _ in 0..6 {
        if mass_at(&scene, pack, logs) < Mass::from_milligrams(1_000_000) {
            work(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
        }
        work(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
    }
    if mass_at(&scene, pack, logs) < Mass::from_milligrams(2_000_000) {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
    }
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let board_mass = mass_at(&scene, pack, boards);
    let log_mass = mass_at(&scene, pack, logs);
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "timber sleeping platform",
    );
    let bed = local_sleep_platform(&scene.state).expect("placed bed");
    assert_eq!(
        mass_at(&scene, pack, boards),
        board_mass
            .checked_sub(Mass::from_milligrams(4_800_000))
            .unwrap()
    );
    assert_eq!(
        mass_at(&scene, pack, logs),
        log_mass
            .checked_sub(Mass::from_milligrams(2_000_000))
            .unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    assert!(
        crafting::rows(&scene, Menu::Provisions)
            .iter()
            .any(|row| row.label == "Rest recovery: Platform 3x")
    );
    choose(&mut live, &mut scene, KeyCode::KeyL, "Sleep 1h | ready");
    let before = *scene.state.survival().player().unwrap();
    for _ in 0..72 {
        step(&mut scene, 0, 0);
    }
    let after = *scene.state.survival().player().unwrap();
    assert_eq!(after.wake_debt_ticks(), before.wake_debt_ticks() - 3);
    assert!(after.hydration() < before.hydration());
    choose(&mut live, &mut scene, KeyCode::KeyL, "Wake from sleep");
    assert_eq!(local_sleep_platform(&scene.state), Some(bed));
    if mass_at(&scene, pack, logs) < Mass::from_milligrams(2_000_000) {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
    }
    let tray = CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY);
    let log_mass = mass_at(&scene, pack, logs);
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "shape chip-filled bedding tray",
    );
    assert_eq!(
        mass_at(&scene, pack, logs),
        log_mass
            .checked_sub(Mass::from_milligrams(2_000_000))
            .unwrap()
    );
    assert_eq!(
        mass_at(&scene, pack, tray),
        Mass::from_milligrams(2_000_000)
    );
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        &format!("Upgrade E{} to chip-bedded sleeping platform", bed.value()),
    );
    assert_eq!(mass_at(&scene, pack, tray), Mass::ZERO);
    assert_eq!(local_sleep_platform(&scene.state), Some(bed));
    assert_eq!(
        local_sleep_surface(&scene.state),
        SleepSurface::BeddedPlatform
    );
    assert_eq!(
        scene
            .state
            .equipment()
            .get_equipment(bed)
            .unwrap()
            .definition(),
        EQUIPMENT_BEDDED_SLEEP_PLATFORM
    );
    assert!(
        crafting::rows(&scene, Menu::Provisions)
            .iter()
            .any(|row| row.label == "Rest recovery: Bedded platform 4x")
    );
    let reduction = (1_000_000 - scene.state.survival().player().unwrap().wetness_ppm()) / 40_000;
    assert!(
        crafting::rows(&scene, Menu::Provisions)
            .iter()
            .any(|row| row.label
                == format!("Sleep insulation: {reduction}% less cooling at current dampness"))
    );
    choose(&mut live, &mut scene, KeyCode::KeyL, "Sleep 1h | ready");
    let before = *scene.state.survival().player().unwrap();
    for _ in 0..72 {
        step(&mut scene, 0, 0);
    }
    let after = *scene.state.survival().player().unwrap();
    assert_eq!(after.wake_debt_ticks(), before.wake_debt_ticks() - 4);
    assert!(after.hydration() < before.hydration());
    choose(&mut live, &mut scene, KeyCode::KeyL, "Wake from sleep");
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_sleep_menu_starts_and_wakes_the_same_attention_hold() {
    let mut scene = opening_scene("sleep");
    let mut live = Live::default();
    for _ in 0..144 {
        step(&mut scene, 0, 0);
    }
    let before = *scene.state.survival().player().unwrap();
    choose(&mut live, &mut scene, KeyCode::KeyL, "Sleep 1h | ready");
    assert!(matches!(
        scene.state.player_work().active(),
        Some(deep_hearth::labor::PlayerWork::Sleeping { .. })
    ));
    for _ in 0..73 {
        step(&mut scene, 0, 0);
    }
    let after = *scene.state.survival().player().unwrap();
    assert!(after.wake_debt_ticks() < before.wake_debt_ticks());
    assert!(after.hydration() < before.hydration());
    let tick = scene.state.control_tick();
    live.key(&mut scene, KeyCode::KeyL);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|label| label == "Wake from sleep")
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(live.notice, "Woke from sleep");
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(scene.state.control_tick(), tick);
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

fn exact_provision(live: &mut Live, scene: &mut Scene, name: &str, keys: &[KeyCode]) {
    live.close_menu();
    live.key(scene, KeyCode::KeyL);
    live.key(scene, KeyCode::KeyB);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| row.contains(name))
        .unwrap_or_else(|| panic!("missing provision {name}: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::KeyX);
    for &key in keys {
        live.key(scene, key);
    }
    live.key(scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(scene.state.player_work().active().is_some());
}

fn set_meal_portion(live: &mut Live, scene: &mut Scene, name: &str, keys: &[KeyCode]) {
    live.key(scene, KeyCode::Home);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with('P') && row.contains(name))
        .unwrap_or_else(|| panic!("missing food {name}: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::KeyY);
    for &key in keys {
        live.key(scene, key);
    }
    live.key(scene, KeyCode::Enter);
    assert!(live.menu_open(), "{}", live.notice);
    assert!(live.notice.starts_with("Portion set"), "{}", live.notice);
}

#[test]
fn graphical_mixed_meal_composes_exact_portions_without_mutating_until_served() {
    use deep_hearth::persistence::LoadedSaveEnvelope;
    use deep_hearth::survival::{FoodStackPortion, validate_eat_stack_portions};

    let mut scene = opening_scene("mixed-meal");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    work(&mut live, &mut scene, KeyCode::KeyH, "berries");
    walk_cell(&mut scene, 1_000_000, 0);
    work(&mut live, &mut scene, KeyCode::KeyH, "wild nuts");
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyL);
    live.key(&mut scene, KeyCode::KeyB);
    let before = snapshot(&scene);
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    let berry = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    let nut = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD);
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inventory.carried().stockpile();
    let stacks = inventory.carried().stacks();
    let berries = stacks
        .iter()
        .find(|stack| stack.commodity() == berry)
        .unwrap();
    let nuts = stacks
        .iter()
        .find(|stack| stack.commodity() == nut)
        .unwrap();
    let berry_mass = Mass::from_milligrams(25_125);
    let nut_mass = Mass::from_milligrams(15_375);
    let mut expected = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let _ = validate_eat_stack_portions(
        &scene.registries,
        &expected,
        &[
            FoodStackPortion::new(berries, berry_mass),
            FoodStackPortion::new(nuts, nut_mass),
        ],
    )
    .unwrap()
    .commit(&mut expected)
    .unwrap();
    let berry_keys = [
        KeyCode::Digit2,
        KeyCode::Digit5,
        KeyCode::Period,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit5,
    ];
    let nut_keys = [
        KeyCode::Digit1,
        KeyCode::Digit5,
        KeyCode::Period,
        KeyCode::Digit3,
        KeyCode::Digit7,
        KeyCode::Digit5,
    ];
    set_meal_portion(&mut live, &mut scene, "berries", &berry_keys);
    live.key(&mut scene, KeyCode::Delete);
    assert!(menu_labels(&live, &scene)[0].starts_with("Mixed meal |"));
    assert_eq!(snapshot(&scene), before);
    set_meal_portion(
        &mut live,
        &mut scene,
        "berries",
        &[KeyCode::Digit5, KeyCode::Digit0],
    );
    set_meal_portion(&mut live, &mut scene, "berries", &berry_keys);
    set_meal_portion(&mut live, &mut scene, "wild nuts", &nut_keys);
    let labels = menu_labels(&live, &scene);
    assert!(labels[0].starts_with("Serve mixed meal: 2 portions"));
    assert!(labels[0].ends_with("ready"), "{labels:?}");
    if let Some(path) = std::env::var_os("DEEP_HEARTH_MEAL_SCREENSHOT") {
        let camera = crate::initial_camera(
            &scene,
            &Options {
                play: true,
                pitch_degrees: 0.0,
                ..Options::default()
            },
        );
        let daylight = crate::daylight::Daylight::for_scene(&scene, scene.day_fraction());
        let hud = crate::hud::Hud::project(&scene, &camera, &live, false);
        let input = crate::renderer::FrameInput {
            scene: &scene,
            camera: &camera,
            daylight: &daylight,
            time_seconds: 0.0,
            frame_index: 0,
            hud: Some(&hud),
            viewmodel: Some(crate::viewmodel::ViewModelInput::new(&scene, &live, false)),
        };
        crate::capture::render_to_file(
            &scene,
            &input,
            (1600, 900),
            std::path::Path::new(&path),
            0,
            true,
        )
        .unwrap();
    }
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Home);
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("mixed meal"), "{}", live.notice);
    assert_eq!(
        snapshot(&scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &expected)).unwrap()
    );
    assert_eq!(
        mass_at(&scene, pack, berry),
        berries.mass().checked_sub(berry_mass).unwrap()
    );
    assert_eq!(
        mass_at(&scene, pack, nut),
        nuts.mass().checked_sub(nut_mass).unwrap()
    );
    finish_work(&mut scene);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_natural_dry_staples_use_normal_gather_craft_and_meal_rows() {
    use deep_hearth::content::{BLOCK_STATE_STONE, FORM_CHIP, MATERIAL_GRAIN, MATERIAL_LEGUMES};
    use deep_hearth::player::validate_admit_player;
    use deep_hearth::world::{ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk};
    use deep_hearth::{AppState, build_registries};
    for (seed, site, material, raw_name, recipe, preserved_name, retained, waste) in [
        (
            20,
            deep_hearth::spatial::VoxelCoord::new(-4, 2, 311),
            MATERIAL_GRAIN,
            "grain",
            "clean and sort grain for winter (small portion)",
            "sorted winter grain",
            90_000,
            10_000,
        ),
        (
            16,
            deep_hearth::spatial::VoxelCoord::new(104, -8, 120),
            MATERIAL_LEGUMES,
            "dry edible legumes",
            "sort dry legumes for winter (small portion)",
            "sorted winter legumes",
            85_000,
            15_000,
        ),
    ] {
        // Controlled admission on the real sites reached by the text-play
        // expedition. The seed supplies the crop; no inventory is injected.
        let registries = build_registries();
        let mut state = AppState::new();
        validate_generate_natural_chunk(
            &registries,
            &state,
            WorldGenerationSeed::new(seed),
            ChunkCoord::containing(site),
            BLOCK_STATE_STONE,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let pack = validate_admit_player(&registries, &state, site)
            .unwrap()
            .commit(&mut state)
            .unwrap()
            .carried_stockpile();
        let path = std::env::temp_dir().join(format!(
            "deep-hearth-dry-staple-{seed}-{}.sav",
            std::process::id()
        ));
        std::fs::write(
            &path,
            serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap(),
        )
        .unwrap();
        let scene = Scene::generate(&Options {
            play: true,
            load: Some(path.clone()),
            radius: 1,
            ..Options::default()
        });
        std::fs::remove_file(path).unwrap();
        let mut scene = scene.unwrap();
        let mut live = Live::default();
        let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
        work(&mut live, &mut scene, KeyCode::KeyH, raw_name);
        let raw = CommodityKey::new(material, FORM_FOOD);
        let prepared = CommodityKey::new(material, FORM_WINTER_PROVISIONS);
        assert_eq!(mass_at(&scene, pack, raw), Mass::from_milligrams(100_000));
        work(&mut live, &mut scene, KeyCode::KeyF, recipe);
        assert_eq!(
            mass_at(&scene, pack, prepared),
            Mass::from_milligrams(retained)
        );
        assert_eq!(
            mass_at(&scene, pack, CommodityKey::new(material, FORM_CHIP)),
            Mass::from_milligrams(waste)
        );
        let before = snapshot(&scene);
        live.key(&mut scene, KeyCode::KeyL);
        assert!(
            menu_labels(&live, &scene)
                .iter()
                .any(|row| row.contains(preserved_name) && row.contains("fresh"))
        );
        assert_eq!(snapshot(&scene), before);
        live.close_menu();
        work(&mut live, &mut scene, KeyCode::KeyL, preserved_name);
        assert!(mass_at(&scene, pack, prepared) < Mass::from_milligrams(retained));
        assert_eq!(
            calculate_matter_accounting(&scene.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state)
            .unwrap();
    }
}

#[test]
fn graphical_provisions_gathers_preserves_stores_eats_and_drinks() {
    let mut scene = opening_scene("provisions");
    let mut live = Live::default();
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    walk_cell(&mut scene, 1_000_000, 0);
    work(&mut live, &mut scene, KeyCode::KeyH, "berries");
    walk_cell(&mut scene, 1_000_000, 0);
    for _ in 0..2 {
        work(&mut live, &mut scene, KeyCode::KeyH, "wild nuts");
    }
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "sort wild nuts for winter",
    );
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..2 {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        work(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
    }
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "assemble rough timber field box body",
    );
    walk_cell(&mut scene, -1_000_000, 0);
    // The spring and the built food store share a real accessible voxel.
    select_storage(&mut live, &mut scene, |row| {
        row.starts_with("Place rough timber field box") && row.ends_with("ready")
    });
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inventory.carried().stockpile();
    let cache = inventory.local_containers()[0].stockpile();
    let berry = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    let nut = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS);
    assert_eq!(mass_at(&scene, pack, nut), Mass::from_milligrams(450_000));
    select_storage(&mut live, &mut scene, |row| {
        row.starts_with("Store") && row.contains("sorted shell-on wild nuts")
    });
    assert_eq!(mass_at(&scene, pack, nut), Mass::ZERO);
    assert_eq!(mass_at(&scene, cache, nut), Mass::from_milligrams(450_000));
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyB);
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyL);
    assert_eq!(live.menu(), Some(Menu::Provisions));
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with("Diet:") && row.contains("Protein")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with('P') && row.contains("berries") && row.contains("fresh")),
        "{labels:?}"
    );
    let tag = format!("#{}:", cache.value());
    assert!(
        labels.iter().any(|row| row.starts_with(&tag)
            && row.contains("sorted shell-on wild nuts")
            && row.contains("eat")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with("Local water") && row.contains("drink")),
        "{labels:?}"
    );
    assert_eq!(snapshot(&scene), before);
    let rows = crafting::rows(&scene, Menu::Provisions);
    let food = rows
        .iter()
        .find(|row| row.label.starts_with('P') && row.label.contains("berries"))
        .unwrap();
    let water = rows
        .iter()
        .find(|row| row.label.starts_with("Local water"))
        .unwrap();
    assert_eq!(
        food.execute_exact_quantity(&mut scene, 9_999).unwrap_err(),
        "Meal 9.999 g below minimum 10 g"
    );
    assert_eq!(
        water
            .execute_exact_quantity(&mut scene, 249_999)
            .unwrap_err(),
        "Drink 249.999 mL below minimum 250 mL"
    );
    assert_eq!(
        water
            .execute_exact_quantity(&mut scene, 750_001)
            .unwrap_err(),
        "Drink 750.001 mL exceeds limit 750 mL"
    );
    assert_eq!(snapshot(&scene), before);
    live.close_menu();
    let berries_before = mass_at(&scene, pack, berry);
    let fruit_before = assess_survival(&scene.registries, &scene.state)
        .unwrap()
        .nutrition()
        .get(FoodCategory::Fruit);
    let stale_food = crafting::rows(&scene, Menu::Provisions)
        .into_iter()
        .find(|row| row.label.starts_with('P') && row.label.contains("berries"))
        .unwrap();
    work(&mut live, &mut scene, KeyCode::KeyL, "berries");
    assert!(mass_at(&scene, pack, berry) < berries_before);
    assert!(
        assess_survival(&scene.registries, &scene.state)
            .unwrap()
            .nutrition()
            .get(FoodCategory::Fruit)
            > fruit_before
    );
    let after = snapshot(&scene);
    assert!(stale_food.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), after);
    let nuts_before = mass_at(&scene, cache, nut);
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyL,
        "sorted shell-on wild nuts",
    );
    assert!(mass_at(&scene, cache, nut) < nuts_before);
    assert_eq!(mass_at(&scene, pack, nut), Mass::ZERO);
    let source =
        deep_hearth::survival::available_local_drink_sources(&scene.registries, &scene.state)
            .next()
            .unwrap();
    let water_before = source.available_volume();
    let stale_drink = crafting::rows(&scene, Menu::Provisions)
        .into_iter()
        .find(|row| row.label.starts_with("Local water"))
        .unwrap();
    work(&mut live, &mut scene, KeyCode::KeyL, "Local water");
    let water_after = scene
        .state
        .fluid()
        .get_store(source.store())
        .unwrap()
        .stored_volume();
    assert!(water_after < water_before);
    let after = snapshot(&scene);
    assert!(stale_drink.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), after);
    let nuts_before = mass_at(&scene, cache, nut);
    exact_provision(
        &mut live,
        &mut scene,
        "sorted shell-on wild nuts",
        &[
            KeyCode::Digit2,
            KeyCode::Digit5,
            KeyCode::Period,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit5,
        ],
    );
    assert_eq!(live.notice, "Eating 25.125 g");
    finish_work(&mut scene);
    assert_eq!(
        mass_at(&scene, cache, nut),
        nuts_before
            .checked_sub(Mass::from_milligrams(25_125))
            .unwrap()
    );
    let before = scene
        .state
        .fluid()
        .get_store(source.store())
        .unwrap()
        .stored_volume();
    exact_provision(
        &mut live,
        &mut scene,
        "Local water",
        &[
            KeyCode::Digit2,
            KeyCode::Digit5,
            KeyCode::Digit0,
            KeyCode::Period,
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit5,
        ],
    );
    assert_eq!(live.notice, "Drinking 250.125 mL");
    finish_work(&mut scene);
    assert_eq!(
        scene
            .state
            .fluid()
            .get_store(source.store())
            .unwrap()
            .stored_volume(),
        before
            .checked_sub(deep_hearth::core::quantity::Volume::from_microliters(
                250_125
            ))
            .unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}
