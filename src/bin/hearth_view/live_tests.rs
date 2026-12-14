//! Live controls exercise the same production 20 Hz body, streaming and direct-action path.

use super::*;
use crate::args::Options;

#[path = "catalog_menu_tests.rs"]
mod catalog_menu_tests;
#[path = "checkpoint_tests.rs"]
mod checkpoint_tests;
#[path = "combat_control_tests.rs"]
mod combat_control_tests;
#[path = "direct_feedback_tests.rs"]
mod direct_feedback_tests;
#[path = "geology_menu_tests.rs"]
mod geology_menu_tests;
#[path = "industry_menu_tests.rs"]
mod industry_menu_tests;
#[path = "provisions_menu_tests.rs"]
mod provisions_menu_tests;
#[path = "thermal_menu_tests.rs"]
mod thermal_menu_tests;

fn menu_labels(live: &Live, scene: &Scene) -> Vec<String> {
    match live.menu() {
        Some(Menu::Inventory) => live
            .visible_inventory_rows(scene)
            .into_iter()
            .map(|r| r.label)
            .collect(),
        Some(menu) => live
            .craft_rows(scene, menu)
            .into_iter()
            .map(|r| r.label)
            .collect(),
        None => Vec::new(),
    }
}

fn enter_exact_grams(live: &mut Live, scene: &mut Scene, amount: &str) {
    live.key(scene, KeyCode::KeyX);
    for character in amount.chars() {
        let key = match character {
            '0' => KeyCode::Digit0,
            '1' => KeyCode::Digit1,
            '2' => KeyCode::Digit2,
            '3' => KeyCode::Digit3,
            '4' => KeyCode::Digit4,
            '5' => KeyCode::Digit5,
            '6' => KeyCode::Digit6,
            '7' => KeyCode::Digit7,
            '8' => KeyCode::Digit8,
            '9' => KeyCode::Digit9,
            '.' => KeyCode::Period,
            _ => panic!("invalid test quantity"),
        };
        live.key(scene, key);
    }
    live.key(scene, KeyCode::Enter);
}

fn step(scene: &mut Scene, x: i32, z: i32) {
    let movement = PlayerControlInput::new(HorizontalControlInput::new(x, z).unwrap());
    let _ = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut scene.state,
        PlayerDirectControlInput::new(movement),
    )
    .unwrap();
}

fn walk_cell(scene: &mut Scene, x: i32, z: i32) {
    let initial = scene.state.logistics().player().unwrap().position();
    for _ in 0..20 {
        step(scene, x, z);
        if scene.state.logistics().player().unwrap().position() != initial {
            break;
        }
    }
    assert_ne!(
        scene.state.logistics().player().unwrap().position(),
        initial
    );
    for _ in 0..10 {
        step(scene, 0, 0);
    }
}

fn choose(live: &mut Live, scene: &mut Scene, menu_key: KeyCode, name: &str) {
    live.key(scene, menu_key);
    live.key(scene, KeyCode::KeyB);
    select_menu_row(live, scene, name);
    assert!(!live.menu_open(), "{}", live.notice);
}

fn select_menu_row(live: &mut Live, scene: &mut Scene, name: &str) {
    let rows = menu_labels(live, scene);
    let index = rows
        .iter()
        .position(|row| row.contains(name))
        .unwrap_or_else(|| panic!("missing {name}: {rows:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
}

fn finish_work(scene: &mut Scene) {
    assert!(scene.state.player_work().active().is_some());
    for _ in 0..20_000 {
        if scene.state.player_work().active().is_none() {
            return;
        }
        step(scene, 0, 0);
    }
    panic!("work did not finish");
}

fn opening_scene(tag: &str) -> Scene {
    opening_scene_at(tag, 24318, deep_hearth::spatial::VoxelCoord::new(8, 2, 8))
}

fn opening_scene_at(tag: &str, seed: u64, spawn: deep_hearth::spatial::VoxelCoord) -> Scene {
    use deep_hearth::content::BLOCK_STATE_STONE;
    use deep_hearth::persistence::SaveEnvelope;
    use deep_hearth::player::validate_admit_player;
    use deep_hearth::world::{ChunkCoord, WorldGenerationSeed, validate_generate_chunk};
    use deep_hearth::world_generation::validate_generate_initial_wilderness;
    use deep_hearth::{AppState, build_registries};

    // Same authored opening and seed as the ordinary text-play route.
    // No inserted lots, fabricated equipment, or direct state edits.
    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(seed);
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    validate_generate_initial_wilderness(&registries, &state, seed, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let path = std::env::temp_dir().join(format!(
        "deep-hearth-live-menu-{tag}-{}.sav",
        std::process::id()
    ));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let loaded = Scene::generate(&Options {
        play: true,
        load: Some(path.clone()),
        radius: 1,
        ..Options::default()
    });
    std::fs::remove_file(&path).unwrap();
    loaded.unwrap()
}

#[test]
fn live_landscape_retains_unchanged_geometry_and_evicts_distant_drawables() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::meshing::SectionMesher;
    use deep_hearth::world::ChunkCoord;

    let mut scene = opening_scene("landscape-residency");
    let start = scene.origin;
    let first = ChunkCoord::containing(start);
    let previous = ChunkCoord::new(first.x() - 1, first.z());
    let previous_world = scene.state.world().get_chunk(previous).unwrap().clone();
    assert_eq!(scene.chunks.len(), 9);
    let initial_revision = scene.state.world().revision();
    let initial_tick = scene.state.tick();
    let initial_terrain = scene.terrain.as_ptr();
    let initial_trees = scene.trees.as_ptr();

    // Advance through actual control and survival ticks. The old refresh
    // implementation regenerated and re-uploaded the landscape on every one.
    for _ in 0..12 {
        for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
            step(&mut scene, 0, 0);
        }
        assert!(!scene.refresh_live().unwrap().landscape);
        assert_eq!(scene.terrain.as_ptr(), initial_terrain);
        assert_eq!(scene.trees.as_ptr(), initial_trees);
    }
    assert_eq!(scene.state.tick().value(), initial_tick.value() + 12);
    assert_eq!(scene.state.world().revision(), initial_revision);
    let assert_fresh = |scene: &Scene| {
        let mesher = SectionMesher::new(&scene.registries, &scene.textures);
        let mut terrain = Vec::new();
        let mut trees = Vec::new();
        for &chunk in &scene.chunks {
            for section in scene.state.world().get_chunk(chunk).unwrap().sections() {
                let mesh = mesher.mesh_landscape_section(
                    &scene.state,
                    chunk,
                    section.y(),
                    scene.origin,
                    scene.tick,
                );
                if !mesh.opaque().is_empty()
                    || !mesh.cutout().is_empty()
                    || !mesh.water().is_empty()
                {
                    terrain.push(mesh);
                }
            }
            let mesh =
                mesher.mesh_chunk_trees(scene.state.world(), chunk, scene.tick, scene.origin);
            if !mesh.opaque().is_empty() || !mesh.cutout().is_empty() {
                trees.push(mesh);
            }
        }
        assert!(
            scene
                .terrain
                .iter()
                .map(|p| p.mesh.as_ref())
                .eq(terrain.iter())
        );
        assert!(scene.trees.iter().map(|p| p.mesh.as_ref()).eq(trees.iter()));
        let models = deep_hearth::meshing::mesh_world_models(
            &scene.registries,
            &scene.textures,
            &scene.state,
            &scene.chunks,
            scene.origin,
        );
        assert!(
            scene
                .models
                .iter()
                .map(|p| p.mesh.as_ref())
                .eq(models.iter().filter(|mesh| !mesh.is_empty()))
        );
    };
    assert_fresh(&scene);

    // Travel over the same ordinary opening route used by the garden tests.
    // Mesh eviction must not evict generated world truth or alter old columns.
    for _ in 0..8 {
        walk_cell(&mut scene, 1_000_000, 0);
        let _ = scene.refresh_live().unwrap();
    }
    assert_eq!(
        ChunkCoord::containing(scene.origin),
        ChunkCoord::new(first.x() + 1, first.z())
    );
    assert_eq!(scene.chunks.len(), 9);
    assert!(!scene.chunks.contains(&previous));
    assert_eq!(
        scene.state.world().get_chunk(previous),
        Some(&previous_world)
    );
    assert!(scene.state.world().chunks().count() > scene.chunks.len());
    assert_fresh(&scene);

    for _ in 0..8 {
        walk_cell(&mut scene, -1_000_000, 0);
        let _ = scene.refresh_live().unwrap();
    }
    assert_eq!(ChunkCoord::containing(scene.origin), first);
    assert!(scene.chunks.contains(&previous));
    assert_eq!(
        scene.state.world().get_chunk(previous),
        Some(&previous_world)
    );
    assert_fresh(&scene);
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_field_sightings_guide_local_acquisition_without_remote_access() {
    use deep_hearth::persistence::SaveEnvelope;
    let mut scene = opening_scene("field-sightings");
    let mut live = Live::default();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyH);
    let labels = menu_labels(&live, &scene);
    assert_eq!(labels[0], "Sight: berries | 1 E | approach; inspect H");
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with("Sight: timber log |"))
    );
    assert!(
        labels
            .iter()
            .any(|row| row == "Sight: alder tree | 2 W, 3 S, 1 down | G: adze; aim at trunk"),
        "{labels:?}"
    );
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.menu_open());
    live.key(&mut scene, KeyCode::KeyX);
    assert!(live.notice.contains("quantity-enabled"));
    live.key(&mut scene, KeyCode::End);
    assert_eq!(live.cursor(), labels.len() - 1);
    live.key(&mut scene, KeyCode::Home);
    assert_eq!(live.cursor(), 0);
    assert_eq!(before, snapshot(&scene));

    live.key(&mut scene, KeyCode::KeyL);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|row| row == "Sight: water | 1 E, 1 S | approach to inspect")
    );
    assert!(
        labels
            .iter()
            .any(|row| row == "Sight: berries | 1 E | approach; inspect H")
    );
    assert!(
        !labels
            .iter()
            .any(|row| row.starts_with("Sight: timber log"))
    );
    let sightings = live.craft_rows(&scene, Menu::Provisions);
    for row in sightings
        .iter()
        .filter(|row| row.label.starts_with("Sight:"))
    {
        assert!(row.exact_quantity().is_none());
        assert!(row.execute(&mut scene).is_err());
    }
    assert_eq!(before, snapshot(&scene));
    live.close_menu();

    walk_cell(&mut scene, 1_000_000, 0);
    choose(&mut live, &mut scene, KeyCode::KeyH, "berries | 500 g");
    finish_work(&mut scene);
    assert!(
        inventory_rows(&scene)
            .iter()
            .any(|row| row.label.starts_with("berries"))
    );
    walk_cell(&mut scene, 0, 1_000_000);
    live.key(&mut scene, KeyCode::KeyL);
    let labels = menu_labels(&live, &scene);
    assert!(labels.iter().any(|row| row.starts_with("Local water #")));
    assert!(
        !labels
            .iter()
            .any(|row| row.starts_with("Sight: water | here"))
    );
}

