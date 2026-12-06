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
        .unwrap_or_else(|error| panic!("{command}: {error}"))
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
    for command in [
        "craft 10",
        "assemble 7",
        "assemble 38",
        "build-power 5",
        "craft 27",
        "place-store 5",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    session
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
