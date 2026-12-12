//! Ordinary harvest, cross-chunk garden establishment, regrowth and winter provisions.

use super::*;
use deep_hearth::surface::{ShrubTransplantError, validate_transplant_shrub};

fn relocate(session: &mut Session, command: &str) {
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(run(session, command).contains("Transplanted stripped shrub"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
}

fn assert_invalid_histories(session: &Session) {
    let saved: serde_json::Value = serde_json::from_slice(&snapshot(session)).unwrap();
    let resources = saved["state"]["systems"]["surface"]["resources"]
        .as_object()
        .unwrap();
    let key = resources
        .iter()
        .find(|(_, r)| r["shrub_moves"].as_array().is_some_and(|a| a.len() >= 5))
        .unwrap()
        .0
        .clone();
    for variant in 0..5 {
        let mut forged = saved.clone();
        let record = &mut forged["state"]["systems"]["surface"]["resources"][&key];
        match variant {
            0 => record["shrub_moves"] = serde_json::json!([]),
            1 => {
                record["shrub_moves"][0]["to"] =
                    serde_json::to_value(VoxelCoord::new(1000, 2, 8)).unwrap()
            }
            2 => {
                record["shrub_moves"][1]["revision"] = record["shrub_moves"][0]["revision"].clone()
            }
            3 => record["shrub_moves"][0]["at"] = serde_json::json!(u64::MAX),
            _ => record["shrub_moves"][4]["to"] = record["shrub_moves"][3]["to"].clone(),
        }
        let loaded = serde_json::from_value::<LoadedSaveEnvelope>(forged).unwrap();
        assert!(
            loaded.into_state(&session.registries).is_err(),
            "accepted invalid history {variant}"
        );
    }
    let mut missing = saved;
    missing["state"]["systems"]["surface"]["resources"][&key]
        .as_object_mut()
        .unwrap()
        .remove("shrub_moves");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(missing).is_err());
}

#[test]
fn natural_fungal_colony_harvest_relocation_and_replay() {
    use deep_hearth::world::HabitatKind;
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
        "trek e 3 rugged steady",
        "trek n 10 rugged steady",
        "trek e 1 rugged steady",
        "trek s 1 rugged steady",
    ] {
        run(&mut session, command);
    }
    let origin = VoxelCoord::new(262, 5, -245);
    assert_eq!(session.player_position().unwrap(), origin);
    let before = snapshot(&session);
    assert!(session.command("fungus here n").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "gather 1 max");
    assert!(run(&mut session, "wait finish").contains("134.409 g collected"));
    let garden = run(&mut session, "garden");
    assert!(
        garden.contains("fungus here n | edible woodland fungi | ready"),
        "{garden}"
    );
    assert!(garden.contains("84m 0s more"), "{garden}");
    let before = snapshot(&session);
    assert!(session.command("shrub here n").is_err());
    assert_eq!(snapshot(&session), before);
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let mut copy = replay(&session);
    for branch in [&mut session, &mut copy] {
        let receipt = run(branch, "fungus here n");
        assert!(
            receipt.contains("Transplanted harvested fungal colony"),
            "{receipt}"
        );
        assert!(receipt.contains("n: edible woodland fungi (transplanted)"));
        assert!(receipt.contains("84m 0s more"));
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            total
        );
        assert!(run(branch, "look").contains("Dormant edible woodland fungi colony 1 north"));
        deep_hearth::persistence::validate_persistable_state(&branch.registries, &branch.state)
            .unwrap();
    }
    assert_eq!(snapshot(&session), snapshot(&copy));
    assert_eq!(snapshot(&session), snapshot(&replay(&session)));
}