#[test]
fn graphical_delete_stops_gathering_and_pauses_committed_crafting() {
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let mut scene = opening_scene("stop-work-key");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 1000 g");
    step(&mut scene, 0, 0);
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    if let Some(path) = std::env::var_os("DEEP_HEARTH_STOP_WORK_SCREENSHOT") {
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: 0.0,
            pitch: 0.0,
        };
        scene.refresh_live().unwrap();
        geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    let _ = deep_hearth::labor::cancel_player_work(&scene.registries, &mut replay).unwrap();
    live.key(&mut scene, KeyCode::Delete);
    assert!(live.notice.contains("Stopped gathering"), "{}", live.notice);
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    assert_eq!(
        snapshot(&scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    assert!(!live.accelerated_work());
    let idle = snapshot(&scene);
    live.key(&mut scene, KeyCode::Delete);
    assert_eq!(snapshot(&scene), idle);
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 1000 g");
    finish_work(&mut scene);
    choose(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    let Some(PlayerWork::ManualProduction { job }) = scene.state.player_work().active() else {
        panic!("expected craft")
    };
    let remaining = scene
        .state
        .production()
        .get_job(job)
        .unwrap()
        .completes_at()
        .checked_duration_since(scene.state.tick())
        .unwrap();
    let inventory =
        deep_hearth::logistics::project_player_inventory(&scene.registries, &scene.state).unwrap();
    live.key(&mut scene, KeyCode::Delete);
    assert!(
        live.notice.contains("paused; F to resume"),
        "{}",
        live.notice
    );
    let pause = scene
        .state
        .production()
        .get_job(job)
        .unwrap()
        .suspension()
        .unwrap();
    assert_eq!(pause.remaining_active_time(), remaining);
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(
        deep_hearth::logistics::project_player_inventory(&scene.registries, &scene.state)
            .unwrap()
            .carried()
            .reserved_inbound(),
        inventory.carried().reserved_inbound()
    );
    for _ in 0..145 {
        step(&mut scene, 0, 0);
    }
    assert_eq!(
        scene.state.production().get_job(job).unwrap().suspension(),
        Some(pause)
    );
    live.key(&mut scene, KeyCode::KeyF);
    live.key(&mut scene, KeyCode::KeyB);
    let stale = live
        .craft_rows(&scene, Menu::Recipes)
        .into_iter()
        .find(|row| row.label.starts_with("Resume #"))
        .unwrap();
    if let Some(path) = std::env::var_os("DEEP_HEARTH_PAUSED_BATCH_SCREENSHOT") {
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: 0.0,
            pitch: 0.0,
        };
        scene.refresh_live().unwrap();
        geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    select_menu_row(&mut live, &mut scene, "Resume #");
    assert!(live.notice.contains("Resumed batch"), "{}", live.notice);
    assert!(!live.menu_open());
    let resumed = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), resumed);
    finish_work(&mut scene);
    assert!(scene.state.production().get_job(job).is_none());
}

#[test]
fn graphical_gathering_cancel_releases_capacity_and_rejects_stale_choice() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::SaveEnvelope;

    let mut scene = opening_scene("cancel-gathering");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    let total = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 1000 g");
    step(&mut scene, 0, 0);
    let Some(PlayerWork::SurfaceGathering { work }) = scene.state.player_work().active() else {
        panic!("expected gathering");
    };
    let source = scene
        .state
        .available_surface_resources()
        .find(|source| source.id() == work.resource())
        .unwrap()
        .clone();
    let clock = scene.state.control_tick();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyH);
    let stale = live
        .craft_rows(&scene, Menu::Gather)
        .into_iter()
        .find(|row| row.label.starts_with("Cancel gathering"))
        .unwrap();
    assert!(!stale.needs_boundary());
    assert_eq!(snapshot(&scene), before);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_CANCEL_GATHER_SCREENSHOT") {
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: 0.0,
            pitch: 0.0,
        };
        scene.refresh_live().unwrap();
        geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    select_menu_row(&mut live, &mut scene, "Cancel gathering");
    assert!(!live.menu_open());
    assert!(
        live.notice.contains("Cancelled gathering 1000 g"),
        "{}",
        live.notice
    );
    assert_eq!(scene.state.control_tick(), clock);
    assert_eq!(
        scene
            .state
            .available_surface_resources()
            .find(|source| source.id() == work.resource()),
        Some(&source)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(work.destination())
            .unwrap()
            .reserved_inbound(),
        Mass::ZERO
    );
    assert!(scene.state.player_work().active().is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 1000 g");
    let new_job = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), new_job);
    finish_work(&mut scene);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(work.destination())
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(1_000_000)
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
}

