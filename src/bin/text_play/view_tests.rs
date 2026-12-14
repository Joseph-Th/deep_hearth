//! Regression tests for player-local text projection formatting.

#[test]
fn provision_agreement_accepts_one_later_duty_and_ends_on_missing_water() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::kobolds::{DenForageStatus, available_den_passage};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let mut session = super::super::Session::new(24318).unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    let until = |session: &mut super::super::Session, tick: u64| {
        let target = tick * CONTROL_TICKS_PER_SIMULATION_TICK;
        let mut report = String::new();
        for _ in 0..800 {
            let remaining = target.saturating_sub(session.state.control_tick().value());
            if remaining == 0 {
                break;
            }
            report.push_str(&run(session, &format!("wait {}", remaining.min(7200))));
        }
        assert_eq!(session.state.control_tick().value(), target);
        report
    };
    for command in [
        "trek e 1 steady",
        "gather 1 100",
        "wait finish",
        "trek e 1 steady",
    ] {
        run(&mut session, command);
    }
    until(&mut session, 580);
    for command in [
        "trek s 1 steady",
        "select 1",
        "drop",
        "empty",
        "trek n 1 steady",
        "trek w 1 steady",
    ] {
        run(&mut session, command);
    }
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let preview = run(&mut session, "parley provision");
    assert!(
        preview.contains("Proposed provision payment: 20 g berries now"),
        "{preview}"
    );
    assert_eq!(
        saved,
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    );
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let accepted = run(&mut session, "offer provision");
    assert!(
        accepted.contains("Next meal at simulation tick 980"),
        "{accepted}"
    );
    until(&mut session, 600);
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let proposed = run(&mut session, "parley request forage");
    assert!(
        proposed.contains("Proposed duty: covered by this meal; no additional food taken"),
        "{proposed}"
    );
    assert_eq!(
        saved,
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    );
    assert!(run(&mut session, "request forage").contains("Duty accepted"));
    assert!(
        session
            .command("request haul")
            .unwrap_err()
            .contains("already paid for a task")
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut replay = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(until(&mut session, 610), until(&mut replay, 610));
    assert_eq!(
        available_den_passage(&session.registries, &session.state)
            .unwrap()
            .forage()
            .unwrap()
            .status(),
        DenForageStatus::Delivered
    );
    assert_eq!(until(&mut session, 900), until(&mut replay, 900));
    assert!(
        run(&mut session, "look").contains("renewable provision, next meal at simulation tick 980")
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    assert_eq!(until(&mut session, 980), until(&mut replay, 980));
    assert!(available_den_passage(&session.registries, &session.state).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn paid_scout_gathers_a_finite_visible_food_portion() {
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::kobolds::{DenForageStatus, available_den_passage};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let mut session = super::super::Session::new(24318).unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    let until = |session: &mut super::super::Session, tick: u64| {
        let target = tick * CONTROL_TICKS_PER_SIMULATION_TICK;
        let mut report = String::new();
        for _ in 0..800 {
            let remaining = target.saturating_sub(session.state.control_tick().value());
            if remaining == 0 {
                break;
            }
            report.push_str(&run(session, &format!("wait {}", remaining.min(7200))));
        }
        assert_eq!(session.state.control_tick().value(), target);
        report
    };
    for command in [
        "trek e 1 steady",
        "gather 1 100",
        "wait finish",
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "gather 1 350",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    until(&mut session, 580);
    assert!(run(&mut session, "look").contains("available 100.904 g"));
    for command in [
        "trek s 1 steady",
        "select 1",
        "drop",
        "empty",
        "trek n 1 steady",
        "trek w 1 steady",
    ] {
        run(&mut session, command);
    }
    let preview = run(&mut session, "parley forage");
    assert!(
        preview.contains("Proposed foraging payment: 20 g berries"),
        "{preview}"
    );
    assert!(
        preview.contains("Foraging task: 100 g wild nuts from (10,2,8) to (10,2,9)"),
        "{preview}"
    );
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(
        run(&mut session, "offer forage").contains("Foraging agreement accepted: 20 g berries")
    );
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut depleted = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut depleted, "trek e 1 steady");
    run(&mut depleted, "gather 1 max");
    run(&mut depleted, "wait finish");
    until(&mut depleted, 645);
    assert_eq!(
        available_den_passage(&depleted.registries, &depleted.state)
            .unwrap()
            .forage()
            .unwrap()
            .status(),
        DenForageStatus::Withdrawn
    );
    deep_hearth::persistence::validate_persistable_state(&depleted.registries, &depleted.state)
        .unwrap();

    until(&mut session, 585);
    assert_eq!(
        available_den_passage(&session.registries, &session.state)
            .unwrap()
            .forage()
            .unwrap()
            .status(),
        DenForageStatus::AtPatch
    );
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut replay = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let result = until(&mut session, 590);
    assert_eq!(result, until(&mut replay, 590));
    assert!(
        result.contains(
            "A scout gathered and delivered 100 g of wild food under the foraging agreement."
        ),
        "{result}"
    );
    assert_eq!(
        available_den_passage(&session.registries, &session.state)
            .unwrap()
            .forage()
            .unwrap()
            .status(),
        DenForageStatus::Delivered
    );
    for command in [
        "trek e 1 steady",
        "look",
        "trek s 1 steady",
        "wait 20",
        "inventory",
    ] {
        let report = run(&mut session, command);
        assert_eq!(report, run(&mut replay, command));
        if command == "look" {
            assert!(report.contains("available 0.904 g"), "{report}");
        }
        if command == "inventory" {
            assert!(report.contains("wild nuts | 950 g"), "{report}");
        }
    }
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut forged = serde_json::from_slice::<serde_json::Value>(&saved).unwrap();
    forged["state"]["systems"]["kobolds"]["colony"]["den_passage"]["forage"]["source"] =
        serde_json::json!(999999);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&session.registries)
            .is_err()
    );
}

#[test]
fn paid_scout_delivers_one_actual_parcel_and_returns_to_den() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::kobolds::{
        DenHaulStatus, KoboldRole, available_den_passage, available_nearby_kobold_scouts,
    };
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::spatial::VoxelCoord;

    let mut session = super::super::Session::new(24318).unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    let until = |session: &mut super::super::Session, tick: u64| {
        let target = tick * CONTROL_TICKS_PER_SIMULATION_TICK;
        let mut report = String::new();
        for _ in 0..800 {
            let remaining = target.saturating_sub(session.state.control_tick().value());
            if remaining == 0 {
                break;
            }
            report.push_str(&run(session, &format!("wait {}", remaining.min(7200))));
        }
        assert_eq!(session.state.control_tick().value(), target);
        report
    };
    for command in [
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "trek e 1 steady",
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "trek w 1 steady",
    ] {
        run(&mut session, command);
    }
    until(&mut session, 580);
    for command in [
        "trek s 1 steady",
        "select 1",
        "drop",
        "select 1",
        "drop",
        "empty",
        "trek n 1 steady",
    ] {
        run(&mut session, command);
    }
    assert!(
        session
            .command("offer haul")
            .unwrap_err()
            .contains("occupied")
    );
    run(&mut session, "trek w 1 steady");
    let saved_before =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let preview = run(&mut session, "parley haul");
    assert!(
        preview.contains("Proposed hauling payment: 20 g berries"),
        "{preview}"
    );
    assert!(
        preview.contains("Hauling task: 500 g stone to (10,2,8)"),
        "{preview}"
    );
    assert_eq!(
        saved_before,
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    );
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let accepted = run(&mut session, "offer haul");
    assert!(
        accepted.contains("Hauling agreement accepted: 20 g berries"),
        "{accepted}"
    );
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let reload = || super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut replay = reload();
    let mut intercepted = reload();
    // The player may recover the original parcel before the task starts.
    for command in ["trek e 1 steady", "trek s 1 steady", "wait 20"] {
        run(&mut intercepted, command);
    }
    until(&mut intercepted, 585);
    assert_eq!(
        available_den_passage(&intercepted.registries, &intercepted.state)
            .unwrap()
            .haul()
            .unwrap()
            .status(),
        DenHaulStatus::Withdrawn
    );
    assert!(run(&mut intercepted, "inventory").contains("stone | 500 g"));
    deep_hearth::persistence::validate_persistable_state(
        &intercepted.registries,
        &intercepted.state,
    )
    .unwrap();

    // Occupying the destination blocks both the resident and the cargo. No
    // teleport or second payment may resolve an obstructed edge.
    for actor in [&mut session, &mut replay] {
        run(actor, "trek e 1 steady");
        until(actor, 585);
        assert_eq!(
            available_den_passage(&actor.registries, &actor.state)
                .unwrap()
                .haul()
                .unwrap()
                .status(),
            DenHaulStatus::Waiting
        );
        run(actor, "trek w 1 steady");
    }
    let first = until(&mut session, 590);
    assert_eq!(first, until(&mut replay, 590));
    assert!(
        first.contains("A scout delivered 500 g under the hauling agreement."),
        "{first}"
    );
    let terms = available_den_passage(&session.registries, &session.state)
        .unwrap()
        .haul()
        .unwrap();
    assert_eq!(terms.status(), DenHaulStatus::Delivered);
    assert_eq!(terms.mass(), Mass::from_milligrams(500_000));
    let scout = available_nearby_kobold_scouts(&session.registries, &session.state)
        .find(|r| r.role() == KoboldRole::Scout)
        .unwrap();
    assert_eq!(scout.position(), VoxelCoord::new(10, 2, 8));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    let delivery_save =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut forged = serde_json::from_slice::<serde_json::Value>(&delivery_save).unwrap();
    forged["state"]["systems"]["kobolds"]["colony"]["den_passage"]["haul"]["mass"] =
        serde_json::to_value(Mass::from_milligrams(1_000_001)).unwrap();
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&session.registries)
            .is_err()
    );
    replay.state = serde_json::from_slice::<LoadedSaveEnvelope>(&delivery_save)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(until(&mut session, 595), until(&mut replay, 595));
    assert_eq!(
        available_den_passage(&session.registries, &session.state)
            .unwrap()
            .haul()
            .unwrap()
            .status(),
        DenHaulStatus::Returned
    );
    for command in ["trek e 1 steady", "wait 20", "inventory"] {
        let report = run(&mut session, command);
        assert_eq!(report, run(&mut replay, command));
        if command == "inventory" {
            assert!(report.contains("stone | 500 g"), "{report}");
        }
    }
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&replay.registries, &replay.state)).unwrap()
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn hungry_den_accepts_real_food_for_a_finite_stand_down() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::kobolds::{available_den_passage, available_nearby_kobold_scouts};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::spatial::VoxelCoord;

    let mut session = super::super::Session::new(24318).unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    for command in [
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "trek e 1 steady",
        "trek s 1 steady",
        "gather 1 1000",
        "wait finish",
        "assemble 56",
        "take 1",
        "empty",
        "trek n 1 steady",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(10, 2, 8)
    );
    assert!(
        session
            .command("offer passage")
            .unwrap_err()
            .contains("does not need a meal")
    );
    let target = 580 * CONTROL_TICKS_PER_SIMULATION_TICK;
    for _ in 0..800 {
        let remaining = target.saturating_sub(session.state.control_tick().value());
        if remaining == 0 {
            break;
        }
        run(&mut session, &format!("wait {}", remaining.min(7200)));
    }
    assert_eq!(session.state.tick().value(), 580);
    let before_refusal =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    assert!(
        session
            .command("offer passage")
            .unwrap_err()
            .contains("Leave a fresh dropped food parcel")
    );
    assert_eq!(
        before_refusal,
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    );
    run(&mut session, "trek s 1 steady");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(10, 2, 9)
    );
    run(&mut session, "select 1");
    assert!(run(&mut session, "drop").contains("Dropped 500 g berries"));
    run(&mut session, "empty");
    run(&mut session, "trek n 1 steady");
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let at = session.state.tick();
    let before_preview =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    assert!(run(&mut session, "parley").contains("Proposed payment: 20 g berries"));
    assert_eq!(
        before_preview,
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
    );
    let accepted = run(&mut session, "offer passage");
    assert!(
        accepted.contains("Agreement accepted: the scout ate 20 g"),
        "{accepted}"
    );
    let terms = available_den_passage(&session.registries, &session.state).unwrap();
    assert_eq!(terms.paid(), Mass::from_milligrams(20_000));
    assert_eq!(terms.expires_at().value(), at.value() + 100);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    assert!(run(&mut session, "look").contains("Den agreement: stand-down"));
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut replay = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut armed = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut armed, "equip 1");
    run(&mut armed, "wait 72");
    assert!(available_den_passage(&armed.registries, &armed.state).is_none());
    deep_hearth::persistence::validate_persistable_state(&armed.registries, &armed.state).unwrap();

    let original = serde_json::from_slice::<serde_json::Value>(&saved).unwrap();
    for (key, value) in [
        (
            "paid",
            serde_json::to_value(Mass::from_milligrams(21_000)).unwrap(),
        ),
        ("source", serde_json::json!(999999)),
        ("accepted_at", serde_json::json!(999999)),
        (
            "before",
            serde_json::to_value(Mass::from_milligrams(1)).unwrap(),
        ),
    ] {
        let mut forged = original.clone();
        forged["state"]["systems"]["kobolds"]["colony"]["den_passage"][key] = value;
        let decoded = serde_json::from_value::<LoadedSaveEnvelope>(forged).unwrap();
        assert!(
            decoded.into_state(&session.registries).is_err(),
            "forged passage {key}"
        );
    }
    // Duplicate payment is rejected; a player may leave the den and travel
    // without the two existing residents starting another raid during the accord.
    assert!(
        session
            .command("offer passage")
            .unwrap_err()
            .contains("already agreed")
    );
    for command in [
        "trek s 1 steady",
        "wait 20",
        "inventory",
        "trek n 1 steady",
        "trek w 1 steady",
        "trek w 1 steady",
    ] {
        let first = run(&mut session, command);
        assert_eq!(first, run(&mut replay, command), "{command}");
        if command == "inventory" {
            assert!(first.contains("berries | 480 g"), "{first}");
        }
        if session.player_position().unwrap() == VoxelCoord::new(8, 2, 8) {
            assert!(
                available_den_passage(&session.registries, &session.state).is_none(),
                "no remote diplomacy status"
            );
        }
    }
    // A weather or survival notice may interrupt a long wait; drive the
    // actual clock rather than assuming that a requested duration elapsed.
    let away_until = (at.value() + 70) * CONTROL_TICKS_PER_SIMULATION_TICK;
    for _ in 0..100 {
        let remaining = away_until.saturating_sub(session.state.control_tick().value());
        if remaining == 0 {
            break;
        }
        let command = format!("wait {}", remaining.min(7200));
        assert_eq!(run(&mut session, &command), run(&mut replay, &command));
    }
    assert_eq!(session.state.control_tick().value(), away_until);
    for command in ["trek e 1 steady", "trek e 1 steady", "look"] {
        assert_eq!(run(&mut session, command), run(&mut replay, command));
    }
    assert!(available_den_passage(&session.registries, &session.state).is_some());
    let residents =
        available_nearby_kobold_scouts(&session.registries, &session.state).collect::<Vec<_>>();
    assert_eq!(residents.len(), 2);
    assert!(
        residents
            .iter()
            .all(|resident| resident.position() == VoxelCoord::new(10, 2, 9))
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    let cancelled = run(&mut replay, "end passage");
    assert!(cancelled.contains("Consumed food is not refunded"));
    assert!(available_den_passage(&replay.registries, &replay.state).is_none());
    let target = terms.expires_at().value() * CONTROL_TICKS_PER_SIMULATION_TICK;
    while session.state.control_tick().value() < target {
        let remaining = target - session.state.control_tick().value();
        run(&mut session, &format!("wait {}", remaining.min(7200)));
    }
    assert!(available_den_passage(&session.registries, &session.state).is_none());
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn player_built_flywheel_and_open_cache_provoke_a_visible_paid_escort() {
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};

    let mut session = super::super::Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "trek e 1 steady",
        "trek e 1 steady",
        "gather 1 2000",
        "wait finish",
        "trek w 1 steady",
        "trek s 1 steady",
        "gather 1 3000",
        "wait finish",
        "craft 9",
        "wait finish",
        "craft 8",
        "wait finish",
        "trek n 1 steady",
        "build-power 5",
        "trek w 1 steady",
        "gather 1 200",
        "wait finish",
        "trek w 1 steady",
        "ground",
        "stash 1 1 500",
        "trek w 1 rugged steady",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let mut escorted = false;
    for _ in 0..100 {
        let (report, _) = session.command("wait 7200").unwrap();
        if report.contains("escorting") {
            assert!(
                report.contains("A scout took 40 g from an exposed local cache."),
                "{report}"
            );
            assert!(
                report.contains("Visible scout 1 east, 1 up at (8,2,8)"),
                "{report}"
            );
            assert!(
                report
                    .contains("Visible watchman 2 east, 1 up at (9,2,8); small stature, escorting"),
                "{report}"
            );
            escorted = true;
            break;
        }
    }
    assert!(
        escorted,
        "a real generated opening must permit a paid raid escort"
    );
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let mut replay = super::super::Session {
        registries: deep_hearth::build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for command in [
        "trek e 1 rugged steady",
        "wait 10",
        "inventory",
        "storage",
        "wait 360",
    ] {
        let first = session.command(command).unwrap();
        let second = replay.command(command).unwrap();
        assert_eq!(first, second, "{command}");
        if command == "inventory" {
            assert!(first.0.contains("stone | 540 g"), "{}", first.0);
        }
        if command == "storage" {
            assert!(first.0.contains("stone | 40 g"), "{}", first.0);
        }
    }
    let mut warned = false;
    for _ in 0..4 {
        let first = session.command("wait 360").unwrap();
        assert_eq!(first, replay.command("wait 360").unwrap());
        if first
            .0
            .contains("A watchman signaled its scout to withdraw.")
        {
            warned = true;
            break;
        }
    }
    assert!(warned, "the nearby escort must visibly warn its scout");
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap(),
        serde_json::to_vec(&SaveEnvelope::new(&replay.registries, &replay.state)).unwrap()
    );
}

