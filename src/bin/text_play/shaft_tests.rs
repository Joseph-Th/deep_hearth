//! Ordinary acquisition and exact-cell mechanical shaft placement.

use super::*;
use deep_hearth::content::{FORM_HANDLE, MATERIAL_WOOD, STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING};
use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::material::CommodityKey;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::structural::StructuralLifecycle;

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

fn build_source(with_gear_stock: bool) -> Session {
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
        "craft 9 3",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "wait boundary",
        "gather 1 3000",
        "craft 14 3",
        "craft 73 3",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    if with_gear_stock {
        run(&mut session, "gather 1 3000");
        finish(&mut session);
        run(&mut session, "craft 35");
        finish(&mut session);
    }
    for command in [
        "trek w 2 steady",
        "trek n 1 steady",
        "wait boundary",
        "assemble 7",
        "build-power 5",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    session
}

fn check_shaft_isolation(
    original: &Session,
    id: deep_hearth::structural::StructuralElementId,
    destination: deep_hearth::energy::EnergyStoreId,
) {
    use deep_hearth::structural::validate_shaft_coupling_change;
    let restore = |bytes: &[u8]| Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(bytes)
            .unwrap()
            .into_state(&original.registries)
            .unwrap(),
        seed: None,
    };
    let mut session = restore(&snapshot(original));
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let energy = session.state.energy().clone();
    let clock = session.state.control_tick();
    let stale =
        validate_shaft_coupling_change(&session.registries, &session.state, id, true).unwrap();
    let command = format!("power shaft {} disengage", id.value());
    assert!(run(&mut session, "power").contains(&command));
    let report = run(&mut session, &command);
    assert!(report.contains("coupling disengaged"), "{report}");
    assert_eq!(session.state.control_tick(), clock);
    assert_eq!(session.state.energy(), &energy);
    assert!(
        session
            .state
            .structures()
            .get_element(id)
            .unwrap()
            .shaft_coupling_disengaged()
    );
    let isolated = snapshot(&session);
    assert!(stale.commit(&mut session.state).is_err());
    assert!(session.command(&command).is_err());
    assert_eq!(snapshot(&session), isolated);
    assert!(
        deep_hearth::energy::player_local_line_transmissions(&session.registries, &session.state)
            .is_empty()
    );
    let mut replay = restore(&isolated);
    for branch in [&mut session, &mut replay] {
        run(branch, "wait 72");
        assert_eq!(
            branch
                .state
                .energy()
                .get_store(destination)
                .unwrap()
                .stored(),
            Energy::ZERO
        );
        assert!(
            branch
                .state
                .structures()
                .get_element(id)
                .unwrap()
                .shaft_coupling_disengaged()
        );
        run(branch, "empty");
        let target = run(branch, "look at 8 2 9");
        assert!(
            target.contains("Shaft coupling") && target.contains("disengaged"),
            "{target}"
        );
        let report = run(branch, "use at 8 2 9");
        assert!(report.contains("coupling engaged"), "{report}");
        assert!(
            !branch
                .state
                .structures()
                .get_element(id)
                .unwrap()
                .shaft_coupling_disengaged()
        );
        run(branch, "wait 72");
        assert!(
            branch
                .state
                .energy()
                .get_store(destination)
                .unwrap()
                .stored()
                > Energy::ZERO
        );
    }
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
}

