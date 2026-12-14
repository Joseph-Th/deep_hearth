//! One unprovisioned natural-world route through the complete first-session camp loop.

use super::*;

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
        .0
}

#[test]
fn natural_camp_roof_warns_and_blocks_impossible_spring_watch() {
    use deep_hearth::world::HabitatKind;
    let mut session =
        Session::new_natural_in_habitat(628_247_914_525_350_579, Some(HabitatKind::DryScrub))
            .unwrap();
    for command in [
        "trek n 16 rugged find stone",
        "trek w 1 rugged steady",
        "trek n 10 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek n 2 rugged steady",
        "trek e 1 rugged steady",
        "drink 1",
        "wait finish",
        "trek n 12 rugged steady",
        "trek w 5 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek e 5 rugged steady",
        "trek s 12 rugged steady",
        "build-fire",
        "feed-fire 1 1 1000",
        "begin craft 7",
        "wait finish",
        "begin craft 8",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 1",
        "break at 181 -1 227",
        "wait finish",
        "trek w 1 rugged steady",
        "gather 1 max repeat 3",
        "trek e 1 rugged steady",
        "begin build-at 1 182 -1 226",
        "wait finish",
        "build-at 1 182 0 226",
        "wait finish",
        "build-at 1 182 1 226",
        "wait finish",
        "trek w 1 rugged steady",
        "gather 1 5000",
        "wait finish",
        "trek e 1 rugged steady",
        "begin craft 14 9 with 1",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    let before = snapshot(&session);
    assert!(run(&mut session, "water").contains("watch natural recharge"));
    assert!(
        run(&mut session, "plan-at 5 182 1 227")
            .contains("will block weather-driven spring recharge")
    );
    assert_eq!(snapshot(&session), before);
    let mut reference = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut reference, "begin build-at 5 182 1 227");
    run(&mut reference, "wait finish");
    let report = run(&mut session, "work build-at 5 182 1 227");
    assert!(report.contains("Construction finished"), "{report}");
    assert_eq!(snapshot(&session), snapshot(&reference));
    let before = snapshot(&session);
    let water = run(&mut session, "water");
    assert!(
        water.contains("Covered basin: weather recharge blocked"),
        "{water}"
    );
    assert!(!water.contains("wait collect 1 ML|fill | watch"), "{water}");
    assert!(run(&mut session, "drink").contains("weather-driven recharge is blocked"));
    assert!(
        session
            .command("wait collect 1 fill")
            .unwrap_err()
            .contains("Covered spring")
    );
    assert_eq!(
        snapshot(&session),
        before,
        "impossible watches must not spend time or resources"
    );
    run(&mut session, "dismantle-member 4");
    run(&mut session, "wait finish");
    assert!(run(&mut session, "water").contains("watch natural recharge"));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_work_stop_preserves_tree_and_resumable_construction() {
    use deep_hearth::labor::PlayerWork;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::structural::StructuralLifecycle;

    let mut session = Session::new_natural(6_778_354_106_851_074_104).unwrap();
    for command in [
        "trek w 3 rugged steady",
        "trek n 1 rugged steady",
        "gather 1 2000",
        "wait finish",
        "build-fire",
        "trek s 8 rugged steady",
        "trek e 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "craft 8",
    ] {
        run(&mut session, command);
    }
    let Some(PlayerWork::ManualProduction { job }) = session.state.player_work().active() else {
        panic!("expected manual craft")
    };
    let paused = run(&mut session, "cancel-work");
    assert!(paused.contains("paused; inputs"), "{paused}");
    run(&mut session, "wait boundary");
    run(&mut session, &format!("resume-work {}", job.value()));
    for command in [
        "wait finish",
        "trek w 2 rugged steady",
        "trek n 8 rugged steady",
        "feed-fire 1 2",
        "begin craft 7",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 1",
        "trek s 8 rugged steady",
        "trek e 3 rugged steady",
        "break at 325 -13 -13",
    ] {
        run(&mut session, command);
    }
    let Some(PlayerWork::TreeFelling { work }) = session.state.player_work().active() else {
        panic!("expected tree felling")
    };
    run(&mut session, "wait 144");
    let tree = *session.state.world().tree_at(work.root()).unwrap();
    let wear_before = session
        .state
        .equipment()
        .get_equipment(work.equipment())
        .unwrap()
        .condition();
    let clock = session.state.control_tick();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = run(&mut session, "cancel-work");
    assert!(receipt.contains("Stopped Felling a tree"), "{receipt}");
    assert_eq!(run(&mut replay, "cancel-work"), receipt);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(session.state.control_tick(), clock);
    assert_eq!(session.state.world().tree_at(work.root()), Some(&tree));
    assert!(
        session
            .state
            .equipment()
            .get_equipment(work.equipment())
            .unwrap()
            .condition()
            < wear_before
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    for command in [
        "break at 325 -13 -13",
        "wait finish",
        "trek e 1 rugged steady",
        "gather 1 max repeat 3",
        "build-at 1 326 -13 -13",
    ] {
        run(&mut session, command);
    }
    let Some(PlayerWork::StructuralConstruction { work }) = session.state.player_work().active()
    else {
        panic!("expected construction")
    };
    let element = work.element();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let report = run(&mut session, "cancel-work");
    assert!(report.contains("remains planned"), "{report}");
    assert_eq!(
        session
            .state
            .structures()
            .get_element(element)
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Planned
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    run(&mut session, "wait boundary");
    run(&mut session, &format!("finish-member {}", element.value()));
    run(&mut session, "wait finish");
    assert_eq!(
        session
            .state
            .structures()
            .get_element(element)
            .unwrap()
            .lifecycle(),
        StructuralLifecycle::Active
    );
    let dismantle = format!("dismantle-member {}", element.value());
    run(&mut session, &dismantle);
    let Some(PlayerWork::StructuralDismantling { work }) = session.state.player_work().active()
    else {
        panic!("expected dismantling")
    };
    let before = session
        .state
        .structures()
        .get_element(element)
        .unwrap()
        .clone();
    run(&mut session, "cancel-work");
    assert_eq!(
        session.state.structures().get_element(element),
        Some(&before)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(work.recovery_destination())
            .unwrap()
            .reserved_inbound(),
        deep_hearth::core::quantity::Mass::ZERO
    );
    run(&mut session, &dismantle);
    run(&mut session, "wait finish");
    assert!(session.state.structures().get_element(element).is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_first_session_builds_provisioned_camp_and_restores_wake_debt() {
    use deep_hearth::core::quantity::{Energy, Mass};
    use deep_hearth::labor::{SleepSurface, local_sleep_surface};
    use deep_hearth::logistics::{
        PlayerOverheadCoverAssessment, assess_player_overhead_cover, project_player_inventory,
    };
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::survival::Vitality;

    let mut session = Session::new_natural(6_778_354_106_851_074_104).unwrap();
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(inventory.carried().stacks().is_empty());
    assert!(inventory.equipment().is_empty());
    // Real travel, gathering, primitive tool acquisition, and felling. No
    // delivered starter resources, tools or structures.
    for command in [
        "trek w 3 rugged steady",
        "trek n 1 rugged steady",
        "gather 1 2000",
        "wait finish",
        "build-fire",
        "trek s 8 rugged steady",
        "trek e 2 rugged steady",
        "gather 1 max",
        "wait finish",
        "craft 8",
        "wait finish",
        "trek w 2 rugged steady",
        "trek n 8 rugged steady",
        "feed-fire 1 2",
        "begin craft 7",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 1",
        "trek s 8 rugged steady",
        "trek e 3 rugged steady",
        "break at 325 -13 -13",
        "wait finish",
        "trek e 1 rugged steady",
        "gather 1 max repeat 3",
        "build-at 1 326 -13 -13",
        "wait finish",
        "build-at 1 326 -12 -13",
        "wait finish",
        "craft 14 9 with 1",
        "wait finish",
        "gather 1 max",
        "wait finish",
        "build-at 1 326 -11 -13",
        "wait finish",
        "build-at 4 325 -11 -13",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );

    // Provision from real finite spring and shrub, then return to the camp.
    for command in ["trek s 15 rugged steady", "trek w 11 rugged steady"] {
        run(&mut session, command);
    }
    let thirsty = session.state.survival().player().unwrap().hydration();
    run(&mut session, "drink 1");
    run(&mut session, "wait finish");
    assert!(session.state.survival().player().unwrap().hydration() > thirsty);
    for command in [
        "trek n 11 rugged steady",
        "trek w 2 rugged steady",
        "gather 1 max",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    let hungry = session
        .state
        .survival()
        .player()
        .unwrap()
        .metabolic_energy();
    run(&mut session, "eat berries");
    run(&mut session, "wait finish");
    assert!(
        session
            .state
            .survival()
            .player()
            .unwrap()
            .metabolic_energy()
            > hungry
    );
    for command in [
        "trek e 2 rugged steady",
        "trek s 11 rugged steady",
        "trek e 11 rugged steady",
        "trek n 15 rugged steady",
        "gather 1 max repeat 2",
        "begin craft 14 9 with 1",
        "wait finish",
        "assemble 68",
        "craft 16",
        "wait finish",
        "place-store 1",
        "stash 1 berries",
        "trek w 4 rugged steady",
        "trek n 8 rugged steady",
        "gather 1 1000",
        "wait finish",
        "trek s 8 rugged steady",
        "trek e 4 rugged steady",
        "build-fire",
        "feed-fire 1 1",
        "feed-fire 1 1",
    ] {
        run(&mut session, command);
    }
    assert_eq!(local_sleep_surface(&session.state), SleepSurface::Platform);
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    let provisions = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(provisions.local_containers().len(), 1);
    let chest = &provisions.local_containers()[0];
    assert_eq!(chest.stored(), Mass::from_milligrams(500_000));
    assert_eq!(
        session
            .registries
            .materials()
            .commodity_name(chest.stacks()[0].commodity()),
        Some("berries")
    );
    let before = snapshot(&session);
    assert!(run(&mut session, "sleep").contains("wait boundary"));
    let error = session.command("sleep 60").unwrap_err();
    assert!(
        error.contains("Run 'wait boundary', then retry."),
        "{error}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "wait boundary");
    let before_rest = *session.state.survival().player().unwrap();
    assert!(before_rest.wake_debt_ticks() > 1000);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(run(&mut session, "sleep 60").contains("removes 3 wake-debt ticks per tick"));

    // Sleep is real scheduled work; trusted loading while sleeping must
    // preserve the precise time, finite fuel, stored food and recovery.
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(
        run(&mut session, "wait finish"),
        run(&mut replay, "wait finish")
    );
    assert!(session.state.player_work().active().is_none());
    assert_eq!(snapshot(&session), snapshot(&replay));
    let after = session.state.survival().player().unwrap();
    assert_eq!(after.vitality(), Vitality::MAXIMUM);
    assert_eq!(after.thermal_comfort_ppm(), 1_000_000);
    assert_eq!(after.wetness_ppm(), 0);
    assert_eq!(after.wake_debt_ticks(), 0);
    assert!(after.hydration() < before_rest.hydration());
    assert!(after.metabolic_energy() < before_rest.metabolic_energy());
    let fire = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap();
    assert!(fire.stored() > Energy::ZERO);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(
        project_player_inventory(&session.registries, &session.state)
            .unwrap()
            .local_containers()[0]
            .stored(),
        Mass::from_milligrams(500_000)
    );
    // Complete a full eight-hour rest without relying on a permanently lit fire.
    // Each bounded finish wait can stop on genuine events or warnings.
    run(&mut session, "sleep 420");
    for _ in 0..20 {
        if session.state.player_work().active().is_none() {
            break;
        }
        run(&mut session, "wait finish");
    }
    assert!(session.state.player_work().active().is_none());
    let rested = session.state.survival().player().unwrap();
    assert_eq!(rested.vitality(), Vitality::MAXIMUM);
    assert_eq!(rested.wetness_ppm(), 0);
    assert_eq!(rested.wake_debt_ticks(), 0);
    assert!(!rested.hydration().is_zero());
    assert!(!rested.metabolic_energy().is_zero());
    assert_eq!(
        session
            .state
            .available_local_energy_stores()
            .next()
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
    second_day_thirst_recovery(&mut session);
}

/// Extend the gathered camp through the next morning, until original reserves
/// actually cease to support restorative sleep. This route was played on the
/// ordinary natural seed; no synthetic survival deficit or clock jump.
fn second_day_thirst_recovery(session: &mut Session) {
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::survival::{
        HydrationState, Vitality, assess_player_resting_provision_runway, assess_survival,
    };

    for command in [
        "eat 1:1",
        "wait finish",
        "gather 1 5000",
        "wait finish",
        "feed-fire 1 1",
        "feed-fire 1 1",
        "wait until evening",
        "feed-fire 1 1",
        "feed-fire 1 1 941.3",
        "sleep 480",
        "wait finish",
        "wait finish",
        "wait finish",
        "wait finish",
        "wait finish",
        "wake",
        "feed-fire 1 1",
        "feed-fire 1 1",
        "wait until morning",
        "wait until morning",
        "gather 1 5000",
        "wait finish",
        "wait finish",
        "feed-fire 1 1",
        "feed-fire 1 1",
        "sleep 120",
        "wait finish",
        "wait finish",
        "wait finish",
        "feed-fire 1 4",
        "feed-fire 1 4",
        "wait until morning",
    ] {
        run(session, command);
    }
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(session);
    let horizon = assess_player_resting_provision_runway(&session.registries, &session.state)
        .unwrap()
        .thirsty_in()
        .unwrap();
    assert!(horizon.value() > 4000 && horizon.value() < 8000);
    let expires = session.state.tick().value() + horizon.value();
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
    let mut short = restore(&before);
    assert!(!run(&mut short, "sleep 240").contains("thirst warning"));
    let receipt = run(session, "sleep 480");
    assert!(receipt.contains("thirst warning in about"), "{receipt}");
    assert!(receipt.contains("use 'wake' to drink"), "{receipt}");
    assert_eq!(
        assess_player_resting_provision_runway(&session.registries, &session.state)
            .unwrap()
            .thirsty_in(),
        Some(horizon)
    );
    let mut replay = restore(&snapshot(session));
    for _ in 0..5 {
        let receipt = run(session, "wait finish");
        assert_eq!(receipt, run(&mut replay, "wait finish"));
        assert_eq!(snapshot(session), snapshot(&replay));
        if receipt.contains("Hydrated -> Thirsty") {
            assert!(
                receipt.contains("Sleep is still scheduled. Use 'wake'"),
                "{receipt}"
            );
            break;
        }
    }
    assert_eq!(session.state.tick().value(), expires);
    assert_eq!(
        assess_survival(&session.registries, &session.state)
            .unwrap()
            .hydration_state(),
        HydrationState::Thirsty
    );
    assert!(session.state.player_work().active().is_some());

    // A real spring, reached by the same traversable route as the first
    // day's intake. Replenishment spends the local finite source.
    for command in ["wake", "trek s 15 rugged steady", "trek w 11 rugged steady"] {
        run(session, command);
    }
    let source =
        deep_hearth::survival::available_local_drink_sources(&session.registries, &session.state)
            .next()
            .unwrap();
    let original = source.available_volume();
    let before = session.state.survival().player().unwrap().hydration();
    run(session, "drink 1");
    let receipt = run(session, "wait finish");
    assert!(receipt.contains("Thirsty -> Hydrated"), "{receipt}");
    run(session, "wait finish");
    let after = session.state.survival().player().unwrap();
    assert_eq!(after.vitality(), Vitality::MAXIMUM);
    assert!(after.hydration() > before);
    assert_eq!(
        assess_survival(&session.registries, &session.state)
            .unwrap()
            .hydration_state(),
        HydrationState::Hydrated
    );
    assert_eq!(
        session
            .state
            .fluid()
            .get_store(source.store())
            .unwrap()
            .stored_volume(),
        original
            .checked_sub(deep_hearth::core::quantity::Volume::from_microliters(
                750_000
            ))
            .unwrap()
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_gathering_can_be_abandoned_without_losing_matter_or_refunding_time() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::world::HabitatKind;

    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in ["trek s 4 rugged steady", "trek w 6 rugged steady", "ground"] {
        run(&mut session, command);
    }
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    for command in ["begin gather 1 1000 to 1", "begin gather 1 1000"] {
        assert!(run(&mut session, command).contains("cancel-gather"));
        run(&mut session, "wait 73");
        let Some(deep_hearth::labor::PlayerWork::SurfaceGathering { work }) =
            session.state.player_work().active()
        else {
            panic!("expected gathering");
        };
        let source = session
            .state
            .available_surface_resources()
            .find(|source| source.id() == work.resource())
            .unwrap()
            .clone();
        let clock = session.state.control_tick();
        let survival = session.state.survival().clone();
        let before = snapshot(&session);
        let mut replay = Session {
            registries: build_registries(),
            state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
                .unwrap()
                .into_state(&session.registries)
                .unwrap(),
            seed: None,
        };
        let receipt = run(&mut session, "cancel-gather");
        assert!(receipt.contains("Cancelled gathering 1000 g"));
        assert_eq!(session.state.control_tick(), clock);
        assert_eq!(session.state.survival(), &survival);
        assert_eq!(
            session
                .state
                .available_surface_resources()
                .find(|source| source.id() == work.resource()),
            Some(&source)
        );
        let pile = session
            .state
            .inventory()
            .get_stockpile(work.destination())
            .unwrap();
        assert_eq!(pile.reserved_inbound(), Mass::ZERO);
        assert_eq!(pile.stored_mass(), Mass::ZERO);
        assert!(session.state.player_work().active().is_none());
        assert_eq!(run(&mut replay, "cancel-gather"), receipt);
        assert_eq!(snapshot(&session), snapshot(&replay));
        let idle = snapshot(&session);
        assert!(session.command("cancel-gather").is_err());
        assert_eq!(snapshot(&session), idle);
        deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
            .unwrap();
        assert_eq!(
            calculate_matter_accounting(&session.state).unwrap().total(),
            total
        );
    }
    run(&mut session, "begin gather 1 1000");
    assert!(run(&mut session, "wait finish").contains("Gathered: 1000 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
}

#[test]
fn natural_gathering_stages_directly_into_ground_and_replays() {
    use deep_hearth::content::{FORM_LUMP, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::world::HabitatKind;

    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in ["trek s 4 rugged steady", "trek w 6 rugged steady", "ground"] {
        run(&mut session, command);
    }
    let ground = deep_hearth::logistics::player_open_ground_stockpile(&session.state).unwrap();
    let pack = session
        .state
        .logistics()
        .player()
        .unwrap()
        .carried_stockpile();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let mass = Mass::from_milligrams(1_000_000);
    let before = calculate_matter_accounting(&session.state).unwrap().total();
    let menu = run(&mut session, "gather");
    assert!(menu.contains("gather 1 max to 1 | up to"), "{menu}");
    let notice = run(&mut session, "begin gather 1 1000 to 1");
    assert!(
        notice.contains("Selected gathering destination"),
        "{notice}"
    );
    let reserved = session.state.inventory().get_stockpile(ground).unwrap();
    assert_eq!(reserved.reserved_inbound(), mass);
    assert_eq!(reserved.get_mass(stone), Mass::ZERO);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(stone),
        Mass::ZERO
    );
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = run(&mut session, "wait finish");
    assert!(receipt.contains("Gathered: 1000 g"), "{receipt}");
    assert_eq!(run(&mut replay, "wait finish"), receipt);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(stone),
        mass
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(stone),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );

    let receipt = run(&mut session, "begin gather 1 100 repeat 2 to 1");
    assert!(receipt.contains("2 batches completed"), "{receipt}");
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(stone),
        Mass::from_milligrams(1_200_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(stone),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before
    );
}

#[test]
fn natural_overnight_hearth_supports_full_sleep_from_felled_timber() {
    use deep_hearth::content::ENERGY_STONE_LINED_HEARTH;
    use deep_hearth::core::quantity::{Energy, Mass};
    use deep_hearth::matter::calculate_matter_accounting;
    use deep_hearth::world::HabitatKind;

    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek via s 4 w 6 rugged",
        "gather 1 max repeat 2",
        "trek s 16 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek via n 12 e 9 rugged",
        "gather 1 max",
        "wait finish",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 23",
        "take 1",
        "equip 1",
        "trek s 1 rugged",
        "break s",
    ] {
        run(&mut session, command);
    }
    assert!(run(&mut session, "wait finish").contains("Tree felled"));
    run(&mut session, "trek s 1 rugged");
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    assert!(
        run(&mut session, "recipes find overnight hearth")
            .contains("stone-lined overnight hearth (build-fire hearth)")
    );
    assert!(run(&mut session, "fire").contains("Overnight hearth (build-fire hearth): ready"));
    assert_eq!(snapshot(&session), before);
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
    let mut direct = restore(&before);
    run(&mut direct, "build-fire hearth");
    assert_eq!(
        direct
            .state
            .available_local_energy_stores()
            .next()
            .unwrap()
            .embodied_mass(),
        Mass::from_milligrams(8_000_000)
    );
    run(&mut session, "build-fire");
    let id = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    run(&mut session, "ground");
    run(&mut session, "stash 1 stone 7000");
    assert!(run(&mut session, "fire").contains("upgrade-fire 1 from 1 | ready"));
    let before = snapshot(&session);
    for invalid in [
        "upgrade-fire 1",
        "upgrade-fire 99 from 1",
        "upgrade-fire 1 from 99",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let log = inventory
        .carried()
        .stacks()
        .iter()
        .position(|stack| {
            stack.commodity()
                == deep_hearth::material::CommodityKey::new(
                    deep_hearth::content::MATERIAL_WOOD,
                    deep_hearth::content::FORM_LOG,
                )
        })
        .unwrap()
        + 1;
    run(&mut session, &format!("feed-fire 1 {log} 50"));
    let burning = snapshot(&session);
    assert!(session.command("upgrade-fire 1 from 1").is_err());
    assert_eq!(snapshot(&session), burning);
    run(&mut session, &format!("wait empty {}", id.value()));
    assert!(
        session
            .state
            .energy()
            .get_store(id)
            .unwrap()
            .stored()
            .is_zero()
    );
    run(&mut session, "upgrade-fire 1 from 1");
    let hearth = session.state.energy().get_store(id).unwrap();
    assert_eq!(hearth.definition(), ENERGY_STONE_LINED_HEARTH);
    assert_eq!(hearth.embodied_mass(), Mass::from_milligrams(8_000_000));
    assert!(hearth.stored().is_zero());
    run(&mut session, "gather 1 5000");
    run(&mut session, "wait finish");
    run(&mut session, "gather 1 3000");
    run(&mut session, "wait finish");
    for _ in 0..2 {
        let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
        let log = inventory
            .carried()
            .stacks()
            .iter()
            .position(|stack| {
                stack.commodity()
                    == deep_hearth::material::CommodityKey::new(
                        deep_hearth::content::MATERIAL_WOOD,
                        deep_hearth::content::FORM_LOG,
                    )
            })
            .unwrap()
            + 1;
        run(&mut session, &format!("feed-fire 1 {log}"));
    }
    assert_eq!(
        session.state.energy().get_store(id).unwrap().stored(),
        Energy::from_nanojoules(96_000_000_000_000_000)
    );
    assert!(run(&mut session, "fire").contains("passive burn remaining ~8h 53m"));
    run(&mut session, "wait boundary");
    let start = session.state.tick().value();
    let receipt = run(&mut session, "sleep 480");
    assert!(
        !receipt.contains("a nearby fire may stop providing warmth"),
        "{receipt}"
    );
    let mut copy = restore(&snapshot(&session));
    let mut long_watch = restore(&snapshot(&session));
    for _ in 0..12 {
        if session.state.player_work().active().is_none() {
            break;
        }
        let report = run(&mut session, "wait finish");
        assert_eq!(report, run(&mut copy, "wait finish"));
        assert!(
            !report.contains("a nearby fire stopped providing warmth"),
            "{report}"
        );
        assert_eq!(snapshot(&session), snapshot(&copy));
    }
    assert!(session.state.player_work().active().is_none());
    let mut watches = 0;
    while long_watch.state.player_work().active().is_some() && watches < 8 {
        let report = run(&mut long_watch, "wait sleep");
        assert!(!report.contains("one-hour limit"), "{report}");
        assert!(
            !report.contains("a nearby fire stopped providing warmth"),
            "{report}"
        );
        watches += 1;
    }
    assert!(
        watches < 8,
        "the longer watch should eliminate hourly repetition"
    );
    assert_eq!(snapshot(&session), snapshot(&long_watch));
    let finished = snapshot(&long_watch);
    assert!(long_watch.command("wait sleep").is_err());
    assert_eq!(snapshot(&long_watch), finished);
    assert_eq!(session.state.tick().value() - start, 8000);
    assert!(
        !session
            .state
            .energy()
            .get_store(id)
            .unwrap()
            .stored()
            .is_zero()
    );
    assert!(run(&mut session, "status").contains("vitality 100%"));
    for branch in [&session, &direct] {
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
}

#[test]
fn natural_sleep_watch_stops_at_finite_fire_loss_and_replays() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::labor::PlayerWork;
    use deep_hearth::world::HabitatKind;

    // A real damp-grove field route, with neither delivered materials nor
    // hidden resources: the stone and deadwood were visible from the trail.
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek s 4 rugged steady",
        "trek w 6 rugged steady",
        "begin gather 1 2000",
        "wait finish",
        "build-fire",
        "trek s 3 rugged steady",
        "trek w 1 rugged steady",
        "trek e 10 rugged steady",
        "trek s 1 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek s 5 rugged steady",
        "trek e 2 rugged steady",
        "build-fire",
        "feed-fire 1 1 50",
        "wait boundary",
    ] {
        run(&mut session, command);
    }
    let source = project_player_nearby_warmth_sources(&session.registries, &session.state)[0];
    let horizon = passive_dissipation_ticks_until_empty(
        &session.registries,
        source.definition(),
        source.stored(),
    )
    .unwrap()
    .unwrap()
    .value();
    let expires_at = session.state.tick().value() + horizon;
    assert!(horizon > 17 && horizon < 100);
    let start = snapshot(&session);
    let mut short = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&start)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert!(!run(&mut short, "sleep 1").contains("before this sleep ends"));
    assert!(!run(&mut short, "wait finish").contains("Sleep watch interrupted"));
    assert!(short.state.player_work().active().is_none());
    let notice = run(&mut session, "sleep 10");
    assert!(notice.contains("before this sleep ends"), "{notice}");
    let checkpoint = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = run(&mut session, "wait finish");
    assert!(receipt.contains("Sleep watch interrupted"), "{receipt}");
    assert!(receipt.contains("Use 'wake'"), "{receipt}");
    assert_eq!(session.state.tick().value(), expires_at);
    assert_eq!(
        session
            .state
            .energy()
            .get_store(source.store())
            .unwrap()
            .stored(),
        Energy::ZERO
    );
    assert!(matches!(
        session.state.player_work().active(),
        Some(PlayerWork::Sleeping { .. })
    ));
    assert_eq!(run(&mut replay, "wait sleep"), receipt);
    assert_eq!(snapshot(&session), snapshot(&replay));
    run(&mut session, "wake");
    assert!(session.state.player_work().active().is_none());
}

#[test]
fn natural_hand_work_and_repeat_stop_at_fire_loss_without_canceling_work() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{
        passive_dissipation_ticks_until_empty, project_player_nearby_warmth_sources,
    };
    use deep_hearth::world::HabitatKind;

    // Played from an empty pack: stone, then deadwood beside a mature alder.
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in [
        "trek w 6 rugged steady",
        "trek s 4 rugged steady",
        "gather 1 max",
        "wait finish",
        "trek w 1 rugged steady",
        "trek s 3 rugged steady",
        "trek e 10 rugged steady",
        "trek s 1 rugged steady",
        "gather 1 1500",
        "wait finish",
        "build-fire",
    ] {
        run(&mut session, command);
    }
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
    let camp = snapshot(&session);
    let expiry = |session: &Session| {
        let source = project_player_nearby_warmth_sources(&session.registries, &session.state)[0];
        let horizon = passive_dissipation_ticks_until_empty(
            &session.registries,
            source.definition(),
            source.stored(),
        )
        .unwrap()
        .unwrap();
        (
            source.store(),
            session.state.tick().value() + horizon.value(),
        )
    };

    run(&mut session, "feed-fire 1 2 50");
    let look = run(&mut session, "look");
    assert!(look.contains("If nearby heat is lost, at rest from current warmth"));
    assert!(!look.contains("Inspect 'fire' for local campfire construction"));
    let before_preview = snapshot(&session);
    assert!(!run(&mut session, "recipes find shape wood handle").contains("fire may expire"));
    assert_eq!(snapshot(&session), before_preview);
    assert!(!run(&mut session, "craft 8").contains("before work ends"));
    assert!(run(&mut session, "wait finish").contains("Craft completed: shape wood handle"));
    let (fire, expires_at) = expiry(&session);
    let before_preview = snapshot(&session);
    assert!(
        run(&mut session, "recipes find knap stone tool")
            .contains("nearby fire may expire before completion; fuel first")
    );
    assert_eq!(snapshot(&session), before_preview);
    assert!(run(&mut session, "craft 7").contains("before work ends"));
    let checkpoint = snapshot(&session);
    let mut replay = restore(&checkpoint);
    let receipt = run(&mut session, "wait finish");
    assert!(receipt.contains("Work wait interrupted: a nearby fire stopped providing warmth"));
    assert!(!receipt.contains("Craft completed"));
    assert!(receipt.contains("Inspect 'fire' for local campfire construction"));
    assert_eq!(session.state.tick().value(), expires_at);
    assert_eq!(
        session.state.energy().get_store(fire).unwrap().stored(),
        Energy::ZERO
    );
    assert!(session.state.player_work().active().is_some());
    assert_eq!(receipt, run(&mut replay, "wait finish"));
    assert_eq!(snapshot(&session), snapshot(&replay));
    let Some(deep_hearth::labor::PlayerWork::ManualProduction { job }) =
        session.state.player_work().active()
    else {
        panic!("expected interrupted manual craft")
    };
    let remaining = session
        .state
        .production()
        .get_job(job)
        .unwrap()
        .completes_at()
        .checked_duration_since(session.state.tick())
        .unwrap();
    let total = deep_hearth::matter::calculate_matter_accounting(&session.state)
        .unwrap()
        .total();
    let paused = run(&mut session, "cancel-work");
    assert!(paused.contains("paused; inputs"), "{paused}");
    assert!(session.state.player_work().active().is_none());
    let suspension = session
        .state
        .production()
        .get_job(job)
        .unwrap()
        .suspension()
        .unwrap();
    assert_eq!(suspension.remaining_active_time(), remaining);
    let mut replay = restore(&snapshot(&session));
    for command in ["feed-fire 1 2 100", "wait 144", "wait boundary"] {
        assert_eq!(run(&mut session, command), run(&mut replay, command));
        assert_eq!(snapshot(&session), snapshot(&replay));
    }
    assert_eq!(
        session
            .state
            .production()
            .get_job(job)
            .unwrap()
            .suspension(),
        Some(suspension)
    );
    assert!(session.state.player_work().active().is_none());
    let resume = format!("resume-work {}", job.value());
    assert_eq!(run(&mut session, &resume), run(&mut replay, &resume));
    assert_eq!(
        session
            .state
            .production()
            .get_job(job)
            .unwrap()
            .completes_at(),
        session.state.tick().checked_add_span(remaining).unwrap()
    );
    let receipt = run(&mut session, "wait finish");
    assert!(
        receipt.contains("Craft completed: knap stone tool"),
        "{receipt}"
    );
    assert_eq!(receipt, run(&mut replay, "wait finish"));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&session.state)
            .unwrap()
            .total(),
        total
    );
    assert!(session.state.player_work().active().is_none());

    let mut repeat = restore(&camp);
    run(&mut repeat, "feed-fire 1 2 1");
    let (_, expires_at) = expiry(&repeat);
    let receipt = run(&mut repeat, "gather 1 200 repeat 2");
    assert!(receipt.contains("Work wait interrupted: a nearby fire stopped providing warmth"));
    assert!(
        receipt.contains("Gather repeat: 1 batches completed"),
        "{receipt}"
    );
    assert_eq!(repeat.state.tick().value(), expires_at);
    assert!(repeat.state.player_work().active().is_none());

    let mut repeat = restore(&camp);
    run(&mut repeat, "feed-fire 1 2 1");
    let (_, expires_at) = expiry(&repeat);
    let receipt = run(&mut repeat, "gather 1 500 repeat 2");
    assert!(receipt.contains("Work wait interrupted: a nearby fire stopped providing warmth"));
    assert!(
        receipt.contains("Gather repeat: 0 batches completed"),
        "{receipt}"
    );
    assert_eq!(repeat.state.tick().value(), expires_at);
    assert!(repeat.state.player_work().active().is_some());
    assert!(run(&mut repeat, "wait finish").contains("Gathered: 500 g collected"));
}
