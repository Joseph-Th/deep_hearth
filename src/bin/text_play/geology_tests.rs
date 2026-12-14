//! End-to-end evidence acquisition and finite ore extraction in the ordinary seeded world.

use super::*;
use deep_hearth::content::MATERIAL_COPPER;
use deep_hearth::geology::{GeologicalEvidenceConsistency, assess_geological_knowledge};
use deep_hearth::matter::calculate_matter_accounting;
use deep_hearth::mining::{MiningTargetRequest, resolve_mining_target};

fn carried_stack(session: &Session, material_name: &str) -> usize {
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    inventory
        .carried()
        .stacks()
        .iter()
        .position(|stack| {
            session
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some(material_name)
        })
        .map_or_else(
            || panic!("carried stack {material_name} was not acquired"),
            |index| index + 1,
        )
}

#[test]
fn ordinary_stone_column_construction_and_recovery_conserve_mass() {
    use deep_hearth::content::BasicStructuralMember;
    use deep_hearth::structural::StructuralLifecycle;

    let mut session = Session::new(24318).unwrap();
    move_along(
        &mut session,
        &["e 20", "wait 10", "e 20", "wait 10", "e 20", "wait 10"],
    );
    run(&mut session, "begin gather 1 max repeat 2");
    run(&mut session, "wait boundary");
    let matter = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let catalog = run(&mut session, "plan-at");
    assert!(catalog.contains("7950 g per column"), "{catalog}");
    exercise_pointed_stone_column(&mut session, &catalog);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&before)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    let build = catalog
        .lines()
        .find_map(|line| {
            let (command, status) = line.trim().split_once(" | ")?;
            (command.starts_with("build-at ") && status == "ready").then_some(command)
        })
        .unwrap_or_else(|| panic!("no admissible stone column: {catalog}"));
    let preview = run(&mut session, &build.replace("build-at", "plan-at"));
    assert!(
        preview.contains("grounded stone compression column"),
        "{preview}"
    );
    assert_eq!(snapshot(&session), before);
    assert!(run(&mut session, build).contains("Stone column construction started"));
    let pending = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(snapshot(&session), pending);
    assert!(finish_work(&mut session).contains("now load-bearing"));
    let member = session.state.structures().elements().next().unwrap();
    let mass = BasicStructuralMember::StoneColumn
        .required_mass(session.registries.materials())
        .unwrap();
    assert_eq!(member.embodied_mass(), mass);
    assert_eq!(member.lifecycle(), StructuralLifecycle::Active);
    assert!(member.is_grounded());
    assert!(!member.geometry().covers_horizontal_footprint());
    let id = member.id().value();
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    run(&mut session, &format!("dismantle-member {id}"));
    assert!(finish_work(&mut session).contains("Recovered 7950 g"));
    assert!(session.state.structures().elements().next().is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

fn exercise_pointed_stone_column(session: &mut Session, catalog: &str) {
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let stack = carried_stack(session, "stone");
    run(session, &format!("select {stack}"));
    let before = snapshot(session);
    let mut aim = None;
    for line in catalog.lines().filter(|line| line.ends_with(" | ready")) {
        let Some((command, _)) = line.trim().split_once(" | ") else {
            continue;
        };
        let parts = command.split_whitespace().collect::<Vec<_>>();
        if parts.len() != 5 || parts[0] != "build-at" {
            continue;
        }
        let floor_y = parts[3].parse::<i64>().unwrap() - 1;
        let at = format!("at {} {floor_y} {}", parts[2], parts[4]);
        if run(session, &format!("look {at}")).contains("Stone column target:") {
            aim = Some(at);
            break;
        }
    }
    let aim = aim.unwrap_or_else(|| panic!("no pointed column target among: {catalog}"));
    assert_eq!(snapshot(session), before);
    let receipt = run(session, &format!("use {aim}"));
    assert!(
        receipt.contains("Action queued") || receipt.contains("Structural construction started"),
        "{receipt}"
    );
    let report = run(session, "wait finish");
    assert!(report.contains("now load-bearing"), "{report}");
    let member = session.state.structures().elements().next().unwrap();
    assert_eq!(member.embodied_mass().milligrams(), 7_950_000);
    assert!(session.state.energy().stores().next().is_none());
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

#[test]
fn mixed_stone_shelter_recovers_into_ground_when_pack_is_full() {
    use deep_hearth::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};

    let mut session = Session::new(24318).unwrap();
    move_along(
        &mut session,
        &[
            "e 20",
            "wait 10",
            "e 20",
            "wait 10",
            "e 20",
            "wait 10",
            "begin gather 1 max repeat 2",
            "wait boundary",
            "select 1",
            "use e-down",
            "wait finish",
            "w 20",
            "wait 10",
            "s 20",
            "wait 10",
            "begin gather 1 5000 repeat 4",
            "craft 14 9",
            "wait finish",
            "n 20",
            "wait 10",
            "e 20",
            "wait 10",
            "wait boundary",
            "center",
            "wait boundary",
            "build-at 2 12 3 8",
            "wait finish",
            "build-at 2 12 4 8",
            "wait finish",
            "build-at 4 11 4 8",
            "wait finish",
        ],
    );
    assert_eq!(
        assess_player_overhead_cover(&session.registries, &session.state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    assert_eq!(session.state.structures().elements().count(), 4);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    assert!(
        session
            .command("dismantle-member 1")
            .unwrap_err()
            .contains("still supports dependent members")
    );
    assert_eq!(snapshot(&session), before);
    for id in [4, 3, 2] {
        run(&mut session, &format!("dismantle-member {id}"));
        assert!(finish_work(&mut session).contains("Recovered"));
    }
    let before = snapshot(&session);
    let error = session.command("dismantle-member 1").unwrap_err();
    assert!(
        error.contains("Recovery needs 7950 g free; only 4087.327 g available"),
        "{error}"
    );
    assert!(error.contains("use 'ground' and 'structures'"), "{error}");
    assert!(run(&mut session, "structures").contains(&error));
    assert_eq!(snapshot(&session), before);
    run(&mut session, "ground");
    assert!(run(&mut session, "structures").contains("dismantle-member 1 to 1 | ready"));
    run(&mut session, "dismantle-member 1 to 1");
    assert!(finish_work(&mut session).contains("Recovered 7950 g"));
    assert!(session.state.structures().elements().next().is_none());
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        inventory.local_containers()[0].stacks()[0]
            .mass()
            .milligrams(),
        7_950_000
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_copper_scavenging_recovers_residue_once_and_conserves_matter() {
    use deep_hearth::content::{
        FORM_CRUSHED, FORM_EXHAUSTED_TAILINGS, FORM_NATIVE_METAL, MATERIAL_STONE,
    };
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    let mut session = Session::new_natural(8_432_385_042_378_963_818).unwrap();
    move_along(
        &mut session,
        &[
            "trek via e 4 n 1 rugged",
            "gather 1 max",
            "wait finish",
            "trek via w 4 n 9 rugged",
            "gather 1 max",
            "wait finish",
            "begin craft 8",
            "wait finish",
            "begin craft 7",
            "wait finish",
            "assemble 6",
            "take 1",
            "trek n 20 rugged find copper ore",
            "trek e 24 rugged find copper ore",
            "trek s 32 rugged find copper ore",
            "trek via n 11 e 8 rugged",
            "begin prospect copper 4",
            "wait finish",
        ],
    );
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    move_along(
        &mut session,
        &[
            "mine copper 200 with 1 repeat 2",
            "dress 15 5 100 repeat 4",
            "build-fire",
            "feed-fire 1 1",
        ],
    );
    let before = snapshot(&session);
    assert!(
        session
            .command("dress 137 5 100")
            .unwrap_err()
            .contains("requires stone as the primary feed material")
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "dress 13 5 200 repeat 2");
    let pack = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stockpile();
    let native = CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL);
    let crushed = CommodityKey::new(MATERIAL_STONE, FORM_CRUSHED);
    let exhausted = CommodityKey::new(MATERIAL_STONE, FORM_EXHAUSTED_TAILINGS);
    let mass = |session: &Session, key| {
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(key)
    };
    assert_eq!(mass(&session, native), Mass::from_milligrams(26_000));
    assert_eq!(mass(&session, crushed), Mass::from_milligrams(374_000));
    assert!(run(&mut session, "ore").contains("dress 137 6 58 | 3m 54s | ready"));
    assert!(
        run(&mut session, "materials crushed stone")
            .contains("hand scavenge native copper from coarse crushed stone")
    );
    run(&mut session, "dress 137 6 58");
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(mass(&session, native), Mass::from_milligrams(26_759));
    assert_eq!(mass(&session, exhausted), Mass::from_milligrams(57_241));
    move_along(
        &mut session,
        &["dress 137 6 100 repeat 3", "dress 137 6 16", "wait finish"],
    );
    assert_eq!(mass(&session, native), Mass::from_milligrams(30_898));
    assert_eq!(mass(&session, crushed), Mass::ZERO);
    assert_eq!(mass(&session, exhausted), Mass::from_milligrams(369_102));
    let before = snapshot(&session);
    assert!(session.command("dress 137 6 10").is_err());
    assert_eq!(snapshot(&session), before);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_copper_progression_unlocks_quartz_excavation_and_conserves_matter() {
    let mut session = Session::new_natural(12_646_958_650_778_695_116).unwrap();
    // Replay the observed natural route: gather stone and wood, assemble both
    // tools, then walk to the weathered copper clue. No supplied starter gear.
    move_along(
        &mut session,
        &[
            "trek n 3 rugged steady",
            "trek w 1 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "trek e 1 rugged steady",
            "trek n 23 rugged steady",
            "trek w 3 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "craft 7 2",
            "wait finish",
            "craft 8 2",
            "wait finish",
            "assemble 6",
            "take 1",
            "assemble 21",
            "take 1",
            "trek w 6 rugged steady",
            "trek n 3 rugged steady",
        ],
    );
    assert_eq!(
        session.player_position().unwrap(),
        deep_hearth::spatial::VoxelCoord::new(225, 2, 131)
    );
    assert!(run(&mut session, "mine").contains("No acquired evidence here"));
    run(&mut session, "begin prospect copper 2 with 2");
    assert!(finish_work(&mut session).contains("Prospecting finished"));
    let surveyed = snapshot(&session);
    let report = run(&mut session, "look");
    assert!(
        report.contains("Acquired evidence here: inspect 'knowledge' and 'mine'."),
        "{report}"
    );
    assert!(!report.contains("Finest nominal hand survey"), "{report}");
    assert_eq!(snapshot(&session), surveyed);
    let before_dressing = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(
        run(&mut session, "mine 3 200 with 1 using 1 repeat 2")
            .contains("Mining repeat: 2 batches completed.")
    );
    let ore = carried_stack(&session, "copper ore");
    assert!(
        run(&mut session, &format!("dress 15 {ore} 100 repeat 4"))
            .contains("Dressing repeat: 4 batches completed.")
    );
    let crushed = carried_stack(&session, "crushed copper ore");
    assert!(
        run(&mut session, &format!("dress 13 {crushed} 200 repeat 2"))
            .contains("Dressing repeat: 2 batches completed.")
    );
    assert!(run(&mut session, "inventory").contains("native copper | 26 g"));
    run(&mut session, "craft 10");
    assert!(finish_work(&mut session).contains("Received 20 g copper reinforcement"));
    move_along(
        &mut session,
        &["equip 1", "drop", "upgrade 1 8", "take 1", "equip 1"],
    );
    assert!(run(&mut session, "inventory").contains("copper-reinforced stone pick | 1020 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        before_dressing
    );
    move_along(
        &mut session,
        &[
            "trek s 3 rugged steady",
            "trek e 9 rugged steady",
            "trek s 18 rugged steady",
            "trek e 1 rugged steady",
        ],
    );
    assert_eq!(
        session.player_position().unwrap(),
        deep_hearth::spatial::VoxelCoord::new(235, 1, 152)
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let preview = run(&mut session, "look at 235 0 151");
    assert!(
        preview.contains("next cut 300 g in 11s to pack"),
        "{preview}"
    );
    assert!(run(&mut session, "break at 235 0 151").contains("Block breaking started"));
    let saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let completed = finish_work(&mut session);
    assert!(
        completed.contains(
            "300 g excavated at (235,0,151); 2649700 g remains; material entered your pack"
        ),
        "{completed}"
    );
    assert_eq!(completed, finish_work(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("quartz ore | 300 g"), "{inventory}");
    assert!(inventory.contains("native copper | 6 g"), "{inventory}");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn natural_graphite_acquisition_supplies_refractory_stock_and_recycles_chips() {
    use deep_hearth::content::{FORM_BLOCK, FORM_CHIP, FORM_CRUSHED, FORM_ORE, MATERIAL_GRAPHITE};
    use deep_hearth::core::quantity::{Length, Mass};
    use deep_hearth::material::CommodityKey;
    use deep_hearth::registry::{CommoditySource, CommodityUse};

    let mut session = Session::new_natural(32).unwrap();
    assert!(
        session
            .opening()
            .contains("Visible mineral face: graphite ore")
    );
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    assert!(view.carried().stacks().is_empty());
    assert!(view.equipment().is_empty());
    for command in [
        "trek n 7 rugged steady",
        "trek e 1 rugged steady",
        "begin gather 1 2000",
        "wait finish",
        "craft 7 2",
        "wait finish",
        "trek e 7 rugged steady",
        "trek s 2 rugged steady",
        "begin gather 1 2000",
        "wait finish",
        "craft 8 2",
        "wait finish",
        "assemble 6",
        "take 1",
        "equip 1",
        "trek n 2 rugged steady",
        "trek w 12 rugged steady",
    ] {
        run(&mut session, command);
    }
    assert_eq!(
        session.player_position().unwrap(),
        deep_hearth::spatial::VoxelCoord::new(-264, -13, 137)
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(
        run(&mut session, "break at -264 -13 136 repeat 5")
            .contains("Excavation repeat: 5 batches completed.")
    );
    let pack = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stockpile();
    let ore = CommodityKey::new(MATERIAL_GRAPHITE, FORM_ORE);
    let block = CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK);
    let chips = CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP);
    let crushed = CommodityKey::new(MATERIAL_GRAPHITE, FORM_CRUSHED);
    let mass = |session: &Session, commodity| {
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(commodity)
    };
    assert_eq!(mass(&session, ore), Mass::from_milligrams(1_000_000));
    run(&mut session, "begin craft 117 2");
    finish_work(&mut session);
    assert_eq!(mass(&session, ore), Mass::ZERO);
    assert_eq!(mass(&session, block), Mass::from_milligrams(800_000));
    assert_eq!(mass(&session, chips), Mass::from_milligrams(200_000));
    run(&mut session, "begin craft 118");
    finish_work(&mut session);
    assert_eq!(mass(&session, block), Mass::from_milligrams(400_000));
    assert_eq!(mass(&session, chips), Mass::from_milligrams(600_000));
    let before = snapshot(&session);
    let handbook = run(&mut session, "materials graphite chips");
    assert!(
        handbook.contains("hand crush mineral chips (125)"),
        "{handbook}"
    );
    let wood = run(&mut session, "materials wood chips");
    assert!(!wood.contains("hand crush mineral chips"), "{wood}");
    let report = run(&mut session, "ore");
    let index = carried_stack(&session, "graphite chips");
    assert!(
        report.contains(&format!("dress 125 {index} 100")),
        "{report}"
    );
    assert_eq!(snapshot(&session), before);
    let wood_index = carried_stack(&session, "wood chips");
    assert!(
        session
            .command(&format!("dress 125 {wood_index} 100"))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, &format!("begin dress 125 {index} 100"));
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    let index = carried_stack(&session, "graphite chips");
    run(&mut session, &format!("dress 125 {index} 100"));
    finish_work(&mut session);
    assert_eq!(mass(&session, chips), Mass::from_milligrams(400_000));
    assert_eq!(mass(&session, crushed), Mass::from_milligrams(200_000));
    let stacks = project_player_inventory(&session.registries, &session.state).unwrap();
    let product = stacks
        .carried()
        .stacks()
        .iter()
        .find(|s| s.commodity() == crushed)
        .unwrap();
    assert_eq!(
        product.composition().parts_per_million(MATERIAL_GRAPHITE),
        1_000_000
    );
    assert_eq!(
        product.particle_size().unwrap().minimum_diameter(),
        Length::from_micrometers(2_000)
    );
    assert_eq!(
        product.particle_size().unwrap().maximum_diameter(),
        Length::from_micrometers(10_000)
    );
    let entry = session
        .registries
        .commodity_handbook_entry(crushed)
        .unwrap();
    assert!(entry.sources().iter().any(|source| matches!(source, CommoditySource::OreProcessing { process } if *process == deep_hearth::content::PROCESS_HAND_CRUSH_MINERAL_CHIPS)));
    for reaction in [
        deep_hearth::content::PROCESS_REDUCE_CASSITERITE,
        deep_hearth::content::PROCESS_REDUCE_HEMATITE,
    ] {
        assert!(entry.uses().iter().any(
            |usage| matches!(usage, CommodityUse::OreProcessing { process } if *process == reaction)
        ));
    }
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

fn natural_quarry_worksite() -> Session {
    let mut session = Session::new_natural(32).unwrap();
    move_along(
        &mut session,
        &[
            "trek n 7 rugged steady",
            "trek e 1 rugged steady",
            "begin gather 1 2000",
            "wait finish",
            "craft 7 2",
            "wait finish",
            "trek e 7 rugged steady",
            "trek s 2 rugged steady",
            "begin gather 1 2000",
            "wait finish",
            "craft 8 2",
            "wait finish",
            "assemble 6",
            "take 1",
            "equip 1",
            "trek via s 1 e 1 s 2 rugged",
        ],
    );
    session
}

#[test]
fn ordinary_quarry_direct_staging_conserves_and_replays() {
    use deep_hearth::content::{FORM_CHIP, FORM_LUMP, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    use deep_hearth::simulation::validate_pointed_terrain_excavation_to;
    use deep_hearth::spatial::ViewDirection;

    let mut session = natural_quarry_worksite();
    run(&mut session, "ground");
    let pile = deep_hearth::logistics::player_open_ground_stockpile(&session.state).unwrap();
    let pack = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stockpile();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_CHIP);
    let initial_pack = session
        .state
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(stone);
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    for invalid in [
        "break down repeat 6 to 99",
        "break down repeat 0 to 1",
        "break down repeat 33 to 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let restore = |bytes: &[u8]| Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(bytes)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut manual = restore(&before);
    let mut canceled = restore(&before);
    let aim = ViewDirection::new(0, -1_000_000, 0).unwrap();
    let plan =
        validate_pointed_terrain_excavation_to(&canceled.registries, &canceled.state, aim, pile)
            .unwrap()
            .unwrap();
    let work = plan.work();
    assert_eq!(work.output().reserved_stockpile(), Some(pile));
    assert!(work.output().carried_stockpile().is_none());
    let _ = plan.commit(&mut canceled.state).unwrap();
    assert_eq!(
        canceled
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .reserved_inbound(),
        work.excavated_mass()
    );
    let mut pending = restore(&snapshot(&canceled));
    run(&mut canceled, "cancel-work");
    assert_eq!(
        canceled
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .reserved_inbound(),
        Mass::ZERO
    );
    assert_eq!(
        canceled
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .get_mass(stone),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&canceled.state)
            .unwrap()
            .total(),
        total
    );
    finish_work(&mut pending);
    assert_eq!(
        pending
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .get_mass(stone),
        work.excavated_mass()
    );
    for _ in 0..7 {
        let _ =
            validate_pointed_terrain_excavation_to(&manual.registries, &manual.state, aim, pile)
                .unwrap()
                .unwrap()
                .commit(&mut manual.state)
                .unwrap();
        finish_work(&mut manual);
    }
    let report = run(&mut session, "break down repeat 7 to 1");
    assert!(
        report.contains("Excavation repeat: 7 batches completed."),
        "{report}"
    );
    assert_eq!(report.matches("entered stockpile #").count(), 7, "{report}");
    assert_eq!(snapshot(&session), snapshot(&manual));
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(stone),
        initial_pack
    );
    assert!(
        session
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .get_mass(stone)
            >= Mass::from_milligrams(1_250_000)
    );
    run(&mut session, "begin craft 127 from 1:1");
    finish_work(&mut session);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pile)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_STONE, FORM_LUMP)),
        Mass::from_milligrams(1_000_000)
    );
    run(&mut session, "build-fire from 1");
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn ordinary_quarry_fragments_supply_building_stone() {
    use deep_hearth::content::{FORM_CHIP, FORM_LUMP, FORM_SCRAP, MATERIAL_STONE};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;

    let mut session = natural_quarry_worksite();
    let before = snapshot(&session);
    let site = deep_hearth::world::nearest_visible_quarry_face(&session.registries, &session.state)
        .expect("natural quarry route reaches visible stone");
    let quarry = run(&mut session, "quarry");
    assert!(quarry.contains("Visible quarry rock"), "{quarry}");
    let aim = format!("look at {} {} {}", site.x(), site.y(), site.z());
    assert!(quarry.contains(&aim), "{quarry}");
    let preview = run(&mut session, &aim);
    assert!(preview.contains("Pointed at stone terrain"), "{preview}");
    let stopped = run(&mut session, "trek via e 2 n 1 rugged quarry");
    assert!(
        stopped.contains("Quarry search stopped before movement"),
        "{stopped}"
    );
    assert!(stopped.contains("Trekked 0 of 3 cells"), "{stopped}");
    assert!(session.command("trek e 1 quarry spring").is_err());
    assert!(session.command("quarry extra").is_err());
    assert_eq!(snapshot(&session), before);
    let preview = run(&mut session, "look down");
    assert!(preview.contains("Pointed at stone terrain"), "{preview}");
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let pack = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .carried()
        .stockpile();
    let mass = |session: &Session, form| {
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_STONE, form))
    };
    assert_eq!(mass(&session, FORM_LUMP), Mass::ZERO);
    assert!(
        run(&mut session, "materials stone").contains("sort sound stone from quarry fragments")
    );
    let report = run(&mut session, "break down repeat 6");
    assert!(
        report.contains("Excavation repeat: 6 batches completed."),
        "{report}"
    );
    let chips = mass(&session, FORM_CHIP);
    let scrap = mass(&session, FORM_SCRAP);
    assert!(chips >= Mass::from_milligrams(1_250_000), "{report}");
    run(&mut session, "begin craft 127");
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        mass(&session, FORM_CHIP).milligrams(),
        chips.milligrams() - 1_250_000
    );
    assert_eq!(
        mass(&session, FORM_SCRAP).milligrams(),
        scrap.milligrams() + 250_000
    );
    assert_eq!(mass(&session, FORM_LUMP), Mass::from_milligrams(1_000_000));
    run(&mut session, "build-fire");
    assert_eq!(mass(&session, FORM_LUMP), Mass::ZERO);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn repeated_terrain_excavation_matches_authorized_batches_and_conserves_matter() {
    use deep_hearth::simulation::validate_pointed_terrain_excavation;
    use deep_hearth::spatial::ViewDirection;

    let mut repeated = equipped_for_copper_survey_and_mining();
    run(&mut repeated, "equip 2");
    let before = snapshot(&repeated);
    let preview = run(&mut repeated, "look down");
    assert!(preview.contains("Excavation preview:"), "{preview}");
    assert!(preview.contains("solid terrain remains"), "{preview}");
    assert_eq!(snapshot(&repeated), before);
    for bad in [
        "break down repeat 0",
        "break down repeat 33",
        "break bogus repeat 3",
    ] {
        assert!(repeated.command(bad).is_err(), "{bad}");
        assert_eq!(snapshot(&repeated), before);
    }
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&repeated.registries)
            .unwrap(),
        seed: None,
    };
    let conserved = calculate_matter_accounting(&repeated.state)
        .unwrap()
        .total();
    let report = run(&mut repeated, "break down repeat 3");
    assert!(
        report.contains("Excavation repeat: 3 batches completed."),
        "{report}"
    );
    assert_eq!(report.matches("Excavated:").count(), 3, "{report}");
    let aim = ViewDirection::new(0, -1_000_000, 0).unwrap();
    for _ in 0..3 {
        let plan = validate_pointed_terrain_excavation(&manual.registries, &manual.state, aim)
            .unwrap()
            .unwrap();
        let _receipt = plan.commit(&mut manual.state).unwrap();
        finish_work(&mut manual);
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&repeated.state)
            .unwrap()
            .total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&repeated.registries, &repeated.state),
        Ok(())
    );
}