#[test]
fn graphical_gather_exact_mass_rejects_excess_and_stale_source() {
    use deep_hearth::content::{FORM_LUMP, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::SaveEnvelope;
    let mut scene = opening_scene("gather-exact");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    live.key(&mut scene, KeyCode::KeyH);
    live.key(&mut scene, KeyCode::KeyB);
    let rows = crafting::rows(&scene, Menu::Gather);
    let index = rows
        .iter()
        .position(|row| row.label.contains("stone | 1000 g"))
        .unwrap();
    let stale = rows.into_iter().nth(index).unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    enter_exact_grams(&mut live, &mut scene, "999999");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    enter_exact_grams(&mut live, &mut scene, "1234.125");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("1234.125 g"), "{}", live.notice);
    finish_work(&mut scene);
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
            .get_mass(CommodityKey::new(MATERIAL_STONE, FORM_LUMP)),
        Mass::from_milligrams(1_234_125)
    );
    let after = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(snapshot(&scene), after);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_gather_and_craft_batch_reduce_repeated_menu_actions() {
    use deep_hearth::content::{FORM_LUMP, FORM_TOOL, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    let mut scene = opening_scene("batch");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(&mut scene, KeyCode::KeyH);
    live.key(&mut scene, KeyCode::KeyB);
    let before = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &scene.registries,
        &scene.state,
    ))
    .unwrap();
    let labels = menu_labels(&live, &scene);
    assert!(
        labels.iter().any(|row| row.contains("stone | 1000 g")),
        "{labels:?}"
    );
    assert!(
        labels.iter().any(|row| row.contains("stone | 5000 g")),
        "{labels:?}"
    );
    assert_eq!(
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state
        ))
        .unwrap(),
        before
    );
    live.close_menu();
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 5000 g");
    assert_eq!(
        work_speed_blocker(&scene),
        Some("A visible resident is close or defensive")
    );
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let before = scene.state.control_tick();
    live.advance(
        &mut scene,
        &mut camera,
        &HashSet::from([KeyCode::KeyV]),
        0.051,
        true,
    )
    .unwrap();
    assert_eq!(scene.state.control_tick().value(), before.value() + 1);
    assert!(!live.accelerated_work());
    assert!(live.notice.contains("resident is close"), "{}", live.notice);
    finish_work(&mut scene);
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let raw = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let tool = CommodityKey::new(MATERIAL_STONE, FORM_TOOL);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(raw),
        Mass::from_milligrams(5_000_000)
    );
    live.key(&mut scene, KeyCode::KeyF);
    live.key(&mut scene, KeyCode::KeyB);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|row| row.contains("knap stone tool | x1 ")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.contains("knap stone tool | x5 ")),
        "{labels:?}"
    );
    live.close_menu();
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "knap stone tool | x5 ",
    );
    finish_work(&mut scene);
    let pile = scene.state.inventory().get_stockpile(pack).unwrap();
    assert_eq!(pile.get_mass(raw), Mass::ZERO);
    assert_eq!(pile.get_mass(tool), Mass::from_milligrams(4_000_000));
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_manual_craft_exact_batches_route_residue_and_replay() {
    use deep_hearth::content::{FORM_CHIP, FORM_LUMP, FORM_TOOL, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    let mut scene = opening_scene("manual-route");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 5000 g");
    finish_work(&mut scene);
    live.key(&mut scene, KeyCode::KeyT);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("Designate open ground") && row.ends_with("ready"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyF);
    live.key(&mut scene, KeyCode::KeyB);
    let route = format!("| W#{}", ground.value());
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.contains("knap stone tool | x1 ") && row.contains(&route))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::Digit6);
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    live.key(&mut scene, KeyCode::Digit3);
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("x3"), "{}", live.notice);
    let inv = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inv.carried().stockpile();
    assert_eq!(
        inv.carried().reserved_inbound(),
        Mass::from_milligrams(2_400_000)
    );
    assert_eq!(
        inv.local_containers()
            .iter()
            .find(|pile| pile.stockpile() == ground)
            .unwrap()
            .reserved_inbound(),
        Mass::from_milligrams(600_000)
    );
    let inflight = snapshot(&scene);
    finish_work(&mut scene);
    let completed = snapshot(&scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&inflight)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    finish_work(&mut scene);
    assert_eq!(snapshot(&scene), completed);
    let mass_at = |pile, form| {
        scene
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_STONE, form))
    };
    assert_eq!(mass_at(pack, FORM_LUMP), Mass::from_milligrams(2_000_000));
    assert_eq!(mass_at(pack, FORM_TOOL), Mass::from_milligrams(2_400_000));
    assert_eq!(mass_at(pack, FORM_CHIP), Mass::ZERO);
    assert_eq!(mass_at(ground, FORM_CHIP), Mass::from_milligrams(600_000));
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn accelerated_work_uses_exact_neutral_ticks_and_stops_at_completion() {
    let mut scene = Scene::generate(&Options {
        play: true,
        seed: 13_997_539_925_028_657_662,
        habitat: Some(deep_hearth::world::HabitatKind::MixedWoodland),
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    let stone_site = deep_hearth::spatial::VoxelCoord::new(-367, -5, 87);
    for _ in 0..2 {
        if scene.state.logistics().player().unwrap().position() == stone_site {
            break;
        }
        walk_cell(&mut scene, -1_000_000, 0);
    }
    for _ in 0..60 {
        step(&mut scene, 0, 0);
    }
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    let before = scene.state.control_tick();
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap();
    assert_eq!(scene.state.control_tick().value(), before.value() + 1);
    assert!(!live.accelerated_work());

    choose(&mut live, &mut scene, KeyCode::KeyH, "stone | 1000 g");
    assert!(
        work_speed_blocker(&scene).is_none(),
        "{:?}",
        work_speed_blocker(&scene)
    );
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    let snapshot = |state: &deep_hearth::AppState, registries: &deep_hearth::Registries| {
        serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap()
    };
    let mut replay =
        serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&scene.state, &scene.registries))
            .unwrap()
            .into_state(&scene.registries)
            .unwrap();
    let before = scene.state.control_tick();
    live.advance(&mut scene, &mut camera, &keys, 0.051, false)
        .unwrap();
    assert_eq!(scene.state.control_tick(), before);
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap();
    assert!(live.accelerated_work(), "{}", live.notice);
    assert_eq!(scene.state.control_tick().value(), before.value() + 20);
    for _ in 0..20 {
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        snapshot(&scene.state, &scene.registries),
        snapshot(&replay, &scene.registries)
    );

    // Release immediately returns to ordinary ticks while the same job runs.
    let before = scene.state.control_tick();
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.051, true)
        .unwrap();
    assert!(!live.accelerated_work());
    assert_eq!(scene.state.control_tick().value(), before.value() + 1);
    let _ = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut replay,
        PlayerDirectControlInput::NEUTRAL,
    )
    .unwrap();
    assert_eq!(
        snapshot(&scene.state, &scene.registries),
        snapshot(&replay, &scene.registries)
    );

    for _ in 0..12_000 {
        if replay.player_work().active().is_none() {
            break;
        }
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert!(replay.player_work().active().is_none());
    for _ in 0..100 {
        if scene.state.player_work().active().is_none() {
            break;
        }
        live.advance(&mut scene, &mut camera, &keys, 0.25, true)
            .unwrap();
    }
    assert!(
        scene.state.player_work().active().is_none(),
        "{}",
        live.notice
    );
    assert!(!live.accelerated_work());
    assert_eq!(
        snapshot(&scene.state, &scene.registries),
        snapshot(&replay, &scene.registries),
        "accelerated control must stop exactly at the same completion"
    );
    assert!(live.completion(&scene).unwrap().contains("Gathered"));
    assert!(live.notice.contains("Release V"), "{}", live.notice);
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_garden_harvest_and_transplant_use_live_owner_actions() {
    use deep_hearth::spatial::VoxelCoord;
    use deep_hearth::surface::player_shrub_plots;
    let mut scene = opening_scene("garden");
    let mut live = Live::default();
    for _ in 0..11 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    walk_cell(&mut scene, 0, -1_000_000);
    let origin = VoxelCoord::new(19, 2, 7);
    assert_eq!(scene.state.logistics().player().unwrap().position(), origin);
    live.key(&mut scene, KeyCode::KeyJ);
    assert_eq!(live.menu(), Some(Menu::Garden));
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("harvest first"))
    );
    live.close_menu();
    for _ in 0..5 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "wild nuts");
        finish_work(&mut scene);
    }
    let plots = player_shrub_plots(&scene.registries, &scene.state);
    assert!(
        plots
            .iter()
            .any(|plot| plot.position == origin && !plot.ripe)
    );
    walk_cell(&mut scene, 0, 1_000_000);
    live.key(&mut scene, KeyCode::KeyJ);
    let rows = crafting::rows(&scene, Menu::Garden);
    let index = rows
        .iter()
        .position(|row| row.label.starts_with("Move N > W") && row.label.ends_with("ready"))
        .expect("ready garden move");
    assert!(
        rows[index].label.contains("soil ") && rows[index].label.contains("seepage "),
        "{}",
        rows[index].label
    );
    let plot = player_shrub_plots(&scene.registries, &scene.state)
        .into_iter()
        .find(|plot| plot.position == origin)
        .unwrap();
    let forecast = plot
        .forecast
        .expect("opening nut shrub has a viable recovery forecast");
    assert!(rows.iter().any(|row| row.label.contains(&format!(
        "yield estimate ~{:.3} g | dry {:.3} g | water {:.3} ml",
        forecast.total_crop.milligrams() as f64 / 1000.0,
        forecast.dry_crop.milligrams() as f64 / 1000.0,
        forecast.water_uptake.microliters() as f64 / 1000.0
    ))));
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(live.menu(), Some(Menu::Garden));
    let plots = player_shrub_plots(&scene.registries, &scene.state);
    assert!(!plots.iter().any(|plot| plot.position == origin));
    assert!(
        plots.iter().any(
            |plot| plot.position == VoxelCoord::new(18, 2, 8) && plot.transplanted_at.is_some()
        )
    );
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("(moved)") && row.contains("recover"))
    );
    // walk_cell bypasses the live renderer; synchronize the neighborhood before
    // comparing watch snapshots so deferred chunk generation is not attributed
    // to the watch or to paused simulation.
    scene.refresh_live().unwrap();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    let before = snapshot(&scene);
    let moved = plots
        .iter()
        .find(|plot| plot.position == VoxelCoord::new(18, 2, 8))
        .unwrap();
    assert!(moved.can_watch());
    let rows = crafting::rows(&scene, Menu::Garden);
    let watch = rows
        .iter()
        .find(|row| row.crop_watch_target() == Some((moved.resource, moved.position)))
        .unwrap();
    assert!(watch.execute(&mut scene).is_err());
    assert!(snapshot(&scene) == before, "direct execution changed state");
    // The former position cannot resolve the moved plot by its stable ID.
    assert!(
        deep_hearth::surface::player_shrub_plot(
            &scene.registries,
            &scene.state,
            moved.resource,
            origin
        )
        .is_none()
    );
    select_menu_row(&mut live, &mut scene, "Watch crop W wild nuts");
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.watch_label(&scene).unwrap().contains("wild nuts"));
    assert!(snapshot(&scene) == before, "arming changed state");
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::from([KeyCode::KeyV]);
    live.advance(&mut scene, &mut camera, &keys, 0.25, false)
        .unwrap();
    assert!(snapshot(&scene) == before, "paused watch changed state");
    live.advance(&mut scene, &mut camera, &keys, 0.25, true)
        .unwrap();
    assert!(live.accelerated_work());
    assert!(scene.state.player_work().active().is_none());
    assert_ne!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyJ);
    assert!(live.watch_label(&scene).is_none());
    assert!(live.menu_open());
}

