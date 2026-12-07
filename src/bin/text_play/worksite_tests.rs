//! Ordinary material hauling, local fabrication and staged machine construction.

use super::*;
use deep_hearth::content::{
    FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG, FORM_LUMP, MATERIAL_STONE, MATERIAL_WOOD,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .0
}

fn finish(session: &mut Session) {
    for _ in 0..30 {
        if session.state.player_work().active().is_none() {
            return;
        }
        run(session, "wait finish");
    }
    panic!("work did not finish");
}

fn index(session: &Session, local: bool, commodity: CommodityKey) -> usize {
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let pile = if local {
        &view.local_containers()[0]
    } else {
        view.carried()
    };
    pile.stacks()
        .iter()
        .position(|s| s.commodity() == commodity)
        .unwrap()
        + 1
}

#[test]
fn ordinary_enclosure_preserves_ground_contents_identity_and_food_age() {
    use deep_hearth::content::{
        FORM_FOOD, FORM_ROUGH_BOX_BODY, MATERIAL_BERRIES, STORAGE_ROUGH_TIMBER_FIELD_BOX,
    };
    use deep_hearth::survival::{FoodFreshness, assess_food_stack_freshness};

    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 rugged steady",
        "gather 1 1000",
        "wait finish",
        "trek e 1 rugged steady",
        "trek s 1 rugged steady",
        "gather 1 2000",
        "wait finish",
        "craft 14 2",
        "wait finish",
        "craft 27",
        "wait finish",
        "trek e 1 rugged steady",
        "ground",
        "stash 1 berries",
        "stash 1 rough timber field box body",
    ] {
        run(&mut session, command);
    }
    let berry = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    let body = CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let ground = inventory.local_containers()[0].stockpile();
    let food_age = |session: &Session| {
        let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
        let pile = inventory
            .local_containers()
            .iter()
            .find(|pile| pile.stockpile() == ground)
            .unwrap();
        let stack = pile
            .stacks()
            .iter()
            .find(|stack| stack.commodity() == berry)
            .unwrap();
        match assess_food_stack_freshness(&session.registries, &session.state, stack).unwrap() {
            FoodFreshness::Fresh { age, .. } => age,
            other => panic!("expected fresh berries: {other:?}"),
        }
    };
    let age_before = food_age(&session);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    assert!(
        run(&mut session, "storage")
            .contains("enclose 1 5 from 1 | rough timber field box | ready")
    );
    for invalid in ["enclose 1 5", "enclose 99 5 from 1", "enclose 1 13 from 1"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let report = run(&mut session, "enclose 1 5 from 1");
    assert!(report.contains("retained 10000 g capacity"), "{report}");
    let record = session.state.inventory().get_stockpile(ground).unwrap();
    assert_eq!(
        record.enclosure().unwrap().definition(),
        STORAGE_ROUGH_TIMBER_FIELD_BOX
    );
    assert_eq!(record.get_mass(berry), Mass::from_milligrams(1_000_000));
    assert_eq!(record.get_mass(body), Mass::ZERO);
    assert_eq!(record.capacity(), Mass::from_milligrams(10_000_000));
    assert_eq!(food_age(&session), age_before);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);
    assert!(session.command("enclose 1 5 from 1").is_err());
    assert_eq!(snapshot(&session), saved);
}

