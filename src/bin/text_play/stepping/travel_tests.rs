//! Travel interruption regressions over real observations and physical movement.

use super::*;
use deep_hearth::world::HabitatKind;

#[test]
fn beside_trek_reaches_a_real_tree_neighbor_without_entering_its_trunk() {
    let start = || Session::new_natural(17_009_674_373_908_237_148).unwrap();
    let mut guided = start();
    let mut manual = start();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&guided);
    assert!(
        guided
            .command("look")
            .unwrap()
            .0
            .contains("trek beside -379 2 199")
    );
    for invalid in ["trek beside", "trek beside -379 2 199 0"] {
        assert!(guided.command(invalid).is_err());
        assert_eq!(snapshot(&guided), before);
    }
    let report = guided.command("trek beside -379 2 199").unwrap().0;
    assert!(
        report.contains("Beside destination: (-379,2,199)"),
        "{report}"
    );
    assert!(report.contains("2 settled cells"), "{report}");
    assert!(report.contains("look at -379 2 199"), "{report}");
    assert_eq!(
        guided.player_position().unwrap(),
        VoxelCoord::new(-379, 2, 200)
    );
    manual.command("trek via e 1 n 1 rugged").unwrap();
    assert_eq!(snapshot(&guided), snapshot(&manual));
    let arrived = snapshot(&guided);
    let report = guided.command("trek beside -379 2 199").unwrap().0;
    assert!(report.contains("0 settled cells"), "{report}");
    assert_eq!(snapshot(&guided), arrived);
}

#[test]
fn destination_trek_detours_around_played_cliff_using_real_steps() {
    let start =
        || Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let mut guided = start();
    let mut manual = start();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&guided);
    for command in [
        "trek toward",
        "trek toward 1 2",
        "trek toward 1 2 3 0",
        "trek toward 1 2 3 33",
        "trek toward 1 2 3 1 extra",
    ] {
        assert!(guided.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&guided), before);
    }
    let report = guided.command("trek toward -217 -8 -259").unwrap().0;
    assert!(report.contains("Destination reached"), "{report}");
    assert_eq!(snapshot(&guided), before);
    let report = guided.command("trek toward -223 -9 -255").unwrap().0;
    assert!(report.contains("10 settled cells"), "{report}");
    manual.command("trek via w 6 s 4 rugged").unwrap();
    for session in [&mut guided, &mut manual] {
        session.command("gather 1 max repeat 2").unwrap();
    }
    let report = guided.command("trek toward -236 -13 -252").unwrap().0;
    assert!(
        report.contains("Destination reached: (-236,-13,-252)"),
        "{report}"
    );
    assert!(report.contains("18 settled cells"), "{report}");
    assert!(
        report.contains("trek via e 11 s 1 e 1 n 1 e 1 n 3 rugged"),
        "{report}"
    );
    assert_eq!(report.matches("Nearby footing").count(), 1);
    manual
        .command("trek via s 3 w 1 s 1 w 1 n 1 w 11 rugged")
        .unwrap();
    assert_eq!(snapshot(&guided), snapshot(&manual));
    let report = guided.command("gather").unwrap().0;
    assert!(
        report.contains("timber log | available 5237.869 g"),
        "{report}"
    );
    deep_hearth::persistence::validate_persistable_state(&guided.registries, &guided.state)
        .unwrap();
}

#[test]
fn destination_trek_stops_at_budget_and_reports_actual_prefix() {
    let mut session = Session::new(24318).unwrap();
    let report = session.command("trek toward 11 2 8 1").unwrap().0;
    assert!(report.contains("Destination not reached"), "{report}");
    assert!(report.contains("1 settled cells"), "{report}");
    assert!(report.contains("trek via w 1 rugged"), "{report}");
    assert_eq!(session.player_position().unwrap(), VoxelCoord::new(9, 2, 8));
}

#[test]
fn planned_trek_route_replays_cardinal_legs_and_stops_at_obstacles() {
    let start =
        || Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let mut route = start();
    let mut manual = start();
    let before = snapshot(&route);
    for invalid in [
        "trek via",
        "trek via s 4 w",
        "trek via s 4 up 2",
        "trek via s 0",
        "trek via s 20 w 13",
        "trek via s 1 water basin",
        "trek via s 1 rugged rugged",
        "trek via s 1 spring spring",
        "trek via s 1 find no such commodity",
    ] {
        assert!(route.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&route), before);
    }
    let report = route.command("trek via s 4 w 6 rugged").unwrap().0;
    assert!(report.contains("Trekked 10 of 10 cells"), "{report}");
    assert!(
        report.contains("trek via e 6 n 4 rugged (reverse of the completed route"),
        "{report}"
    );
    assert_eq!(report.matches("Nearby footing").count(), 1);
    manual.command("trek s 4 rugged steady").unwrap();
    manual.command("trek w 6 rugged steady").unwrap();
    assert_eq!(snapshot(&route), snapshot(&manual));
    let report = route.command("trek via s 3 w 13 e 2 rugged").unwrap().0;
    assert!(report.contains("Rugged trek stopped"), "{report}");
    assert!(report.contains("Trekked 4 of 18 cells"), "{report}");
    assert!(
        !report.contains("reverse of the completed route"),
        "{report}"
    );
    assert!(
        report.contains("trek via e 1 n 3 rugged (reverse of the traversed prefix only"),
        "{report}"
    );
    manual.command("trek s 3 rugged steady").unwrap();
    manual.command("trek w 13 rugged steady").unwrap();
    assert_eq!(snapshot(&route), snapshot(&manual));
    deep_hearth::persistence::validate_persistable_state(&route.registries, &route.state).unwrap();
}

