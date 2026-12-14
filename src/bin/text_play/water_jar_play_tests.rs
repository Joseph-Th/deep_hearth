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
fn natural_camp_collects_and_drinks_rain_from_a_hand_carved_basin() {
    use deep_hearth::fluid::RAIN_BASIN_CAPACITY;
    use deep_hearth::world::HabitatKind;

    // Played from an unmodified mixed-woodland world: gather three stone
    // exposures, establish heat, and convert carried stone into a collector.
    let mut session = Session::new_natural_in_habitat(
        9_145_863_455_580_656_741,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    for command in [
        "trek via w 11 s 1 rugged",
        "gather 1 max",
        "wait finish",
        "trek via e 2 s 14 rugged",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 2 1000",
        "begin craft 7 2",
        "wait finish",
        "begin craft 8",
        "wait finish",
        "trek via w 4 s 2 rugged",
        "gather 1 max",
        "wait finish",
        "trek via w 12 s 2 rugged",
        "gather 1 max",
        "wait finish",
        "trek via n 2 e 12 rugged",
        "trek via n 2 e 4 rugged",
        "feed-fire 1 2 1000",
        "begin craft 138",
        "wait finish",
        "jar create basin",
    ] {
        primitive_command(&mut session, command);
    }
    let basin = session
        .state
        .available_local_fluid_stores()
        .find(|store| store.is_rain_basin())
        .unwrap();
    let id = basin.id();
    assert_eq!(basin.capacity(), RAIN_BASIN_CAPACITY);
    assert_eq!(basin.stored_volume(), Volume::ZERO);
    assert!(primitive_command(&mut session, "look").contains("Placed stationary stone rain basin"));
    let before = snapshot(&session);
    assert!(session.command("jar take 1").is_err());
    assert_eq!(snapshot(&session), before);
    let collector = primitive_command(&mut session, "jar collect 1");
    assert!(collector.contains("1 mL/3.6 s in rain, 5 mL/3.6 s in downpour"));
    let rain = primitive_command(&mut session, "wait collect 1 100");
    assert!(rain.contains("100 / 100 mL (target reached)"), "{rain}");
    assert!(
        primitive_command(&mut session, "begin drink 1 100")
            .contains("Drinking 100 mL from selected source")
    );
    // The initially empty vessel becomes drinkable again as rain continues.
    finish_primitive_work(&mut session);
    assert_eq!(
        session.state.fluid().get_store(id).unwrap().stored_volume(),
        Volume::from_microliters(3000)
    );
    assert!(primitive_command(&mut session, "look").contains("vitality 100%"));
}

#[test]
fn natural_travel_jar_supports_a_lightweight_water_expedition() {
    use deep_hearth::content::{FORM_TRAVEL_CROCK_BODY, MATERIAL_STONE};
    use deep_hearth::fluid::{TRAVEL_WATER_JAR_BODY_MASS, TRAVEL_WATER_JAR_CAPACITY};
    use deep_hearth::material::CommodityKey;
    let mut session = Session::new_natural(17_999_658_758_540_519_495).unwrap();
    for command in [
        "trek via w 4 n 6 rugged",
        "trek via w 5 s 2 rugged",
        "gather 1 1500",
        "wait finish",
        "begin craft 134",
        "wait finish",
    ] {
        primitive_command(&mut session, command);
    }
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
    let body = CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(body),
        TRAVEL_WATER_JAR_BODY_MASS
    );
    assert!(primitive_command(&mut session, "water").contains("jar create travel: 1200 g"));
    let before = snapshot(&session);
    assert!(session.command("jar create stone").is_err());
    assert_eq!(snapshot(&session), before);
    let mut combined = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for invalid in [
        "jar create bank take",
        "jar create basin take",
        "jar create travel from 0 take",
    ] {
        assert!(combined.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&combined), before);
    }
    let receipt = primitive_command(&mut combined, "jar create travel take");
    assert!(
        receipt.contains("picked up the newly created jar"),
        "{receipt}"
    );
    assert!(
        primitive_command(&mut session, "jar create travel")
            .contains("Created empty stone travel water jar")
    );
    assert!(primitive_command(&mut session, "look").contains("Placed stone travel water jar here"));
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|s| s.is_travel_water_jar())
        .unwrap()
        .id();
    let before = snapshot(&session);
    assert!(session.command("jar extend 1").is_err());
    assert_eq!(snapshot(&session), before);
    assert!(
        primitive_command(&mut session, "jar take 1").contains("1700 g full-load pack reservation")
    );
    assert_eq!(snapshot(&combined), snapshot(&session));
    let reserved = Mass::from_milligrams(1_700_000);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .capacity(),
        capacity.checked_sub(reserved).unwrap()
    );
    for command in ["trek via w 3 n 4 rugged", "trek w 1 rugged steady"] {
        primitive_command(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(225, -15, -199)
    );
    let local = session
        .state
        .available_local_fluid_stores()
        .collect::<Vec<_>>();
    let basin_index = local.iter().position(|s| !s.is_water_jar()).unwrap() + 1;
    let jar_index = local.iter().position(|s| s.id() == jar).unwrap() + 1;
    let water = calculate_fluid_volume_accounting(&session.state).unwrap();
    let mut copy = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for branch in [&mut session, &mut copy] {
        assert!(
            primitive_command(branch, &format!("pour {basin_index} {jar_index} fill"))
                .contains("Poured 500 mL")
        );
        assert_eq!(
            branch.state.fluid().get_store(jar).unwrap().stored_volume(),
            TRAVEL_WATER_JAR_CAPACITY
        );
        assert_eq!(
            assess_player_carrying(&branch.state).unwrap().water_jar(),
            reserved
        );
        assert!(
            primitive_command(branch, "inventory")
                .contains("Carried stone travel water jar: 500 / 500 mL")
        );
        assert!(
            primitive_command(branch, "drink")
                .contains("500 mL available | 20 C | carried stone travel jar")
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&branch.state).unwrap(),
            water
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
        primitive_command(branch, "jar drop");
        let local = branch
            .state
            .available_local_fluid_stores()
            .collect::<Vec<_>>();
        let basin_index = local.iter().position(|s| !s.is_water_jar()).unwrap() + 1;
        let jar_index = local.iter().position(|s| s.id() == jar).unwrap() + 1;
        let before = snapshot(branch);
        assert!(branch.command(&format!("jar recover {jar_index}")).is_err());
        assert_eq!(snapshot(branch), before);
        primitive_command(branch, &format!("pour {jar_index} {basin_index} fill"));
        assert!(
            primitive_command(branch, &format!("jar recover {jar_index}"))
                .contains("Recovered 1200 g carved stone travel crock body")
        );
        assert_eq!(
            branch
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .capacity(),
            capacity
        );
        assert_eq!(
            branch
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .get_mass(body),
            TRAVEL_WATER_JAR_BODY_MASS
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&branch.state).unwrap(),
            water
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
    }
    assert_eq!(snapshot(&session), snapshot(&copy));
}

