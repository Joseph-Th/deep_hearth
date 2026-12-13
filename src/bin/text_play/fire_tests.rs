//! Fire admission and text-feedback regressions.

use super::*;
use deep_hearth::core::quantity::Energy;

#[test]
fn fill_fire_matches_manual_charges_and_stops_without_substituting_fuel() {
    use deep_hearth::persistence::SaveEnvelope;

    let snapshot = |session: &Session| {
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    };
    for (amount, last, expected) in [
        (
            "1500",
            "500",
            "selected fuel is exhausted; 1500 g burned in 2 charges",
        ),
        ("5000", "1000", "fire is full; 2000 g burned in 2 charges"),
    ] {
        let mut filled = Session::new(24318).unwrap();
        let mut manual = Session::new(24318).unwrap();
        for session in [&mut filled, &mut manual] {
            for command in [
                "trek e 1 steady",
                "trek e 2 steady",
                "gather 1 max",
                "wait finish",
                "trek via w 1 s 1 rugged",
                &format!("gather 1 {amount}"),
                "wait finish",
                "build-fire",
            ] {
                session.command(command).unwrap();
            }
        }
        let before = snapshot(&filled);
        assert!(filled.command("feed-fire 1 1 fill").is_err());
        assert_eq!(snapshot(&filled), before);
        let report = filled.command("feed-fire 1 2 fill").unwrap().0;
        assert!(report.contains(expected), "{report}");
        manual.command("feed-fire 1 2 1000").unwrap();
        manual.command(&format!("feed-fire 1 2 {last}")).unwrap();
        assert_eq!(snapshot(&filled), snapshot(&manual));
        if amount == "5000" {
            let before = snapshot(&filled);
            let report = filled.command("feed-fire 1 2 fill").unwrap().0;
            assert!(report.contains("fire is full; 0 g burned"), "{report}");
            assert_eq!(snapshot(&filled), before);
        }
    }
}

#[test]
fn campfire_recovery_identity_survives_local_row_renumbering() {
    let mut session = super::super::Session::new(24318).unwrap();
    for command in [
        "trek e 1",
        "trek e 2 steady",
        "gather 1 3000",
        "wait finish",
    ] {
        session.command(command).unwrap();
    }
    let first = session.command("build-fire").unwrap().0;
    let second = session.command("build-fire").unwrap().0;
    assert!(
        first.contains("local fire 1") && first.contains("Stable store ID 1"),
        "{first}"
    );
    assert!(
        second.contains("local fire 2") && second.contains("Stable store ID 2"),
        "{second}"
    );
    session.command("recover-energy 1").unwrap();
    let catalog = session.command("fire").unwrap().0;
    assert!(
        catalog.contains("1. stone-ring campfire | 0.000 MJ stored / 24.000 MJ capacity | extinguished | stable store ID 2"),
        "{catalog}"
    );
    assert!(
        catalog.contains("use stable store IDs, not fire row numbers"),
        "{catalog}"
    );
    session.command("recover-energy 2").unwrap();
    assert!(campfires(&session.state, &session.registries).is_empty());
}