#[test]
fn natural_trek_retraces_settled_steps_but_not_an_over_limit_descent() {
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    for command in ["trek via s 4 w 6 rugged", "gather 1 4000", "wait finish"] {
        session.command(command).unwrap();
    }
    let stopped = session.command("trek via w 13 s 3 rugged").unwrap().0;
    assert!(stopped.contains("Trekked 1 of 16 cells"), "{stopped}");
    assert!(
        stopped.contains("trek via e 1 rugged (reverse of the traversed prefix only"),
        "{stopped}"
    );
    session.command("trek n 8 rugged steady").unwrap();
    let descent = session.command("descend w").unwrap().0;
    assert!(descent.contains("Trekked 1 of 1 cells"), "{descent}");
    assert!(descent.contains("this drop exceeds"), "{descent}");
    assert!(!descent.contains("Return toward"), "{descent}");
    assert!(descent.contains("vitality 100%"), "{descent}");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-225, -11, -263)
    );
}

#[test]
fn recorded_coordinate_route_is_read_only_and_reuses_ordinary_treks() {
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let origin = session.player_position().unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&session);
    let command = format!("route {} {} {}", origin.x() - 6, origin.y(), origin.z() + 4);
    let report = session.command(&command).unwrap().0;
    assert!(report.contains("10 horizontal cells"), "{report}");
    assert!(report.contains("trek via w 6 s 4 rugged"), "{report}");
    assert!(report.contains("trek via s 4 w 6 rugged"), "{report}");
    let same_column = format!("route {} {} {}", origin.x(), origin.y() + 1, origin.z());
    let report = session.command(&same_column).unwrap().0;
    assert!(report.contains("elevation difference +1 m"), "{report}");
    assert!(!report.contains("trek via"), "{report}");
    let remote = session
        .command("route -9223372036854775808 0 9223372036854775807")
        .unwrap()
        .0;
    assert!(remote.contains("Beyond the 32-cell trek limit"), "{remote}");
    assert!(!remote.contains("trek via"), "{remote}");
    for invalid in ["route", "route 1 2", "route 1 two 3", "route 1 2 3 extra"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), before);
    let report = session.command("trek via s 4 w 6 rugged").unwrap().0;
    assert!(report.contains("Trekked 10 of 10 cells"), "{report}");
    let end = session.player_position().unwrap();
    assert_eq!(end.x(), origin.x() - 6);
    assert_eq!(end.z(), origin.z() + 4);
}

#[test]
fn focused_multileg_spring_search_stops_on_the_played_valley_discovery() {
    let seed = 15_774_629_623_822_712_642;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    for command in [
        "trek n 7 rugged find timber",
        "trek n 12 rugged steady",
        "gather 1 max",
        "wait work",
        "trek via e 10 s 4 rugged",
        "gather 1 max",
        "wait work",
        "build-fire",
        "feed-fire 1 2 500",
        "sleep 30",
        "wait finish",
    ] {
        assert_eq!(
            watched.command(command).unwrap(),
            manual.command(command).unwrap()
        );
    }
    let spring = VoxelCoord::new(325, -4, -154);
    let mut known: BTreeSet<_> = visible_spring_sites(&manual).into_keys().collect();
    assert!(!known.contains(&spring));
    let mut found = None;
    for (i, direction) in std::iter::repeat_n("e", 11)
        .chain(std::iter::repeat_n("n", 16))
        .enumerate()
    {
        let report = manual
            .command(&format!("trek {direction} 1 rugged steady"))
            .unwrap()
            .0;
        assert!(report.contains("Trekked 1 of 1 cells"), "{report}");
        let visible = visible_spring_sites(&manual);
        if let Some((&position, &wet)) = visible.iter().find(|entry| !known.contains(entry.0)) {
            found = Some((i + 1, position, wet));
            break;
        }
        known.extend(visible.into_keys());
    }
    let (steps, position, wet) = found.expect("played route reveals a natural spring");
    assert!(steps > 11 && steps <= 27);
    assert_eq!(position, spring);
    assert!(wet);
    let report = watched
        .command("trek via e 11 n 16 rugged spring")
        .unwrap()
        .0;
    assert!(
        report.contains("A new natural spring is visible"),
        "{report}"
    );
    assert!(report.contains("standing water"), "{report}");
    assert!(
        report.contains(&format!("Trekked {steps} of 27 cells")),
        "{report}"
    );
    assert_eq!(snapshot(&watched), snapshot(&manual));
    deep_hearth::persistence::validate_persistable_state(&watched.registries, &watched.state)
        .unwrap();
}

#[test]
fn planned_trek_route_does_not_continue_after_resident_at_turn() {
    let mut route = Session::new(24318).unwrap();
    let mut manual = Session::new(24318).unwrap();
    let report = route.command("trek via e 1 s 2").unwrap().0;
    assert!(report.contains("A resident is now visible"), "{report}");
    assert!(report.contains("Trekked 1 of 3 cells"), "{report}");
    manual.command("trek e 1 steady").unwrap();
    assert_eq!(route.player_position(), manual.player_position());
    assert_eq!(route.state.control_tick(), manual.state.control_tick());
}

#[test]
fn resident_interruption_does_not_recommend_steady_trek() {
    let mut session = Session::new(24318).unwrap();
    let (report, _) = session.command("trek e 3 steady").unwrap();
    assert!(
        report.contains("Trek stopped: A resident is now visible near your immediate position."),
        "{report}"
    );
    assert!(report.contains("Trekked 1 of 3 cells"), "{report}");
    assert!(
        report.contains("'steady' cannot suppress resident interruptions"),
        "{report}"
    );
    assert!(
        !report.contains("To continue toward a known destination"),
        "{report}"
    );
}