#[test]
fn graphical_garden_relocates_a_natural_juvenile_without_matter_change() {
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::SaveEnvelope;
    use deep_hearth::spatial::{VoxelCoord, WorldPoint};

    let mut scene = Scene::generate(&Options {
        play: true,
        seed: 45,
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    // Replayed from the actual seed-45 text-play route: the third west
    // step is a one-metre ledge, followed by a one-metre descent.
    for (target, jump, cap) in [
        (VoxelCoord::new(157, -9, 76), false, 300_000),
        (VoxelCoord::new(156, -9, 76), false, 300_000),
        (VoxelCoord::new(155, -8, 76), true, 300_000),
        (VoxelCoord::new(155, -9, 75), false, 150_000),
        (VoxelCoord::new(155, -9, 74), false, 300_000),
    ] {
        let center = WorldPoint::centered_on_voxel_floor(target).unwrap();
        for tick in 0..240 {
            let body = scene.state.logistics().player().unwrap().body();
            let foot = body.foot_position();
            let dx = center.x_nanometers() - foot.x_nanometers();
            let dz = center.z_nanometers() - foot.z_nanometers();
            if dx.abs() <= 30_000_000
                && dz.abs() <= 30_000_000
                && body.horizontal_velocity() == HorizontalVelocity::ZERO
                && body.vertical_velocity().nanometers_per_second() == 0
                && player_body_is_grounded(&scene.registries, &scene.state)
            {
                break;
            }
            let cap = if jump && tick < 12 { 650_000 } else { cap };
            let component = |delta: i64| {
                if delta.abs() <= 30_000_000 {
                    0
                } else {
                    (delta / 1_000).clamp(-cap, cap) as i32
                }
            };
            let horizontal = HorizontalControlInput::new(component(dx), component(dz)).unwrap();
            let input = PlayerControlInput::new(horizontal).with_jump(jump && tick == 0);
            let _ = advance_control_tick_with_direct_input(
                &scene.registries,
                &mut scene.state,
                PlayerDirectControlInput::new(input),
            )
            .unwrap();
        }
        assert_eq!(scene.state.logistics().player().unwrap().position(), target);
    }
    assert_eq!(
        scene.state.logistics().player().unwrap().position(),
        VoxelCoord::new(155, -9, 74)
    );
    let from = VoxelCoord::new(155, -9, 73);
    let to = VoxelCoord::new(154, -9, 74);
    let tree = *scene.state.world().tree_at(from).unwrap();
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyJ);
    let labels = menu_labels(&live, &scene);
    let blocked = labels
        .iter()
        .position(|row| {
            row.starts_with("Move N > E |") && row.contains("juvenile") && row.contains("blocked")
        })
        .unwrap_or_else(|| panic!("missing blocked tree move: {labels:?}"));
    for _ in 0..blocked {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(snapshot(&scene), before);
    let ready = labels
        .iter()
        .position(|row| {
            row.starts_with("Move N > W |") && row.contains("juvenile") && row.ends_with("ready")
        })
        .unwrap_or_else(|| panic!("missing ready tree move: {labels:?}"));
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyJ);
    for _ in 0..ready {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(live.menu(), Some(Menu::Garden));
    assert!(
        live.notice.contains("Transplanted living juvenile tree"),
        "{}",
        live.notice
    );
    assert!(scene.state.world().tree_at(from).is_none());
    let relocated = scene.state.world().tree_at(to).unwrap();
    assert_eq!(relocated.origin_root(), tree.origin_root());
    assert_eq!(relocated.sprouted_at(), tree.sprouted_at());
    assert_eq!(
        relocated.wood_at(scene.state.tick()),
        tree.wood_at(scene.state.tick())
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_structure_menu_recovers_a_member_built_from_gathered_timber() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    use deep_hearth::logistics::{
        PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, validate_allocate_player_ground_stockpile,
        validate_quick_move_player_stack,
    };
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::spatial::VoxelCoord;
    let mut scene = opening_scene("structures");
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyN);
    assert_eq!(live.menu(), Some(Menu::Structures));
    let labels = menu_labels(&live, &scene);
    assert_eq!(labels.len(), 2, "{labels:?}");
    assert!(
        labels[0].contains("level face contacts join bends/branches"),
        "{labels:?}"
    );
    assert!(labels[1].contains("three stacked posts"), "{labels:?}");
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(snapshot(&scene), before);
    assert!(live.menu_open());
    live.key(&mut scene, KeyCode::ArrowDown);
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(snapshot(&scene), before);
    assert!(live.menu_open());
    live.close_menu();
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
    finish_work(&mut scene);
    live.key(&mut scene, KeyCode::KeyN);
    live.key(&mut scene, KeyCode::KeyB);
    live.close_menu();
    let ground = validate_allocate_player_ground_stockpile(
        &scene.registries,
        &scene.state,
        PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
    )
    .unwrap()
    .commit(&mut scene.state)
    .unwrap();
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inventory.carried().stockpile();
    let stack = inventory
        .carried()
        .stacks()
        .iter()
        .find(|stack| stack.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
        .unwrap();
    let before = calculate_matter_accounting(&scene.state).unwrap().total();
    let _ = validate_quick_move_player_stack(&scene.registries, &scene.state, stack, ground)
        .unwrap()
        .commit(&mut scene.state)
        .unwrap();
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        "Build framing E+0 Y+0 S+1",
    );
    assert!(live.notice.contains("from local storage"));
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        deep_hearth::core::quantity::Mass::ZERO
    );
    finish_work(&mut scene);
    let id = scene.state.structures().elements().next().unwrap().id();
    assert_eq!(
        scene
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .bounds()
            .min(),
        VoxelCoord::new(10, 2, 10)
    );
    live.key(&mut scene, KeyCode::KeyN);
    live.key(&mut scene, KeyCode::KeyB);
    let rows = menu_labels(&live, &scene);
    let index = rows
        .iter()
        .position(|row| {
            row.starts_with(&format!("Dismantle #{}", id.value()))
                && row.contains(&format!("> #{}", ground.value()))
                && row.ends_with("ready")
        })
        .unwrap_or_else(|| panic!("missing local salvage: {rows:?}"));
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("into storage"));
    finish_work(&mut scene);
    assert!(scene.state.structures().get_element(id).is_none());
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        deep_hearth::core::quantity::Mass::from_milligrams(5_000_000)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        deep_hearth::core::quantity::Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        before
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_terrain_span_bridges_the_natural_depression() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::spatial::VoxelCoord;
    let mut scene = opening_scene_at("terrain-span", 80705, VoxelCoord::new(8, -1, 8));
    let mut live = Live::default();
    walk_cell(&mut scene, 0, 1_000_000);
    walk_cell(&mut scene, 0, 1_000_000);
    walk_cell(&mut scene, -1_000_000, 0);
    for _ in 0..9 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
        choose(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
        finish_work(&mut scene);
    }
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, -1_000_000, 0);
    assert_eq!(
        scene.state.logistics().player().unwrap().position(),
        VoxelCoord::new(6, -1, 11)
    );
    let total = calculate_matter_accounting(&scene.state).unwrap().total();
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        "Build timber terrain span east-west E-1 Y-1 S+0",
    );
    finish_work(&mut scene);
    let member = scene.state.structures().elements().next().unwrap();
    let id = member.id();
    let position = member.bounds().min();
    assert_eq!(position, VoxelCoord::new(5, -2, 11));
    assert_eq!(
        member.terrain_span_kind(),
        Some(BasicStructuralMember::SpanX)
    );
    assert_eq!(
        member.lifecycle(),
        deep_hearth::structural::StructuralLifecycle::Active
    );
    assert_eq!(member.embodied_mass().milligrams(), 6_500_000);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_TERRAIN_SPAN_SCREENSHOT") {
        let _ = scene.refresh_live().unwrap();
        let aim =
            deep_hearth::world::aim_player_at_voxel(&scene.registries, &scene.state, position)
                .unwrap();
        let x = aim.x_parts_per_million() as f32;
        let y = aim.y_parts_per_million() as f32;
        let z = aim.z_parts_per_million() as f32;
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: x.atan2(z),
            pitch: y.atan2(x.hypot(z)),
        };
        geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, -1_000_000, 0);
    assert_eq!(
        scene.state.logistics().player().unwrap().position(),
        VoxelCoord::new(4, -1, 11)
    );
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        &format!("Dismantle #{}", id.value()),
    );
    finish_work(&mut scene);
    assert!(scene.state.structures().elements().next().is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_structure_menu_builds_grounded_panel_and_walls_from_carried_boards() {
    use deep_hearth::content::{FORM_BOARD, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::spatial::VoxelCoord;
    use deep_hearth::structural::StructuralLifecycle;

    let mut scene = opening_scene("grounded-panel");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    choose(&mut live, &mut scene, KeyCode::KeyH, "stone");
    finish_work(&mut scene);
    choose(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    finish_work(&mut scene);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    let commodity = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    for _ in 0..12 {
        if scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(commodity)
            >= Mass::from_milligrams(6_500_000)
        {
            break;
        }
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
        choose(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
        finish_work(&mut scene);
    }
    let before = calculate_matter_accounting(&scene.state).unwrap().total();
    let mass = scene
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(commodity);
    assert!(mass >= Mass::from_milligrams(6_500_000));
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        "Build panel E+0 Y+0 S+1 from P:",
    );
    assert!(live.notice.contains("from pack"), "{}", live.notice);
    finish_work(&mut scene);
    let member = scene.state.structures().elements().next().unwrap();
    let id = member.id();
    assert!(member.is_grounded());
    assert_eq!(member.bounds().min(), VoxelCoord::new(10, 2, 10));
    assert_eq!(member.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(member.embodied_mass(), Mass::from_milligrams(6_500_000));
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(commodity),
        mass.checked_sub(Mass::from_milligrams(6_500_000)).unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        before
    );
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        &format!("Dismantle #{}", id.value()),
    );
    finish_work(&mut scene);
    assert!(scene.state.structures().get_element(id).is_none());
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(commodity),
        mass
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        before
    );
    exercise_graphical_wall_sections(&mut live, &mut scene, before);
    exercise_graphical_timber_gate(&mut live, &mut scene, before);
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

fn exercise_graphical_timber_gate(
    live: &mut Live,
    scene: &mut Scene,
    matter: deep_hearth::core::quantity::AggregateMass,
) {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    let bank = scene.state.logistics().player().unwrap().position();
    choose(
        live,
        scene,
        KeyCode::KeyN,
        "Build timber gate east-west E+0 Y+0 S+1 from P:",
    );
    finish_work(scene);
    let member = scene.state.structures().elements().next().unwrap();
    let id = member.id();
    let target = member.bounds().min();
    assert_eq!(
        member.timber_gate_kind(),
        Some(BasicStructuralMember::GateX)
    );
    assert_eq!(member.embodied_mass().milligrams(), 6_435_000);
    assert!(!member.timber_gate_open());
    for _ in 0..20 {
        step(scene, 0, 1_000_000);
    }
    for _ in 0..10 {
        step(scene, 0, 0);
    }
    assert_eq!(scene.state.logistics().player().unwrap().position(), bank);
    let clock = scene.state.control_tick();
    live.key(scene, KeyCode::KeyN);
    select_menu_row(live, scene, &format!("Open timber gate #{}", id.value()));
    assert!(live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("opened"), "{}", live.notice);
    assert_eq!(scene.state.control_tick(), clock);
    assert!(
        scene
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .timber_gate_open()
    );
    live.close_menu();
    if let Some(path) = std::env::var_os("DEEP_HEARTH_TIMBER_GATE_SCREENSHOT") {
        let _ = scene.refresh_live().unwrap();
        let aim = deep_hearth::world::aim_player_at_voxel(&scene.registries, &scene.state, target)
            .unwrap();
        let x = aim.x_parts_per_million() as f32;
        let y = aim.y_parts_per_million() as f32;
        let z = aim.z_parts_per_million() as f32;
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: x.atan2(z),
            pitch: y.atan2(x.hypot(z)),
        };
        geology_menu_tests::capture_structural_scene(
            scene,
            live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    walk_cell(scene, 0, 1_000_000);
    assert_eq!(scene.state.logistics().player().unwrap().position(), target);
    assert!(
        deep_hearth::structural::validate_timber_gate_change(
            &scene.registries,
            &scene.state,
            id,
            false
        )
        .is_err()
    );
    // Return to the original bank and clear the complete swept cell.
    walk_cell(scene, 0, -1_000_000);
    for _ in 0..20 {
        let foot = scene
            .state
            .logistics()
            .player()
            .unwrap()
            .body()
            .foot_position();
        if foot.z_nanometers() <= target.z() * 1_000_000_000 - 350_000_000 {
            break;
        }
        step(scene, 0, -1_000_000);
    }
    for _ in 0..10 {
        step(scene, 0, 0);
    }
    let clock = scene.state.control_tick();
    live.key(scene, KeyCode::KeyN);
    select_menu_row(live, scene, &format!("Close timber gate #{}", id.value()));
    assert!(live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("closed"), "{}", live.notice);
    assert_eq!(scene.state.control_tick(), clock);
    assert!(
        !scene
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .timber_gate_open()
    );
    live.close_menu();
    choose(
        live,
        scene,
        KeyCode::KeyN,
        &format!("Dismantle #{}", id.value()),
    );
    finish_work(scene);
    assert!(scene.state.structures().get_element(id).is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
}

fn exercise_graphical_wall_sections(
    live: &mut Live,
    scene: &mut Scene,
    before: deep_hearth::core::quantity::AggregateMass,
) {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::StructuralLifecycle;
    for kind in [BasicStructuralMember::WallX, BasicStructuralMember::WallZ] {
        choose(
            live,
            scene,
            KeyCode::KeyN,
            &format!("Build {} E+0 Y+0 S+1 from P:", kind.name()),
        );
        finish_work(scene);
        let member = scene.state.structures().elements().next().unwrap();
        let id = member.id();
        let position = member.bounds().min();
        assert_eq!(member.wall_kind(), Some(kind));
        assert_eq!(member.lifecycle(), StructuralLifecycle::Active);
        assert_eq!(member.embodied_mass().milligrams(), 6_500_000);
        assert!(!member.geometry().covers_horizontal_footprint());
        assert_eq!(
            calculate_matter_accounting(&scene.state).unwrap().total(),
            before
        );
        if kind == BasicStructuralMember::WallX
            && let Some(path) = std::env::var_os("DEEP_HEARTH_WALL_SCREENSHOT")
        {
            let _ = scene.refresh_live().unwrap();
            let aim =
                deep_hearth::world::aim_player_at_voxel(&scene.registries, &scene.state, position)
                    .unwrap();
            let x = aim.x_parts_per_million() as f32;
            let y = aim.y_parts_per_million() as f32;
            let z = aim.z_parts_per_million() as f32;
            let camera = Camera {
                position: Vec3::from_array(scene.spawn_eye()),
                yaw: x.atan2(z),
                pitch: y.atan2(x.hypot(z)),
            };
            geology_menu_tests::capture_structural_scene(
                scene,
                live,
                &camera,
                std::path::Path::new(&path),
            );
        }
        choose(
            live,
            scene,
            KeyCode::KeyN,
            &format!("Dismantle #{}", id.value()),
        );
        finish_work(scene);
        assert!(scene.state.structures().get_element(id).is_none());
        assert_eq!(
            calculate_matter_accounting(&scene.state).unwrap().total(),
            before
        );
    }
}

#[test]
fn graphical_structure_menu_guides_shortfalls_and_builds_overhead_cover() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::SaveEnvelope;

    let mut scene = opening_scene("roof-menu");
    let mut live = Live::default();
    for _ in 0..2 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
    finish_work(&mut scene);
    let snapshot = |scene: &Scene| {
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
    };
    let before = snapshot(&scene);
    let labels: Vec<_> = crate::crafting::rows(&scene, Menu::Structures)
        .into_iter()
        .map(|row| row.label)
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.contains("framing: need 3250 g | have 1000 g")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("three stacked posts")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.starts_with("Build framing")),
        "{labels:?}"
    );
    assert_eq!(snapshot(&scene), before);

    for _ in 0..9 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
    }
    for height in 0..3 {
        choose(
            &mut live,
            &mut scene,
            KeyCode::KeyN,
            &format!("Build framing E+0 Y+{height} S+1"),
        );
        finish_work(&mut scene);
    }
    for _ in 0..9 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
        choose(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
        finish_work(&mut scene);
    }
    let before = snapshot(&scene);
    let labels: Vec<_> = crate::crafting::rows(&scene, Menu::Structures)
        .into_iter()
        .map(|row| row.label)
        .collect();
    assert!(
        labels
            .iter()
            .any(|label| label.starts_with("Build panel E+0 Y+2 S+0")
                && label.contains("roof here on completion")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("panel away from body")),
        "{labels:?}"
    );
    assert_eq!(snapshot(&scene), before);
    let total = calculate_matter_accounting(&scene.state).unwrap().total();
    assert_eq!(
        assess_player_overhead_cover(&scene.registries, &scene.state),
        Some(PlayerOverheadCoverAssessment::Open)
    );
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        "roof here on completion",
    );
    assert_eq!(
        assess_player_overhead_cover(&scene.registries, &scene.state),
        Some(PlayerOverheadCoverAssessment::Open)
    );
    finish_work(&mut scene);
    assert_eq!(
        assess_player_overhead_cover(&scene.registries, &scene.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_TIMBER_SHELTER_SCREENSHOT") {
        let _ = scene.refresh_live().unwrap();
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: 0.0,
            pitch: 0.15,
        };
        geology_menu_tests::capture_structural_scene(
            &scene,
            &live,
            &camera,
            std::path::Path::new(&path),
        );
    }
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_structure_menu_deliberately_collapses_a_built_load_path() {
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::SaveEnvelope;
    use deep_hearth::structural::StructuralLifecycle;

    let mut scene = opening_scene("collapse-framing");
    let mut live = Live::default();
    for _ in 0..2 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..2 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
        finish_work(&mut scene);
    }
    for height in 0..3 {
        choose(
            &mut live,
            &mut scene,
            KeyCode::KeyN,
            &format!("Build framing E+0 Y+{height} S+1"),
        );
        finish_work(&mut scene);
    }
    let ids: Vec<_> = scene
        .state
        .structures()
        .elements()
        .map(|member| member.id())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(
        scene
            .state
            .structures()
            .elements()
            .all(|member| member.lifecycle() == StructuralLifecycle::Active)
    );
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    live.key(&mut scene, KeyCode::KeyN);
    live.key(&mut scene, KeyCode::KeyB);
    let labels = menu_labels(&live, &scene);
    let expected = format!(
        "Collapse member #{} from member #{} | WARNING:",
        ids[1].value(),
        ids[0].value()
    );
    let index = labels
        .iter()
        .position(|label| label.starts_with(&expected))
        .unwrap_or_else(|| panic!("missing collapse: {labels:?}"));
    for failed in &ids[1..] {
        assert!(
            labels[index].contains(&format!("fail #{}", failed.value())),
            "{labels:?}"
        );
    }
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    if let Some(path) = std::env::var_os("DEEP_HEARTH_COLLAPSE_SCREENSHOT") {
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
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.menu_open(), "{}", live.notice);
    assert!(live.notice.contains("WARNING:"), "{}", live.notice);
    live.close_menu();
    assert_eq!(
        scene
            .state
            .structures()
            .get_element(ids[0])
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Active
    );
    for id in &ids[1..] {
        assert_eq!(
            scene
                .state
                .structures()
                .get_element(*id)
                .unwrap()
                .lifecycle(),
            StructuralLifecycle::Failed
        );
    }
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    for id in ids.iter().rev() {
        choose(
            &mut live,
            &mut scene,
            KeyCode::KeyN,
            &format!("Dismantle #{}", id.value()),
        );
        finish_work(&mut scene);
    }
    assert_eq!(scene.state.structures().elements().count(), 0);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_structure_menu_mounts_and_unmounts_storage() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    use deep_hearth::core::quantity::{Force, Mass};
    use deep_hearth::logistics::{
        PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, validate_allocate_player_ground_stockpile,
        validate_quick_move_player_stack,
    };
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::{StructuralLoadKind, calculate_weight_force_ceiling};

    let mut scene = opening_scene("mount-storage");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "timber log | 5000 g");
    finish_work(&mut scene);
    live.key(&mut scene, KeyCode::KeyN);
    live.key(&mut scene, KeyCode::KeyB);
    live.close_menu();
    let allocate = |scene: &mut Scene| {
        validate_allocate_player_ground_stockpile(
            &scene.registries,
            &scene.state,
            PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
        )
        .unwrap()
        .commit(&mut scene.state)
        .unwrap()
    };
    let source = allocate(&mut scene);
    let commodity = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inventory.carried().stockpile();
    let stack = inventory
        .carried()
        .stacks()
        .iter()
        .find(|s| s.commodity() == commodity)
        .unwrap();
    let _ = validate_quick_move_player_stack(&scene.registries, &scene.state, stack, source)
        .unwrap()
        .commit(&mut scene.state)
        .unwrap();
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyN,
        "Build framing E+0 Y+0 S+1",
    );
    finish_work(&mut scene);
    let id = scene.state.structures().elements().next().unwrap().id();
    let before = calculate_matter_accounting(&scene.state).unwrap().total();
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let stack = inventory
        .local_containers()
        .iter()
        .find(|p| p.stockpile() == source)
        .unwrap()
        .stacks()
        .iter()
        .find(|s| s.commodity() == commodity)
        .unwrap();
    let _ = validate_quick_move_player_stack(&scene.registries, &scene.state, stack, pack)
        .unwrap()
        .commit(&mut scene.state)
        .unwrap();
    walk_cell(&mut scene, 0, 1_000_000);
    let storage = allocate(&mut scene);
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let stack = inventory
        .carried()
        .stacks()
        .iter()
        .find(|s| s.commodity() == commodity)
        .unwrap();
    let _ = validate_quick_move_player_stack(&scene.registries, &scene.state, stack, storage)
        .unwrap()
        .commit(&mut scene.state)
        .unwrap();
    let load = |scene: &Scene| {
        scene
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .load(StructuralLoadKind::StoredMatter)
    };
    for verb in ["Mount", "Unmount"] {
        live.key(&mut scene, KeyCode::KeyN);
        let rows = menu_labels(&live, &scene);
        let label = format!("{verb} storage #{}", storage.value());
        let index = rows
            .iter()
            .position(|row| row.starts_with(&label) && row.ends_with("ready"))
            .unwrap_or_else(|| panic!("missing {label}: {rows:?}"));
        for _ in 0..index {
            live.key(&mut scene, KeyCode::ArrowDown);
        }
        live.key(&mut scene, KeyCode::Enter);
        assert!(live.menu_open(), "{}", live.notice);
        assert!(live.notice.contains("Completed:"), "{}", live.notice);
        let mounted = verb == "Mount";
        assert_eq!(
            scene
                .state
                .inventory()
                .get_stockpile(storage)
                .unwrap()
                .supported_by(),
            mounted.then_some(id)
        );
        let expected = if mounted {
            calculate_weight_force_ceiling(
                Mass::from_milligrams(1_750_000),
                scene.registries.core().gravity(),
            )
        } else {
            Force::ZERO
        };
        assert_eq!(load(&scene), expected);
        live.close_menu();
    }
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        before
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_ground_designation_reuses_local_custody() {
    use deep_hearth::logistics::{
        PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, player_open_ground_stockpile,
    };
    use deep_hearth::matter::calculate_matter_accounting;
    let mut scene = opening_scene("ground");
    let before = calculate_matter_accounting(&scene.state).unwrap().total();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyT);
    let rows = menu_labels(&live, &scene);
    let index = rows
        .iter()
        .position(|row| row.contains("Designate open ground"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.menu_open(), "{}", live.notice);
    let id = player_open_ground_stockpile(&scene.state).unwrap();
    let record = scene.state.inventory().get_stockpile(id).unwrap();
    assert_eq!(record.capacity(), PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY);
    assert!(record.enclosure().is_none());
    let labels = menu_labels(&live, &scene);
    assert!(labels.iter().any(|row| row.contains("open pile")));
    assert!(
        !labels
            .iter()
            .any(|row| row.contains("Designate open ground"))
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        before
    );
}

