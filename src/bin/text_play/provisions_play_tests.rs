//! Ordinary food selection and local stored meal proof through text play.

use super::*;
use deep_hearth::content::{
    FORM_FOOD, FORM_WINTER_PROVISIONS, MATERIAL_BERRIES, MATERIAL_WILD_NUTS,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;

fn play(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .0
}

#[test]
fn damp_grove_forage_can_be_sorted_staged_and_eaten() {
    use deep_hearth::content::{FORM_CHIP, FORM_SORTED_FORAGE, MATERIAL_EDIBLE_FUNGI};
    use deep_hearth::survival::{FoodFreshness, assess_food_freshness};

    let mut session = Session::new_natural(4_722_721_957_332_566_610).unwrap();
    for command in [
        "trek via w 4 n 2 rugged",
        "trek w 6 rugged steady",
        "trek via w 4 s 1 rugged",
        "gather 1 500",
        "wait finish",
        "trek n 7 rugged steady",
        "trek via e 4 n 7 rugged",
        "gather 1 200",
        "wait finish",
        "ground",
    ] {
        play(&mut session, command);
    }
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let ground = inventory.local_containers()[0].stockpile();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(play(&mut session, "recipes find berries").contains("128. sort sound berries"));
    assert!(play(&mut session, "recipes find fungi").contains("131. trim woodland fungi"));
    for (process, material, input, prepared, waste) in [
        (128, MATERIAL_BERRIES, 500_000, 450_000, 50_000),
        (131, MATERIAL_EDIBLE_FUNGI, 200_000, 85_000, 15_000),
    ] {
        let raw = CommodityKey::new(material, FORM_FOOD);
        let sorted = CommodityKey::new(material, FORM_SORTED_FORAGE);
        let before = session.state.tick();
        let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
        let index = inventory
            .carried()
            .stacks()
            .iter()
            .position(|stack| stack.commodity() == raw)
            .unwrap()
            + 1;
        play(
            &mut session,
            &format!("begin craft {process} from {index} waste 1"),
        );
        let pending = snapshot(&session);
        let mut replay = Session {
            registries: build_registries(),
            state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
                .unwrap()
                .into_state(&session.registries)
                .unwrap(),
            seed: None,
        };
        play(&mut session, "wait finish");
        play(&mut replay, "wait finish");
        assert_eq!(snapshot(&session), snapshot(&replay));
        assert!(session.state.tick() > before);
        let pile = session.state.inventory().get_stockpile(pack).unwrap();
        assert_eq!(pile.get_mass(sorted), Mass::from_milligrams(prepared));
        assert_eq!(
            pile.get_mass(raw),
            Mass::from_milligrams(input - prepared - waste)
        );
        assert_eq!(
            session
                .state
                .inventory()
                .get_stockpile(ground)
                .unwrap()
                .get_mass(CommodityKey::new(material, FORM_CHIP)),
            Mass::from_milligrams(waste)
        );
        let lot = session
            .state
            .inventory()
            .lot_ids(pack)
            .find(|id| session.state.inventory().get_lot(*id).unwrap().commodity() == sorted)
            .unwrap();
        assert!(
            matches!(assess_food_freshness(&session.registries, &session.state, lot),
            Ok(FoodFreshness::Fresh { age, .. }) if age.value() > 0)
        );
    }
    let food = play(&mut session, "eat");
    assert!(food.contains("sorted sound berries | 450 g"), "{food}");
    assert!(
        food.contains("trimmed sound woodland fungi | 85 g"),
        "{food}"
    );
    assert!(!food.contains("fungal trimmings"), "{food}");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|stack| {
            stack.commodity() == CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_SORTED_FORAGE)
        })
        .unwrap()
        + 1;
    play(&mut session, &format!("begin eat {index} 85"));
    play(&mut session, "wait finish");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_SORTED_FORAGE)),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_travel_camp_trims_then_cooks_fungi_without_resetting_age() {
    use deep_hearth::content::{
        FORM_CHIP, FORM_COOKED_SORTED_FORAGE, FORM_LOG, FORM_SORTED_FORAGE, MATERIAL_EDIBLE_FUNGI,
        MATERIAL_WOOD,
    };
    use deep_hearth::survival::{FoodFreshness, assess_food_freshness};
    let mut session = Session::new_natural(17_999_658_758_540_519_495).unwrap();
    for command in [
        "trek via w 4 n 6 rugged",
        "trek via w 5 s 2 rugged",
        "gather 1 max",
        "wait finish",
        "begin craft 134",
        "wait finish",
        "jar create travel",
        "jar take 1",
        "trek via w 3 n 4 rugged",
        "trek w 1 rugged steady",
        "pour 1 2 fill",
        "trek via e 2 n 1 rugged",
        "gather 1 max",
        "wait finish",
        "trek via n 2 e 6 rugged",
        "gather 1 300",
        "wait finish",
        "trek n 5 rugged steady",
        "gather 1 500",
        "wait finish",
        "begin craft 61",
        "wait finish",
        "trek via n 8 e 3 rugged",
        "gather 1 1000",
        "wait finish",
        "assemble 75",
        "build-heat 16",
        "ground",
        "wait boundary",
    ] {
        play(&mut session, command);
    }
    let trimmed = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_SORTED_FORAGE);
    let raw = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_FOOD);
    let cooked = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_COOKED_SORTED_FORAGE);
    let waste = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_CHIP);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let ground = inventory.local_containers()[0].stockpile();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let raw_index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == raw)
        .unwrap()
        + 1;
    play(
        &mut session,
        &format!("begin craft 131 3 from {raw_index} waste 1"),
    );
    play(&mut session, "wait finish");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(raw),
        Mass::ZERO
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(trimmed),
        Mass::from_milligrams(255_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(waste),
        Mass::from_milligrams(45_000)
    );
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let fuel_index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
        .unwrap()
        + 1;
    play(&mut session, &format!("feed-heat 1 {fuel_index}"));
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let energy = session.state.energy().get_store(store).unwrap().stored();
    let sources = deep_hearth::energy::project_player_nearby_warmth_sources(
        &session.registries,
        &session.state,
    );
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].store(), store);
    assert!(play(&mut session, "look").contains("Local warmth: fueled stone pit-kiln hearth"));
    assert!(play(&mut session, "fire").contains("(none at your current location"));
    assert!(play(&mut session, "thermal find fungi").contains("cook trimmed woodland fungi"));
    let lot = session
        .state
        .inventory()
        .lot_ids(pack)
        .find(|id| session.state.inventory().get_lot(*id).unwrap().commodity() == trimmed)
        .unwrap();
    let age = match assess_food_freshness(&session.registries, &session.state, lot).unwrap() {
        FoodFreshness::Fresh { age, .. } => age,
        other => panic!("unexpected freshness {other:?}"),
    };
    play(&mut session, "begin heat 136 auto 1 1 to 1");
    assert!(session.state.energy().get_store(store).unwrap().stored() < energy);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    play(&mut session, "wait finish");
    play(&mut replay, "wait finish");
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(trimmed),
        Mass::ZERO
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(cooked),
        Mass::from_milligrams(255_000)
    );
    let lot = session
        .state
        .inventory()
        .lot_ids(ground)
        .find(|id| session.state.inventory().get_lot(*id).unwrap().commodity() == cooked)
        .unwrap();
    assert!(
        matches!(assess_food_freshness(&session.registries, &session.state, lot), Ok(FoodFreshness::Fresh { age: cooked_age, .. }) if cooked_age >= age)
    );
    play(&mut session, "wait cool 1");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let stack = inventory.local_containers()[0]
        .stacks()
        .iter()
        .position(|s| s.commodity() == cooked)
        .unwrap()
        + 1;
    play(&mut session, &format!("begin eat 1:{stack} 100"));
    play(&mut session, "wait finish");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(cooked),
        Mass::from_milligrams(155_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_damp_grove_campfire_cooking_uses_finite_heat_and_cools_before_intake() {
    use deep_hearth::content::{FORM_COOKED_FOOD, FORM_LOG, MATERIAL_EDIBLE_FUNGI, MATERIAL_WOOD};
    use deep_hearth::survival::{FoodFreshness, assess_food_freshness};

    let mut session = Session::new_natural(4_722_721_957_332_566_610).unwrap();
    for command in [
        "trek via w 4 n 2 rugged",
        "trek w 6 rugged steady",
        "gather 1 1000",
        "wait finish",
        "trek via w 4 s 1 rugged",
        "trek n 7 rugged steady",
        "gather 1 2500",
        "wait finish",
        "trek via e 4 n 7 rugged",
        "gather 1 200",
        "wait finish",
        "assemble 75",
        "build-fire",
        "ground",
        "wait boundary",
    ] {
        play(&mut session, command);
    }
    let raw = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_FOOD);
    let cooked = CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_COOKED_FOOD);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let ground = inventory.local_containers()[0].stockpile();
    let fuel_index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
        .unwrap()
        + 1;
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    assert!(session.command("heat 133 auto 1 1 to 1").is_err());
    assert_eq!(snapshot(&session), before);
    assert_eq!(
        session
            .state
            .energy()
            .get_store(store)
            .unwrap()
            .definition(),
        deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE
    );
    assert!(play(&mut session, "fire").contains("thermal find cook"));
    play(&mut session, &format!("feed-fire 1 {fuel_index}"));
    let before = snapshot(&session);
    assert!(
        session
            .command("heat 133 auto 1 1")
            .unwrap_err()
            .contains("open ground")
    );
    assert_eq!(snapshot(&session), before);
    assert!(play(&mut session, "thermal find fungi").contains("cook woodland fungi"));
    let energy_before = session.state.energy().get_store(store).unwrap().stored();
    let age_before = session
        .state
        .inventory()
        .lot_ids(pack)
        .find(|id| session.state.inventory().get_lot(*id).unwrap().commodity() == raw)
        .and_then(|id| {
            match assess_food_freshness(&session.registries, &session.state, id).unwrap() {
                FoodFreshness::Fresh { age, .. } => Some(age.value()),
                _ => None,
            }
        })
        .unwrap();
    play(&mut session, "begin heat 133 auto 1 1 to 1");
    assert!(session.state.energy().get_store(store).unwrap().stored() < energy_before);
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    play(&mut session, "wait finish");
    play(&mut replay, "wait finish");
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(raw),
        Mass::ZERO
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(cooked),
        Mass::from_milligrams(200_000)
    );
    let lot = session
        .state
        .inventory()
        .lot_ids(ground)
        .find(|id| session.state.inventory().get_lot(*id).unwrap().commodity() == cooked)
        .unwrap();
    assert!(
        matches!(assess_food_freshness(&session.registries, &session.state, lot),
        Ok(FoodFreshness::Fresh { age, .. }) if age.value() >= age_before)
    );
    let before = snapshot(&session);
    assert!(session.command("eat 1:1 100").is_err());
    assert_eq!(snapshot(&session), before);
    let cooling = deep_hearth::inventory::project_player_ambient_solid_cooling(
        &session.registries,
        &session.state,
        ground,
    )
    .unwrap();
    assert!(cooling.ready_horizon().unwrap() > cooling.handling_horizon().unwrap());
    let report = play(&mut session, "wait cool 1");
    assert!(
        report.contains("within handling and food intake limits"),
        "{report}"
    );
    assert!(
        session
            .state
            .inventory()
            .get_lot(lot)
            .unwrap()
            .temperature()
            .millikelvin()
            <= 333_150
    );
    play(&mut session, "begin eat 1:1 100");
    play(&mut session, "wait finish");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(cooked),
        Mass::from_milligrams(100_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn aligned_exact_intake_matches_manual_boundaries() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "begin gather 1 500",
        "wait finish",
        "trek e 1 steady",
        "begin gather 1 500",
        "wait finish",
        "trek w 1 steady",
        "trek s 1 steady",
        "wait boundary",
    ] {
        play(&mut session, command);
    }
    assert_eq!(session.player_position().unwrap().x(), 9);
    assert_eq!(session.player_position().unwrap().z(), 9);
    let before = snapshot(&session);
    for invalid in ["begin eat 1", "begin eat wild nuts", "begin drink 1"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before, "{invalid} changed state");
    }
    assert!(play(&mut session, "eat").contains("prefix exact portions with 'begin'"));
    assert!(play(&mut session, "drink").contains("begin drink N ML"));
    for (command, receipt) in [
        ("eat berries 25.125", "Eating 25.125 g"),
        ("eat 2 30.375", "Eating 30.375 g"),
        ("meal 1 10.125 2 15.375", "Eating 25.5 g"),
        ("drink 1 250.125", "Drinking 250.125 mL"),
    ] {
        play(&mut session, "wait 1");
        let before = snapshot(&session);
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
        let mut manual = Session {
            registries: build_registries(),
            state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
                .unwrap()
                .into_state(&session.registries)
                .unwrap(),
            seed: None,
        };
        play(&mut manual, "wait boundary");
        assert!(play(&mut manual, command).contains(receipt));
        let output = play(&mut session, &format!("begin {command}"));
        assert!(output.contains("Begin: advanced"), "{output}");
        assert!(output.contains(receipt), "{output}");
        assert_eq!(snapshot(&manual), snapshot(&session), "{command}");
        play(&mut session, "wait finish");
        play(&mut manual, "wait finish");
        assert_eq!(snapshot(&manual), snapshot(&session), "{command}");
    }
}

