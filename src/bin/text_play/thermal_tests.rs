//! Production-backed ceramic workshop and unattended settlement regressions.

use super::*;

#[path = "ambient_cooling_play_tests.rs"]
mod ambient_cooling_play_tests;
#[path = "water_jar_play_tests.rs"]
mod water_jar_play_tests;
use deep_hearth::content::{
    FORM_FIRED_CROCK, FORM_GREENWARE_CROCK, FORM_LOG, MATERIAL_CLAY, MATERIAL_WOOD,
};
use deep_hearth::core::quantity::{Mass, Temperature};
use deep_hearth::material::CommodityKey;

fn workshop() -> Session {
    workshop_with_tools(false)
}

fn workshop_with_tools(mining: bool) -> Session {
    let mut session = Session::new(24318).unwrap();
    // The same visible stone, timber and clay deposits used in ordinary opening play.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 3000",
        "wait work",
        "gather 1 3000",
        "wait work",
    ]
    .into_iter()
    .chain(
        mining
            .then_some(["gather 1 2000", "wait work"])
            .into_iter()
            .flatten(),
    )
    .chain([
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 3000",
        "wait work",
    ])
    .chain(
        mining
            .then_some(["gather 1 2000", "wait work"])
            .into_iter()
            .flatten(),
    )
    .chain([
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 3000",
        "wait work",
        "craft 101",
        "wait work",
        "craft 61 2",
        "wait work",
        "craft 14",
        "wait work",
    ])
    .chain(
        mining
            .then_some([
                "craft 7 2",
                "wait work",
                "craft 8 2",
                "wait work",
                "assemble 21",
                "take 1",
                "assemble 6",
                "take 1",
            ])
            .into_iter()
            .flatten(),
    )
    .chain(["assemble 61", "build-heat 16", "build-heat 17"])
    {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    session
}

// Select by observed physical cohort, never by a hidden material lot ID.
fn stack_index(session: &Session, key: CommodityKey) -> usize {
    project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == key)
        .unwrap()
        + 1
}

fn finish_primitive_work(session: &mut Session) -> String {
    let mut report = String::new();
    for _ in 0..200 {
        if session.state.player_work().active().is_none()
            && session.state.production().jobs().next().is_none()
        {
            return report;
        }
        report.push_str(&session.command("wait finish").unwrap().0);
    }
    panic!("primitive workshop work did not finish: {report}");
}

fn primitive_command(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
        .0
}

#[test]
fn queued_firing_reuses_exact_local_greenware_across_saved_batches() {
    let mut session = workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let wood = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    primitive_command(&mut session, "ground");
    let index = stack_index(&session, green);
    primitive_command(&mut session, &format!("stash 1 {index} 1600"));
    let index = stack_index(&session, wood);
    primitive_command(&mut session, &format!("feed-heat 1 {index} 1000"));
    primitive_command(&mut session, "wait boundary");
    let before = snapshot(&session);
    let error = session
        .command("heat 102 1:1 1 1 800 to 1 queue 3")
        .unwrap_err();
    assert!(error.contains("selected feed"), "{error}");
    assert_eq!(snapshot(&session), before);
    let notice = primitive_command(&mut session, "heat 102 1:1 1 1 800 to 1 queue 2");
    assert!(notice.contains("Queued 2 thermal batches"), "{notice}");
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    finish_primitive_work(&mut session);
    finish_primitive_work(&mut replay);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(primitive_command(&mut session, "thermal-order").contains("2/2 complete"));
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let mass: u64 = inventory.local_containers()[0]
        .stacks()
        .iter()
        .filter(|s| s.commodity() == fired)
        .map(|s| s.mass().milligrams())
        .sum();
    assert_eq!(mass, 1_600_000);
    assert!(
        primitive_command(&mut session, "thermal-order cancel").contains("Cleared thermal order")
    );
    assert!(session.state.production().thermal_order(None).is_err());
}

#[test]
fn order_watch_resumes_refueled_kiln_at_local_work_boundary() {
    use deep_hearth::production::validate_resume_thermal_order;
    let mut session = workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let wood = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    primitive_command(&mut session, "ground");
    let index = stack_index(&session, green);
    primitive_command(&mut session, &format!("stash 1 {index} 1600"));
    let fuel = format!("feed-heat 1 {} 70", stack_index(&session, wood));
    primitive_command(&mut session, &fuel);
    primitive_command(&mut session, "wait boundary");
    primitive_command(&mut session, "heat 102 1:1 1 1 800 to 1 queue 2");
    let id = session.state.production().thermal_order(None).unwrap().id();
    primitive_command(&mut session, &format!("order-charge {} on", id.value()));
    finish_primitive_work(&mut session);
    let order = session.state.production().thermal_order(Some(id)).unwrap();
    assert_eq!(order.completed(), 1);
    assert!(order.active_job().is_none());
    assert!(validate_resume_thermal_order(&session.registries, &session.state, Some(id)).is_err());
    let fuel = format!("feed-heat 1 {} 1000", stack_index(&session, wood));
    primitive_command(&mut session, &fuel);
    primitive_command(&mut session, "wait boundary");
    assert!(validate_resume_thermal_order(&session.registries, &session.state, Some(id)).is_ok());
    primitive_command(&mut session, "wait 1");
    let checkpoint = snapshot(&session);
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    primitive_command(&mut manual, "wait boundary");
    primitive_command(&mut manual, &format!("thermal-order resume {}", id.value()));
    let watch = format!("wait order {} 30", id.value());
    let expected = primitive_command(&mut manual, &watch);
    let actual = primitive_command(&mut session, &watch);
    assert!(actual.contains("Order watch aligned"), "{actual}");
    assert!(
        actual.contains("Order watch resumed ready work"),
        "{actual}"
    );
    assert!(
        actual.contains("2/2 batches completed; complete"),
        "{actual}"
    );
    assert!(
        expected.contains("2/2 batches completed; complete"),
        "{expected}"
    );
    assert_eq!(snapshot(&session), snapshot(&manual));
}

#[test]
fn thermal_store_upgrade_uses_displayed_heat_index_and_canonical_blocker() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 3000",
        "wait finish",
        "gather 1 3000",
        "wait finish",
        "build-heat 11",
    ] {
        primitive_command(&mut session, command);
        if command == "wait finish" {
            finish_primitive_work(&mut session);
        }
    }
    let before = snapshot(&session);
    let catalog = primitive_command(&mut session, "thermal");
    let blocker = session.command("upgrade-power 1 13").unwrap_err();
    assert!(
        catalog.contains("upgrade-power 1 13: copper-banded stone foundry heat sink"),
        "{catalog}"
    );
    assert!(catalog.contains(&blocker), "{blocker}");
    assert!(blocker.contains("80 g copper reinforcement"), "{blocker}");
    assert!(catalog.contains("Requires 12000 g stone"), "{catalog}");
    assert_eq!(snapshot(&session), before);
}