#[test]
fn ordinary_terrain_backfill_replays_after_excavation() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "equip 2");
    let aim = deep_hearth::spatial::ViewDirection::new(0, -1_000_000, 0).unwrap();
    let target = deep_hearth::world::raycast_player_block(&session.registries, &session.state, aim)
        .unwrap()
        .unwrap();
    let commodity = session
        .registries
        .world()
        .block_for_state(target.state())
        .unwrap()
        .excavation()
        .unwrap()
        .fragmented_commodity();
    let total = calculate_matter_accounting(&session.state).unwrap().total();
    let excavation = run(&mut session, "break down repeat 6");
    assert!(
        excavation.contains("Excavation repeat: 6 batches completed."),
        "{excavation}"
    );
    let name = session
        .registries
        .materials()
        .commodity_name(commodity)
        .unwrap();
    let index = carried_stack(&session, name);
    let mut staged = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut staged, "ground");
    run(&mut staged, &format!("stash 1 {index} 1000"));
    let inventory = project_player_inventory(&staged.registries, &staged.state).unwrap();
    let pile = &inventory.local_containers()[0];
    let local = pile
        .stacks()
        .iter()
        .position(|stack| stack.commodity() == commodity)
        .unwrap()
        + 1;
    let choice = format!("1:{local}");
    let before_staged = snapshot(&staged);
    let cell = target.voxel();
    let exact = format!("at {} {} {}", cell.x(), cell.y(), cell.z());
    let preview = run(
        &mut staged,
        &format!("plan-backfill {choice} 300.001 {exact}"),
    );
    assert!(preview.contains("Ready to backfill 300.001 g"), "{preview}");
    for mass in ["0", "1000.001"] {
        assert!(
            staged
                .command(&format!("backfill {choice} {mass} down"))
                .is_err()
        );
    }
    assert!(
        staged
            .command(&format!(
                "backfill {choice} 1 at {} {} {}",
                cell.x(),
                cell.y() - 1,
                cell.z()
            ))
            .is_err()
    );
    assert_eq!(snapshot(&staged), before_staged);
    let receipt = run(&mut staged, &format!("backfill {choice} 300.001 {exact}"));
    assert!(receipt.contains("Backfilled 300.001 g"), "{receipt}");
    let inventory = project_player_inventory(&staged.registries, &staged.state).unwrap();
    assert_eq!(
        inventory.local_containers()[0].stacks()[local - 1]
            .mass()
            .milligrams(),
        699_999
    );
    let receipt = run(&mut staged, &format!("backfill {choice} max down"));
    assert!(receipt.contains("Backfilled 699.999 g"), "{receipt}");
    assert_eq!(
        calculate_matter_accounting(&staged.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&staged.registries, &staged.state)
        .unwrap();
    run(&mut session, &format!("select {index}"));
    let before = snapshot(&session);
    let preview = run(&mut session, "look down");
    assert!(preview.contains("Backfill preview: 1000 g"), "{preview}");
    assert_eq!(snapshot(&session), before);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = run(&mut session, "use down");
    assert!(receipt.contains("Backfilled 1000 g"), "{receipt}");
    assert_eq!(receipt, run(&mut replay, "use down"));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        total
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn repeated_mining_matches_explicit_batches_and_conserves_matter() {
    let mut repeated = equipped_for_copper_survey_and_mining();
    let unsurveyed = snapshot(&repeated);
    assert!(run(&mut repeated, "mine").contains("No acquired evidence here"));
    assert_eq!(snapshot(&repeated), unsurveyed);
    run(&mut repeated, "prospect copper 2 with 1");
    finish_work(&mut repeated);
    let before = snapshot(&repeated);
    let catalog = run(&mut repeated, "mine");
    assert!(
        catalog.contains(&format!(
            "mine {} 200 with 2 using 1 | copper | ready",
            MATERIAL_COPPER.value()
        )),
        "{catalog}"
    );
    assert_eq!(snapshot(&repeated), before);
    let rejected = repeated.command("mine copper 200.001 with 2").unwrap_err();
    assert!(
        rejected.contains("Mining batch 200.001 g exceeds this tool's maximum 200 g"),
        "{rejected}"
    );
    assert_eq!(snapshot(&repeated), before);
    for invalid in [
        "mine copper 200 with 2 repeat 0",
        "mine copper 200 with 2 repeat 33",
        "mine copper 200 with 99 repeat 3",
    ] {
        assert!(repeated.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&repeated), before);
    }
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&repeated.registries)
            .unwrap(),
        seed: None,
    };
    let conserved = calculate_matter_accounting(&repeated.state)
        .unwrap()
        .total();
    let report = run(&mut repeated, "mine copper 200 with 2 repeat 3");
    assert!(
        report.contains("Mining repeat: 3 batches completed"),
        "{report}"
    );
    assert!(!report.contains("Use 'wait finish'"), "{report}");
    assert_eq!(
        report.matches("Mining produced: 200 g").count(),
        3,
        "{report}"
    );
    for _ in 0..3 {
        run(&mut manual, "mine copper 200 with 2");
        finish_work(&mut manual);
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&repeated.state)
            .unwrap()
            .total(),
        conserved
    );
    assert!(run(&mut repeated, "inventory").contains("copper ore | 600 g"));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&repeated.registries, &repeated.state),
        Ok(())
    );
}