#[test]
fn natural_stone_water_bank_expands_from_a_filled_portable_jar() {
    use deep_hearth::content::{FORM_STONE_CROCK_BODY, MATERIAL_STONE};
    use deep_hearth::fluid::STONE_WATER_JAR_BODY_MASS;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::world::HabitatKind;

    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek via s 4 w 6 rugged",
        "gather 1 max",
        "wait finish",
        "craft 29",
        "wait finish",
        "jar create stone",
        "jar take 1",
        "trek via e 11 s 9 rugged",
        "pour 1 2 fill",
        "trek via e 9 s 3 rugged",
        "gather 1 1000",
        "wait finish",
        "craft 29",
        "wait finish",
        "trek via n 3 w 9 rugged",
    ] {
        primitive_command(&mut session, command);
    }
    let jar = session.state.logistics().carried_water_jar().unwrap();
    let before = snapshot(&session);
    assert!(session.command("jar extend 2").is_err());
    assert_eq!(snapshot(&session), before);
    for command in [
        "jar drop",
        "ground",
        "stash 1 carved stone provisions crock body",
        "jar collect 2",
    ] {
        primitive_command(&mut session, command);
    }
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let water = calculate_fluid_volume_accounting(&session.state).unwrap();
    let before = snapshot(&session);
    assert!(primitive_command(&mut session, "water").contains("jar extend 2 from 1 | ready"));
    for invalid in [
        "jar extend 1 from 1",
        "jar extend 2",
        "jar extend 2 from 99",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let report = primitive_command(&mut session, "jar extend 2 from 1");
    assert!(
        report.contains("Extended stationary stone water bank to 2000 mL capacity"),
        "{report}"
    );
    let record = session.state.fluid().get_store(jar).unwrap();
    assert!(record.is_stone_water_bank());
    assert_eq!(
        record.jar_body_mass(),
        STONE_WATER_JAR_BODY_MASS.checked_add(STONE_WATER_JAR_BODY_MASS)
    );
    assert_eq!(record.stored_volume(), WATER_JAR_CAPACITY);
    assert_eq!(record.capacity(), Volume::from_microliters(2_000_000));
    assert!(session.state.fluid().collects_rain(jar));
    assert!(
        primitive_command(&mut session, "look").contains("Placed stationary stone water bank here")
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        water
    );
    let before = snapshot(&session);
    for invalid in ["jar take 2", "jar recover 2 to 1", "jar extend 2 from 1"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for branch in [&mut session, &mut restored] {
        primitive_command(branch, "pour 1 2 fill");
        assert_eq!(
            branch.state.fluid().get_store(jar).unwrap().stored_volume(),
            Volume::from_microliters(2_000_000)
        );
        let before = snapshot(branch);
        assert!(
            branch
                .command("jar reduce 2 to 1")
                .unwrap_err()
                .contains("remove enough water")
        );
        assert_eq!(snapshot(branch), before);
        primitive_command(branch, "pour 2 1 1000");
        let before = snapshot(branch);
        assert!(primitive_command(branch, "water").contains("jar reduce 2 to 1 | ready"));
        for invalid in ["jar reduce 1", "jar reduce 2 to 99"] {
            assert!(branch.command(invalid).is_err(), "{invalid}");
            assert_eq!(snapshot(branch), before);
        }
        let temperature = branch
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .contents()
            .unwrap()
            .temperature();
        let receipt = primitive_command(branch, "jar reduce 2 to 1");
        assert!(
            receipt.contains("Reduced stone vessel to 1000 mL capacity; recovered 2400 g"),
            "{receipt}"
        );
        let record = branch.state.fluid().get_store(jar).unwrap();
        assert!(!record.is_stone_water_bank());
        assert_eq!(record.capacity(), WATER_JAR_CAPACITY);
        assert_eq!(record.stored_volume(), WATER_JAR_CAPACITY);
        assert_eq!(record.contents().unwrap().temperature(), temperature);
        assert!(branch.state.fluid().collects_rain(jar));
        primitive_command(branch, "jar take 2");
        assert_eq!(branch.state.logistics().carried_water_jar(), Some(jar));
        primitive_command(branch, "jar drop");
        primitive_command(branch, "pour 2 1 1000");
        assert!(primitive_command(branch, "jar recover 2 to 1").contains("Recovered 2400 g"));
        let ground = deep_hearth::logistics::player_open_ground_stockpile(&branch.state).unwrap();
        assert_eq!(
            branch
                .state
                .inventory()
                .get_stockpile(ground)
                .unwrap()
                .get_mass(CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY)),
            Mass::from_milligrams(4_800_000)
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&branch.state).unwrap(),
            water
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&restored));
}