#[test]
fn graphical_storage_gathers_stone_directly_into_local_ground() {
    use deep_hearth::content::{FORM_LUMP, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut scene = opening_scene("gather-to-ground");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    let total = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(&mut scene, KeyCode::KeyT);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|label| label.starts_with("Designate open ground") && label.ends_with("ready"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    live.key(&mut scene, KeyCode::Home);
    let prefix = format!("Gather stone to #{}", ground.value());
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|label| label.starts_with(&prefix))
        .expect("direct staging row");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(&mut live, &mut scene, "1234.567");
    assert!(!live.menu_open(), "{}", live.notice);
    let mass = Mass::from_milligrams(1_234_567);
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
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
            .get_stockpile(ground)
            .unwrap()
            .reserved_inbound(),
        mass
    );
    finish_work(&mut scene);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(stone),
        mass
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .reserved_inbound(),
        Mass::ZERO
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(stone),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        total
    );
}

#[test]
fn graphical_storage_encloses_staged_material_without_replacing_ground_pile() {
    use deep_hearth::content::{
        FORM_CHIP, FORM_ROUGH_BOX_BODY, MATERIAL_WOOD, STORAGE_ROUGH_TIMBER_FIELD_BOX,
    };
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;

    let mut scene = opening_scene("enclose");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..2 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
        choose(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
        finish_work(&mut scene);
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "assemble rough timber field box body",
    );
    finish_work(&mut scene);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(&mut scene, KeyCode::KeyT);
    live.key(&mut scene, KeyCode::KeyB);
    let select = |live: &mut Live, scene: &mut Scene, prefix: &str, suffix: &str| {
        let rows = menu_labels(live, scene);
        let index = rows
            .iter()
            .position(|row| row.starts_with(prefix) && row.contains(suffix))
            .unwrap_or_else(|| panic!("missing {prefix} {suffix}: {rows:?}"));
        for _ in 0..index {
            live.key(scene, KeyCode::ArrowDown);
        }
        live.key(scene, KeyCode::Enter);
        assert!(live.menu_open(), "{}", live.notice);
    };
    select(&mut live, &mut scene, "Designate open ground", "ready");
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    select(&mut live, &mut scene, "Store pack", "wood chips");
    select(
        &mut live,
        &mut scene,
        "Store pack",
        "rough timber field box body",
    );
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let body = CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY);
    let record = scene.state.inventory().get_stockpile(ground).unwrap();
    let contents = record.get_mass(chips);
    assert!(contents > Mass::ZERO);
    assert!(record.get_mass(body) > Mass::ZERO);
    // Compare placement and in-place construction from the same staged matter.
    let checkpoint = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &scene.registries,
        &scene.state,
    ))
    .unwrap();
    let placement = format!("Place rough timber field box from #{}", ground.value());
    let stale_placement = crafting::rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with(&placement))
        .unwrap();
    select(&mut live, &mut scene, &placement, "ready");
    let view = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let placed = view
        .local_containers()
        .iter()
        .find(|pile| pile.storage_definition() == Some(STORAGE_ROUGH_TIMBER_FIELD_BOX))
        .unwrap();
    assert_ne!(placed.stockpile(), ground);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(chips),
        contents
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(body),
        Mass::ZERO
    );
    assert!(stale_placement.execute(&mut scene).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    scene.state =
        serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&scene.registries)
            .unwrap();
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyT);
    let label = format!(
        "Enclose #{}: rough timber field box from #{}",
        ground.value(),
        ground.value()
    );
    let stale = crafting::rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with(&label))
        .unwrap();
    select(&mut live, &mut scene, &label, "ready");
    let record = scene.state.inventory().get_stockpile(ground).unwrap();
    assert_eq!(
        record.enclosure().unwrap().definition(),
        STORAGE_ROUGH_TIMBER_FIELD_BOX
    );
    assert_eq!(record.get_mass(chips), contents);
    assert_eq!(record.get_mass(body), Mass::ZERO);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&scene.registries, &scene.state),
        Ok(())
    );
}