#[test]
fn full_pack_enclosure_recovery_uses_advertised_local_destination() {
    use deep_hearth::content::FORM_ROUGH_BOX_BODY;

    let mut session = field_box_body_from_wilderness();
    let timber_site = session.player_position().unwrap();
    for command in [
        "trek w 1 rugged steady",
        "trek s 1 rugged steady",
        "place-store 5",
        "ground",
    ] {
        run(&mut session, command);
    }
    let worksite = session.player_position().unwrap();
    for command in ["trek n 1 rugged steady", "trek e 1 rugged steady"] {
        run(&mut session, command);
    }
    assert_eq!(session.player_position().unwrap(), timber_site);
    for _ in 0..8 {
        let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
        if inventory.carried().available().is_zero() {
            break;
        }
        run(&mut session, "begin gather 1 max");
        finish(&mut session);
    }
    assert!(
        project_player_inventory(&session.registries, &session.state)
            .unwrap()
            .carried()
            .available()
            .is_zero()
    );
    for command in [
        "trek w 1 rugged steady",
        "trek s 1 rugged steady",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    assert_eq!(session.player_position().unwrap(), worksite);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let box_id = inventory.local_containers()[0].stockpile();
    let recovery_id = inventory.local_containers()[1].stockpile();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let catalog = run(&mut session, "storage");
    assert!(
        catalog.contains("dismantle-store 1 | blocked: Recovery destination has 25000 g committed of 25000 g capacity and needs 1600 g for the enclosure."),
        "{catalog}"
    );
    assert!(
        catalog.contains("dismantle-store 1 to 2 | ready"),
        "{catalog}"
    );
    assert!(!catalog.contains("dismantle-store 1 to 1"));
    let error = session.command("dismantle-store 1").unwrap_err();
    assert!(error.contains("needs 1600 g"), "{error}");
    assert_eq!(snapshot(&session), before);

    run(&mut session, "dismantle-store 1 to 2");
    finish(&mut session);
    let box_record = session.state.inventory().get_stockpile(box_id).unwrap();
    assert!(box_record.enclosure().is_none());
    let recovered = session
        .state
        .inventory()
        .get_stockpile(recovery_id)
        .unwrap();
    assert_eq!(
        recovered.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY)),
        Mass::from_milligrams(1_600_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn staged_boards_place_full_capacity_fuelwood_rack() {
    use deep_hearth::content::{FORM_BOARD, FORM_CHIP, STORAGE_PRIMITIVE_FUELWOOD_RACK};
    let mut session = Session::new(24318).unwrap();
    for command in [
        "trek e 1 rugged steady",
        "gather 1 1000",
        "wait finish",
        "trek e 1 rugged steady",
        "trek s 1 rugged steady",
        "gather 1 3000",
        "wait finish",
        "craft 14 3",
        "wait finish",
        "trek e 1 rugged steady",
        "ground",
        "stash 1 timber board",
        "stash 1 wood chips",
    ] {
        run(&mut session, command);
    }
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let ground = inventory.local_containers()[0].stockpile();
    let pack = inventory.carried().stockpile();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let old = session.state.inventory().get_stockpile(ground).unwrap();
    let chips_mass = old.get_mass(chips);
    let old_capacity = old.capacity();
    let before = snapshot(&session);
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let catalog = run(&mut session, "storage");
    assert!(
        catalog.contains(
            "place-store 12 from 1 | covered timber fuelwood rack | 150000 g capacity | ready"
        ),
        "{catalog}"
    );
    for invalid in ["place-store 12", "place-store 12 from 99"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    assert_eq!(snapshot(&session), before);
    run(&mut session, "place-store 12 from 1");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let rack = inventory
        .local_containers()
        .iter()
        .find(|pile| pile.storage_definition() == Some(STORAGE_PRIMITIVE_FUELWOOD_RACK))
        .unwrap();
    assert_ne!(rack.stockpile(), ground);
    assert_eq!(rack.capacity(), Mass::from_milligrams(150_000_000));
    let record = session.state.inventory().get_stockpile(ground).unwrap();
    assert_eq!(record.capacity(), old_capacity);
    assert_eq!(record.get_mass(chips), chips_mass);
    assert_eq!(record.get_mass(boards), Mass::ZERO);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(boards),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), saved);
}

#[test]
fn hauled_materials_fabricate_and_build_without_pack_round_trips() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "wait boundary",
        "gather 1 3000",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "wait boundary",
        "gather 1 3000",
        "ground",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    for commodity in [stone, log] {
        let selected = index(&session, false, commodity);
        run(&mut session, &format!("stash 1 {selected}"));
    }
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = view.carried().stockpile();
    let ground = view.local_containers()[0].stockpile();
    let before = snapshot(&session);
    let rejected = session.command("assemble 23 from 1").unwrap_err();
    assert!(
        rejected.contains("need 200 g wood handle (0 g available in selected source)"),
        "{rejected}"
    );
    assert_eq!(snapshot(&session), before);
    let catalog = run(&mut session, "recipes find flywheel");
    assert!(catalog.contains("batches in place"), "{catalog}");
    assert_eq!(snapshot(&session), before);
    let selected = index(&session, true, stone);
    run(&mut session, &format!("craft 9 3 from 1:{selected}"));
    finish(&mut session);
    let selected = index(&session, true, log);
    run(&mut session, &format!("craft 14 3 from 1:{selected}"));
    finish(&mut session);
    let board = CommodityKey::new(MATERIAL_WOOD, deep_hearth::content::FORM_BOARD);
    let selected = index(&session, true, board);
    run(&mut session, &format!("craft 73 3 from 1:{selected}"));
    finish(&mut session);
    for commodity in [
        stone,
        log,
        board,
        CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
        CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
    ] {
        assert_eq!(
            session
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .get_mass(commodity),
            Mass::ZERO
        );
    }
    let catalog = run(&mut session, "gear find stone hand crank");
    assert!(
        catalog
            .lines()
            .any(|line| line.contains("stone hand crank from 1") && line.ends_with("ready")),
        "{catalog}"
    );
    assert!(run(&mut session, "power").contains("build-power 5 from 1 | ready"));
    assert!(session.command("assemble 7").is_err());
    assert!(session.command("build-power 5").is_err());
    run(&mut session, "assemble 7 from 1");
    run(&mut session, "build-power 5 from 1");
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let id = session
        .state
        .available_local_equipment()
        .next()
        .unwrap()
        .id();
    let ready = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&ready)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    run(&mut session, "recover 1 to 1");
    run(
        &mut session,
        &format!("recover-energy {} to 1", store.value()),
    );
    assert!(session.state.equipment().get_equipment(id).is_none());
    assert!(session.state.energy().get_store(store).is_none());
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(6_000_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