#[test]
fn aligned_mining_and_dressing_preserve_explicit_work_choices() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "wait 1");
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, "mine copper 200 with 2 repeat 2");
    let actual = run(&mut session, "begin mine copper 200 with 2 repeat 2");
    assert!(actual.ends_with(&expected), "{actual}");
    assert!(
        actual.contains("Mining repeat: 2 batches completed"),
        "{actual}"
    );
    assert_eq!(snapshot(&session), snapshot(&manual));

    let ore = carried_stack(&session, "copper ore");
    let command = format!("dress 15 {ore} 100 repeat 2");
    run(&mut session, "wait 1");
    run(&mut manual, "wait 1");
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, &command);
    let actual = run(&mut session, &format!("begin {command}"));
    assert!(actual.ends_with(&expected), "{actual}");
    assert!(
        actual.contains("Dressing repeat: 2 batches completed"),
        "{actual}"
    );
    assert_eq!(snapshot(&session), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

#[test]
fn ordinary_ore_bin_accepts_mined_feed_but_requires_separate_product_custody() {
    use deep_hearth::content::{
        FORM_BOARD, FORM_CRUSHED, FORM_ORE, MATERIAL_WOOD, STORAGE_STONE_ORE_BIN,
    };
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;

    let mut session = Session::new(24318).unwrap();
    // Gather the entire body of the bin from ordinary local resources, while
    // also making the two stone tools required by this deposit.
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "begin gather 1 4000 repeat 2",
        "craft 7 2",
        "wait finish",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "begin gather 1 3000 repeat 2",
        "craft 8 2",
        "wait finish",
        "craft 14 4",
        "wait finish",
        "assemble 21",
        "take 1",
        "assemble 6",
        "take 1",
        "w 20",
        "wait 10",
        "s 20",
        "wait 10",
        "wait boundary",
        "begin prospect copper 2 with 1",
        "wait finish",
    ] {
        run(&mut session, command);
    }
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    let storage = run(&mut session, "storage all");
    assert!(
        storage.contains("18. stone-lined ore bin | 300000 g capacity | ready"),
        "{storage}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "place-store 18");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let bin = inventory.local_containers()[0].stockpile();
    assert_eq!(
        inventory.local_containers()[0].storage_definition(),
        Some(STORAGE_STONE_ORE_BIN)
    );
    assert_eq!(
        inventory
            .carried()
            .stacks()
            .iter()
            .filter(|s| s.commodity() == CommodityKey::new(MATERIAL_WOOD, FORM_BOARD))
            .count(),
        0
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    run(&mut session, "begin mine copper 200 with 2 to 1");
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    run(&mut session, "mine copper 200 with 2 to 1 repeat 2");
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let crushed = CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(bin)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(600_000)
    );
    run(&mut session, "dress 15 1:1 100 repeat 6");
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let index = view.local_containers()[0]
        .stacks()
        .iter()
        .position(|s| s.commodity() == crushed)
        .unwrap()
        + 1;
    let before = snapshot(&session);
    let result = session.command(&format!("dress 13 1:{index} 200"));
    assert!(
        result.is_err(),
        "incompatible dressing outputs must not enter ore bin: {result:?}"
    );
    assert_eq!(snapshot(&session), before);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(bin)
            .unwrap()
            .get_mass(crushed),
        Mass::from_milligrams(600_000)
    );
    // Route directly out of the ore bin without handling the feed twice.
    run(&mut session, "ground");
    let inventory = project_player_inventory(&session.registries, &session.state).unwrap();
    let bin_index = inventory
        .local_containers()
        .iter()
        .position(|c| c.stockpile() == bin)
        .unwrap()
        + 1;
    let ground_index = inventory
        .local_containers()
        .iter()
        .position(|c| c.stockpile() != bin)
        .unwrap()
        + 1;
    let ground = inventory.local_containers()[ground_index - 1].stockpile();
    let pack = inventory.carried().stockpile();
    let source = format!("{bin_index}:{index}");
    let native = CommodityKey::new(MATERIAL_COPPER, deep_hearth::content::FORM_NATIVE_METAL);
    let residue = CommodityKey::new(deep_hearth::content::MATERIAL_STONE, FORM_CRUSHED);
    let before = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains(&format!("dress 13 {source} 200 to {ground_index} |")),
        "{catalog}"
    );
    for invalid in [
        format!("dress 13 {source} 200 to {bin_index} waste {ground_index}"),
        format!("dress 13 {source} 200 to pack waste 999"),
        format!("dress 15 {source} 100 waste {ground_index}"),
    ] {
        assert!(session.command(&invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let command = format!("dress 13 {source} 200 to pack waste {ground_index}");
    run(&mut session, &command);
    let pending = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&pending)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    let report = run(&mut session, &format!("{command} repeat 2"));
    assert!(
        report.contains("Dressing repeat: 2 batches completed."),
        "{report}"
    );
    let inventory = session.state.inventory();
    assert_eq!(
        inventory.get_stockpile(bin).unwrap().get_mass(crushed),
        Mass::ZERO
    );
    assert_eq!(
        inventory.get_stockpile(pack).unwrap().get_mass(native),
        Mass::from_milligrams(39_000)
    );
    assert_eq!(
        inventory.get_stockpile(ground).unwrap().get_mass(residue),
        Mass::from_milligrams(561_000)
    );
    assert_eq!(
        inventory.get_stockpile(pack).unwrap().get_mass(crushed),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn mined_stockpile_reinvests_locally_dressed_copper_without_pack_transfers() {
    use deep_hearth::content::{FORM_ORE, FORM_REINFORCEMENT};
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::material::CommodityKey;
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "ground");
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let pack = view.carried().stockpile();
    let ground = view.local_containers()[0].stockpile();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(&session);
    assert!(run(&mut session, "mine").contains("with 2 using 1 to 1 | copper | ready"));
    assert!(session.command("mine copper 200 with 2 to 2").is_err());
    assert_eq!(snapshot(&session), before);
    let report = run(&mut session, "mine copper 200 with 2 to 1 repeat 2");
    assert!(
        report.contains("Mining repeat: 2 batches completed"),
        "{report}"
    );
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(ore),
        Mass::from_milligrams(400_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(ore),
        Mass::ZERO
    );
    let catalog = run(&mut session, "ore");
    assert!(catalog.contains("dress 15 1:1 100"), "{catalog}");
    run(&mut session, "dress 15 1:1 100");
    let saved = snapshot(&session);
    session.state = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert!(finish_work(&mut session).contains("local storage"));
    let report = run(&mut session, "dress 15 1:1 100 repeat 3");
    assert!(
        report.contains("Dressing repeat: 3 batches completed"),
        "{report}"
    );
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let crushed = view.local_containers()[0]
        .stacks()
        .iter()
        .position(|stack| {
            session
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some("crushed copper ore")
        })
        .unwrap()
        + 1;
    let report = run(&mut session, &format!("dress 13 1:{crushed} 200 repeat 2"));
    assert!(
        report.contains("Dressing repeat: 2 batches completed"),
        "{report}"
    );
    let view = project_player_inventory(&session.registries, &session.state).unwrap();
    let native = view.local_containers()[0]
        .stacks()
        .iter()
        .position(|stack| {
            session
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some("native copper")
        })
        .unwrap()
        + 1;
    assert_eq!(
        view.local_containers()[0].stacks()[native - 1].mass(),
        Mass::from_milligrams(26_000)
    );
    run(&mut session, &format!("craft 10 from 1:{native}"));
    finish_work(&mut session);
    let part = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(part),
        Mass::from_milligrams(20_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(400_000)
    );
    assert_eq!(
        session
            .state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(part),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&session.registries, &session.state)
        .unwrap();
}

#[test]
fn resource_mass_history_keeps_the_tightest_earlier_physical_bound() {
    use deep_hearth::core::state::StateValidationError;
    use deep_hearth::geology::{GeologicalKnowledgeValidationError, GeologicalObservationId};
    use deep_hearth::persistence::LoadError;

    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let mining = run(&mut session, "mine copper 200 with 2 repeat 32");
    assert!(
        mining.contains("Mining repeat: 32 batches completed."),
        "{mining}"
    );
    for command in [
        "prospect copper 8 with 1",
        "prospect copper 2 with 1",
        "prospect copper 8 with 1",
    ] {
        run(&mut session, command);
        assert!(finish_work(&mut session).contains("Prospecting finished"));
    }
    let report = run(&mut session, "knowledge");
    assert!(report.contains("sampled mass 25000..30000 g"), "{report}");
    assert!(report.contains("sampled mass 20000..25000 g"), "{report}");
    assert_eq!(
        report.matches("sampled mass 22000..23000 g").count(),
        2,
        "{report}"
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    let encoded =
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&session.registries)
        .unwrap();
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&session.registries, &loaded)).unwrap(),
        encoded
    );

    // The last band is individually possible and fits inside sample 3's
    // coarser band, but sample 2 has already ruled it out permanently.
    let mut forged: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    forged["state"]["systems"]["geological_knowledge"]["observations"]["4"]["resource_mass"] =
        serde_json::json!({"lower": 23_000_000, "upper": 24_000_000});
    let result = serde_json::from_value::<LoadedSaveEnvelope>(forged)
        .unwrap()
        .into_state(&session.registries);
    assert!(
        matches!(result, Err(LoadError::InvalidState(StateValidationError::GeologicalKnowledge(GeologicalKnowledgeValidationError::ResourceMassIncreasesAcrossObservations { earlier, observation, .. }))) if earlier == GeologicalObservationId::new(2) && observation == GeologicalObservationId::new(4)),
        "{result:?}"
    );
}

fn assert_aligned_service(session: &mut Session, command: &str) -> String {
    run(session, "wait 1");
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, command);
    let actual = run(session, &format!("begin {command}"));
    assert!(actual.contains("Begin: advanced"), "{actual}");
    assert!(actual.ends_with(&expected), "{actual}");
    assert_eq!(snapshot(session), snapshot(&manual));
    actual
}