#[test]
fn resource_search_discovers_real_mineral_faces_and_not_buried_ore() {
    use deep_hearth::content::{FORM_ORE, MATERIAL_QUARTZ};
    use deep_hearth::world::available_visible_mineral_faces;

    let seed = 12_646_958_650_778_695_116;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let ore = CommodityKey::new(MATERIAL_QUARTZ, FORM_ORE);
    let site = VoxelCoord::new(235, 0, 151);
    let before = snapshot(&watched);
    let handbook = watched.command("materials graphite ore").unwrap().0;
    assert!(
        handbook.contains("graphite ore outcrops are most favored in iron belt"),
        "{handbook}"
    );
    assert!(
        handbook.contains("not a location or guarantee"),
        "{handbook}"
    );
    let look = watched.command("look").unwrap().0;
    assert!(look.contains("Regional geology:"), "{look}");
    assert!(!look.contains("Visible mineral face:"), "{look}");
    let scan = watched.command("look minerals graphite ore").unwrap().0;
    assert!(
        scan.contains("Deliberate mineral scan: up to 24 m"),
        "{scan}"
    );
    assert!(!scan.contains("Visible mineral face: quartz"), "{scan}");
    assert!(scan.contains("absence is not established"), "{scan}");
    assert_eq!(snapshot(&watched), before);
    assert!(available_visible_mineral_faces(&watched.registries, &watched.state).is_empty());
    let report = watched.command("trek n 32 rugged find ore").unwrap().0;
    assert!(
        report.contains("A new matching resource is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 7 of 32 cells"), "{report}");
    assert!(
        report.contains("Visible mineral face: quartz ore 1 east, 2 north, 1 down at (235,0,151)"),
        "{report}"
    );
    for step in 1..=7 {
        manual.command("trek n 1 rugged steady").unwrap();
        assert_eq!(
            available_visible_mineral_faces(&manual.registries, &manual.state)
                .contains(&(site, ore)),
            step == 7
        );
    }
    assert_eq!(snapshot(&watched), snapshot(&manual));
    // Post-hoc owner check: the same physical deposit contains a buried cell,
    // but that cell must not enter the player's observation.
    let buried = VoxelCoord::new(235, -1, 151);
    let block = watched.state.world().block_at(buried).unwrap();
    assert_eq!(
        watched
            .registries
            .world()
            .block_for_state(block)
            .unwrap()
            .excavation()
            .unwrap()
            .fragmented_commodity(),
        ore
    );
    assert!(
        !available_visible_mineral_faces(&watched.registries, &watched.state)
            .contains(&(buried, ore))
    );
    for command in ["trek e 1 rugged steady", "trek n 1 rugged steady"] {
        watched.command(command).unwrap();
    }
    let before = snapshot(&watched);
    let report = watched.command("look at 235 0 151").unwrap().0;
    assert!(
        report.contains("Pointed at quartz mineral deposit at (235,0,151)"),
        "{report}"
    );
    assert!(
        report.contains("Inspect 'gear find pick' for assembly routes"),
        "{report}"
    );
    let mining = watched.command("mine").unwrap().0;
    assert!(mining.contains("No acquired evidence here"), "{mining}");
    assert!(
        mining.contains(
            "Visible solid mineral faces use pointed block excavation, not surveyed deposit mining."
        ),
        "{mining}"
    );
    assert!(mining.contains("'break at X Y Z'"), "{mining}");
    assert!(
        mining.contains("Visible mineral face: quartz ore 1 north, 1 down at (235,0,151)"),
        "{mining}"
    );
    assert_eq!(snapshot(&watched), before);
}

#[test]
fn prospecting_watch_discovers_visible_solid_mineral_before_copper() {
    let seed = 12_646_958_650_778_695_116;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let report = watched.command("trek n 32 rugged prospect").unwrap().0;
    assert!(
        report.contains("A new mineral face is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 7 of 32 cells"), "{report}");
    assert!(
        report.contains("Visible mineral face: quartz ore"),
        "{report}"
    );
    assert!(
        !report.contains("Copper-stained weathered rock"),
        "{report}"
    );
    for _ in 0..7 {
        manual.command("trek n 1 rugged steady").unwrap();
    }
    assert_eq!(snapshot(&watched), snapshot(&manual));
    let report = watched.command("mine").unwrap().0;
    assert!(report.contains("No acquired evidence here"), "{report}");
}

