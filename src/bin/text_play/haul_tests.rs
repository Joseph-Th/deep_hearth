//! Natural pack shuttles use the same local moves and travel as manual play.
use super::*;
use deep_hearth::content::{FORM_LUMP, MATERIAL_STONE};
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::world::HabitatKind;

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
        .0
}

fn stone_source() -> Session {
    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek via s 4 w 4 rugged",
        "ground",
        "trek w 2 rugged steady",
    ] {
        run(&mut session, command);
    }
    session
}

fn staged_stone() -> Session {
    let mut session = stone_source();
    for command in ["ground", "gather 1 5000 to 1", "wait finish"] {
        run(&mut session, command);
    }
    session
}

fn replay(session: &Session) -> Session {
    Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    }
}

#[test]
fn natural_source_haul_gathers_and_delivers_without_source_storage() {
    let mut player = stone_source();
    let before = snapshot(&player);
    let mut manual = replay(&player);
    let mut wrong = replay(&player);
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    for invalid in [
        "haul gather 0 3000 1500 to 2 via e 2 rugged",
        "haul gather 1 0 1500 to 2 via e 2 rugged",
        "haul gather 1 3000 0 to 2 via e 2 rugged",
        "haul gather 1 100000000 1500 to 2 via e 2 rugged",
        "haul gather 1 3000 1500 to 1 via e 2 rugged",
    ] {
        assert!(player.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&player), before);
    }
    let report = run(&mut player, "haul gather 1 3000 1500 to 2 via e 2 rugged");
    assert!(
        report.contains("Haul: 3000 of 3000 g delivered in 2 completed trips."),
        "{report}"
    );
    for command in [
        "gather 1 1500",
        "wait finish",
        "trek via e 2 rugged",
        "stash 1 stone 1500",
        "trek via w 2 rugged",
        "gather 1 1500",
        "wait finish",
        "trek via e 2 rugged",
        "stash 1 stone 1500",
    ] {
        run(&mut manual, command);
    }
    assert_eq!(snapshot(&player), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&player.state).unwrap().total(),
        matter
    );
    let report = run(&mut wrong, "haul gather 1 3000 1500 to 999 via e 2 rugged");
    assert!(
        report.contains("destination stockpile is not at the route endpoint"),
        "{report}"
    );
    assert!(
        report.contains("Haul: 0 of 3000 g delivered in 0 completed trips."),
        "{report}"
    );
    let pack = wrong
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    assert_eq!(
        wrong
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_STONE, FORM_LUMP)),
        Mass::from_milligrams(1_500_000)
    );
    assert_eq!(
        calculate_matter_accounting(&wrong.state).unwrap().total(),
        matter
    );
    for branch in [&player, &wrong] {
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

#[test]
fn natural_haul_delivers_exactly_like_manual_round_trips() {
    let mut player = staged_stone();
    let before = snapshot(&player);
    let mut manual = replay(&player);
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    for invalid in [
        "haul 1:1 0 1500 to 2 via e 2 rugged",
        "haul 1:1 3000 0 to 2 via e 2 rugged",
        "haul 1:1 5001 1500 to 2 via e 2 rugged",
        "haul 1:1 3000 1500 to 3 via e 2 rugged",
        "haul 1:1 3000 1500 to 2 via e 33 rugged",
        "haul 1 3000 1500 to 2 via e 2 rugged",
    ] {
        assert!(player.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&player), before);
    }
    assert!(run(&mut player, "storage").contains("stockpile #3"));
    let report = run(&mut player, "haul 1:1 3000 1500 to 2 via e 2 rugged");
    assert!(
        report.contains("Haul: 3000 of 3000 g delivered in 2 completed trips."),
        "{report}"
    );
    for command in [
        "withdraw 1 1 1500",
        "trek via e 2 rugged",
        "stash 1 1 1500",
        "trek via w 2 rugged",
        "withdraw 1 1 1500",
        "trek via e 2 rugged",
        "stash 1 1 1500",
    ] {
        run(&mut manual, command);
    }
    assert_eq!(snapshot(&player), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&player.state).unwrap().total(),
        matter
    );
    assert!(run(&mut player, "storage").contains("3000 g / 10000 g"));
    deep_hearth::persistence::validate_persistable_state(&player.registries, &player.state)
        .unwrap();
}

#[test]
fn natural_haul_stops_without_remote_delivery_or_cargo_substitution() {
    let mut player = staged_stone();
    let mut blocked = replay(&player);
    let mut wrong = replay(&player);
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let pack = player
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    run(&mut player, "withdraw 1 1 100");
    let before = snapshot(&player);
    assert!(
        player
            .command("haul 1:1 3000 1500 to 2 via e 2 rugged")
            .is_err()
    );
    assert_eq!(snapshot(&player), before);
    let report = run(&mut wrong, "haul 1:1 3000 1500 to 999 via e 2 rugged");
    assert!(
        report.contains("destination stockpile is not at the route endpoint"),
        "{report}"
    );
    assert!(
        report.contains("Haul: 0 of 3000 g delivered in 0 completed trips."),
        "{report}"
    );
    let report = run(
        &mut blocked,
        "haul 1:1 3000 1500 to 2 via s 3 w 13 e 2 rugged",
    );
    assert!(report.contains("outbound travel interrupted"), "{report}");
    for branch in [&wrong, &blocked] {
        assert_eq!(
            branch
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .get_mass(stone),
            Mass::from_milligrams(1_500_000)
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}
