//! Authored recipe discovery is accessible before acquiring any materials.

use super::*;
use deep_hearth::persistence::SaveEnvelope;

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

#[test]
fn graphical_material_handbook_has_every_commodity_and_read_only_details() {
    let mut scene = opening_scene("handbook");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::F1);
    assert_eq!(live.menu(), Some(Menu::Handbook));
    let labels = menu_labels(&live, &scene);
    let keys: Vec<_> = scene.registries.materials().commodities().collect();
    assert_eq!(labels.len(), keys.len());
    for key in keys {
        let entry = scene.registries.commodity_handbook_entry(key).unwrap();
        assert!(labels.iter().any(|label| label == entry.name()));
        let minimum = 4 + entry.sources().len().max(1) + entry.uses().len().max(1);
        let rows = crafting::handbook_rows(&scene, "", Some(key));
        assert_eq!(rows[0].label, entry.name());
        assert!(rows.len() >= minimum);
        assert!(rows.iter().all(|r| r.label.chars().count() <= 92));
        assert!(rows.iter().any(|r| r.label == "SOURCES"));
        assert!(rows.iter().any(|r| r.label == "USES"));
        for row in rows {
            assert!(row.execute(&mut scene).is_err());
        }
    }
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_material_handbook_search_and_navigation_preserve_state() {
    let mut scene = opening_scene("handbook-search");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::F1);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("TIMBER LOG");
    live.key(&mut scene, KeyCode::Enter);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|label| label == "timber log")
        .unwrap();
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert!(live.handbook_detail());
    let labels = menu_labels(&live, &scene);
    assert_eq!(labels[0], "timber log");
    assert!(labels.iter().any(|label| label.contains("H gather")));
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Fell mature tree") && label.contains("woodworking adze"))
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("rough wooden club"))
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("K heat") && label.contains("Fuel"))
    );
    live.key(&mut scene, KeyCode::PageDown);
    live.key(&mut scene, KeyCode::KeyB);
    live.key(&mut scene, KeyCode::KeyR);
    live.key(&mut scene, KeyCode::Digit9);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    assert!(!live.handbook_detail());
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .all(|label| label.contains("timber log"))
    );
    live.key(&mut scene, KeyCode::Backspace);
    assert!(menu_labels(&live, &scene).len() > 1);
    live.key(&mut scene, KeyCode::KeyK);
    assert_eq!(live.menu(), Some(Menu::Thermal));
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_recipe_book_covers_every_authored_process_and_assembly_definition() {
    let mut scene = opening_scene("catalog");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyI);
    assert_eq!(live.menu(), Some(Menu::Catalog));
    let labels = menu_labels(&live, &scene);
    let reg = &scene.registries;
    use deep_hearth::registry::ProcessExecutionFamily::*;
    for definition in reg.production().definitions() {
        let process = definition.id();
        let family = reg.process_topology(process).unwrap().execution_family();
        let prefix = match family {
            ManualCraft => "MANUAL",
            PoweredCraft => "  POWERED",
            ManualComminution
            | ManualSeparation
            | Comminution
            | Screening
            | ConstituentSeparation => "ORE",
            ChemicalReaction => "SMELT",
            SensibleHeating | SensibleCooling | Melting | Casting => "THERMAL",
        };
        let prefix = format!("{prefix} #{}:", process.value());
        assert_eq!(
            labels
                .iter()
                .filter(|label| label.starts_with(&prefix))
                .count(),
            1,
            "{prefix}"
        );
    }
    for definition in reg
        .thermal()
        .sensible_heating_definitions()
        .filter(|d| d.firing_conversion().is_none())
    {
        let prefix = format!("THERMAL #{}:", definition.process().value());
        assert!(
            labels
                .iter()
                .any(|label| label.starts_with(&prefix) && label.ends_with("K heat")),
            "{prefix}"
        );
    }
    for definition in reg
        .equipment()
        .definitions()
        .filter(|d| d.assembly_profile().is_some())
    {
        let prefix = format!("ASSEMBLE #{}:", definition.id().value());
        assert!(
            labels.iter().any(|label| label.starts_with(&prefix)),
            "{prefix}"
        );
    }
    assert_eq!(snapshot(&scene), before);
    for row in live.craft_rows(&scene, Menu::Catalog) {
        assert!(row.execute(&mut scene).is_err());
    }
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_ore_catalog_exposes_feed_recovery_and_providers_before_mining() {
    let mut scene = opening_scene("ore-catalog");
    let before = snapshot(&scene);
    let mut live = Live::with_menu(Some(Menu::Catalog), Some("hand sort native copper"));
    let labels = menu_labels(&live, &scene);
    assert!(!live.catalog_editing());
    assert_eq!(live.cursor(), 0);
    for expected in [
        "M ore",
        "Feed: crushed copper ore",
        "Product: native copper",
        "650000 ppm of target constituent",
        "Feed grain size:",
        "timber cobbing and picking bench",
    ] {
        assert!(
            labels.iter().any(|label| label.contains(expected)),
            "{expected}: {labels:?}"
        );
    }
    live.key(&mut scene, KeyCode::Backspace);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("aperture");
    live.key(&mut scene, KeyCode::Enter);
    let labels = menu_labels(&live, &scene);
    assert!(labels.iter().any(|label| label.contains("O mill")));
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Separate undersize and oversize streams"))
    );
    for row in live.craft_rows(&scene, Menu::Catalog) {
        assert!(row.execute(&mut scene).is_err());
    }
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_shelter_discovery_matches_the_material_handbook() {
    use deep_hearth::content::BasicStructuralMember;

    let mut scene = opening_scene("shelter-catalog");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyI);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("SHELTER");
    live.key(&mut scene, KeyCode::Enter);
    let labels = menu_labels(&live, &scene);
    for (member, expected) in [
        (BasicStructuralMember::Post, "3250g timber log"),
        (BasicStructuralMember::Panel, "6500g timber board"),
    ] {
        assert!(
            labels
                .iter()
                .any(|label| label.contains(member.name()) && label.contains("N structure"))
        );
        assert!(labels.iter().any(|label| label.contains(expected)));
        let rows = crafting::handbook_rows(&scene, "", Some(member.commodity()));
        assert!(
            rows.iter()
                .any(|row| row.label.contains(member.name())
                    && row.label.contains("N build/recover"))
        );
    }
    assert!(
        !labels
            .iter()
            .any(|label| label.contains(BasicStructuralMember::Roller.name()))
    );
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_thermal_discovery_and_empty_water_routes_are_read_only() {
    let mut scene = opening_scene("thermal-catalog");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyI);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("cast pure copper");
    live.key(&mut scene, KeyCode::Enter);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|row| row.contains("Input option: molten copper")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.contains("Thermal sink | K heat")),
        "{labels:?}"
    );
    assert!(
        labels
            .iter()
            .any(|row| row.contains("stone foundry heat sink")),
        "{labels:?}"
    );
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyL);
    assert!(
        menu_labels(&live, &scene)
            .iter()
            .any(|row| row.contains("T: jars, rain collection"))
    );
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyT);
    let row = live
        .craft_rows(&scene, Menu::Storage)
        .into_iter()
        .find(|row| row.label.starts_with("Create 1 L ceramic jar"))
        .unwrap();
    assert!(
        row.label.contains("0 g / 1600 g fired crock body"),
        "{}",
        row.label
    );
    assert!(row.execute(&mut scene).is_err());
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_recipe_book_exposes_buildable_storage_and_energy_before_acquisition() {
    let mut scene = opening_scene("infrastructure-catalog");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyI);
    let labels = menu_labels(&live, &scene);
    let reg = &scene.registries;
    for definition in reg.storage().definitions() {
        let label = format!("BUILD STORAGE: {} | T store", definition.name());
        assert!(labels.contains(&label), "{label}");
    }
    for definition in reg.energy().definitions() {
        let route = if definition.carrier() == deep_hearth::energy::EnergyCarrier::Thermal {
            "K heat"
        } else {
            "P power"
        };
        let label = format!("BUILD ENERGY: {} | {route}", definition.name());
        assert_eq!(
            labels.contains(&label),
            definition.assembly_profile().is_some(),
            "{label}"
        );
    }
    for (query, expected) in [
        ("stone-ring campfire", "1000g stone"),
        (
            "rough timber field box",
            "1600g rough timber field box body",
        ),
        ("stone flywheel accumulator", "900g stone flywheel"),
        (
            "ceramic water jar",
            "1600g fired ceramic provisions crock body",
        ),
    ] {
        live.key(&mut scene, KeyCode::Slash);
        live.catalog_text(query);
        live.key(&mut scene, KeyCode::Enter);
        let labels = menu_labels(&live, &scene);
        assert!(
            labels
                .iter()
                .any(|label| label.contains(query) && label.starts_with("BUILD ")),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|label| label.contains(expected)),
            "{labels:?}"
        );
        live.key(&mut scene, KeyCode::Backspace);
    }
    assert_eq!(snapshot(&scene), before);
}