#[test]
fn copper_ore_search_matches_visible_stained_rock_without_acquiring_evidence() {
    let seed = 12_646_958_650_778_695_116;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let site = VoxelCoord::new(225, 2, 131);
    let report = watched
        .command("trek n 32 rugged find COPPER ORE")
        .unwrap()
        .0;
    assert!(
        report.contains("A new matching resource is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 24 of 32 cells"), "{report}");
    assert!(
        report.contains("New matching sight: copper-stained weathered rock at (225,2,131)."),
        "{report}"
    );
    assert!(
        report.contains("Copper-stained weathered rock 9 west, 5 north, 3 up at (225,2,131)"),
        "{report}"
    );
    assert!(
        report.contains("'begin prospect copper METHOD'"),
        "{report}"
    );
    assert!(!report.contains("Finest nominal hand survey"), "{report}");
    for step in 1..=24 {
        manual.command("trek n 1 rugged steady").unwrap();
        assert_eq!(
            visible_weathered_copper_sites(&manual.registries, &manual.state).contains(&site),
            step == 24
        );
    }
    assert_eq!(snapshot(&watched), snapshot(&manual));
    for command in [
        "trek n 2 rugged steady",
        "trek w 9 rugged steady",
        "trek n 3 rugged steady",
    ] {
        watched.command(command).unwrap();
    }
    assert_eq!(watched.player_position().unwrap(), site);
    let before = snapshot(&watched);
    for command in ["look", "mine"] {
        let report = watched.command(command).unwrap().0;
        assert!(report.contains("'begin prospect copper 4'"), "{report}");
        assert!(
            report.contains("A survey may yield no mining target"),
            "{report}"
        );
    }
    let report = watched.command("mine").unwrap().0;
    assert!(report.contains("No acquired evidence here"), "{report}");
    assert_eq!(snapshot(&watched), before);
    deep_hearth::persistence::validate_persistable_state(&watched.registries, &watched.state)
        .unwrap();
}

#[test]
fn natural_quartz_excavation_explains_tool_limits_before_and_after_assembly() {
    let mut session = Session::new_natural(12_646_958_650_778_695_116).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&session);
    let catalog = session.command("gear find pick").unwrap().0;
    for (name, limit, batch) in [
        ("knapped stone pick", 500_000_000, 200),
        ("copper-reinforced stone pick", 750_000_000, 300),
        ("heavy stone quarry pick", 500_000_000, 500),
        ("copper-reinforced heavy quarry pick", 600_000_000, 750),
        ("iron mining pick", 900_000_000, 500),
    ] {
        let (_, details) = catalog.split_once(name).unwrap();
        let limits = details.lines().nth(1).unwrap();
        assert!(
            limits.contains(&format!(
                "hardness up to {limit} Pa | batch up to {batch} g"
            )),
            "{catalog}"
        );
    }
    assert_eq!(snapshot(&session), before);
    for command in [
        "trek n 3 rugged steady",
        "trek w 1 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "trek s 3 rugged steady",
        "trek e 12 rugged steady",
        "trek s 4 rugged steady",
        "trek e 3 rugged steady",
        "begin gather 1 2000",
        "wait finish",
        "craft 7",
        "wait finish",
        "craft 8",
        "wait finish",
        "assemble 6",
        "take 1",
        "equip 1",
        "trek w 3 rugged steady",
        "trek n 4 rugged steady",
        "trek w 12 rugged steady",
        "trek e 1 rugged steady",
        "trek n 8 rugged steady",
        "trek e 1 rugged steady",
    ] {
        session.command(command).unwrap();
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(235, 1, 152)
    );
    let before = snapshot(&session);
    let report = session.command("look at 235 0 151").unwrap().0;
    assert!(
        report.contains("mining hardness 700000000 Pa exceeds equipment limit 500000000 Pa"),
        "{report}"
    );
    assert!(
        report.contains("Compare nominal hardness limits in 'gear find pick'"),
        "{report}"
    );
    assert_eq!(snapshot(&session), before);
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn copper_search_trek_finds_natural_copper_without_stopping_for_other_resources() {
    let mut prospect = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    let mut manual = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    for command in [
        "trek e 5 rugged steady",
        "trek s 4 rugged steady",
        "trek w 4 rugged steady",
        "trek s 3 rugged steady",
        "trek e 9 rugged steady",
        "descend s",
        "trek s 5 rugged steady",
        "trek e 5 rugged steady",
        "trek s 7 rugged steady",
    ] {
        assert_eq!(
            prospect.command(command).unwrap(),
            manual.command(command).unwrap()
        );
    }
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&prospect);
    for invalid in ["trek s 32 prospect steady", "trek s 32 prospect prospect"] {
        assert!(prospect.command(invalid).is_err());
        assert_eq!(snapshot(&prospect), before);
    }
    let (report, _) = prospect
        .command("trek s 32 rugged find copper ore")
        .unwrap();
    assert!(report.contains("Trekked 32 of 32 cells"), "{report}");
    manual.command("trek s 32 rugged steady").unwrap();
    assert_eq!(snapshot(&prospect), snapshot(&manual));
    let site = VoxelCoord::new(-311, -6, -63);
    assert!(!visible_weathered_copper_sites(&prospect.registries, &prospect.state).contains(&site));
    let (report, _) = prospect
        .command("trek s 32 rugged find copper ore")
        .unwrap();
    assert!(
        report.contains("A new matching resource is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 6 of 32 cells"), "{report}");
    assert!(
        report.contains("Copper-stained weathered rock 10 west, 1 south, 1 down at (-311,-6,-63)"),
        "{report}"
    );
    for step in 1..=6 {
        manual.command("trek s 1 rugged steady").unwrap();
        assert_eq!(
            visible_weathered_copper_sites(&manual.registries, &manual.state).contains(&site),
            step == 6
        );
    }
    assert_eq!(snapshot(&prospect), snapshot(&manual));
    for command in ["trek w 10 rugged find copper ore", "trek s 1 rugged steady"] {
        prospect.command(command).unwrap();
    }
    assert_eq!(prospect.player_position().unwrap(), site);
    let (report, _) = prospect.command("mine").unwrap();
    assert!(report.contains("No acquired evidence here"), "{report}");
    deep_hearth::persistence::validate_persistable_state(&prospect.registries, &prospect.state)
        .unwrap();
}

