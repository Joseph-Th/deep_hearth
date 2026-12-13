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

fn felled_alder_worksite() -> Session {
    let mut session = Session::new_natural(3592254663700696138).unwrap();
    for command in [
        "trek via w 7 n 3 rugged",
        "gather 1 max",
        "wait finish",
        "trek via w 1 s 1 rugged",
        "gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 1",
        "trek e 2 rugged",
        "trek s 1 rugged",
        "break e",
        "wait finish",
        "trek e 1 rugged",
        "gather 1 1000",
        "wait finish",
        "craft 14 3 with 1",
        "wait finish",
        "trek w 1 rugged",
        "place-store 12",
        "stash 1 all timber log",
        "trek e 1 rugged",
    ] {
        run(&mut session, command);
    }
    session
}

#[test]
fn natural_felled_alder_fire_watch_refuels_from_local_rack() {
    use crate::text_play::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::simulation::PlayerDirectControlInput;

    let mut player = felled_alder_worksite();
    run(&mut player, "haul gather 1 12000 12000 to 2 via w 1 rugged");
    run(&mut player, "build-fire");
    let mut manual = replay(&player);
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    let before = snapshot(&player);
    for invalid in [
        "tend-fire 1 1:1 0",
        "tend-fire 1 1:1 61",
        "tend-fire 99 1:1 1",
        "tend-fire 1 1 1",
    ] {
        assert!(player.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&player), before);
    }
    let start = player.state.control_tick().value();
    let store = player
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let reserve = Energy::from_nanojoules(6_000_000_000_000_000);
    let report = run(&mut player, "tend-fire 1 1:1 60");
    assert!(
        report.contains("Fire watch reached its time limit."),
        "{report}"
    );
    assert!(
        report.contains("Fire watch: 2000 g burned in 2 charges."),
        "{report}"
    );
    assert_eq!(player.state.control_tick().value() - start, 72_000);
    run(&mut manual, "feed-fire 1 1:1");
    let wait = manual
        .advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            72_000,
            false,
            TimedWaitMode::EnergyAtMost(store, reserve),
        )
        .unwrap();
    assert!(wait.stop == TimedStop::HorizonReached);
    let heat = manual.state.energy().get_store(store).unwrap().stored();
    assert!(heat <= reserve);
    assert!(heat > Energy::from_nanojoules(5_989_200_000_000_000));
    let elapsed = manual.state.control_tick().value() - start;
    assert!(elapsed < 72_000);
    run(&mut manual, "feed-fire 1 1:1");
    let wait = manual
        .advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            72_000 - elapsed,
            false,
            TimedWaitMode::EnergyAtMost(store, reserve),
        )
        .unwrap();
    assert!(wait.stop == TimedStop::HorizonReached);
    assert_eq!(snapshot(&player), snapshot(&manual));
    assert!(run(&mut player, "storage").contains("10133.721 g / 150000 g"));
    assert_eq!(
        calculate_matter_accounting(&player.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&player.registries, &player.state)
        .unwrap();
}

#[test]
fn natural_felled_alder_haul_loads_multiple_batches_per_trip() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    let mut player = felled_alder_worksite();
    let mut manual = replay(&player);
    let mut wrong = replay(&player);
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    let report = run(&mut player, "haul gather 1 12000 12000 to 2 via w 1 rugged");
    assert!(
        report.contains("Haul: 12000 of 12000 g delivered in 1 completed trips."),
        "{report}"
    );
    for command in [
        "gather 1 5000",
        "wait finish",
        "gather 1 5000",
        "wait finish",
        "gather 1 2000",
        "wait finish",
        "trek via w 1 rugged",
        "stash 1 timber log 12000",
    ] {
        run(&mut manual, command);
    }
    assert_eq!(snapshot(&player), snapshot(&manual));
    assert!(run(&mut player, "storage").contains("12133.721 g / 150000 g"));
    let report = run(
        &mut wrong,
        "haul gather 1 12000 12000 to 999 via w 1 rugged",
    );
    assert!(
        report.contains("destination stockpile is not at the route endpoint"),
        "{report}"
    );
    assert!(
        report.contains("Haul: 0 of 12000 g delivered in 0 completed trips."),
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
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        Mass::from_milligrams(12_000_000)
    );
    for branch in [&player, &wrong] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

