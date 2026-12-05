//! Coverage for every registered inventory thumbnail.
use super::*;

#[test]
fn every_authored_item_has_a_visible_bounded_thumbnail() {
    let reg = deep_hearth::build_registries();
    let tex = reg.textures().bake_texture_array();
    let icons = reg.materials().commodities().map(Icon::Material).chain(
        reg.equipment()
            .definitions()
            .map(|d| Icon::Equipment(d.id())),
    );
    for icon in icons {
        let pixels = icon.thumbnail(&reg, &tex);
        let covered = pixels.iter().filter(|p| p[3] != 0).count();
        assert!(covered > 20 && covered < SIDE * SIDE, "{icon:?}: {covered}");
        assert_eq!(pixels, icon.thumbnail(&reg, &tex));
        assert!(pixels[..SIDE].iter().all(|p| p[3] == 0));
        assert!(pixels[SIDE * (SIDE - 1)..].iter().all(|p| p[3] == 0));
    }
}

#[test]
fn recipe_thumbnails_match_the_authored_input() {
    let reg = deep_hearth::build_registries();
    let tex = reg.textures().bake_texture_array();
    for definition in reg.crafting().definitions() {
        assert_eq!(
            Icon::Recipe(definition.process()).thumbnail(&reg, &tex),
            Icon::Material(definition.input()).thumbnail(&reg, &tex),
        );
    }
}