#[test]
fn completed_focused_search_reports_no_new_discovery_without_changing_travel() {
    let seed = 13_648_322_770_174_371_250;
    let start = || Session::new_natural_in_habitat(seed, Some(HabitatKind::DryScrub)).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let mut steady = start();
    let (report, _) = steady.command("trek w 1 rugged steady").unwrap();
    assert!(!report.contains("search complete:"));
    let expected = snapshot(&steady);
    for (mode, outcome) in [
        (
            "water",
            "Water search complete: no newly visible water source",
        ),
        (
            "forage",
            "Forage search complete: no newly visible food source",
        ),
        (
            "prospect",
            "Prospecting search complete: no newly visible copper clue",
        ),
        (
            "find clay-rich earth",
            "Material search complete: no newly visible matching resource",
        ),
    ] {
        let mut watched = start();
        let (report, _) = watched.command(&format!("trek w 1 rugged {mode}")).unwrap();
        assert!(report.contains("Trekked 1 of 1 cells"), "{report}");
        assert!(report.contains(outcome), "{report}");
        assert!(
            report.contains("Previously visible sites are not new discoveries"),
            "{report}"
        );
        if mode == "find clay-rich earth" {
            assert!(
                report.contains("clay-rich earth lump is favored in damp grove"),
                "{report}"
            );
        }
        assert_eq!(snapshot(&watched), expected);
    }
}

#[test]
fn focused_search_recognizes_a_known_source_at_the_destination() {
    let mut watched = Session::new(42).unwrap();
    let mut steady = Session::new(42).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    for (route, mode, message) in [
        ("e 1", "steady", None),
        ("e 1", "steady", None),
        ("e 1", "steady", None),
        (
            "w 1",
            "forage",
            Some("A food landmark is at your destination"),
        ),
        (
            "e 1",
            "find timber log",
            Some("A matching resource is at your destination"),
        ),
        ("w 2", "steady", None),
        (
            "s 1",
            "water",
            Some("A water landmark is at your destination"),
        ),
    ] {
        let (report, _) = watched.command(&format!("trek {route} {mode}")).unwrap();
        steady.command(&format!("trek {route} steady")).unwrap();
        if let Some(message) = message {
            assert!(
                report.contains("search complete: no newly visible"),
                "{report}"
            );
            assert!(report.contains(message), "{report}");
        }
        assert_eq!(snapshot(&watched), snapshot(&steady));
    }
}

#[test]
fn water_search_trek_stops_at_first_new_visible_water_without_retargeting() {
    let mut watched = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    let mut manual = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    for command in [
        "trek e 5 rugged steady",
        "trek s 4 rugged steady",
        "trek w 4 rugged steady",
        "trek s 3 rugged steady",
        "trek e 9 rugged steady",
        "descend s",
        "trek s 5 rugged steady",
        "trek e 5 rugged steady",
        "trek s 7 rugged steady",
    ] {
        assert_eq!(
            watched.command(command).unwrap(),
            manual.command(command).unwrap()
        );
    }
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&watched);
    for invalid in [
        "trek e 32 water steady",
        "trek e 32 water water",
        "trek e 32 prospect water",
    ] {
        assert!(watched.command(invalid).is_err());
        assert_eq!(snapshot(&watched), before);
    }
    let known = visible_water_sites(&manual);
    assert!(!known.is_empty());
    let mut discovery_step = None;
    for step in 1..=32 {
        let (report, _) = manual.command("trek e 1 rugged steady").unwrap();
        assert!(report.contains("Trekked 1 of 1 cells"), "{report}");
        if !visible_water_sites(&manual).is_subset(&known) {
            discovery_step = Some(step);
            break;
        }
    }
    let step = discovery_step.expect("natural route must reveal another visible water source");
    let (report, _) = watched.command("trek e 32 rugged water").unwrap();
    assert!(
        report.contains("Trek stopped: A new water source is visible."),
        "{report}"
    );
    assert!(!report.contains("Water search complete: no newly visible water source"));
    assert!(
        report.contains("use 'trek DIRECTION CELLS [rugged] steady'"),
        "{report}"
    );
    assert!(
        report.contains(&format!("Trekked {step} of 32 cells")),
        "{report}"
    );
    assert_eq!(snapshot(&watched), snapshot(&manual));
    assert!(
        visible_water_sites(&watched)
            .iter()
            .any(|source| !known.contains(source))
    );
    deep_hearth::persistence::validate_persistable_state(&watched.registries, &watched.state)
        .unwrap();
}

#[test]
fn forage_trek_stops_on_new_visible_food_not_other_resources_and_matches_manual_travel() {
    let seed = 15_649_363_266_982_397_337;
    let mut watched = Session::new_natural_in_habitat(seed, Some(HabitatKind::DampGrove)).unwrap();
    let mut manual = Session::new_natural_in_habitat(seed, Some(HabitatKind::DampGrove)).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&watched);
    for invalid in [
        "trek s 8 forage water",
        "trek s 8 steady forage",
        "trek s 8 forage forage",
    ] {
        assert!(watched.command(invalid).is_err());
        assert_eq!(snapshot(&watched), before);
    }

    let initial = ForageWatch::capture(&manual);
    assert!(initial.sites.is_empty());
    assert!(initial.scents.is_empty());
    assert!(!TravelDiscoveries::capture(&manual).resources.is_empty());
    manual.command("trek s 1 rugged steady").unwrap();
    assert!(visible_food_sites(&manual).is_empty());
    manual.command("trek s 1 rugged steady").unwrap();
    let berries = (
        VoxelCoord::new(109, -7, -249),
        CommodityKey::new(
            deep_hearth::content::MATERIAL_BERRIES,
            deep_hearth::content::FORM_FOOD,
        ),
    );
    assert!(visible_food_sites(&manual).contains(&berries));
    let (report, _) = watched.command("trek s 8 rugged forage").unwrap();
    assert!(
        report.contains("Trek stopped: A new food source is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 2 of 8 cells"), "{report}");
    assert!(
        report.contains("Distant visible resource: berries"),
        "{report}"
    );
    assert_eq!(snapshot(&watched), snapshot(&manual));
    deep_hearth::persistence::validate_persistable_state(&watched.registries, &watched.state)
        .unwrap();
}

