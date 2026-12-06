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
        catalog.contains("withdraw 1 1 500 (then refresh recipes)"),
        "{catalog}"
    );
    let rejected = session.command("craft 109 from 1:1").unwrap_err();
    assert!(rejected.contains("withdraw CONTAINER STACK"), "{rejected}");
    assert_eq!(snapshot(&session), before);

    play(&mut session, "withdraw 1 1 500");
    let catalog = play(&mut session, "recipes find wild nuts");
    assert!(
        catalog.contains("fresh carried candidates: from 2"),
        "{catalog}"
    );
    play(&mut session, "craft 109 from 2");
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
