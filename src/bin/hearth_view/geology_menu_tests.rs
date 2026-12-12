//! Graphical primitive mining and ore dressing with gathered equipment and actual evidence.

use super::*;
use deep_hearth::content::{FORM_ORE, MATERIAL_COPPER};
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

fn work(live: &mut Live, scene: &mut Scene, key: KeyCode, name: &str) {
    choose(live, scene, key, name);
    finish_work(scene);
}

fn take(live: &mut Live, scene: &mut Scene, name: &str) {
    live.key(scene, KeyCode::KeyE);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with("Nearby:") && row.contains(name))
        .unwrap_or_else(|| panic!("missing {name}: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    assert!(live.notice.starts_with("Took"), "{}", live.notice);
    live.close_menu();
}

fn store_material(live: &mut Live, scene: &mut Scene, material: &str) {
    live.close_menu();
    live.key(scene, KeyCode::KeyT);
    live.key(scene, KeyCode::KeyB);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with("Store pack") && row.contains(material))
        .unwrap_or_else(|| panic!("missing storage choice for {material}: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    assert!(live.menu_open(), "{}", live.notice);
    live.close_menu();
}

fn select(live: &mut Live, scene: &mut Scene, predicate: impl Fn(&str) -> bool) {
    live.close_menu();
    live.key(scene, KeyCode::KeyM);
    live.key(scene, KeyCode::KeyB);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|row| predicate(row) && row.ends_with("ready"))
        .unwrap_or_else(|| panic!("missing ready geology choice: {labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
}

#[test]
fn graphical_mineral_chip_recovery_uses_real_gathered_residue() {
    use deep_hearth::content::{FORM_CHIP, FORM_CRUSHED, MATERIAL_STONE, MATERIAL_WOOD};
    use deep_hearth::logistics::project_player_inventory;
    let mut scene = opening_scene("chip-recovery");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    work(&mut live, &mut scene, KeyCode::KeyH, "stone");
    work(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    work(&mut live, &mut scene, KeyCode::KeyH, "timber log");
    work(&mut live, &mut scene, KeyCode::KeyF, "shape wood handle");
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let pack = inventory.carried().stockpile();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_CHIP);
    let wood = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let index = |key| {
        inventory
            .carried()
            .stacks()
            .iter()
            .position(|stack| stack.commodity() == key)
            .unwrap()
            + 1
    };
    let stone_label = format!("Dress P{} 100g crush mineral chips", index(stone));
    let wood_label = format!("Dress P{} ", index(wood));
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyM);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with(&stone_label) && row.ends_with("ready")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|row| row.starts_with(&wood_label) && row.contains("crush mineral chips"))
    );
    assert_eq!(snapshot(&scene), before);
    live.close_menu();
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    let mass = |scene: &Scene, key| {
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(key)
    };
    let raw = mass(&scene, stone);
    let wood_before = mass(&scene, wood);
    work(&mut live, &mut scene, KeyCode::KeyM, &stone_label);
    assert_eq!(
        mass(&scene, stone),
        raw.checked_sub(Mass::from_milligrams(100_000)).unwrap()
    );
    assert_eq!(mass(&scene, wood), wood_before);
    assert_eq!(
        mass(&scene, CommodityKey::new(MATERIAL_STONE, FORM_CRUSHED)),
        Mass::from_milligrams(100_000)
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_geology_regional_survey_preserves_local_mining_authority() {
    use deep_hearth::content::PROSPECTING_REGIONAL_RECONNAISSANCE;
    use deep_hearth::labor::PlayerWork;
    use deep_hearth::spatial::{VoxelBounds, VoxelCoord};

    let mut scene = opening_scene("regional-survey");
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyM);
    let before = snapshot(&scene);
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|r| r.starts_with("Survey area 1x1"))
    );
    assert!(
        !menu_labels(&live, &scene)
            .iter()
            .any(|r| r.starts_with("Survey copper "))
    );
    live.key(&mut scene, KeyCode::ArrowLeft);
    for _ in 0..5 {
        live.key(&mut scene, KeyCode::ArrowRight);
    }
    let labels = menu_labels(&live, &scene);
    assert!(labels.iter().any(|r| r.starts_with("Survey area 4x4")));
    assert!(
        labels.iter().any(|r| r.starts_with("Survey copper 3 ")
            && r.contains("aggregate")
            && r.ends_with("ready")),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|r| r.starts_with("Survey copper 2 ")));
    assert!(
        !labels
            .iter()
            .any(|r| r.starts_with("Mine copper ") && r.ends_with("ready"))
    );
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::ArrowLeft);
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|r| r.starts_with("Survey area 3x3"))
    );
    live.key(&mut scene, KeyCode::ArrowRight);

    select_menu_row(&mut live, &mut scene, "Survey copper 3 ");
    let Some(PlayerWork::Prospecting { work }) = scene.state.player_work().active() else {
        panic!("survey did not start: {}", live.notice);
    };
    let region = VoxelBounds::new(VoxelCoord::new(8, 2, 8), VoxelCoord::new(12, 3, 12)).unwrap();
    assert_eq!(work.region(), region);
    assert_eq!(work.method(), PROSPECTING_REGIONAL_RECONNAISSANCE);
    finish_work(&mut scene);
    let observations = scene
        .state
        .geological_knowledge()
        .observations()
        .collect::<Vec<_>>();
    assert_eq!(observations.len(), 1);
    live.key(&mut scene, KeyCode::KeyM);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels.iter().any(|r| r.starts_with("Area evidence copper")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|r| r.starts_with("Mine copper ") && r.ends_with("ready"))
    );
}