#[test]
fn resource_search_ignores_other_sightings_and_stops_at_new_matching_site() {
    let seed = 15_649_363_266_982_397_337;
    let mut watched = Session::new_natural_in_habitat(seed, Some(HabitatKind::DampGrove)).unwrap();
    let mut manual = Session::new_natural_in_habitat(seed, Some(HabitatKind::DampGrove)).unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&watched);
    for invalid in [
        "trek s 8 find",
        "trek s 8 find nonexistent-material",
        "trek s 8 steady find timber",
        "trek s 8 forage find timber",
        "trek s 8 find timber find stone",
    ] {
        assert!(watched.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&watched), before);
    }
    let (report, _) = watched
        .command("trek s 8 rugged find WOODLAND FUNGI")
        .unwrap();
    assert!(
        report.contains("Trek stopped: A new matching resource is visible."),
        "{report}"
    );
    assert!(report.contains("Trekked 3 of 8 cells"), "{report}");
    assert!(
        report.contains("trek DIRECTION CELLS [rugged] steady"),
        "{report}"
    );
    assert!(
        report.contains("Distant visible resource: edible woodland fungi"),
        "{report}"
    );
    for _ in 0..3 {
        manual.command("trek s 1 rugged steady").unwrap();
    }
    assert_eq!(snapshot(&watched), snapshot(&manual));
    deep_hearth::persistence::validate_persistable_state(&watched.registries, &watched.state)
        .unwrap();
}

#[test]
fn dietary_search_distinguishes_visible_fruit_and_protein_in_natural_world() {
    let seed = 15_649_363_266_982_397_337;
    let start = || Session::new_natural_in_habitat(seed, Some(HabitatKind::DampGrove)).unwrap();
    let mut fruit = start();
    let mut protein = start();
    let mut manual = start();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot(&protein);
    let catalog = protein.command("eat").unwrap().0;
    assert!(catalog.contains("find food grain|fruit|protein"));
    assert!(
        protein
            .command("trek s 8 rugged find food unknown")
            .is_err()
    );
    assert!(
        protein
            .command("trek s 8 forage find food protein")
            .is_err()
    );
    assert_eq!(snapshot(&protein), before);
    let report = fruit.command("trek s 8 rugged find food fruit").unwrap().0;
    assert!(report.contains("Trekked 2 of 8 cells"), "{report}");
    assert!(
        report.contains("Trek stopped: A new matching resource is visible."),
        "{report}"
    );
    for _ in 0..2 {
        manual.command("trek s 1 rugged steady").unwrap();
    }
    assert_eq!(snapshot(&fruit), snapshot(&manual));
    let report = protein
        .command("trek s 8 rugged find food PROTEIN")
        .unwrap()
        .0;
    assert!(report.contains("Trekked 3 of 8 cells"), "{report}");
    assert!(
        report.contains("Trek stopped: A new matching resource is visible."),
        "{report}"
    );
    assert!(
        report.contains("Distant visible resource: edible woodland fungi"),
        "{report}"
    );
    manual.command("trek s 1 rugged steady").unwrap();
    assert_eq!(snapshot(&protein), snapshot(&manual));
    deep_hearth::persistence::validate_persistable_state(&protein.registries, &protein.state)
        .unwrap();
}

#[test]
fn timber_search_discovers_mature_tree_without_treating_juveniles_as_timber() {
    let seed = 9_763_642_500_226_466_864;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    for command in [
        "trek e 10 rugged steady",
        "trek s 3 rugged steady",
        "trek w 16 rugged steady",
    ] {
        watched.command(command).unwrap();
        manual.command(command).unwrap();
    }
    let timber = BTreeSet::from([CommodityKey::new(MATERIAL_WOOD, FORM_LOG)]);
    assert!(
        available_visible_generated_trees(&watched.registries, &watched.state)
            .any(|tree| tree.is_juvenile())
    );
    assert!(matching_tree_sites(&watched, &timber).is_empty());
    let report = watched
        .command("trek s 12 rugged find timber log")
        .unwrap()
        .0;
    assert!(
        report.contains("Trek stopped: A new mature tree is visible (timber felling)."),
        "{report}"
    );
    assert!(report.contains("Trekked 2 of 12 cells"), "{report}");
    assert!(report.contains("Visible pinyon pine"), "{report}");
    assert!(report.contains("New tree at (51,0,-55)"), "{report}");
    assert!(report.contains("'gear find adze'"), "{report}");
    let site = VoxelCoord::new(51, 0, -55);
    assert!(matching_tree_sites(&watched, &timber).contains(&site));
    manual.command("trek s 1 rugged steady").unwrap();
    assert!(matching_tree_sites(&manual, &timber).is_empty());
    manual.command("trek s 1 rugged steady").unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    assert_eq!(snapshot(&watched), snapshot(&manual));
    let mut watch = DiscoveryWatch::capture(&watched, TrekAttention::ResourceSearch(timber));
    assert_eq!(watch.observe(&watched), None);
}

