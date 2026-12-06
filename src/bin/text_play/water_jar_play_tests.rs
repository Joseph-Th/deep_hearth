//! Real kiln-to-portable-water progression, exact conservation and save continuation.

use super::*;
use deep_hearth::core::quantity::Volume;
use deep_hearth::energy::calculate_explicit_energy_accounting;
use deep_hearth::fluid::{
    WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY, WATER_JAR_RESERVED_MASS,
    calculate_fluid_volume_accounting,
};
use deep_hearth::logistics::assess_player_carrying;
use deep_hearth::matter::calculate_matter_accounting;

#[test]
fn fired_crock_transports_finite_water_and_can_be_recovered() {
    let mut session = workshop();
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let missing = snapshot(&session);
    let catalog = primitive_command(&mut session, "water");
    let error = session.command("jar create").unwrap_err();
    for report in [&catalog, &error] {
        assert!(report.contains("1600 g cool fired ceramic provisions crock body"));
        assert!(report.contains("0 g available"));
        assert!(report.contains("recipes find clay crock"));
        assert!(report.contains("thermal"));
    }
    assert_eq!(snapshot(&session), missing);
    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    primitive_command(&mut session, &fuel);
    let fire = format!("heat 102 {} 1 1", stack_index(&session, green));
    primitive_command(&mut session, &fire);
    finish_primitive_work(&mut session);
    let hot = snapshot(&session);
    let catalog = primitive_command(&mut session, "water");
    let error = session.command("jar create").unwrap_err();
    for report in [&catalog, &error] {
        assert!(report.contains("826.85 C is too hot"), "{report}");
        assert!(report.contains("80 C or lower"), "{report}");
        assert!(report.contains("cooling"), "{report}");
    }
    assert_eq!(snapshot(&session), hot);
    primitive_command(&mut session, "wait boundary");
    let cooling = format!("heat 104 {} 1 2", stack_index(&session, fired));
    primitive_command(&mut session, &cooling);
    finish_primitive_work(&mut session);
    let pack = session
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let capacity = session
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .capacity();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let fluid = calculate_fluid_volume_accounting(&session.state).unwrap();
    let energy = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .total();
    let before_catalog = snapshot(&session);
    assert!(primitive_command(&mut session, "water").contains("ready"));
    assert_eq!(snapshot(&session), before_catalog);
    primitive_command(&mut session, "jar create");
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|s| s.is_water_jar())
        .unwrap()
        .id();
    assert_eq!(
        session.state.fluid().get_store(jar).unwrap().capacity(),
        WATER_JAR_CAPACITY
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&session.registries, &session.state)
            .unwrap()
            .total(),
        energy
    );
    primitive_command(&mut session, "jar take 1");
    assert_eq!(session.state.logistics().carried_water_jar(), Some(jar));
    let carried = assess_player_carrying(&session.state).unwrap();
    assert_eq!(carried.water_jar(), WATER_JAR_BODY_MASS);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .capacity(),
        capacity.checked_sub(WATER_JAR_RESERVED_MASS).unwrap()
    );
    let after_take = snapshot(&session);
    assert!(session.command("jar take 1").is_err());
    assert_eq!(snapshot(&session), after_take);
    primitive_command(&mut session, "trek n 1 steady");
    let spring = session
        .state
        .available_local_fluid_stores()
        .find(|s| !s.is_water_jar())
        .unwrap()
        .id();
    let before_pour = snapshot(&session);
    for invalid in [
        "pour 1 2 1000.001",
        "pour 1 2 0",
        "pour 1 2 0.0001",
        "pour 1 1 10",
        "pour 0 2 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before_pour);
    }
    let spring_volume = session
        .state
        .fluid()
        .get_store(spring)
        .unwrap()
        .stored_volume();
    let energy = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .total();
    primitive_command(&mut session, "pour 1 2 999.999");
    let mut explicit = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert!(primitive_command(&mut session, "pour 1 2 fill").contains("Poured 0.001 mL."));
    primitive_command(&mut explicit, "pour 1 2 0.001");
    assert_eq!(snapshot(&session), snapshot(&explicit));
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume(),
        WATER_JAR_CAPACITY
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(spring)
            .unwrap()
            .stored_volume(),
        spring_volume.checked_sub(WATER_JAR_CAPACITY).unwrap()
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&session.registries, &session.state)
            .unwrap()
            .total(),
        energy
    );
    let full = assess_player_carrying(&session.state).unwrap();
    assert_eq!(full.water_jar(), WATER_JAR_RESERVED_MASS);
    assert_eq!(full.capacity(), carried.capacity());
    let full_snapshot = snapshot(&session);
    assert!(session.command("pour 1 2 0.001").is_err());
    assert!(session.command("pour 1 2 fill").is_err());
    assert_eq!(snapshot(&session), full_snapshot);
    primitive_command(&mut session, "trek s 1 steady");
    assert_eq!(
        session
            .state
            .available_local_fluid_stores()
            .map(|s| s.id())
            .collect::<Vec<_>>(),
        vec![jar]
    );
    assert!(primitive_command(&mut session, "drink").contains("1000 mL available"));
    let before_drink = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_drink)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        primitive_command(&mut session, "drink 1"),
        primitive_command(&mut replay, "drink 1")
    );
    assert_eq!(
        finish_primitive_work(&mut session),
        finish_primitive_work(&mut replay)
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    let remaining = session
        .state
        .fluid()
        .get_store(jar)
        .unwrap()
        .stored_volume();
    assert!(remaining < WATER_JAR_CAPACITY && !remaining.is_zero());
    assert_eq!(
        assess_player_carrying(&session.state).unwrap().water_jar(),
        WATER_JAR_BODY_MASS
            .checked_add(Mass::from_milligrams(remaining.microliters()))
            .unwrap()
    );
    primitive_command(&mut session, "jar drop");
    let filled = snapshot(&session);
    assert!(
        session
            .command("jar recover 1")
            .unwrap_err()
            .contains("empty the jar")
    );
    assert_eq!(snapshot(&session), filled);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .capacity(),
        capacity
    );
    primitive_command(&mut session, "jar take 1");
    primitive_command(&mut session, "trek n 1 steady");
    primitive_command(
        &mut session,
        &format!("pour 2 1 {}", view::milliliters(remaining)),
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume(),
        Volume::ZERO
    );
    primitive_command(&mut session, "trek s 1 steady");
    primitive_command(&mut session, "jar drop");
    primitive_command(&mut session, "jar recover 1");
    assert!(session.state.fluid().get_store(jar).is_none());
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(fired),
        WATER_JAR_BODY_MASS
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .capacity(),
        capacity
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        fluid
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