#[test]
fn player_made_kobold_pry_worksite_is_visible_and_recoverable() {
    use deep_hearth::kobolds::{KoboldPryHeadKind, available_nearby_kobold_scrap_lever};
    use deep_hearth::persistence::SaveEnvelope;

    let mut session = super::super::Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "trek e 1 steady",
        "trek e 1 steady",
        "gather 1 2000",
        "wait finish",
        "trek w 1 steady",
        "trek s 1 steady",
        "gather 1 2000",
        "wait finish",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "trek w 1 steady",
        "trek n 1 steady",
        "select 6",
        "drop",
        "select 4",
        "drop",
        "empty",
        "trek w 1 steady",
        "trek w 1 rugged steady",
        "build-fire",
    ] {
        session.command(command).unwrap();
    }
    for _ in 0..7 {
        session.command("wait 7200").unwrap();
    }
    let (before, _) = session.command("look").unwrap();
    assert!(!before.contains("Visible kobold worksite:"), "{before}");

    session.command("wait 7200").unwrap();
    let (distant, _) = session.command("look").unwrap();
    assert!(
        distant.contains("Distant visible resource: wood handle 3 east"),
        "{distant}"
    );
    assert!(!distant.contains("Visible kobold worksite:"), "{distant}");
    session.command("trek e 1 rugged steady").unwrap();
    let lever = available_nearby_kobold_scrap_lever(&session.registries, &session.state)
        .expect("the scout must have physically staged both player-made components");
    assert_eq!(lever.kind(), KoboldPryHeadKind::StoneWedge);
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let (report, _) = session.command("look").unwrap();
    assert!(
        report.contains("Visible kobold worksite: stone-wedge pry lever 2 east at (10,2,8)"),
        "{report}"
    );
    assert!(report.contains("recovering either interrupts this arrangement"));
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap(),
        saved
    );

    for command in [
        "trek e 1 rugged steady",
        "trek e 1 rugged steady",
        "wait 10",
    ] {
        session.command(command).unwrap();
    }
    let (inventory, _) = session.command("inventory").unwrap();
    assert!(inventory.contains("wood handle | 200 g"), "{inventory}");
    assert!(inventory.contains("stone chips | 200 g"), "{inventory}");
    assert!(available_nearby_kobold_scrap_lever(&session.registries, &session.state).is_none());
    let (report, _) = session.command("look").unwrap();
    assert!(!report.contains("Visible kobold worksite:"), "{report}");
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn visible_scout_shove_feedback_exposes_unsteady_footing_and_retreat() {
    let mut session = super::super::Session::new(24318).unwrap();
    for command in [
        "trek e 1 steady",
        "gather 1 500",
        "wait finish",
        "select 1",
        "drop",
        "empty",
        "trek w 1 steady",
        "trek w 1 rugged steady",
        "wait 7200",
        "wait 7200",
        "wait 7200",
        "trek e 1 rugged steady",
    ] {
        session.command(command).unwrap();
    }
    let (before, _) = session.command("look").unwrap();
    assert!(
        before.contains("Visible scout 1 east at (9,2,8); small stature"),
        "{before}"
    );
    assert!(!before.contains("unsteady"), "{before}");
    let (contact, _) = session.command("shove e").unwrap();
    assert!(contact.contains("Shove startled a resident"), "{contact}");
    let (after, _) = session.command("look").unwrap();
    assert!(
        after.contains("Visible scout 1 east at (9,2,8); small stature, wary, unsteady"),
        "{after}"
    );
    let (retreat, _) = session.command("wait 360").unwrap();
    assert!(retreat.contains("A scout retreated"), "{retreat}");
    assert!(retreat.contains("scout hurried footprints"), "{retreat}");
}

