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

pub(super) fn camp_with_small_fire(label: &str) -> (Scene, Live) {
    camp_with_fire_and_timber(label, 1)
}

fn camp_with_fire_and_timber(label: &str, timber_batches: usize) -> (Scene, Live) {
    let mut scene = opening_scene(label);
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    gather(&mut live, &mut scene, "stone | 1000 g", 1);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    gather(&mut live, &mut scene, "timber log | 1000 g", timber_batches);
    // Camp away from the den, on the same traversable opening terrain.
    walk_cell(&mut scene, 0, -1_000_000);
    for _ in 0..4 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Build stone-ring campfire") && row.ends_with("ready")
    });
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyK);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with("Fuel H") && row.contains("timber log"))
        .expect("carried fuel row");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(&mut live, &mut scene, "10");
    assert!(live.notice.contains("10g"), "{}", live.notice);
    live.close_menu();
    (scene, live)
}

#[test]
fn graphical_remote_fire_sight_is_read_only_and_returns_to_local_fueling() {
    use deep_hearth::persistence::SaveEnvelope;
    let (mut scene, _) = camp_with_small_fire("fire-sight");
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    walk_cell(&mut scene, -1_000_000, 0);
    let before = snapshot(&scene);
    for menu in [Menu::Thermal, Menu::Provisions] {
        let rows = crafting::rows(&scene, menu);
        let row = rows
            .iter()
            .find(|r| {
                r.label
                    .starts_with("Sight: stone-ring campfire | 1 E | lit")
            })
            .expect("visible campfire");
        assert!(row.execute(&mut scene).is_err());
        assert!(row.exact_quantity().is_none());
        assert!(!rows.iter().any(|r| r.label.starts_with("Fuel H")));
    }
    assert_eq!(snapshot(&scene), before);
    walk_cell(&mut scene, 1_000_000, 0);
    let rows = crafting::rows(&scene, Menu::Thermal);
    assert!(rows.iter().any(|row| row.label.starts_with("Fuel H")));
    assert!(
        !rows
            .iter()
            .any(|row| row.label.starts_with("Sight: stone-ring campfire"))
    );
}

#[test]
fn graphical_daylight_watch_stops_when_its_campfire_expires() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::persistence::SaveEnvelope;

    let (mut scene, mut live) = camp_with_small_fire("daylight-fire-loss");
    live.key(&mut scene, KeyCode::KeyL);
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    select_menu_row(&mut live, &mut scene, "Watch until Afternoon");
    assert!(!live.menu_open(), "{}", live.notice);
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
    let fire = project_player_nearby_warmth_sources(&scene.registries, &scene.state)[0];
    let expires = scene.state.tick().value()
        + passive_dissipation_ticks_until_empty(
            &scene.registries,
            fire.definition(),
            fire.stored(),
        )
        .unwrap()
        .unwrap()
        .value();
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
        live.notice.contains("Nearby fire stopped providing warmth"),
        "{}",
        live.notice
    );
    assert_eq!(scene.state.tick().value(), expires);
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(fire.store())
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    assert_eq!(
        scene
            .registries
            .core()
            .calendar()
            .day_phase_at(scene.state.tick()),
        DayPhase::Morning
    );
    assert!(scene.state.player_work().active().is_none());
}

#[test]
fn graphical_sleep_warns_and_acceleration_stops_at_actual_fire_loss() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::labor::PlayerWork;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let (mut scene, mut live) = camp_with_small_fire("sleep-finite-fire");
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyL,
        "Sleep 1h | ready | fire may go out",
    );
    assert!(live.notice.contains("fire may go out"), "{}", live.notice);
    let source = project_player_nearby_warmth_sources(&scene.registries, &scene.state)[0];
    let horizon = passive_dissipation_ticks_until_empty(
        &scene.registries,
        source.definition(),
        source.stored(),
    )
    .unwrap()
    .unwrap();
    let deadline = scene.state.tick().value() + horizon.value();
    let snapshot = |state: &deep_hearth::AppState| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, state)).unwrap()
    };
    let checkpoint = snapshot(&scene.state);
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    assert!(work_speed_blocker(&scene).is_none());
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap();
    assert!(live.accelerated_work(), "{}", live.notice);
    for _ in 0..100 {
        if !live.accelerated_work() {
            break;
        }
        live.advance(&mut scene, &mut camera, &keys, 0.25, true)
            .unwrap();
    }
    assert!(!live.accelerated_work());
    assert!(
        live.notice.contains("Nearby fire stopped providing warmth"),
        "{}",
        live.notice
    );
    assert_eq!(scene.state.tick().value(), deadline);
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(source.store())
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    assert!(matches!(
        scene.state.player_work().active(),
        Some(PlayerWork::Sleeping { .. })
    ));
    while replay.control_tick() < scene.state.control_tick() {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    let actual = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let expected = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap();
    assert_eq!(actual, expected);
    choose(&mut live, &mut scene, KeyCode::KeyL, "Wake from sleep");
    assert!(scene.state.player_work().active().is_none());
}