#[test]
fn graphical_geology_lists_visible_solid_ore_without_authorizing_remote_mining() {
    let mut scene = Scene::generate(&Options {
        seed: 12646958650778695116,
        play: true,
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyM);
    assert!(
        !menu_labels(&live, &scene)
            .iter()
            .any(|row| row.starts_with("Visible quartz ore"))
    );
    live.close_menu();
    for _ in 0..7 {
        walk_cell(&mut scene, 0, -1_000_000);
    }
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyM);
    let rows = crafting::rows(&scene, Menu::Geology);
    let row = rows
        .iter()
        .find(|row| row.label.starts_with("Visible quartz ore:"))
        .unwrap_or_else(|| panic!("missing visible quartz: {:?}", menu_labels(&live, &scene)));
    assert!(row.label.contains("equip pick, aim + LMB"));
    assert!(
        !rows
            .iter()
            .any(|row| row.label.starts_with("Mine quartz") && row.label.ends_with("ready"))
    );
    assert!(row.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_stone_column_uses_gathered_material_and_recovers_it() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::structural::StructuralLifecycle;

    let mut scene = opening_scene("stone-column");
    let mut live = Live::default();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    for _ in 0..8 {
        work(&mut live, &mut scene, KeyCode::KeyH, "stone");
    }
    let matter = calculate_matter_accounting(&scene.state).unwrap().total();
    let before = snapshot(&scene);
    exercise_pointed_column(&mut live, &mut scene);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    live = Live::default();
    let rows = crafting::rows(&scene, Menu::Structures);
    let build = rows
        .iter()
        .find(|row| row.label.starts_with("Build stone column") && row.label.ends_with("ready"))
        .unwrap_or_else(|| {
            panic!(
                "no stone column: {:?}",
                rows.iter().map(|row| &row.label).collect::<Vec<_>>()
            )
        });
    assert_eq!(snapshot(&scene), before);
    choose(&mut live, &mut scene, KeyCode::KeyN, &build.label);
    finish_work(&mut scene);
    let member = scene.state.structures().elements().next().unwrap();
    assert_eq!(member.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(
        member.embodied_mass(),
        BasicStructuralMember::StoneColumn
            .required_mass(scene.registries.materials())
            .unwrap()
    );
    assert!(member.is_grounded());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
    let after = snapshot(&scene);
    assert!(build.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), after);
    let recovery = crafting::rows(&scene, Menu::Structures)
        .into_iter()
        .find(|row| {
            row.label.starts_with("Dismantle")
                && row.label.contains("stone")
                && row.label.ends_with("ready")
        })
        .expect("recoverable stone column");
    choose(&mut live, &mut scene, KeyCode::KeyN, &recovery.label);
    finish_work(&mut scene);
    assert!(scene.state.structures().elements().next().is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        matter
    );
}

fn exercise_pointed_column(live: &mut Live, scene: &mut Scene) {
    use deep_hearth::spatial::VoxelCoord;
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(scene, KeyCode::KeyE);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|label| label.contains("stone"))
        .unwrap();
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    live.close_menu();
    let before = snapshot(scene);
    let mut camera = deep_hearth::simulation::player_member_placement_candidates(
        &scene.registries,
        &scene.state,
    )
    .into_iter()
    .find_map(|cell| {
        let floor = VoxelCoord::new(cell.x(), cell.y() - 1, cell.z());
        let aim =
            deep_hearth::world::aim_player_at_voxel(&scene.registries, &scene.state, floor).ok()?;
        let x = aim.x_parts_per_million() as f32;
        let y = aim.y_parts_per_million() as f32;
        let z = aim.z_parts_per_million() as f32;
        let camera = Camera {
            position: Vec3::from_array(scene.spawn_eye()),
            yaw: x.atan2(z),
            pitch: y.atan2(x.hypot(z)),
        };
        let target = crate::feedback::target(scene, &camera)?;
        target.label.contains("RMB stone column").then_some(camera)
    })
    .expect("reachable pointed stone-column target");
    assert_eq!(snapshot(scene), before);
    live.mouse(MouseButton::Right, true);
    live.mouse(MouseButton::Right, false);
    live.advance(scene, &mut camera, &HashSet::new(), 0.05, true)
        .unwrap();
    for _ in 0..72 {
        if scene.state.player_work().active().is_some() {
            break;
        }
        step(scene, 0, 0);
    }
    finish_work(scene);
    let member = scene.state.structures().elements().next().unwrap();
    assert_eq!(member.embodied_mass().milligrams(), 7_950_000);
    assert!(scene.state.energy().stores().next().is_none());
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_STONE_COLUMN_SCREENSHOT") {
        let _ = scene.refresh_live().unwrap();
        live.key(scene, KeyCode::KeyN);
        capture_structural_scene(scene, live, &camera, std::path::Path::new(&path));
    }
}