#[test]
fn empty_acquisition_catalogs_reuse_visible_landmarks_without_remote_access() {
    let mut session = super::super::Session::new(24318).unwrap();
    let before = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &session.registries,
        &session.state,
    ))
    .unwrap();
    let (look, _) = session.command("look").unwrap();
    let (gather, _) = session.command("gather").unwrap();
    let (drink, _) = session.command("drink").unwrap();
    let (eat, _) = session.command("eat").unwrap();
    let (water, _) = session.command("water").unwrap();
    let (jar, _) = session.command("jar").unwrap();
    let (recipes, _) = session.command("recipes find jar").unwrap();
    let (storage, _) = session.command("storage").unwrap();

    assert_eq!(water, jar);
    assert!(jar.contains("jar create: 1600 g"));
    assert!(jar.contains("recipes find clay crock"));
    assert!(recipes.contains("ceramic water jar (jar create)"));
    assert!(recipes.contains("Requires 1600 g fired ceramic provisions crock body"));
    assert!(storage.contains("ground: designate 10000 g open solid storage"));
    assert!(storage.contains("no enclosure or preservation bonus) | ready"));
    assert!(drink.contains("rain collection under open sky"));

    assert!(gather.contains("No gatherable source at your current location."));
    assert!(gather.contains("berries 1 east at (9,2,8)"), "{gather}");
    assert!(gather.contains("(approach with 'trek toward 9 2 8')"));
    assert!(gather.contains("trek DIRECTION CELLS [rugged] find NAME"));
    assert!(gather.contains("trek DIRECTION CELLS [rugged] steady"));
    assert!(!gather.contains("Gather here (gather N"));
    assert!(drink.contains("No drinkable source at your current location."));
    assert!(
        drink.contains("Visible water 1 east, 1 south at (9,2,9)"),
        "{drink}"
    );
    assert!(drink.contains("trek DIRECTION CELLS [rugged] water"));
    assert!(drink.contains("(approach with 'trek toward 9 2 9')"));
    assert!(drink.contains("trek DIRECTION CELLS [rugged] steady"));
    assert!(!drink.contains("mL available"), "{drink}");
    assert!(eat.contains("No carried or local stored food"), "{eat}");
    assert!(
        eat.contains("Visible food-type resource: berries 1 east at (9,2,8)"),
        "{eat}"
    );
    assert!(
        eat.contains("Visible food-type resource: wild nuts 2 east at (10,2,8)"),
        "{eat}"
    );
    assert!(
        eat.contains("trek DIRECTION CELLS [rugged] forage"),
        "{eat}"
    );
    assert!(eat.contains("trek DIRECTION CELLS [rugged] steady"));
    assert!(eat.contains("(approach with 'trek toward 10 2 8')"));
    assert!(
        !eat.contains("timber log") && !eat.contains("g available"),
        "{eat}"
    );
    assert!(look.contains("berries 1 east at (9,2,8)"));
    assert!(look.contains("Visible water 1 east, 1 south at (9,2,9)"));
    assert_eq!(
        before,
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    );
}

