//! Natural quarry work with explicit product and residue destinations.
use super::*;
use deep_hearth::core::quantity::Mass;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::world::HabitatKind;

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .0
}

fn quarry() -> Session {
    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DampGrove)).unwrap();
    run(&mut session, "trek via s 4 w 6 rugged");
    run(&mut session, "ground");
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
fn natural_manual_craft_routes_products_and_residue_from_staged_stone() {
    let mut session = quarry();
    run(&mut session, "gather 1 5000 to 1");
    run(&mut session, "wait finish");
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for invalid in [
        "craft 29 from 1:1 to 0",
        "craft 29 from 1:1 to 99",
        "craft 29 from 1:1 to pack to 1",
        "craft 29 from 1:1 to pack waste 99",
        "craft 29 2 from 1:1 to pack waste 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    assert!(
        run(&mut session, "craft 29 from 1:1 to pack waste 1")
            .contains("Started shape carved stone provisions crock body")
    );
    let pending = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        pending.carried().reserved_inbound(),
        Mass::from_milligrams(2_400_000)
    );
    assert_eq!(
        pending.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(600_000)
    );
    assert_eq!(
        pending.local_containers()[0].stacks()[0].mass(),
        Mass::from_milligrams(2_000_000)
    );
    let mut restored = replay(&session);
    let done = run(&mut session, "wait finish");
    assert!(
        done.contains("2400 g carved stone provisions crock body (carried)"),
        "{done}"
    );
    assert!(done.contains("600 g stone chips (local storage)"), "{done}");
    assert_eq!(done, run(&mut restored, "wait finish"));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(inventory.carried().reserved_inbound(), Mass::ZERO);
    assert_eq!(
        inventory.local_containers()[0].reserved_inbound(),
        Mass::ZERO
    );
    assert_eq!(
        inventory.carried().stacks()[0].mass(),
        Mass::from_milligrams(2_400_000)
    );
    assert_eq!(inventory.local_containers()[0].stacks().len(), 2);
    run(&mut session, "jar create stone");
    validate_persistable_state(&session.registries, &session.state).unwrap();
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
}

#[test]
fn natural_automatic_manual_craft_routes_all_outputs_to_ground() {
    let mut session = quarry();
    run(&mut session, "gather 1 3000");
    run(&mut session, "wait finish");
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "craft 29 to 1");
    let pending = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(pending.carried().stacks().is_empty());
    assert_eq!(
        pending.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(3_000_000)
    );
    let done = run(&mut session, "wait finish");
    assert!(
        done.contains("2400 g carved stone provisions crock body (local storage)"),
        "{done}"
    );
    assert!(done.contains("600 g stone chips (local storage)"), "{done}");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(inventory.carried().stacks().is_empty());
    assert_eq!(inventory.local_containers()[0].stacks().len(), 2);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    validate_persistable_state(&session.registries, &session.state).unwrap();
}