fn dry_scrub_copper_source() -> Session {
    let mut session =
        Session::new_natural_in_habitat(8_882_505_289_559_325_836, Some(HabitatKind::DryScrub))
            .unwrap();
    for command in [
        "trek via e 17 s 1 rugged",
        "gather 1 max",
        "wait finish",
        "trek s 8 rugged",
        "gather 1 max",
        "wait finish",
        "trek via w 4 s 6 rugged",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 2 fill",
        "begin craft 7 2",
        "wait finish",
        "begin craft 8",
        "wait finish",
        "ground",
        "assemble 6",
        "take 1",
        "trek via e 10 n 2 rugged",
        "begin prospect copper 4",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    assert!(run(&mut session, "mine").contains("200 with 1 using 1 | copper | ready"));
    session
}

#[test]
fn natural_mining_haul_matches_manual_trips_and_carries_exact_remainder() {
    use deep_hearth::content::{FORM_ORE, MATERIAL_COPPER};
    use deep_hearth::inventory::StockpileId;

    let mut player = dry_scrub_copper_source();
    let mut manual = replay(&player);
    let mut wrong = replay(&player);
    let mut preloaded = replay(&player);
    let before = snapshot(&player);
    let matter = calculate_matter_accounting(&player.state).unwrap().total();
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let pack = player
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let destination = StockpileId::new(2);
    for invalid in [
        "haul mine copper 200 with 1 total 0 1000 to 2 via s 2 w 10 rugged",
        "haul mine copper 200 with 1 total 1000 0 to 2 via s 2 w 10 rugged",
        "haul mine copper 200 with 99 total 1000 1000 to 2 via s 2 w 10 rugged",
        "haul mine copper 200 with 1 repeat 2 total 1000 1000 to 2 via s 2 w 10 rugged",
        "haul mine copper 200 with 1 total 1000 1000 to 1 via s 2 w 10 rugged",
        "haul mine copper 200.001 with 1 total 1000 1000 to 2 via s 2 w 10 rugged",
    ] {
        assert!(player.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&player), before);
    }
    run(&mut preloaded, "mine copper 200 with 1 repeat 1");
    let preloaded_before = snapshot(&preloaded);
    assert!(
        preloaded
            .command("haul mine copper 200 with 1 total 1000 1000 to 2 via s 2 w 10 rugged")
            .unwrap_err()
            .contains("pack already contains")
    );
    assert_eq!(snapshot(&preloaded), preloaded_before);

    let report = run(
        &mut player,
        "haul mine copper 200 with 1 using 1 total 2050 1000 to 2 via s 2 w 10 rugged",
    );
    assert!(
        report.contains("Haul: 2050 of 2050 g delivered in 3 completed trips."),
        "{report}"
    );
    assert_eq!(report.matches("Mining produced: 200 g").count(), 10);
    assert_eq!(report.matches("Mining produced: 50 g").count(), 1);
    assert_eq!(
        report
            .matches("Aligned mining to the next work boundary")
            .count(),
        2
    );
    for command in [
        "mine copper 200 with 1 using 1 repeat 5",
        "trek via s 2 w 10 rugged",
        "stash 1 copper ore 1000",
        "trek via e 10 n 2 rugged",
        "begin mine copper 200 with 1 using 1 repeat 5",
        "trek via s 2 w 10 rugged",
        "stash 1 copper ore 1000",
        "trek via e 10 n 2 rugged",
        "begin mine copper 50 with 1 using 1 repeat 1",
        "trek via s 2 w 10 rugged",
        "stash 1 copper ore 50",
    ] {
        run(&mut manual, command);
    }
    assert_eq!(snapshot(&player), snapshot(&manual));
    assert_eq!(
        player
            .state
            .inventory()
            .get_stockpile(destination)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(2_050_000)
    );
    assert_eq!(
        player
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(ore),
        Mass::ZERO
    );

    let report = run(
        &mut wrong,
        "haul mine copper 200 with 1 total 1000 1000 to 999 via s 2 w 10 rugged",
    );
    assert!(
        report.contains("destination stockpile is not at the route endpoint"),
        "{report}"
    );
    assert!(
        report.contains("Haul: 0 of 1000 g delivered in 0 completed trips."),
        "{report}"
    );
    assert_eq!(
        wrong
            .state
            .inventory()
            .get_stockpile(destination)
            .unwrap()
            .get_mass(ore),
        Mass::ZERO
    );
    assert_eq!(
        wrong
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(1_000_000)
    );
    for branch in [&player, &wrong] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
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