#[test]
fn missing_campfire_construction_material_uses_visible_landmarks() {
    let mut session = super::super::Session::new_natural_in_habitat(
        1_837_596_006,
        Some(deep_hearth::world::HabitatKind::DryScrub),
    )
    .unwrap();
    let before = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &session.registries,
        &session.state,
    ))
    .unwrap();
    let (fire, _) = session.command("fire").unwrap();
    assert!(fire.contains("need 1000 g stone"), "{fire}");
    assert!(
        fire.contains(
            "Visible campfire construction material: stone 19 south, 2 down at (161,4,165)"
        ),
        "{fire}"
    );
    assert!(
        fire.contains("trek DIRECTION CELLS [rugged] find stone"),
        "{fire}"
    );
    assert!(fire.contains("trek DIRECTION CELLS [rugged] steady"));
    assert!(
        !fire.contains("Visible campfire construction material: timber log"),
        "{fire}"
    );
    assert_eq!(
        before,
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    );
}

#[test]
fn empty_fire_catalog_points_to_a_visible_previously_built_fire() {
    let mut session = super::super::Session::new_natural(4_425_386_397_966_986_590).unwrap();
    for command in [
        "trek e 9 rugged forage",
        "trek n 5 rugged forage",
        "gather 1 max repeat 3",
        "trek w 10 rugged find stone",
        "trek n 3 rugged find stone",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "trek s 1 rugged steady",
    ] {
        session.command(command).unwrap();
    }
    let (fire, _) = session.command("fire").unwrap();
    assert!(fire.contains("(none at your current location)"), "{fire}");
    assert!(
        fire.contains("Visible stone-ring campfire 1 north at (209,4,-127)"),
        "{fire}"
    );
    assert!(!fire.contains("MJ stored /"), "{fire}");
    assert!(fire.contains("stand there to inspect or fuel"), "{fire}");
    assert!(fire.contains("(approach with 'trek toward 209 4 -127')"));
}