#[test]
fn graphical_storage_round_trip_and_recovery_from_gathered_materials() {
    use deep_hearth::content::{FORM_CHIP, FORM_ROUGH_BOX_BODY, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;

    fn select(live: &mut Live, scene: &mut Scene, predicate: impl Fn(&str) -> bool) {
        let rows = menu_labels(live, scene);
        let index = rows
            .iter()
            .position(|row| predicate(row))
            .unwrap_or_else(|| panic!("missing storage choice: {rows:?}"));
        for _ in 0..index {
            live.key(scene, KeyCode::ArrowDown);
        }
        live.key(scene, KeyCode::Enter);
    }

    let mut scene = opening_scene("storage");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..2 {
        choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
        finish_work(&mut scene);
        choose(&mut live, &mut scene, KeyCode::KeyF, "shape timber boards");
        finish_work(&mut scene);
    }
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "assemble rough timber field box body",
    );
    finish_work(&mut scene);
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(&mut scene, KeyCode::KeyT);
    live.key(&mut scene, KeyCode::KeyB);
    assert_eq!(live.menu(), Some(Menu::Storage));
    select(&mut live, &mut scene, |row| {
        row.starts_with("Place rough timber field box")
    });
    assert!(live.menu_open(), "{}", live.notice);
    let view = project_player_inventory(&scene.registries, &scene.state).unwrap();
    assert!(
        !view.local_containers().is_empty(),
        "{}: {:?}",
        live.notice,
        menu_labels(&live, &scene)
    );
    let container = view.local_containers()[0].stockpile();
    let pack = view.carried().stockpile();
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let body = CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY);
    let mass = scene
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(chips);
    assert!(mass > Mass::ZERO);
    let stale = crafting::rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with("Store") && row.label.contains("wood chips"))
        .expect("chip transfer row");
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("Store") && row.contains("wood chips"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before_exact = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &scene.registries,
        &scene.state,
    ))
    .unwrap();
    live.key(&mut scene, KeyCode::KeyX);
    for key in [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Period,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Enter,
    ] {
        live.key(&mut scene, key);
    }
    assert!(live.notice.contains("three decimal places"));
    assert_eq!(
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state
        ))
        .unwrap(),
        before_exact
    );
    live.key(&mut scene, KeyCode::Backspace);
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(live.notice, "Moved 12.345 g wood chips");
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(container)
            .unwrap()
            .get_mass(chips),
        Mass::from_milligrams(12_345)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(chips),
        mass.checked_sub(Mass::from_milligrams(12_345)).unwrap()
    );
    let partial = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &scene.registries,
        &scene.state,
    ))
    .unwrap();
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state
        ))
        .unwrap(),
        partial
    );
    scene.state = serde_json::from_slice::<deep_hearth::persistence::LoadedSaveEnvelope>(&partial)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    select(&mut live, &mut scene, |row| {
        row.starts_with("Store") && row.contains("wood chips")
    });
    assert!(live.menu_open(), "{}", live.notice);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(container)
            .unwrap()
            .get_mass(chips),
        mass
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(chips),
        Mass::ZERO
    );
    use deep_hearth::persistence::SaveEnvelope;
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
    select(&mut live, &mut scene, |row| {
        row.starts_with("Designate open ground")
    });
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let ground = inventory
        .local_containers()
        .iter()
        .find(|pile| pile.stockpile() != container)
        .unwrap()
        .stockpile();
    select(&mut live, &mut scene, |row| {
        row.starts_with(&format!(
            "Move #{}:1 to #{}:",
            container.value(),
            ground.value()
        ))
    });
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(chips),
        mass
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(chips),
        Mass::ZERO
    );
    select(&mut live, &mut scene, |row| {
        row.starts_with(&format!(
            "Move #{}:1 to #{}:",
            ground.value(),
            container.value()
        ))
    });
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(container)
            .unwrap()
            .get_mass(chips),
        mass
    );
    select(&mut live, &mut scene, |row| {
        row.starts_with("Take") && row.contains("wood chips")
    });
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(chips),
        mass
    );
    live.key(&mut scene, KeyCode::KeyB);
    select(&mut live, &mut scene, |row| row.starts_with("Dismantle"));
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    assert!(
        scene
            .state
            .inventory()
            .get_stockpile(container)
            .unwrap()
            .enclosure()
            .is_none()
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(body),
        Mass::from_milligrams(1_600_000)
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
}

