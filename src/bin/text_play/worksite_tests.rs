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