#[test]
fn unfueled_natural_campfire_catalog_reveals_only_visible_fuel_landmarks() {
    let mut session = super::super::Session::new_natural(11_349_078_041_404_463_866).unwrap();
    for command in [
        "trek e 14 rugged steady",
        "trek n 10 rugged steady",
        "gather 1 2000",
        "wait finish",
        "build-fire",
    ] {
        session.command(command).unwrap();
    }
    let before = serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
        &session.registries,
        &session.state,
    ))
    .unwrap();
    let (look, _) = session.command("look").unwrap();
    let (fire, _) = session.command("fire").unwrap();
    assert!(
        look.contains("timber log 16 west, 1 down at (-349,-8,-143)"),
        "{look}"
    );
    assert!(fire.contains("0.000 MJ stored"), "{fire}");
    assert!(
        fire.contains("Visible campfire fuel: timber log 16 west, 1 down at (-349,-8,-143)"),
        "{fire}"
    );
    assert!(!fire.contains("Visible campfire fuel: stone"), "{fire}");
    assert!(
        fire.contains("trek DIRECTION CELLS [rugged] find timber log"),
        "{fire}"
    );
    assert!(fire.contains("'gear find adze'"), "{fire}");
    assert_eq!(
        before,
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    );
}

#[test]
fn rugged_natural_start_exposes_local_footing_without_inventing_a_route() {
    use deep_hearth::logistics::project_player_standing_space;
    use deep_hearth::world::HabitatKind;

    let mut session = super::super::Session::new_natural_in_habitat(
        7_405_532_088_482_206_663,
        Some(HabitatKind::DampGrove),
    )
    .unwrap();
    let initial = session.player_position().unwrap();
    let readout = super::look(&session.registries, &session.state, None);
    assert!(
        readout.contains("Nearby footing (not a guaranteed route): N ")
            && readout.contains(" | E ")
            && readout.contains(" | S ")
            && readout.contains(" | W "),
        "the hillside must describe all four immediate choices: {readout}"
    );
    assert_eq!(
        super::adjacent_footing(&session.registries, &session.state, 0, 1),
        "level",
        "a generated level exit should be recognizable to the player"
    );
    assert!(project_player_standing_space(
        &session.registries,
        &session.state,
        deep_hearth::spatial::VoxelCoord::new(initial.x(), initial.y(), initial.z() + 1),
    ));
    let (movement, _) = session.command("s 240").unwrap();
    assert_eq!(
        session.player_position().unwrap().z(),
        initial.z() + 1,
        "{movement}"
    );
}

#[test]
fn cold_forecast_warns_when_weather_can_change_before_or_at_the_estimated_warning() {
    use deep_hearth::core::time::TickSpan;

    let until_front = Some(TickSpan::new(20));
    assert_eq!(
        super::weather_forecast_notice(Some(TickSpan::new(21)), until_front),
        "; weather may change in 1m 12s here (reassess then or after moving)"
    );
    assert_eq!(
        super::weather_forecast_notice(Some(TickSpan::new(20)), until_front),
        "; weather may change in 1m 12s here (reassess then or after moving)",
        "a new weather front changes the cooling rate on its first tick"
    );
    assert_eq!(
        super::weather_forecast_notice(None, until_front),
        "; weather may change in 1m 12s here (reassess then or after moving)"
    );
    assert_eq!(
        super::weather_forecast_notice(Some(TickSpan::new(19)), until_front),
        "",
        "a warning before the front does not need a conditional-weather caveat"
    );
    assert_eq!(
        super::weather_forecast_notice(Some(TickSpan::new(21)), None),
        ""
    );
}