pub(super) fn capture_structural_scene(
    scene: &Scene,
    live: &Live,
    camera: &Camera,
    path: &std::path::Path,
) {
    let daylight = crate::daylight::Daylight::for_scene(scene, scene.day_fraction());
    let hud = crate::hud::Hud::project(scene, camera, live, false);
    let input = crate::renderer::FrameInput {
        scene,
        camera,
        daylight: &daylight,
        time_seconds: 0.0,
        frame_index: 0,
        hud: Some(&hud),
        viewmodel: Some(crate::viewmodel::ViewModelInput::new(scene, live, false)),
    };
    crate::capture::render_to_file(scene, &input, (1600, 900), path, 0, true).unwrap();
}

#[test]
fn graphical_geology_gathers_tools_surveys_mines_and_dresses_native_copper() {
    let mut scene = opening_scene("geology");
    let mut live = Live::default();
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyM);
    assert_eq!(live.menu(), Some(Menu::Geology));
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("Copper stain"))
    );
    assert!(
        !menu_labels(&live, &scene)
            .iter()
            .any(|row| row.starts_with("Mine ") && row.ends_with("ready"))
    );
    assert_eq!(snapshot(&scene), before);
    live.close_menu();
    for _ in 0..3 {
        walk_cell(&mut scene, 1_000_000, 0);
    }
    for _ in 0..4 {
        work(&mut live, &mut scene, KeyCode::KeyH, "stone");
    }
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    for _ in 0..2 {
        work(&mut live, &mut scene, KeyCode::KeyH, "timber log");
    }
    for _ in 0..2 {
        work(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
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
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    live.key(&mut scene, KeyCode::KeyM);
    live.key(&mut scene, KeyCode::KeyB);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels.iter().any(|row| row == "Copper-stained rock here"),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.starts_with("Mine copper") && row.contains("needs sufficient")),
        "{labels:?}"
    );
    assert!(
        !labels
            .iter()
            .any(|row| row.starts_with("Mine ") && row.ends_with("ready"))
    );
    assert!(labels.iter().any(|row| row.starts_with("Survey copper 2 ")
        && row.contains("mass step 5000g")
        && row.contains("1m27s")));
    assert!(labels.iter().any(|row| row.starts_with("Survey copper 8 ")
        && row.contains("mass step 1000g")
        && row.contains("3m36s")));
    let before = snapshot(&scene);
    assert_eq!(menu_labels(&live, &scene), labels);
    assert_eq!(snapshot(&scene), before);
    select(&mut live, &mut scene, |row| {
        row.starts_with("Survey copper 2 ")
    });
    finish_work(&mut scene);
    let labels = crafting::rows(&scene, Menu::Geology)
        .into_iter()
        .map(|r| r.label)
        .collect::<Vec<_>>();
    assert!(
        labels.iter().any(|row| row.contains("grade 7.50-12.50%")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.contains("surveyed 25000-30000g")),
        "{labels:?}"
    );
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let pack = scene
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let stale = crafting::rows(&scene, Menu::Geology)
        .into_iter()
        .find(|row| row.label.starts_with("Mine copper 200g") && row.label.ends_with("ready"))
        .unwrap();
    walk_cell(&mut scene, 0, -1_000_000);
    let away = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), away);
    walk_cell(&mut scene, 0, 1_000_000);
    live.key(&mut scene, KeyCode::KeyT);
    live.key(&mut scene, KeyCode::KeyB);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|row| row.starts_with("Designate open ground"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&scene.state).unwrap();
    live.close_menu();
    // Use a real acquired pick on the generated floor, then repair from
    // staged fragments using the exact graphical quantity control.
    let before_repair = snapshot(&scene);
    exercise_terrain_backfill(&mut live, &mut scene, ground);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before_repair)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    live.key(&mut scene, KeyCode::KeyM);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| {
            row.starts_with("Mine copper 200g")
                && row.contains(&format!(">#{}", ground.value()))
                && row.ends_with("ready")
        })
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    enter_exact_grams(&mut live, &mut scene, "999999");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    enter_exact_grams(&mut live, &mut scene, "125.125");
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(125_125)
    );
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    for _ in 0..2 {
        select(&mut live, &mut scene, |row| {
            row.starts_with("Mine copper 200g") && row.contains(&format!(">#{}", ground.value()))
        });
        finish_work(&mut scene);
    }
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(400_000)
    );
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(ore),
        Mass::ZERO
    );
    let stale = crafting::rows(&scene, Menu::Geology)
        .into_iter()
        .find(|row| row.label.contains("break ore by hand") && row.label.ends_with("ready"))
        .unwrap();
    live.key(&mut scene, KeyCode::KeyM);
    live.key(&mut scene, KeyCode::KeyB);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.contains("break ore by hand") && row.ends_with("ready"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    let before = snapshot(&scene);
    enter_exact_grams(&mut live, &mut scene, "999999");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::KeyX);
    enter_exact_grams(&mut live, &mut scene, "50.125");
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);
    assert_eq!(
        scene
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(349_875)
    );
    let after = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(snapshot(&scene), after);
    scene.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    for _ in 0..4 {
        select(&mut live, &mut scene, |row| {
            row.contains("break ore by hand")
                && row.starts_with(&format!("Dress #{}:", ground.value()))
        });
        finish_work(&mut scene);
    }
    let after = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), after);
    for _ in 0..2 {
        select(&mut live, &mut scene, |row| {
            row.contains("sort copper by hand")
                && row.contains("13g + 187g residue")
                && row.starts_with(&format!("Dress #{}:", ground.value()))
        });
        finish_work(&mut scene);
    }
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    let native = inventory
        .local_containers()
        .iter()
        .find(|pile| pile.stockpile() == ground)
        .unwrap()
        .stacks()
        .iter()
        .filter(|s| {
            scene.registries.materials().commodity_name(s.commodity()) == Some("native copper")
        })
        .map(|s| s.mass().milligrams())
        .sum::<u64>();
    assert_eq!(native, 26_000, "{:?}", inventory.local_containers());
    // The graphical client must let the player reinvest recovered copper,
    // rather than requiring a switch to the terminal client for the upgrade.
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyF,
        "cold-work native copper reinforcement",
    );
    assert!(crafting::rows(&scene, Menu::Assembly).iter().any(|row| {
        row.label.contains("copper-reinforced stone pick") && row.label.contains("Q drop")
    }));
    live.key(&mut scene, KeyCode::KeyE);
    let index = menu_labels(&live, &scene)
        .iter()
        .position(|row| row.starts_with("knapped stone pick #"))
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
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
    live.key(&mut scene, KeyCode::KeyG);
    live.key(&mut scene, KeyCode::KeyB);
    let before_upgrade = snapshot(&scene);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|row| {
            row.starts_with("Upgrade E")
                && row.contains("to copper-reinforced stone pick")
                && row.contains(&format!("from #{}", ground.value()))
                && row.ends_with("ready")
        })
        .unwrap_or_else(|| panic!("missing upgrade: {labels:?}"));
    assert_eq!(snapshot(&scene), before_upgrade);
    let stale = crafting::rows(&scene, Menu::Assembly)
        .into_iter()
        .nth(index)
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(
        live.notice
            .starts_with("Upgraded to copper-reinforced stone pick"),
        "{}",
        live.notice
    );
    assert!(!live.menu_open());
    let after_upgrade = snapshot(&scene);
    assert!(stale.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), after_upgrade);
    take(&mut live, &mut scene, "copper-reinforced stone pick");
    select(&mut live, &mut scene, |row| {
        row.starts_with("Mine copper 200g") && row.contains("copper-reinforced stone pick")
    });
    finish_work(&mut scene);
    work(&mut live, &mut scene, KeyCode::KeyF, "knap stone tool");
    let pick = scene
        .state
        .logistics()
        .carried_equipment()
        .find(|id| {
            let record = scene.state.equipment().get_equipment(*id).unwrap();
            scene
                .registries
                .equipment()
                .get_equipment(record.definition())
                .unwrap()
                .name()
                == "copper-reinforced stone pick"
        })
        .unwrap();
    store_material(&mut live, &mut scene, "knapped stone tool");
    work(
        &mut live,
        &mut scene,
        KeyCode::KeyG,
        &format!(
            "Service E{} copper-reinforced stone pick from #{}",
            pick.value(),
            ground.value()
        ),
    );
    assert_eq!(
        scene
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .condition()
            .parts_per_million(),
        1_000_000
    );
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

