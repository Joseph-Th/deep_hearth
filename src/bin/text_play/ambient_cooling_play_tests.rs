//! End-to-end passive pottery cooling with no cooling-bed construction.

use super::*;
use deep_hearth::energy::calculate_explicit_energy_accounting;
use deep_hearth::inventory::project_player_ambient_solid_cooling;
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::thermal::calculate_material_thermal_energy;

#[test]
fn natural_cooling_and_energy_watches_stop_at_real_boundaries() {
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::world::HabitatKind;

    // Replayed from actual unprovisioned damp-grove play. No cooling bed.
    let mut session = Session::new_natural_in_habitat(24318, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek s 6 rugged steady",
        "trek e 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek s 1 rugged steady",
        "trek w 1 rugged steady",
        "gather 1 max",
        "wait finish",
        "build-fire",
        "feed-fire 1 2",
        "trek w 12 rugged steady",
        "trek s 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "begin craft 61 3",
        "wait finish",
        "begin craft 101",
        "wait finish",
        "trek e 12 rugged steady",
        "trek n 2 rugged steady",
        "trek e 2 rugged steady",
        "trek n 1 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek n 8 rugged steady",
        "trek e 2 rugged steady",
        "trek n 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "begin craft 14",
        "wait finish",
        "assemble 61",
        "build-heat 16",
        "ground",
    ] {
        primitive_command(&mut session, command);
    }
    let before_fill = snapshot(&session);
    let mut filled = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_fill)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_fill)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = primitive_command(&mut filled, "feed-heat 1 2 fill");
    assert!(
        receipt.contains("heat store is full; 2000 g burned in 2 charges"),
        "{receipt}"
    );
    primitive_command(&mut manual, "feed-heat 1 2 1000");
    primitive_command(&mut manual, "feed-heat 1 2 1000");
    assert_eq!(snapshot(&filled), snapshot(&manual));
    assert!(primitive_command(&mut filled, "feed-heat 1 2 fill").contains("0 g burned"));
    assert_eq!(snapshot(&filled), snapshot(&manual));
    for command in [
        "feed-heat 1 2",
        "begin heat 102 auto 1 1 to 1",
        "wait finish",
        "build-fire",
        "feed-fire 1 2 50",
    ] {
        primitive_command(&mut session, command);
    }
    let ground = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .local_containers()[0]
        .stockpile();
    let fire = project_player_nearby_warmth_sources(&session.registries, &session.state)
        .into_iter()
        .find(|source| source.definition() == deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE)
        .unwrap();
    let expires = session.state.tick().value()
        + passive_dissipation_ticks_until_empty(
            &session.registries,
            fire.definition(),
            fire.stored(),
        )
        .unwrap()
        .unwrap()
        .value();
    let kiln = session
        .state
        .available_local_energy_stores()
        .find(|record| record.id() != fire.store())
        .unwrap()
        .id();
    let checkpoint = snapshot(&session);
    let restore = |bytes: &[u8]| {
        let registries = build_registries();
        let state = serde_json::from_slice::<LoadedSaveEnvelope>(bytes)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        Session {
            registries,
            state,
            seed: None,
        }
    };
    let cooling = "wait cool 1";
    let empty_kiln = format!("wait empty {}", kiln.value());
    let empty_fire = format!("wait empty {}", fire.store().value());
    for (command, expected) in [
        (
            cooling,
            "Cooling watch interrupted before the handling limit.",
        ),
        (
            empty_kiln.as_str(),
            "Energy watch interrupted before emptying.",
        ),
        (empty_fire.as_str(), "Selected energy store is now empty"),
    ] {
        let mut branch = restore(&checkpoint);
        let mut replay = restore(&checkpoint);
        let receipt = primitive_command(&mut branch, command);
        assert!(receipt.contains(expected), "{receipt}");
        assert!(
            receipt.contains("a nearby fire stopped providing warmth"),
            "{receipt}"
        );
        assert!(!receipt.contains("Warnings: cold exposure"), "{receipt}");
        assert_eq!(branch.state.tick().value(), expires);
        assert!(
            branch
                .state
                .energy()
                .get_store(fire.store())
                .unwrap()
                .stored()
                .is_zero()
        );
        assert!(
            !branch
                .state
                .energy()
                .get_store(kiln)
                .unwrap()
                .stored()
                .is_zero()
        );
        assert_eq!(receipt, primitive_command(&mut replay, command));
        assert_eq!(snapshot(&branch), snapshot(&replay));
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    // With sufficient real fuel, one hour is the limit even though the
    // hottest solid still needs more cooling. Re-arm until the real threshold.
    primitive_command(&mut session, cooling);
    // The workshop now radiates its own finite warmth. Keep both emitters
    // charged for the hour-limit branch, rather than ignoring its expiry.
    primitive_command(&mut session, "feed-heat 1 2");
    primitive_command(&mut session, "feed-fire 1 2");
    primitive_command(&mut session, "feed-fire 1 2");
    let before = session.state.control_tick().value();
    let receipt = primitive_command(&mut session, cooling);
    assert!(
        receipt.contains("Cooling watch reached its one-hour limit."),
        "{receipt}"
    );
    assert_eq!(
        session.state.control_tick().value() - before,
        crate::text_play::activity::COMPLETION_WAIT_LIMIT
    );
    let before = snapshot(&session);
    let mut replay = restore(&before);
    let receipt = primitive_command(&mut session, cooling);
    assert!(
        receipt.contains("within hand-handling temperature limit"),
        "{receipt}"
    );
    assert_eq!(receipt, primitive_command(&mut replay, cooling));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(
        project_player_ambient_solid_cooling(&session.registries, &session.state, ground)
            .unwrap()
            .handling_horizon()
            .unwrap()
            .is_zero()
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    primitive_command(&mut session, "jar create from 1");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    verify_work_alignment_beside_rain_collector(&mut session);
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

/// A newly available source deserves attention, but a continuously filling
/// already-observed jar must not obstruct work at every subsequent boundary.
fn verify_work_alignment_beside_rain_collector(session: &mut Session) {
    primitive_command(session, "jar collect 1");
    let jar = session
        .state
        .available_local_fluid_stores()
        .find(|store| store.is_water_jar())
        .unwrap()
        .id();
    primitive_command(session, "wait 1");
    let first = primitive_command(session, "begin craft 7");
    assert!(
        first.contains("Drinkable water at your position has changed"),
        "{first}"
    );
    assert!(first.contains("Begin interrupted"), "{first}");
    assert!(session.state.player_work().active().is_none());
    let first_volume = session
        .state
        .fluid()
        .get_store(jar)
        .unwrap()
        .stored_volume();
    assert!(!first_volume.is_zero());

    primitive_command(session, "wait 1");
    let registries = build_registries();
    let state = serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let mut manual = Session {
        registries,
        state,
        seed: None,
    };
    primitive_command(&mut manual, "wait boundary");
    let expected = primitive_command(&mut manual, "craft 7");
    let actual = primitive_command(session, "begin craft 7");
    assert!(actual.contains("Begin: advanced"), "{actual}");
    assert!(actual.ends_with(&expected), "{actual}");
    assert!(
        session
            .state
            .fluid()
            .get_store(jar)
            .unwrap()
            .stored_volume()
            > first_volume
    );
    assert_eq!(snapshot(session), snapshot(&manual));
    finish_primitive_work(session);
    finish_primitive_work(&mut manual);
    assert_eq!(snapshot(session), snapshot(&manual));
}

#[test]
fn exposed_fired_crock_cools_on_real_ground_and_becomes_provisions_storage() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 3000",
        "gather 1 3000",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 4000",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "gather 1 3000",
        "craft 101",
        "craft 61 2",
        "craft 14",
        "assemble 61",
        "build-heat 16",
    ] {
        primitive_command(&mut session, command);
        finish_primitive_work(&mut session);
    }
    let before_ground = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(primitive_command(&mut session, "ground").contains("Designated"));
    let snapshot_ground = snapshot(&session);
    assert!(primitive_command(&mut session, "ground").contains("already available"));
    assert_eq!(snapshot(&session), snapshot_ground);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before_ground
    );
    let stockpile = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .local_containers()[0]
        .stockpile();
    assert!(primitive_command(&mut session, "cooling").contains("No solid material"));
    assert!(session.command("wait cool 1").is_err());
    let fuel = format!(
        "feed-heat 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    primitive_command(&mut session, &fuel);
    let firing = format!(
        "heat 102 {} 1 1 to 1",
        stack_index(
            &session,
            CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK)
        )
    );
    let before_catalog = snapshot(&session);
    let catalog = primitive_command(&mut session, "thermal");
    let ground_choice = format!("{firing} | ready | ambient cooling available");
    let pack_choice = format!(
        "{} | ready | active cooling required",
        firing.strip_suffix(" to 1").unwrap()
    );
    assert!(catalog.contains(&ground_choice), "{catalog}");
    assert!(catalog.contains(&pack_choice), "{catalog}");
    assert!(
        catalog.find(&ground_choice) < catalog.find(&pack_choice),
        "ground output should precede hot pack output"
    );
    assert_eq!(snapshot(&session), before_catalog);
    let started = primitive_command(&mut session, &firing);
    let job = session.state.production().jobs().next().unwrap();
    let forecast = format!(
        "{ground_choice} | work {} | draws {}",
        activity::gathering_duration(job.active_duration().value()),
        fire::energy_label(job.consumed_energy().unwrap().energy()),
    );
    assert!(catalog.contains(&forecast), "{catalog}");
    assert!(
        started.contains("Output will cool on open ground"),
        "{started}"
    );
    let report = finish_primitive_work(&mut session);
    assert!(
        report.contains("1600 g fired ceramic provisions crock body (local storage)"),
        "{report}"
    );
    let fired = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let hot = session.state.inventory().lot_ids(stockpile).next().unwrap();
    let lot = session.state.inventory().get_lot(hot).unwrap().clone();
    assert_eq!(lot.temperature(), Temperature::from_millikelvin(1_100_000));
    assert_eq!(lot.mass(), Mass::from_milligrams(1_600_000));
    let rejected = snapshot(&session);
    for command in ["withdraw 1 1", "withdraw 1 1 1600"] {
        let error = session.command(command).unwrap_err().to_string();
        assert!(
            error.contains("fired ceramic provisions crock body"),
            "{error}"
        );
        assert!(error.contains("826.85 C; maximum 80 C"), "{error}");
    }
    assert_eq!(snapshot(&session), rejected);
    let stale = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .local_containers()[0]
        .stacks()[0]
        .clone();
    primitive_command(&mut session, "build-fire");
    let fuel = format!(
        "feed-fire 1 {}",
        stack_index(&session, CommodityKey::new(MATERIAL_WOOD, FORM_LOG))
    );
    primitive_command(&mut session, &fuel);
    primitive_command(&mut session, &fuel);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before_energy = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .inventory_material_thermal();
    let before_heat = calculate_material_thermal_energy(
        session.registries.materials(),
        lot.mass(),
        lot.commodity(),
        lot.composition(),
        lot.temperature(),
    )
    .unwrap();
    let before = snapshot(&session);
    assert!(primitive_command(&mut session, "cooling").contains("826.85 C"));
    assert_eq!(snapshot(&session), before);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut previous = lot.temperature();
    let mut attempts = 0;
    while project_player_ambient_solid_cooling(&session.registries, &session.state, stockpile)
        .unwrap()
        .handling_horizon()
        .unwrap()
        .value()
        > 0
    {
        assert!(attempts < 30, "cooling watch failed to finish");
        let report = primitive_command(&mut session, "wait cool 1");
        assert_eq!(report, primitive_command(&mut replay, "wait cool 1"));
        assert_eq!(snapshot(&session), snapshot(&replay));
        let current = session.state.inventory().get_lot(hot).unwrap();
        assert!(current.temperature() <= previous);
        assert_eq!(current.mass(), lot.mass());
        assert_eq!(current.commodity(), lot.commodity());
        assert_eq!(current.created_at(), lot.created_at());
        assert_eq!(current.latest_created_at(), lot.latest_created_at());
        previous = current.temperature();
        attempts += 1;
    }
    assert!(previous < lot.temperature());
    let current = session.state.inventory().get_lot(hot).unwrap();
    let after_heat = calculate_material_thermal_energy(
        session.registries.materials(),
        current.mass(),
        current.commodity(),
        current.composition(),
        current.temperature(),
    )
    .unwrap();
    let after_energy = calculate_explicit_energy_accounting(&session.registries, &session.state)
        .unwrap()
        .inventory_material_thermal();
    assert_eq!(
        before_energy.checked_sub(after_energy),
        before_heat.checked_sub(after_heat)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert!(
        primitive_command(&mut session, "cooling")
            .contains("within hand-handling temperature limit")
    );
    assert!(
        deep_hearth::logistics::validate_pickup_stack_from_ground(
            &session.registries,
            &session.state,
            stockpile,
            &stale,
            lot.mass()
        )
        .is_err()
    );
    assert!(primitive_command(&mut session, "withdraw 1 1").contains("Withdrew 1600 g"));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(stockpile)
            .unwrap()
            .get_mass(fired),
        Mass::ZERO
    );
    assert!(
        primitive_command(&mut session, "place-store 10")
            .contains("Placed fired ceramic provisions crock")
    );
    assert_eq!(
        session.state.survival().player().unwrap().vitality(),
        deep_hearth::survival::Vitality::MAXIMUM
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
