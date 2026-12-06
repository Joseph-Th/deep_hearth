//! Natural woodland and winter provisioning through ordinary player commands.

use super::*;

#[path = "garden_tests.rs"]
mod garden_tests;
use deep_hearth::content::{
    FORM_CHIP, FORM_FOOD, FORM_WINTER_PROVISIONS, MATERIAL_FLINT, MATERIAL_WILD_NUTS,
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

fn finish(session: &mut Session) -> String {
    let mut output = String::new();
    for _ in 0..200 {
        if session.state.player_work().active().is_none() {
            return output;
        }
        output.push_str(&run(session, "wait finish"));
    }
    panic!("work did not finish: {output}")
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
fn natural_juvenile_can_be_relocated_through_real_walking_and_local_choices() {
    let mut session = Session::new_natural(45).unwrap();
    assert!(session.opening().contains("juvenile; use grove"));
    let initial = snapshot(&session);
    assert!(run(&mut session, "grove").contains("No adjacent juvenile"));
    assert!(session.command("transplant n w").is_err());
    assert_eq!(snapshot(&session), initial);
    run(&mut session, "trek w 3 steady");
    run(&mut session, "trek n 2 steady");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(155, -9, 74)
    );
    let from = VoxelCoord::new(155, -9, 73);
    let to = VoxelCoord::new(154, -9, 74);
    let tree = *session.state.world().tree_at(from).unwrap();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let menu = run(&mut session, "grove");
    assert!(
        menu.lines()
            .any(|l| l.contains("transplant n w") && l.ends_with("ready")),
        "{menu}"
    );
    assert!(
        menu.lines()
            .any(|l| l.contains("transplant n e") && l.contains("destination needs")),
        "{menu}"
    );
    for invalid in [
        "transplant n e",
        "transplant n n",
        "transplant north west",
        "transplant e w",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    assert_eq!(snapshot(&session), before);
    let mut restored = replay(&session);
    let moved = run(&mut session, "transplant n w");
    assert!(moved.contains("8000 g living dry wood"), "{moved}");
    assert_eq!(moved, run(&mut restored, "transplant n w"));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(session.state.world().tree_at(from).is_none());
    let planted = *session.state.world().tree_at(to).unwrap();
    assert_eq!(planted.origin_root(), tree.origin_root());
    assert_eq!(planted.sprouted_at(), tree.sprouted_at());
    assert_eq!(
        planted.wood_at(session.state.tick()),
        tree.wood_at(session.state.tick())
    );
    assert!(run(&mut session, "look").contains("1 west at (154,-9,74) (juvenile"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let mut restored = replay(&session);
    assert_eq!(
        run(&mut session, "transplant w n"),
        run(&mut restored, "transplant w n")
    );
    assert_eq!(snapshot(&session), snapshot(&restored));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_juvenile_on_raised_terrace_can_be_transplanted_and_replayed() {
    use deep_hearth::world::HabitatKind;

    let mut session = Session::new_natural_in_habitat(
        6_364_851_424_699_905_053,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    for command in [
        "trek s 9 rugged find stone",
        "trek w 2 rugged",
        "gather 1 max",
        "wait finish",
        "trek w 7 rugged find timber log",
        "trek n 2 rugged",
    ] {
        run(&mut session, command);
    }
    let player = session.player_position().unwrap();
    assert_eq!(player, VoxelCoord::new(388, 9, -331));
    let from = VoxelCoord::new(388, 10, -332);
    let tree = *session.state.world().tree_at(from).unwrap();
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let menu = run(&mut session, "grove");
    assert!(
        menu.lines()
            .any(|line| line.contains("transplant n+1 e |") && line.ends_with("| ready")),
        "{menu}"
    );
    let command = "transplant n+1 e";
    let to = VoxelCoord::new(389, 9, -331);
    assert_ne!(from.y(), player.y());
    for invalid in ["transplant n+2 w", "transplant n+1 n", "transplant n+1 w-2"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    assert_eq!(snapshot(&session), before);
    let mut restored = replay(&session);
    assert_eq!(run(&mut session, command), run(&mut restored, command));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(session.state.world().tree_at(from).is_none());
    let planted = session.state.world().tree_at(to).unwrap();
    assert_eq!(planted.origin_root(), tree.origin_root());
    assert_eq!(planted.sprouted_at(), tree.sprouted_at());
    assert_eq!(
        planted.wood_at(session.state.tick()),
        tree.wood_at(session.state.tick())
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(snapshot(&session), snapshot(&replay(&session)));
}

#[test]
fn gathered_nuts_and_flint_route_manual_residue_into_a_built_box() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "begin gather 1 500",
        "s 20",
        "wait 10",
        "begin gather 1 2000",
        "begin craft 14 2",
        "begin craft 27",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "wait boundary",
        "place-store 5",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let bin = inventory.local_containers()[0].stockpile();
    let raw = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD);
    let food = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS);
    let residue = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_CHIP);
    let index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == raw)
        .unwrap()
        + 1;
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for command in [
        format!("craft 109 from {index} waste 0"),
        format!("craft 109 from {index} waste 2"),
        format!("craft 109 from {index} waste 1 waste 1"),
        "craft 109 waste 1".to_owned(),
    ] {
        assert!(session.command(&command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    run(&mut session, &format!("craft 109 from {index} waste 1"));
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.carried().reserved_inbound(),
        Mass::from_milligrams(450_000)
    );
    assert_eq!(
        inventory.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(50_000)
    );
    let before = snapshot(&session);
    assert!(session.command("dismantle-store 1").is_err());
    assert_eq!(snapshot(&session), before);
    let mut restored = replay(&session);
    let report = finish(&mut session);
    assert!(
        report.contains("450 g sorted shell-on wild nuts (carried)"),
        "{report}"
    );
    assert!(
        report.contains("50 g rejected nut fragments (local storage)"),
        "{report}"
    );
    assert_eq!(report, finish(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(food),
        Mass::from_milligrams(450_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(bin)
            .unwrap()
            .get_mass(residue),
        Mass::from_milligrams(50_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    // Automatic durable input planning uses the same separate residue route.
    run(&mut session, "begin gather 2 300");
    finish(&mut session);
    run(&mut session, "begin craft 99 waste 1");
    let report = finish(&mut session);
    assert!(report.contains("(local storage)"), "{report}");
    let flint_residue = CommodityKey::new(MATERIAL_FLINT, FORM_CHIP);
    assert!(
        session
            .state
            .inventory()
            .get_stockpile(bin)
            .unwrap()
            .get_mass(flint_residue)
            > Mass::ZERO
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(flint_residue),
        Mass::ZERO
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