#[test]
fn mined_copper_ore_can_be_broken_and_sorted_into_finite_native_metal() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 1");
    finish_work(&mut session);
    assert!(
        session.command("mine copper 200 with 2").is_err(),
        "coarse evidence alone must not resolve low-grade copper"
    );
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "mine copper 200 with 2");
    finish_work(&mut session);
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("copper ore | 200 g"));
    assert!(
        inventory.lines().any(|line| {
            line.contains("copper ore | 200 g |") && line.ends_with("mixed material")
        }),
        "mined mixed ore should be distinguishable without exposing its exact assay: {inventory}"
    );
    let first = carried_stack(&session, "copper ore");
    let before_catalog = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(catalog.contains("15. "));
    assert!(catalog.contains("13. "));
    assert!(
        catalog.contains("hafted stone cobbing hammer (assemble 33)"),
        "{catalog}"
    );
    assert!(
        catalog.contains("timber cobbing and picking bench (assemble 34)"),
        "{catalog}"
    );
    assert!(
        catalog.contains("by-hand work remains available if admitted"),
        "{catalog}"
    );
    let projected = project_player_inventory(&session.registries, &session.state).unwrap();
    let temperature = super::view::celsius(projected.carried().stacks()[first - 1].temperature());
    assert!(
        catalog.contains(&format!(
            "Candidate stack {first}: copper ore | 200 g | {temperature} C"
        )),
        "{catalog}"
    );
    assert!(catalog.contains("temperature"));
    assert!(
        catalog
            .lines()
            .any(|line| line.contains(&format!("dress 15 {first} 50 |"))
                && line.ends_with("ready (smaller batch)")),
        "the catalog must offer a canonically admitted shorter batch: {catalog}"
    );
    assert_eq!(snapshot(&session), before_catalog);
    let prior = snapshot(&session);
    for bad in [
        "dress 0 1 100",
        "dress 999 1 100",
        "dress 15 0 100",
        "dress 15 999 100",
        "dress 15 1 0",
        "dress 15 1 9999999999999999999",
    ] {
        assert!(session.command(bad).is_err(), "{bad}");
    }
    assert!(
        session.command(&format!("dress 15 {first} 200")).is_err(),
        "hand ore breaking has a 100 g maximum batch"
    );
    assert!(
        session.command(&format!("dress 13 {first} 100")).is_err(),
        "unbroken ore does not qualify for hand sorting"
    );
    assert_eq!(snapshot(&session), prior);
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let started = run(&mut session, &format!("dress 15 {first} 100"));
    assert!(started.contains("100 g from stack"));
    assert!(started.contains("Use 'wait finish'"), "{started}");
    let checkpoint = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let done = run(&mut session, "wait finish");
    let replay = run(&mut restored, "wait finish");
    assert!(session.state.player_work().active().is_none());
    assert!(restored.state.player_work().active().is_none());
    assert_eq!(done, replay);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(done.contains("Ore processing completed: hand break ore"));
    assert!(done.contains("Received 100 g crushed copper ore"));

    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("copper ore | 100 g"));
    assert!(inventory.contains("crushed copper ore | 100 g"));
    let crushed = carried_stack(&session, "crushed copper ore");
    let started = run(&mut session, &format!("dress 13 {crushed} 100"));
    assert!(started.contains("100 g from stack"));
    let sorting_checkpoint = snapshot(&session);
    let mut replay_sorting = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&sorting_checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let finished = finish_work(&mut session);
    let replayed = finish_work(&mut replay_sorting);
    assert!(finished.contains("Ore processing completed: hand sort native copper"));
    assert_eq!(finished, replayed);
    assert_eq!(snapshot(&session), snapshot(&replay_sorting));
    let inv = project_player_inventory(&session.registries, &session.state).unwrap();
    let native = inv
        .carried()
        .stacks()
        .iter()
        .find(|stack| {
            session
                .registries
                .materials()
                .commodity_name(stack.commodity())
                == Some("native copper")
        })
        .expect("hand sorting must return physically recovered native copper");
    assert_eq!(native.mass().milligrams(), 6_500);
    assert!(run(&mut session, "inventory").contains("native copper | 6.5 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert!(
        session.command("craft 10").is_err(),
        "one hand-sorted ore batch cannot yield a ready copper reinforcement"
    );
    // Stone mining is limited to 200 g per batch. Four ore-breaking and
    // sorting batches are needed to recover the first 20 g of native metal.
    let unworked = carried_stack(&session, "copper ore");
    run(&mut session, &format!("dress 15 {unworked} 100"));
    finish_work(&mut session);
    let crushed = carried_stack(&session, "crushed copper ore");
    run(&mut session, &format!("dress 13 {crushed} 100"));
    finish_work(&mut session);
    assert!(session.command("craft 10").is_err());
    run(&mut session, "mine copper 200 with 2");
    finish_work(&mut session);
    for _ in 0..2 {
        let unworked = carried_stack(&session, "copper ore");
        run(&mut session, &format!("dress 15 {unworked} 100"));
        finish_work(&mut session);
        let crushed = carried_stack(&session, "crushed copper ore");
        run(&mut session, &format!("dress 13 {crushed} 100"));
        finish_work(&mut session);
    }
    assert!(run(&mut session, "inventory").contains("native copper | 26 g"));
    let crafted = run(&mut session, "craft 10");
    assert!(crafted.contains("Started cold-work native copper reinforcement"));
    let finished = finish_work(&mut session);
    assert!(finished.contains("Craft completed: cold-work native copper reinforcement"));
    let after = run(&mut session, "inventory");
    assert!(after.contains("copper reinforcement | 20 g"));
    assert!(after.contains("native copper | 6 g"));

    // Worn tools are physical instances, not disposable recipes. The player
    // must be able to discover and fund the existing service and upgrade paths.
    let pick = project_player_inventory(&session.registries, &session.state)
        .unwrap()
        .equipment()[1]
        .equipment();
    let worn = session
        .state
        .equipment()
        .get_equipment(pick)
        .unwrap()
        .condition();
    assert!(worn < deep_hearth::maintenance::Condition::PRISTINE);
    let before = snapshot(&session);
    let catalog = run(&mut session, "gear");
    assert!(catalog.contains("service carried 2"), "{catalog}");
    assert!(catalog.contains("800 g knapped stone tool"), "{catalog}");
    assert!(
        catalog.contains("Replacement sources: 'materials knapped stone tool'"),
        "{catalog}"
    );
    assert!(session.command("service carried 2").is_err());
    assert_eq!(snapshot(&session), before);

    // Return to the visible stone supply and fabricate a replacement head.
    move_along(
        &mut session,
        &[
            "n 20", "wait 10", "e 20", "wait 10", "n 20", "wait 10", "e 20", "wait 10",
        ],
    );
    run(&mut session, "gather 1 1000");
    finish_work(&mut session);
    run(&mut session, "craft 7");
    finish_work(&mut session);
    let catalog = run(&mut session, "gear");
    assert!(
        catalog
            .lines()
            .any(|line| line.contains("service carried 2") && line.contains("ready")),
        "{catalog}"
    );
    let ready_checkpoint = snapshot(&session);
    for rejected in [
        "service remote 2",
        "service carried 0",
        "service local 1",
        "upgrade 1 0",
    ] {
        assert!(session.command(rejected).is_err(), "{rejected}");
        assert_eq!(snapshot(&session), ready_checkpoint);
    }
    let mut stationary = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&ready_checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut stationary, "equip 2");
    run(&mut stationary, "drop");
    run(&mut stationary, "wait boundary");
    assert!(
        run(&mut stationary, "gear")
            .lines()
            .any(|line| line.contains("service local 1") && line.contains("ready"))
    );
    run(&mut stationary, "ground");
    run(&mut stationary, "stash 1 knapped stone tool");
    let stored = snapshot(&stationary);
    assert!(
        run(&mut stationary, "gear")
            .lines()
            .any(|line| line.contains("service local 1 from 1:") && line.ends_with("ready"))
    );
    assert!(stationary.command("service local 1").is_err());
    assert!(stationary.command("service local 1 from 2").is_err());
    assert_eq!(snapshot(&stationary), stored);
    assert_aligned_service(&mut stationary, "service local 1 from 1");
    let admitted = snapshot(&stationary);
    stationary.state = serde_json::from_slice::<LoadedSaveEnvelope>(&admitted)
        .unwrap()
        .into_state(&stationary.registries)
        .unwrap();
    assert!(run(&mut stationary, "inventory").contains("stone scrap | 800 g"));
    assert!(finish_work(&mut stationary).contains("Maintenance finished:"));
    assert_eq!(
        stationary
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .condition(),
        deep_hearth::maintenance::Condition::PRISTINE
    );
    assert_eq!(
        calculate_matter_accounting(&stationary.state)
            .unwrap()
            .total(),
        conserved
    );

    let service = assert_aligned_service(&mut session, "service carried 2");
    assert!(service.contains("Started maintenance"), "{service}");
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .condition(),
        worn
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
    let completed = finish_work(&mut session);
    assert!(completed.contains("Maintenance finished:"), "{completed}");
    assert_eq!(completed, finish_work(&mut replay));
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .condition(),
        deep_hearth::maintenance::Condition::PRISTINE
    );
    assert!(run(&mut session, "inventory").contains("stone scrap | 800 g"));
    assert!(
        !run(&mut session, "gear")
            .lines()
            .any(|line| line.starts_with("  service carried 2:"))
    );

    // The additive path must retain the serviced pick's identity and matter.
    run(&mut session, "equip 2");
    run(&mut session, "drop");
    run(&mut session, "wait boundary");
    let upgrade = deep_hearth::content::EQUIPMENT_COPPER_REINFORCED_PICK;
    run(&mut session, "ground");
    run(&mut session, "stash 1 copper reinforcement");
    let command = format!("upgrade 1 {} from 1", upgrade.value());
    let before_missing = snapshot(&session);
    assert!(
        session
            .command(&format!("upgrade 1 {}", upgrade.value()))
            .is_err()
    );
    assert_eq!(snapshot(&session), before_missing);
    let before = snapshot(&session);
    let catalog = run(&mut session, "gear");
    assert!(
        catalog
            .lines()
            .any(|line| line.contains(&command) && line.contains("ready")),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "gather 1 100");
    let busy_snapshot = snapshot(&session);
    let blocked = session.command(&command).unwrap_err();
    assert!(blocked.contains("work is active"), "{blocked}");
    assert!(
        run(&mut session, "gear")
            .lines()
            .any(|line| line.contains(&command) && line.contains(&blocked))
    );
    assert_eq!(snapshot(&session), busy_snapshot);
    finish_work(&mut session);
    let report = run(&mut session, &command);
    assert!(
        report.contains("Upgraded knapped stone pick to copper-reinforced stone pick"),
        "{report}"
    );
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .definition(),
        upgrade
    );
    assert_eq!(
        session
            .state
            .equipment()
            .get_equipment(pick)
            .unwrap()
            .embodied_mass()
            .milligrams(),
        1_020_000
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn fractional_mining_and_hand_dressing_preserve_subgram_matter_and_save_replay() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 1");
    finish_work(&mut session);
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    let before = snapshot(&session);
    for command in [
        "mine copper 0 with 2",
        "mine copper 0.0001 with 2",
        "mine copper .125 with 2",
        "mine copper 18446744073709551.616 with 2",
        "dress 15 1 0.0001",
        "dress 15 1 1e3",
    ] {
        assert!(session.command(command).is_err(), "{command}");
    }
    assert_eq!(
        snapshot(&session),
        before,
        "invalid mass cannot spend time or matter"
    );

    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    assert!(
        run(&mut session, "mine copper 0.125 with 2").contains("Started 0.125 g copper extraction")
    );
    finish_work(&mut session);
    assert!(run(&mut session, "inventory").contains("copper ore | 0.125 g"));

    let ore = carried_stack(&session, "copper ore");
    let started = run(&mut session, &format!("dress 15 {ore} 0.125"));
    assert!(started.contains("0.125 g from stack"), "{started}");
    let saved_during_work = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&saved_during_work)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(run(&mut session, "inventory").contains("crushed copper ore | 0.125 g"));

    let crushed = carried_stack(&session, "crushed copper ore");
    let started = run(&mut session, &format!("dress 13 {crushed} 0.125"));
    assert!(started.contains("0.125 g from stack"), "{started}");
    let completed = finish_work(&mut session);
    assert!(completed.contains("Ore processing completed: hand sort native copper"));
    assert!(run(&mut session, "inventory").contains("native copper | 0.008 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn repeated_dressing_matches_individual_batches_and_preserves_matter() {
    let mut repeated = equipped_for_copper_survey_and_mining();
    run(&mut repeated, "prospect copper 1");
    finish_work(&mut repeated);
    run(&mut repeated, "prospect copper 2 with 1");
    finish_work(&mut repeated);
    run(&mut repeated, "mine copper 200 with 2 repeat 2");
    let ore = carried_stack(&repeated, "copper ore");
    let before = snapshot(&repeated);
    for invalid in ["0", "33", "no"] {
        assert!(
            repeated
                .command(&format!("dress 15 {ore} 100 repeat {invalid}"))
                .is_err()
        );
        assert_eq!(snapshot(&repeated), before);
    }
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&repeated.registries)
            .unwrap(),
        seed: None,
    };
    let conserved = calculate_matter_accounting(&repeated.state)
        .unwrap()
        .total();
    let report = run(&mut repeated, &format!("dress 15 {ore} 100 repeat 3"));
    assert!(
        report.contains("Dressing repeat: 3 batches completed."),
        "{report}"
    );
    assert!(!report.contains("Use 'wait finish'"), "{report}");
    for _ in 0..3 {
        let index = carried_stack(&manual, "copper ore");
        run(&mut manual, &format!("dress 15 {index} 100"));
        finish_work(&mut manual);
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    let crushed = carried_stack(&repeated, "crushed copper ore");
    let before_catalog = snapshot(&repeated);
    let catalog = run(&mut repeated, "ore");
    assert_eq!(
        catalog
            .matches(&format!("Candidate stack {crushed}: crushed copper ore"))
            .count(),
        3,
        "{catalog}"
    );
    assert!(catalog.contains(&format!("dress 137 {crushed} 100 | blocked: This sorting method requires stone as the primary feed material")), "{catalog}");
    assert_eq!(snapshot(&repeated), before_catalog);
    let report = run(&mut repeated, &format!("dress 13 {crushed} 100 repeat 4"));
    assert!(
        report.contains("Dressing repeat: 3 batches completed."),
        "{report}"
    );
    assert!(report.contains("selected stack exhausted"), "{report}");
    for _ in 0..3 {
        let index = carried_stack(&manual, "crushed copper ore");
        run(&mut manual, &format!("dress 13 {index} 100"));
        finish_work(&mut manual);
    }
    assert_eq!(snapshot(&repeated), snapshot(&manual));
    assert_eq!(
        calculate_matter_accounting(&repeated.state)
            .unwrap()
            .total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&repeated.registries, &repeated.state),
        Ok(())
    );
}

