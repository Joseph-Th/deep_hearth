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
    assert!(run(&mut session, "garden").contains("shrub n w | wild nuts | ready"));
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
        assert_eq!(run(&mut session, "wait 7200"), run(&mut copy, "wait 7200"));
        let report = run(&mut session, "garden");
        assert_eq!(report, run(&mut copy, "garden"));
        if report.contains("here: wild nuts (transplanted) | ripe crop") {
            ripe = true;
            break;
        }
    }
    assert!(ripe);
    assert_eq!(snapshot(&session), snapshot(&copy));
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