#[test]
fn cold_forecast_in_play_uses_the_survival_owners_weather_horizon() {
    use deep_hearth::survival::assess_player_unheated_comfort_runway;

    let session = super::super::Session::new(24318).unwrap();
    let forecast =
        assess_player_unheated_comfort_runway(&session.registries, &session.state).unwrap();
    let rendered = super::look(&session.registries, &session.state, None);
    assert!(
        rendered.contains(&format!(
            "At rest without local heat, cold warning {}",
            super::runway_forecast(forecast.current())
        )),
        "{rendered}"
    );
    let notice = super::weather_forecast_notice(forecast.current(), forecast.weather_changes_in());
    assert!(
        rendered.contains(&format!("cover: {:?}{notice}", forecast.overhead_cover())),
        "the visible forecast must use the authoritative weather horizon: {rendered}"
    );
    assert!(
        rendered.contains("Inspect 'fire' for local campfire construction and fuel choices."),
        "{rendered}"
    );
}

#[test]
fn repeated_patrol_impressions_are_collapsed_without_erasing_distinct_routes() {
    let grouped = super::group_track_descriptions([
        "scout footprints at (0,-3,8), heading 1 east".to_owned(),
        "scout hurried footprints at (0,-3,9), heading 1 north".to_owned(),
        "scout footprints at (0,-3,8), heading 1 east".to_owned(),
        "scout footprints at (1,-3,8), heading 1 west".to_owned(),
        "scout footprints at (0,-3,8), heading 1 east".to_owned(),
    ]);
    assert_eq!(
        grouped,
        vec![
            ("scout footprints at (0,-3,8), heading 1 east".to_owned(), 3),
            (
                "scout hurried footprints at (0,-3,9), heading 1 north".to_owned(),
                1
            ),
            ("scout footprints at (1,-3,8), heading 1 west".to_owned(), 1),
        ]
    );
}

#[test]
fn condition_report_matches_survival_owner_reserve_percentages() {
    use deep_hearth::survival::assess_survival;

    let session = super::super::Session::new(24318).unwrap();
    let assessment = assess_survival(&session.registries, &session.state).unwrap();
    let (food_percent, water_percent) = assessment.reserve_percentages(&session.registries);
    let condition = super::status(&session.registries, &session.state);
    assert!(
        condition.contains(&format!(
            "food reserve {}%, hydration {}%",
            food_percent, water_percent
        )),
        "{condition}"
    );
}

#[test]
fn pointed_inspection_identifies_tree_selected_by_primary_break() {
    use deep_hearth::content::BLOCK_STATE_STONE;
    use deep_hearth::logistics::project_player_standing_space;
    use deep_hearth::player::validate_admit_player;
    use deep_hearth::simulation::{
        PlayerDirectControlInput, PrimaryActionOutcome, PrimaryControlIntent,
        advance_control_tick_with_direct_input,
    };
    use deep_hearth::spatial::{ViewDirection, VoxelCoord};
    use deep_hearth::world::{
        ChunkCoord, TreeFellingStartError, WorldGenerationSeed, validate_generate_chunk,
    };
    use deep_hearth::{AppState, build_registries};

    let registries = build_registries();
    let (mut state, root, position) = (1..500)
        .find_map(|seed| {
            let mut state = AppState::new();
            validate_generate_chunk(
                &registries,
                &state,
                WorldGenerationSeed::new(seed),
                ChunkCoord::new(0, 0),
                BLOCK_STATE_STONE,
            )
            .ok()?
            .commit(&mut state)
            .ok()?;
            let root = state.world().trees().next()?.root();
            let position = VoxelCoord::new(root.x() - 1, root.y(), root.z());
            project_player_standing_space(&registries, &state, position)
                .then_some((state, root, position))
        })
        .expect("seeded tree with clear adjacent standing space");
    validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let aim = ViewDirection::new(1_000_000, 0, 0).unwrap();
    let readout = super::look(&registries, &state, Some(aim));
    assert!(
        readout.contains(&format!(
            "Break target: standing tree at {}",
            super::pos(root)
        )),
        "{readout}"
    );
    assert!(
        !readout.contains("No targetable block within reach"),
        "{readout}"
    );
    assert!(readout.contains("Felling unavailable:"), "{readout}");
    assert!(readout.contains("gear find adze"), "{readout}");
    let outcome = advance_control_tick_with_direct_input(
        &registries,
        &mut state,
        PlayerDirectControlInput::NEUTRAL.with_primary(PrimaryControlIntent::break_target(aim)),
    )
    .unwrap();
    assert_eq!(
        outcome.primary_action(),
        Some(&PrimaryActionOutcome::TreeFellingRejected(
            TreeFellingStartError::NoActiveChoppingTool
        ))
    );
}

#[test]
fn shelter_preview_uses_the_same_standing_clearance_and_grounding_as_player_motion() {
    use deep_hearth::logistics::project_player_standing_space;
    use deep_hearth::world::BlockStateId;

    let session = super::super::Session::new(24318).unwrap();
    let root = session
        .state
        .world()
        .trees()
        .next()
        .expect("generated opening has a living tree")
        .root();
    assert_eq!(
        session.state.world().block_at(root),
        Some(BlockStateId::AIR)
    );
    assert!(session.state.world().tree_trunk_at(root).is_some());
    assert!(
        !project_player_standing_space(&session.registries, &session.state, root),
        "air terrain cannot turn an embodied living trunk into open shelter space"
    );
    let player = session.player_position().unwrap();
    assert!(project_player_standing_space(
        &session.registries,
        &session.state,
        player
    ));
    let unsupported = deep_hearth::spatial::VoxelCoord::new(player.x(), player.y() + 3, player.z());
    assert!(
        !project_player_standing_space(&session.registries, &session.state, unsupported),
        "empty air above an otherwise valid standing spot has no standing support"
    );
}

#[test]
fn hand_status_uses_one_inventory_projection_for_label_and_carried_presence() {
    use deep_hearth::content::{FORM_FOOD, MATERIAL_BERRIES};
    use deep_hearth::logistics::PlayerActiveSelection;
    use deep_hearth::material::CommodityKey;

    let session = super::super::Session::new(24318).unwrap();
    let selected = Some(PlayerActiveSelection::material(CommodityKey::new(
        MATERIAL_BERRIES,
        FORM_FOOD,
    )));
    let (label, carried) =
        super::actor_inventory::hand_status(&session.registries, &session.state, selected);
    assert!(!carried);
    assert!(label.ends_with("(none carried)"), "{label}");
    assert_eq!(
        super::hand_label(&session.registries, &session.state, selected),
        label
    );
    assert_eq!(
        super::actor_inventory::hand_status(&session.registries, &session.state, None),
        ("empty".to_owned(), false)
    );
}