#[test]
fn dressing_equipment_accelerates_real_work_and_repetition_preserves_custody() {
    let mut session = equipped_for_copper_with_dressing(true);
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "mine copper 200 with 2");
    finish_work(&mut session);
    let ore = carried_stack(&session, "copper ore");
    let before = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains("with 3 (hafted stone cobbing hammer)"),
        "{catalog}"
    );
    assert!(
        catalog.contains("at 1 (timber cobbing and picking bench)"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    for suffix in ["with 0", "with 999", "with 2", "at 0", "at 999"] {
        assert!(
            session
                .command(&format!("dress 15 {ore} 100 {suffix}"))
                .is_err(),
            "{suffix}"
        );
        assert_eq!(snapshot(&session), before);
    }
    let mut hand = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut hand, &format!("dress 15 {ore} 100"));
    let hand_duration = super::activity::remaining_work_control_ticks(&hand.state).unwrap();
    let slow_ticks = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    let hand_time = super::view::runway_label(Some(hand_duration.div_ceil(slow_ticks)));
    assert!(
        catalog.contains(&format!("dress 15 {ore} 100 | {hand_time} | ready")),
        "{catalog}"
    );
    let mut stationary = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut stationary, &format!("dress 15 {ore} 100 at 1"));
    let bench_duration = super::activity::remaining_work_control_ticks(&stationary.state).unwrap();
    let bench_time = super::view::runway_label(Some(bench_duration.div_ceil(slow_ticks)));
    assert!(
        catalog.contains(&format!("dress 15 {ore} 100 at 1 | {bench_time} | ready")),
        "{catalog}"
    );
    let projection = project_player_inventory(&session.registries, &session.state).unwrap();
    let hammer = projection.equipment()[2].equipment();
    let bench = super::equipment::local_stationary(&session.state)[0];
    let initial_hammer = session
        .state
        .equipment()
        .get_equipment(hammer)
        .unwrap()
        .condition();
    let initial_bench = session
        .state
        .equipment()
        .get_equipment(bench)
        .unwrap()
        .condition();
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, &format!("dress 15 {ore} 100 with 3"));
    let hammer_duration = super::activity::remaining_work_control_ticks(&session.state).unwrap();
    assert!(hammer_duration < hand_duration);
    let hammer_time = super::view::runway_label(Some(hammer_duration.div_ceil(slow_ticks)));
    assert!(
        catalog.contains(&format!(
            "dress 15 {ore} 100 with 3 | {hammer_time} | ready"
        )),
        "{catalog}"
    );
    let checkpoint = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut session), finish_work(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let ore = carried_stack(&session, "copper ore");
    assert!(
        run(&mut session, &format!("dress 15 {ore} 100 at 1 repeat 1"))
            .contains("Dressing repeat: 1 batches completed.")
    );
    let crushed = carried_stack(&session, "crushed copper ore");
    let report = run(
        &mut session,
        &format!("dress 13 {crushed} 100 at 1 repeat 2"),
    );
    assert!(
        report.contains("Dressing repeat: 2 batches completed."),
        "{report}"
    );
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("native copper | 13 g"), "{inventory}");
    assert!(
        session
            .state
            .equipment()
            .get_equipment(hammer)
            .unwrap()
            .condition()
            < initial_hammer
    );
    assert!(
        session
            .state
            .equipment()
            .get_equipment(bench)
            .unwrap()
            .condition()
            < initial_bench
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn natural_copper_route_previews_dressing_and_upgrades_a_real_pick() {
    use deep_hearth::world::HabitatKind;

    let mut session = Session::new_natural_in_habitat(
        13_997_539_925_028_657_662,
        Some(HabitatKind::MixedWoodland),
    )
    .unwrap();
    move_along(
        &mut session,
        &[
            "trek w 2 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "trek e 4 rugged steady",
            "trek n 5 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "craft 7 2",
            "wait finish",
            "craft 8 2",
            "wait finish",
            "assemble 21",
            "take 1",
            "assemble 6",
            "take 1",
            "build-fire",
            "feed-fire 1 5",
            "trek e 20 rugged prospect",
            "trek n 10 rugged steady",
            "drink 1",
            "wait finish",
            "trek n 7 rugged steady",
            "begin prospect copper 1",
            "wait finish",
        ],
    );
    let coarse = snapshot(&session);
    let surveys = run(&mut session, "surveys");
    assert!(
        surveys.contains("SurfaceExposure | aggregate | 36s"),
        "{surveys}"
    );
    let mining = run(&mut session, "mine");
    assert!(
        mining.contains("positive lower abundance bound localized to one voxel"),
        "{mining}"
    );
    let error = session.command("mine copper 200 with 2").unwrap_err();
    assert!(error.contains("Acquired evidence for copper"), "{error}");
    assert!(error.contains("'knowledge' and 'surveys'"), "{error}");
    for report in [&mining, &error] {
        assert!(
            report.contains("'begin prospect copper 4' (+/- 75000 ppm"),
            "{report}"
        );
        assert!(report.contains("method 2 (+/- 25000 ppm"), "{report}");
    }
    assert_eq!(snapshot(&session), coarse);
    move_along(
        &mut session,
        &["begin prospect copper 2 with 1", "wait finish"],
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before_mining = snapshot(&session);
    let catalog = run(&mut session, "mine");
    assert!(
        catalog.contains("200 with 2 using 1 | copper | ready | scheduled work 11s"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before_mining);
    let mined = run(&mut session, "mine copper 200 with 2 repeat 5");
    assert!(
        mined.contains("Mining repeat: 5 batches completed."),
        "{mined}"
    );
    assert!(mined.contains("scheduled work 11s"), "{mined}");
    let ore = carried_stack(&session, "copper ore");
    let before = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains(&format!("dress 15 {ore} 100 | 6m 44s | ready")),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "wait 1");
    let unaligned = snapshot(&session);
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains(&format!("dress 15 {ore} 100 | 6m 44s | blocked:")),
        "{catalog}"
    );
    assert!(catalog.contains("wait boundary"), "{catalog}");
    assert_eq!(snapshot(&session), unaligned);
    run(&mut session, "wait boundary");
    let report = run(&mut session, &format!("dress 15 {ore} 100 repeat 10"));
    assert!(
        report.contains("Dressing repeat: 10 batches completed."),
        "{report}"
    );
    let crushed = carried_stack(&session, "crushed copper ore");
    let catalog = run(&mut session, "ore");
    assert!(
        catalog.contains(&format!("dress 13 {crushed} 200 | 6m 44s | ready")),
        "{catalog}"
    );
    let report = run(&mut session, &format!("dress 13 {crushed} 200 repeat 5"));
    assert!(
        report.contains("Dressing repeat: 5 batches completed."),
        "{report}"
    );
    let inventory = run(&mut session, "inventory");
    for expected in [
        "native copper | 65 g",
        "crushed stone | 145 g",
        "crushed stone | 790 g",
    ] {
        assert!(inventory.contains(expected), "{inventory}");
    }
    let residue_catalog = run(&mut session, "ore");
    assert!(
        residue_catalog
            .contains("requires copper as the primary feed material; selected feed is stone"),
        "{residue_catalog}"
    );
    move_along(&mut session, &["craft 10 2", "wait finish"]);
    let before_gear = snapshot(&session);
    let gear = run(&mut session, "gear find copper");
    assert!(
        gear.contains("Carried 2: knapped stone pick -> copper-reinforced stone pick")
            && gear.contains("equip 2, drop on fixed ground, then gear")
            && gear.contains("Requires 20 g copper reinforcement"),
        "{gear}"
    );
    assert_eq!(snapshot(&session), before_gear);
    move_along(&mut session, &["equip 2", "drop", "upgrade 1 8", "take 1"]);
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("Carried equipment 2: copper-reinforced stone pick | 1020 g"));
    assert!(inventory.contains("native copper | 25 g"));
    assert!(inventory.contains("copper reinforcement | 20 g"));
    run(&mut session, "wait boundary");
    let catalog = run(&mut session, "mine");
    assert!(
        catalog.contains("300 with 2 using 1 | copper | ready"),
        "{catalog}"
    );
    let report = run(&mut session, "mine copper 300 with 2 repeat 1");
    assert!(
        report.contains("Mining produced: 300 g copper ore"),
        "{report}"
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    natural_copper_workshop_continuation(&mut session);
}

/// Replay the observed natural route from the upgraded pick to the first
/// powered batch. No provisioned opening resources or privileged mutations.
fn natural_copper_workshop_continuation(session: &mut Session) {
    move_along(
        session,
        &[
            "trek w 8 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "craft 7",
            "wait finish",
            "craft 8",
            "wait finish",
            "assemble 33",
            "take 1",
            "dress 15 11 100 with 3 repeat 3",
            "trek s 11 rugged steady",
            "trek e 2 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "trek s 6 rugged steady",
            "trek w 1 rugged steady",
            "begin gather 1 max",
            "wait finish",
            "craft 8 4",
            "wait finish",
            "craft 9 2",
            "wait finish",
            "craft 64",
            "wait finish",
            "trek w 13 rugged steady",
            "trek n 5 rugged steady",
            "begin gather 1 1500",
            "wait finish",
            "craft 65",
            "wait finish",
            "trek s 5 rugged steady",
            "assemble 7",
            "take 1",
            "build-power 5",
            "assemble 10",
            "trek e 20 rugged steady",
            "trek n 10 rugged steady",
            "drink 1",
            "wait finish",
            "trek n 7 rugged steady",
            "wait boundary",
            "mine copper 300 with 2 repeat 2",
            "trek s 17 rugged steady",
            "trek w 20 rugged steady",
            "wait boundary",
        ],
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let before = snapshot(session);
    let menu = run(session, "crush");
    assert!(menu.contains("0 J / 500 J | empty"), "{menu}");
    assert_eq!(snapshot(session), before);
    let receipt = run(session, "generate 1 1 fill with 4");
    assert!(receipt.contains("Projected completion charge: 500 J / 500 J"));
    assert!(run(session, "wait finish").contains("Manual power produced: 500 J"));
    let before = snapshot(session);
    let menu = run(session, "crush");
    assert!(menu.contains("stone toggle crusher"), "{menu}");
    assert!(
        menu.contains("max 500 g in 4m 12s | 500 J | ready"),
        "{menu}"
    );
    assert_eq!(snapshot(session), before);
    let receipt = run(session, "crush 1 500");
    assert!(receipt.contains("Runs unattended"), "{receipt}");
    let checkpoint = snapshot(session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let interrupted = run(session, "wait finish");
    assert!(interrupted.contains("weather has shifted"), "{interrupted}");
    assert!(
        !interrupted.contains("Received 500 g crushed copper ore"),
        "{interrupted}"
    );
    assert_eq!(interrupted, run(&mut restored, "wait finish"));
    assert_eq!(snapshot(session), snapshot(&restored));
    let before = snapshot(session);
    for command in [
        "generate 1 1 fill with 4",
        "generate 1 1 target 400 with 4",
        "generate 1 1 100 with 4",
    ] {
        let blocker = session.command(command).unwrap_err();
        assert!(blocker.contains("reserved by production job"), "{blocker}");
        assert!(
            blocker.contains("'wait finish' until the store is released"),
            "{blocker}"
        );
        assert!(blocker.contains("refresh 'power'"), "{blocker}");
        assert_eq!(snapshot(session), before);
    }
    let menu = run(session, "power");
    assert!(
        menu.contains("'wait finish' until the store is released"),
        "{menu}"
    );
    assert_eq!(snapshot(session), before);
    let done = run(session, "wait finish");
    assert!(done.contains("Received 500 g crushed copper ore"), "{done}");
    assert_eq!(done, run(&mut restored, "wait finish"));
    assert_eq!(snapshot(session), snapshot(&restored));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
    natural_copper_separator_continuation(session);
}

fn natural_copper_separator_continuation(session: &mut Session) {
    let local = run(session, "look");
    assert!(
        local.contains("Placed stone flywheel accumulator here (use 'power')"),
        "{local}"
    );
    assert!(
        local.contains("Placed stone-ring campfire here (use 'fire')"),
        "{local}"
    );
    let remote = run(session, "trek n 5 rugged steady");
    assert!(
        remote.contains("Visible stone flywheel accumulator 5 south, 2 up at (-363,-4,82) (stand there and use 'power')"),
        "{remote}"
    );
    let checkpoint = snapshot(session);
    assert!(session.command("generate 1 1 fill with 4").is_err());
    assert!(session.command("recover-energy 2").is_err());
    assert_eq!(snapshot(session), checkpoint);
    move_along(
        session,
        &[
            "begin gather 1 1100",
            "wait finish",
            "craft 7",
            "wait finish",
            "craft 8 2",
            "wait finish",
            "trek s 5 rugged steady",
            "assemble 11",
            "wait boundary",
        ],
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(session, "generate 1 1 fill with 4");
    assert!(run(session, "wait finish").contains("Manual power produced: 500 J"));
    let menu = run(session, "separate");
    assert!(
        menu.contains("stone rocking separator")
            && menu.contains("max 500 g in 2m 50s | 125 J | ready"),
        "{menu}"
    );
    run(session, "separate 2 500");
    let interrupted = run(session, "wait finish");
    assert!(interrupted.contains("weather has shifted"), "{interrupted}");
    let done = run(session, "wait finish");
    for receipt in [
        "Received 45 g native copper",
        "Received 5 g crushed stone",
        "Received 450 g crushed stone",
    ] {
        assert!(done.contains(receipt), "{done}");
    }
    assert!(run(session, "inventory").contains("native copper | 70 g"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn powered_ore_menus_discover_missing_authored_infrastructure_without_mutation() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    for (command, station) in [
        ("crush", "stone toggle crusher (assemble 10)"),
        ("separate", "stone rocking separator (assemble 11)"),
        ("screen", "timber-framed copper shaker screen (assemble 20)"),
    ] {
        let menu = run(&mut session, command);
        assert!(menu.contains("No currently feasible"), "{menu}");
        assert!(menu.contains(station), "{menu}");
        assert!(!menu.contains("workshop jaw crusher"), "{menu}");
        assert!(!menu.contains("workshop gravity separator"), "{menu}");
        assert!(!menu.contains("workshop dry screen"), "{menu}");
        assert!(!menu.contains("small mechanical drive"), "{menu}");
        assert!(
            menu.contains("stone flywheel accumulator (build-power 5)"),
            "{menu}"
        );
        assert!(
            menu.contains("not a promise of feed suitability or batch readiness"),
            "{menu}"
        );
        assert_eq!(snapshot(&session), before);
    }
    let grind = run(&mut session, "crush find grind crushed ore");
    assert!(
        grind.contains("stone rotary quern (assemble 18)"),
        "{grind}"
    );
    assert!(
        !grind.contains("stone toggle crusher (assemble 10)"),
        "{grind}"
    );
    let screen = run(&mut session, "screen find hematite");
    assert!(
        screen.contains("timber riddle sizing screen (assemble 26)"),
        "{screen}"
    );
    assert!(
        screen.contains("Possible feed preparation: 'crush find grind crushed ore'"),
        "{screen}"
    );
    for command in [
        "crush find unavailable nonsense",
        "screen find unavailable nonsense",
    ] {
        let report = run(&mut session, command);
        assert!(!report.contains("Missing local equipment"), "{report}");
        assert!(!report.contains("Possible feed preparation"), "{report}");
    }
    assert_eq!(snapshot(&session), before);
}

#[test]
fn energy_construction_receipts_distinguish_local_rows_from_recovery_ids() {
    let mut session = Session::new(24318).unwrap();
    move_along(
        &mut session,
        &[
            "trek e 1 steady",
            "trek e 2 steady",
            "begin gather 1 4000",
            "wait finish",
            "build-fire",
            "craft 9",
            "wait finish",
            "trek w 1 steady",
            "trek s 1 steady",
            "begin gather 1 1000",
            "wait finish",
            "craft 8",
            "wait finish",
            "trek n 1 steady",
            "trek e 1 steady",
        ],
    );
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let power = run(&mut session, "build-power 5");
    assert!(power.contains("local power store 1"), "{power}");
    assert!(power.contains("Stable store ID 2"), "{power}");
    let thermal = run(&mut session, "build-heat 17");
    assert!(thermal.contains("local thermal store 1"), "{thermal}");
    assert!(thermal.contains("Stable store ID 3"), "{thermal}");
    let power_ids = super::power::stores(&session.registries, &session.state);
    let thermal_ids = super::thermal::stores(&session.registries, &session.state);
    assert_eq!(power_ids[0].value(), 2);
    assert_eq!(
        thermal_ids.iter().map(|id| id.value()).collect::<Vec<_>>(),
        [3, 1]
    );
    run(&mut session, "recover-energy 3");
    assert_eq!(
        super::thermal::stores(&session.registries, &session.state),
        [thermal_ids[1]]
    );
    assert_eq!(
        super::power::stores(&session.registries, &session.state),
        power_ids
    );
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
}

#[test]
fn player_built_crank_and_flywheel_power_real_crushing_and_separation() {
    use deep_hearth::core::quantity::{Energy, Mass};
    let mut session = Session::new(24318).unwrap();
    move_along(
        &mut session,
        &["e 20", "wait 10", "e 20", "wait 10", "e 20", "wait 10"],
    );
    for command in [
        "gather 1 3000",
        "gather 1 4000",
        "craft 7 3",
        "craft 9 2",
        "craft 64",
        "craft 65",
    ] {
        run(&mut session, command);
        finish_work(&mut session);
    }
    move_along(&mut session, &["w 20", "wait 10", "s 20", "wait 10"]);
    for command in ["gather 1 4000", "gather 1 4000", "craft 8 8"] {
        run(&mut session, command);
        finish_work(&mut session);
    }
    for command in ["assemble 21", "take 1", "assemble 6", "take 1"] {
        run(&mut session, command);
    }
    move_along(&mut session, &["w 20", "wait 10", "s 20", "wait 10"]);
    run(&mut session, "wait boundary");
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "mine copper 200 with 2");
    finish_work(&mut session);
    run(&mut session, "assemble 7");
    run(&mut session, "assemble 10");
    run(&mut session, "assemble 11");
    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    run(&mut session, "build-power 5");
    let before = snapshot(&session);
    let catalog = run(&mut session, "power");
    assert!(catalog.contains("generate 1 1 JOULES at 1"), "{catalog}");
    assert!(catalog.contains("generate 1 1 fill at 1 | generates 500 J | projected completion charge 500 J / 500 J | work "), "{catalog}");
    assert!(
        catalog.contains("stone flywheel accumulator | 0 J / 500 J"),
        "{catalog}"
    );
    for command in ["crush", "separate", "screen"] {
        let menu = run(&mut session, command);
        assert!(menu.contains("No currently feasible"), "{menu}");
        assert!(
            menu.contains("Power store 1: stone flywheel accumulator | 0 J / 500 J"),
            "{menu}"
        );
        assert!(menu.contains("empty; inspect 'power'"), "{menu}");
        let missing_store = menu
            .lines()
            .find(|line| line.contains("Missing compatible local energy store"));
        if command == "separate" {
            // A mechanical flywheel is present, but the distinct magnetic
            // separation family still requires an electrical buffer.
            let missing = missing_store.expect("missing electrical route");
            assert!(
                missing.contains("copper-plate electrical buffer (build-power 10)"),
                "{menu}"
            );
            assert!(!missing.contains("stone flywheel accumulator"), "{menu}");
        } else {
            assert!(missing_store.is_none(), "{menu}");
        }
        if command == "crush" {
            assert!(
                !menu.contains("stone toggle crusher (assemble 10)"),
                "{menu}"
            );
            assert!(menu.contains("Charge-limited: crush ore"), "{menu}");
            assert!(
                menu.contains("200 g needs 200 J total, 0 J available"),
                "{menu}"
            );
            assert!(menu.contains("not numbered work choices"), "{menu}");
        }
        if command == "separate" {
            assert!(
                !menu.contains("stone rocking separator (assemble 11)"),
                "{menu}"
            );
            assert!(
                !menu.contains("Charge-limited:"),
                "uncrushed ore is not suitable: {menu}"
            );
        }
    }
    assert!(!run(&mut session, "crush find hematite").contains("Charge-limited:"));
    assert!(catalog.contains("need 20 g copper reinforcement (0 g available in selected source)"));
    assert!(
        session
            .command("upgrade-power 1 6")
            .unwrap_err()
            .contains("need 20 g copper reinforcement")
    );
    assert_eq!(snapshot(&session), before);
    for command in [
        "build-power 1",
        "generate 1 1 0 at 1",
        "generate 1 1 0.0000000001 at 1",
        "generate 1 1 -1 at 1",
        "generate 1 1 400.0000000011 at 1",
        "generate 1 1 99999999 at 1",
        "generate 1 1 300 at 2",
        "crush 1",
        "separate 1",
    ] {
        assert!(session.command(command).is_err(), "{command}");
        assert_eq!(snapshot(&session), before);
    }
    let store = session
        .state
        .available_local_energy_stores()
        .next()
        .unwrap()
        .id();
    assert_charge_limited_ore_recovery(&session, store);
    let crank = super::equipment::local_stationary(&session.state)[0];
    let condition = session
        .state
        .equipment()
        .get_equipment(crank)
        .unwrap()
        .condition();
    let started = run(&mut session, "generate 1 1 400.125 at 1");
    assert!(
        started.contains("Started generation of 400.125 J"),
        "{started}"
    );
    let checkpoint = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let receipt = finish_work(&mut session);
    assert!(
        receipt.contains("Manual power produced: 400.125 J"),
        "{receipt}"
    );
    assert_eq!(receipt, finish_work(&mut restored));
    assert_eq!(snapshot(&session), snapshot(&restored));
    let charged = session.state.energy().get_store(store).unwrap().stored();
    assert_eq!(charged, Energy::from_nanojoules(400_125_000_000));
    let before_fill = snapshot(&session);
    let mut targeted = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_fill)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    for invalid in [
        "generate 1 1 target 0 at 1",
        "generate 1 1 target 450.0000000001 at 1",
        "generate 1 1 target 500.000000001 at 1",
        "generate 1 1 target at 1",
        "generate 1 1 target 450 with 1",
    ] {
        assert!(targeted.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&targeted), before_fill);
    }
    assert!(run(&mut targeted, "generate 1 1 target 400 at 1").contains("already meets"));
    assert_eq!(snapshot(&targeted), before_fill);
    let start = run(&mut targeted, "generate 1 1 target 450 at 1");
    assert!(start.contains("Started generation of 53.475 J"), "{start}");
    assert!(
        start.contains("Projected completion charge: 450 J / 500 J"),
        "{start}"
    );
    let mut target_replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&targeted))
            .unwrap()
            .into_state(&targeted.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut targeted), finish_work(&mut target_replay));
    assert_eq!(snapshot(&targeted), snapshot(&target_replay));
    assert_eq!(
        targeted.state.energy().get_store(store).unwrap().stored(),
        Energy::from_nanojoules(450_000_000_000)
    );

    let mut fill = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before_fill)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let envelope = deep_hearth::labor::assess_manual_power_energy_envelope(
        &fill.registries,
        &fill.state,
        deep_hearth::labor::ManualPowerEnergyEnvelopeRequest::new(
            deep_hearth::labor::ManualPowerMethodId::new(1),
            crank,
            store,
            Energy::from_nanojoules(500_000_000_000),
        ),
    )
    .unwrap();
    let expected = envelope.maximum_destination_energy();
    assert!(expected > charged && expected < Energy::from_nanojoules(500_000_000_000));
    let fill_snapshot = snapshot(&fill);
    let preview = run(&mut fill, "power");
    assert!(
        preview.contains(&format!(
            "projected completion charge {} / 500 J",
            super::power::joule_label(expected)
        )),
        "{preview}"
    );
    assert_eq!(snapshot(&fill), fill_snapshot);
    let started_fill = run(&mut fill, "generate 1 1 fill at 1");
    assert!(
        started_fill.contains(&format!(
            "Projected completion charge: {} / 500 J",
            super::power::joule_label(expected)
        )),
        "{started_fill}"
    );
    assert!(
        started_fill.contains("Started generation of"),
        "{started_fill}"
    );
    let mut fill_replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&fill))
            .unwrap()
            .into_state(&fill.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(finish_work(&mut fill), finish_work(&mut fill_replay));
    assert_eq!(snapshot(&fill), snapshot(&fill_replay));
    assert_eq!(
        fill.state.energy().get_store(store).unwrap().stored(),
        expected
    );
    let mut full = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut full, "generate 1 1 fill at 1");
    finish_work(&mut full);
    assert_eq!(
        full.state.energy().get_store(store).unwrap().stored(),
        Energy::from_nanojoules(500_000_000_000)
    );
    let full_snapshot = snapshot(&full);
    assert!(run(&mut full, "power").contains("generate 1 1 fill at 1 | already full"));
    assert_eq!(snapshot(&full), full_snapshot);
    assert!(run(&mut full, "generate 1 1 fill at 1").contains("already full"));
    assert_eq!(snapshot(&full), full_snapshot);
    assert_eq!(snapshot(&session), before_fill);
    let blocked = session.command("upgrade-power 1 6").unwrap_err();
    assert!(blocked.contains("400.125 J"), "{blocked}");
    assert!(
        session
            .state
            .equipment()
            .get_equipment(crank)
            .unwrap()
            .condition()
            < condition
    );
    let before = snapshot(&session);
    let menu = run(&mut session, "crush");
    assert!(menu.contains("stone toggle crusher"), "{menu}");
    assert!(menu.contains("copper ore, 200 g"), "{menu}");
    let grind = run(&mut session, "crush find grind crushed ore");
    assert!(
        grind.contains("No matching feasible local powered batch"),
        "{grind}"
    );
    assert!(
        grind.contains("stone rotary quern (assemble 18)"),
        "{grind}"
    );
    assert!(!grind.contains("stone toggle crusher"), "{grind}");
    assert_eq!(snapshot(&session), before);
    assert!(session.command("crush 1 999999").is_err());
    assert_eq!(snapshot(&session), before);
    assert_powered_ore_repeat(&session);
    let mut aligned = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut aligned, "wait 1");
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&aligned))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, "crush 1 100");
    let actual = run(&mut aligned, "begin crush 1 100");
    assert!(actual.contains("Begin: advanced"), "{actual}");
    assert!(actual.ends_with(&expected), "{actual}");
    assert_eq!(snapshot(&aligned), snapshot(&manual));
    let started = run(&mut session, "crush 1 100");
    assert!(started.contains("Runs unattended"), "{started}");
    assert!(session.state.player_work().active().is_none());
    let checkpoint = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let done = run(&mut session, "wait finish");
    assert!(done.contains("Received 100 g crushed copper ore"), "{done}");
    assert_eq!(done, run(&mut restored, "wait finish"));
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(session.state.energy().get_store(store).unwrap().stored() < charged);
    let projection = project_player_inventory(&session.registries, &session.state).unwrap();
    let crushed = carried_stack(&session, "crushed copper ore");
    assert_eq!(
        projection.carried().stacks()[crushed - 1].mass(),
        Mass::from_milligrams(100_000)
    );
    run(&mut session, "ground");
    let before = snapshot(&session);
    let menu = run(&mut session, "separate");
    assert!(menu.contains("stone rocking separator"), "{menu}");
    assert!(
        menu.contains("separate native copper from crushed ore"),
        "{menu}"
    );
    assert!(menu.contains("max 100 g"), "{menu}");
    let filtered = run(&mut session, "separate find COPPER");
    assert!(
        filtered.contains("  1. separate native copper"),
        "{filtered}"
    );
    assert!(run(&mut session, "separate find hematite").contains("No matching feasible"));
    assert_eq!(snapshot(&session), before);
    for invalid in [
        "separate 1 100.001",
        "separate 1 0",
        "separate 0",
        "separate 1 waste pack",
        "separate 1 coarse 1",
        "separate 1 waste 999",
        "crush 1 waste 1",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&session), before);
    }
    let stored = session.state.energy().get_store(store).unwrap().stored();
    let mut aligned = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut aligned, "wait 1");
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&aligned))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut manual, "wait boundary");
    let expected = run(&mut manual, "separate 1 waste 1");
    let actual = run(&mut aligned, "begin separate 1 waste 1");
    assert!(actual.contains("Begin: advanced"), "{actual}");
    assert!(actual.ends_with(&expected), "{actual}");
    assert_eq!(snapshot(&aligned), snapshot(&manual));
    let started = run(&mut session, "separate 1 waste 1");
    assert!(started.contains("Runs unattended"), "{started}");
    assert!(
        started.contains("Primary output: carried; secondary output: container 1."),
        "{started}"
    );
    let pending = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        pending.carried().reserved_inbound(),
        Mass::from_milligrams(9_000)
    );
    assert_eq!(
        pending.local_containers()[0].reserved_inbound(),
        Mass::from_milligrams(91_000)
    );
    assert!(session.state.player_work().active().is_none());
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(&session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut done = String::new();
    for _ in 0..10 {
        if session.state.production().jobs().next().is_none() {
            break;
        }
        let report = run(&mut session, "wait finish");
        assert_eq!(report, run(&mut restored, "wait finish"));
        done.push_str(&report);
    }
    assert!(session.state.production().jobs().next().is_none(), "{done}");
    assert!(
        done.contains("Received 9 g native copper (carried)"),
        "{done}"
    );
    assert!(done.contains("Received 1 g crushed stone"), "{done}");
    assert!(done.contains("Received 90 g crushed stone"), "{done}");
    let settled = project_player_inventory(&session.registries, &session.state).unwrap();
    assert_eq!(
        settled.local_containers()[0].stored(),
        Mass::from_milligrams(91_000)
    );
    assert_eq!(settled.local_containers()[0].reserved_inbound(), Mass::ZERO);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(session.state.energy().get_store(store).unwrap().stored() < stored);
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

fn snapshot(session: &Session) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&session.registries, &session.state)).unwrap()
}