#[test]
fn thermal_search_exposes_early_infrastructure_without_requiring_feed() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    let search = primitive_command(&mut session, "thermal find UNFIRED CLAY CROCK");
    assert!(search.contains("102. fire dry clay greenware"), "{search}");
    assert!(
        search.contains("No matching carried or local input stack"),
        "{search}"
    );
    assert!(
        search.contains("stone pit kiln with clay lining (assemble 61)"),
        "{search}"
    );
    assert!(
        search.contains("fueled stone pit-kiln hearth (build-heat 16)"),
        "{search}"
    );
    assert!(!search.contains("111. melt recovered copper"), "{search}");
    let product = primitive_command(&mut session, "thermal find FIRED CERAMIC INGOT MOLD BODY");
    assert!(
        product.contains("106. fire shaped clay ingot mold"),
        "{product}"
    );
    assert!(
        product.contains("output: fired ceramic ingot mold body"),
        "{product}"
    );
    assert!(
        !product.contains("102. fire dry clay greenware"),
        "{product}"
    );
    let gear = primitive_command(&mut session, "gear find ingot mold");
    assert!(
        gear.contains("fire shaped clay ingot mold in a fueled pit kiln (106)"),
        "{gear}"
    );
    assert!(
        gear.contains("thermal find fired ceramic ingot mold body"),
        "{gear}"
    );
    let winding = primitive_command(&mut session, "gear find copper conductor winding");
    assert!(
        winding.contains("power-hammer copper conductor winding (57)"),
        "{winding}"
    );
    assert!(
        winding.contains("workshop find copper conductor winding"),
        "{winding}"
    );
    let electric = primitive_command(&mut session, "thermal find melt pure copper");
    assert!(
        electric.contains("stone arc crucible furnace (assemble 42)"),
        "{electric}"
    );
    assert!(
        electric.contains("copper-plate electrical buffer (build-power 10)"),
        "{electric}"
    );
    assert!(
        !electric.contains("workshop electric furnace"),
        "{electric}"
    );
    assert!(
        !electric.contains("workshop electrical buffer /"),
        "{electric}"
    );
    let missing = primitive_command(&mut session, "thermal find nonexistent");
    assert!(
        missing.contains("No thermal recipes match 'nonexistent'"),
        "{missing}"
    );
    assert!(session.command("thermal find").is_err());
    assert_eq!(snapshot(&session), before);
}

#[test]
fn thermal_wrong_feed_reports_material_names_without_mutation() {
    let mut session = workshop();
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let index = stack_index(&session, log);
    let before = snapshot(&session);
    for (process, store, expected) in [
        (
            102,
            1,
            CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK),
        ),
        (104, 2, CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK)),
    ] {
        let error = session
            .command(&format!("heat {process} {index} 1 {store}"))
            .unwrap_err();
        let name = session
            .registries
            .materials()
            .commodity_name(expected)
            .unwrap();
        assert!(error.contains(name), "{error}");
        assert!(error.contains("timber log"), "{error}");
        assert!(error.contains("'auto'"), "{error}");
        assert_eq!(snapshot(&session), before);
    }
}

