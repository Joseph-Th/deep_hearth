//! Generated-world progression through real powered fabrication and site recovery.

use super::*;
use deep_hearth::content::{
    FORM_BOARD, FORM_CHIP, FORM_HANDLE, FORM_ROUGH_BOX_BODY, MATERIAL_WOOD,
};
use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|error| {
            panic!(
                "{command}: {error}\n{}",
                super::view::status(&session.registries, &session.state)
            )
        })
        .0
}

fn finish(session: &mut Session) -> String {
    let mut output = String::new();
    for _ in 0..200 {
        if session.state.player_work().active().is_none()
            && session.state.production().jobs().next().is_none()
        {
            return output;
        }
        output.push_str(&run(session, "wait finish"));
    }
    panic!("work did not finish: {output}");
}

/// A scripted workshop route explicitly continues after a fire-loss receipt.
/// Count the in-flight batch only once its real completion is observed.
fn dress_after_fire_loss(session: &mut Session, command: &str, count: usize) {
    let receipt = run(session, &format!("{command} repeat {count}"));
    let completed = receipt
        .lines()
        .find_map(|line| {
            line.strip_prefix("Dressing repeat: ")?
                .strip_suffix(" batches completed.")?
                .parse::<usize>()
                .ok()
        })
        .expect("repeat completion count");
    if completed == count {
        return;
    }
    assert!(
        receipt.contains("Work wait interrupted: a nearby fire stopped providing warmth"),
        "{receipt}"
    );
    let mut remaining = count - completed;
    if session.state.player_work().active().is_some() {
        assert!(finish(session).contains("Ore processing completed:"));
        remaining -= 1;
    }
    if remaining > 0 {
        let receipt = run(session, &format!("{command} repeat {remaining}"));
        assert!(
            receipt.contains(&format!("Dressing repeat: {remaining} batches completed.")),
            "{receipt}"
        );
    }
}

fn carried_index(session: &Session, key: CommodityKey) -> usize {
    project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == key)
        .expect("expected carried stack")
        + 1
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

fn build_workshop() -> Session {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 5000",
        "gather 1 1000",
        "craft 7 3",
        "craft 9 3",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 5000",
        "gather 1 5000",
        "craft 14 10",
        "craft 73 4",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "wait boundary",
        "prospect copper 2 with 1",
        "mine copper 200 with 2",
        "mine copper 200 with 2",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    use deep_hearth::content::{FORM_CRUSHED, FORM_ORE, MATERIAL_COPPER};
    for _ in 0..4 {
        let ore = carried_index(&session, CommodityKey::new(MATERIAL_COPPER, FORM_ORE));
        run(&mut session, &format!("dress 15 {ore} 100"));
        finish(&mut session);
        let crushed = carried_index(&session, CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED));
        run(&mut session, &format!("dress 13 {crushed} 100"));
        finish(&mut session);
    }
    run(&mut session, "craft 10");
    finish(&mut session);
    check_workshop_guidance(&mut session);
    for command in ["craft 27", "place-store 5"] {
        run(&mut session, command);
        finish(&mut session);
    }
    session
}

fn check_workshop_guidance(session: &mut Session) {
    let before = snapshot(session);
    let workshop = run(session, "workshop find power-turn handles");
    assert!(
        workshop.contains("flywheel-driven timber lathe (assemble 38)"),
        "{workshop}"
    );
    assert!(
        workshop.contains("stone flywheel accumulator (build-power 5)"),
        "{workshop}"
    );
    assert!(
        workshop.contains("Needs compatible local station:"),
        "{workshop}"
    );
    assert!(
        workshop.contains("Needs compatible local energy store:"),
        "{workshop}"
    );
    let power = run(session, "power");
    assert!(power.contains("stone hand crank (assemble 7)"), "{power}");
    assert!(
        power.contains("copper-wound treadle dynamo (assemble 41)"),
        "{power}"
    );
    assert_eq!(snapshot(session), before);

    run(session, "assemble 7");
    let power = run(session, "power");
    let direct = power
        .split("1. direct manual mechanical power output")
        .nth(1)
        .unwrap()
        .split("2. foot treadle mechanical power output")
        .next()
        .unwrap();
    assert!(direct.contains("at 1 (stone hand crank)"), "{direct}");
    assert!(!direct.contains("No usable local generator"), "{direct}");
    assert!(direct.contains("No local destination store"), "{direct}");

    run(session, "assemble 38");
    let workshop = run(session, "workshop find power-turn handles");
    assert!(
        !workshop.contains("Needs compatible local station:"),
        "{workshop}"
    );
    assert!(
        workshop.contains("Needs compatible local energy store:"),
        "{workshop}"
    );
    run(session, "build-power 5");
    let workshop = run(session, "workshop find power-turn handles");
    assert!(!workshop.contains("Needs compatible local"), "{workshop}");
    assert!(
        workshop.contains("power store has 0 J; batch needs 100 J"),
        "{workshop}"
    );
}

#[test]
fn empty_workshop_discloses_exact_feed_shortfall_and_search_results() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    let workshop = run(&mut session, "workshop find power-turn handles");
    assert!(
        workshop.contains(
            "Needs one selected stack of 500 g timber board; largest carried or local stack: 0 g"
        ),
        "{workshop}"
    );
    assert!(
        run(&mut session, "workshop find nonexistent")
            .contains("No powered recipes match 'nonexistent'")
    );
    assert!(run(&mut session, "recipes find wire").contains("59. draw copper conductor winding"));
    assert_eq!(snapshot(&session), before);
}