#[test]
fn natural_stone_water_jar_precedes_ceramic_workshop() {
    use deep_hearth::fluid::STONE_WATER_JAR_BODY_MASS;
    use deep_hearth::world::HabitatKind;
    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek via s 4 w 6 rugged",
        "gather 1 max",
        "wait finish",
        "craft 29",
        "wait finish",
    ] {
        primitive_command(&mut session, command);
    }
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
    let before = snapshot(&session);
    assert!(session.command("jar create").is_err());
    assert_eq!(snapshot(&session), before);
    assert!(
        primitive_command(&mut session, "jar create stone")
            .contains("Created empty stone water jar")
    );
    assert!(primitive_command(&mut session, "look").contains("Placed stone water jar here"));
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|s| s.is_stone_water_jar())
        .unwrap()
        .id();
    let reserved = STONE_WATER_JAR_BODY_MASS
        .checked_add(Mass::from_milligrams(1_000_000))
        .unwrap();
    assert!(
        primitive_command(&mut session, "jar take 1").contains("3400 g full-load pack reservation")
    );
    assert_eq!(
        assess_player_carrying(&session.state).unwrap().water_jar(),
        STONE_WATER_JAR_BODY_MASS
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .capacity(),
        capacity.checked_sub(reserved).unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    primitive_command(&mut session, "trek via e 11 s 9 rugged");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-212, -9, -246)
    );
    let local = session
        .state
        .available_local_fluid_stores()
        .collect::<Vec<_>>();
    let basin_index = local.iter().position(|s| !s.is_water_jar()).unwrap() + 1;
    let jar_index = local.iter().position(|s| s.id() == jar).unwrap() + 1;
    let water = calculate_fluid_volume_accounting(&session.state).unwrap();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let mut copy = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let fill = format!("pour {basin_index} {jar_index} fill");
    for branch in [&mut session, &mut copy] {
        assert!(primitive_command(branch, &fill).contains("Poured 1000 mL"));
        assert_eq!(
            assess_player_carrying(&branch.state).unwrap().water_jar(),
            reserved
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&branch.state).unwrap(),
            water
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        assert!(
            primitive_command(branch, "inventory")
                .contains("Carried stone water jar: 1000 / 1000 mL")
        );
        let before = snapshot(branch);
        let drink = primitive_command(branch, "drink");
        assert!(drink.contains("natural spring basin"), "{drink}");
        assert!(
            drink.contains("1000 mL available | 20 C | carried stone water jar"),
            "{drink}"
        );
        assert!(!drink.contains("ceramic"), "{drink}");
        assert_eq!(snapshot(branch), before);
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
        primitive_command(branch, "jar drop");
        let before = snapshot(branch);
        let drink = primitive_command(branch, "drink");
        assert!(
            drink.contains("1000 mL available | 20 C | ground stone water jar"),
            "{drink}"
        );
        assert_eq!(snapshot(branch), before);
        assert_eq!(
            branch
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .capacity(),
            capacity
        );
        let local = branch
            .state
            .available_local_fluid_stores()
            .collect::<Vec<_>>();
        let basin_index = local.iter().position(|s| !s.is_water_jar()).unwrap() + 1;
        let jar_index = local.iter().position(|s| s.id() == jar).unwrap() + 1;
        let before = snapshot(branch);
        assert!(branch.command(&format!("jar recover {jar_index}")).is_err());
        assert_eq!(snapshot(branch), before);
        primitive_command(branch, &format!("pour {jar_index} {basin_index} fill"));
        assert!(
            primitive_command(branch, &format!("jar recover {jar_index}"))
                .contains("Recovered 2400 g carved stone provisions crock body")
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&branch.state).unwrap(),
            water
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&copy));
}

