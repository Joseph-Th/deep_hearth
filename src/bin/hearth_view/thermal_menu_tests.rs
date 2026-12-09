//! Live thermal menu proof using gathered clay, stone and timber, not seeded finished goods.

use super::*;
use deep_hearth::content::{FORM_FIRED_CROCK, FORM_GREENWARE_CROCK, MATERIAL_CLAY};
use deep_hearth::core::quantity::{Mass, Temperature};
use deep_hearth::logistics::player_open_ground_stockpile;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;

fn select(live: &mut Live, scene: &mut Scene, menu: KeyCode, predicate: impl Fn(&str) -> bool) {
    live.close_menu();
    live.key(scene, menu);
    live.key(scene, KeyCode::KeyB);
    let rows = menu_labels(live, scene);
    let index = rows
        .iter()
        .position(|row| predicate(row))
        .unwrap_or_else(|| panic!("missing choice: {rows:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
}

fn gather(live: &mut Live, scene: &mut Scene, name: &str, batches: usize) {
    for _ in 0..batches {
        choose(live, scene, KeyCode::KeyH, name);
        finish_work(scene);
    }
}

fn craft(live: &mut Live, scene: &mut Scene, name: &str) {
    choose(live, scene, KeyCode::KeyF, name);
    finish_work(scene);
}

fn finish_thermal(scene: &mut Scene) {
    assert!(scene.state.production().jobs().next().is_some());
    for _ in 0..12_000 {
        if scene.state.production().jobs().next().is_none() {
            return;
        }
        step(scene, 0, 0);
    }
    panic!("thermal job did not finish");
}

#[test]
fn graphical_thermal_sink_exposes_the_existing_upgrade_route() {
    use deep_hearth::persistence::SaveEnvelope;

    let mut scene = opening_scene("thermal-upgrade");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    gather(&mut live, &mut scene, "stone", 4);
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Build stone foundry heat sink") && row.ends_with("ready")
    });
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let rows = crafting::rows(&scene, Menu::Thermal);
    let row = rows
        .iter()
        .find(|row| {
            row.label.starts_with("Upgrade H")
                && row.label.contains("copper-banded stone foundry heat sink")
        })
        .expect("thermal sink upgrade row");
    assert!(
        row.label.contains("need 80g copper reinforcement"),
        "{}",
        row.label
    );
    assert_eq!(
        row.execute(&mut scene).unwrap_err(),
        "Selected entry is blocked"
    );
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
}

#[test]
fn graphical_fuel_quantity_entry_fills_only_the_selected_mass() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::persistence::SaveEnvelope;

    let mut scene = opening_scene("fuel-quantity");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    gather(&mut live, &mut scene, "stone", 1);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    gather(&mut live, &mut scene, "timber log", 3);
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Build stone-ring campfire") && row.ends_with("ready")
    });
    let total = calculate_matter_accounting(&scene.state).unwrap().total();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let choose_fuel = |live: &mut Live, scene: &mut Scene| {
        live.close_menu();
        live.key(scene, KeyCode::KeyK);
        let rows = crafting::rows(scene, Menu::Thermal);
        let index = rows
            .iter()
            .position(|row| row.label.starts_with("Fuel H") && row.label.contains("timber log"))
            .unwrap();
        for _ in 0..index {
            live.key(scene, KeyCode::ArrowDown);
        }
        rows.into_iter().nth(index).unwrap()
    };
    let stale = choose_fuel(&mut live, &mut scene);
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit7,
        KeyCode::Digit5,
        KeyCode::Digit0,
        KeyCode::Period,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit5,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(
        live.notice.contains("750.125g: 9.0015MJ"),
        "{}",
        live.notice
    );
    assert_eq!(live.menu(), Some(Menu::Thermal));
    let after = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(snapshot(&scene), after);
    choose_fuel(&mut live, &mut scene);
    live.key(&mut scene, KeyCode::Enter);
    let partial = choose_fuel(&mut live, &mut scene);
    assert!(
        partial.label.contains("X 249.875g (full charge blocked)"),
        "{}",
        partial.label
    );
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.notice.contains("exceeds"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit2,
        KeyCode::Digit4,
        KeyCode::Digit9,
        KeyCode::Period,
        KeyCode::Digit8,
        KeyCode::Digit7,
        KeyCode::Digit5,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.contains("249.875g"), "{}", live.notice);
    assert_eq!(
        scene
            .state
            .available_local_energy_stores()
            .next()
            .unwrap()
            .stored(),
        Energy::from_nanojoules(24_000_000_000_000_000)
    );
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        Mass::from_milligrams(1_000_000)
    );
    assert!(
        choose_fuel(&mut live, &mut scene)
            .exact_quantity()
            .is_none()
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_thermal_menu_exposes_blocked_chemical_charges() {
    let mut scene = opening_scene("smelting");
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    let before = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Thermal);
    assert!(
        rows.iter()
            .any(|row| row.label.contains("Smelt lead: 47.852g"))
    );
    assert!(
        rows.iter()
            .any(|row| row.label.contains("106237.8J electrical"))
    );
    assert!(
        rows.iter()
            .any(|row| row.label.contains("Smelt tin: 75.354g"))
    );
    assert!(
        rows.iter()
            .any(|row| row.label.contains("235885.5J electrical"))
    );
    let blocked = rows
        .iter()
        .find(|row| row.label.contains("Smelt iron: 53.229g"))
        .unwrap();
    assert!(blocked.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), before);
    assert!(rows.iter().any(|row| {
        row.label
            .contains("176148J electrical, hot-solid ground + sealed exhaust receiver")
    }));
}