fn assert_powered_ore_repeat(session: &Session) {
    let fork = |session: &Session| Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let mut repeated = fork(session);
    let mut manual = fork(session);
    let before = snapshot(&repeated);
    for invalid in [
        "crush 1 100 repeat 0",
        "crush 1 100 repeat 33",
        "crush 1 999999 repeat 2",
    ] {
        assert!(repeated.command(invalid).is_err(), "{invalid}");
        assert_eq!(snapshot(&repeated), before);
    }
    for player in [&mut manual, &mut repeated] {
        run(player, "wait 1");
    }
    run(&mut manual, "wait boundary");
    // Small batches fit within the same uninterrupted worksite observation.
    for _ in 0..2 {
        run(&mut manual, "crush 1 25");
        let receipt = run(&mut manual, "wait finish");
        assert!(
            receipt.contains("Received 25 g crushed copper ore"),
            "{receipt}"
        );
    }
    let report = run(&mut repeated, "begin crush 1 25 repeat 2");
    assert!(report.contains("Begin: advanced"), "{report}");
    assert!(
        report.contains("Powered repeat: 2 batches completed."),
        "{report}"
    );
    assert_eq!(snapshot(&manual), snapshot(&repeated));
    run(&mut manual, "ground");
    run(&mut repeated, "ground");
    for _ in 0..2 {
        run(&mut manual, "separate 1 25 waste 1");
        let receipt = run(&mut manual, "wait finish");
        assert!(receipt.contains("native copper"), "{receipt}");
    }
    let report = run(&mut repeated, "separate 1 25 waste 1 repeat 3");
    assert!(
        report.contains("Powered repeat: 2 batches completed."),
        "{report}"
    );
    assert!(report.contains("selected stack exhausted"), "{report}");
    assert_eq!(snapshot(&manual), snapshot(&repeated));
    deep_hearth::persistence::validate_persistable_state(&repeated.registries, &repeated.state)
        .unwrap();

    // The longer reference route crosses a real observable interruption.
    // Count only completed receipts and leave the interrupted job running.
    let mut manual = fork(session);
    let mut repeated = fork(session);
    for player in [&mut manual, &mut repeated] {
        run(player, "wait 1");
    }
    run(&mut manual, "wait boundary");
    let mut completed = 0;
    for _ in 0..2 {
        run(&mut manual, "crush 1 100");
        let receipt = run(&mut manual, "wait finish");
        if !receipt.contains("Received 100 g crushed copper ore") {
            break;
        }
        completed += 1;
    }
    assert!(completed < 2);
    assert!(manual.state.production().jobs().next().is_some());
    let report = run(&mut repeated, "begin crush 1 100 repeat 2");
    assert!(report.contains("Powered repeat interrupted"), "{report}");
    assert!(
        report.contains(&format!("Powered repeat: {completed} batches completed.")),
        "{report}"
    );
    assert_eq!(snapshot(&manual), snapshot(&repeated));
    assert!(
        finish_charge_recovery_batch(&mut repeated).contains("Received 100 g crushed copper ore")
    );
}