#[test]
fn graphical_recipe_book_search_keeps_full_matching_group_and_does_not_advance_time() {
    let mut scene = opening_scene("catalog-search");
    let mut live = Live::default();
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyI);
    live.key(&mut scene, KeyCode::PageDown);
    assert_eq!(live.cursor(), 10);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("ROUGH WOODEN CLUB");
    assert_eq!(live.cursor(), 0);
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.catalog_editing());
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|label| label.contains("rough wooden club"))
    );
    assert!(
        labels
            .iter()
            .any(|label| label.contains("Input: 1000g timber log"))
    );
    assert!(
        !labels
            .iter()
            .any(|label| label.contains("knapped stone pick"))
    );
    live.key(&mut scene, KeyCode::KeyB);
    live.key(&mut scene, KeyCode::KeyR);
    live.key(&mut scene, KeyCode::Digit9);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("unobtainium");
    live.key(&mut scene, KeyCode::Enter);
    assert!(menu_labels(&live, &scene).is_empty());
    live.key(&mut scene, KeyCode::Backspace);
    assert!(!menu_labels(&live, &scene).is_empty());
    live.key(&mut scene, KeyCode::KeyF);
    assert_eq!(live.menu(), Some(Menu::Recipes));
    assert_eq!(snapshot(&scene), before);
}