#[test]
fn dry_scrub_expedition_discovers_a_finite_spring_and_watches_recharge() {
    use deep_hearth::world::HabitatKind;
    let mut session = Session::new_natural_in_habitat(24318, Some(HabitatKind::DryScrub)).unwrap();
    for command in [
        "trek n 24 rugged water",
        "trek e 24 rugged water",
        "trek w 6 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek e 9 rugged steady",
        "trek n 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek e 32 rugged water",
        "trek s 3 rugged steady",
        "trek e 32 rugged water",
        "trek e 32 rugged water",
        "trek e 8 rugged steady",
        "trek s 4 rugged steady",
    ] {
        primitive_command(&mut session, command);
    }
    let basin = session
        .state
        .available_local_fluid_stores()
        .find(|s| {
            deep_hearth::fluid::player_water_collection_status(
                &session.registries,
                &session.state,
                s.id(),
            )
            .is_some_and(|status| status.natural_basin)
        })
        .unwrap()
        .id();
    let position = session.player_position().unwrap();
    let full = snapshot(&session);
    assert!(
        primitive_command(&mut session, "wait collect 1 fill")
            .contains("Natural spring basin already meets the target")
    );
    assert_eq!(snapshot(&session), full);
    for command in [
        "wait boundary",
        "drink 1 750",
        "wait finish",
        "drink 1 553.159",
        "wait finish",
    ] {
        primitive_command(&mut session, command);
    }
    assert!(
        session
            .state
            .fluid()
            .get_store(basin)
            .unwrap()
            .stored_volume()
            .is_zero()
    );
    assert!(primitive_command(&mut session, "drink").contains("Dry natural spring basin here"));
    let catalog = primitive_command(&mut session, "water");
    assert!(
        catalog.contains("wait collect 1 ML|fill | watch natural recharge"),
        "{catalog}"
    );
    let before = snapshot(&session);
    assert!(session.command("wait collect 1 0").is_err());
    assert!(session.command("wait collect 1 1303.160").is_err());
    assert_eq!(snapshot(&session), before);
    let departure = primitive_command(&mut session, "trek n 1 rugged basin");
    assert!(
        departure.contains("Dry basin search complete: no newly visible"),
        "{departure}"
    );
    let remote = primitive_command(&mut session, "look");
    assert!(remote.contains("Visible dry spring basin"), "{remote}");
    assert!(
        !remote.contains("Visible water") && !remote.contains("1303.159 mL"),
        "{remote}"
    );
    let remote_before = snapshot(&session);
    assert!(session.command("wait collect 1 fill").is_err());
    assert_eq!(snapshot(&session), remote_before);
    assert!(session.command("trek s 1 rugged water basin").is_err());
    assert_eq!(snapshot(&session), remote_before);
    let mut combined_search = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&remote_before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let combined = primitive_command(&mut combined_search, "trek via s 1 rugged spring");
    assert!(
        combined.contains("Spring search complete: no newly visible natural spring")
            && combined.contains("A dry spring basin is at your destination"),
        "{combined}"
    );
    let arrival = primitive_command(&mut session, "trek s 1 rugged basin");
    assert_eq!(snapshot(&combined_search), snapshot(&session));
    assert!(
        arrival.contains("A dry spring basin is at your destination"),
        "{arrival}"
    );
    assert!(
        arrival.contains("No standing water is available"),
        "{arrival}"
    );
    assert_eq!(session.player_position().unwrap(), position);
    let before = calculate_fluid_volume_accounting(&session.state).unwrap();
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let tick = session.state.tick();
    let receipt = primitive_command(&mut session, "wait collect 1 0.001");
    assert!(receipt.contains("Natural spring basin:"), "{receipt}");
    assert_eq!(
        receipt,
        primitive_command(&mut replay, "wait collect 1 0.001")
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(session.state.tick().value() > tick.value());
    assert!(session.state.tick().value() <= tick.value() + 1000);
    let after = calculate_fluid_volume_accounting(&session.state).unwrap();
    assert_eq!(
        after.total().microliters()
            - after.rainwater_ingress().microliters()
            - after.snowwater_ingress().microliters(),
        before.total().microliters()
            - before.rainwater_ingress().microliters()
            - before.snowwater_ingress().microliters()
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

fn natural_ceramic_workshop() -> Session {
    let mut session = Session::new_natural_in_habitat(
        13_997_539_925_028_657_662,
        Some(deep_hearth::world::HabitatKind::MixedWoodland),
    )
    .unwrap();
    // Replayed natural-world route: gather stone, timber and clay, then
    // establish the ceramic workshop at an accessible stone exposure.
    for command in [
        "trek w 2 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 4 rugged steady",
        "trek n 5 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 14",
        "wait finish",
        "trek e 6 rugged steady",
        "trek s 20 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 101",
        "wait finish",
        "craft 61 2",
        "wait finish",
        "trek e 8 rugged steady",
        "trek s 5 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 6 rugged steady",
        "trek n 10 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "assemble 61",
        "build-heat 16",
        "build-heat 17",
    ] {
        primitive_command(&mut session, command);
    }
    session
}

#[test]
fn empty_crafted_jar_is_a_visible_landmark_without_remote_custody() {
    let mut session = natural_ceramic_workshop();
    for command in [
        "feed-heat 1 3",
        "heat 102 auto 1 1",
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "jar create",
    ] {
        primitive_command(&mut session, command);
    }
    let site = session.player_position().unwrap();
    assert!(
        primitive_command(&mut session, "look")
            .contains("Placed ceramic water jar here (use 'water')")
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let volume = calculate_fluid_volume_accounting(&session.state).unwrap();
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|store| store.is_water_jar())
        .unwrap()
        .id();
    primitive_command(&mut session, "trek s 1 rugged steady");
    let before = snapshot(&session);
    let visible = primitive_command(&mut session, "look");
    assert!(
        visible.contains("Visible ceramic water jar 1 north, 1 up at (-343,-2,97)"),
        "{visible}"
    );
    assert!(!visible.contains("0 / 1000 mL"), "{visible}");
    assert!(!primitive_command(&mut session, "water").contains("ground ceramic water jar"));
    assert!(session.command("jar take 1").is_err());
    assert_eq!(snapshot(&session), before);
    primitive_command(&mut session, "trek n 1 rugged steady");
    assert_eq!(session.player_position().unwrap(), site);
    primitive_command(&mut session, "jar take 1");
    assert!(!primitive_command(&mut session, "look").contains("Placed ceramic water jar"));
    primitive_command(&mut session, "trek s 1 rugged steady");
    assert!(!primitive_command(&mut session, "look").contains("Visible ceramic water jar"));
    primitive_command(&mut session, "jar drop");
    assert!(
        primitive_command(&mut session, "look")
            .contains("Placed ceramic water jar here (use 'water')")
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    let after = calculate_fluid_volume_accounting(&session.state).unwrap();
    assert_eq!(
        after.total().microliters() - after.rainwater_ingress().microliters(),
        volume.total().microliters() - volume.rainwater_ingress().microliters()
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
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_camp_collects_and_drinks_rain_from_a_crafted_jar() {
    let mut session = natural_ceramic_workshop();
    for command in [
        "feed-heat 1 3",
        "heat 102 auto 1 1",
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "jar create",
    ] {
        primitive_command(&mut session, command);
    }
    let unsupplied = snapshot(&session);
    assert!(session.command("wait collect 1 10").is_err());
    assert_eq!(snapshot(&session), unsupplied);
    let catalog = primitive_command(&mut session, "jar collect 1");
    assert!(
        catalog.contains("wait collect 1 ML|fill | watch for a target volume"),
        "{catalog}"
    );
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|s| s.is_water_jar())
        .unwrap()
        .id();
    let initial = snapshot(&session);
    let before = calculate_fluid_volume_accounting(&session.state).unwrap();
    for invalid in [
        "jar collect 1",
        "wait collect 1 0",
        "wait collect 1 1000.001",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), initial);
    }
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&initial)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let kiln_expires = session.state.tick().value()
        + deep_hearth::energy::project_player_nearby_warmth_loss_horizon(
            &session.registries,
            &session.state,
        )
        .unwrap()
        .value();
    let interrupted = primitive_command(&mut session, "wait collect 1 10");
    assert!(
        interrupted.contains("a nearby fire stopped providing warmth"),
        "{interrupted}"
    );
    assert_eq!(session.state.tick().value(), kiln_expires);
    assert_eq!(
        interrupted,
        primitive_command(&mut replay, "wait collect 1 10")
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    let output = primitive_command(&mut session, "wait collect 1 10");
    assert!(
        output.contains("Rain collector: 10 / 10 mL (target reached)"),
        "{output}"
    );
    assert_eq!(output, primitive_command(&mut replay, "wait collect 1 10"));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(
        session.state.fluid().rainwater_received_ul()
            >= before.rainwater_ingress().microliters() + 10_000
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume()
            .microliters(),
        10_000
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state)
            .unwrap()
            .total()
            .microliters(),
        before.total().microliters() + session.state.fluid().rainwater_received_ul()
            - before.rainwater_ingress().microliters()
    );
    let reached = snapshot(&session);
    assert!(
        primitive_command(&mut session, "wait collect 1 10").contains("already meets the target")
    );
    assert_eq!(snapshot(&session), reached);
    assert!(primitive_command(&mut session, "jar take 1").contains("paused while carried"));
    let carried = snapshot(&session);
    assert!(session.command("wait collect 1 20").is_err());
    assert_eq!(snapshot(&session), carried);
    assert!(primitive_command(&mut session, "drink 1 10").contains("Drinking 10 mL"));
    finish_primitive_work(&mut session);
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume(),
        Volume::ZERO
    );
    assert!(
        session.state.fluid().rainwater_received_ul()
            >= before.rainwater_ingress().microliters() + 10_000
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state)
            .unwrap()
            .total()
            .microliters(),
        before.total().microliters() + session.state.fluid().rainwater_received_ul()
            - before.rainwater_ingress().microliters()
    );
    primitive_command(&mut session, "jar drop");
    primitive_command(&mut session, "jar stop-rain 1");
    primitive_command(&mut session, "jar recover 1");
    assert!(session.state.fluid().get_store(jar).is_none());
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn damp_grove_collection_watch_preserves_warmth_and_discloses_finite_yield() {
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::world::HabitatKind;

    // Played route from a natural damp-grove start through two gathered stone
    // exposures, deadwood, clay, a kiln, a cooling bed and a ceramic jar.
    let mut session = Session::new_natural_in_habitat(24318, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek s 6 rugged steady",
        "trek e 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek s 1 rugged steady",
        "trek w 1 rugged steady",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 2",
        "trek w 12 rugged steady",
        "trek s 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "begin craft 61 3",
        "wait finish",
        "begin craft 101",
        "wait finish",
        "trek e 12 rugged steady",
        "trek n 2 rugged steady",
        "trek e 2 rugged steady",
        "trek n 1 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek n 8 rugged steady",
        "trek e 2 rugged steady",
        "trek n 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "begin craft 14",
        "wait finish",
        "assemble 61",
        "build-heat 16",
        "build-heat 17",
        "ground",
        "feed-heat 1 2",
        "begin heat 102 auto 1 1 to 1",
        "wait finish",
        "begin heat 104 auto 1 2 to 1",
        "wait finish",
        "jar create from 1",
        "jar collect 1",
        "build-fire",
    ] {
        primitive_command(&mut session, command);
    }
    let checkpoint = snapshot(&session);
    let catalog = primitive_command(&mut session, "water");
    assert!(
        catalog.contains("0.1 mL/3.6 s in rain, 0.5 mL/3.6 s in downpour"),
        "{catalog}"
    );
    assert!(
        catalog.contains("10h 0m of continuous rain or 2h 0m of continuous downpour"),
        "{catalog}"
    );
    assert!(
        catalog.contains("Current weather: dry | up to 0 mL/3.6 s"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), checkpoint);

    let restore = |saved: &[u8]| {
        let registries = build_registries();
        let state = serde_json::from_slice::<LoadedSaveEnvelope>(saved)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        Session {
            registries,
            state,
            seed: None,
        }
    };
    let mut long = restore(&checkpoint);
    primitive_command(&mut long, "feed-heat 1 2");
    primitive_command(&mut long, "feed-fire 1 2");
    let start = long.state.control_tick().value();
    let receipt = primitive_command(&mut long, "wait collect 1 fill");
    assert!(
        receipt.contains("Collection watch reached its one-hour limit."),
        "{receipt}"
    );
    assert_eq!(
        long.state.control_tick().value() - start,
        crate::text_play::activity::COMPLETION_WAIT_LIMIT
    );
    primitive_command(&mut session, "feed-fire 1 2 50");
    let fire = project_player_nearby_warmth_sources(&session.registries, &session.state)
        .into_iter()
        .find(|source| source.definition() == deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE)
        .unwrap();
    let runway = passive_dissipation_ticks_until_empty(
        &session.registries,
        fire.definition(),
        fire.stored(),
    )
    .unwrap()
    .unwrap()
    .value();
    let expires = session.state.tick().value() + runway;
    let mut replay = restore(&snapshot(&session));
    let receipt = primitive_command(&mut session, "wait collect 1 fill");
    assert!(
        receipt
            .contains("Water collection watch interrupted: a nearby fire stopped providing warmth"),
        "{receipt}"
    );
    assert!(
        receipt.contains("Collection watch interrupted before the target."),
        "{receipt}"
    );
    assert!(!receipt.contains("Warnings: cold exposure"), "{receipt}");
    assert_eq!(session.state.tick().value(), expires);
    assert_eq!(
        session
            .state
            .energy()
            .get_store(fire.store())
            .unwrap()
            .stored(),
        deep_hearth::core::quantity::Energy::ZERO
    );
    assert_eq!(
        receipt,
        primitive_command(&mut replay, "wait collect 1 fill")
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_wilderness_reaches_portable_water_without_provisioned_resources() {
    let mut session = natural_ceramic_workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let old_index = stack_index(&session, green);
    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(
            &session,
            CommodityKey::new(MATERIAL_WOOD, deep_hearth::content::FORM_CHIP)
        )
    );
    primitive_command(&mut session, &fuel);
    assert_ne!(stack_index(&session, green), old_index);
    let fueled = snapshot(&session);
    assert!(
        session
            .command(&format!("heat 102 {old_index} 1 1"))
            .is_err()
    );
    assert_eq!(snapshot(&session), fueled);
    for command in [
        "heat 102 auto 1 1",
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "jar create",
        "jar take 1",
        "trek n 25 rugged steady",
    ] {
        primitive_command(&mut session, command);
    }
    let water = primitive_command(&mut session, "water");
    assert!(
        water.contains("1. natural spring basin | 1763.586"),
        "{water}"
    );
    assert!(
        water.contains("2. carried ceramic water jar | 0 / 1000 mL"),
        "{water}"
    );
    let before_fill = calculate_fluid_volume_accounting(&session.state).unwrap();
    assert!(primitive_command(&mut session, "pour 1 2 fill").contains("Poured 1000 mL"));
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        before_fill
    );
    for command in ["drink 1", "wait finish", "trek s 1 rugged steady"] {
        primitive_command(&mut session, command);
    }
    let remote = primitive_command(&mut session, "drink");
    assert!(
        remote.contains("1000 mL available | 20 C | carried ceramic water jar"),
        "{remote}"
    );
    primitive_command(&mut session, "drink 1");
    primitive_command(&mut session, "wait finish");
    let remaining = primitive_command(&mut session, "water");
    assert!(
        remaining.contains("carried ceramic water jar | 750 / 1000 mL"),
        "{remaining}"
    );
    primitive_command(&mut session, "wait boundary");
    primitive_command(&mut session, "wait 1");
    let unsettled = snapshot(&session);
    let rejection = session.command("drink 1 250.125").unwrap_err();
    assert!(rejection.contains("'wait boundary'"), "{rejection}");
    assert_eq!(snapshot(&session), unsettled);
    primitive_command(&mut session, "wait boundary");
    let before = snapshot(&session);
    let conserved = calculate_fluid_volume_accounting(&session.state).unwrap();
    for (invalid, expected) in [
        (
            "drink 1 249.999",
            "Drink of 249.999 mL is below the minimum of 250 mL.",
        ),
        (
            "drink 1 750.001",
            "Drink of 750.001 mL exceeds the limit of 750 mL.",
        ),
    ] {
        assert_eq!(session.command(invalid).unwrap_err(), expected);
        assert_eq!(snapshot(&session), before);
    }
    assert!(session.command("drink 1 250.0001").is_err());
    assert_eq!(snapshot(&session), before);
    assert!(primitive_command(&mut session, "drink 1 250.125").contains("Drinking 250.125 mL"));
    let jar = session.state.logistics().carried_water_jar().unwrap();
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume()
            .microliters(),
        499_875
    );
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        finish_primitive_work(&mut session),
        finish_primitive_work(&mut replay)
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state)
            .unwrap()
            .total(),
        conserved.total()
    );
    assert!(primitive_command(&mut session, "status").contains("vitality 100%"));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_terrace_scoop_fills_a_gathered_jar_from_a_lower_spring() {
    let mut session = natural_ceramic_workshop();
    for command in [
        "feed-heat 1 3",
        "heat 102 auto 1 1",
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "jar create",
        "jar take 1",
        "trek n 25 rugged steady",
        "trek n 15 rugged steady",
        "trek n 1 rugged steady",
        "center",
    ] {
        primitive_command(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-343, -5, 56)
    );
    let before = snapshot(&session);
    let water = primitive_command(&mut session, "water");
    assert!(
        water.contains("Scoop 1. lower natural spring at (-343,-6,57)"),
        "{water}"
    );
    assert!(
        water.contains("2257.087 mL available | 1000 mL ready"),
        "{water}"
    );
    assert!(!water.contains("Down 1."), "{water}");
    for invalid in [
        "scoop 1 1000.001",
        "scoop 1 0",
        "scoop 2 fill",
        "pour-down 1 fill",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let volume = calculate_fluid_volume_accounting(&session.state).unwrap();
    let heat = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .total()
        .unwrap();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for (command, expected) in [
        ("scoop 1 250.125", "Scooped 250.125 mL from lower spring"),
        ("scoop 1 fill", "Scooped 749.875 mL from lower spring"),
    ] {
        let output = primitive_command(&mut session, command);
        assert!(output.contains(expected), "{output}");
        assert_eq!(output, primitive_command(&mut replay, command));
        assert_eq!(snapshot(&session), snapshot(&replay));
    }
    let jar = session.state.logistics().carried_water_jar().unwrap();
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
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        volume
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&session.registries, &session.state)
            .unwrap()
            .total()
            .unwrap(),
        heat
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    primitive_command(&mut session, "trek n 1 rugged steady");
    assert!(!primitive_command(&mut session, "water").contains("Scoop 1."));
    assert!(session.command("scoop 1 fill").is_err());
    assert!(
        primitive_command(&mut session, "drink")
            .contains("1000 mL available | 20 C | carried ceramic water jar")
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

fn two_jar_terrace(fill: bool) -> (Session, deep_hearth::fluid::FluidStoreId) {
    let mut session = natural_ceramic_workshop();
    for command in [
        "craft 101",
        "wait finish",
        "feed-heat 1 2",
        "heat 102 auto 1 1 1600",
        "wait finish",
        "wait finish",
        "heat 102 auto 1 1 1600",
        "wait finish",
        "heat 104 auto 1 2 1600",
        "wait finish",
        "heat 104 5 1 2 1600",
        "wait finish",
        "jar create",
        "jar take 1",
        "trek n 25 rugged steady",
    ] {
        primitive_command(&mut session, command);
    }
    if fill {
        primitive_command(&mut session, "pour 1 2 fill");
    }
    for command in ["trek n 1 rugged steady", "jar create"] {
        primitive_command(&mut session, command);
    }
    let destination = session
        .state
        .available_local_fluid_stores()
        .find(|record| {
            record.is_water_jar()
                && Some(record.id()) != session.state.logistics().carried_water_jar()
        })
        .unwrap()
        .id();
    primitive_command(&mut session, "trek s 1 rugged steady");
    (session, destination)
}

#[test]
fn natural_water_haul_matches_manual_round_trips() {
    let (mut session, destination) = two_jar_terrace(false);
    let before = snapshot(&session);
    let restore = || Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut manual = restore();
    let mut refused = restore();
    let jar = session.state.logistics().carried_water_jar().unwrap();
    let source = session
        .state
        .available_local_fluid_stores()
        .find(|record| !record.is_water_jar())
        .unwrap()
        .id();
    let local_row = |session: &Session, id| {
        session
            .state
            .available_local_fluid_stores()
            .position(|record| record.id() == id)
            .unwrap()
            + 1
    };
    for command in [
        "haul water 0 1000 500 to 999 via n 1 rugged",
        "haul water 1 0 500 to 999 via n 1 rugged",
        "haul water 1 1000 0 to 999 via n 1 rugged",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let command = format!(
        "haul water {} 1000 500 to {} via n 1 rugged",
        local_row(&session, source),
        destination.value()
    );
    let report = primitive_command(&mut session, &command);
    assert!(
        report.contains("Water haul: 1000 of 1000 mL delivered in 2 completed trips."),
        "{report}"
    );
    let mut after_first_load = None;
    for trip in 0..2 {
        let pour = format!(
            "pour {} {} 500",
            local_row(&manual, source),
            local_row(&manual, jar)
        );
        primitive_command(&mut manual, &pour);
        primitive_command(&mut manual, "trek via n 1 rugged");
        if trip == 0 {
            after_first_load = Some(snapshot(&manual));
        }
        let pour = format!(
            "pour {} {} 500",
            local_row(&manual, jar),
            local_row(&manual, destination)
        );
        primitive_command(&mut manual, &pour);
        if trip == 0 {
            primitive_command(&mut manual, "trek via s 1 rugged");
        }
    }
    assert_eq!(snapshot(&session), snapshot(&manual));
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(destination)
            .unwrap()
            .stored_volume(),
        WATER_JAR_CAPACITY
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        calculate_fluid_volume_accounting(&manual.state).unwrap()
    );
    let command = format!(
        "haul water {} 500 500 to 999 via n 1 rugged",
        local_row(&refused, source)
    );
    let report = primitive_command(&mut refused, &command);
    assert!(report.contains("fluid store #999 is not local"), "{report}");
    assert!(
        report.contains("Water haul: 0 of 500 mL delivered in 0 completed trips."),
        "{report}"
    );
    assert_eq!(
        refused
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume(),
        Volume::from_microliters(500_000)
    );
    assert_eq!(snapshot(&refused), after_first_load.unwrap());
    for branch in [&session, &refused] {
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

#[test]
fn natural_terrace_pour_fills_a_second_gathered_jar() {
    use deep_hearth::fluid::{PlayerFluidTransferRoute, player_fluid_transfer_routes};

    let (mut session, _) = two_jar_terrace(true);
    let before = snapshot(&session);
    let routes = player_fluid_transfer_routes(&session.registries, &session.state).unwrap();
    let route = routes
        .into_iter()
        .find(|r| r.route() == PlayerFluidTransferRoute::AdjacentTerraceDown)
        .unwrap();
    assert!(
        primitive_command(&mut session, "water")
            .contains("Down 1. carried ceramic water jar -> lower ground ceramic water jar")
    );
    assert_eq!(snapshot(&session), before);
    let water = calculate_fluid_volume_accounting(&session.state).unwrap();
    let energy = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .total()
        .unwrap();
    assert!(session.command("pour-down 1 1000.001").is_err());
    assert_eq!(snapshot(&session), before);
    assert!(primitive_command(&mut session, "pour-down 1 250").contains("Poured 250 mL downhill"));
    assert!(primitive_command(&mut session, "pour-down 1 fill").contains("Poured 750 mL downhill"));
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(route.source())
            .unwrap()
            .stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(route.destination())
            .unwrap()
            .stored_volume(),
        WATER_JAR_CAPACITY
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&session.state).unwrap(),
        water
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&session.registries, &session.state)
            .unwrap()
            .total()
            .unwrap(),
        energy
    );
    primitive_command(&mut session, "trek n 1 rugged steady");
    assert!(
        primitive_command(&mut session, "water")
            .contains("ground ceramic water jar | 1000 / 1000 mL")
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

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
    primitive_command(&mut session, "ground");
    let cooling = format!("heat 104 {} 1 2 to 1", stack_index(&session, fired));
    primitive_command(&mut session, &cooling);
    finish_primitive_work(&mut session);
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&session.state).unwrap();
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
    assert!(primitive_command(&mut session, "water").contains("jar create from 1 | ready"));
    assert_eq!(snapshot(&session), before_catalog);
    assert!(session.command("jar create").is_err());
    assert_eq!(snapshot(&session), before_catalog);
    primitive_command(&mut session, "jar create from 1");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(fired),
        Mass::ZERO
    );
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
    assert!(primitive_command(&mut session, "water").contains("jar recover 1 to 1 | ready"));
    primitive_command(&mut session, "jar recover 1 to 1");
    assert!(session.state.fluid().get_store(jar).is_none());
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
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
            .get_mass(fired),
        Mass::ZERO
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