#[test]
fn focused_stone_search_names_the_new_sight_not_the_previously_visible_site() {
    let mut session =
        Session::new_natural_in_habitat(1_837_596_006, Some(HabitatKind::DampGrove)).unwrap();
    let report = session.command("trek w 6 rugged find stone").unwrap().0;
    assert!(report.contains("Trekked 2 of 6 cells"), "{report}");
    assert!(
        report.contains("New matching sight: stone at (-223,-10,-267)."),
        "{report}"
    );
    assert!(
        !report.contains("New matching sight: stone at (-223,-9,-255)."),
        "{report}"
    );
}

#[test]
fn final_cell_discovery_reports_arrival_instead_of_a_shortened_trek() {
    let seed = 16_920_304_271_126_549_897;
    let mut watched = Session::new_natural(seed).unwrap();
    let mut manual = Session::new_natural(seed).unwrap();
    let (report, _) = watched.command("trek n 11 rugged").unwrap();
    assert!(report.contains("Trekked 11 of 11 cells"), "{report}");
    assert!(
        report.contains("Trek complete; arrival observation: A new forage scent is noticeable."),
        "{report}"
    );
    assert!(!report.contains("Trek stopped:"), "{report}");
    manual.command("trek n 11 rugged steady").unwrap();
    let snapshot = |session: &Session| {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    assert_eq!(snapshot(&watched), snapshot(&manual));
}

#[test]
fn forage_watch_remembers_food_across_occlusion_and_notices_new_scent_categories() {
    let food = (
        VoxelCoord::new(1, 0, 0),
        CommodityKey::new(
            deep_hearth::content::MATERIAL_BERRIES,
            deep_hearth::content::FORM_FOOD,
        ),
    );
    let snapshot = |sites, scents| ForageWatch { sites, scents };
    let mut watch = snapshot(BTreeSet::from([food]), BTreeSet::new());
    assert_eq!(
        watch.observe(snapshot(BTreeSet::new(), BTreeSet::new())),
        None
    );
    assert_eq!(
        watch.observe(snapshot(BTreeSet::from([food]), BTreeSet::new())),
        None
    );
    assert_eq!(
        watch.observe(snapshot(
            BTreeSet::from([food]),
            BTreeSet::from([ForageScentKind::SweetFruit])
        )),
        Some("A new forage scent is noticeable.")
    );
    assert_eq!(
        watch.observe(snapshot(
            BTreeSet::from([food]),
            BTreeSet::from([ForageScentKind::SweetFruit])
        )),
        None
    );
}

#[test]
fn approaching_already_visible_stone_does_not_interrupt_trek_as_a_discovery() {
    let mut session =
        Session::new_natural_in_habitat(20, Some(HabitatKind::MixedWoodland)).unwrap();
    let initial = TravelDiscoveries::capture(&session);
    let origin = session.player_position().unwrap();
    let stone = (
        VoxelCoord::new(origin.x() - 14, origin.y() - 2, origin.z() + 1),
        CommodityKey::new(
            deep_hearth::content::MATERIAL_STONE,
            deep_hearth::content::FORM_LUMP,
        ),
    );
    assert!(initial.resources.contains(&stone));
    assert!(!initial.close_to(stone.0));

    let (report, _) = session.command("trek w 5").unwrap();
    assert!(report.contains("Trekked 5 of 5 cells"), "{report}");
    let arrived = TravelDiscoveries::capture(&session);
    assert!(arrived.resources.contains(&stone));
    assert!(arrived.close_to(stone.0));
    assert!(
        !report.contains("A new loose resource is visible"),
        "{report}"
    );
}

#[test]
fn an_unseen_nearby_landmark_or_new_scent_interrupts_but_known_cues_do_not() {
    let origin = VoxelCoord::new(0, 0, 0);
    let material = CommodityKey::new(
        deep_hearth::content::MATERIAL_WOOD,
        deep_hearth::content::FORM_LOG,
    );
    let far_resource = (VoxelCoord::new(17, 0, 0), material);
    let near_resource = (VoxelCoord::new(3, 0, 0), material);
    let snapshot = |observer, resources, scents| TravelDiscoveries {
        observer: Some(observer),
        resources,
        water: BTreeSet::new(),
        copper: BTreeSet::new(),
        minerals: BTreeSet::new(),
        scents,
    };
    let previous = snapshot(origin, BTreeSet::from([far_resource]), BTreeSet::new());
    let now_close = snapshot(
        VoxelCoord::new(5, 0, 0),
        BTreeSet::from([far_resource]),
        BTreeSet::new(),
    );
    assert_eq!(previous.attention(&now_close), None);
    let newly_visible = snapshot(
        VoxelCoord::new(5, 0, 0),
        BTreeSet::from([far_resource, near_resource]),
        BTreeSet::new(),
    );
    assert_eq!(
        previous.attention(&newly_visible),
        Some("A new loose resource is visible.")
    );
    let distant_new = snapshot(
        origin,
        BTreeSet::from([far_resource, (VoxelCoord::new(19, 0, 0), material)]),
        BTreeSet::new(),
    );
    assert_eq!(previous.attention(&distant_new), None);
    let new_scent = snapshot(
        origin,
        BTreeSet::from([far_resource]),
        BTreeSet::from([ForageScentKind::SweetFruit]),
    );
    assert_eq!(
        previous.attention(&new_scent),
        Some("A new forage scent is noticeable.")
    );
}

#[test]
fn discovery_attention_uses_minimum_cardinal_detour_not_square_sight_range() {
    let origin = VoxelCoord::new(0, 0, 0);
    let commodity = CommodityKey::new(
        deep_hearth::content::MATERIAL_WOOD,
        deep_hearth::content::FORM_LOG,
    );
    let previous = TravelDiscoveries {
        observer: Some(origin),
        resources: BTreeSet::new(),
        water: BTreeSet::new(),
        copper: BTreeSet::new(),
        minerals: BTreeSet::new(),
        scents: BTreeSet::new(),
    };
    let sighting = |position| TravelDiscoveries {
        observer: Some(origin),
        resources: BTreeSet::from([(position, commodity)]),
        water: BTreeSet::new(),
        copper: BTreeSet::new(),
        minerals: BTreeSet::new(),
        scents: BTreeSet::new(),
    };

    assert_eq!(
        previous.attention(&sighting(VoxelCoord::new(12, 0, 12))),
        None,
        "a diagonal site requiring 24 cardinal steps cannot interrupt a 12-step discovery radius"
    );
    assert_eq!(
        previous.attention(&sighting(VoxelCoord::new(8, 0, 5))),
        None
    );
    assert_eq!(
        previous.attention(&sighting(VoxelCoord::new(8, 0, 4))),
        Some("A new loose resource is visible."),
        "the radius includes its exact 12-step boundary"
    );
    assert_eq!(
        previous.attention(&sighting(VoxelCoord::new(12, 0, 0))),
        Some("A new loose resource is visible.")
    );
    let mineral_sighting = |position| TravelDiscoveries {
        resources: BTreeSet::new(),
        minerals: BTreeSet::from([(
            position,
            CommodityKey::new(deep_hearth::content::MATERIAL_QUARTZ, FORM_ORE),
        )]),
        ..sighting(position)
    };
    assert_eq!(
        previous.attention(&mineral_sighting(VoxelCoord::new(8, 0, 5))),
        None
    );
    assert_eq!(
        previous.attention(&mineral_sighting(VoxelCoord::new(8, 0, 4))),
        Some("A new mineral face is visible.")
    );
}

#[test]
fn previously_sighted_landmarks_do_not_become_false_discoveries_after_occlusion() {
    let material = CommodityKey::new(
        deep_hearth::content::MATERIAL_WOOD,
        deep_hearth::content::FORM_LOG,
    );
    let resource = (VoxelCoord::new(4, 0, 0), material);
    let copper = VoxelCoord::new(5, 0, 0);
    let mineral = (
        VoxelCoord::new(6, 0, 0),
        CommodityKey::new(deep_hearth::content::MATERIAL_QUARTZ, FORM_ORE),
    );
    let mut history = TravelDiscoveries {
        observer: Some(VoxelCoord::new(0, 0, 0)),
        resources: BTreeSet::from([resource]),
        water: BTreeSet::new(),
        copper: BTreeSet::from([copper]),
        minerals: BTreeSet::from([mineral]),
        scents: BTreeSet::from([ForageScentKind::SweetFruit]),
    };
    let occluded = TravelDiscoveries {
        observer: Some(VoxelCoord::new(1, 0, 0)),
        resources: BTreeSet::new(),
        water: BTreeSet::new(),
        copper: BTreeSet::new(),
        minerals: BTreeSet::new(),
        scents: BTreeSet::new(),
    };
    assert_eq!(history.observe(occluded), None);
    let reappeared = TravelDiscoveries {
        observer: Some(VoxelCoord::new(2, 0, 0)),
        resources: BTreeSet::from([resource]),
        water: BTreeSet::new(),
        copper: BTreeSet::from([copper]),
        minerals: BTreeSet::from([mineral]),
        scents: BTreeSet::new(),
    };
    assert_eq!(history.observe(reappeared), None);
    assert!(history.resources.contains(&resource));
    assert!(history.copper.contains(&copper));
    assert!(history.minerals.contains(&mineral));

    // Windborne cues are transient: losing and later reacquiring a scent is
    // a legitimate new observation, unlike rediscovering a known landmark.
    assert_eq!(
        history.observe(TravelDiscoveries {
            observer: Some(VoxelCoord::new(3, 0, 0)),
            resources: BTreeSet::from([resource]),
            water: BTreeSet::new(),
            copper: BTreeSet::from([copper]),
            minerals: BTreeSet::from([mineral]),
            scents: BTreeSet::from([ForageScentKind::SweetFruit]),
        }),
        Some("A new forage scent is noticeable.")
    );
}

#[test]
fn once_visible_water_is_not_rediscovered_when_the_same_source_returns_to_sight() {
    let mut session = Session::new(24318).unwrap();
    session.command("e 20").unwrap();
    session.command("wait 10").unwrap();
    let mut history = TravelDiscoveries::capture(&session);
    let visible_water = history.water.clone();
    assert!(
        visible_water
            .iter()
            .any(|(position, _)| history.close_to(*position)),
        "the opening branch must expose at least one actionable water sighting"
    );
    let observer = history.observer;
    let resources = history.resources.clone();
    let copper = history.copper.clone();
    let scents = history.scents.clone();
    assert_eq!(
        history.observe(TravelDiscoveries {
            observer,
            resources: resources.clone(),
            water: BTreeSet::new(),
            copper: copper.clone(),
            minerals: BTreeSet::new(),
            scents: scents.clone(),
        }),
        None
    );
    assert_eq!(history.water, visible_water);
    assert_eq!(
        history.observe(TravelDiscoveries {
            observer,
            resources,
            water: visible_water.clone(),
            copper,
            minerals: BTreeSet::new(),
            scents,
        }),
        None
    );
    assert_eq!(
        history.water, visible_water,
        "repeated sightings must not create duplicate landmark records"
    );
}