#[test]
fn graphical_hand_work_warns_and_acceleration_stops_at_actual_fire_loss() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let (mut scene, mut live) = camp_with_fire_and_timber("craft-finite-fire", 2);
    let before_preview =
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    live.key(&mut scene, KeyCode::KeyF);
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("shape wood handle") && row.contains("Fire may expire"))
    );
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before_preview
    );
    live.close_menu();
    choose(&mut live, &mut scene, KeyCode::KeyF, "shape wood handle");
    let work = crate::feedback::work(&scene).unwrap();
    let source = project_player_nearby_warmth_sources(&scene.registries, &scene.state)[0];
    let horizon = passive_dissipation_ticks_until_empty(
        &scene.registries,
        source.definition(),
        source.stored(),
    )
    .unwrap()
    .unwrap();
    let expiry = ControlTick::from_simulation_tick(
        scene
            .state
            .tick()
            .checked_add_executable_span(horizon)
            .unwrap(),
    )
    .unwrap();
    assert!(expiry < work.deadline.unwrap());
    let warning = crate::feedback::work_heat_warning(&scene, &work).unwrap();
    assert!(warning.starts_with("Fire may go out in "), "{warning}");
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let checkpoint =
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    if let Some(path) = std::env::var_os("DEEP_HEARTH_WORK_HEAT_SCREENSHOT") {
        scene.refresh_live().unwrap();
        super::geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    let keys = HashSet::from([KeyCode::KeyV]);
    assert!(work_speed_blocker(&scene).is_none());
    for _ in 0..100 {
        live.advance(&mut scene, &mut camera, &keys, 0.25, true)
            .unwrap();
        if !live.accelerated_work() {
            break;
        }
    }
    assert!(!live.accelerated_work());
    assert!(
        live.notice.contains("Nearby fire stopped providing warmth"),
        "{}",
        live.notice
    );
    assert!(!live.notice.contains("wake"));
    assert_eq!(scene.state.control_tick(), expiry);
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(source.store())
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    assert!(scene.state.player_work().active().is_some());
    let work = crate::feedback::work(&scene).unwrap();
    assert!(crate::feedback::work_heat_warning(&scene, &work).is_none());
    // Holding V across the interruption cannot automatically resume acceleration.
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap();
    assert!(!live.accelerated_work());
    assert_eq!(scene.state.control_tick().value(), expiry.value() + 1);
    while replay.control_tick() < scene.state.control_tick() {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.0, true)
        .unwrap();
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap();
    assert!(live.accelerated_work());
}

#[test]
fn graphical_spring_watch_uses_local_finite_recharge_without_a_jar() {
    use deep_hearth::content::BLOCK_STATE_STONE;
    use deep_hearth::fluid::player_water_collection_status;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::player::validate_admit_player;
    use deep_hearth::spatial::VoxelCoord;
    use deep_hearth::world::{ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk};
    use deep_hearth::{AppState, build_registries};

    // Same natural basin discovered in the dry-scrub expedition.
    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(-138, -5, 170);
    validate_generate_natural_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(24318),
        ChunkCoord::containing(position),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let basin = state
        .available_local_fluid_stores()
        .find(|record| {
            player_water_collection_status(&registries, &state, record.id())
                .is_some_and(|status| status.natural_basin)
        })
        .unwrap()
        .id();
    let _ = deep_hearth::survival::validate_drink(
        &registries,
        &state,
        basin,
        Volume::from_microliters(750_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick_with_direct_input(
            &registries,
            &mut state,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    let path = std::env::temp_dir().join(format!(
        "deep-hearth-spring-watch-{}.sav",
        std::process::id()
    ));
    std::fs::write(
        &path,
        serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap(),
    )
    .unwrap();
    let loaded = Scene::generate(&Options {
        play: true,
        load: Some(path.clone()),
        radius: 1,
        ..Options::default()
    });
    std::fs::remove_file(&path).unwrap();
    let mut scene = loaded.unwrap();
    let mut live = Live::default();
    exhaust_and_inspect_basin(&mut scene, &mut live, basin, position);
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let status = player_water_collection_status(&scene.registries, &scene.state, basin).unwrap();
    assert!(status.natural_basin && status.stored.is_zero());
    let rows = crafting::rows(&scene, Menu::Storage);
    assert!(
        rows.iter()
            .any(|row| row.label.contains("no guaranteed inflow"))
    );
    assert!(!rows.iter().any(|row| row.label.starts_with("Watch jar #")));
    let watch = format!("Watch spring #{}", basin.value());
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyT);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with(&watch) && row.ends_with("ready"))
        .expect("dry basin watch is admitted without advancing to a boundary");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(
        live.watch_label(&scene)
            .unwrap()
            .starts_with("Hold V: Spring #")
    );
    assert!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap() == before,
        "arming a watch must not advance the world"
    );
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
    let start = scene.state.control_tick();
    live.advance(&mut scene, &mut camera, &keys, 0.25, true)
        .unwrap();
    assert!(scene.state.control_tick() > start);
    assert!(live.accelerated_work(), "{}", live.notice);
    assert!(live.watch_label(&scene).is_some());
    live.key(&mut scene, KeyCode::KeyT);
    assert!(live.watch_label(&scene).is_none());
    while replay.control_tick() < scene.state.control_tick() {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
}

fn exhaust_and_inspect_basin(
    scene: &mut Scene,
    live: &mut Live,
    basin: deep_hearth::fluid::FluidStoreId,
    position: deep_hearth::spatial::VoxelCoord,
) {
    use deep_hearth::persistence::SaveEnvelope;
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let remaining = scene
        .state
        .fluid()
        .get_store(basin)
        .unwrap()
        .stored_volume();
    let microliters = remaining.microliters();
    let portion = format!("{}.{:03}", microliters / 1000, microliters % 1000);
    live.key(scene, KeyCode::KeyL);
    let label = format!("Local water #{}", basin.value());
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with(&label))
        .unwrap();
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(live, scene, &portion);
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(scene);
    let before = snapshot(scene);
    let local = crafting::rows(scene, Menu::Provisions);
    assert!(
        local
            .iter()
            .any(|row| row.label.starts_with("Dry spring basin here | 0mL"))
    );
    assert!(!local.iter().any(|row| row.label.starts_with(&label)));
    let dry = local
        .into_iter()
        .find(|row| row.label.starts_with("Dry spring basin here"))
        .unwrap();
    assert!(dry.exact_quantity().is_none());
    assert!(dry.execute(scene).is_err());
    assert_eq!(snapshot(scene), before);

    // Level ground east of the natural basin is traversable with ordinary movement.
    walk_cell(scene, 1_000_000, 0);
    assert_ne!(
        scene.state.logistics().player().unwrap().position(),
        position
    );
    let remote_before = snapshot(scene);
    let remote = crafting::rows(scene, Menu::Provisions);
    let dry = remote
        .into_iter()
        .find(|row| row.label.starts_with("Sight: dry basin | 1 W"))
        .unwrap();
    assert!(dry.label.contains("no water; approach, inspect T"));
    assert!(dry.exact_quantity().is_none());
    assert!(dry.execute(scene).is_err());
    let storage = crafting::rows(scene, Menu::Storage);
    let watch = format!("Watch spring #{}", basin.value());
    assert!(!storage.iter().any(|row| row.label.starts_with(&watch)));
    assert_eq!(snapshot(scene), remote_before);
    walk_cell(scene, -1_000_000, 0);
    assert_eq!(
        scene.state.logistics().player().unwrap().position(),
        position
    );
}