/// Play the charge-limited route on a separate continuation of the same
/// ordinary worksite, preserving the original test's generation experiments.
fn assert_charge_limited_ore_recovery(
    session: &Session,
    store: deep_hearth::energy::EnergyStoreId,
) {
    let mut player = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(session))
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut player, "generate 1 1 target 100 at 1");
    finish_work(&mut player);
    let before = snapshot(&player);
    let partial = run(&mut player, "crush find copper");
    assert!(partial.contains("max 100 g"), "{partial}");
    assert!(
        partial.contains("200 g needs 200 J total, 100 J available"),
        "{partial}"
    );
    assert_eq!(snapshot(&player), before);
    run(&mut player, "generate 1 1 target 200 at 1");
    finish_work(&mut player);
    let charged = run(&mut player, "crush");
    assert!(charged.contains("max 200 g"), "{charged}");
    assert!(!charged.contains("Charge-limited:"), "{charged}");
    run(&mut player, "crush 1 200");
    let done = finish_charge_recovery_batch(&mut player);
    assert!(done.contains("Received 200 g crushed copper ore"), "{done}");
    assert!(
        player
            .state
            .energy()
            .get_store(store)
            .unwrap()
            .stored()
            .is_zero()
    );
    let before = snapshot(&player);
    let empty = run(&mut player, "separate find copper");
    assert!(
        empty.contains("Charge-limited: separate native copper from crushed ore"),
        "{empty}"
    );
    assert!(
        empty.contains("200 g needs 50 J total, 0 J available"),
        "{empty}"
    );
    assert!(player.command("separate 1").is_err());
    assert_eq!(snapshot(&player), before);
    run(&mut player, "generate 1 1 target 50 at 1");
    finish_work(&mut player);
    let ready = run(&mut player, "separate find copper");
    assert!(ready.contains("1. separate native copper"), "{ready}");
    assert!(!ready.contains("Charge-limited:"), "{ready}");
    run(&mut player, "separate 1 200");
    let done = finish_charge_recovery_batch(&mut player);
    assert!(done.contains("Received 18 g native copper"), "{done}");
    assert_eq!(
        calculate_matter_accounting(&player.state).unwrap().total(),
        calculate_matter_accounting(&session.state).unwrap().total()
    );
}

fn finish_charge_recovery_batch(session: &mut Session) -> String {
    let mut output = String::new();
    for _ in 0..10 {
        if session.state.production().jobs().next().is_none() {
            break;
        }
        output.push_str(&run(session, "wait finish"));
    }
    assert!(
        session.state.production().jobs().next().is_none(),
        "{output}"
    );
    output
}

fn run(session: &mut Session, command: &str) -> String {
    session
        .command(command)
        .unwrap_or_else(|error| panic!("{command}: {error}"))
        .0
}

fn finish_work(session: &mut Session) -> String {
    let mut output = String::new();
    for _ in 0..25 {
        if session.state.player_work().active().is_none() {
            return output;
        }
        output.push_str(&run(session, "wait work"));
    }
    panic!("ordinary player work did not finish after 25 bounded waits");
}

fn move_along(session: &mut Session, controls: &[&str]) {
    for command in controls {
        run(session, command);
    }
}

fn equipped_for_copper_survey_and_mining() -> Session {
    equipped_for_copper_with_dressing(false)
}

fn equipped_for_copper_with_dressing(dressing: bool) -> Session {
    let mut session = Session::new(24318).unwrap();
    // Stone tools, acquired evidence and hand dressing precede first copper.
    move_along(
        &mut session,
        &["e 20", "wait 10", "e 20", "wait 10", "e 20", "wait 10"],
    );
    run(
        &mut session,
        if dressing {
            "gather 1 4000"
        } else {
            "gather 1 2000"
        },
    );
    finish_work(&mut session);
    run(
        &mut session,
        if dressing { "craft 7 4" } else { "craft 7 2" },
    );
    finish_work(&mut session);
    move_along(&mut session, &["w 20", "wait 10", "s 20", "wait 10"]);
    if dressing {
        run(&mut session, "gather 1 5000");
        finish_work(&mut session);
    }
    run(&mut session, "gather 1 2000");
    finish_work(&mut session);
    run(
        &mut session,
        if dressing { "craft 8 5" } else { "craft 8 2" },
    );
    finish_work(&mut session);
    if dressing {
        run(&mut session, "craft 14 2");
        finish_work(&mut session);
    }

    assert!(run(&mut session, "assemble 21").contains("stone geological sampling hammer"));
    run(&mut session, "take 1");
    assert!(run(&mut session, "assemble 6").contains("knapped stone pick"));
    run(&mut session, "take 1");
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("Carried equipment 1: stone geological sampling hammer"));
    assert!(inventory.contains("Carried equipment 2: knapped stone pick"));
    if dressing {
        run(&mut session, "assemble 33");
        run(&mut session, "take 1");
    }
    move_along(&mut session, &["w 20", "wait 10", "s 20", "wait 10"]);
    assert!(run(&mut session, "status").contains("At (9,2,10)"));
    run(&mut session, "wait boundary");
    if dressing {
        run(&mut session, "assemble 34");
    }
    session
}

#[test]
fn survey_catalog_identifies_local_stationary_instrument_before_pickup() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "equip 1");
    run(&mut session, "drop");
    run(&mut session, "wait boundary");
    let gear = run(&mut session, "gear");
    assert!(
        gear.contains("1. stone geological sampling hammer"),
        "{gear}"
    );
    let before = snapshot(&session);
    let catalog = run(&mut session, "surveys");
    let sampling = catalog
        .lines()
        .find(|line| line.contains("2. ExcavationSample"))
        .unwrap();
    assert!(sampling.contains("take 1"), "{sampling}");
    assert!(sampling.contains("at 1"), "{sampling}");
    assert!(
        !sampling.contains("with 1"),
        "the carried pick is not a hammer: {sampling}"
    );
    assert_eq!(snapshot(&session), before);
    let mut stationary = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    run(&mut stationary, "wait 1");
    run(&mut stationary, "begin prospect copper 2 at 1");
    assert!(finish_work(&mut stationary).contains("Prospecting finished"));
    assert!(run(&mut stationary, "knowledge").contains("hardness"));
    assert!(run(&mut stationary, "gear").contains("1. stone geological sampling hammer"));
    assert!(
        !run(&mut stationary, "inventory")
            .contains("Carried equipment 1: stone geological sampling hammer")
    );
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&stationary.registries, &stationary.state),
        Ok(())
    );
    run(&mut session, "take 1");
    let catalog = run(&mut session, "surveys");
    assert!(
        catalog.contains("with 1 (condition 100% -> 99%)"),
        "{catalog}"
    );
    run(&mut session, "prospect copper 2 with 1");
    assert!(finish_work(&mut session).contains("Prospecting finished"));
    assert!(run(&mut session, "knowledge").contains("hardness"));
    assert_eq!(
        deep_hearth::core::state::validate_loaded_state(&session.registries, &session.state),
        Ok(())
    );
}

