//! Ordinary graphical industrial progression through acquired physical materials.

use super::*;
use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

fn work(live: &mut Live, scene: &mut Scene, key: KeyCode, name: &str) {
    choose(live, scene, key, name);
    finish_work(scene);
}

fn focus(live: &mut Live, scene: &mut Scene, key: KeyCode, predicate: impl Fn(&str) -> bool) {
    live.close_menu();
    live.key(scene, key);
    live.key(scene, KeyCode::KeyB);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| predicate(row))
        .unwrap_or_else(|| panic!("missing industrial choice: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
}

fn select(live: &mut Live, scene: &mut Scene, key: KeyCode, predicate: impl Fn(&str) -> bool) {
    focus(live, scene, key, predicate);
    live.key(scene, KeyCode::Enter);
}

fn finish_batch(scene: &mut Scene) -> String {
    assert_eq!(
        deep_hearth::production::project_player_local_production_jobs(&scene.state).len(),
        1
    );
    assert!(
        scene.state.player_work().active().is_none(),
        "powered ore must run unattended"
    );
    for _ in 0..12_000 {
        let outcome = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut scene.state,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
        if deep_hearth::production::project_player_local_production_jobs(&scene.state).is_empty() {
            return crate::feedback::completion(scene, &outcome).expect("local completion notice");
        }
    }
    panic!("powered batch did not finish");
}

fn take(live: &mut Live, scene: &mut Scene, name: &str) {
    select(live, scene, KeyCode::KeyE, |row| {
        row.starts_with("Nearby:") && row.contains(name)
    });
    assert!(live.notice.starts_with("Took"), "{}", live.notice);
    live.close_menu();
}

fn exact_work(live: &mut Live, scene: &mut Scene, key: KeyCode, name: &str, amount: &str) {
    focus(live, scene, key, |row| row.contains(name));
    enter_exact_grams(live, scene, amount);
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(scene);
}

#[test]
fn graphical_power_inspects_a_material_built_shaft() {
    let mut scene = opening_scene("shaft-inspection");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    exact_work(&mut live, &mut scene, KeyCode::KeyH, "stone", "3000");
    exact_work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "shape stone flywheel",
        "3",
    );
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    exact_work(&mut live, &mut scene, KeyCode::KeyH, "timber log", "3000");
    exact_work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "shape timber boards",
        "3",
    );
    exact_work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "cut handles from dressed boards",
        "3",
    );
    for _ in 0..2 {
        walk_cell(&mut scene, -1_000_000, 0);
    }
    walk_cell(&mut scene, 0, -1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyG, "stone hand crank");
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row == "Build stone flywheel accumulator | ready"
    });
    let source = scene
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    live.close_menu();
    for _ in 0..2 {
        walk_cell(&mut scene, 0, 1_000_000);
    }
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row == "Build stone flywheel accumulator | ready"
    });
    let destination = scene
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_ne!(source, destination);
    live.close_menu();
    for _ in 0..2 {
        walk_cell(&mut scene, 0, -1_000_000);
    }
    select(&mut live, &mut scene, KeyCode::KeyN, |row| {
        row.starts_with("Build roller E+0 Y+0 S+1") && row.contains("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    focus(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with(&format!("Fill H{} ", source.value()))
    });
    enter_exact_grams(&mut live, &mut scene, "400");
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    check_graphical_shaft_isolation(&mut live, &mut scene, destination);

    live.key(&mut scene, KeyCode::KeyP);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("shaft");
    live.key(&mut scene, KeyCode::Enter);
    let before = snapshot(&scene);
    let rows = live.craft_rows(&scene, Menu::Power);
    let route = format!("Shaft H{} > H{}", source.value(), destination.value());
    assert!(
        rows.iter()
            .any(|row| row.label == format!("{route} | 1 cells | 180J > 144J / tick"))
    );
    assert!(
        rows.iter()
            .any(|row| row.label == format!("{route} | 36J lost / 3.6s | conditional"))
    );
    for row in rows.iter().filter(|row| row.label.starts_with(&route)) {
        assert!(row.execute(&mut scene).is_err());
    }
    assert_eq!(snapshot(&scene), before);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_SHAFT_SCREENSHOT") {
        capture_shaft_menu(&scene, &live, std::path::Path::new(&path));
    }
    live.close_menu();
    for _ in 0..72 {
        step(&mut scene, 0, 0);
    }
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        Energy::from_nanojoules(144_000_000_000)
    );
    for _ in 0..2 {
        walk_cell(&mut scene, 0, 1_000_000);
    }
    let status = deep_hearth::energy::player_passive_charge_status(
        &scene.registries,
        &scene.state,
        destination,
    )
    .unwrap();
    assert!(status.can_watch());
    let target = status.stored.checked_add(status.net_gain).unwrap();
    let label = format!("Watch H{} passive charge", destination.value());
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyP);
    let rows = menu_labels(&live, &scene);
    let index = rows
        .iter()
        .position(|row| row.starts_with(&label))
        .expect("local receiving watch");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let amount = crate::crafting::power_joules(target);
    enter_exact_grams(&mut live, &mut scene, amount.strip_suffix("J").unwrap());
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.watch_label(&scene).unwrap().contains(&amount));
    assert_eq!(snapshot(&scene), before);
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    for _ in 0..100 {
        live.advance(&mut scene, &mut camera, &keys, 0.25, true)
            .unwrap();
        if live.watch_label(&scene).is_none() {
            break;
        }
    }
    assert!(live.watch_label(&scene).is_none());
    assert!(
        live.notice.contains("Passive charge target reached"),
        "{}",
        live.notice
    );
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        target
    );
    while replay.control_tick() < scene.state.control_tick() {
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

fn check_graphical_shaft_isolation(
    live: &mut Live,
    scene: &mut Scene,
    destination: deep_hearth::energy::EnergyStoreId,
) {
    let shaft = scene
        .state
        .structures()
        .elements()
        .find(|member| member.has_shaft_coupling())
        .unwrap()
        .id();
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let energy = scene.state.energy().clone();
    let clock = scene.state.control_tick();
    let operate = |live: &mut Live, scene: &mut Scene, verb: &str| {
        live.close_menu();
        live.key(scene, KeyCode::KeyN);
        let label = format!("{verb} shaft #{} coupling", shaft.value());
        let rows = menu_labels(live, scene);
        let index = rows
            .iter()
            .position(|row| row.starts_with(&label) && row.ends_with("ready"))
            .unwrap_or_else(|| panic!("missing {label}: {rows:?}"));
        for _ in 0..index {
            live.key(scene, KeyCode::ArrowDown);
        }
        live.key(scene, KeyCode::Enter);
        assert!(live.menu_open(), "{}", live.notice);
    };
    operate(live, scene, "Disengage");
    assert!(
        scene
            .state
            .structures()
            .get_element(shaft)
            .unwrap()
            .shaft_coupling_disengaged()
    );
    assert_eq!(scene.state.control_tick(), clock);
    assert_eq!(scene.state.energy(), &energy);
    assert!(
        deep_hearth::energy::player_local_line_transmissions(&scene.registries, &scene.state)
            .is_empty()
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_SHAFT_ISOLATION_SCREENSHOT") {
        let _ = scene.refresh_live().unwrap();
        capture_shaft_menu(scene, live, std::path::Path::new(&path));
    }
    live.close_menu();
    for _ in 0..72 {
        step(scene, 0, 0);
    }
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    operate(live, scene, "Engage");
    assert!(
        !scene
            .state
            .structures()
            .get_element(shaft)
            .unwrap()
            .shaft_coupling_disengaged()
    );
    assert!(
        !deep_hearth::energy::player_local_line_transmissions(&scene.registries, &scene.state)
            .is_empty()
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    live.close_menu();
}

fn capture_shaft_menu(scene: &Scene, live: &Live, path: &std::path::Path) {
    let camera = crate::initial_camera(
        scene,
        &Options {
            play: true,
            pitch_degrees: 0.0,
            ..Options::default()
        },
    );
    let daylight = crate::daylight::Daylight::for_scene(scene, scene.day_fraction());
    let hud = crate::hud::Hud::project(scene, &camera, live, false);
    let input = crate::renderer::FrameInput {
        scene,
        camera: &camera,
        daylight: &daylight,
        time_seconds: 0.0,
        frame_index: 0,
        hud: Some(&hud),
        viewmodel: Some(crate::viewmodel::ViewModelInput::new(scene, live, false)),
    };
    crate::capture::render_to_file(scene, &input, (1600, 900), path, 0, true).unwrap();
}

#[test]
fn graphical_industry_uses_gathered_crank_flywheel_and_ore() {
    let mut scene = opening_scene("industry");
    let mut live = Live::default();
    let initial = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyP);
    assert_eq!(live.menu(), Some(Menu::Power));
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("Build stone flywheel accumulator") && row.contains("need"))
    );
    live.key(&mut scene, KeyCode::KeyO);
    assert_eq!(live.menu(), Some(Menu::PoweredOre));
    assert!(menu_labels(&live, &scene).is_empty());
    assert_eq!(snapshot(&scene), initial);
    live.close_menu();

    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    for _ in 0..7 {
        work(&mut live, &mut scene, KeyCode::KeyH, "stone");
    }
    for _ in 0..3 {
        work(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    }
    for _ in 0..2 {
        work(&mut live, &mut scene, KeyCode::KeyF, "shape stone flywheel");
    }
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "knap stone crusher jaw face",
    );
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "shape stone crusher structural block",
    );

    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..8 {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        work(&mut live, &mut scene, KeyCode::KeyF, "shape wood handle");
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "stone geological sampling hammer",
    );
    take(&mut live, &mut scene, "stone geological sampling hammer");
    choose(&mut live, &mut scene, KeyCode::KeyG, "knapped stone pick");
    take(&mut live, &mut scene, "knapped stone pick");
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);

    select(&mut live, &mut scene, KeyCode::KeyM, |row| {
        row.starts_with("Survey copper 2 ") && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    select(&mut live, &mut scene, KeyCode::KeyM, |row| {
        row.starts_with("Mine copper 200g") && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);

    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(&mut live, &mut scene, KeyCode::KeyG, "stone hand crank");
    choose(&mut live, &mut scene, KeyCode::KeyG, "stone toggle crusher");
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "stone rocking separator",
    );
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row == "Build stone flywheel accumulator | ready"
    });
    assert_eq!(live.menu(), Some(Menu::Power));
    assert!(
        live.notice.starts_with("Built power store"),
        "{}",
        live.notice
    );
    let store = scene
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let before = snapshot(&scene);
    let blocked = crafting::rows(&scene, Menu::PoweredOre);
    assert!(
        blocked
            .iter()
            .any(|row| row.label.starts_with("Charge targets:"))
    );
    let target = blocked
        .iter()
        .find(|row| {
            row.label
                .starts_with(&format!("Charge H{} 0J > 200J", store.value()))
                && row.label.contains("200g | crush ore")
        })
        .expect("exact charge target for mined ore");
    assert!(target.exact_quantity().is_none());
    assert!(target.execute(&mut scene).is_err());
    assert!(!blocked.iter().any(|row| row.label.contains(">P ")));
    assert!(
        crafting::rows(&scene, Menu::Power)
            .iter()
            .any(|row| row.label.contains("0J/500J"))
    );
    assert_eq!(snapshot(&scene), before);

    // Use the displayed target via the real numeric-entry control, rather
    // than injecting a charged store or treating the blocked row as a job.
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyP);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| {
            row.starts_with(&format!("Fill H{}", store.value())) && row.contains("stone hand crank")
        })
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit2,
        KeyCode::Digit0,
        KeyCode::Digit0,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.contains("Generating 200J"), "{}", live.notice);
    finish_work(&mut scene);
    let charged_rows = crafting::rows(&scene, Menu::PoweredOre);
    assert!(
        charged_rows
            .iter()
            .any(|row| row.label.contains(">P 200g 200J") && row.label.contains("crush ore"))
    );
    assert!(
        !charged_rows
            .iter()
            .any(|row| row.label.starts_with("Charge H"))
    );
    // Continue the original full-capacity and split-route coverage from the
    // exact same uncharged worksite.
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();

    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with("Fill H") && row.contains("stone hand crank")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    assert_eq!(
        scene.state.energy().get_store(store).unwrap().stored(),
        Energy::from_nanojoules(500_000_000_000)
    );

    let charged = snapshot(&scene);
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    let destination = format!(">C{} ", ground.value());
    select(&mut live, &mut scene, KeyCode::KeyO, |row| {
        row.contains("crush ore") && row.contains(&destination)
    });
    assert!(!live.menu_open(), "{}", live.notice);
    let job = deep_hearth::production::project_player_local_production_jobs(&scene.state)[0].job;
    assert!(has_scheduled_work(&scene));
    walk_cell(&mut scene, 0, -1_000_000);
    assert!(deep_hearth::production::project_player_local_production_jobs(&scene.state).is_empty());
    let remote = snapshot(&scene);
    for (menu, prefix) in [
        (Menu::Assembly, "Sight: stone toggle crusher | 1 S"),
        (Menu::Power, "Sight: stone flywheel accumulator | 1 S"),
    ] {
        let rows = crafting::rows(&scene, menu);
        let sight = rows
            .iter()
            .find(|row| row.label.starts_with(prefix))
            .unwrap_or_else(|| panic!("Missing {prefix}"));
        assert!(sight.exact_quantity().is_none());
        assert!(sight.execute(&mut scene).is_err());
    }
    assert_eq!(snapshot(&scene), remote);
    assert!(
        !crafting::rows(&scene, Menu::Storage)
            .iter()
            .any(|row| row.label.starts_with("Sight: open ground stockpile")),
        "empty ground is not a visible landmark"
    );
    assert!(
        !has_scheduled_work(&scene),
        "remote work must not enable accelerated local time"
    );
    let mut completed_remote = false;
    for _ in 0..12_000 {
        let outcome = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut scene.state,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
        if outcome.simulation().is_some_and(|slow| {
            slow.production_completions()
                .iter()
                .any(|receipt| receipt.job() == job)
        }) {
            assert!(
                crate::feedback::completion(&scene, &outcome).is_none(),
                "remote output must not generate a player notification"
            );
            completed_remote = true;
            break;
        }
    }
    assert!(completed_remote);
    let remote = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Storage);
    let sight = rows
        .iter()
        .find(|row| row.label.starts_with("Sight: open ground stockpile | 1 S"))
        .expect("ground stockpile with completed output is visible");
    assert!(sight.exact_quantity().is_none());
    assert!(sight.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), remote);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&charged)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();

    let stale = crafting::rows(&scene, Menu::PoweredOre)
        .into_iter()
        .find(|row| row.label.contains("crush ore"))
        .expect("charged crusher choice");
    select(&mut live, &mut scene, KeyCode::KeyO, |row| {
        row.contains("crush ore") && row.contains(">P ")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("unattended"), "{}", live.notice);
    assert!(
        crafting::rows(&scene, Menu::PoweredOre)
            .iter()
            .any(|row| row.label.starts_with("Job ") && row.label.contains("crush ore"))
    );
    let in_flight = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), in_flight);
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&in_flight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let notice = finish_batch(&mut scene);
    assert_eq!(notice, "Finished crush ore");
    let completed = snapshot(&scene);
    scene.state = restored;
    assert_eq!(finish_batch(&mut scene), notice);
    assert_eq!(snapshot(&scene), completed);

    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with("Fill H") && row.contains("stone hand crank")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyO);
    live.key(&mut scene, KeyCode::KeyB);
    let route = format!(">P WC{} ", ground.value());
    let rows = crafting::rows(&scene, Menu::PoweredOre);
    let index = rows
        .iter()
        .position(|row| {
            row.label.contains("separate native copper")
                && row.label.contains(&route)
                && row.label.ends_with("ready")
        })
        .expect("split separation route");
    let stale = rows.into_iter().nth(index).unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit2,
        KeyCode::Digit0,
        KeyCode::Digit1,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.contains("batch limit"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit1,
        KeyCode::Digit0,
        KeyCode::Digit0,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.contains("100g; unattended"), "{}", live.notice);
    assert!(!live.menu_open(), "{}", live.notice);
    let pending = project_player_inventory(&scene.registries, &scene.state).unwrap();
    assert_eq!(
        pending.carried().reserved_inbound(),
        Mass::from_milligrams(9_000)
    );
    assert_eq!(
        pending
            .local_containers()
            .iter()
            .find(|pile| pile.stockpile() == ground)
            .unwrap()
            .reserved_inbound(),
        Mass::from_milligrams(91_000)
    );
    let in_flight = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(100_000))
            .is_err()
    );
    assert_eq!(snapshot(&scene), in_flight);
    assert!(finish_batch(&mut scene).contains("Finished separate native copper"));
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(91_000)
    );
    let landed = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&in_flight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    assert!(finish_batch(&mut scene).contains("Finished separate native copper"));
    assert_eq!(snapshot(&scene), landed);
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with("Fill H") && row.contains("stone hand crank")
    });
    finish_work(&mut scene);
    select(&mut live, &mut scene, KeyCode::KeyO, |row| {
        row.contains("separate native copper") && row.contains(">P 100g ")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(finish_batch(&mut scene).contains("Finished separate native copper"));
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let native = inventory
        .carried()
        .stacks()
        .iter()
        .filter(|stack| {
            scene
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some("native copper")
        })
        .map(|stack| stack.mass().milligrams())
        .sum::<u64>();
    assert_eq!(Mass::from_milligrams(native), Mass::from_milligrams(18_000));
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_powered_fabrication_reinvests_gathered_materials_and_routes_residue() {
    use deep_hearth::content::{FORM_BOARD, FORM_CHIP, FORM_HANDLE, MATERIAL_WOOD};
    use deep_hearth::material::CommodityKey;
    let mut scene = opening_scene("powered-craft");
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyU);
    assert_eq!(live.menu(), Some(Menu::PoweredCraft));
    assert!(menu_labels(&live, &scene).is_empty());
    live.close_menu();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    for _ in 0..6 {
        work(&mut live, &mut scene, KeyCode::KeyH, "stone");
    }
    for _ in 0..3 {
        work(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    }
    for _ in 0..3 {
        work(&mut live, &mut scene, KeyCode::KeyF, "shape stone flywheel");
    }
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..10 {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        work(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
    }
    for _ in 0..4 {
        work(
            &mut live,
            &mut scene,
            KeyCode::KeyF,
            "cut handles from dressed boards",
        );
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "stone geological sampling hammer",
    );
    take(&mut live, &mut scene, "stone geological sampling hammer");
    choose(&mut live, &mut scene, KeyCode::KeyG, "knapped stone pick");
    take(&mut live, &mut scene, "knapped stone pick");
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    select(&mut live, &mut scene, KeyCode::KeyM, |row| {
        row.starts_with("Survey copper 2 ") && row.ends_with("ready")
    });
    finish_work(&mut scene);
    for _ in 0..2 {
        select(&mut live, &mut scene, KeyCode::KeyM, |row| {
            row.starts_with("Mine copper 200g") && row.ends_with("ready")
        });
        finish_work(&mut scene);
    }
    for _ in 0..4 {
        select(&mut live, &mut scene, KeyCode::KeyM, |row| {
            row.contains("break ore by hand") && row.ends_with("ready")
        });
        finish_work(&mut scene);
    }
    for _ in 0..2 {
        select(&mut live, &mut scene, KeyCode::KeyM, |row| {
            row.contains("sort copper by hand")
                && row.contains("13g + 187g residue")
                && row.ends_with("ready")
        });
        finish_work(&mut scene);
    }
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "cold-work native copper reinforcement",
    );
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(&mut live, &mut scene, KeyCode::KeyG, "stone hand crank");
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "flywheel-driven timber lathe",
    );
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row == "Build stone flywheel accumulator | ready"
    });
    let empty = snapshot(&scene);
    let recovery = crafting::rows(&scene, Menu::Power)
        .into_iter()
        .find(|row| {
            row.label.starts_with("Recover H")
                && row.label.contains("> pack")
                && row.label.ends_with("ready")
        })
        .expect("empty accumulator recovery");
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyP);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("Fill H") && row.contains("stone hand crank"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit1,
        KeyCode::Digit0,
        KeyCode::Digit0,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.starts_with("Generating"), "{}", live.notice);
    assert!(!live.menu_open());
    finish_work(&mut scene);
    assert!(
        scene
            .state
            .available_local_energy_stores()
            .next()
            .unwrap()
            .stored()
            >= Energy::from_nanojoules(100_000_000_000)
    );
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&empty)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let rows = crafting::rows(&scene, Menu::PoweredCraft);
    assert!(rows.iter().any(
        |row| row.label.contains("power-turn handles from dressed boards")
            && !row.label.ends_with("ready")
    ));
    assert_eq!(snapshot(&scene), empty);
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with("Fill H") && row.contains("stone hand crank")
    });
    finish_work(&mut scene);
    let charged = snapshot(&scene);
    assert!(recovery.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), charged);
    assert!(crafting::rows(&scene, Menu::Power).iter().any(
        |row| row.label.starts_with("Recover H")
            && row.label.contains("stored;")
            && !row.label.ends_with("ready")
    ));
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let board = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let handle = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    let chip = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let before_boards = scene
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(board)
        .milligrams();
    let before_handles = scene
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(handle)
        .milligrams();
    let route = format!(">P WC{} 500g", ground.value());
    let before = snapshot(&scene);
    let stale = crafting::rows(&scene, Menu::PoweredCraft)
        .into_iter()
        .find(|row| {
            row.label.contains("power-turn handles from dressed boards")
                && row.label.contains(&route)
                && row.label.ends_with("ready")
        })
        .expect("ready split fabrication route");
    assert_eq!(snapshot(&scene), before);
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyU);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| {
            row.contains("power-turn handles from dressed boards")
                && row.contains(&route)
                && row.ends_with("ready")
        })
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::Digit9);
    live.key(&mut scene, KeyCode::Digit9);
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::Digit1);
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.notice.contains("unattended"), "{}", live.notice);
    let inflight = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), inflight);
    assert!(
        crafting::rows(&scene, Menu::PoweredCraft)
            .iter()
            .any(|row| row.label.starts_with("Job ") && row.label.contains("power-turn handles"))
    );
    assert!(finish_batch(&mut scene).contains("Finished power-turn handles"));
    let complete = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&inflight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_batch(&mut scene);
    assert_eq!(snapshot(&scene), complete);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(board)
            .milligrams(),
        before_boards - 500_000
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(handle)
            .milligrams(),
        before_handles + 400_000
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(chip)
            .milligrams(),
        100_000
    );
    // Queue the same real fabrication route from stationary ground. Restore
    // the independent single-batch branch's starting checkpoint first.
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let inventory =
        deep_hearth::logistics::project_player_inventory(&scene.registries, &scene.state).unwrap();
    let boards = inventory
        .carried()
        .stacks()
        .iter()
        .find(|s| s.commodity() == board)
        .unwrap();
    assert!(boards.mass() >= Mass::from_milligrams(1_000_000));
    deep_hearth::logistics::validate_drop_stack_to_ground(
        &scene.registries,
        &scene.state,
        ground,
        boards,
        Mass::from_milligrams(1_000_000),
    )
    .unwrap()
    .commit(&mut scene.state)
    .unwrap();
    focus(&mut live, &mut scene, KeyCode::KeyU, |row| {
        row.starts_with("Queue: C")
            && row.contains(&format!(">C{} 500g", ground.value()))
            && row.contains("power-turn handles")
    });
    let before_queue = snapshot(&scene);
    enter_exact_grams(&mut live, &mut scene, "3");
    assert!(live.notice.contains("selected feed"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before_queue);
    live.key(&mut scene, KeyCode::Backspace);
    live.key(&mut scene, KeyCode::Digit2);
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("Queued 2 x 500g"), "{}", live.notice);
    let pending = snapshot(&scene);
    finish_batch(&mut scene);
    let complete = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_batch(&mut scene);
    assert_eq!(snapshot(&scene), complete);
    assert!(
        scene
            .state
            .production()
            .powered_craft_order(None)
            .unwrap()
            .is_finished()
    );
    let local = scene.state.inventory().get_stockpile(ground).unwrap();
    assert_eq!(local.get_mass(board), Mass::ZERO);
    assert_eq!(local.get_mass(handle), Mass::from_milligrams(800_000));
    assert_eq!(local.get_mass(chip), Mass::from_milligrams(200_000));
    live.key(&mut scene, KeyCode::KeyU);
    assert!(menu_labels(&live, &scene)[0].contains("2/2 x 500g"));
    if let Some(path) = std::env::var_os("DEEP_HEARTH_CRAFT_COMPLETE_SCREENSHOT") {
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
    select(&mut live, &mut scene, KeyCode::KeyU, |row| {
        row == "Clear machine order (keeps admitted batch)"
    });
    assert!(scene.state.production().powered_craft_order(None).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );

    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&empty)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let store = scene
        .state
        .available_local_energy_stores()
        .next()
        .expect("accumulator");
    let id = store.id();
    let mass = store.embodied_mass();
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with(&format!("Recover H{}", id.value()))
            && row.contains(&format!("> #{} ", ground.value()))
            && row.ends_with("ready")
    });
    assert!(
        live.notice.starts_with("Recovered power store"),
        "{}",
        live.notice
    );
    assert!(scene.state.energy().get_store(id).is_none());
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        mass
    );
    let pack_before = scene
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .stored_mass();
    select(&mut live, &mut scene, KeyCode::KeyP, |row| {
        row.starts_with("Build stone flywheel accumulator")
            && row.contains(&format!("from #{}", ground.value()))
            && row.ends_with("ready")
    });
    assert!(
        scene
            .state
            .available_local_energy_stores()
            .any(|store| store.embodied_mass() == mass)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .stored_mass(),
        pack_before
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}