#[test]
fn graphical_energy_watch_stops_at_empty_and_enables_recovery() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::passive_dissipation_ticks_until_empty;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let (mut scene, mut live) = camp_with_small_fire("energy-watch");
    let fire = scene.state.available_local_energy_stores().next().unwrap();
    let id = fire.id();
    let deadline = scene.state.tick().value()
        + passive_dissipation_ticks_until_empty(
            &scene.registries,
            fire.definition(),
            fire.stored(),
        )
        .unwrap()
        .unwrap()
        .value();
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let watch = format!("Watch H{} empty", id.value());
    let recover = format!("Recover H{}", id.value());
    let rows = crafting::rows(&scene, Menu::Thermal);
    let row = rows.iter().find(|r| r.label.starts_with(&watch)).unwrap();
    assert!(row.label.contains("without ingress | ready"));
    assert!(
        row.execute(&mut scene).is_err(),
        "only live control may arm a watch"
    );
    assert!(
        rows.iter()
            .filter(|r| r.label.starts_with(&recover))
            .all(|r| !r.label.ends_with("ready"))
    );
    select(&mut live, &mut scene, KeyCode::KeyK, |r| {
        r.starts_with(&watch)
    });
    assert!(!live.menu_open());
    assert!(live.watch_label(&scene).unwrap().contains("J remaining"));
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
    // Opening a menu cancels the non-persistent watch without advancing time.
    live.key(&mut scene, KeyCode::KeyK);
    assert!(live.watch_label(&scene).is_none());
    select(&mut live, &mut scene, KeyCode::KeyK, |r| {
        r.starts_with(&watch)
    });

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
    assert!(
        live.notice.contains("Energy store empty"),
        "{}",
        live.notice
    );
    assert!(!live.accelerated_work());
    assert_eq!(scene.state.tick().value(), deadline);
    assert_eq!(
        scene.state.energy().get_store(id).unwrap().stored(),
        Energy::ZERO
    );

    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    while replay.control_tick() < scene.state.control_tick() {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    select(&mut live, &mut scene, KeyCode::KeyK, |r| {
        r.starts_with(&recover) && r.contains("> pack") && r.ends_with("ready")
    });
    assert!(scene.state.energy().get_store(id).is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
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
fn graphical_sensible_heating_discovery_is_read_only_without_local_infrastructure() {
    let mut scene = opening_scene("sensible-heat-discovery");
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    let before = snapshot(&scene);
    let rows = crafting::rows(&scene, Menu::Thermal);
    let guidance = rows
        .iter()
        .find(|row| row.label.starts_with("Sensible heating:"))
        .expect("missing sensible heating guidance");
    assert!(
        guidance
            .label
            .contains("needs compatible local gear and energy")
    );
    assert!(guidance.exact_quantity().is_none());
    assert!(guidance.execute(&mut scene).is_err());
    assert!(!rows.iter().any(|row| row.label.starts_with("Heat P")));
    assert_eq!(snapshot(&scene), before);
}

fn enter_heat_number(live: &mut Live, scene: &mut Scene, value: &str) {
    for byte in value.bytes() {
        let key = match byte {
            b'0' => KeyCode::Digit0,
            b'1' => KeyCode::Digit1,
            b'2' => KeyCode::Digit2,
            b'3' => KeyCode::Digit3,
            b'4' => KeyCode::Digit4,
            b'5' => KeyCode::Digit5,
            b'6' => KeyCode::Digit6,
            b'7' => KeyCode::Digit7,
            b'8' => KeyCode::Digit8,
            b'9' => KeyCode::Digit9,
            b'.' => KeyCode::Period,
            _ => panic!("invalid heat test input"),
        };
        live.key(scene, key);
    }
    live.key(scene, KeyCode::Enter);
}

#[test]
#[ignore = "cross-adapter replay requires DEEP_HEARTH_HEATING_SAVE with a player-built charged electrical foundry and at least 20 g of 293.150 K native copper"]
fn graphical_sensible_heating_replays_real_foundry_checkpoint() {
    use deep_hearth::content::{FORM_NATIVE_METAL, MATERIAL_COPPER};
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let path =
        std::env::var_os("DEEP_HEARTH_HEATING_SAVE").expect("provide a validated foundry save");
    let mut scene = Scene::generate(&Options {
        play: true,
        load: Some(path.into()),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyK);
    live.key(&mut scene, KeyCode::KeyB);
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let initial = snapshot(&scene);
    let rows = live.craft_rows(&scene, Menu::Thermal);
    let index = rows
        .iter()
        .position(|row| {
            row.label.starts_with("Heat P")
                && row.label.contains("native copper")
                && row.label.contains("> PACK")
        })
        .expect("real sensible heating route");
    assert!(matches!(
        rows[index].exact_quantity(),
        Some(crafting::ExactQuantity::TargetKelvin)
    ));
    assert!(rows[index].execute(&mut scene).is_err());
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    enter_heat_number(&mut live, &mut scene, "293.150");
    assert!(
        live.notice.contains("Target must exceed"),
        "{}",
        live.notice
    );
    assert_eq!(snapshot(&scene), initial);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::KeyX);
    enter_heat_number(&mut live, &mut scene, "303.151");
    assert!(live.notice.contains("303.151 K | Grams"), "{}", live.notice);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_HEATING_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    assert_eq!(snapshot(&scene), initial);
    enter_heat_number(&mut live, &mut scene, "1000");
    assert_eq!(snapshot(&scene), initial);
    assert!(live.menu_open());
    for _ in 0..4 {
        live.key(&mut scene, KeyCode::Backspace);
    }
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    enter_heat_number(&mut live, &mut scene, "20");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("303.151 K"), "{}", live.notice);
    let pending = snapshot(&scene);
    assert!(
        crafting::rows(&scene, Menu::Thermal)
            .iter()
            .any(|row| row.label.starts_with("Job ") && row.label.contains("Heat"))
    );
    finish_thermal(&mut scene);
    let finished = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_thermal(&mut scene);
    assert_eq!(snapshot(&scene), finished);
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    assert!(
        inventory
            .carried()
            .stacks()
            .iter()
            .any(|stack| stack.commodity()
                == CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL)
                && stack.temperature() == Temperature::from_millikelvin(303_151)
                && stack.mass() == Mass::from_milligrams(20_000))
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
}

fn capture_heating_entry(scene: &Scene, live: &Live, path: &std::path::Path) {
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
#[ignore = "cross-adapter replay requires DEEP_HEARTH_SEALED_SAVE with cooled exhaust and an empty local sealed bank"]
fn graphical_sealed_transfer_replays_real_foundry_checkpoint() {
    use deep_hearth::material::MaterialPhase;
    use deep_hearth::persistence::SaveEnvelope;

    let path =
        std::env::var_os("DEEP_HEARTH_SEALED_SAVE").expect("provide a validated foundry save");
    let mut scene = Scene::generate(&Options {
        play: true,
        load: Some(path.into()),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let mut vessels = inventory.local_containers().iter().filter(|pile| {
        scene
            .state
            .inventory()
            .get_stockpile(pile.stockpile())
            .unwrap()
            .storage_profile()
            .can_store_phase(MaterialPhase::Gas)
    });
    let source = vessels.find(|pile| !pile.stacks().is_empty()).unwrap();
    let destination = inventory
        .local_containers()
        .iter()
        .find(|pile| {
            pile.stacks().is_empty()
                && scene
                    .state
                    .inventory()
                    .get_stockpile(pile.stockpile())
                    .unwrap()
                    .storage_profile()
                    .can_store_phase(MaterialPhase::Gas)
        })
        .unwrap();
    let source_id = source.stockpile();
    let destination_id = destination.stockpile();
    let stack = &source.stacks()[0];
    let mass = stack.mass();
    let temperature = stack.temperature();
    let commodity = stack.commodity();
    assert!(mass <= destination.available());
    let initial = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyT);
    let rows = live.craft_rows(&scene, Menu::Storage);
    let index = rows
        .iter()
        .position(|row| {
            row.label.starts_with("Sealed transfer ")
                && row
                    .label
                    .ends_with(&format!("to #{} | ready", destination_id.value()))
        })
        .expect("ready sealed transfer");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        initial
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_SEALED_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.notice.contains("sealed custody"), "{}", live.notice);
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let source = inventory
        .local_containers()
        .iter()
        .find(|pile| pile.stockpile() == source_id)
        .unwrap();
    let destination = inventory
        .local_containers()
        .iter()
        .find(|pile| pile.stockpile() == destination_id)
        .unwrap();
    assert!(source.stacks().is_empty());
    assert_eq!(destination.stacks().len(), 1);
    assert_eq!(destination.stacks()[0].mass(), mass);
    assert_eq!(destination.stacks()[0].temperature(), temperature);
    assert_eq!(destination.stacks()[0].commodity(), commodity);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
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
    assert!(blocked.label.contains("missing charge pair"));
    assert!(blocked.exact_quantity().is_none());
    assert!(blocked.execute_exact_quantity(&mut scene, 2).is_err());
    assert!(blocked.execute(&mut scene).is_err());
    assert!(
        !rows
            .iter()
            .any(|row| row.label.contains("X queue") || row.label.starts_with("Order:"))
    );
    assert!(
        !rows
            .iter()
            .any(|row| row.label.starts_with("Resume reaction order")
                || row.label.starts_with("Cancel future reaction charges"))
    );
    assert_eq!(snapshot(&scene), before);
    for label in [
        "Smelt iron: need sealed oxide furnace",
        "Smelt iron: need 176148J electrical capacity",
        "Smelt iron: need hot-solid ground for product",
        "Smelt iron: need sealed exhaust receiver for residue",
    ] {
        assert!(rows.iter().any(|row| row.label == label), "{label}");
    }
}

#[test]
#[ignore = "cross-adapter replay requires DEEP_HEARTH_REACTION_SAVE with a player-built iron reduction route, at least two exact charges of feed, an empty exhaust receiver and power for exactly one charge"]
fn graphical_reaction_order_replays_real_foundry_checkpoint() {
    use deep_hearth::content::PROCESS_REDUCE_HEMATITE;
    use deep_hearth::ore_processing::chemical_reaction_energy;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::simulation::advance_neutral_control_span;
    use std::num::NonZeroU64;

    let path =
        std::env::var_os("DEEP_HEARTH_REACTION_SAVE").expect("provide a validated foundry save");
    let mut scene = Scene::generate(&Options {
        play: true,
        load: Some(path.into()),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyK);
    live.key(&mut scene, KeyCode::KeyB);
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let initial = snapshot(&scene);
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let rows = live.craft_rows(&scene, Menu::Thermal);
    let index = rows
        .iter()
        .position(|row| {
            row.label.starts_with("Smelt crushed hematite ")
                && row.label.contains("X queue 1-")
                && !row.label.contains("X queue 1-1 |")
                && row.label.ends_with("ready")
        })
        .expect("ready stationary iron order");
    let store_label = rows[index]
        .label
        .split_whitespace()
        .find(|token| token.starts_with('H'))
        .unwrap()
        .to_owned();
    assert!(matches!(
        rows[index].exact_quantity(),
        Some(crafting::ExactQuantity::Batches)
    ));
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::KeyX);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_REACTION_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    enter_heat_number(&mut live, &mut scene, "33");
    assert!(live.menu_open(), "{}", live.notice);
    assert_eq!(snapshot(&scene), initial);
    for _ in 0..2 {
        live.key(&mut scene, KeyCode::Backspace);
    }
    enter_heat_number(&mut live, &mut scene, "2");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("Queued 2 charges"), "{}", live.notice);
    let pending = snapshot(&scene);
    assert_eq!(
        scene
            .state
            .production()
            .reaction_order(None)
            .unwrap()
            .completed(),
        0
    );
    finish_thermal(&mut scene);
    let blocked = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_thermal(&mut scene);
    assert_eq!(snapshot(&scene), blocked);
    let order = scene.state.production().reaction_order(None).unwrap();
    assert_eq!(order.completed(), 1);
    assert_eq!(order.active_job(), None);
    let rows = crafting::rows(&scene, Menu::Thermal);
    assert!(rows[0].label.contains("1/2 charges | awaiting resume"));
    let resume = rows
        .iter()
        .find(|row| row.label.starts_with("Resume reaction order"))
        .unwrap();
    assert!(resume.label.contains("energy store"), "{}", resume.label);
    assert!(resume.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), blocked);

    // Restore charge via the same exact graphical power entry used in play.
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyP);
    live.key(&mut scene, KeyCode::KeyB);
    let fill = format!("Fill {store_label} using");
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with(&fill))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let energy = chemical_reaction_energy(&scene.registries, PROCESS_REDUCE_HEMATITE).unwrap();
    let joules = energy.nanojoules() / 1_000_000_000;
    assert_eq!(energy.nanojoules() % 1_000_000_000, 0);
    live.key(&mut scene, KeyCode::KeyX);
    enter_heat_number(&mut live, &mut scene, &joules.to_string());
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(scene.state.player_work().active().is_some());
    for _ in 0..2_000 {
        if scene.state.player_work().active().is_none() {
            break;
        }
        let _ = advance_neutral_control_span(
            &scene.registries,
            &mut scene.state,
            NonZeroU64::new(72).unwrap(),
        )
        .unwrap();
    }
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(
        scene
            .state
            .production()
            .reaction_order(None)
            .unwrap()
            .completed(),
        1
    );
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row == "Resume reaction order | ready"
    });
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(
        live.notice.contains("Resumed reaction order"),
        "{}",
        live.notice
    );
    finish_thermal(&mut scene);
    assert!(
        scene
            .state
            .production()
            .reaction_order(None)
            .unwrap()
            .is_finished()
    );
    let rows = crafting::rows(&scene, Menu::Thermal);
    assert!(rows[0].label.contains("2/2 charges | complete"));
    if let Some(path) = std::env::var_os("DEEP_HEARTH_REACTION_COMPLETE_SCREENSHOT") {
        live.close_menu();
        live.key(&mut scene, KeyCode::KeyK);
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row == "Clear completed reaction order"
    });
    assert!(scene.state.production().reaction_order(None).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
#[ignore = "requires DEEP_HEARTH_ORE_SAVE with stationary hematite ore, powered crusher and stationary output capacity for 300 g"]
fn graphical_ore_order_replays_real_crushing_checkpoint() {
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    let path =
        std::env::var_os("DEEP_HEARTH_ORE_SAVE").expect("provide a validated crushing checkpoint");
    let mut scene = Scene::generate(&Options {
        play: true,
        load: Some(path.into()),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyO);
    live.key(&mut scene, KeyCode::KeyB);
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    let rows = live.craft_rows(&scene, Menu::PoweredOre);
    let index = rows
        .iter()
        .position(|row| {
            row.label.starts_with("Queue: C")
                && row.label.contains("700g 700J")
                && row.label.contains("crush ore (hematite ore)")
                && row.label.split_whitespace().nth(1).is_some_and(|route| {
                    let (from, to) = route.split_once('>').unwrap();
                    from.split(':').next() != Some(to)
                })
        })
        .expect("ready stationary crushing route");
    assert!(matches!(
        rows[index].exact_quantity(),
        Some(crafting::ExactQuantity::OrderBatchGrams)
    ));
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::KeyX);
    enter_heat_number(&mut live, &mut scene, "0");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    enter_heat_number(&mut live, &mut scene, "100");
    assert!(live.notice.contains("enter count 1-7"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_ORE_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    enter_heat_number(&mut live, &mut scene, "8");
    assert!(live.notice.contains("selected feed"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    enter_heat_number(&mut live, &mut scene, "3");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("Queued 3 x 100g"), "{}", live.notice);
    let inflight = snapshot(&scene);
    finish_thermal(&mut scene);
    let complete = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&inflight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_thermal(&mut scene);
    assert_eq!(snapshot(&scene), complete);
    let order = scene.state.production().powered_ore_order(None).unwrap();
    assert!(order.is_finished());
    assert_eq!(order.completed(), 3);
    live.key(&mut scene, KeyCode::KeyO);
    assert!(menu_labels(&live, &scene)[0].contains("3/3 x 100g"));
    if let Some(path) = std::env::var_os("DEEP_HEARTH_ORE_COMPLETE_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    select(&mut live, &mut scene, KeyCode::KeyO, |row| {
        row == "Clear ore order (keeps admitted batch)"
    });
    assert!(scene.state.production().powered_ore_order(None).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_ambient_cooling_watch_makes_fired_ground_ware_hand_safe() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::inventory::project_player_ambient_solid_cooling;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::simulation::advance_neutral_control_span;
    use std::num::NonZeroU64;

    let mut scene = opening_scene("ambient-cooling-watch");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    gather(&mut live, &mut scene, "stone", 6);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    gather(&mut live, &mut scene, "timber log", 4);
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
    // Use the known quiet camp site, rather than accelerating beside the den.
    for _ in 0..2 {
        walk_cell(&mut scene, 0, -1_000_000);
    }
    for _ in 0..5 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "stone pit kiln with clay lining",
    );
    for name in [
        "Build fueled stone pit-kiln hearth",
        "Build stone-ring campfire",
    ] {
        select(&mut live, &mut scene, KeyCode::KeyK, |row| {
            row.starts_with(name) && row.ends_with("ready")
        });
    }
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Designate open ground") && row.ends_with("ready")
    });
    let ground = player_open_ground_stockpile(&scene.state).unwrap();
    let fire = scene
        .state
        .available_local_energy_stores()
        .find(|s| s.definition() == deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE)
        .unwrap()
        .id();
    let kiln = scene
        .state
        .available_local_energy_stores()
        .find(|s| s.id() != fire)
        .unwrap()
        .id();
    for id in [kiln, fire, fire] {
        let prefix = format!("Fuel H{} ", id.value());
        select(&mut live, &mut scene, KeyCode::KeyK, |row| {
            row.starts_with(&prefix) && row.contains("timber log") && row.contains("MJ")
        });
        assert!(live.notice.starts_with("Fueled"), "{}", live.notice);
    }
    let ground_tag = format!("GROUND#{}", ground.value());
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with("Fire ") && row.contains(&ground_tag) && row.ends_with("ready")
    });
    finish_thermal(&mut scene);
    let projection = |scene: &Scene| {
        project_player_ambient_solid_cooling(&scene.registries, &scene.state, ground).unwrap()
    };
    assert_eq!(
        projection(&scene).hottest(),
        Temperature::from_millikelvin(1_100_000)
    );
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let watch = format!("Watch #{} cool", ground.value());
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with(&watch) && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.watch_label(&scene).unwrap().contains("826.850 C"));
    assert_eq!(snapshot(&scene), before);
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    live.advance(&mut scene, &mut camera, &keys, 0.25, true)
        .unwrap();
    assert!(live.accelerated_work(), "{}", live.notice);
    live.close_menu();

    // Advance the same canonical neutral path to the final cooling pulse.
    // The watch itself must stop on the actual owner threshold, not an ETA.
    let span = NonZeroU64::new(CONTROL_TICKS_PER_SIMULATION_TICK).unwrap();
    while projection(&scene).handling_horizon().unwrap().value() > 20 {
        let _ = advance_neutral_control_span(&scene.registries, &mut scene.state, span).unwrap();
    }
    scene.refresh_live().unwrap();
    assert!(!projection(&scene).handling_horizon().unwrap().is_zero());
    let checkpoint = snapshot(&scene);
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row.starts_with(&watch) && row.ends_with("ready")
    });
    assert!(!live.menu_open(), "{}", live.notice);
    for _ in 0..50 {
        live.advance(&mut scene, &mut camera, &keys, 0.25, true)
            .unwrap();
        if live.watch_label(&scene).is_none() {
            break;
        }
    }
    assert!(
        live.notice.contains("Ground solids hand-safe"),
        "{}",
        live.notice
    );
    assert!(projection(&scene).handling_horizon().unwrap().is_zero());
    assert!(!live.accelerated_work());
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    while !project_player_ambient_solid_cooling(&scene.registries, &replay, ground)
        .unwrap()
        .handling_horizon()
        .unwrap()
        .is_zero()
    {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
        assert!(replay.control_tick() <= scene.state.control_tick());
    }
    assert_eq!(
        snapshot(&scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    select(&mut live, &mut scene, KeyCode::KeyT, |row| {
        row.starts_with("Create 1 L ceramic jar from #") && row.ends_with("ready")
    });
    assert!(
        live.notice.starts_with("Created water jar"),
        "{}",
        live.notice
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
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
    // Reuse the ordinary acquisition and actual local transfer for the queue
    // branch. Neither the test nor the menu awards extra kiln feed or heat.
    scene.state = serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let inventory =
        deep_hearth::logistics::project_player_inventory(&scene.registries, &scene.state).unwrap();
    let green = inventory
        .carried()
        .stacks()
        .iter()
        .find(|stack| stack.commodity() == CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK))
        .unwrap();
    deep_hearth::logistics::validate_drop_stack_to_ground(
        &scene.registries,
        &scene.state,
        ground,
        green,
        green.mass(),
    )
    .unwrap()
    .commit(&mut scene.state)
    .unwrap();
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyK);
    live.key(&mut scene, KeyCode::KeyB);
    let queue_index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("Queue: Fire #") && row.contains(&ground_tag))
        .expect("stationary kiln route");
    for _ in 0..queue_index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before_queue = snapshot(&scene);
    enter_exact_grams(&mut live, &mut scene, "800");
    assert!(live.notice.contains("enter count 1-2"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before_queue);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_THERMAL_QUEUE_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    enter_heat_number(&mut live, &mut scene, "3");
    assert!(live.notice.contains("selected feed"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before_queue);
    live.key(&mut scene, KeyCode::Backspace);
    enter_heat_number(&mut live, &mut scene, "2");
    assert!(!live.menu_open(), "{}", live.notice);
    let queued = snapshot(&scene);
    finish_thermal(&mut scene);
    let queued_complete = snapshot(&scene);
    scene.state = serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&queued)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_thermal(&mut scene);
    assert_eq!(snapshot(&scene), queued_complete);
    assert!(
        scene
            .state
            .production()
            .thermal_order(None)
            .unwrap()
            .is_finished()
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK)),
        Mass::from_milligrams(1_600_000)
    );
    live.key(&mut scene, KeyCode::KeyK);
    assert!(menu_labels(&live, &scene)[0].contains("2/2 x 800g"));
    if let Some(path) = std::env::var_os("DEEP_HEARTH_THERMAL_COMPLETE_SCREENSHOT") {
        capture_heating_entry(&scene, &live, std::path::Path::new(&path));
    }
    select(&mut live, &mut scene, KeyCode::KeyK, |row| {
        row == "Clear thermal order (keeps admitted batch)"
    });
    assert!(scene.state.production().thermal_order(None).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );

    // Keep the original single-batch regression as an independent path.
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
    exercise_collection_watch(&mut live, &mut scene, jar);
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