#[test]
fn aligned_meal_never_substitutes_a_changed_inventory_selection() {
    use super::super::consumption::ExactIntakeOrder;

    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "begin gather 1 500",
        "wait finish",
        "trek e 1 steady",
        "begin gather 1 500",
        "wait finish",
        "ground",
    ] {
        play(&mut session, command);
    }
    let order = ExactIntakeOrder::resolve(&session, "eat", &["1", "100"]).unwrap();
    play(&mut session, "stash 1 berries");
    let before = snapshot(&session);
    assert!(order.start(&mut session).unwrap().is_none());
    assert_eq!(snapshot(&session), before);
}

#[test]
fn exact_mixed_meal_uses_local_custody_and_replays_without_rounding() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "ground",
        "stash 1 berries",
        "wait boundary",
    ] {
        play(&mut session, command);
    }
    let berry = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    let nut = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inv.carried().stockpile();
    let cache = inv.local_containers()[0].stockpile();
    let before = snapshot(&session);
    assert!(session.command("meal 1:1 20 1 20").is_err());
    assert_eq!(snapshot(&session), before);
    play(&mut session, "stash 1 wild nuts");
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let stacks = inv.local_containers()[0].stacks();
    let berry_index = stacks.iter().position(|s| s.commodity() == berry).unwrap() + 1;
    let nut_index = stacks.iter().position(|s| s.commodity() == nut).unwrap() + 1;
    let mass = |s: &Session, key| {
        s.state
            .inventory()
            .get_stockpile(cache)
            .unwrap()
            .get_mass(key)
    };
    let berry_before = mass(&session, berry);
    let nut_before = mass(&session, nut);
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for invalid in [
        format!("meal 1:{berry_index} 500.001"),
        format!("meal 1:{berry_index} 0.0001"),
        format!("meal 1:{berry_index} 0"),
        format!("meal 1:{berry_index} 300 1:{nut_index} 300"),
    ] {
        assert!(session.command(&invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    assert_eq!(
        session
            .command(&format!("meal 1:{berry_index} 9.999"))
            .unwrap_err(),
        "Meal of 9.999 g is below the minimum of 10 g."
    );
    assert_eq!(
        session
            .command(&format!("meal 1:{berry_index} 300 1:{nut_index} 300"))
            .unwrap_err(),
        "Meal of 600 g exceeds the limit of 500 g."
    );
    assert_eq!(snapshot(&session), before);
    play(&mut session, "wait 1");
    let unsettled = snapshot(&session);
    let rejection = session
        .command(&format!("meal 1:{berry_index} 25.125"))
        .unwrap_err();
    assert!(rejection.contains("'wait boundary'"), "{rejection}");
    assert_eq!(snapshot(&session), unsettled);
    play(&mut session, "wait boundary");
    let command = format!("meal 1:{berry_index} 25.125 1:{berry_index} 10 1:{nut_index} 40.375");
    assert!(play(&mut session, &command).contains("Eating 75.5 g"));
    assert_eq!(
        mass(&session, berry),
        berry_before
            .checked_sub(Mass::from_milligrams(35_125))
            .unwrap()
    );
    assert_eq!(
        mass(&session, nut),
        nut_before
            .checked_sub(Mass::from_milligrams(40_375))
            .unwrap()
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(nut),
        Mass::ZERO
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
        play(&mut session, "wait finish"),
        play(&mut replay, "wait finish")
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn named_exact_food_portion_matches_numbered_cohort_and_rejects_invalid_amounts() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "wait boundary",
    ] {
        play(&mut session, command);
    }
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let nut = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD);
    let index = inv
        .carried()
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == nut)
        .unwrap()
        + 1;
    let saved = snapshot(&session);
    for invalid in [
        "eat wild nuts 0",
        "eat wild nuts 0.0001",
        "eat wild nuts 500.001",
        "eat wild nuts bad",
        "eat unknown food 20",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), saved);
    }
    let mut numbered = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let named = play(&mut session, "eat WILD NUTS 25.125");
    assert!(named.contains("Eating 25.125 g"), "{named}");
    assert_eq!(named, play(&mut numbered, &format!("eat {index} 25.125")));
    assert_eq!(snapshot(&session), snapshot(&numbered));
    assert_eq!(
        play(&mut session, "wait finish"),
        play(&mut numbered, "wait finish")
    );
    assert_eq!(snapshot(&session), snapshot(&numbered));
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn intake_catalog_previews_the_actual_finite_portion_without_consuming_it() {
    let mut session = Session::new(42).unwrap();
    for command in ["trek e 1", "gather 1 max", "wait finish"] {
        play(&mut session, command);
    }
    let before = snapshot(&session);
    let food = play(&mut session, "eat");
    let portion = food
        .lines()
        .find_map(|line| line.split_once(" | preview: eat "))
        .unwrap()
        .1;
    assert_eq!(snapshot(&session), before);
    let report = play(&mut session, "eat 1");
    assert!(
        report.contains(&format!("Eating started: {portion}")),
        "{report}"
    );
    assert!(report.contains("Use 'wait finish'"), "{report}");
    let busy = snapshot(&session);
    let catalog = play(&mut session, "eat");
    assert!(
        catalog.contains("Finish the current task with 'wait finish'"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), busy);
    play(&mut session, "wait finish");
    play(&mut session, "trek s 1");
    let before = snapshot(&session);
    let water = play(&mut session, "drink");
    let portion = water
        .lines()
        .find_map(|line| line.split_once(" | preview: drink "))
        .unwrap()
        .1;
    assert_eq!(snapshot(&session), before);
    let report = play(&mut session, "drink 1");
    assert!(
        report.contains(&format!("Drinking started: {portion}")),
        "{report}"
    );
    assert!(report.contains("Use 'wait finish'"), "{report}");
    let busy = snapshot(&session);
    let catalog = play(&mut session, "drink");
    assert!(
        catalog.contains("Finish the current task with 'wait finish'"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), busy);
    let rejection = session.command("trek n 1").unwrap_err();
    assert!(rejection.contains("'wait finish'"), "{rejection}");
    assert_eq!(snapshot(&session), busy);
    play(&mut session, "wait finish");
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn food_recipe_catalog_guides_exact_carried_and_stored_stack_selection() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "ground",
    ] {
        play(&mut session, command);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let catalog = play(&mut session, "recipes find wild nuts");
    assert!(
        catalog.contains("fresh carried candidates: from 2"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);

    play(&mut session, "stash 1 2");
    let before = snapshot(&session);
    let catalog = play(&mut session, "recipes find wild nuts");
    assert!(
        catalog.contains("no fresh carried stack with a full batch"),
        "{catalog}"
    );
    assert!(
        catalog.contains("from 1:1 (500 g batch; output stays there)"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let container = view.local_containers()[0].stockpile();
    let pack = view.carried().stockpile();
    let stale = view.local_containers()[0].stacks()[0].clone();
    play(&mut session, "craft 109 from 1:1");
    let inflight = snapshot(&session);
    assert!(
        deep_hearth::crafting::validate_start_player_local_manual_craft_from_stack(
            &session.registries,
            &session.state,
            deep_hearth::content::PROCESS_SORT_WILD_NUTS_FOR_WINTER,
            std::num::NonZeroU64::MIN,
            &stale,
            None,
            None
        )
        .is_err()
    );
    assert_eq!(snapshot(&session), inflight);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&inflight)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let clock = session.state.control_tick().value();
    let partial = play(&mut session, "wait work");
    assert!(
        partial.contains("six-minute limit before the scheduled deadline"),
        "{partial}"
    );
    assert!(partial.contains("Use 'wait finish' to continue"));
    assert_eq!(session.state.control_tick().value() - clock, 7200);
    assert!(session.state.player_work().active().is_some());
    let completion = play(&mut session, "wait finish");
    assert!(
        completion.contains("450 g sorted shell-on wild nuts"),
        "{completion}"
    );
    let preserved = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(container)
            .unwrap()
            .get_mass(preserved),
        Mass::from_milligrams(450_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(preserved),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn named_storage_transfers_survive_inventory_row_changes() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "craft 109 from 2",
        "wait finish",
        "ground",
    ] {
        play(&mut session, command);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for invalid in [
        "stash 1 berries 500.001",
        "stash 1 berries 0.0001",
        "stash 1 berries -1",
        "stash 1 nut",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    for (command, receipt) in [
        ("stash 1 berries", "Stashed 500 g berries"),
        (
            "stash 1 sorted shell-on wild nuts",
            "Stashed 450 g sorted shell-on wild nuts",
        ),
        (
            "stash 1 rejected nut fragments",
            "Stashed 50 g rejected nut fragments",
        ),
        (
            "withdraw 1 sorted shell-on wild nuts 123.456",
            "Withdrew 123.456 g sorted shell-on wild nuts",
        ),
        ("withdraw 1 berries", "Withdrew 500 g berries"),
    ] {
        let report = play(&mut session, command);
        assert!(report.contains(receipt), "{report}");
    }
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}

#[test]
fn food_catalog_and_local_stored_meals_use_exact_physical_cohorts() {
    let mut session = Session::new(24318).unwrap();
    let initial = snapshot(&session);
    assert!(play(&mut session, "eat").contains("No carried or local stored food"));
    assert_eq!(snapshot(&session), initial);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    for command in [
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "e 20",
        "wait 10",
        "gather 1 500",
        "wait finish",
        "craft 109 from 2",
        "wait finish",
        "ground",
    ] {
        play(&mut session, command);
    }
    let nut = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS);
    let berry = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inv.carried().stockpile();
    let ground = inv.local_containers()[0].stockpile();
    let index = inv
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == nut)
        .unwrap()
        + 1;
    play(&mut session, &format!("stash 1 {index}"));
    let before = snapshot(&session);
    let catalog = play(&mut session, "eat");
    assert!(
        catalog.contains("1:1. sorted shell-on wild nuts | 450 g"),
        "{catalog}"
    );
    assert!(catalog.contains("1. berries | 500 g"), "{catalog}");
    assert!(catalog.contains("fresh; estimated spoilage"), "{catalog}");
    assert!(catalog.contains("diet grain"), "{catalog}");
    assert!(!catalog.contains("rejected nut fragments"), "{catalog}");
    for invalid in [
        "eat 0:1",
        "eat 1:0",
        "eat 2:1",
        "eat 1:2",
        "eat sorted shell-on wild nuts",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let report = play(&mut session, "eat 1:1");
    assert!(report.contains("Eating started:"), "{report}");
    assert_eq!(report, play(&mut replay, "eat 1:1"));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(nut)
            < Mass::from_milligrams(450_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(nut),
        Mass::ZERO
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(berry),
        Mass::from_milligrams(500_000)
    );
    assert_eq!(
        play(&mut session, "wait finish"),
        play(&mut replay, "wait finish")
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    play(&mut session, "trek w 1 steady");
    let away = snapshot(&session);
    assert!(!play(&mut session, "eat").contains("sorted shell-on wild nuts"));
    assert!(session.command("eat 1:1").is_err());
    assert_eq!(snapshot(&session), away);
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