#[test]
fn campfire_build_and_fuel_consume_local_stock_without_pack_round_trips() {
    use deep_hearth::content::{FORM_LOG, FORM_LUMP, MATERIAL_STONE, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let mut session = super::super::Session::new(24318).unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    for command in [
        "trek e 3 rugged steady",
        "trek e 2 rugged steady",
        "gather 1 3000",
        "wait finish",
        "trek w 1 rugged steady",
        "trek s 1 rugged steady",
        "gather 1 3000",
        "wait finish",
        "ground",
        "stash 1 stone",
        "stash 1 timber log",
    ] {
        run(&mut session, command);
    }
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let ground = inventory.local_containers()[0].stockpile();
    let snapshot = |session: &super::super::Session| {
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    };
    let before = snapshot(&session);
    let catalog = run(&mut session, "fire");
    assert!(catalog.contains("build-fire from 1 | ready"), "{catalog}");
    assert!(
        !catalog.contains("Visible campfire construction material"),
        "{catalog}"
    );
    let error = session.command("build-fire").unwrap_err();
    assert!(
        error.contains("Inspect 'fire' for local construction choices"),
        "{error}"
    );
    assert!(session.command("build-fire from 99").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "build-fire from 1");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let log_index = inventory.local_containers()[0]
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == log)
        .unwrap()
        + 1;
    let fuel = format!("feed-fire 1 1:{log_index}");
    let catalog = run(&mut session, "fire");
    assert!(catalog.contains(&fuel));
    assert!(
        catalog.contains("after charge: passive burn remaining ~1h 6m"),
        "{catalog}"
    );
    let checkpoint = snapshot(&session);
    let plan = format!("plan-feed-fire 1 1:{log_index} 500");
    let preview = run(&mut session, &plan);
    assert!(
        preview.contains("Would burn 500 g timber log, releasing 6.000 MJ"),
        "{preview}"
    );
    assert!(
        preview.contains("after charge: passive burn remaining ~33m 22s"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), checkpoint);
    let stone_index = inventory.local_containers()[0]
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == stone)
        .unwrap()
        + 1;
    let error = session
        .command(&format!("feed-fire 1 1:{stone_index}"))
        .unwrap_err();
    assert!(
        error.contains("selected stone is not accepted fuel"),
        "{error}"
    );
    assert_eq!(snapshot(&session), checkpoint);
    let mut replay = super::super::Session {
        registries: deep_hearth::content::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let report = run(&mut session, &fuel);
    assert!(report.contains("Burned 1000 g timber log"), "{report}");
    assert_eq!(run(&mut replay, &fuel), report);
    assert_eq!(snapshot(&session), snapshot(&replay));
    for commodity in [stone, log] {
        assert_eq!(
            session
                .state
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .get_mass(commodity),
            Mass::ZERO
        );
        assert_eq!(
            session
                .state
                .inventory()
                .get_stockpile(ground)
                .unwrap()
                .get_mass(commodity),
            Mass::from_milligrams(2_000_000)
        );
    }
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap();
    assert_eq!(
        store.stored(),
        Energy::from_nanojoules(12_000_000_000_000_000)
    );
    let partial = format!("{fuel} 750.125");
    let report = run(&mut session, &partial);
    assert!(report.contains("Burned 750.125 g timber log"), "{report}");
    assert_eq!(run(&mut replay, &partial), report);
    assert_eq!(snapshot(&session), snapshot(&replay));
    let before = snapshot(&session);
    let catalog = run(&mut session, "fire");
    assert!(
        catalog.contains(&format!(
            "{fuel} 249.875 (capacity-limited top-up, 2.9985 MJ)"
        )),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    assert!(
        session
            .command(&format!("plan-feed-fire 1 1:{log_index} 249.876"))
            .is_err()
    );
    let preview = run(
        &mut session,
        &format!("plan-feed-fire 1 1:{log_index} 249.875"),
    );
    assert!(
        preview.contains("after charge: passive burn remaining ~2h 13m"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), before);
    assert!(session.command(&format!("{fuel} 249.876")).is_err());
    let error = session.command(&fuel).unwrap_err();
    assert!(error.contains("smaller charge"), "{error}");
    assert_eq!(snapshot(&session), before);
    let report = run(&mut session, &format!("{fuel} 249.875"));
    assert!(report.contains("24.000 MJ"), "{report}");
    let full = run(&mut session, "fire");
    assert!(!full.contains("capacity-limited top-up"), "{full}");
    assert!(
        full.contains("blocked: fire has 24.000 MJ stored"),
        "{full}"
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(log),
        Mass::from_milligrams(1_000_000)
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    run(&mut session, "trek n 1 rugged steady");
    let before = snapshot(&session);
    assert!(session.command(&fuel).is_err());
    assert_eq!(snapshot(&session), before);
}

#[test]
fn thermal_capacity_blocker_reports_charge_and_store_in_megajoules() {
    let session = super::super::Session::new(24318).unwrap();
    let million_joules = 1_000_000_000_000_000;
    let message = fuel_blocker(
        &session.registries,
        CombustionError::InsufficientThermalCapacity {
            store: EnergyStoreId::new(1),
            stored: Energy::from_nanojoules(20 * million_joules),
            released: Energy::from_nanojoules(12 * million_joules),
            capacity: Energy::from_nanojoules(24 * million_joules),
        },
    );
    assert_eq!(
        message,
        "fire has 20.000 MJ stored / 24.000 MJ capacity; this charge adds 12.000 MJ. Specify a smaller charge in grams or let it burn down before adding fuel"
    );
    assert!(!message.contains(" nJ"));
}

#[test]
fn unsafe_fuel_feedback_names_the_material_and_exact_temperature_limit() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD, build_registries};
    use deep_hearth::core::quantity::Temperature;
    use deep_hearth::material::CommodityKey;

    let registries = build_registries();
    let fuel = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let name = registries.materials().commodity_name(fuel).unwrap();
    let message = fuel_blocker(
        &registries,
        CombustionError::FuelTooHot {
            fuel,
            temperature: Temperature::from_millikelvin(353_151),
            maximum: Temperature::from_millikelvin(353_150),
        },
    );
    assert_eq!(
        message,
        format!("{name} is too hot for hand fueling (80.001 C; maximum 80 C)")
    );
}