#[test]
fn natural_tuber_harvest_and_transplant_commands() {
    use deep_hearth::world::HabitatKind;
    let mut session = Session::new_natural_in_habitat(32, Some(HabitatKind::DryScrub)).unwrap();
    run(&mut session, "trek via e 4 s 1 rugged");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(75, 3, 59)
    );
    assert!(run(&mut session, "garden").contains("gather the remaining ripe crop"));
    run(&mut session, "gather 1 max");
    finish(&mut session);
    let garden = run(&mut session, "garden");
    let command = garden
        .lines()
        .filter_map(|line| line.trim().split_once(" | "))
        .find(|(command, detail)| {
            command.starts_with("tuber here ") && detail == &"wild tubers | ready"
        })
        .map(|(command, _)| command.to_owned())
        .unwrap_or_else(|| panic!("no ready transplant: {garden}"));
    let before = snapshot(&session);
    assert!(
        session
            .command(&command.replacen("tuber", "shrub", 1))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let mut copy = replay(&session);
    for branch in [&mut session, &mut copy] {
        let receipt = run(branch, &command);
        assert!(
            receipt.contains("Transplanted harvested tuber patch"),
            "{receipt}"
        );
        assert_eq!(
            calculate_matter_accounting(&branch.state).unwrap().total(),
            matter
        );
        assert!(run(branch, "look").contains("Dormant wild tubers patch"));
    }
    assert_eq!(snapshot(&session), snapshot(&copy));
    assert_eq!(snapshot(&session), snapshot(&replay(&session)));
}

#[test]
fn natural_annual_seed_recovery_and_bounded_crop_watch() {
    use deep_hearth::world::HabitatKind;
    let mut session = Session::new_natural_in_habitat(12, Some(HabitatKind::DryScrub)).unwrap();
    run(&mut session, "trek via n 4 e 19 rugged");
    run(&mut session, "gather 1 max");
    finish(&mut session);
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let planted = run(&mut session, "plant 1 w");
    assert!(planted.contains("10d 0h 0m 0s more"), "{planted}");
    assert!(planted.contains("recover-seed w | 100 g grain | ready"));
    let before = snapshot(&session);
    for command in ["wait crop w 0", "wait crop w 721", "wait crop w invalid"] {
        assert!(session.command(command).is_err());
        assert_eq!(snapshot(&session), before);
    }
    let mut copy = replay(&session);
    let starting = session.state.control_tick().value();
    let watch = run(&mut session, "wait crop w 1");
    assert_eq!(watch, run(&mut copy, "wait crop w 1"));
    assert!(
        watch.contains("Crop watch reached its 1-minute limit"),
        "{watch}"
    );
    assert_eq!(session.state.control_tick().value() - starting, 1200);
    assert_eq!(snapshot(&session), snapshot(&copy));
    let recovered = run(&mut session, "recover-seed w");
    assert!(recovered.contains("Recovered 100 g"));
    assert!(recovered.contains("plant 1 w | 100 g grain | fertility 100% | ready"));
    assert_eq!(recovered, run(&mut copy, "recover-seed w"));
    assert!(run(&mut session, "inventory").contains("286.159 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    assert_eq!(snapshot(&session), snapshot(&copy));
    run(&mut session, "plant 1 w");
    let starting = session.state.control_tick().value();
    let watch = run(&mut session, "wait crop w 720");
    assert!(watch.contains("Crop watch interrupted"), "{watch}");
    assert!(session.state.control_tick().value() - starting < 720 * 1200);
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_crop_watch_interrupts_for_cold_and_preserves_selected_plot() {
    use deep_hearth::surface::player_shrub_plots;
    use deep_hearth::world::HabitatKind;
    let mut session =
        Session::new_natural_in_habitat(1837596006, Some(HabitatKind::DryScrub)).unwrap();
    for command in [
        "trek e 6 rugged steady",
        "trek s 1 rugged steady",
        "begin gather 1 max",
        "wait finish",
        "fungus here e",
    ] {
        run(&mut session, command);
    }
    let selected = player_shrub_plots(&session.registries, &session.state)
        .into_iter()
        .find(|plot| plot.position == VoxelCoord::new(168, 6, 147))
        .unwrap();
    assert!(selected.can_watch());
    let before = snapshot(&session);
    assert!(session.command("wait crop here").is_err());
    assert_eq!(snapshot(&session), before);
    let mut copy = replay(&session);
    let watch = run(&mut session, "wait crop e");
    assert_eq!(watch, run(&mut copy, "wait crop e"));
    assert!(watch.contains("Crop watch interrupted"), "{watch}");
    assert!(watch.contains("warmth:"), "{watch}");
    assert_eq!(snapshot(&session), snapshot(&copy));
    let observed = deep_hearth::surface::player_shrub_plot(
        &session.registries,
        &session.state,
        selected.resource,
        selected.position,
    )
    .unwrap();
    assert!(!observed.ripe);
    assert!(session.state.player_work().active().is_none());
    let before = snapshot(&session);
    assert!(session.command("wait crop e").is_err());
    assert_eq!(snapshot(&session), before);
}

#[test]
fn natural_shrub_crosses_uneven_terrain_through_local_terrace_moves() {
    let mut session = Session::new_natural(2_937_288_351_431_155_260).unwrap();
    for command in [
        "trek e 5 rugged steady",
        "trek s 4 rugged steady",
        "trek w 4 rugged steady",
        "trek s 3 rugged steady",
        "trek e 9 rugged steady",
        "descend s",
        "trek s 5 rugged steady",
        "trek e 21 rugged steady",
        "trek s 3 rugged steady",
        "gather 1 max repeat 2",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-285, 0, -106)
    );
    relocate(&mut session, "shrub here w");
    for command in [
        "trek w 2 rugged steady",
        "trek n 1 rugged steady",
        "trek e 1 rugged steady",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-286, 1, -107)
    );
    let menu = run(&mut session, "garden");
    assert!(menu.contains("shrub s-1 n-1 | wild nuts | ready"), "{menu}");
    let before = snapshot(&session);
    assert!(session.command("shrub s-1 n-2").is_err());
    assert!(matches!(
        validate_transplant_shrub(
            &session.registries,
            &session.state,
            VoxelCoord::new(-286, 0, -106),
            VoxelCoord::new(-286, -1, -108)
        ),
        Err(ShrubTransplantError::OutOfReach)
    ));
    assert_eq!(before, snapshot(&session));
    relocate(&mut session, "shrub s-1 n-1");
    run(&mut session, "trek n 1 rugged steady");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(-286, 0, -108)
    );
    let menu = run(&mut session, "garden");
    assert!(
        menu.contains("shrub here n-1 | wild nuts | ready"),
        "{menu}"
    );
    let mut restored = replay(&session);
    for branch in [&mut session, &mut restored] {
        relocate(branch, "shrub here n-1");
        run(branch, "trek n 1 rugged steady");
        assert_eq!(
            branch.player_position().unwrap(),
            VoxelCoord::new(-286, -1, -109)
        );
        assert!(run(branch, "garden").contains("here: wild nuts (transplanted)"));
        relocate(branch, "shrub here s+1");
        assert!(run(branch, "garden").contains("s+1: wild nuts (transplanted)"));
    }
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert_eq!(snapshot(&session), snapshot(&replay(&session)));
}