#[test]
fn celsius_safety_labels_retain_sign_and_millidegrees_at_the_limit() {
    use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
    use deep_hearth::core::quantity::Temperature;
    use deep_hearth::material::CommodityKey;

    for (millikelvin, expected) in [
        (0, "-273.15"),
        (272_151, "-0.999"),
        (273_149, "-0.001"),
        (273_150, "0"),
        (273_151, "0.001"),
        (293_150, "20"),
        (333_150, "60"),
        (333_151, "60.001"),
    ] {
        assert_eq!(
            super::celsius(Temperature::from_millikelvin(millikelvin)),
            expected
        );
    }

    let session = super::super::Session::new(24318).unwrap();
    let unsafe_message = super::unsafe_handling_material(
        &session.registries,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Temperature::from_millikelvin(333_151),
        Temperature::from_millikelvin(333_150),
        "construction",
    );
    assert_eq!(
        unsafe_message,
        "timber log is too hot for construction (60.001 C; maximum 60 C)"
    );
}

#[test]
fn gathering_suggestion_respects_unreserved_capacity_and_matches_action() {
    use deep_hearth::surface::player_surface_gathering_options;

    let mut session = super::super::Session::new(24318).unwrap();
    for command in ["e 20", "wait 10"] {
        session.command(command).unwrap();
    }
    let options = player_surface_gathering_options(&session.registries, &session.state).unwrap();
    let option = options[0];
    let carrying = session
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let headroom = session
        .state
        .inventory()
        .get_stockpile(carrying)
        .unwrap()
        .available_capacity();
    let expected = option
        .source_mass()
        .min(option.maximum_batch_mass())
        .min(option.direct_batch_mass())
        .min(headroom);
    assert_eq!(option.suggested_mass_at(&session.state), expected);
    let catalog = super::gather_options(&session.registries, &session.state, &options);
    assert!(
        catalog.contains(&format!("default {} g", super::grams(expected))),
        "{catalog}"
    );
    let limit = option.maximum_mass_at(&session.state);
    assert!(
        catalog.contains(&format!("batch limit {} g", super::grams(limit))),
        "{catalog}"
    );
    let excessive = deep_hearth::core::quantity::Mass::from_milligrams(limit.milligrams() + 1);
    let before_tick = session.state.control_tick();
    let rejected = session
        .command(&format!("gather 1 {}", super::grams(excessive)))
        .unwrap_err();
    assert!(rejected.contains(&format!("at most {} g", super::grams(limit))));
    assert_eq!(session.state.control_tick(), before_tick);
    assert!(session.state.player_work().active().is_none());
    let (started, _) = session.command("gather 1").unwrap();
    assert!(
        started.contains(&format!("Gathering started: {} g", super::grams(expected))),
        "{started}"
    );
}

#[test]
fn inventory_hotbar_uses_one_carried_projection_and_reports_temperature_and_freshness() {
    use deep_hearth::logistics::{PlayerActiveSelection, project_player_inventory};

    let mut session = super::super::Session::new(24318).unwrap();
    for command in ["e 20", "wait 10", "gather 1 0.125", "wait work", "select 1"] {
        session.command(command).unwrap();
    }
    let projection = project_player_inventory(&session.registries, &session.state).unwrap();
    let stack = &projection.carried().stacks()[0];
    let selected = Some(PlayerActiveSelection::material(stack.commodity()));
    assert_eq!(
        super::actor_inventory::hand_status_with_carried(
            &session.registries,
            &session.state,
            selected,
            Some(projection.carried()),
        ),
        super::actor_inventory::hand_status(&session.registries, &session.state, selected)
    );
    let inventory = super::inventory(&session.registries, &session.state).unwrap();
    assert!(inventory.contains("slot 1: berries"), "{inventory}");
    assert!(
        inventory.contains(&format!(
            "berries | 0.125 g | {} C",
            super::celsius(stack.temperature())
        )),
        "{inventory}"
    );
    let freshness = deep_hearth::survival::assess_food_stack_freshness(
        &session.registries,
        &session.state,
        stack,
    )
    .unwrap();
    let deep_hearth::survival::FoodFreshness::Fresh { remaining, .. } = freshness else {
        panic!("newly gathered wild berries must be fresh");
    };
    assert!(
        inventory.contains(&format!(
            " | fresh; estimated spoilage in {}",
            super::runway_label(Some(remaining.value()))
        )),
        "{inventory}"
    );
}

#[test]
fn loose_and_stored_food_share_the_same_spoilage_labels() {
    use deep_hearth::core::time::TickSpan;
    use deep_hearth::survival::FoodFreshness;

    assert_eq!(
        super::freshness_label(FoodFreshness::Fresh {
            age: TickSpan::ZERO,
            remaining: TickSpan::new(162),
        }),
        "fresh; estimated spoilage in 9m 44s"
    );
    assert_eq!(
        super::freshness_label(FoodFreshness::Spoiled {
            age: TickSpan::new(163),
        }),
        "spoiled"
    );
}

#[test]
fn storage_catalog_names_missing_construction_material_instead_of_private_identifiers() {
    let session = super::super::Session::new(24318).unwrap();
    let text = super::super::storage::catalog(&session.registries, &session.state, true).unwrap();
    assert!(
        text.contains("rough timber field box | 10000 g capacity | blocked: need 1600 g rough timber field box body (0 g available in selected source)"),
        "{text}"
    );
    assert!(!text.contains("commodity 65558"), "{text}");
    assert!(!text.contains("stockpile 1 has 0 mg"), "{text}");
    assert!(
        text.contains("2.5x remaining fresh-food lifetime"),
        "{text}"
    );
    assert!(text.contains("4x remaining fresh-food lifetime"), "{text}");
    assert!(text.contains("existing food age is retained"), "{text}");
}

#[test]
fn generated_opening_describes_real_weather_and_scent_without_debug_types() {
    let session = super::super::Session::new(24318).unwrap();
    let text = super::look(&session.registries, &session.state, None);
    assert!(
        text.contains("Weather: Spring Morning, 13 C, breeze toward east"),
        "{text}"
    );
    assert!(
        text.contains("Scent: distinct sweet fruit (no exact location)"),
        "{text}"
    );
    assert!(
        text.contains("Scent: distinct wild nuts (no exact location)"),
        "{text}"
    );
    assert!(!text.contains("Some("), "{text}");
    assert!(!text.contains("SweetFruit"), "{text}");
}