fn exercise_terrain_backfill(
    live: &mut Live,
    scene: &mut Scene,
    ground: deep_hearth::inventory::StockpileId,
) {
    let pick = scene
        .state
        .available_local_equipment()
        .find(|record| {
            record.definition() == deep_hearth::content::EQUIPMENT_STONE_PICK
                && scene.state.logistics().is_equipment_carried(record.id())
        })
        .unwrap()
        .id();
    validate_set_active_selection(
        &scene.registries,
        &scene.state,
        Some(PlayerActiveSelection::Equipment(pick)),
    )
    .unwrap()
    .commit(&mut scene.state)
    .unwrap();
    let aim = ViewDirection::new(0, -1_000_000, 0).unwrap();
    let target = deep_hearth::world::raycast_player_block(&scene.registries, &scene.state, aim)
        .unwrap()
        .unwrap();
    let commodity = scene
        .registries
        .world()
        .block_for_state(target.state())
        .unwrap()
        .excavation()
        .unwrap()
        .fragmented_commodity();
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    let start = deep_hearth::simulation::validate_pointed_terrain_excavation(
        &scene.registries,
        &scene.state,
        aim,
    )
    .unwrap()
    .unwrap();
    let _ = start.commit(&mut scene.state).unwrap();
    finish_work(scene);
    let name = scene
        .registries
        .materials()
        .commodity_name(commodity)
        .unwrap()
        .to_owned();
    store_material(live, scene, &name);
    let before = snapshot(scene);
    live.key(scene, KeyCode::KeyN);
    live.key(scene, KeyCode::KeyB);
    let rows = live.craft_rows(scene, Menu::Structures);
    let index = rows
        .iter()
        .position(|row| {
            row.label.starts_with("Backfill ")
                && row.label.contains(&format!("from #{}:", ground.value()))
                && row.label.contains("g max")
        })
        .unwrap_or_else(|| panic!("Missing staged backfill: {:?}", menu_labels(live, scene)));
    assert_eq!(snapshot(scene), before);
    let stale = rows.into_iter().nth(index).unwrap();
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(live, scene, "1000.001");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert_eq!(snapshot(scene), before);
    live.key(scene, KeyCode::KeyX);
    enter_exact_grams(live, scene, "50.001");
    assert!(
        live.notice.contains("Backfilled 50.001 g"),
        "{}",
        live.notice
    );
    let after = snapshot(scene);
    assert!(
        stale
            .execute_exact_mass(scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert_eq!(snapshot(scene), after);
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
    live.close_menu();
}
