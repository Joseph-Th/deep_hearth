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
    assert!(
        wood.contains("Fell a mature tree with a woodworking adze"),
        "{wood}"
    );
    assert!(!wood.contains("(-349,-8,-143)"), "{wood}");
    let copper = session.command("materials copper ore").unwrap().0;
    assert!(copper.contains("Natural mining:"), "{copper}");
    assert!(copper.contains("work prospect copper 4"), "{copper}");
    assert!(
        copper.contains("need not reveal a mineable deposit"),
        "{copper}"
    );
    for name in ["rejected nut fragments", "tuber trimmings"] {
        let report = session.command(&format!("materials {name}")).unwrap().0;
        assert!(
            report.contains("Drop on soil near living woodland fungi"),
            "{report}"
        );
    }
    let food = session.command("materials wild nuts").unwrap().0;
    assert!(
        !food.contains("Drop on soil near living woodland fungi"),
        "{food}"
    );
    let (handle, _) = session.command("materials wood handle").unwrap();
    assert!(handle.contains("shape wood handle (8)"), "{handle}");
    assert!(handle.contains("powered alternative:"), "{handle}");
    assert!(handle.contains("knapped stone pick"), "{handle}");
    assert!(
        !handle.contains("Natural loose-material search"),
        "{handle}"
    );
    for (name, habitat) in [
        ("clay-rich earth lump", "damp grove"),
        ("stone", "dry scrub"),
        ("flint nodule", "dry scrub"),
        ("timber log", "damp grove"),
    ] {
        let report = session.command(&format!("materials {name}")).unwrap().0;
        assert!(
            report.contains(&format!("{name} is favored in {habitat}")),
            "{report}"
        );
        assert!(
            report.contains("no location or remaining amount is guaranteed"),
            "{report}"
        );
    }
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
fn recipe_search_routes_specialist_processing_without_granting_resources() {
    let mut session = Session::new(24318).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&session);
    for (query, route) in [
        ("COPPER ORE", "hand break ore (15) | inspect 'ore'"),
        (
            "native copper",
            "hand sort native copper from crushed ore (13) | inspect 'ore'",
        ),
        ("hand break ore", "hand break ore (15) | inspect 'ore'"),
        (
            "clay crock",
            "fire dry clay greenware in a fueled kiln (102) | inspect 'thermal find fire dry clay greenware in a fueled kiln'",
        ),
        (
            "native copper",
            "power-hammer native copper reinforcement (42) | inspect 'workshop find power-hammer native copper reinforcement'",
        ),
        (
            "graphite chips",
            "hand crush mineral chips (125) | inspect 'ore'",
        ),
    ] {
        let report = session.command(&format!("recipes find {query}")).unwrap().0;
        assert!(report.contains(route), "{query}: {report}");
        assert_eq!(report.matches(route).count(), 1, "{report}");
    }
    let report = session.command("recipes find wood chips").unwrap().0;
    assert!(!report.contains("hand crush mineral chips"), "{report}");
    let report = session.command("recipes find nonexistent").unwrap().0;
    assert!(
        !report.contains("Matching specialist processing"),
        "{report}"
    );
    assert_eq!(snapshot(&session), before);
}