fn exercise_collection_watch(
    live: &mut Live,
    scene: &mut Scene,
    jar: deep_hearth::fluid::FluidStoreId,
) {
    use deep_hearth::core::quantity::{Energy, Volume};
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::fluid::{calculate_fluid_volume_accounting, player_water_collection_status};
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let checkpoint = snapshot(scene);
    let rows = crafting::rows(scene, Menu::Storage);
    assert!(
        rows.iter()
            .any(|row| row.label.contains("100/500 mL/h rain/downpour"))
    );
    select(live, scene, KeyCode::KeyT, |row| {
        row.starts_with("Take jar #") && row.ends_with("ready")
    });
    assert!(player_water_collection_status(&scene.registries, &scene.state, jar).is_none());
    assert!(
        !crafting::rows(scene, Menu::Storage)
            .iter()
            .any(|r| r.water_watch_store().is_some())
    );
    live.close_menu();
    // Reuse the real carried jar at a camp away from the provisioned den.
    for _ in 0..2 {
        walk_cell(scene, 0, -1_000_000);
    }
    for _ in 0..2 {
        walk_cell(scene, 1_000_000, 0);
    }
    gather(live, scene, "stone | 1000 g", 1);
    walk_cell(scene, -1_000_000, 0);
    walk_cell(scene, 0, 1_000_000);
    gather(live, scene, "timber log | 1000 g", 1);
    walk_cell(scene, 0, -1_000_000);
    for _ in 0..4 {
        walk_cell(scene, 1_000_000, 0);
    }
    select(live, scene, KeyCode::KeyT, |row| {
        row.starts_with("Place carried jar") && row.ends_with("ready")
    });
    select(live, scene, KeyCode::KeyK, |row| {
        row.starts_with("Build stone-ring campfire") && row.ends_with("ready")
    });
    live.close_menu();
    live.key(scene, KeyCode::KeyK);
    let fuel = menu_labels(live, scene)
        .iter()
        .position(|row| row.starts_with("Fuel H") && row.contains("timber log"))
        .expect("carried fuel row");
    for _ in 0..fuel {
        live.key(scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(live, scene, "10");
    assert!(live.notice.contains("10g"), "{}", live.notice);

    let fire = project_player_nearby_warmth_sources(&scene.registries, &scene.state)[0];
    let runway =
        passive_dissipation_ticks_until_empty(&scene.registries, fire.definition(), fire.stored())
            .unwrap()
            .unwrap()
            .value();
    let expires = scene.state.tick().value() + runway;
    let initial = snapshot(scene);
    let water_before = calculate_fluid_volume_accounting(&scene.state).unwrap();
    assert!(
        work_speed_blocker(scene).is_none(),
        "{:?}",
        work_speed_blocker(scene)
    );
    live.close_menu();
    live.key(scene, KeyCode::KeyT);
    let index = menu_labels(live, scene)
        .iter()
        .position(|row| row.starts_with("Watch jar #") && row.ends_with("ready"))
        .expect("ready collection watch");
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(live, scene, "1000.001");
    assert!(
        live.notice.contains("within jar capacity"),
        "{}",
        live.notice
    );
    assert_eq!(snapshot(scene), initial);
    live.key(scene, KeyCode::KeyX);
    enter_exact_grams(live, scene, "900.125");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.watch_label(scene).unwrap().contains("/900.125 mL"));
    assert_eq!(snapshot(scene), initial);

    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    let paused_at = scene.state.control_tick();
    live.advance(scene, &mut camera, &keys, 0.25, false)
        .unwrap();
    assert_eq!(scene.state.control_tick(), paused_at);
    for _ in 0..100 {
        live.advance(scene, &mut camera, &keys, 0.25, true).unwrap();
        if live.watch_label(scene).is_none() {
            break;
        }
    }
    assert!(!live.accelerated_work());
    assert!(
        live.notice.contains("Nearby fire stopped providing warmth"),
        "{}",
        live.notice
    );
    assert_eq!(scene.state.tick().value(), expires);
    assert_eq!(
        scene
            .state
            .energy()
            .get_store(fire.store())
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    let after = calculate_fluid_volume_accounting(&scene.state).unwrap();
    assert_eq!(
        after.total().microliters(),
        water_before.total().microliters() + after.rainwater_ingress().microliters()
            - water_before.rainwater_ingress().microliters()
    );
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&initial)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    while replay.control_tick() < scene.state.control_tick() {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        snapshot(scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    assert!(
        scene.state.fluid().get_store(jar).unwrap().stored_volume()
            < Volume::from_microliters(900_125)
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();

    exercise_collection_target(live, scene, jar);

    // Restore the earlier workshop branch for the existing carrying/pour proof.
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    scene.refresh_live().unwrap();
    *live = Live::default();
}

fn exercise_collection_target(
    live: &mut Live,
    scene: &mut Scene,
    jar: deep_hearth::fluid::FluidStoreId,
) {
    use deep_hearth::core::quantity::Volume;
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::simulation::advance_neutral_control_span;
    use std::num::NonZeroU64;

    select(live, scene, KeyCode::KeyK, |row| {
        row.starts_with("Fuel H") && row.contains("timber log") && row.contains("MJ")
    });
    assert!(live.notice.starts_with("Fueled"), "{}", live.notice);
    live.close_menu();
    let stored = |scene: &Scene| scene.state.fluid().get_store(jar).unwrap().stored_volume();
    // Wait normally for the first observed increase, not a hidden future
    // weather sample. Once rain has actually entered the jar, ask for one
    // additional microliter and verify a stop on the first satisfying tick.
    let before = stored(scene);
    let until = scene.state.tick().value() + 1000;
    while stored(scene) <= before && scene.state.tick().value() < until {
        let _ = advance_neutral_control_span(
            &scene.registries,
            &mut scene.state,
            NonZeroU64::new(CONTROL_TICKS_PER_SIMULATION_TICK).unwrap(),
        )
        .unwrap();
    }
    assert!(
        stored(scene) > before,
        "no natural rain reached the placed jar"
    );
    assert!(
        work_speed_blocker(scene).is_none(),
        "{:?}",
        work_speed_blocker(scene)
    );
    let target_ul = stored(scene).microliters() + 1;
    let target = Volume::from_microliters(target_ul);
    let amount = format!("{}.{:03}", target_ul / 1000, target_ul % 1000);
    let checkpoint =
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    live.key(scene, KeyCode::KeyT);
    let index = menu_labels(live, scene)
        .iter()
        .position(|row| row.starts_with("Watch jar #") && row.ends_with("ready"))
        .unwrap();
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(live, scene, &amount);
    assert!(!live.menu_open(), "{}", live.notice);
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    for _ in 0..30 {
        live.advance(scene, &mut camera, &keys, 0.25, true).unwrap();
        if live.watch_label(scene).is_none() {
            break;
        }
    }
    assert!(
        live.notice.contains("Water target reached"),
        "{}",
        live.notice
    );
    assert!(stored(scene) >= target);
    assert!(!live.accelerated_work());

    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    while replay.fluid().get_store(jar).unwrap().stored_volume() < target {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
        assert!(replay.control_tick() <= scene.state.control_tick());
    }
    assert_eq!(scene.state.control_tick(), replay.control_tick());
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
}