#[test]
fn gathered_shrub_moves_across_chunks_regrows_and_provides_winter_food() {
    let mut session = Session::new(24318).unwrap();
    run(&mut session, "trek e 10 steady");
    run(&mut session, "trek e 10 steady");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(19, 2, 8)
    );
    let before = snapshot(&session);
    assert!(run(&mut session, "garden").contains("gather the remaining ripe crop"));
    assert!(session.command("shrub n w").is_err());
    assert_eq!(before, snapshot(&session));
    run(&mut session, "trek n 1 steady");
    assert!(run(&mut session, "gather").contains("1095.756 g"));
    for command in [
        "begin gather 1 500",
        "begin gather 1 500",
        "begin gather 1 95.756",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    run(&mut session, "trek s 1 steady");
    let before = snapshot(&session);
    let garden = run(&mut session, "garden");
    assert!(garden.contains("shrub n w | wild nuts | ready"));
    assert!(garden.contains("basin seepage"), "{garden}");
    let plot = deep_hearth::surface::player_shrub_plots(&session.registries, &session.state)
        .into_iter()
        .find(|plot| plot.position == VoxelCoord::new(19, 2, 7))
        .unwrap();
    let forecast = plot
        .forecast
        .expect("opening nut shrub has a viable recovery forecast");
    assert!(
        garden.contains(&format!(
            "{} g (dry {} g; {} ml temporary root-water uptake)",
            view::grams(forecast.total_crop),
            view::grams(forecast.dry_crop),
            view::milliliters(forecast.water_uptake)
        )),
        "{garden}"
    );
    assert_eq!(snapshot(&session), before);
    for invalid in ["shrub n s", "shrub n n", "shrub w n", "shrub n far"] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(before, snapshot(&session));
    }
    let stale = validate_transplant_shrub(
        &session.registries,
        &session.state,
        VoxelCoord::new(19, 2, 7),
        VoxelCoord::new(18, 2, 8),
    )
    .unwrap();
    let mut copy = replay(&session);
    relocate(&mut session, "shrub n w");
    relocate(&mut copy, "shrub n w");
    assert_eq!(snapshot(&session), snapshot(&copy));
    let before = snapshot(&session);
    assert_eq!(
        stale.commit(&session.registries, &mut session.state),
        Err(ShrubTransplantError::StaleAction)
    );
    assert_eq!(before, snapshot(&session));
    for _ in 0..3 {
        run(&mut session, "trek w 2 steady");
        relocate(&mut session, "shrub e w");
    }
    run(&mut session, "trek w 2 steady");
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(11, 2, 8)
    );
    relocate(&mut session, "shrub e s");
    assert_invalid_histories(&session);
    assert!(run(&mut session, "garden").contains("s: wild nuts (transplanted)"));
    for command in [
        "begin gather 1 3000",
        "build-fire",
        "trek s 1 steady",
        "trek w 1 steady",
        "begin gather 1 4000",
        "trek e 1 steady",
        "trek n 1 steady",
        "feed-fire 1 3",
        "feed-fire 1 3",
        "trek s 1 steady",
    ] {
        run(&mut session, command);
        finish(&mut session);
    }
    assert_eq!(
        session.player_position().unwrap(),
        VoxelCoord::new(11, 2, 9)
    );
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let mut copy = replay(&session);
    let mut ripe = false;
    for _ in 0..24 {
        let watch = run(&mut session, "wait crop here");
        assert_eq!(watch, run(&mut copy, "wait crop here"));
        let report = run(&mut session, "garden");
        assert_eq!(report, run(&mut copy, "garden"));
        if report.contains("here: wild nuts (transplanted) | ripe crop") {
            assert!(watch.contains("Selected crop is now ripe"), "{watch}");
            ripe = true;
            break;
        }
        assert!(
            watch.contains("Crop watch reached its one-hour limit"),
            "{watch}"
        );
    }
    assert!(ripe);
    assert_eq!(snapshot(&session), snapshot(&copy));
    let before = snapshot(&session);
    assert!(run(&mut session, "wait crop here").contains("already ripe"));
    assert!(session.command("wait crop far").is_err());
    assert_eq!(snapshot(&session), before);
    assert!(run(&mut session, "gather").contains("273.939 g"));
    run(&mut session, "begin gather 1 273.939");
    finish(&mut session);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    run(&mut session, "begin craft 109 2 from 1");
    finish(&mut session);
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = session
        .state
        .inventory()
        .get_stockpile(view.carried().stockpile())
        .unwrap();
    assert_eq!(
        pack.get_mass(CommodityKey::new(
            MATERIAL_WILD_NUTS,
            FORM_WINTER_PROVISIONS
        )),
        Mass::from_milligrams(900_000)
    );
    assert_eq!(
        pack.get_mass(CommodityKey::new(MATERIAL_WILD_NUTS, FORM_CHIP)),
        Mass::from_milligrams(100_000)
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    // A one-cell move from beneath the player's feet is legal, avoiding the
    // checkerboard parity constraint of two-neighbor-only transplanting.
    let menu = run(&mut session, "garden");
    let choice = menu
        .lines()
        .find(|l| l.contains("shrub here ") && l.ends_with("ready"))
        .expect("at least one unoccupied neighboring soil site");
    let command = choice.trim().split(" | ").next().unwrap().to_owned();
    let before = snapshot(&session);
    let mut copy = replay(&session);
    relocate(&mut session, &command);
    relocate(&mut copy, &command);
    assert_ne!(snapshot(&session), before);
    assert_eq!(snapshot(&session), snapshot(&copy));
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}