#[test]
fn natural_wilderness_builds_first_electrical_buffer_after_tool_wear() {
    let mut session = Session::new_natural_in_habitat(
        13_997_539_925_028_657_662,
        Some(deep_hearth::world::HabitatKind::MixedWoodland),
    )
    .unwrap();
    // Natural stone, timber, and weathered copper; the cobbing hammer
    // wears under real work, and the last ore is processed without it.
    for command in [
        "trek w 2 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 4 rugged steady",
        "trek n 5 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 7 3",
        "wait finish",
        "craft 8 3",
        "wait finish",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
        "assemble 33",
        "take 1",
        "trek e 14 rugged steady",
        "trek n 6 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 6 rugged steady",
        "trek n 4 rugged steady",
        "drink 1",
        "wait finish",
        "trek n 7 rugged steady",
        "begin prospect copper 2 with 1",
        "wait finish",
        "mine copper 200 with 2 repeat 10",
        "trek w 8 rugged steady",
        "begin gather 1 3000",
        "wait finish",
        "build-fire",
        "feed-fire 1 5",
    ] {
        run(&mut session, command);
    }
    let initial = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains("dress 15 7 100 with 3 | 2m 17s | ready"),
        "{catalog}"
    );
    assert!(!catalog.contains("slower than by hand"), "{catalog}");
    assert_eq!(snapshot(&session), initial);
    dress_after_fire_loss(&mut session, "dress 15 7 100 with 3", 17);
    let before = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains("dress 15 7 100 | 6m 44s | ready"),
        "{catalog}"
    );
    assert!(
        catalog.contains("slower than by hand; omit tool or inspect 'gear' for service"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    let worn = run(&mut session, "dress 15 7 100 with 3 repeat 3");
    assert!(
        worn.contains("Dressing repeat: 2 batches completed"),
        "{worn}"
    );
    assert!(
        worn.contains("Equipment has 1.9000% condition remaining"),
        "{worn}"
    );
    assert!(
        worn.contains("Omit the tool option to work by hand"),
        "{worn}"
    );
    let before = snapshot(&session);
    let error = session.command("dress 15 7 100 with 3").unwrap_err();
    assert!(
        error.contains("Inspect 'gear' for service requirements"),
        "{error}"
    );
    let catalog = run(&mut session, "ore");
    assert!(catalog.contains(&error), "{catalog}");
    assert_eq!(snapshot(&session), before);
    run(&mut session, "dress 15 7 100 repeat 1");
    run(&mut session, "feed-fire 1 5");
    dress_after_fire_loss(&mut session, "dress 13 7 200", 10);
    for command in [
        "craft 10 6",
        "wait finish",
        "trek e 8 rugged steady",
        "trek s 7 rugged steady",
        "drink 1",
        "wait finish",
        "trek s 25 rugged steady",
        "trek s 10 rugged steady",
        "trek w 6 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 35",
        "wait finish",
        "craft 8",
        "wait finish",
        "craft 14 4",
        "wait finish",
        "trek e 6 rugged steady",
        "trek n 10 rugged steady",
        "assemble 41",
        "build-power 10",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    let before = snapshot(&session);
    let power = run(&mut session, "power");
    assert!(
        power.contains("generate 4 1 fill at 1 | generates 15000 J"),
        "{power}"
    );
    assert_eq!(snapshot(&session), before);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "generate 4 1 fill at 1");
    let mut restored = replay(&session);
    let completed = finish(&mut session);
    assert!(
        completed.contains("Manual power produced: 15000 J"),
        "{completed}"
    );
    assert_eq!(completed, finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(
        run(&mut session, "power").contains("copper-plate electrical buffer | 15000 J / 15000 J")
    );
    assert!(run(&mut session, "status").contains("vitality 100%"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();

    build_natural_electrical_foundry(&mut session);
    if let Some(path) = std::env::var_os("DEEP_HEARTH_HEATING_EXPORT") {
        let bytes =
            crate::save_loading::encode_save(&session.registries, &session.state, true).unwrap();
        super::super::publish_new_save(std::path::Path::new(&path), &bytes).unwrap();
    }
    verify_natural_electrical_foundry_recovery(&mut session);
    build_natural_cast_screen(&mut session);
    verify_natural_screening(&mut session);
}

/// Continue the natural campaign using real deposited clay, stone, timber,
/// serviced hand tools, and additional ore. Keep the first buffer charged.
fn build_natural_electrical_foundry(session: &mut Session) {
    for command in [
        "ground",
        "stash 1 8",
        "stash 1 8",
        "stash 1 wood chips 3000",
        "begin gather 1 3000",
        "wait finish",
        "craft 29",
        "wait finish",
        "trek w 14 rugged steady",
        "trek s 5 rugged steady",
        "begin gather 1 4000",
        "wait finish",
        "craft 101",
        "wait finish",
        "craft 105",
        "wait finish",
        "craft 61 2",
        "wait finish",
        "trek w 2 rugged steady",
        "trek s 7 rugged steady",
        "trek w 8 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 8 rugged steady",
        "trek n 7 rugged steady",
        "trek e 2 rugged steady",
        "trek n 5 rugged steady",
        "trek e 14 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "service carried 3",
        "wait finish",
        "trek n 25 rugged steady",
        "drink 1",
        "wait finish",
        "trek e 19 rugged steady",
        "trek s 3 rugged steady",
        "begin gather 1 2500",
        "wait finish",
        "trek n 3 rugged steady",
        "trek w 19 rugged steady",
        "trek n 7 rugged steady",
        "wait boundary",
        "mine copper 200 with 2 repeat 5",
        "trek s 32 rugged steady",
        "wait boundary",
        "dress 15 14 100 with 3 repeat 10",
        // A local fire fueled from the staged chips keeps this prolonged
        // sorting session warm and dries the player through the downpour.
        "build-fire",
        "feed-fire 1 1:3 400",
        "feed-fire 1 1:3 400",
        "dress 13 14 200 repeat 5",
        "craft 10 2",
        "wait finish",
        "craft 14 2",
        "wait finish",
        "assemble 42",
        "assemble 61",
        "build-heat 16",
    ] {
        run(session, command);
        // A real local water change can interrupt a work watch while leaving
        // its admitted operation active. Complete that work before trekking.
        if command == "wait finish" && session.state.player_work().active().is_some() {
            finish(session);
        }
    }
    assert_eq!(session.state.survival().player().unwrap().wetness_ppm(), 0);
    let fire = session
        .state
        .available_local_energy_stores()
        .find(|record| record.definition() == deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE)
        .unwrap()
        .id();
    let recovery = run(session, "recover-energy");
    assert!(recovery.contains(&format!("{}. stone-ring campfire", fire.value())));
    run(session, &format!("wait empty {}", fire.value()));
    run(session, &format!("recover-energy {}", fire.value()));
    for command in [
        "build-heat 17",
        "feed-heat 2 2",
        "heat 102 auto 3 2",
        "wait finish",
        "heat 104 auto 3 3",
        "wait finish",
        "place-store 13",
        "heat 106 auto 3 2",
        "wait finish",
        "heat 107 auto 3 3",
        "wait finish",
        "assemble 62",
    ] {
        run(session, command);
    }
}

fn verify_natural_electrical_foundry_recovery(session: &mut Session) {
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    for (command, receipt) in [
        ("heat 2 auto 2 1 20 to 2", "Received 20 g molten copper"),
        (
            "heat 2 auto 2 1 4.395 to 2",
            "Received 4.395 g molten copper",
        ),
        ("heat 3 auto 4 3 20", "Received 20 g copper ingot"),
        ("heat 3 auto 4 3 4.395", "Received 4.395 g copper ingot"),
    ] {
        run(session, command);
        let done = finish(session);
        assert!(done.contains(receipt), "{done}");
    }
    let residual = snapshot(session);
    let thermal = run(session, "thermal find melt pure copper");
    let target = "For power store 1, target 6520.7886135 J (total charge, not additional energy)";
    assert!(thermal.contains(target), "{thermal}");
    let blocked = session.command("heat 2 7 2 1 to 2").unwrap_err();
    assert!(blocked.contains(target), "{blocked}");
    let recovery = run(session, "recover-energy");
    assert!(recovery.contains("0.0341135 J"), "{recovery}");
    assert!(recovery.contains("No passive discharge"), "{recovery}");
    assert!(recovery.contains("Passive emptying in about"), "{recovery}");
    let blocked = session.command("recover-energy 2").unwrap_err();
    assert!(blocked.contains("No passive discharge"), "{blocked}");
    let upgrade = session.command("upgrade-power 1 15").unwrap_err();
    assert!(upgrade.contains("No passive discharge"), "{upgrade}");
    assert_eq!(snapshot(session), residual);

    run(session, "generate 4 1 target 6520.7886135 at 1");
    let mut restored = replay(session);
    let done = finish(session);
    assert!(
        done.contains("Manual power produced: 6520.7545 J"),
        "{done}"
    );
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(session), snapshot(&restored));
    run(session, "heat 2 7 2 1 to 2");
    assert!(finish(session).contains("Received 10.605 g molten copper"));
    run(session, "heat 3 auto 4 3");
    assert!(finish(session).contains("Received 10.605 g copper ingot"));
    let inventory = run(session, "inventory");
    assert!(
        inventory.contains("copper ingot | 35 g | 20 C"),
        "{inventory}"
    );
    assert!(
        inventory.contains("refractory molten metal vessel | 0 g / 80 g"),
        "{inventory}"
    );
    let recovery = run(session, "recover-energy");
    assert!(
        recovery
            .contains("2. copper-plate electrical buffer | 0 J stored | 1680 g embodied | ready"),
        "{recovery}"
    );
    assert!(run(session, "recover-energy 2").contains("Recovered 1680 g"));
    let inventory = run(session, "inventory");
    assert!(
        inventory.contains("copper reinforcement | 80 g"),
        "{inventory}"
    );
    assert!(inventory.contains("timber board | 1600 g"), "{inventory}");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert!(run(session, "status").contains("vitality 100%"));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

/// Reinvest the naturally cast copper into a powered drill and screen, using
/// recovered electrical-buffer parts and additional gathered wood and stone.
fn build_natural_cast_screen(session: &mut Session) {
    for command in [
        "trek n 25 rugged steady",
        "drink 1",
        "wait finish",
        "trek e 12 rugged steady",
        "trek n 3 rugged steady",
        "begin gather 1 2000",
        "wait finish",
        "trek e 7 rugged steady",
        "trek s 6 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek n 3 rugged steady",
        "trek w 19 rugged steady",
        "trek s 25 rugged steady",
        "wait boundary",
        "craft 14 2",
        "wait finish",
        "craft 73 3",
        "wait finish",
        "craft 9 2",
        "wait finish",
        "craft 46",
        "wait finish",
        "assemble 36",
        "build-power 5",
    ] {
        run(session, command);
    }
    let before = snapshot(session);
    let catalog = run(session, "workshop find cast copper screen plate");
    assert!(
        catalog.contains("machine 72 11 5 1 | 50 J | 15s | power store has 0 J; batch needs 50 J"),
        "{catalog}"
    );
    let recipe = run(session, "recipes find timber riddle panel");
    assert!(
        recipe.contains("blocked: no suitable local or carried equipment"),
        "{recipe}"
    );
    assert!(
        recipe.contains("hafted stone woodworking adze (assemble 23)"),
        "{recipe}"
    );
    assert_eq!(snapshot(session), before);

    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    run(session, "generate 2 1 target 50 at 1");
    assert!(finish(session).contains("Manual power produced: 50 J"));
    run(session, "machine 72 11 5 1 waste 1");
    let mut restored = replay(session);
    let done = finish(session);
    assert!(
        done.contains("Received 18 g copper sizing screen plate (carried)"),
        "{done}"
    );
    assert!(
        done.contains("Received 2 g copper scrap (local storage)"),
        "{done}"
    );
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(session), snapshot(&restored));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );

    for command in [
        "trek n 25 rugged steady",
        "trek e 12 rugged steady",
        "trek n 3 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek e 17 rugged steady",
        "trek s 7 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 4",
        "trek w 1 rugged steady",
        "break w",
        "wait finish",
        "trek w 1 rugged steady",
        "begin gather 1 5000",
        "wait finish",
        "trek e 2 rugged steady",
        "trek n 7 rugged steady",
        "trek w 17 rugged steady",
        "trek s 3 rugged steady",
        "trek w 12 rugged steady",
        "trek s 25 rugged steady",
        "wait boundary",
        "craft 14 3 with 4",
        "wait finish",
        "craft 73",
        "wait finish",
        "craft 34 with 4",
        "wait finish",
        "assemble 20",
        "generate 2 1 fill at 1",
        "wait finish",
    ] {
        run(session, command);
    }
}

fn verify_natural_screening(session: &mut Session) {
    let before = snapshot(session);
    let screen = run(session, "screen");
    assert!(screen.contains("No currently feasible"), "{screen}");
    assert!(
        screen.contains("screen crushed ore: 2000 µm aperture"),
        "{screen}"
    );
    assert!(screen.contains("Stack 10: crushed stone | 790 g | grain sizes 2000-10000 µm | screen aperture 2000 um intersects unresolved particle class 2000..=10000 um"), "{screen}");
    assert!(
        screen.contains("Possible feed preparation: 'crush find grind crushed ore'"),
        "{screen}"
    );
    assert!(
        !screen.contains("Possible feed preparation: 'crush find fine"),
        "{screen}"
    );
    assert_eq!(snapshot(session), before);
    for command in [
        "craft 7 2",
        "wait finish",
        "assemble 18",
        "generate 2 1 fill at 1",
        "wait finish",
    ] {
        run(session, command);
    }
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let crush = run(session, "crush find grind crushed ore");
    assert!(
        crush.contains("3. grind crushed ore | carried stack 10: crushed stone"),
        "{crush}"
    );
    run(session, "crush 3 100");
    assert!(finish(session).contains("Received 100 g crushed stone"));
    let before = snapshot(session);
    let screen = run(session, "screen");
    assert!(
        screen.contains("grain sizes 500-2000 µm (weight 1), 2001-4000 µm (weight 1)"),
        "{screen}"
    );
    assert!(
        screen.contains(
            "timber-framed copper shaker screen), power store 1 | max 100 g in 44s | 10 J | ready"
        ),
        "{screen}"
    );
    assert_eq!(snapshot(session), before);
    let mut aligned = replay(session);
    run(&mut aligned, "wait 1");
    let mut manual = replay(&aligned);
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, "screen 1 100 coarse 1");
    let actual = run(&mut aligned, "begin screen 1 100 coarse 1");
    assert!(actual.contains("Begin: advanced"), "{actual}");
    assert!(actual.ends_with(&expected), "{actual}");
    assert_eq!(snapshot(&aligned), snapshot(&manual));
    assert_eq!(finish(&mut aligned), finish(&mut manual));
    assert_eq!(snapshot(&aligned), snapshot(&manual));
    run(session, "screen 1 100 coarse 1");
    let mut restored = replay(session);
    let completed = finish(session);
    assert_eq!(completed, finish(&mut restored));
    assert_eq!(snapshot(session), snapshot(&restored));
    let inventory = run(session, "inventory");
    assert!(
        inventory.contains("14. crushed stone | 50 g | 20 C | grain sizes 500-2000 µm"),
        "{inventory}"
    );
    assert!(
        inventory.contains("5. crushed stone | 50 g | 20 C | grain sizes 2001-4000 µm"),
        "{inventory}"
    );
    assert!(inventory.contains("copper ingot | 15 g"), "{inventory}");
    assert!(inventory.contains("copper scrap | 2 g"), "{inventory}");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert!(run(session, "status").contains("vitality 100%"));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn provisioned_opening_builds_and_charges_first_electrical_buffer() {
    let mut session = Session::new(24318).unwrap();
    // Replayed player-visible tutorial route, not an unprovisioned natural-world start.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "begin gather 1 max repeat 2",
        "craft 7 2",
        "wait finish",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "begin gather 1 5000 repeat 2",
        "craft 8 2",
        "wait finish",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "begin prospect copper 2 with 1",
        "wait finish",
        "build-fire",
        "feed-fire 1 5",
        "mine copper 200 with 2 repeat 10",
    ] {
        run(&mut session, command);
    }
    dress_after_fire_loss(&mut session, "dress 15 7 100", 20);
    run(&mut session, "feed-fire 1 5");
    dress_after_fire_loss(&mut session, "dress 13 7 200", 10);
    for command in [
        "craft 10 6",
        "wait finish",
        "craft 8",
        "wait finish",
        "craft 35",
        "wait finish",
        "craft 14 4",
        "wait finish",
        "assemble 41",
        "build-power 10",
    ] {
        run(&mut session, command);
    }
    let before = snapshot(&session);
    let power = run(&mut session, "power");
    let generation = power
        .split("4. treadle dynamo electrical power output")
        .nth(1)
        .unwrap();
    assert!(generation.contains("at 1 (copper-wound treadle dynamo)"));
    assert!(
        generation.contains("generates 15000 J | projected completion charge 15000 J / 15000 J")
    );
    assert!(!generation.contains("No usable local generator"));
    assert!(!generation.contains("No local destination store"));
    assert_eq!(snapshot(&session), before);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "generate 4 1 fill at 1");
    let mut restored = replay(&session);
    let completed = finish(&mut session);
    assert!(
        completed.contains("Manual power produced: 15000 J"),
        "{completed}"
    );
    assert_eq!(completed, finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    let full = snapshot(&session);
    assert!(
        run(&mut session, "power").contains("copper-plate electrical buffer | 15000 J / 15000 J")
    );
    assert!(
        run(&mut session, "generate 4 1 target 12000 at 1")
            .contains("already meets the target charge")
    );
    assert!(run(&mut session, "generate 4 1 fill at 1").contains("already full"));
    assert_eq!(snapshot(&session), full);
    let electrical = super::super::power::stores(&session.registries, &session.state)[0];
    let error = session
        .command(&format!("wait empty {}", electrical.value()))
        .unwrap_err();
    assert!(error.contains("no passive discharge"), "{error}");
    assert_eq!(snapshot(&session), full);
    build_electrical_foundry(&mut session);
}

fn build_electrical_foundry(session: &mut Session) {
    // Continue the observed provisioned route. The original stone deposit is
    // exhausted; the player must find and carry a second deposit's stone home.
    for command in [
        "ground",
        "stash 1 9",
        "stash 1 8",
        "stash 1 5 2000",
        "begin gather 1 3000",
        "wait finish",
        "craft 101",
        "wait finish",
        "craft 61 2",
        "wait finish",
        "mine copper 200 with 2 repeat 5",
        "dress 15 11 100 repeat 10",
        "dress 13 11 200 repeat 5",
        "stash 1 12",
        "stash 1 11",
        "craft 10 2",
        "wait finish",
        "craft 29",
        "wait finish",
        "trek n 1 rugged steady",
        "drink 1",
        "wait finish",
        "trek n 1 rugged steady",
        "begin gather 1 1000",
        "wait finish",
        "eat berries",
        "wait finish",
        "trek e 1 rugged steady",
        "trek s 1 rugged steady",
        "begin gather 1 3000",
        "wait finish",
        "trek w 1 rugged steady",
        "trek s 1 rugged steady",
        "begin craft 14 2",
        "wait finish",
        "assemble 42",
        "trek e 20 rugged find stone",
        "trek e 20 rugged find stone",
        "trek e 20 rugged find stone",
        "trek e 4 rugged steady",
        "trek n 5 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek s 5 rugged steady",
        "trek w 20 rugged steady",
        "trek w 20 rugged steady",
        "trek w 6 rugged steady",
        "trek w 2 rugged steady",
        "assemble 61",
        "build-heat 16",
        "build-heat 17",
        "feed-heat 2 5",
        "begin heat 102 9 3 2",
    ] {
        run(session, command);
    }
    let firing = finish(session);
    assert!(
        firing.contains("Received 1600 g fired ceramic provisions crock body"),
        "{firing}"
    );
    assert!(
        !firing.contains("Nearby footsteps have changed."),
        "{firing}"
    );
    assert!(!firing.contains("Nearby tracks have changed."), "{firing}");
    run(session, "heat 104 10 3 3");
    finish(session);
    run(session, "place-store 13");
    verify_sensible_heating(session);
    verify_electrical_melting(session);
    verify_electrical_casting(session);
}

fn verify_sensible_heating(session: &Session) {
    use deep_hearth::core::quantity::Temperature;

    let mut branch = replay(session);
    let before = snapshot(&branch);
    let catalog = run(&mut branch, "thermal find sensible heating");
    assert!(
        catalog.contains("heat 17 STACK|C:STACK STATION STORE at K"),
        "{catalog}"
    );
    assert_eq!(snapshot(&branch), before);
    for invalid in [
        "heat 17 7 2 1",
        "heat 17 auto 2 1 at 303.151 20",
        "heat 2 7 2 1 at 303.151 20 to 2",
        "heat 17 7 2 1 at 0 20",
        "heat 17 7 2 1 at 303.1511 20",
        "heat 17 7 2 1 at 293.15 20",
        "heat 17 7 2 1 at 2000 20",
        "heat 17 7 2 1 at 303.151 20 to 2",
    ] {
        assert!(branch.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&branch), before, "{invalid}");
    }
    let commodity = project_player_inventory(&branch.registries, &branch.state)
        .unwrap()
        .carried()
        .stacks()[6]
        .commodity();
    let electrical = super::super::power::stores(&branch.registries, &branch.state)[0];
    let charge = branch
        .state
        .energy()
        .get_store(electrical)
        .unwrap()
        .stored();
    let matter = calculate_matter_accounting(&branch.state).unwrap().total();
    let receipt = run(&mut branch, "heat 17 7 2 1 at 303.151 20");
    assert!(receipt.contains("Selected target:"), "{receipt}");
    let mut restored = replay(&branch);
    let done = finish(&mut branch);
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(&branch), snapshot(&restored));
    assert!(
        branch
            .state
            .energy()
            .get_store(electrical)
            .unwrap()
            .stored()
            < charge
    );
    assert_eq!(
        calculate_matter_accounting(&branch.state).unwrap().total(),
        matter
    );
    let inventory = project_player_inventory(&branch.registries, &branch.state).unwrap();
    assert!(
        inventory.carried().stacks().iter().any(|stack| {
            stack.commodity() == commodity
                && stack.temperature() == Temperature::from_millikelvin(303_151)
                && stack.mass() == Mass::from_milligrams(20_000)
        }),
        "{done}"
    );
}