#[test]
fn graphical_thermal_menu_fires_ground_ware_cools_and_creates_a_jar() {
    let mut scene = opening_scene("thermal");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    gather(&mut live, &mut scene, "stone", 6);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    gather(&mut live, &mut scene, "timber log", 3);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    gather(&mut live, &mut scene, "clay-rich earth", 3);
    craft(&mut live, &mut scene, "shape dry-clay greenware crock");
    craft(
        &mut live,
        &mut scene,
        "pack clay-rich earth into binder stock",
    );
    craft(
        &mut live,
        &mut scene,
        "pack clay-rich earth into binder stock",
    );
    craft(&mut live, &mut scene, "shape timber boards");
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "stone pit kiln with clay lining",
    );
    for name in [
        "Build fueled stone pit-kiln hearth",
        "Build stone ceramic cooling bed",
    ] {
        select(&mut live, &mut scene, KeyCode::KeyK, |row| {
            row.starts_with(name) && row.ends_with("ready")
        });
        assert_eq!(live.menu(), Some(Menu::Thermal), "{}", live.notice);
        assert!(
            live.notice.starts_with("Built heat store"),
            "{}",
            live.notice
        );
    }
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = player_open_ground_stockpile(&scene.state).unwrap();
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyK);
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.starts_with("Fire ")
                && row.contains("0.000")
                && !row.ends_with("ready"))
    );
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Fuel H") && row.contains("timber log") && row.contains("12.000MJ")
    });
    assert!(live.notice.starts_with("Fueled"), "{}", live.notice);
    let rows = menu_labels(&live, &scene);
    let ground_tag = format!("GROUND#{}", ground.value());
    let ready_ground = rows
        .iter()
        .position(|row| {
            row.starts_with("Fire ") && row.contains(&ground_tag) && row.ends_with("ready")
        })
        .unwrap();
    let ready_pack = rows
        .iter()
        .position(|row| {
            row.starts_with("Fire ") && row.contains("> PACK") && row.ends_with("ready")
        })
        .unwrap();
    assert!(ready_ground < ready_pack);
    let stale = crafting::rows(&scene, Menu::Thermal)
        .into_iter()
        .nth(ready_ground)
        .unwrap();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    for _ in 0..ready_ground {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    enter_exact_grams(&mut live, &mut scene, "999999");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    enter_exact_grams(&mut live, &mut scene, "800.125");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("800.125g"), "{}", live.notice);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .reserved_inbound(),
        Mass::from_milligrams(800_125)
    );
    let inflight = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(snapshot(&scene), inflight);
    finish_thermal(&mut scene);
    let complete = snapshot(&scene);
    scene.state = serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&inflight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_thermal(&mut scene);
    assert_eq!(snapshot(&scene), complete);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK)),
        Mass::from_milligrams(800_125)
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    scene.state = serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Fire ") && row.contains(&ground_tag) && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .reserved_inbound(),
        Mass::from_milligrams(1_600_000)
    );
    assert!(stale.execute(&mut scene).is_err());
    assert!(
        crafting::rows(&scene, Menu::Thermal)
            .iter()
            .any(|row| row.label.starts_with("Job ") && row.label.contains("remaining"))
    );
    finish_thermal(&mut scene);
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(green),
        Mass::ZERO
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(fired),
        Mass::ZERO
    );
    let hot = scene.state.inventory().lot_ids(ground).next().unwrap();
    assert_eq!(
        scene.state.inventory().get_lot(hot).unwrap().temperature(),
        Temperature::from_millikelvin(1_100_000)
    );
    let stale_hot = crafting::rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with("Take ") && row.label.contains("fired ceramic"))
        .unwrap();
    assert!(
        stale_hot
            .label
            .contains("too hot: 826.850 C / max 80.000 C")
    );
    assert!(stale_hot.execute(&mut scene).is_err());
    assert!(
        stale_hot
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Cool #") && row.contains(&ground_tag) && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_thermal(&mut scene);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(fired),
        Mass::from_milligrams(1_600_000)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(fired),
        Mass::ZERO
    );
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Create 1 L ceramic jar from #") && row.ends_with("ready")
    });
    assert!(
        live.notice.starts_with("Created water jar"),
        "{}",
        live.notice
    );
    let jar = scene
        .state
        .available_local_fluid_stores()
        .find(|s| s.is_water_jar())
        .unwrap()
        .id();
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Enable rain collection #") && row.ends_with("ready")
    });
    assert!(scene.state.fluid().collects_rain(jar));
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Stop rain collection #") && row.ends_with("ready")
    });
    assert!(!scene.state.fluid().collects_rain(jar));
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(fired),
        Mass::ZERO
    );
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Recover jar #") && row.contains("body to #") && row.ends_with("ready")
    });
    assert!(
        live.notice.starts_with("Recovered body of water jar"),
        "{}",
        live.notice
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(fired),
        Mass::from_milligrams(1_600_000)
    );
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Create 1 L ceramic jar from #") && row.ends_with("ready")
    });
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Take jar #") && row.ends_with("ready")
    });
    let jar = scene
        .state
        .logistics()
        .carried_water_jar()
        .expect("took finished jar");
    live.close_menu();
    walk_cell(&mut scene, 0, -1_000_000);
    let source = scene
        .state
        .available_local_fluid_stores()
        .find(|store| !store.is_water_jar())
        .expect("local spring")
        .id();
    let pour = format!("Pour #{} > #{}", source.value(), jar.value());
    let stale_pour = crafting::rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with(&pour) && row.label.ends_with("ready"))
        .unwrap();
    live.key(&mut scene, KeyCode::KeyT);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with(&pour) && row.ends_with("ready"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit2,
        KeyCode::Digit5,
        KeyCode::Digit0,
        KeyCode::Period,
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit5,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert_eq!(live.notice, "Poured 250.125 mL");
    assert!(stale_pour.execute_exact_quantity(&mut scene, 1).is_err());
    assert_eq!(
        scene.state.fluid().get_store(jar).unwrap().stored_volume(),
        deep_hearth::core::quantity::Volume::from_microliters(250_125)
    );
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with(&pour) && row.ends_with("ready")
    });
    assert_eq!(
        scene.state.fluid().get_store(jar).unwrap().stored_volume(),
        deep_hearth::fluid::WATER_JAR_CAPACITY
    );
    live.close_menu();
    walk_cell(&mut scene, 0, 1_000_000);
    assert_eq!(scene.state.logistics().carried_water_jar(), Some(jar));
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}