fn filter_local(live: &mut Live, scene: &mut Scene, query: &str) {
    live.key(scene, KeyCode::Slash);
    live.catalog_text(query);
    live.key(scene, KeyCode::Enter);
    assert!(!live.catalog_editing());
    assert_eq!(live.local_filter(), Some(query));
    assert_eq!(live.cursor(), 0);
}

#[test]
fn graphical_local_search_is_read_only_and_executes_the_visible_row() {
    let mut scene = opening_scene("local-menu-search");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    live.key(&mut scene, KeyCode::KeyH);
    live.key(&mut scene, KeyCode::KeyB);
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::Slash);
    live.catalog_text("TIMBER LOG");
    for key in [KeyCode::KeyR, KeyCode::Digit9, KeyCode::KeyB] {
        live.key(&mut scene, key);
    }
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(snapshot(&scene), before);
    assert_eq!(live.menu(), Some(Menu::Gather));
    let labels = menu_labels(&live, &scene);
    assert!(!labels.is_empty());
    assert!(
        labels
            .iter()
            .all(|row| row.to_ascii_lowercase().contains("timber log"))
    );
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    finish_work(&mut scene);

    live.key(&mut scene, KeyCode::KeyG);
    live.key(&mut scene, KeyCode::KeyB);
    let before = snapshot(&scene);
    filter_local(&mut live, &mut scene, "unobtainium");
    assert!(menu_labels(&live, &scene).is_empty());
    live.key(&mut scene, KeyCode::Enter);
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Backspace);
    assert_eq!(live.local_filter(), None);
    filter_local(&mut live, &mut scene, "ROUGH WOODEN CLUB");
    assert!(menu_labels(&live, &scene)[0].contains("rough wooden club"));
    assert_eq!(snapshot(&scene), before);
    live.key(&mut scene, KeyCode::Enter);
    assert!(!live.menu_open(), "{}", live.notice);
    live.key(&mut scene, KeyCode::KeyE);
    filter_local(&mut live, &mut scene, "ROUGH WOODEN CLUB");
    assert!(menu_labels(&live, &scene)[0].starts_with("Nearby:"));
    live.key(&mut scene, KeyCode::Enter);
    let labels = menu_labels(&live, &scene);
    assert!(
        labels
            .iter()
            .any(|label| !label.starts_with("Nearby:") && label.contains("rough wooden club"))
    );
    assert!(!labels.iter().any(|label| label.starts_with("Nearby:")));
}

#[test]
fn graphical_reference_and_local_menu_switches_clear_search() {
    let mut scene = opening_scene("menu-search-switch");
    let before = snapshot(&scene);
    let mut live = Live::default();
    for (key, menu) in [
        (KeyCode::KeyE, Menu::Inventory),
        (KeyCode::KeyJ, Menu::Garden),
        (KeyCode::KeyN, Menu::Structures),
    ] {
        live.key(&mut scene, KeyCode::KeyI);
        live.key(&mut scene, KeyCode::Slash);
        live.catalog_text("stone");
        live.key(&mut scene, KeyCode::Enter);
        live.key(&mut scene, key);
        assert_eq!(live.menu(), Some(menu));
        assert_eq!(live.local_filter(), None);
    }
    assert_eq!(snapshot(&scene), before);
}