#[test]
fn recipe_search_connects_storage_and_energy_construction_to_material_sources() {
    let mut session = Session::new(24318).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&session);
    for (query, route, input) in [
        (
            "refractory molten metal vessel",
            "refractory molten metal vessel (place-store 13)",
            "1600 g fired ceramic provisions crock body",
        ),
        (
            "stone flywheel accumulator",
            "stone flywheel accumulator (build-power 5)",
            "900 g stone flywheel",
        ),
        (
            "pit-kiln hearth",
            "fueled stone pit-kiln hearth (build-heat 16)",
            "500 g packed clay binder",
        ),
        (
            "campfire",
            "stone-ring campfire (build-fire)",
            "1000 g stone",
        ),
        (
            "worksite staging bay",
            "stone-footed worksite staging bay (place-store 16)",
            "8000 g stone",
        ),
        (
            "bulk stone foundry cooling bank",
            "bulk stone foundry cooling bank (build-heat 20)",
            "160000 g stone",
        ),
    ] {
        let report = session.command(&format!("recipes find {query}")).unwrap().0;
        assert!(report.contains(route), "{report}");
        assert!(report.contains(input), "{report}");
        assert!(report.contains("sources: 'materials "), "{report}");
        assert!(report.contains("current readiness"), "{report}");
    }
    let storage = session.command("storage all").unwrap().0;
    assert!(
        storage.contains("sources: 'materials fired ceramic provisions crock body'"),
        "{storage}"
    );
    let power = session.command("power").unwrap().0;
    assert!(
        power.contains("sources: 'materials stone flywheel'"),
        "{power}"
    );
    let thermal = session.command("thermal find crock").unwrap().0;
    assert!(
        thermal.contains("sources: 'materials packed clay binder'"),
        "{thermal}"
    );
    assert_eq!(snapshot(&session), before);
}

#[test]
fn structural_construction_is_discoverable_before_acquiring_materials() {
    use deep_hearth::content::BasicStructuralMember;

    let mut session = Session::new_natural(16_273_940_651_373_997_505).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&session);
    for (member, query, expected) in [
        (BasicStructuralMember::Post, "shelter", "3250 g timber log"),
        (
            BasicStructuralMember::Panel,
            "shelter",
            "6500 g timber board",
        ),
        (BasicStructuralMember::Roller, "roller", "195 g wood handle"),
        (
            BasicStructuralMember::Conductor,
            "conductor",
            "53.76 g copper conductor winding",
        ),
        (
            BasicStructuralMember::GearedJunction,
            "geared shaft junction",
            "1950 g timber flywheel",
        ),
        (
            BasicStructuralMember::Channel,
            "gravity water channel",
            "448 g copper reinforcement",
        ),
        (
            BasicStructuralMember::StoneColumn,
            "stone compression column",
            "7950 g stone",
        ),
    ] {
        let name = session
            .registries
            .materials()
            .commodity_name(member.commodity())
            .unwrap()
            .to_owned();
        let mass = member
            .required_mass(session.registries.materials())
            .unwrap();
        let entry = session
            .registries
            .commodity_handbook_entry(member.commodity())
            .unwrap();
        assert!(
            entry
                .uses()
                .contains(&CommodityUse::StructuralConstruction {
                    member,
                    required_mass: mass
                })
        );
        let report = session.command(&format!("recipes find {query}")).unwrap().0;
        assert!(report.contains(member.name()), "{report}");
        assert!(report.contains(expected), "{report}");
        assert!(
            report.contains("'plan-at' for current readiness"),
            "{report}"
        );
        assert!(report.contains(&format!("'materials {name}'")), "{report}");
        let report = session.command(&format!("materials {name}")).unwrap().0;
        assert!(
            report.contains(&format!("{} per {}", grams(mass), member.name())),
            "{report}"
        );
        assert!(report.contains("'plan-at'"), "{report}");
    }
    assert_eq!(snapshot(&session), before);
}

#[test]
fn handbook_exposes_excavation_and_edibility_without_world_access() {
    let registries = deep_hearth::build_registries();
    for block in registries.world().blocks() {
        let Some(excavation) = block.excavation() else {
            continue;
        };
        let name = registries
            .materials()
            .commodity_name(excavation.fragmented_commodity())
            .unwrap();
        let output = search(&registries, name);
        assert!(
            output.contains(&format!("Excavate {} with a suitable tool", block.name())),
            "{output}"
        );
        assert!(output.contains("'break DIRECTION'"), "{output}");
    }
    for food in registries.survival().foods() {
        let name = registries
            .materials()
            .commodity_name(food.commodity())
            .unwrap();
        let output = search(&registries, name);
        assert!(
            output.contains("Eat as food; nominal shelf life"),
            "{output}"
        );
        assert!(output.contains("inspect 'eat'"), "{output}");
    }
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