#[test]
fn thermal_fuel_accepts_exact_partial_charge() {
    let mut session = workshop();
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let index = stack_index(&session, log);
    let green = stack_index(
        &session,
        CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK),
    );
    let before = snapshot(&session);
    let error = session
        .command(&format!("feed-heat 1 {green}"))
        .unwrap_err();
    assert!(error.contains("unfired clay crock greenware"), "{error}");
    assert!(error.contains("not accepted fuel"), "{error}");
    assert!(error.contains("'thermal'"), "{error}");
    let error = session
        .command(&format!("feed-heat 2 {index}"))
        .unwrap_err();
    assert!(error.contains("does not burn solid fuel"), "{error}");
    assert_eq!(snapshot(&session), before);
    let report = primitive_command(&mut session, &format!("feed-heat 1 {index} 0.125"));
    assert!(
        report.contains("Charged heat store with 0.125 g fuel"),
        "{report}"
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn aligned_thermal_order_matches_explicit_boundary_start() {
    let mut session = workshop();
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let fuel = format!("feed-heat 1 {}", stack_index(&session, log));
    primitive_command(&mut session, &fuel);
    primitive_command(&mut session, "wait 1");
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    primitive_command(&mut manual, "wait boundary");
    let expected = primitive_command(&mut manual, "heat 102 auto 1 1");
    let actual = primitive_command(&mut session, "begin heat 102 auto 1 1");
    assert!(actual.ends_with(&expected), "{actual}");
    assert_eq!(snapshot(&session), snapshot(&manual));
    assert_eq!(
        finish_primitive_work(&mut session),
        finish_primitive_work(&mut manual)
    );
    assert_eq!(snapshot(&session), snapshot(&manual));
}

#[test]
fn thermal_auto_feed_resolves_current_stack_and_refuses_ambiguous_custody() {
    let mut session = workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let chips = CommodityKey::new(MATERIAL_WOOD, deep_hearth::content::FORM_CHIP);
    let fuel = format!("feed-heat 1 {}", stack_index(&session, chips));
    let charged = primitive_command(&mut session, &fuel);
    assert!(charged.contains("Refresh 'thermal'"), "{charged}");

    let checkpoint = snapshot(&session);
    let missing = session.command("heat 104 auto 1 2").unwrap_err();
    assert!(
        missing.contains("no carried or local stack matches"),
        "{missing}"
    );
    assert_eq!(snapshot(&session), checkpoint);

    let mut explicit = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let command = format!("heat 102 {} 1 1", stack_index(&explicit, green));
    let automatic = primitive_command(&mut session, "heat 102 auto 1 1");
    assert_eq!(automatic, primitive_command(&mut explicit, &command));
    assert_eq!(snapshot(&session), snapshot(&explicit));

    // Two visible custody choices for one recipe must not be silently merged
    // or selected by whichever index happens to come first.
    primitive_command(&mut explicit, "wait finish");
    let mut ambiguous = workshop();
    primitive_command(&mut ambiguous, "ground");
    let selector = format!("stash 1 {} 800", stack_index(&ambiguous, green));
    primitive_command(&mut ambiguous, &selector);
    let before = snapshot(&ambiguous);
    let error = ambiguous.command("heat 102 auto 1 1").unwrap_err();
    assert!(
        error.contains("multiple stacks match this thermal recipe"),
        "{error}"
    );
    assert!(error.contains("1:1"), "{error}");
    assert_eq!(snapshot(&ambiguous), before);
}

fn check_foundry_infrastructure_guidance(session: &mut Session) {
    fn firing_section(session: &mut Session) -> String {
        let before = snapshot(session);
        let catalog = primitive_command(session, "thermal");
        assert_eq!(snapshot(session), before);
        catalog
            .split("102. fire dry clay greenware")
            .nth(1)
            .expect("authored firing recipe")
            .lines()
            .take_while(|line| !line.starts_with("  ") || line.starts_with("     "))
            .collect::<Vec<_>>()
            .join("\n")
    }
    let initial = firing_section(session);
    assert!(
        initial.contains("stone pit kiln with clay lining (assemble 61)"),
        "{initial}"
    );
    assert!(
        initial.contains("fueled stone pit-kiln hearth (build-heat 16)"),
        "{initial}"
    );
    assert_eq!(
        initial.matches("Needs compatible local station:").count(),
        1
    );
    assert_eq!(
        initial
            .matches("Needs compatible local energy store:")
            .count(),
        1
    );
    primitive_command(session, "assemble 61");
    let station = firing_section(session);
    assert!(
        !station.contains("Needs compatible local station:"),
        "{station}"
    );
    assert!(
        station.contains("fueled stone pit-kiln hearth (build-heat 16)"),
        "{station}"
    );
    primitive_command(session, "build-heat 16");
    let installed = firing_section(session);
    assert!(!installed.contains("Needs compatible local"), "{installed}");
}

fn prove_serial_copper_casting(session: &Session) {
    use deep_hearth::content::{FORM_INGOT, MATERIAL_COPPER};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::production::ProductionHandoffStatus;
    let restore = |session: &Session| Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut serial = restore(session);
    let conserved = calculate_matter_accounting(&serial.state).unwrap().total();
    primitive_command(&mut serial, "ground");
    primitive_command(&mut serial, "stash 2 native copper 20");
    primitive_command(&mut serial, "heat 111 2:1 2 1 10 to 1 queue 2");
    let parent = serial.state.production().thermal_order(None).unwrap().id();
    let ground = project_player_inventory(&serial.registries, &serial.state)
        .unwrap()
        .local_containers()[1]
        .stockpile();
    let candidate =
        deep_hearth::production::production_handoff_candidates(&serial.registries, &serial.state)
            .into_iter()
            .map(|entry| entry.request())
            .find(|route| {
                route.parent == parent && route.process.value() == 3 && route.destination == ground
            })
            .expect("cast to ground");
    let command = format!(
        "handoff repeat {} {} {} {} {} {} {}",
        parent.value(),
        candidate.parent.value(),
        candidate.stream.value(),
        candidate.process.value(),
        candidate.equipment.value(),
        candidate.energy.value(),
        candidate.destination.value()
    );
    assert!(primitive_command(&mut serial, "handoff").contains(&command));
    primitive_command(&mut serial, &command);
    let mut replay = restore(&serial);
    let watch = format!("wait order {} 60", parent.value());
    let watched = primitive_command(&mut serial, &watch);
    assert!(
        watched.contains(&format!(
            "Order watch #{}: 2/2 batches completed; complete.",
            parent.value()
        )),
        "{watched}"
    );
    assert_eq!(
        watched.matches("Received 10 g copper ingot").count(),
        2,
        "{watched}"
    );
    // Stop after the final melt, before casting. A saved order must still
    // identify its last downstream job rather than report false completion.
    for _ in 0..12 {
        if replay
            .state
            .production()
            .thermal_order(None)
            .unwrap()
            .is_finished()
        {
            break;
        }
        primitive_command(&mut replay, "wait finish");
    }
    let pending = replay
        .state
        .production()
        .recurring_handoff(parent)
        .expect("final casting remains associated");
    assert!(matches!(
        pending.status(),
        ProductionHandoffStatus::Running(_)
    ));
    assert!(
        primitive_command(&mut replay, "thermal-order")
            .contains("upstream complete; final handoff pending")
    );
    let mut reloaded = restore(&replay);
    assert_eq!(snapshot(&replay), snapshot(&reloaded));
    let final_receipt = primitive_command(&mut reloaded, &watch);
    assert!(
        final_receipt.contains("2/2 batches completed; complete."),
        "{final_receipt}"
    );
    assert_eq!(snapshot(&serial), snapshot(&reloaded));
    for branch in [&mut serial, &mut replay] {
        finish_primitive_work(branch);
        assert!(
            branch
                .state
                .production()
                .thermal_order(None)
                .unwrap()
                .is_finished()
        );
        let link = branch
            .state
            .production()
            .production_handoffs()
            .next()
            .unwrap();
        assert!(matches!(
            link.status(),
            ProductionHandoffStatus::Complete(_)
        ));
        assert_ne!(link.request().parent, parent);
        assert_eq!(link.recurring_order(), None);
        let pile = branch.state.inventory().get_stockpile(ground).unwrap();
        assert_eq!(
            pile.get_mass(CommodityKey::new(MATERIAL_COPPER, FORM_INGOT)),
            Mass::from_milligrams(20_000)
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&serial), snapshot(&replay));
}

#[test]
fn natural_wilderness_reaches_cast_copper_reinforcement() {
    use deep_hearth::content::{FORM_INGOT, FORM_REINFORCEMENT, MATERIAL_COPPER};
    let mut session = Session::new_natural_in_habitat(
        13_997_539_925_028_657_662,
        Some(deep_hearth::world::HabitatKind::MixedWoodland),
    )
    .unwrap();
    // Two natural clay deposits fund the foundry. All material, including
    // the copper, comes from the actual wilderness and ordinary commands.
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
        "craft 101 2",
        "wait finish",
        "craft 105",
        "wait finish",
        "trek e 8 rugged steady",
        "trek s 5 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 6 rugged steady",
        "trek n 10 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek n 25 rugged steady",
        "drink 1",
        "wait finish",
        "trek e 15 rugged steady",
        "trek s 17 rugged steady",
        "begin gather 1 1500",
        "wait finish",
        "craft 61 3",
        "wait finish",
        "assemble 61",
        "build-heat 16",
        "build-heat 17",
        "feed-heat 1 2",
        "heat 102 auto 1 1 1600",
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "assemble 63",
        "heat 102 auto 1 1",
        "wait finish",
        // A rain-only front interrupts this unattended firing watch.
        "wait finish",
        "heat 104 auto 1 2",
        "wait finish",
        "place-store 13",
        "heat 106 auto 1 1",
        "wait finish",
        "heat 107 auto 1 2",
        "wait finish",
        "assemble 62",
        "trek n 17 rugged steady",
        "trek w 15 rugged steady",
        "trek w 8 rugged steady",
        "trek n 7 rugged steady",
        "begin gather 1 1000",
        "wait finish",
        "craft 7 2",
        "wait finish",
        "craft 8 2",
        "wait finish",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
        "trek e 8 rugged steady",
        "begin prospect copper 2 with 1",
        "wait finish",
        "mine copper 200 with 2 repeat 2",
        "dress 15 8 100 repeat 4",
        "dress 13 8 200 repeat 2",
        "trek s 7 rugged steady",
        "drink 1",
        "wait finish",
        "trek e 15 rugged steady",
        "trek s 17 rugged steady",
        "wait boundary",
        "feed-heat 1 2",
    ] {
        primitive_command(&mut session, command);
    }
    prove_serial_copper_casting(&session);
    primitive_command(&mut session, "heat 111 auto 2 1 20 to 1");
    primitive_command(&mut session, "wait finish");
    let before = snapshot(&session);
    let storage = primitive_command(&mut session, "storage");
    assert!(
        storage.contains("1:1 | molten copper | 20 g | 1084.62 C"),
        "{storage}"
    );
    assert!(
        storage.contains("Cast molten metal using 'thermal'"),
        "{storage}"
    );
    let thermal = primitive_command(&mut session, "thermal find cast pure copper");
    assert!(
        thermal.contains("Stack 1:1: molten copper | 20 g | 1084.62 C"),
        "{thermal}"
    );
    assert!(thermal.contains("heat 3 1:1 3 2 | ready"), "{thermal}");
    assert!(
        session
            .command("dismantle-store 1")
            .unwrap_err()
            .contains("Cast molten metal using 'thermal'")
    );
    assert_eq!(snapshot(&session), before);
    let conserved = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    primitive_command(&mut session, "heat 3 auto 3 2");
    let interrupted = primitive_command(&mut session, "wait finish");
    assert!(interrupted.contains("weather has shifted"), "{interrupted}");
    assert!(
        interrupted.contains("Local production: cast pure copper"),
        "{interrupted}"
    );
    let completed = finish_primitive_work(&mut session);
    assert!(
        completed.contains("Received 20 g copper ingot"),
        "{completed}"
    );
    let ingot = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, ingot) - 1].mass(),
        Mass::from_milligrams(20_000)
    );
    assert!(inv.local_containers()[0].stacks().is_empty());
    primitive_command(&mut session, "craft 55");
    finish_primitive_work(&mut session);
    let reinforcement = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, reinforcement) - 1].mass(),
        Mass::from_milligrams(20_000)
    );
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        conserved
    );
    assert!(primitive_command(&mut session, "status").contains("vitality 100%"));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn primitive_foundry_from_gathered_clay_wood_stone_and_mined_copper() {
    use deep_hearth::content::{
        FORM_CHIP, FORM_CRUSHED, FORM_FIRED_INGOT_MOLD, FORM_GREENWARE_INGOT_MOLD, FORM_INGOT,
        FORM_MOLTEN, FORM_NATIVE_METAL, FORM_ORE, MATERIAL_COPPER,
    };
    use deep_hearth::matter::calculate_matter_accounting;

    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 5000",
        "gather 1 3800",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 4000",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 5000",
        "gather 1 1500",
        "craft 101 2",
        "craft 105",
        "craft 61 3",
        "craft 14",
        "craft 7 2",
        "craft 8 2",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
    ] {
        primitive_command(&mut session, command);
        finish_primitive_work(&mut session);
    }

    check_foundry_infrastructure_guidance(&mut session);
    primitive_command(&mut session, "build-heat 17");

    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let fuel = format!("feed-heat 1 {}", stack_index(&session, chips));
    primitive_command(&mut session, &fuel);
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let green_mold = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_INGOT_MOLD);
    let fired_mold = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_INGOT_MOLD);
    let green_index = stack_index(&session, green);
    let before = snapshot(&session);
    let menu = primitive_command(&mut session, "thermal");
    assert!(
        menu.contains("selected batch 3200 g exceeds equipment capacity 2400 g"),
        "{menu}"
    );
    let oversized = format!("heat 102 {green_index} 1 1");
    assert!(session.command(&oversized).unwrap_err().contains("3200 g"));
    assert_eq!(snapshot(&session), before);
    let firing = format!("heat 102 {green_index} 1 1 1600");
    primitive_command(&mut session, &firing);
    finish_primitive_work(&mut session);
    let hot = snapshot(&session);
    let error = session.command("assemble 63").unwrap_err();
    assert!(
        error.contains("fired ceramic provisions crock body is too hot for hand assembly"),
        "{error}"
    );
    assert!(error.contains("826.85 C"), "{error}");
    assert_eq!(snapshot(&session), hot);
    let cooling = format!("heat 104 {} 1 2", stack_index(&session, fired));
    let before = snapshot(&session);
    let menu = primitive_command(&mut session, "thermal");
    assert_eq!(snapshot(&session), before);
    primitive_command(&mut session, &cooling);
    let job = session.state.production().jobs().next().unwrap();
    let forecast = format!(
        "{cooling} | ready | work {} | releases {}",
        activity::gathering_duration(job.active_duration().value()),
        fire::energy_label(job.released_energy().unwrap().energy())
    );
    assert!(menu.contains(&forecast), "{menu}");
    finish_primitive_work(&mut session);
    primitive_command(&mut session, "assemble 63");
    let fuel = format!("feed-heat 1 {}", stack_index(&session, chips));
    primitive_command(&mut session, &fuel);
    let firing = format!("heat 102 {} 1 1", stack_index(&session, green));
    primitive_command(&mut session, &firing);
    finish_primitive_work(&mut session);
    let cooling = format!("heat 104 {} 1 2", stack_index(&session, fired));
    primitive_command(&mut session, &cooling);
    finish_primitive_work(&mut session);
    primitive_command(&mut session, "place-store 13");

    let firing = format!("heat 106 {} 1 1", stack_index(&session, green_mold));
    primitive_command(&mut session, &firing);
    finish_primitive_work(&mut session);
    let cooling = format!("heat 107 {} 1 2", stack_index(&session, fired_mold));
    primitive_command(&mut session, &cooling);
    finish_primitive_work(&mut session);
    primitive_command(&mut session, "assemble 62");

    primitive_command(&mut session, "prospect copper 2 with 1");
    finish_primitive_work(&mut session);
    for _ in 0..2 {
        primitive_command(&mut session, "mine copper 200 with 2");
        finish_primitive_work(&mut session);
    }
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let crushed = CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED);
    let native = CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL);
    let molten = CommodityKey::new(MATERIAL_COPPER, FORM_MOLTEN);
    let ingot = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    for _ in 0..4 {
        let break_ore = format!("dress 15 {} 100", stack_index(&session, ore));
        primitive_command(&mut session, &break_ore);
        finish_primitive_work(&mut session);
        let sort = format!("dress 13 {} 100", stack_index(&session, crushed));
        primitive_command(&mut session, &sort);
        finish_primitive_work(&mut session);
    }
    let fuel = format!("feed-heat 1 {}", stack_index(&session, chips));
    primitive_command(&mut session, &fuel);
    let index = stack_index(&session, native);
    let before = snapshot(&session);
    for bad in [
        "build-heat 0".to_owned(),
        format!("heat 111 {index} 2 1 20"),
        format!("heat 111 {index} 1 1 20 to 1"),
        format!("heat 2 {index} 2 1 20 to 1"),
        format!("heat 111 {index} 2 2 20 to 1"),
        format!("heat 111 {index} 2 1 26 to 1"),
        format!("heat 111 {index} 2 1 20 to 2"),
    ] {
        assert!(session.command(&bad).is_err(), "{bad}");
        assert_eq!(snapshot(&session), before);
    }
    let melting = format!("heat 111 {index} 2 1 20 to 1");
    let catalog = primitive_command(&mut session, "thermal");
    assert!(catalog.contains(&format!("{melting} | ready")), "{catalog}");
    assert!(
        catalog.contains("Nominal batch upgrade: 20 g -> 80 g"),
        "{catalog}"
    );
    assert!(catalog.contains("(upgrade 2 64)"), "{catalog}");
    assert_eq!(snapshot(&session), before);
    primitive_command(&mut session, &melting);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let vessel = inv.local_containers()[0].stockpile();
    let pack = inv.carried().stockpile();
    assert_eq!(
        inv.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(20_000)
    );
    let pending = snapshot(&session);
    assert!(
        deep_hearth::inventory::validate_start_storage_enclosure_dismantling(
            &session.registries,
            &session.state,
            vessel,
            pack,
        )
        .is_err()
    );
    assert_eq!(snapshot(&session), pending);
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        finish_primitive_work(&mut session),
        finish_primitive_work(&mut restored)
    );
    assert_eq!(snapshot(&session), snapshot(&restored));

    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let liquid = &inv.local_containers()[0].stacks()[0];
    assert_eq!(liquid.commodity(), molten);
    assert!(
        inv.carried()
            .stacks()
            .iter()
            .all(|stack| stack.commodity() != molten)
    );
    let full = snapshot(&session);
    assert!(session.command("withdraw 1 1").is_err());
    assert!(
        deep_hearth::inventory::validate_start_storage_enclosure_dismantling(
            &session.registries,
            &session.state,
            vessel,
            pack,
        )
        .is_err()
    );
    assert_eq!(snapshot(&session), full);
    assert_eq!(liquid.mass(), Mass::from_milligrams(20_000));
    assert_eq!(
        liquid.temperature(),
        Temperature::from_millikelvin(1_357_770)
    );
    let casting = "heat 3 1:1 3 2 20";
    let catalog = primitive_command(&mut session, "thermal");
    assert!(catalog.contains("heat 3 1:1 3 2 | ready"), "{catalog}");
    primitive_command(&mut session, casting);
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        finish_primitive_work(&mut session),
        finish_primitive_work(&mut restored)
    );
    assert_eq!(snapshot(&session), snapshot(&restored));
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let cast = &inv.carried().stacks()[stack_index(&session, ingot) - 1];
    assert_eq!(cast.mass(), Mass::from_milligrams(20_000));
    assert_eq!(cast.temperature(), Temperature::from_millikelvin(293_150));
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, native) - 1].mass(),
        Mass::from_milligrams(6_000)
    );
    assert!(inv.local_containers()[0].stacks().is_empty());
    exercise_player_made_kobold_worksite(&session);
    primitive_command(&mut session, "craft 55");
    finish_primitive_work(&mut session);
    let reinforcement =
        CommodityKey::new(MATERIAL_COPPER, deep_hearth::content::FORM_REINFORCEMENT);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, reinforcement) - 1].mass(),
        Mass::from_milligrams(20_000)
    );
    exercise_expanded_fueled_foundry(&mut session);
    let _ = deep_hearth::inventory::validate_start_storage_enclosure_dismantling(
        &session.registries,
        &session.state,
        vessel,
        pack,
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    finish_primitive_work(&mut session);
    assert!(
        session
            .state
            .inventory()
            .get_stockpile(vessel)
            .unwrap()
            .enclosure()
            .is_none()
    );
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, fired) - 1].mass(),
        Mass::from_milligrams(1_600_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

/// Fork the real first foundry: manufacture the scout's machinery and parts
/// with normal commands rather than constructing an artificial enemy loadout.
fn exercise_player_made_kobold_worksite(source: &Session) {
    let mut session = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(source))
            .unwrap()
            .into_state(&source.registries)
            .unwrap(),
        seed: None,
    };
    for command in [
        "trek n 1 steady",
        "drink 1",
        "trek e 1 steady",
        "gather 1 4000",
        "craft 35",
        "craft 8 2",
        "trek n 1 steady",
        "build-power 8",
        "trek w 1 steady",
        "gather 1 100",
    ] {
        primitive_command(&mut session, command);
        finish_primitive_work(&mut session);
    }
    for name in ["wood handle", "copper ingot", "berries"] {
        let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
        let index = inventory
            .carried()
            .stacks()
            .iter()
            .position(|stack| {
                session
                    .registries
                    .materials()
                    .commodity_name(stack.commodity())
                    == Some(name)
            })
            .unwrap()
            + 1;
        primitive_command(&mut session, &format!("select {index}"));
        primitive_command(&mut session, "drop");
    }
    primitive_command(&mut session, "empty");
    primitive_command(&mut session, "trek w 1 steady");
    primitive_command(&mut session, "trek w 1 rugged steady");
    for _ in 0..30 {
        primitive_command(&mut session, "wait 7200");
    }
    let mut sight = primitive_command(&mut session, "trek e 1 rugged steady");
    for _ in 0..50 {
        if sight
            .lines()
            .any(|line| line.starts_with("Visible scout") && line.contains("defending"))
        {
            break;
        }
        sight = primitive_command(&mut session, "wait 360");
    }
    assert!(
        sight
            .lines()
            .any(|line| line.starts_with("Visible scout") && line.contains("defending")),
        "{sight}"
    );
    primitive_command(&mut session, "trek e 1 steady");
    let mut struck = false;
    for _ in 0..5 {
        let report = primitive_command(&mut session, "wait 360");
        if report.contains("0.8000% vitality lost") {
            struck = true;
            break;
        }
    }
    assert!(
        struck,
        "player-manufactured copper head must enable a real counterstroke"
    );
    primitive_command(&mut session, "trek e 1 steady");
    for _ in 0..3 {
        primitive_command(&mut session, "wait 10");
    }
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let ingot = CommodityKey::new(
        deep_hearth::content::MATERIAL_COPPER,
        deep_hearth::content::FORM_INGOT,
    );
    assert_eq!(
        inv.carried().stacks()[stack_index(&session, ingot) - 1].mass(),
        Mass::from_milligrams(15_000)
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

/// Continue the ordinary first foundry rather than provisioning a new machine or metal.
fn exercise_expanded_fueled_foundry(session: &mut Session) {
    use deep_hearth::content::{
        EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE, EQUIPMENT_FUELED_COPPER_CRUCIBLE, FORM_CHIP,
        FORM_CRUSHED, FORM_INGOT, FORM_NATIVE_METAL, FORM_ORE, MATERIAL_COPPER,
    };
    let furnace = session
        .state
        .available_local_equipment()
        .find(|record| record.definition() == EQUIPMENT_FUELED_COPPER_CRUCIBLE)
        .unwrap()
        .id();
    let condition = session
        .state
        .equipment()
        .get_equipment(furnace)
        .unwrap()
        .condition();
    let before = snapshot(session);
    assert!(session.command("upgrade 2 64").is_err());
    assert_eq!(snapshot(session), before);
    for command in ["gather 1 2000", "craft 101"] {
        primitive_command(session, command);
        finish_primitive_work(session);
    }
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let log = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    primitive_command(
        session,
        &format!("feed-heat 1 {}", stack_index(session, log)),
    );
    primitive_command(
        session,
        &format!("heat 102 {} 1 1", stack_index(session, green)),
    );
    finish_primitive_work(session);
    let hot = snapshot(session);
    assert!(
        session
            .command("upgrade 2 64")
            .unwrap_err()
            .contains("too hot")
    );
    assert_eq!(snapshot(session), hot);
    primitive_command(
        session,
        &format!("heat 104 {} 1 2", stack_index(session, fired)),
    );
    finish_primitive_work(session);
    let catalog = primitive_command(session, "gear");
    assert!(
        catalog
            .lines()
            .any(|line| line.contains("upgrade 2 64:") && line.ends_with("ready")),
        "{catalog}"
    );
    primitive_command(session, "upgrade 2 64");
    let record = session.state.equipment().get_equipment(furnace).unwrap();
    assert_eq!(
        record.definition(),
        EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE
    );
    assert_eq!(record.condition(), condition);
    assert_eq!(record.embodied_mass(), Mass::from_milligrams(4_500_000));
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let crushed = CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED);
    let native = CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL);
    for _ in 0..6 {
        primitive_command(session, "mine copper 200 with 2");
        finish_primitive_work(session);
        for _ in 0..2 {
            primitive_command(
                session,
                &format!("dress 15 {} 100", stack_index(session, ore)),
            );
            finish_primitive_work(session);
        }
        primitive_command(
            session,
            &format!("dress 13 {} 200", stack_index(session, crushed)),
        );
        finish_primitive_work(session);
    }
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    primitive_command(
        session,
        &format!("feed-heat 1 {}", stack_index(session, chips)),
    );
    let index = stack_index(session, native);
    let before = snapshot(session);
    assert!(
        session
            .command(&format!("heat 111 {index} 2 1 84 to 1"))
            .is_err()
    );
    assert_eq!(snapshot(session), before);
    let melting = format!("heat 111 {index} 2 1 80 to 1");
    let catalog = primitive_command(session, "thermal");
    assert!(catalog.contains(&format!("{melting} | ready")), "{catalog}");
    primitive_command(session, &melting);
    let job = session.state.production().jobs().next().unwrap();
    assert!(job.consumed_energy().unwrap().energy() > deep_hearth::core::quantity::Energy::ZERO);
    let saved = snapshot(session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        finish_primitive_work(session),
        finish_primitive_work(&mut restored)
    );
    assert_eq!(snapshot(session), snapshot(&restored));
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inv.local_containers()[0].stacks()[0].mass(),
        Mass::from_milligrams(80_000)
    );
    for _ in 0..4 {
        primitive_command(session, "heat 3 1:1 3 2 20");
        finish_primitive_work(session);
    }
    let ingot = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(inv.local_containers()[0].stacks().is_empty());
    assert_eq!(
        inv.carried().stacks()[stack_index(session, ingot) - 1].mass(),
        Mass::from_milligrams(80_000)
    );
    assert_eq!(
        inv.carried().stacks()[stack_index(session, native) - 1].mass(),
        Mass::from_milligrams(4_000)
    );
}