#[test]
fn campfire_without_stone_reports_a_real_material_shortfall() {
    let session = super::super::Session::new(24318).unwrap();
    let text = super::super::fire::catalog(&session.registries, &session.state).unwrap();
    assert!(
        text.contains("blocked: need 1000 g stone (0 g available in selected source)"),
        "{text}"
    );
    assert!(!text.contains("commodity 589826"), "{text}");
    assert!(text.contains("Once built, the campfire accepts"), "{text}");
    assert!(text.contains("g timber log per charge"), "{text}");
    assert!(text.contains("g wood chips per charge"), "{text}");
}

#[test]
fn built_fire_is_reported_from_its_real_warmth_radius_without_remote_fuel_access() {
    let mut session = super::super::Session::new(24318).unwrap();
    // Follow the real player route: collect a stone ring and timber fuel.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "build-fire",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 1000",
        "wait work",
        "n 20",
        "wait 10",
        "e 20",
        "wait 10",
        "feed-fire 1 1",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command} failed: {error}"));
    }
    let stored = session
        .state
        .available_local_energy_stores()
        .next()
        .expect("the constructed fire must remain at the player's position")
        .stored();
    assert_eq!(stored, deep_hearth::content::CAMPFIRE_FUEL_THERMAL_ENERGY);
    let charge = super::super::fire::energy_label(stored);
    let local = super::status(&session.registries, &session.state);
    let projected = deep_hearth::energy::passive_dissipation_ticks_until_empty(
        &session.registries,
        deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE,
        stored,
    )
    .unwrap()
    .unwrap();
    assert!(
        local.contains(&format!(
            "passive burn remaining ~{}",
            super::runway_label(Some(projected.value()))
        )),
        "{local}"
    );
    assert!(
        local.contains(&format!(
            "Local warmth: stone-ring campfire | {charge} stored"
        )),
        "{local}"
    );
    for command in ["w 20", "wait 10"] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command} failed: {error}"));
    }
    let adjacent = super::status(&session.registries, &session.state);
    assert!(
        adjacent.contains(&format!(
            "Adjacent warmth: stone-ring campfire at (11,2,8) | {charge} stored"
        )),
        "{adjacent}"
    );
    assert!(!adjacent.contains("Local warmth:"), "{adjacent}");
    let sight = super::look(&session.registries, &session.state, None);
    assert!(
        sight.contains("Visible stone-ring campfire")
            && sight.contains("at (11,2,8) | lit (stand there to inspect or fuel)"),
        "{sight}"
    );
    let remote_fire = super::super::fire::catalog(&session.registries, &session.state).unwrap();
    assert!(
        remote_fire.contains("(none at your current location)"),
        "{remote_fire}"
    );
}

#[test]
fn natural_base_assets_remain_discoverable_without_remote_access() {
    use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use deep_hearth::world::HabitatKind;

    let mut session = super::super::Session::new_natural_in_habitat(
        3_487_037_793_321_849_878,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    let run = |session: &mut super::super::Session, command: &str| {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"))
            .0
    };
    for command in [
        "trek n 9 rugged steady",
        "trek w 1 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "trek e 5 rugged steady",
        "trek n 5 rugged steady",
        "descend n",
        "trek n 3 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 6",
        "build-fire",
        "feed-fire 1 3",
        "craft 14 2",
        "wait finish",
        "craft 27",
        "wait finish",
        "place-store 5",
        "stash 1 stone 1000",
    ] {
        run(&mut session, command);
    }
    let camp = session.player_position().unwrap();
    let local = run(&mut session, "look");
    assert!(local.contains("Placed knapped stone pick here (use 'gear')"));
    assert!(local.contains("Placed rough timber field box here (use 'storage')"));
    run(&mut session, "trek e 2 rugged steady");
    let remote = run(&mut session, "look");
    for name in ["knapped stone pick", "rough timber field box"] {
        assert!(
            remote.contains(&format!("Visible {name} 2 west at (-102,-1,-356)")),
            "{remote}"
        );
    }
    assert!(!remote.contains("1000 g stone"), "{remote}");
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    assert!(session.command("take 1").is_err());
    assert!(session.command("withdraw 1 1 1000").is_err());
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap(),
        saved
    );
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(run(&mut session, "look"), remote);
    run(&mut session, "trek w 2 rugged steady");
    assert_eq!(session.player_position().unwrap(), camp);
    assert!(run(&mut session, "withdraw 1 1 1000").contains("1000 g stone"));
    assert!(run(&mut session, "take 1").contains("Picked up knapped stone pick"));
    assert!(!run(&mut session, "look").contains("Placed knapped stone pick"));
}

#[test]
fn exact_gram_labels_retain_milligrams_without_trailing_zeros() {
    use deep_hearth::core::quantity::Mass;

    for (milligrams, expected) in [
        (0, "0"),
        (32_500, "32.5"),
        (17_500, "17.5"),
        (1, "0.001"),
        (12_040, "12.04"),
        (1_000_000, "1000"),
    ] {
        assert_eq!(super::grams(Mass::from_milligrams(milligrams)), expected);
    }
}

#[test]
fn survival_runways_use_elapsed_time_instead_of_internal_tick_counts() {
    assert_eq!(super::runway_label(Some(0)), "now");
    assert_eq!(super::runway_label(Some(1)), "4s");
    assert_eq!(super::runway_label(Some(162)), "9m 44s");
    assert_eq!(super::runway_label(Some(1_000)), "1h 0m");
    assert_eq!(super::runway_label(None), "not projected");
}

#[test]
fn runway_forecasts_distinguish_future_current_and_unprojected_warnings() {
    use deep_hearth::core::time::TickSpan;

    assert_eq!(super::runway_forecast(Some(TickSpan::new(20))), "in 1m 12s");
    assert_eq!(super::runway_forecast(Some(TickSpan::new(0))), "now");
    assert_eq!(super::runway_forecast(None), "not projected");
}
