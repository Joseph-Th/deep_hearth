//! Authored recipe discovery is accessible before acquiring any materials.

use super::*;
use deep_hearth::persistence::SaveEnvelope;

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

#[test]
fn graphical_recipe_book_covers_authored_craft_powered_and_assembly_definitions() {
    let mut scene = opening_scene("catalog");
    let before = snapshot(&scene);
    let mut live = Live::default();
    live.key(&mut scene, KeyCode::KeyI);
    assert_eq!(live.menu(), Some(Menu::Catalog));
    let labels = menu_labels(&live, &scene);
    let reg = &scene.registries;
    for definition in reg.crafting().definitions() {
        let prefix = format!("MANUAL #{}:", definition.process().value());
        assert!(
            labels.iter().any(|label| label.starts_with(&prefix)),
            "{prefix}"
        );
    }
    for definition in reg.crafting().powered_definitions() {
        let prefix = format!("  POWERED #{}:", definition.process().value());
        assert!(
            labels.iter().any(|label| label.starts_with(&prefix)),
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