fn fueled_workshop() -> Session {
    let mut session = workshop();
    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    session.command(&fuel).unwrap();
    session
}

#[test]
fn ambiguous_campfire_and_kiln_use_lists_both_real_fueling_commands() {
    use deep_hearth::content::{ENERGY_STONE_PIT_KILN_HEARTH, ENERGY_STONE_RING_CAMPFIRE};
    use deep_hearth::core::quantity::Energy;

    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 3000",
        "wait work",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 3000",
        "wait work",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "craft 61",
        "wait work",
        "build-fire",
        "build-heat 16",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let fuel = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let fire = session
        .state
        .available_local_energy_stores()
        .find(|store| store.definition() == ENERGY_STONE_RING_CAMPFIRE)
        .unwrap()
        .id();
    let hearth = session
        .state
        .available_local_energy_stores()
        .find(|store| store.definition() == ENERGY_STONE_PIT_KILN_HEARTH)
        .unwrap()
        .id();
    let stack = stack_index(&session, fuel);
    session.command(&format!("select {stack}")).unwrap();
    let report = session.command("use up").unwrap().0;
    assert!(report.contains("2 local"), "{report}");
    assert!(
        report.contains("feed-fire") && report.contains("feed-heat"),
        "{report}"
    );
    assert_eq!(
        session.state.energy().get_store(fire).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        session.state.energy().get_store(hearth).unwrap().stored(),
        Energy::ZERO
    );
    assert!(session.command("fire").unwrap().0.contains("feed-fire 1"));
    assert!(
        session
            .command("thermal")
            .unwrap()
            .0
            .contains("feed-heat 1")
    );
    session
        .command(&format!("feed-fire 1 {}", stack_index(&session, fuel)))
        .unwrap();
    session
        .command(&format!("feed-heat 1 {}", stack_index(&session, fuel)))
        .unwrap();
    assert!(session.state.energy().get_store(fire).unwrap().stored() > Energy::ZERO);
    assert!(session.state.energy().get_store(hearth).unwrap().stored() > Energy::ZERO);
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn personal_watch_reports_stationary_receipts_without_stopping_hand_work() {
    let mut session = fueled_workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    primitive_command(&mut session, "ground");
    let firing = format!("heat 102 {} 1 1 800 to 1", stack_index(&session, green));
    primitive_command(&mut session, &firing);
    primitive_command(&mut session, "craft 14");
    let checkpoint = snapshot(&session);
    let mut stepped = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let interrupted = primitive_command(&mut stepped, "wait finish");
    assert!(
        interrupted.contains("Thermal batch completed:"),
        "{interrupted}"
    );
    assert!(stepped.state.player_work().active().is_some());
    finish_primitive_work(&mut stepped);
    let watched = primitive_command(&mut session, "wait personal");
    assert!(watched.contains("Thermal batch completed:"), "{watched}");
    assert!(
        watched.contains("Craft completed: shape timber boards"),
        "{watched}"
    );
    assert!(session.state.player_work().active().is_none());
    assert_eq!(snapshot(&session), snapshot(&stepped));
    let finished = snapshot(&session);
    assert!(session.command("wait personal").is_err());
    assert_eq!(snapshot(&session), finished);

    // An output delivered into the pack still changes the player's immediate
    // custody and must interrupt the opt-in watch just like an ordinary wait.
    let mut carried = fueled_workshop();
    let firing = format!("heat 102 {} 1 1 800", stack_index(&carried, green));
    primitive_command(&mut carried, &firing);
    primitive_command(&mut carried, "craft 14");
    let interrupted = primitive_command(&mut carried, "wait personal");
    assert!(
        interrupted.contains("Thermal batch completed:"),
        "{interrupted}"
    );
    assert!(
        interrupted.contains("Personal watch interrupted"),
        "{interrupted}"
    );
    assert!(carried.state.player_work().active().is_some());
}

#[test]
fn unattended_completion_does_not_hide_a_simultaneous_gathering_receipt() {
    use deep_hearth::core::time::{ControlTick, SimulationTick};
    use deep_hearth::simulation::advance_neutral_control_span;
    use std::num::NonZeroU64;

    let mut session = fueled_workshop();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let firing = format!("heat 102 {} 1 1", stack_index(&session, green));
    session.command(&firing).unwrap();
    let due = session
        .state
        .production()
        .jobs()
        .next()
        .unwrap()
        .completes_at();
    let mass = Mass::from_milligrams(100_000);
    let option = player_surface_gathering_options(&session.registries, &session.state).unwrap()[0];
    let remaining_before = option.source_mass();
    let duration = option.duration_for_mass(mass).unwrap();
    let gather_at =
        ControlTick::from_simulation_tick(SimulationTick::new(due.value() - duration.value()))
            .unwrap();
    while session.state.control_tick() < gather_at {
        let budget =
            NonZeroU64::new(gather_at.value() - session.state.control_tick().value()).unwrap();
        let _ =
            advance_neutral_control_span(&session.registries, &mut session.state, budget).unwrap();
    }
    let report = session.command("gather 1 100 repeat 2").unwrap().0;
    assert!(report.contains("Thermal batch completed:"), "{report}");
    assert!(
        report.contains("Gather repeat: 1 batches completed."),
        "{report}"
    );
    assert!(
        report.contains("interrupted after 1 completed batches"),
        "{report}"
    );
    assert_eq!(session.state.tick(), due);
    assert!(session.state.player_work().active().is_none());
    assert_eq!(
        option
            .refresh(&session.registries, &session.state)
            .unwrap()
            .unwrap()
            .source_mass(),
        remaining_before.checked_sub(mass).unwrap()
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn unattended_stationary_output_is_announced_only_at_its_local_custody() {
    use deep_hearth::content::{ENERGY_STONE_PIT_KILN_HEARTH, PROCESS_FIRE_CLAY_CROCK};
    use deep_hearth::inventory::MaterialLotSelection;
    use deep_hearth::logistics::validate_allocate_player_ground_stockpile;
    use deep_hearth::production::validate_start_player_process;
    use deep_hearth::thermal::{SensibleHeatingRequest, resolve_sensible_heating_process};

    let mut session = fueled_workshop();
    let source = session
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let destination = validate_allocate_player_ground_stockpile(
        &session.registries,
        &session.state,
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let selections = session
        .state
        .inventory()
        .lot_ids(source)
        .filter_map(|id| {
            let lot = session.state.inventory().get_lot(id).unwrap();
            (lot.commodity() == green).then(|| MaterialLotSelection::new(id, lot.mass()))
        })
        .collect::<Vec<_>>();
    assert!(!selections.is_empty());
    let equipment = equipment::local_stationary(&session.state)[0];
    let energy = session
        .state
        .available_local_energy_stores()
        .find(|store| store.definition() == ENERGY_STONE_PIT_KILN_HEARTH)
        .unwrap()
        .id();
    let target = session
        .registries
        .thermal()
        .get_sensible_heating(PROCESS_FIRE_CLAY_CROCK)
        .unwrap()
        .heat_conversion()
        .unwrap()
        .minimum_temperature();
    let resolved = resolve_sensible_heating_process(
        &session.registries,
        &session.state,
        SensibleHeatingRequest::new(
            PROCESS_FIRE_CLAY_CROCK,
            source,
            &selections,
            equipment,
            energy,
            target,
        ),
    )
    .unwrap();
    let job = validate_start_player_process(
        &session.registries,
        &session.state,
        resolved.process_resolution(),
        source,
        destination,
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    let before_inventory = snapshot(&session);
    let projected = project_player_inventory(&session.registries, &session.state).unwrap();
    let (index, local) = projected
        .local_containers()
        .iter()
        .enumerate()
        .find(|(_, stockpile)| stockpile.stockpile() == destination)
        .unwrap();
    assert_eq!(local.stored(), Mass::ZERO);
    assert_eq!(local.reserved_inbound(), Mass::from_milligrams(1_600_000));
    let inventory = session.command("inventory").unwrap().0;
    assert!(
        inventory.contains(&format!(
            "Local storage {}: open ground stockpile | 0 g / 10000 g | 1600 g reserved inbound | 8400 g available",
            index + 1,
        )),
        "{inventory}"
    );
    assert_eq!(snapshot(&session), before_inventory);
    let storage = session.command("storage").unwrap().0;
    assert!(
        storage.contains(&format!(
            "{}. open ground stockpile | 0 g / 10000 g | 1600 g reserved inbound | 8400 g available",
            index + 1,
        )),
        "{storage}"
    );
    assert_eq!(snapshot(&session), before_inventory);
    let at = session.player_position().unwrap();
    let due = session
        .state
        .production()
        .get_job(job)
        .unwrap()
        .completes_at();
    let mut remote = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let local_status = session.command("status").unwrap().0;
    assert!(
        local_status.contains("Local production: fire dry clay greenware in a fueled kiln"),
        "{local_status}"
    );
    assert!(
        local_status.contains("scheduled completion in"),
        "{local_status}"
    );
    assert_eq!(remote.command("status").unwrap().0, local_status);
    assert_eq!(snapshot(&session), before_inventory);
    remote.command("trek w 1 steady").unwrap();
    assert_ne!(remote.player_position().unwrap(), at);
    assert!(remote.state.tick() < due);
    let remote_before = snapshot(&remote);
    assert!(
        !remote
            .command("status")
            .unwrap()
            .0
            .contains("Local production:")
    );
    assert!(remote.command("wait finish").is_err());
    assert!(remote.command("wait work").is_err());
    assert_eq!(snapshot(&remote), remote_before);
    let wait_for_output = |session: &mut Session, command: &str| {
        let mut output = String::new();
        for _ in 0..200 {
            if session.state.production().get_job(job).is_none() {
                return output;
            }
            output.push_str(&session.command(command).unwrap().0);
        }
        panic!("unattended job did not finish");
    };
    let local_report = wait_for_output(&mut session, "wait work");
    let remote_report = wait_for_output(&mut remote, "wait 7200");
    assert!(
        local_report.contains("Thermal batch completed:"),
        "{local_report}"
    );
    assert!(local_report.contains("(local storage)"), "{local_report}");
    assert_eq!(session.state.tick(), due);
    let settled = snapshot(&session);
    let storage = session.command("storage").unwrap().0;
    assert!(
        storage.contains(&format!(
            "{}. open ground stockpile | 1600 g / 10000 g | 0 g reserved inbound | 8400 g available",
            index + 1,
        )),
        "{storage}"
    );
    assert_eq!(snapshot(&session), settled);
    assert!(
        !remote_report.contains("Thermal batch completed:"),
        "{remote_report}"
    );
    assert!(
        !remote_report.contains("Received 1600 g"),
        "{remote_report}"
    );
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    for state in [&session.state, &remote.state] {
        assert_eq!(
            state
                .inventory()
                .get_stockpile(destination)
                .unwrap()
                .get_mass(fired),
            Mass::from_milligrams(1_600_000)
        );
        assert_eq!(
            deep_hearth::core::state::validate_loaded_state(&session.registries, state),
            Ok(())
        );
    }
}

#[test]
fn delayed_mining_output_is_announced_only_at_its_local_custody() {
    use deep_hearth::content::{FORM_ORE, MATERIAL_COPPER, MINING_METHOD_HAND_PICK};
    use deep_hearth::core::time::{ControlTick, SimulationTick};
    use deep_hearth::logistics::validate_allocate_player_ground_stockpile;
    use deep_hearth::mining::{MiningTargetRequest, resolve_mining_target, validate_start_mining};
    use deep_hearth::simulation::advance_neutral_control_span;
    use deep_hearth::spatial::{VoxelBounds, VoxelCoord};
    use std::num::NonZeroU64;

    let mut session = workshop_with_tools(true);
    session.command("prospect copper 2 with 1").unwrap();
    session.command("wait work").unwrap();
    session.command("wait boundary").unwrap();
    let origin = session.player_position().unwrap();
    let destination = validate_allocate_player_ground_stockpile(
        &session.registries,
        &session.state,
        Mass::from_milligrams(10_000_000),
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    let target = resolve_mining_target(
        &session.state,
        MiningTargetRequest::new(
            VoxelBounds::new(
                origin,
                VoxelCoord::new(origin.x() + 1, origin.y() + 1, origin.z() + 1),
            )
            .unwrap(),
            MATERIAL_COPPER,
        ),
    )
    .unwrap();
    let tool = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .equipment()[1]
        .equipment();
    let mass = Mass::from_milligrams(200_000);
    let mut trial = serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let trial_job = validate_start_mining(
        &session.registries,
        &trial,
        MINING_METHOD_HAND_PICK,
        target,
        destination,
        tool,
        mass,
    )
    .unwrap()
    .commit(&mut trial)
    .unwrap();
    let duration = trial
        .mining()
        .get_job(trial_job)
        .unwrap()
        .completes_at()
        .value()
        - trial.tick().value();

    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    session.command(&fuel).unwrap();
    let firing = format!(
        "heat 102 {} 1 1",
        stack_index(
            &session,
            CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK)
        )
    );
    session.command(&firing).unwrap();
    let due = session
        .state
        .production()
        .jobs()
        .next()
        .unwrap()
        .completes_at();
    let mining_at =
        ControlTick::from_simulation_tick(SimulationTick::new(due.value() - duration)).unwrap();
    assert!(
        mining_at >= session.state.control_tick(),
        "firing must outlast mining"
    );
    while session.state.control_tick() < mining_at {
        let budget =
            NonZeroU64::new(mining_at.value() - session.state.control_tick().value()).unwrap();
        let _ =
            advance_neutral_control_span(&session.registries, &mut session.state, budget).unwrap();
    }
    let job = validate_start_mining(
        &session.registries,
        &session.state,
        MINING_METHOD_HAND_PICK,
        target,
        destination,
        tool,
        mass,
    )
    .unwrap()
    .commit(&mut session.state)
    .unwrap();
    assert_eq!(
        session.state.mining().get_job(job).unwrap().completes_at(),
        due
    );
    let mut report = String::new();
    while session.state.player_work().active().is_some() {
        report.push_str(&session.command("wait work").unwrap().0);
    }
    assert!(report.contains("Thermal batch completed:"), "{report}");
    assert!(!report.contains("Mining produced:"), "{report}");
    assert!(
        session
            .state
            .mining()
            .get_job(job)
            .unwrap()
            .is_awaiting_settlement()
    );
    assert_eq!(session.state.tick(), due);

    let mut remote = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut remote_report = remote.command("trek w 1 steady").unwrap().0;
    assert_ne!(remote.player_position().unwrap(), origin, "{remote_report}");
    let wait_for_output = |session: &mut Session| {
        let mut output = String::new();
        for _ in 0..10 {
            if session.state.mining().get_job(job).is_none() {
                return output;
            }
            output.push_str(&session.command("wait 720").unwrap().0);
        }
        panic!("deferred mining did not settle");
    };
    let local_report = wait_for_output(&mut session);
    remote_report.push_str(&wait_for_output(&mut remote));
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    for state in [&session.state, &remote.state] {
        assert_eq!(
            state
                .inventory()
                .get_stockpile(destination)
                .unwrap()
                .get_mass(ore),
            mass
        );
        assert_eq!(
            deep_hearth::core::state::validate_loaded_state(&session.registries, state),
            Ok(())
        );
    }
    assert!(
        local_report.contains("Mining produced: 200 g copper ore"),
        "{local_report}"
    );
    assert_eq!(session.state.tick().value(), due.value() + 1);
    assert!(
        !remote_report.contains("Mining produced:"),
        "{remote_report}"
    );
    assert!(
        remote.state.tick().value() > due.value() + 1,
        "unseen settlement must not interrupt a wait: {remote_report}"
    );
}

#[test]
fn ceramic_workshop_fires_and_cools_the_gathered_player_stack() {
    let mut session = workshop();
    let before = snapshot(&session);
    let (catalog, _) = session.command("thermal").unwrap();
    assert!(
        catalog.contains("fueled stone pit-kiln hearth"),
        "{catalog}"
    );
    assert!(catalog.contains("stone ceramic cooling bed"), "{catalog}");
    assert!(
        catalog.contains("Fuel: up to 1000 g timber log per charge"),
        "{catalog}"
    );
    assert!(
        catalog.contains(
            "fueled stone pit-kiln hearth | 0.000 MJ stored / 24.000 MJ capacity | extinguished"
        ),
        "{catalog}"
    );
    assert!(
        catalog.contains(
            "stone ceramic cooling bed | 0.000 MJ stored / 6.000 MJ capacity | heat sink"
        ),
        "{catalog}"
    );
    assert!(catalog.contains("826.85 C target"), "{catalog}");
    assert!(
        catalog.contains("unfired") || catalog.contains("Stack"),
        "{catalog}"
    );
    let green = CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK);
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let firing = format!("heat 102 {} 1 1", stack_index(&session, green));
    let error = session.command(&firing).unwrap_err();
    assert!(
        error.contains("0.000 MJ available; batch requires 1.161864 MJ"),
        "{error}"
    );
    assert!(error.contains("feed-heat 1 STACK [grams]"), "{error}");
    assert!(error.contains("Reassess after fueling"), "{error}");
    assert!(catalog.contains(&error), "{catalog}");
    assert_eq!(snapshot(&session), before);
    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    session.command(&fuel).unwrap();
    let firing = format!("heat 102 {} 1 1", stack_index(&session, green));
    let (catalog, _) = session.command("thermal").unwrap();
    assert!(catalog.contains(&format!("{firing} | ready")), "{catalog}");
    assert!(catalog.contains("passive burn remaining"), "{catalog}");

    // A real jump on the slow boundary leaves the feet in the workshop's
    // voxel for a few control samples. Locality alone must not authorize
    // loading a batch whose output is reserved in the moving player's pack.
    let mut airborne = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    while airborne.state.control_tick().value() % CONTROL_TICKS_PER_SIMULATION_TICK
        != CONTROL_TICKS_PER_SIMULATION_TICK - 1
    {
        let _ = deep_hearth::simulation::advance_control_tick(
            &airborne.registries,
            &mut airborne.state,
        )
        .unwrap();
    }
    let origin = airborne.player_position().unwrap();
    airborne.command("jump").unwrap();
    assert!(airborne.state.control_tick().is_simulation_boundary());
    assert_eq!(airborne.player_position().unwrap(), origin);
    assert!(
        airborne
            .state
            .logistics()
            .player()
            .unwrap()
            .body()
            .vertical_velocity()
            .nanometers_per_second()
            > 0
    );
    let before = snapshot(&airborne);
    let (catalog, _) = airborne.command("thermal").unwrap();
    assert!(catalog.contains("fixed footing"), "{catalog}");
    let error = airborne.command(&firing).unwrap_err();
    assert!(error.contains("fixed footing"), "{error}");
    assert_eq!(snapshot(&airborne), before);

    session.command(&firing).unwrap();
    let before_inventory = snapshot(&session);
    let pending = project_player_inventory(&session.registries, &session.state).unwrap();
    let carried = pending.carried();
    assert_eq!(carried.reserved_inbound(), Mass::from_milligrams(1_600_000));
    let inventory = session.command("inventory").unwrap().0;
    assert!(
        inventory.contains(&format!(
            "Carried matter: {} g / {} g | 1600 g reserved inbound | {} g available",
            view::grams(carried.stored()),
            view::grams(carried.capacity()),
            view::grams(carried.available()),
        )),
        "{inventory}"
    );
    assert_eq!(snapshot(&session), before_inventory);
    assert!(
        session
            .command("status")
            .unwrap()
            .0
            .contains("Local production: fire dry clay greenware in a fueled kiln")
    );
    assert_eq!(snapshot(&session), before_inventory);
    let finish = |session: &mut Session| {
        let due = session
            .state
            .production()
            .jobs()
            .next()
            .unwrap()
            .completes_at();
        let mut transcript = String::new();
        for _ in 0..200 {
            let (report, _) = session.command("wait finish").unwrap();
            transcript.push_str(&report);
            if session.state.production().jobs().next().is_none() {
                assert_eq!(session.state.tick(), due, "{report}");
                assert!(report.contains("Thermal batch completed:"), "{report}");
                assert!(report.contains("Received 1600 g"), "{report}");
                return transcript;
            }
        }
        panic!("thermal batch did not complete");
    };
    finish(&mut session);
    let settled_inventory = session.command("inventory").unwrap().0;
    let settled = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(settled.carried().reserved_inbound(), Mass::ZERO);
    assert!(
        settled_inventory.contains(&format!(
            "Carried matter: {} g / {} g | 0 g reserved inbound | {} g available",
            view::grams(settled.carried().stored()),
            view::grams(settled.carried().capacity()),
            view::grams(settled.carried().available()),
        )),
        "{settled_inventory}"
    );
    let hot = project_player_inventory(&session.registries, &session.state).unwrap();
    let hot = &hot.carried().stacks()[stack_index(&session, fired) - 1];
    assert_eq!(hot.mass(), Mass::from_milligrams(1_600_000));
    assert_eq!(hot.temperature(), Temperature::from_millikelvin(1_100_000));
    session.command("wait boundary").unwrap();
    let cooling = format!("heat 104 {} 1 2", stack_index(&session, fired));
    let before_cooling = snapshot(&session);
    let (catalog, _) = session.command("thermal").unwrap();
    assert!(
        catalog.contains(&format!(
            "Stack {}: fired ceramic provisions crock body | 1600 g | 826.85 C",
            stack_index(&session, fired)
        )),
        "{catalog}"
    );
    assert!(catalog.contains("20 C target"), "{catalog}");
    assert!(catalog.contains(&format!("{cooling} | ready")), "{catalog}");
    assert_eq!(snapshot(&session), before_cooling);
    session.command(&cooling).unwrap();
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish(&mut session), finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let cooled = project_player_inventory(&session.registries, &session.state).unwrap();
    let cooled = &cooled.carried().stacks()[stack_index(&session, fired) - 1];
    assert_eq!(cooled.mass(), Mass::from_milligrams(1_600_000));
    assert_eq!(cooled.temperature(), Temperature::from_millikelvin(293_150));
    session.command("place-store 10").unwrap();
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}