#[test]
fn graphical_menus_gather_craft_assemble_and_bind_real_opening_materials() {
    let mut scene = opening_scene("craft");
    let mut live = Live::default();

    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
    let start = crate::feedback::work(&scene).unwrap();
    assert_eq!(start.label, "Gathering");
    assert_eq!(start.fraction, 0.0);
    step(&mut scene, 0, 0);
    let next = crate::feedback::work(&scene).unwrap();
    assert!(next.fraction > start.fraction && next.fraction < 1.0);
    let mut receipt = None;
    for _ in 0..12_000 {
        let outcome = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut scene.state,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
        if scene.state.player_work().active().is_none() {
            receipt = crate::feedback::completion(&scene, &outcome);
            break;
        }
    }
    assert!(receipt.unwrap().starts_with("Gathered "));
    assert!(crate::feedback::work(&scene).is_none());
    choose(&mut live, &mut scene, KeyCode::KeyF, "handle");
    finish_work(&mut scene);

    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "flint nodule");
    finish_work(&mut scene);
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "knap flint cutting head",
    );
    finish_work(&mut scene);
    choose(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        "hafted flint woodworking knife",
    );

    live.key(&mut scene, KeyCode::KeyE);
    let rows = menu_labels(&live, &scene);
    let index = rows
        .iter()
        .position(|row| row.contains("Nearby: hafted flint woodworking knife"))
        .expect("assembled knife is accessible locally");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyE);
    let rows = inventory_rows(&scene);
    let index = rows
        .iter()
        .position(|row| !row.local && row.label.contains("hafted flint woodworking knife"))
        .expect("knife is now carried");
    let selection = rows[index].selection;
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(scene.state.logistics().active_selection(), Some(selection));
    use deep_hearth::meshing::HeldAppearance;
    assert_eq!(
        crate::viewmodel::active_appearance(&scene),
        HeldAppearance::Equipment(deep_hearth::content::EQUIPMENT_FLINT_WOODWORKING_KNIFE)
    );
    verify_graphical_pointed_equipment_placement(&mut scene, &mut live, selection);
    // Material quick-access bindings deliberately survive depletion. Render an
    // empty hand when the real carried stock disappears, without clearing the binding.
    let chip = inventory_rows(&scene)
        .into_iter()
        .find_map(|row| match row.selection {
            PlayerActiveSelection::Material(key)
                if key.material() == deep_hearth::content::MATERIAL_FLINT
                    && key.form() == deep_hearth::content::FORM_CHIP =>
            {
                Some(key)
            }
            _ => None,
        })
        .expect("knapping residue is present");
    let material = PlayerActiveSelection::Material(chip);
    validate_set_active_selection(&scene.registries, &scene.state, Some(material))
        .unwrap()
        .commit(&mut scene.state)
        .unwrap();
    assert_eq!(
        crate::viewmodel::active_appearance(&scene),
        HeldAppearance::Material(chip)
    );
    let _ =
        deep_hearth::surface::validate_drop_player_material(&scene.registries, &scene.state, chip)
            .unwrap()
            .commit(&mut scene.state)
            .unwrap();
    assert_eq!(scene.state.logistics().active_selection(), Some(material));
    assert!(!selection_available(&scene, material));
    assert_eq!(
        crate::viewmodel::active_appearance(&scene),
        HeldAppearance::Empty
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

fn verify_graphical_pointed_equipment_placement(
    scene: &mut Scene,
    live: &mut Live,
    selection: PlayerActiveSelection,
) {
    use deep_hearth::logistics::validate_place_carried_equipment;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::spatial::VoxelCoord;
    let PlayerActiveSelection::Equipment(equipment) = selection else {
        panic!("held knife")
    };
    live.close_menu();
    let position = scene.state.logistics().player().unwrap().position();
    let (destination, mut camera) = [(-1, 0), (0, -1), (0, 1), (1, 0)]
        .into_iter()
        .find_map(|(dx, dz)| {
            let ground = VoxelCoord::new(position.x() + dx, position.y() - 1, position.z() + dz);
            let destination = VoxelCoord::new(ground.x(), ground.y() + 1, ground.z());
            let aim =
                deep_hearth::world::aim_player_at_voxel(&scene.registries, &scene.state, ground)
                    .ok()?;
            let camera = Camera {
                position: Vec3::from_array(scene.spawn_eye()),
                yaw: (aim.x_parts_per_million() as f32).atan2(aim.z_parts_per_million() as f32),
                pitch: (aim.y_parts_per_million() as f32 / 1_000_000.0).asin(),
            };
            let plan = validate_place_carried_equipment(
                &scene.registries,
                &scene.state,
                equipment,
                direction(&camera).ok()?,
            )
            .ok()?;
            (plan.destination() == destination).then_some((destination, camera))
        })
        .expect("reachable clear terrain top");
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let before = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap();
    assert!(
        crate::feedback::target(scene, &camera)
            .unwrap()
            .label
            .contains("RMB place equipment")
    );
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        before
    );
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let aim = direction(&camera).unwrap();
    live.mouse(MouseButton::Right, true);
    live.advance(scene, &mut camera, &HashSet::new(), 0.05, true)
        .unwrap();
    let receipt = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut replay,
        PlayerDirectControlInput::NEUTRAL.with_secondary(SecondaryControlIntent::use_active(aim)),
    )
    .unwrap();
    assert_eq!(
        receipt.secondary_action(),
        Some(
            &deep_hearth::simulation::SecondaryActionOutcome::EquipmentPlaced {
                equipment,
                position: destination
            }
        )
    );
    assert!(
        live.notice.starts_with("Placed equipment #"),
        "{}",
        live.notice
    );
    assert_eq!(
        scene
            .state
            .logistics()
            .stationary_equipment_position(equipment),
        Some(destination)
    );
    assert_eq!(scene.state.logistics().active_selection(), None);
    assert_eq!(
        crate::viewmodel::active_appearance(scene),
        deep_hearth::meshing::HeldAppearance::Empty
    );
    // Holding the original placement gesture does not start unrelated gathering.
    live.advance(scene, &mut camera, &HashSet::new(), 0.05, true)
        .unwrap();
    let _ = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut replay,
        PlayerDirectControlInput::NEUTRAL,
    )
    .unwrap();
    live.mouse(MouseButton::Right, false);
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    assert!(
        crate::feedback::target(scene, &camera)
            .unwrap()
            .label
            .contains("empty hand RMB take")
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_EQUIPMENT_PLACEMENT_SCREENSHOT") {
        let daylight = crate::daylight::Daylight::for_scene(scene, scene.day_fraction());
        let hud = crate::hud::Hud::project(scene, &camera, live, true);
        let input = crate::renderer::FrameInput {
            scene,
            camera: &camera,
            daylight: &daylight,
            time_seconds: 0.0,
            frame_index: 0,
            hud: Some(&hud),
            viewmodel: Some(crate::viewmodel::ViewModelInput::new(scene, live, false)),
        };
        crate::capture::render_to_file(
            scene,
            &input,
            (1600, 900),
            std::path::Path::new(&path),
            0,
            true,
        )
        .unwrap();
    }
    let aim = direction(&camera).unwrap();
    live.mouse(MouseButton::Right, true);
    live.advance(scene, &mut camera, &HashSet::new(), 0.05, true)
        .unwrap();
    let receipt = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut replay,
        PlayerDirectControlInput::NEUTRAL.with_secondary(SecondaryControlIntent::use_active(aim)),
    )
    .unwrap();
    assert_eq!(
        receipt.secondary_action(),
        Some(&deep_hearth::simulation::SecondaryActionOutcome::EquipmentPickedUp { equipment })
    );
    assert!(
        live.notice.starts_with("Picked up equipment #"),
        "{}",
        live.notice
    );
    live.advance(scene, &mut camera, &HashSet::new(), 0.05, true)
        .unwrap();
    let _ = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut replay,
        PlayerDirectControlInput::NEUTRAL,
    )
    .unwrap();
    live.mouse(MouseButton::Right, false);
    assert_eq!(
        scene.state.logistics().player().unwrap().position(),
        position
    );
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    assert!(scene.state.logistics().is_equipment_carried(equipment));
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn live_ticks_only_when_captured_and_camera_uses_exact_owner_eye() {
    let options = Options {
        play: true,
        radius: 1,
        ..Options::default()
    };
    let mut scene = Scene::generate(&options).unwrap();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let mut live = Live::default();
    let mut keys = HashSet::new();
    keys.insert(KeyCode::Space);
    let before = scene.state.control_tick();
    assert!(
        live.advance(&mut scene, &mut camera, &keys, 0.2, false)
            .unwrap()
            .is_none()
    );
    assert_eq!(scene.state.control_tick(), before);
    let initial_eye = camera.position;
    live.advance(&mut scene, &mut camera, &keys, 0.11, true)
        .unwrap()
        .unwrap();
    assert_eq!(scene.state.control_tick().value(), before.value() + 2);
    assert_eq!(camera.position, Vec3::from_array(scene.spawn_eye()));
    assert!(camera.position.y > initial_eye.y);
    let slot = PlayerQuickAccessSlot::new(3).unwrap();
    live.key(&mut scene, KeyCode::Digit4);
    keys.clear();
    live.advance(&mut scene, &mut camera, &keys, 0.051, true)
        .unwrap()
        .unwrap();
    assert_eq!(scene.state.logistics().active_quick_access_slot(), slot);
    let paused = scene.state.control_tick();
    live.key(&mut scene, KeyCode::KeyE);
    assert!(live.menu_open());
    assert!(
        live.advance(&mut scene, &mut camera, &keys, 0.2, true)
            .unwrap()
            .is_none()
    );
    assert_eq!(scene.state.control_tick(), paused);
}

#[test]
fn camera_inputs_quantize_to_valid_unit_vectors() {
    let keys = HashSet::from([KeyCode::KeyW, KeyCode::KeyD]);
    for i in -180..180 {
        let camera = Camera {
            position: Vec3::ZERO,
            yaw: (i as f32).to_radians(),
            pitch: 0.7,
        };
        assert!(direction(&camera).is_ok());
        let h = movement(&camera, &keys).unwrap().horizontal();
        let x = i64::from(h.x_ppm());
        let z = i64::from(h.z_ppm());
        assert!(x * x + z * z <= 1_000_000_000_000);
        assert!(x * x + z * z > 990_000_000_000);
    }
}