fn verify_electrical_melting(session: &mut Session) {
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let initial = snapshot(session);
    let catalog = run(session, "thermal");
    assert!(
        catalog.contains("heat 2 7 2 1 20 to 2 | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(session), initial);
    run(session, "heat 2 7 2 1 20 to 2");
    let mut restored = replay(session);
    let done = finish(session);
    assert!(done.contains("Received 20 g molten copper"), "{done}");
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(session), snapshot(&restored));

    let before = snapshot(session);
    let catalog = run(session, "thermal");
    assert!(
        catalog.contains("2702.426 J available; batch requires 9223.1805 J"),
        "{catalog}"
    );
    assert!(
        catalog.contains("heat 2 7 2 1 4.395 to 2 | ready | work 29s"),
        "{catalog}"
    );
    assert_eq!(snapshot(session), before);
    assert!(session.command("heat 2 7 2 1 to 2").is_err());
    assert!(session.command("heat 2 7 2 1 4.396 to 2").is_err());
    assert_eq!(snapshot(session), before);
    run(session, "heat 2 7 2 1 4.395 to 2");
    assert!(finish(session).contains("Received 4.395 g molten copper"));
    let catalog = run(session, "thermal");
    assert!(catalog.contains("0.0341135 J available"), "{catalog}");
    assert!(
        !catalog
            .lines()
            .any(|line| line.contains("heat 2 7 2 1") && line.contains("| ready")),
        "{catalog}"
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

fn verify_electrical_casting(session: &mut Session) {
    for command in [
        "begin gather 1 1000",
        "wait finish",
        "craft 105",
        "wait finish",
    ] {
        run(session, command);
    }
    verify_thermal_output_headroom(session);
    for command in ["heat 106 10 3 2", "heat 107 10 3 3", "assemble 62"] {
        run(session, command);
        finish(session);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(session);
    let catalog = run(session, "thermal");
    assert!(catalog.contains("heat 3 2:1 4 3 20 | ready"), "{catalog}");
    assert_eq!(snapshot(session), before);
    run(session, "heat 3 2:1 4 3 20");
    let mut restored = replay(session);
    let done = finish(session);
    assert!(done.contains("Received 20 g copper ingot"), "{done}");
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(session), snapshot(&restored));
    run(session, "heat 3 2:1 4 3");
    assert!(finish(session).contains("Received 4.395 g copper ingot"));
    let inventory = run(session, "inventory");
    assert!(
        inventory.contains("copper ingot | 24.395 g | 20 C"),
        "{inventory}"
    );
    assert!(
        inventory.contains("refractory molten metal vessel | 0 g / 80 g"),
        "{inventory}"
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

fn verify_thermal_output_headroom(session: &Session) {
    // Branch the actual campaign at the greenware stage, and fill its ground
    // stockpile with another gathered clay batch. No privileged storage edits.
    use deep_hearth::content::{FORM_LUMP, MATERIAL_CLAY};
    let mut branch = replay(session);
    run(&mut branch, "begin gather 1 5000");
    finish(&mut branch);
    let clay = carried_index(&branch, CommodityKey::new(MATERIAL_CLAY, FORM_LUMP));
    run(&mut branch, &format!("stash 1 {clay}"));
    let before = snapshot(&branch);
    let catalog = run(&mut branch, "thermal");
    assert!(
        catalog.contains("9805 g committed / 10000 g capacity; batch needs 800 g inbound"),
        "{catalog}"
    );
    assert!(
        catalog.contains("heat 106 10 3 2 195 to 1 | ready"),
        "{catalog}"
    );
    assert_eq!(snapshot(&branch), before);
    assert!(branch.command("heat 106 10 3 2 to 1").is_err());
    assert_eq!(snapshot(&branch), before);
    let conserved = calculate_matter_accounting(&branch.state).unwrap().total();
    run(&mut branch, "heat 106 10 3 2 195 to 1");
    assert!(finish(&mut branch).contains("Received 195 g fired ceramic ingot mold body"));
    assert_eq!(
        calculate_matter_accounting(&branch.state).unwrap().total(),
        conserved
    );
}

#[test]
fn begin_power_and_fabrication_match_explicit_boundary_admission() {
    let mut aligned = build_workshop();
    let conserved = calculate_matter_accounting(&aligned.state).unwrap().total();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let source = carried_index(&aligned, boards);
    run(&mut aligned, &format!("stash 1 {source} 1000"));
    for command in ["generate 1 1 fill at 1", "machine 74 1:1 2 1 2 waste 1"] {
        run(&mut aligned, "wait 1");
        assert_ne!(
            aligned.state.control_tick().value()
                % deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK,
            0
        );
        let before = snapshot(&aligned);
        assert!(aligned.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&aligned), before);
        let mut manual = replay(&aligned);
        run(&mut manual, "wait boundary");
        let expected = run(&mut manual, command);
        let actual = run(&mut aligned, &format!("begin {command}"));
        assert!(actual.contains("Begin: advanced"), "{actual}");
        assert!(actual.ends_with(&expected), "{actual}");
        assert_eq!(snapshot(&aligned), snapshot(&manual));
        assert_eq!(finish(&mut aligned), finish(&mut manual));
        assert_eq!(snapshot(&aligned), snapshot(&manual));
    }
    assert_eq!(
        calculate_matter_accounting(&aligned.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&aligned.registries, &aligned.state)
        .unwrap();
}

#[test]
fn passive_energy_watch_matches_ordinary_wait_and_preserves_recovery() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    let mut session = build_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let store = super::super::power::stores(&session.registries, &session.state)[0];
    let watch = format!("wait empty {}", store.value());
    let before = snapshot(&session);
    assert!(run(&mut session, &watch).contains("already empty"));
    assert!(session.command("wait empty 0").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "generate 1 1 50 at 1");
    finish(&mut session);
    run(&mut session, "wait 1");
    let record = session.state.energy().get_store(store).unwrap();
    let horizon = deep_hearth::energy::passive_dissipation_ticks_until_empty(
        &session.registries,
        record.definition(),
        record.stored(),
    )
    .unwrap()
    .unwrap()
    .value();
    assert!(horizon > 0);
    let scale = CONTROL_TICKS_PER_SIMULATION_TICK;
    let limit = horizon * scale - session.state.control_tick().value() % scale;
    let mut manual = replay(&session);
    let before = snapshot(&session);
    assert!(run(&mut session, "recover-energy").contains(&watch));
    assert_eq!(snapshot(&session), before);
    run(&mut manual, &format!("wait {limit}"));
    let receipt = run(&mut session, &watch);
    assert!(receipt.contains("now empty"), "{receipt}");
    assert_eq!(snapshot(&session), snapshot(&manual));
    run(&mut session, &format!("recover-energy {}", store.value()));
    assert!(session.state.energy().get_store(store).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

fn natural_waiting_workshop() -> Session {
    let mut session = Session::new_natural(8_432_385_042_378_963_818).unwrap();
    for command in [
        "trek via e 4 n 1 rugged",
        "gather 1 max",
        "wait finish",
        "trek via w 4 n 9 rugged",
        "gather 1 max",
        "wait finish",
        "begin craft 8",
        "wait finish",
        "begin craft 7",
        "wait finish",
        "assemble 6",
        "take 1",
        "trek n 20 rugged find copper ore",
        "trek e 24 rugged find copper ore",
        "trek s 32 rugged find copper ore",
        "trek via n 11 e 8 rugged",
        "begin prospect copper 4",
        "wait finish",
        "mine copper 200 with 1 repeat 2",
        "dress 15 5 100 repeat 4",
        "build-fire",
        "feed-fire 1 1",
        "dress 13 5 200 repeat 2",
        "craft 10",
        "wait finish",
        "trek via s 2 e 2 rugged",
        "gather 1 max",
        "wait finish",
        "trek via n 9 w 8 rugged",
        "trek via n 1 w 2 s 1 rugged",
        "gather 1 max",
        "wait finish",
        "trek via w 12 s 1 rugged",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 1",
        "craft 14 8",
        "wait finish",
        "craft 73 3",
        "wait finish",
        "craft 9 3",
        "wait finish",
        "craft 7",
        "wait finish",
        "assemble 7",
        "assemble 38",
        "build-power 5",
        "ground",
        "stash 1 8 1500",
        "generate 1 1 150 at 1",
        "wait finish",
        "machine 74 1:1 2 1 to 1 queue 3",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    session
}

#[test]
fn natural_workshop_restarts_waiting_order_after_actual_manual_charge() {
    let mut session = natural_waiting_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let settings = deep_hearth::production::local_charge_resume_settings(&session.state);
    assert_eq!(settings.len(), 1);
    let setting = settings[0];
    assert!(!setting.enabled);
    assert_eq!(setting.id.value(), 14);
    assert_eq!(setting.store.value(), 3);
    assert!(
        run(&mut session, "machine-order")
            .contains("1/3 complete; blocked: power store has 42.8 J; batch needs 100 J")
    );
    let before = snapshot(&session);
    assert!(session.command("order-charge 99999 on").is_err());
    assert_eq!(snapshot(&session), before);

    // Off remains the default. A successful generation receipt alone does
    // not start an order unless its owner opted in.
    let mut manual = replay(&session);
    run(&mut manual, "generate 1 1 100 at 1");
    run(&mut manual, "wait finish");
    assert!(run(&mut manual, "machine-order").contains("ready; machine-order resume"));

    run(&mut session, "order-charge 14 on");
    assert!(run(&mut session, "order-charge").contains("resume after energy ingress: on"));
    let mut disabled = replay(&session);
    run(&mut disabled, "order-charge 14 off");
    run(&mut disabled, "generate 1 1 100 at 1");
    run(&mut disabled, "wait finish");
    assert_eq!(snapshot(&manual), snapshot(&disabled));

    // A real but insufficient charge must not reserve a new batch or spin.
    let mut insufficient = replay(&session);
    run(&mut insufficient, "generate 1 1 10 at 1");
    run(&mut insufficient, "wait finish");
    assert!(run(&mut insufficient, "machine-order").contains("1/3 complete; blocked:"));
    assert!(insufficient.state.production().jobs().next().is_none());

    // A second locally constructed store must not trigger the original order.
    let mut unrelated = replay(&session);
    for command in [
        "withdraw 1 wood handle 200",
        "craft 9",
        "wait finish",
        "build-power 5",
        "generate 1 2 150 at 1",
        "wait finish",
    ] {
        run(&mut unrelated, command);
    }
    assert!(unrelated.state.production().jobs().next().is_none());
    assert_eq!(
        unrelated
            .state
            .production()
            .powered_craft_order(None)
            .unwrap()
            .completed(),
        1
    );

    for completed in [1, 2] {
        run(&mut session, "generate 1 1 100 at 1");
        let mut restored = replay(&session);
        assert_eq!(
            run(&mut session, "wait finish"),
            run(&mut restored, "wait finish")
        );
        assert_eq!(snapshot(&session), snapshot(&restored));
        let order = session
            .state
            .production()
            .powered_craft_order(None)
            .unwrap();
        assert_eq!(order.completed(), completed);
        assert!(order.active_job().is_some());
        assert!(run(&mut session, "wait finish").contains("Received 400 g wood handle"));
        assert_eq!(
            session
                .state
                .production()
                .powered_craft_order(None)
                .unwrap()
                .completed(),
            completed + 1
        );
    }
    assert!(run(&mut session, "machine-order").contains("3/3 complete"));
    assert!(deep_hearth::production::local_charge_resume_settings(&session.state).is_empty());
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("wood handle | 1200 g"));
    assert!(inventory.contains("wood chips | 300 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_workshop_restarts_after_shaft_delivery_only_when_authorized() {
    let mut session = natural_waiting_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    for command in [
        "order-charge 14 on",
        "withdraw 1 wood handle 400",
        "craft 8",
        "wait finish",
        "craft 9 2",
        "wait finish",
        "trek e 2 steady",
        "wait boundary",
        "assemble 7",
        "build-power 5",
        "build-at 9 -298 -8 -149",
        "wait finish",
        "power shaft 1 disengage",
        "generate 1 1 fill at 1",
        "wait finish",
        "trek w 2 steady",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    let receiver = deep_hearth::energy::EnergyStoreId::new(3);
    let sender = deep_hearth::energy::EnergyStoreId::new(4);
    let stored = |session: &Session, id| session.state.energy().get_store(id).unwrap().stored();
    assert_eq!(stored(&session, receiver), Energy::ZERO);
    assert!(stored(&session, sender) > Energy::from_nanojoules(400_000_000_000));
    assert!(session.state.production().jobs().next().is_none());
    let mut isolated = replay(&session);
    run(&mut isolated, "wait 72");
    assert_eq!(stored(&isolated, receiver), Energy::ZERO);
    assert!(isolated.state.production().jobs().next().is_none());
    let mut disabled = replay(&session);
    run(&mut disabled, "order-charge 14 off");
    run(&mut disabled, "power shaft 1 engage");
    run(&mut disabled, "wait 72");
    assert_eq!(
        stored(&disabled, receiver),
        Energy::from_nanojoules(144_000_000_000)
    );
    assert!(disabled.state.production().jobs().next().is_none());
    run(&mut session, "power shaft 1 engage");
    let mut restored = replay(&session);
    assert_eq!(run(&mut session, "wait 72"), run(&mut restored, "wait 72"));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let order = session
        .state
        .production()
        .powered_craft_order(None)
        .unwrap();
    assert_eq!(order.completed(), 1);
    assert!(order.active_job().is_some());
    assert_eq!(
        stored(&session, receiver),
        Energy::from_nanojoules(44_000_000_000)
    );
    assert_eq!(stored(&session, sender), stored(&disabled, sender));
    for branch in [&mut session, &mut restored] {
        run(branch, "wait finish");
        assert_eq!(
            branch
                .state
                .production()
                .powered_craft_order(None)
                .unwrap()
                .completed(),
            2
        );
        // The next physical line delivery restarts the remaining batch if the
        // receiver has enough charge after the real transfer and losses.
        run(branch, "wait 72");
        assert!(
            branch
                .state
                .production()
                .powered_craft_order(None)
                .unwrap()
                .active_job()
                .is_some()
        );
        run(branch, "wait finish");
        assert!(run(branch, "machine-order").contains("3/3 complete"));
        assert!(deep_hearth::production::local_charge_resume_settings(&branch.state).is_empty());
        let inventory = run(branch, "inventory");
        assert!(inventory.contains("wood handle | 800 g"));
        assert!(inventory.contains("wood chips | 300 g"));
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&restored));
}

fn natural_wind_workshop() -> Session {
    let mut session = natural_waiting_workshop();
    // Reinvest the first workshop's tools in a real willow harvest and rotor.
    for command in [
        "feed-fire 1 3 fill",
        "craft 8",
        "wait finish",
        "craft 7",
        "wait finish",
        "assemble 23",
        "take 3",
        "equip 2",
        "trek via s 14 e 5 rugged",
        "break at -293 -9 -135",
        "wait finish",
        "trek e 1 rugged",
        "gather 1 4000",
        "wait finish",
        "trek via w 6 n 14 rugged",
        "begin craft 14 3",
        "wait finish",
        "craft 8 2",
        "wait finish",
        "craft 9",
        "wait finish",
        "assemble 76",
        "order-charge 14 on",
    ] {
        run(&mut session, command);
    }
    session
}

#[test]
fn natural_workshop_completes_waiting_order_from_wind_after_calm() {
    let mut session = natural_wind_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(run(&mut session, "power").contains("calm or blocked wind"));
    assert!(run(&mut session, "machine-order").contains("1/3 complete"));
    let mut watched = replay(&session);
    let before = snapshot(&watched);
    for command in ["wait order 99999", "wait order 14 0", "wait order 14 61"] {
        assert!(watched.command(command).is_err(), "{command}");
    }
    assert_eq!(snapshot(&watched), before);
    let receipt = run(&mut watched, "wait order 14 60");
    assert!(
        receipt.contains("Order watch #14: 3/3 batches completed; complete."),
        "{receipt}"
    );
    assert!(receipt.contains("Powered craft completed:"), "{receipt}");
    let deadline = watched.state.control_tick().value();
    let mut stepped = replay(&session);
    while stepped.state.control_tick().value() < deadline {
        let remaining = deadline - stepped.state.control_tick().value();
        run(&mut stepped, &format!("wait {}", remaining.min(7200)));
    }
    assert_eq!(snapshot(&watched), snapshot(&stepped));
    assert_eq!(
        calculate_matter_accounting(&watched.state).unwrap().total(),
        conserved
    );
    let finished = snapshot(&watched);
    assert!(watched.command("wait order 14").is_err());
    assert_eq!(snapshot(&watched), finished);
    let mut disabled = replay(&session);
    run(&mut disabled, "order-charge 14 off");
    let disabled_before = snapshot(&disabled);
    assert!(disabled.command("wait order 14").is_err());
    assert_eq!(snapshot(&disabled), disabled_before);
    let mut isolated = replay(&session);
    run(&mut isolated, "power clutch 5 disengage");
    let mut restored = replay(&session);
    for command in [
        "wait 2160",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "wait 7200",
    ] {
        assert_eq!(run(&mut session, command), run(&mut restored, command));
        run(&mut disabled, command);
        run(&mut isolated, command);
        assert!(run(&mut session, "machine-order").contains("1/3 complete"));
    }
    for completed in [2, 3] {
        let receipt = run(&mut session, "wait 7200");
        assert_eq!(receipt, run(&mut restored, "wait 7200"));
        assert!(receipt.contains("Powered craft completed:"), "{receipt}");
        assert!(run(&mut session, "machine-order").contains(&format!("{completed}/3 complete")));
        run(&mut disabled, "wait 7200");
        run(&mut isolated, "wait 7200");
    }
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(run(&mut session, "inventory").contains("wood handle | 1200 g"));
    assert!(deep_hearth::production::local_charge_resume_settings(&session.state).is_empty());
    let store = deep_hearth::energy::EnergyStoreId::new(3);
    assert!(disabled.state.energy().get_store(store).unwrap().stored() > Energy::ZERO);
    assert_eq!(
        isolated.state.energy().get_store(store).unwrap().stored(),
        Energy::ZERO
    );
    for branch in [&mut disabled, &mut isolated] {
        assert!(run(branch, "machine-order").contains("1/3 complete"));
        assert!(branch.state.production().jobs().next().is_none());
    }
    for branch in [&session, &restored, &disabled, &isolated] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

#[test]
fn natural_workshop_finishes_while_player_gathers_remote_timber() {
    let mut session = natural_wind_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    for command in [
        "wait 2160",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "wait 7200",
    ] {
        run(&mut session, command);
    }
    assert_eq!(session.state.tick().value(), 3100);
    let mut disabled = replay(&session);
    run(&mut disabled, "order-charge 14 off");
    let mut changed = replay(&session);
    run(&mut changed, "withdraw 1 timber board 1");
    let mut displaced = replay(&session);
    run(&mut displaced, "take 2");

    for branch in [&mut session, &mut disabled, &mut changed, &mut displaced] {
        run(branch, "trek via s 14 e 6 rugged");
        assert_eq!(
            branch.state.logistics().player().unwrap().position(),
            deep_hearth::spatial::VoxelCoord::new(-293, -9, -135)
        );
        assert!(deep_hearth::production::local_charge_resume_settings(&branch.state).is_empty());
        assert!(branch.command("order-charge 14 off").is_err());
        for _ in 0..2 {
            run(branch, "gather 1 5000");
            run(branch, "wait finish");
        }
    }
    assert!(session.state.tick().value() < 3200);
    run(&mut session, "gather 1 5000");
    let mut restored = replay(&session);
    let mut concurrent = false;
    for _ in 0..100 {
        assert_eq!(run(&mut session, "wait 72"), run(&mut restored, "wait 72"));
        let order = session
            .state
            .production()
            .powered_craft_order(None)
            .unwrap();
        if order.is_finished() {
            assert!(
                session.state.player_work().active().is_some(),
                "production should finish during gathering"
            );
            break;
        }
        concurrent |=
            order.active_job().is_some() && session.state.player_work().active().is_some();
    }
    assert!(concurrent);
    assert!(
        session
            .state
            .production()
            .powered_craft_order(None)
            .unwrap()
            .is_finished()
    );
    assert_eq!(snapshot(&session), snapshot(&restored));
    for branch in [&mut disabled, &mut changed, &mut displaced] {
        for _ in 0..5 {
            run(branch, "wait 7200");
        }
        let order = branch.state.production().powered_craft_order(None).unwrap();
        assert_eq!(order.completed(), 1);
        assert!(order.active_job().is_none());
        let before = snapshot(branch);
        assert!(branch.command("machine-order resume 14").is_err());
        assert_eq!(snapshot(branch), before);
    }
    finish(&mut session);
    run(&mut session, "trek via w 6 n 14 rugged");
    assert!(run(&mut session, "machine-order").contains("3/3 complete"));
    assert!(run(&mut session, "inventory").contains("wood handle | 1200 g"));
    for branch in [&session, &restored, &disabled, &changed, &displaced] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

/// A natural quarry and copper site, built entirely through ordinary commands.
fn natural_copper_handoff_site() -> Session {
    let mut session = Session::new_natural_in_habitat(
        16_216_835_878_702_485_712,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    for command in [
        "trek via e 7 s 8 rugged",
        "gather 1 max",
        "wait finish",
        "trek via n 10 w 12 rugged",
        "gather 1 max",
        "wait finish",
        "trek via e 8 n 8 rugged",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 2 1000",
        "begin craft 7",
        "wait finish",
        "begin craft 8 2",
        "wait finish",
        "assemble 6",
        "take 1",
        "ground",
        "stash 1 stone chips",
        "equip 1",
        "craft 7",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 2",
        "trek via e 9 s 2 rugged",
        "gather 1 max",
        "wait finish",
        "trek via e 2 s 1 rugged",
        "break at -244 3 -235",
        "wait finish",
        "trek s 1 rugged",
        "gather 1 5000",
        "wait finish",
        "trek via n 4 w 11 rugged",
        "stash 1 timber log",
        "equip 1",
        "break at -255 2 -240 mass 6000 to 1",
        "break at -255 2 -240 mass 6250 to pack",
        "begin craft 127 5",
        "wait finish",
        "begin craft 64",
        "wait finish",
        "begin craft 65",
        "wait finish",
        "begin craft 7",
        "wait finish",
        "begin craft 9 2",
        "wait finish",
        "withdraw 1 timber log 3000",
        "begin craft 8 3",
        "wait finish",
        "assemble 10",
        "assemble 7",
        "withdraw 1 timber log 3000",
        "begin craft 8 3",
        "wait finish",
        "wait finish",
        "assemble 11",
        "build-power 5",
        "feed-fire 1 3 fill",
        "withdraw 1 timber log 3000",
        "begin craft 14 3 with 2",
        "wait finish",
        "break at -255 2 -240 mass 1250 to pack",
        "begin craft 127",
        "wait finish",
        "begin craft 9",
        "wait finish",
        "stash 1 wood chips",
        "stash 1 stone scrap",
        "trek via e 11 s 4 rugged",
        "gather 1 5000",
        "wait finish",
        "trek via n 4 w 11 rugged",
        "begin craft 8 2",
        "wait finish",
        "assemble 76",
        "trek s 6 rugged steady",
        "begin prospect copper 4",
        "wait finish",
        "mine copper 200 with 1 repeat 5",
        "trek n 6 rugged steady",
        "stash 1 copper ore",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    session
}

fn natural_copper_handoff_workshop() -> Session {
    let mut session = natural_copper_handoff_site();
    run(&mut session, "crush 2 500");
    run(&mut session, "handoff 15 1 11 5 2 2");
    session
}

fn handoff_status_for(session: &Session) -> deep_hearth::production::ProductionHandoffStatus {
    session
        .state
        .production()
        .production_handoff(deep_hearth::production::ProductionJobId::new(15))
        .unwrap()
        .status()
}

#[test]
fn natural_wind_ore_handoff_completes_while_player_gathers_timber() {
    use deep_hearth::content::{FORM_CRUSHED, FORM_NATIVE_METAL, MATERIAL_COPPER};
    use deep_hearth::inventory::StockpileId;
    use deep_hearth::production::ProductionHandoffStatus as Status;
    let mut session = natural_copper_handoff_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    assert_eq!(handoff_status_for(&session), Status::Armed);
    let mut restored = replay(&session);
    let mut isolated = replay(&session);
    run(&mut isolated, "power clutch 6 disengage");
    for command in [
        "trek via e 11 s 4 rugged",
        "gather 1 5000",
        "wait finish",
        "gather 1 5000",
        "wait finish",
        "gather 1 3000",
        "wait finish",
    ] {
        assert_eq!(run(&mut session, command), run(&mut restored, command));
        run(&mut isolated, command);
    }
    assert!(matches!(
        handoff_status_for(&session),
        Status::Running(_) | Status::Complete(_)
    ));
    assert_eq!(handoff_status_for(&isolated), Status::AwaitingResume);
    let before = snapshot(&isolated);
    assert!(isolated.command("handoff resume 15").is_err());
    assert_eq!(snapshot(&isolated), before);
    assert_eq!(snapshot(&session), snapshot(&restored));
    // Keep the exact landed ore, but prove a real loss of wind prevented
    // admission. No mere elapsed time or remote resume can substitute charge.
    run(&mut isolated, "wait 7200");
    assert_eq!(handoff_status_for(&isolated), Status::AwaitingResume);
    assert_eq!(
        isolated
            .state
            .energy()
            .get_store(deep_hearth::energy::EnergyStoreId::new(2))
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    for branch in [&mut session, &mut restored] {
        run(branch, "trek via n 4 w 11 rugged");
        finish(branch);
        assert!(matches!(handoff_status_for(branch), Status::Complete(_)));
    }
    // Return only to engage the rotor; the next real charge can start the
    // retained downstream parcel without another manual resume.
    run(&mut isolated, "trek via n 4 w 11 rugged");
    run(&mut isolated, "power clutch 6 engage");
    run(&mut isolated, "trek s 6 rugged steady");
    let mut waiting_replay = replay(&isolated);
    for _ in 0..8 {
        if matches!(handoff_status_for(&isolated), Status::Complete(_)) {
            break;
        }
        assert_eq!(
            run(&mut isolated, "wait 7200"),
            run(&mut waiting_replay, "wait 7200")
        );
    }
    assert!(matches!(handoff_status_for(&isolated), Status::Complete(_)));
    assert_eq!(snapshot(&isolated), snapshot(&waiting_replay));
    assert_eq!(snapshot(&session), snapshot(&restored));
    for branch in [&session, &restored, &isolated] {
        let pile = branch
            .state
            .inventory()
            .get_stockpile(StockpileId::new(2))
            .unwrap();
        assert_eq!(
            pile.get_mass(CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL)),
            Mass::from_milligrams(45_000)
        );
        assert_eq!(
            pile.get_mass(CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)),
            Mass::ZERO
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

fn natural_serial_ore_site() -> Session {
    let mut session = natural_copper_handoff_site();
    for command in [
        "trek s 6 rugged steady",
        "wait boundary",
        "mine copper 200 with 1 repeat 5",
        "trek n 6 rugged steady",
        "stash 1 copper ore",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    session
}

fn assign_serial_ore_workshop(session: &mut Session, batch: u16, count: u8) {
    run(session, &format!("crush 2 {batch} queue {count}"));
    let catalog = run(session, "handoff");
    assert!(
        catalog.contains("handoff repeat 15 15 1 11 5 2 2"),
        "{catalog}"
    );
    let before = snapshot(&session);
    assert!(session.command("handoff repeat 999 15 1 11 5 2 2").is_err());
    assert_eq!(snapshot(&session), before);
    run(session, "handoff repeat 15 15 1 11 5 2 2");
}

fn serial_order(session: &Session) -> &deep_hearth::production::SingleFeedOrder {
    session.state.production().powered_ore_order(None).unwrap()
}

fn serial_handoff(session: &Session) -> &deep_hearth::production::ProductionHandoff {
    session
        .state
        .production()
        .production_handoffs()
        .next()
        .unwrap()
}

#[test]
fn natural_ore_order_split_retains_exact_remaining_feed() {
    let mut session = natural_serial_ore_site();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "crush 2 500 queue 4");
    let active = snapshot(&session);
    assert!(session.command("ore-order split 15 2").is_err());
    assert_eq!(snapshot(&session), active);
    run(&mut session, "power clutch 6 disengage");
    finish(&mut session);
    assert_eq!(serial_order(&session).completed(), 1);
    let before = snapshot(&session);
    for command in [
        "ore-order split 15 1",
        "ore-order split 15 3",
        "ore-order split 15 32",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    run(&mut session, "ore-order split 15 2");
    assert_eq!(
        serial_order(&session).batch_mass(),
        Mass::from_milligrams(250_000)
    );
    assert_eq!(serial_order(&session).completed(), 1);
    assert_eq!(serial_order(&session).total(), 7);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    let mut restored = replay(&session);
    for branch in [&mut session, &mut restored] {
        run(branch, "order-charge 15 on");
        run(branch, "power clutch 6 engage");
        for _ in 0..6 {
            if serial_order(branch).is_finished() {
                break;
            }
            run(branch, "wait order 15 60");
        }
        assert!(serial_order(branch).is_finished());
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&restored));
}

#[test]
fn natural_serial_wind_ore_pipeline_completes_five_batches() {
    use deep_hearth::content::{FORM_CRUSHED, FORM_NATIVE_METAL, FORM_ORE, MATERIAL_COPPER};
    use deep_hearth::inventory::StockpileId;
    use deep_hearth::production::ProductionHandoffStatus as Status;
    let mut session = natural_serial_ore_site();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let mut worn = replay(&session);
    assign_serial_ore_workshop(&mut worn, 500, 4);
    run(&mut worn, "trek s 6 rugged steady");
    for _ in 0..12 {
        run(&mut worn, "wait 7200");
    }
    assert_eq!(serial_order(&worn).completed(), 2);
    assert!(run(&mut worn, "handoff").contains("BatchMassExceeded"));
    assert_eq!(serial_handoff(&worn).status(), Status::AwaitingResume);
    run(&mut worn, "trek n 6 rugged steady");
    run(&mut worn, "wait boundary");
    let blocked = snapshot(&worn);
    assert!(
        worn.command("wait order 15 60")
            .unwrap_err()
            .contains("Downstream handoff blocked")
    );
    assert_eq!(snapshot(&worn), blocked);
    // A smaller parcel leaves headroom for actual equipment wear.
    assign_serial_ore_workshop(&mut session, 400, 5);
    let mut forged: serde_json::Value = serde_json::from_slice(&snapshot(&session)).unwrap();
    forged["state"]["systems"]["production"]["local_orders"]["handoffs"][0]["stage"]["Recurring"]
        ["order"] = serde_json::json!(999_999);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&session.registries)
            .is_err()
    );
    let mut cleared = replay(&session);
    run(&mut cleared, "handoff cancel 15");
    assert!(
        cleared
            .state
            .production()
            .production_handoffs()
            .next()
            .is_none()
    );
    assert_eq!(
        serial_order(&cleared).active_job(),
        serial_order(&session).active_job()
    );
    let mut isolated = replay(&session);
    run(&mut isolated, "power clutch 6 disengage");
    finish(&mut isolated);
    assert_eq!(serial_order(&isolated).completed(), 1);
    assert_eq!(serial_handoff(&isolated).status(), Status::AwaitingResume);
    let before = snapshot(&isolated);
    assert!(
        isolated
            .command("ore-order resume 15")
            .unwrap_err()
            .contains("downstream handoff")
    );
    assert_eq!(snapshot(&isolated), before);
    let mut changed = replay(&isolated);
    run(&mut changed, "withdraw 1 crushed copper ore 1");
    run(&mut changed, "power clutch 6 engage");
    for _ in 0..3 {
        run(&mut changed, "wait 7200");
    }
    assert_eq!(serial_order(&changed).completed(), 1);
    assert_eq!(serial_handoff(&changed).status(), Status::AwaitingResume);
    let mut canceled = replay(&isolated);
    run(&mut canceled, "ore-order cancel 15");
    assert_eq!(serial_handoff(&canceled).recurring_order(), None);
    assert_eq!(serial_handoff(&canceled).status(), Status::AwaitingResume);
    deep_hearth::persistence::validate_persistable_state(&canceled.registries, &canceled.state)
        .unwrap();

    // Begin the expedition while the first parcel is still in process.
    let mut restored = replay(&session);
    for command in [
        "trek via e 11 s 4 rugged",
        "gather 1 5000",
        "wait finish",
        "gather 1 5000",
        "wait finish",
        "gather 1 3000",
        "wait finish",
    ] {
        assert_eq!(run(&mut session, command), run(&mut restored, command));
    }
    let mut parents = std::collections::BTreeSet::new();
    for _ in 0..30 {
        parents.insert(serial_handoff(&session).request().parent);
        if serial_order(&session).is_finished()
            && matches!(serial_handoff(&session).status(), Status::Complete(_))
        {
            break;
        }
        if matches!(
            serial_handoff(&session).status(),
            Status::AwaitingResume | Status::Running(_)
        ) {
            assert!(serial_order(&session).active_job().is_none());
        }
        let restored_at_boundary = replay(&session);
        assert_eq!(snapshot(&session), snapshot(&restored_at_boundary));
        assert_eq!(
            run(&mut session, "wait 7200"),
            run(&mut restored, "wait 7200")
        );
    }
    assert_eq!(serial_order(&session).completed(), 5);
    assert!(matches!(
        serial_handoff(&session).status(),
        Status::Complete(_)
    ));
    assert_eq!(serial_handoff(&session).recurring_order(), None);
    assert!(parents.len() >= 4, "{parents:?}");
    assert_eq!(snapshot(&session), snapshot(&restored));
    for branch in [&session, &restored] {
        let pile = branch
            .state
            .inventory()
            .get_stockpile(StockpileId::new(2))
            .unwrap();
        assert_eq!(
            pile.get_mass(CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL)),
            Mass::from_milligrams(180_000)
        );
        for form in [FORM_ORE, FORM_CRUSHED] {
            assert_eq!(
                pile.get_mass(CommodityKey::new(MATERIAL_COPPER, form)),
                Mass::ZERO
            );
        }
    }
    for branch in [
        &session, &restored, &isolated, &changed, &canceled, &worn, &cleared,
    ] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            conserved
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

#[test]
fn queued_fabrication_preserves_split_custody_and_resumes_after_charge() {
    let mut session = build_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let handles = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let index = carried_index(&session, boards);
    run(&mut session, &format!("stash 1 {index} 1000"));
    run(&mut session, "ground");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let source = inventory.local_containers()[0].stockpile();
    let waste = inventory.local_containers()[1].stockpile();
    run(&mut session, "generate 1 1 150 at 1");
    finish(&mut session);
    let before = snapshot(&session);
    for command in [
        "machine 74 1:1 2 1 to 1 waste 2 queue 3",
        "machine 74 1:1 2 1 waste 2 queue 2",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let mut combined = replay(&session);
    run(&mut combined, "machine 74 1:1 2 1 to 1 queue 2");
    let mut forged: serde_json::Value = serde_json::from_slice(&snapshot(&combined)).unwrap();
    forged["state"]["systems"]["production"]["local_orders"]["powered_craft"][0]["secondary"] =
        serde_json::json!(waste.value());
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&combined.registries)
            .is_err()
    );
    let receipt = run(&mut session, "machine 74 1:1 2 1 to 1 waste 2 queue 2");
    assert!(
        receipt.contains("Queued 2 fabrication batches"),
        "{receipt}"
    );
    let pending = snapshot(&session);
    let value: serde_json::Value = serde_json::from_slice(&pending).unwrap();
    for (key, bad) in [
        ("batch_mass", serde_json::json!(500001)),
        ("primary", serde_json::json!(999999)),
        ("secondary", serde_json::json!(source.value())),
    ] {
        let mut changed = value.clone();
        changed["state"]["systems"]["production"]["local_orders"]["powered_craft"][0][key] = bad;
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(changed)
                .unwrap()
                .into_state(&session.registries)
                .is_err()
        );
    }
    let mut restored = replay(&session);
    finish(&mut session);
    finish(&mut restored);
    assert_eq!(snapshot(&session), snapshot(&restored));
    let order = session
        .state
        .production()
        .powered_craft_order(None)
        .unwrap();
    assert_eq!(order.completed(), 1);
    assert_eq!(order.active_job(), None);
    let blocked = run(&mut session, "machine-order");
    assert!(blocked.contains("batch needs 100 J"), "{blocked}");
    let before = snapshot(&session);
    assert!(session.command("machine-order resume").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "generate 1 1 fill at 1");
    finish(&mut session);
    assert!(run(&mut session, "machine-order").contains("ready; machine-order resume"));
    run(&mut session, "machine-order resume");
    finish(&mut session);
    assert!(run(&mut session, "machine-order").contains("2/2 complete"));
    let source = session.state.inventory().get_stockpile(source).unwrap();
    assert_eq!(source.get_mass(boards), Mass::ZERO);
    assert_eq!(source.get_mass(handles), Mass::from_milligrams(800_000));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(waste)
            .unwrap()
            .get_mass(chips),
        Mass::from_milligrams(200_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    run(&mut session, "machine-order cancel");
    assert!(
        session
            .state
            .production()
            .powered_craft_order(None)
            .is_err()
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn workshop_catalog_offers_validated_larger_batches_and_explicit_local_routes() {
    let mut session = build_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let index = carried_index(&session, boards);
    run(&mut session, &format!("stash 1 {index} 1000"));
    let before = snapshot(&session);
    let empty = run(&mut session, "workshop find timber board");
    assert!(
        empty.contains("74. power-turn handles from dressed boards"),
        "{empty}"
    );
    assert!(empty.contains("machine 74 1:1 2 1 | 100 J"), "{empty}");
    assert!(
        empty.contains("power store has 0 J; batch needs 100 J"),
        "{empty}"
    );
    assert!(!empty.contains("machine 74 1:1 2 1 2 "), "{empty}");
    assert_eq!(snapshot(&session), before);

    run(&mut session, "generate 1 1 fill at 1");
    finish(&mut session);
    let before = snapshot(&session);
    let catalog = run(&mut session, "workshop find timber board");
    for command in [
        "machine 74 1:1 2 1",
        "machine 74 1:1 2 1 2",
        "machine 74 1:1 2 1 2 to 1",
        "machine 74 1:1 2 1 2 waste 1",
    ] {
        assert!(
            catalog
                .lines()
                .any(|line| line.contains(&format!("{command} |")) && line.ends_with("| ready")),
            "{command}: {catalog}"
        );
    }
    assert_eq!(snapshot(&session), before);
    let command = "machine 74 1:1 2 1 2 waste 1";
    let ready_row = catalog
        .lines()
        .find(|line| line.contains(&format!("{command} |")))
        .unwrap();
    run(&mut session, command);
    let job = session.state.production().jobs().next().unwrap();
    let expected = format!(
        "{command} | {} | {} | ready",
        super::super::power::joule_label(job.consumed_energy().unwrap().energy()),
        super::super::activity::gathering_duration(job.active_duration().value())
    );
    assert!(ready_row.contains(&expected), "{ready_row}");
    let mut restored = replay(&session);
    let done = finish(&mut session);
    assert!(done.contains("800 g wood handle"), "{done}");
    assert!(done.contains("200 g wood chips"), "{done}");
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

#[test]
fn gathered_workshop_powers_exact_local_fabrication_and_recovers_infrastructure() {
    let mut session = build_workshop();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let boards = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let handles = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    let chips = CommodityKey::new(MATERIAL_WOOD, FORM_CHIP);
    let body = CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY);
    let source = carried_index(&session, boards);
    run(&mut session, &format!("stash 1 {source} 500"));
    let before = snapshot(&session);
    let catalog = run(&mut session, "workshop");
    let choice = catalog
        .lines()
        .find(|line| line.contains("machine 74 1:1 2 1 |"))
        .expect("local lathe choice");
    assert!(
        choice.contains("100 J") && !choice.ends_with("| ready"),
        "{choice}"
    );
    assert_eq!(snapshot(&session), before);
    assert!(session.command("machine 74 1:1 2 1 waste 1").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "generate 1 1 150 at 1");
    finish(&mut session);
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    let charge = session.state.energy().get_store(store).unwrap().stored();
    assert!(charge >= Energy::from_nanojoules(100_000_000_000));
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let initial_handles = inventory
        .carried()
        .stacks()
        .iter()
        .filter(|s| s.commodity() == handles)
        .map(|s| s.mass().milligrams())
        .sum::<u64>();
    let crate_id = inventory.local_containers()[0].stockpile();
    let machine = super::super::equipment::local_stationary(&session.state)[1];
    let condition = session
        .state
        .equipment()
        .get_equipment(machine)
        .unwrap()
        .condition();
    let before = snapshot(&session);
    let catalog = run(&mut session, "workshop find handle");
    let choice = catalog
        .lines()
        .find(|line| line.contains("machine 74 1:1 2 1 |"))
        .expect("local lathe choice");
    assert!(choice.ends_with("| ready"), "{choice}");
    for command in [
        "machine 0 1:1 2 1",
        "machine 74 1:1 2 1 0",
        "machine 74 1:1 2 1 2",
        "machine 74 1:1 1 1",
        "machine 74 1:1 2 1 to 1 waste 1",
        "machine 74 1:1 2 1 waste 2",
        "machine 74 1:1 2 1 to pack to 1",
        "recover-energy 1",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let started = run(&mut session, "machine 74 1:1 2 1 waste 1");
    assert!(started.contains("Runs unattended"), "{started}");
    assert!(session.state.player_work().active().is_none());
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(100_000)
    );
    assert_eq!(
        inventory.carried().reserved_inbound(),
        Mass::from_milligrams(400_000)
    );
    let before = snapshot(&session);
    assert!(session.command("dismantle-store 1").is_err());
    assert!(session.command("recover-energy 1").is_err());
    assert_eq!(snapshot(&session), before);
    let mut restored = replay(&session);
    let done = finish(&mut session);
    assert!(done.contains("Powered craft completed"), "{done}");
    assert!(done.contains("400 g wood handle"), "{done}");
    assert!(done.contains("100 g wood chips"), "{done}");
    assert_eq!(done, finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory
            .carried()
            .stacks()
            .iter()
            .filter(|s| s.commodity() == handles)
            .map(|s| s.mass().milligrams())
            .sum::<u64>(),
        initial_handles + 400_000
    );
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].commodity(),
        chips
    );
    assert_eq!(
        inventory.local_containers()[0].stacks()[0].mass(),
        Mass::from_milligrams(100_000)
    );
    assert!(
        session
            .state
            .equipment()
            .get_equipment(machine)
            .unwrap()
            .condition()
            < condition
    );
    assert!(session.state.energy().get_store(store).unwrap().stored() < charge);

    // Reuse the storage body and flywheel only after their current commitments clear.
    run(&mut session, "withdraw 1 1");
    run(&mut session, "dismantle-store 1");
    let mut restored = replay(&session);
    assert_eq!(finish(&mut session), finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(
        session
            .state
            .inventory()
            .get_stockpile(crate_id)
            .unwrap()
            .enclosure()
            .is_none()
    );
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.carried().stacks()[carried_index(&session, body) - 1].mass(),
        Mass::from_milligrams(1_600_000)
    );
    // A small residual charge must dissipate before recovery. Advance ordinary time.
    for _ in 0..100 {
        if session
            .state
            .energy()
            .get_store(store)
            .unwrap()
            .stored()
            .is_zero()
        {
            break;
        }
        run(&mut session, "wait 72");
    }
    assert!(
        session
            .state
            .energy()
            .get_store(store)
            .unwrap()
            .stored()
            .is_zero()
    );
    assert!(run(&mut session, "recover-energy").contains("ready"));
    run(&mut session, "recover-energy 1");
    assert!(session.state.energy().get_store(store).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}