#[test]
fn geological_commands_accept_full_authored_material_names() {
    use deep_hearth::content::{MATERIAL_GALENA, MATERIAL_IRON_SULFIDE};

    for (name, id) in [
        ("galena (PbS)", MATERIAL_GALENA),
        ("IRON SULFIDE (FeS)", MATERIAL_IRON_SULFIDE),
    ] {
        let mut named = equipped_for_copper_survey_and_mining();
        let mut numeric = equipped_for_copper_survey_and_mining();
        let before = snapshot(&named);
        let by_name = run(&mut named, &format!("prospect {name} 1"));
        let by_id = run(&mut numeric, &format!("prospect {} 1", id.value()));
        assert_eq!(by_name, by_id);
        assert_ne!(snapshot(&named), before);
        assert_eq!(snapshot(&named), snapshot(&numeric));
        finish_work(&mut named);
        finish_work(&mut numeric);
        assert_eq!(snapshot(&named), snapshot(&numeric));
        let before_mine = snapshot(&named);
        let named_mine = named.command(&format!("mine {name} 200 with 2 using 1"));
        let numeric_mine = numeric.command(&format!("mine {} 200 with 2 using 1", id.value()));
        assert_eq!(named_mine, numeric_mine);
        assert!(
            named_mine.is_err(),
            "unconfirmed ore must remain unavailable"
        );
        assert_eq!(snapshot(&named), before_mine);
        assert_eq!(snapshot(&named), snapshot(&numeric));
        for invalid in [
            format!("prospect {name}"),
            format!("prospect {name} 0"),
            format!("mine {name} 200 with 2 bogus 1"),
        ] {
            assert!(named.command(&invalid).is_err(), "{invalid}");
            assert_eq!(snapshot(&named), before_mine);
        }
    }
}

#[test]
fn field_prospecting_uses_acquired_evidence_and_cannot_invent_locality() {
    let mut session = Session::new(24318).unwrap();
    let before = snapshot(&session);
    assert!(run(&mut session, "knowledge").contains("(none acquired"));
    assert!(run(&mut session, "knowledge sites").contains("0 surveyed"));
    assert!(run(&mut session, "knowledge at 9 2 10").contains("(none acquired"));
    let all = run(&mut session, "surveys");
    assert!(all.contains("1. SurfaceExposure"));
    assert!(all.contains("2. ExcavationSample"));
    assert!(all.contains("none usable here"));
    let quick = all
        .lines()
        .find(|line| line.contains("2. ExcavationSample"))
        .unwrap();
    let extended = all
        .lines()
        .find(|line| line.contains("8. ExcavationSample"))
        .unwrap();
    assert!(quick.contains("hardness resolution 50000000 Pa"), "{quick}");
    assert!(quick.contains("surveyed mass resolution 5000 g"), "{quick}");
    assert!(
        extended.contains("surveyed mass resolution 1000 g"),
        "{extended}"
    );
    assert!(
        quick.contains("stone geological sampling hammer (assemble 21)"),
        "{quick}"
    );
    assert!(all.contains("aggregate multi-voxel evidence may need a separate exact-local survey"));
    let broad = run(&mut session, "surveys 2");
    assert!(!broad.contains("1. SurfaceExposure"));
    assert!(broad.contains("4. SurfaceExposure"));
    for invalid in [
        "surveys 0",
        "surveys 5",
        "knowledge 0",
        "knowledge sites 0",
        "knowledge sites 2",
        "knowledge at 9 2 10 5",
        "knowledge at 9223372036854775807 2 10",
        "prospect nonsense 1",
        "prospect copper 0",
        "prospect copper 1 2 with",
        "prospect copper 1 5",
        "prospect copper 2 with 1",
        "prospect copper 1 with 999",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(
        snapshot(&session),
        before,
        "readouts and rejected choices must be pure"
    );

    let mut session = equipped_for_copper_survey_and_mining();
    let original = snapshot(&session);
    let catalog = run(&mut session, "surveys");
    assert!(catalog.contains("with 1 (condition 100% -> 99%)"));
    assert!(catalog.contains("stone geological sampling hammer"));
    assert_eq!(snapshot(&session), original);
    let wide = run(&mut session, "prospect copper 4 2");
    assert!(wide.contains("2 x 2 voxels"));
    let _ = finish_work(&mut session);
    let broad_knowledge = run(&mut session, "knowledge");
    assert!(broad_knowledge.contains("copper | 1 observations | abundance"));
    let after_survey = snapshot(&session);
    let broad_details = run(&mut session, "knowledge 2");
    assert!(broad_details.contains("Sample #1: region (9,2,10) to (11,3,12) exclusive"));
    assert!(broad_details.contains("SurfaceExposure"));
    assert!(broad_details.contains("ppm"));
    let journal = run(&mut session, "knowledge sites");
    assert!(
        journal.contains("(9,2,10) to (11,3,12) exclusive (regional footprint)"),
        "{journal}"
    );
    assert!(journal.contains("trek toward 9 2 10"), "{journal}");
    let recorded = run(&mut session, "knowledge at 9 2 10 2");
    assert!(
        recorded.contains("Sample #1: region (9,2,10) to (11,3,12) exclusive"),
        "{recorded}"
    );
    assert_eq!(snapshot(&session), after_survey);
    let here = session.state.logistics().player().unwrap().position();
    let region = deep_hearth::spatial::VoxelBounds::new(
        here,
        deep_hearth::spatial::VoxelCoord::new(here.x() + 1, here.y() + 1, here.z() + 1),
    )
    .unwrap();
    let assessment = assess_geological_knowledge(
        session.state.geological_knowledge(),
        region,
        MATERIAL_COPPER,
    );
    assert!(matches!(
        assessment.consistency(),
        GeologicalEvidenceConsistency::Compatible { .. }
    ));
    assert!(
        resolve_mining_target(
            &session.state,
            MiningTargetRequest::new(region, MATERIAL_COPPER)
        )
        .is_err(),
        "2 x 2 aggregate evidence cannot be narrowed into an unobserved one-voxel deposit"
    );
    let before = snapshot(&session);
    let error = session.command("mine copper 300 with 2").unwrap_err();
    assert!(
        error.contains("positive lower abundance bound localized to one voxel"),
        "{error}"
    );
    assert_eq!(snapshot(&session), before);
}

#[test]
fn dressing_total_matches_exact_batches_and_reports_short_source() {
    let mut session = equipped_for_copper_with_dressing(true);
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "mine copper 200 with 2");
    finish_work(&mut session);
    let ore = carried_stack(&session, "copper ore");
    let before = snapshot(&session);
    let mut manual = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&before)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert!(
        session
            .command(&format!("dress 15 {ore} 100 total 0"))
            .is_err()
    );
    assert_eq!(snapshot(&session), before);
    let receipt = run(
        &mut session,
        &format!("dress 15 {ore} 100 with 3 total 175"),
    );
    assert!(
        receipt.contains("Dressing total: 175 of 175 g processed in 2 batches."),
        "{receipt}"
    );
    for mass in [100, 75] {
        let ore = carried_stack(&manual, "copper ore");
        run(&mut manual, &format!("dress 15 {ore} {mass} with 3"));
        finish_work(&mut manual);
    }
    assert_eq!(snapshot(&session), snapshot(&manual));
    let ore = carried_stack(&session, "copper ore");
    let receipt = run(&mut session, &format!("dress 15 {ore} 100 with 3 total 80"));
    assert!(
        receipt.contains("Dressing total: 25 of 80 g processed in 1 batches."),
        "{receipt}"
    );
}

#[test]
fn mining_catalog_identifies_nominal_tool_construction_without_a_carried_pick() {
    let mut session = equipped_for_copper_survey_and_mining();
    run(&mut session, "prospect copper 2 with 1");
    finish_work(&mut session);
    run(&mut session, "equip 2");
    run(&mut session, "drop");
    run(&mut session, "wait boundary");
    let before = snapshot(&session);
    let catalog = run(&mut session, "mine");
    assert!(
        catalog.contains("no usable carried mining tool"),
        "{catalog}"
    );
    assert!(
        catalog.contains("knapped stone pick (assemble 6)"),
        "{catalog}"
    );
    assert!(
        catalog.contains("Local nominal mining tool: knapped stone pick | take 1: ready"),
        "{catalog}"
    );
    assert!(
        catalog.contains("actual admission depends on the site and tool"),
        "{catalog}"
    );
    assert!(
        !catalog.contains("stone geological sampling hammer (assemble 21)"),
        "{catalog}"
    );
    assert_eq!(snapshot(&session), before);
    run(&mut session, "take 1");
    let catalog = run(&mut session, "mine");
    assert!(
        catalog.contains("with 2 using 1 | copper | ready"),
        "{catalog}"
    );
    assert!(
        !catalog.contains("no usable carried mining tool"),
        "{catalog}"
    );
}

#[test]
fn ordinary_wilderness_stone_pick_survey_and_ore_conserves_matter_and_replays() {
    let mut session = equipped_for_copper_survey_and_mining();
    let before = snapshot(&session);
    assert!(session.command("mine copper 300 with 2").is_err());
    assert_eq!(snapshot(&session), before);
    run(&mut session, "prospect copper 1");
    let completed = finish_work(&mut session);
    assert!(completed.contains("Prospecting finished"));
    let first = run(&mut session, "knowledge");
    assert!(first.contains("copper | 1 observations | abundance"));
    assert!(!first.contains("hardness"));
    let here = session.state.logistics().player().unwrap().position();
    let exact = deep_hearth::spatial::VoxelBounds::new(
        here,
        deep_hearth::spatial::VoxelCoord::new(here.x() + 1, here.y() + 1, here.z() + 1),
    )
    .unwrap();
    assert!(
        resolve_mining_target(
            &session.state,
            MiningTargetRequest::new(exact, MATERIAL_COPPER)
        )
        .is_err(),
        "coarse exposure cannot resolve the sparse weathered copper; a precise stone-hammer survey is required"
    );

    run(&mut session, "prospect copper 2 with 1");
    let evidence_saved = snapshot(&session);
    let mut replay = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&evidence_saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    let finished = finish_work(&mut session);
    let reproduced = finish_work(&mut replay);
    assert_eq!(finished, reproduced);
    assert_eq!(snapshot(&session), snapshot(&replay));
    assert!(finished.contains("Prospecting finished"));
    let local = run(&mut session, "knowledge");
    assert!(local.contains("copper | 2 observations"));
    let first_sample = local.find("Sample #1:").expect("first acquired sample");
    let second_sample = local.find("Sample #2:").expect("second acquired sample");
    assert!(
        first_sample < second_sample,
        "knowledge must retain acquired ID order"
    );
    assert_eq!(local.matches("Sample #1:").count(), 1);
    assert_eq!(local.matches("Sample #2:").count(), 1);
    assert!(local.contains("hardness 400..450 MPa"));
    assert!(local.contains("surveyed mass 25000..30000 g"));
    assert!(local.contains("historical acquired measurements"));
    let read_snapshot = snapshot(&session);
    for invalid in [
        "mine copper 0 with 2",
        "mine copper 500 with 2",
        "mine copper 300 with 1",
        "mine copper 300 with 3",
        "mine copper 300 with 2 using 0",
        "mine copper 300 with 2 using 99",
        "mine uranium 300 with 2",
    ] {
        assert!(session.command(invalid).is_err(), "{invalid}");
    }
    assert_eq!(snapshot(&session), read_snapshot);

    let conserved = calculate_matter_accounting(&session.state).unwrap().total();
    let started = run(&mut session, "mine copper 200 with 2");
    assert!(started.contains("Started 200 g copper extraction"));
    assert!(started.contains("Work: hand pick mining; scheduled completion in"));
    let mining_saved = snapshot(&session);
    let mut restored = Session {
        registries: build_registries(),
        state: serde_json::from_slice::<LoadedSaveEnvelope>(&mining_saved)
            .unwrap()
            .into_state(&session.registries)
            .unwrap(),
        seed: None,
    };
    assert_eq!(snapshot(&restored), mining_saved);
    let mined = finish_work(&mut session);
    let replicated = finish_work(&mut restored);
    assert_eq!(mined, replicated);
    assert_eq!(snapshot(&session), snapshot(&restored));
    assert!(mined.contains("Mining produced"));
    let inventory = run(&mut session, "inventory");
    assert!(inventory.contains("copper ore | 200 g"));
    assert!(inventory.contains("knapped stone pick | 1000 g | condition 99%"));
    assert_eq!(
        calculate_matter_accounting(&session.state).unwrap().total(),
        conserved
    );
    assert!(
        run(&mut session, "knowledge").contains("surveyed mass 25000..30000 g"),
        "surveyed mass must remain dated knowledge, not reveal current hidden reserves"
    );

    move_along(&mut session, &["n 20", "wait 10"]);
    let remote_snapshot = snapshot(&session);
    assert!(session.command("mine copper 100 with 2").is_err());
    assert_eq!(snapshot(&session), remote_snapshot);
}