#[test]
fn gathered_timber_roller_connects_two_built_flywheels_and_transmits_stored_work() {
    let mut session = build_source(false);
    let source = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_eq!(session.player_position().unwrap(), VoxelCoord::new(8, 2, 8));
    run(&mut session, "trek s 2 steady");
    run(&mut session, "wait boundary");
    run(&mut session, "build-power 5");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(8, 2, 10)
    );
    let destination = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_ne!(source, destination);
    run(&mut session, "trek n 2 steady");
    run(&mut session, "wait boundary");
    let handle = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = inventory.carried().stockpile();
    let index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == handle)
        .unwrap()
        + 1;
    let initial_handles = session
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(handle);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let preview = run(&mut session, &format!("plan-at {index} 8 2 9"));
    assert!(
        preview.contains("Ready: grounded mechanical roller"),
        "{preview}"
    );
    for invalid in [
        format!("build-at {index} 8 2 8"),
        format!("build-at {index} 8 2 10"),
        format!("build-at {index} 8 4 9"),
        format!("build-at {index} 8 2 30"),
    ] {
        assert!(session.command(&invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let report = run(&mut session, &format!("build-at {index} 8 2 9"));
    assert!(
        report.contains("Mechanical roller construction started"),
        "{report}"
    );
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish(&mut session), finish(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    let roller = session
        .state
        .structures()
        .elements()
        .find(|member| {
            member.profile() == STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING
                && member.bounds().min() == VoxelCoord::new(8, 2, 9)
        })
        .unwrap();
    assert_eq!(roller.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(roller.embodied_mass(), Mass::from_milligrams(195_000));
    let shaft_id = roller.id();
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(handle),
        initial_handles
            .checked_sub(Mass::from_milligrams(195_000))
            .unwrap()
    );
    assert_eq!(
        session
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    run(&mut session, "generate 1 1 400 at 1");
    finish(&mut session);
    check_shaft_isolation(&session, shaft_id, destination);
    let before = snapshot(&session);
    let flows =
        deep_hearth::energy::player_local_line_transmissions(&session.registries, &session.state);
    assert_eq!(flows.len(), 1);
    assert_eq!(flows[0].source(), source);
    assert_eq!(flows[0].destination(), destination);
    assert_eq!(flows[0].segments(), 1);
    assert_eq!(
        flows[0].delivered(),
        Energy::from_nanojoules(144_000_000_000)
    );
    assert_eq!(flows[0].lost(), Energy::from_nanojoules(36_000_000_000));
    let report = run(&mut session, "power");
    assert!(report.contains(&format!("Mechanical line H{} -> H{} | 1 cells | 180 J drawn, 144 J delivered, 36 J lost / 3.6 s (conditional)", source.value(), destination.value())), "{report}");
    assert_eq!(snapshot(&session), before);
    assert!(
        session
            .command(&format!("wait charge {} 100", destination.value()))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "wait 72");
    let remote_charge = session
        .state
        .energy()
        .get_store(destination)
        .unwrap()
        .stored();
    assert_eq!(remote_charge, Energy::from_nanojoules(144_000_000_000));
    assert!(session.state.energy().get_store(source).unwrap().stored() > Energy::ZERO);
    run(&mut session, "trek s 2 steady");
    let before = snapshot(&session);
    let report = run(&mut session, "power");
    assert!(report.contains("144 J / 500 J"));
    let flows =
        deep_hearth::energy::player_local_line_transmissions(&session.registries, &session.state);
    assert!(flows.iter().any(|flow| flow.destination() == destination));
    let status = deep_hearth::energy::player_passive_charge_status(
        &session.registries,
        &session.state,
        destination,
    )
    .unwrap();
    assert!(status.can_watch());
    assert!(
        report.contains(&format!("wait charge {} JOULES|fill", destination.value())),
        "{report}"
    );
    assert_eq!(snapshot(&session), before);
    for target in ["0", "501"] {
        assert!(
            session
                .command(&format!("wait charge {} {target}", destination.value()))
                .is_err()
        );
        assert_eq!(snapshot(&session), before);
    }
    let target = status.stored.checked_add(status.net_gain).unwrap();
    let target_text = super::super::power::joule_label(target);
    let target_text = target_text.strip_suffix(" J").unwrap();
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    let frames = scale - session.state.control_tick().value() % scale;
    run(&mut replay, &format!("wait {frames}"));
    let report = run(
        &mut session,
        &format!("wait charge {} {target_text}", destination.value()),
    );
    assert!(
        report.contains("Passive charge target reached."),
        "{report}"
    );
    assert_eq!(snapshot(&session), snapshot(&replay));
    let stopped = snapshot(&session);
    assert!(
        run(
            &mut session,
            &format!("wait charge {} {target_text}", destination.value())
        )
        .contains("already meets target")
    );
    assert_eq!(snapshot(&session), stopped);
    run(&mut session, "trek s 1 steady");
    assert!(
        deep_hearth::energy::player_local_line_transmissions(&session.registries, &session.state)
            .is_empty()
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn crafted_geared_junction_transmits_around_a_corner() {
    use deep_hearth::content::{FORM_FLYWHEEL, STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION};

    let mut session = build_source(true);
    let source = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_eq!(session.player_position().unwrap(), VoxelCoord::new(8, 2, 8));
    run(&mut session, "trek s 1 steady");
    run(&mut session, "trek e 1 steady");
    run(&mut session, "wait boundary");
    assert_eq!(session.player_position().unwrap(), VoxelCoord::new(9, 2, 9));
    run(&mut session, "build-power 5");
    let destination = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_ne!(source, destination);
    run(&mut session, "trek w 1 steady");
    run(&mut session, "trek n 1 steady");
    run(&mut session, "wait boundary");
    let stock = CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL);
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let index = inventory
        .carried()
        .stacks()
        .iter()
        .position(|s| s.commodity() == stock)
        .unwrap()
        + 1;
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let preview = run(&mut session, &format!("plan-at {index} 8 2 9"));
    assert!(preview.contains("geared"), "{preview}");
    assert_eq!(snapshot(&session), before);
    run(&mut session, &format!("build-at {index} 8 2 9"));
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish(&mut session), finish(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    let junction = session
        .state
        .structures()
        .elements()
        .find(|member| member.profile() == STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION)
        .unwrap();
    assert_eq!(junction.lifecycle(), StructuralLifecycle::Active);
    assert_eq!(junction.embodied_mass(), Mass::from_milligrams(1_950_000));
    let shaft_id = junction.id();
    assert_eq!(
        session
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    run(&mut session, "generate 1 1 400 at 1");
    finish(&mut session);
    check_shaft_isolation(&session, shaft_id, destination);
    run(&mut session, "wait 72");
    assert_eq!(
        session
            .state
            .energy()
            .get_store(destination)
            .unwrap()
            .stored(),
        Energy::from_nanojoules(144_000_000_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
