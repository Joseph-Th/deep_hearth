//! Authored handbook discovery and read-only text command contracts.

use super::*;
use crate::text_play::Session;

#[test]
fn handbook_search_is_player_accessible_and_does_not_reveal_world_state() {
    let mut session = Session::new_natural(11_349_078_041_404_463_866).unwrap();
    let before = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &session.registries,
        &session.state,
    ))
    .unwrap();
    let (wood, _) = session.command("materials TIMBER LOG").unwrap();
    assert!(
        wood.contains("timber log\nAuthored relationships only"),
        "{wood}"
    );
    assert!(
        wood.contains("trek DIRECTION CELLS [rugged] find timber log"),
        "{wood}"
    );
    assert!(
        wood.contains("Fuel: up to 1000 g per charge in stone-ring campfire"),
        "{wood}"
    );
    assert!(!wood.contains("(-349,-8,-143)"), "{wood}");
    let (handle, _) = session.command("materials wood handle").unwrap();
    assert!(handle.contains("shape wood handle (8)"), "{handle}");
    assert!(handle.contains("powered alternative:"), "{handle}");
    assert!(handle.contains("knapped stone pick"), "{handle}");
    let (matches, _) = session.command("materials wood").unwrap();
    assert!(matches.contains("Matching commodities"), "{matches}");
    let (unknown, _) = session.command("materials nonexistent material").unwrap();
    assert!(
        unknown.contains("No authored commodity matches"),
        "{unknown}"
    );
    assert_eq!(
        before,
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    );
}

#[test]
fn every_authored_commodity_has_a_renderable_exact_handbook_entry() {
    let registries = deep_hearth::build_registries();
    for commodity in registries.materials().commodities() {
        let name = registries.materials().commodity_name(commodity).unwrap();
        let output = search(&registries, name);
        assert!(
            output.contains("Sources:") && output.contains("Uses:"),
            "{name}: {output}"
        );
    }
}
