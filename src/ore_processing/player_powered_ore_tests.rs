//! Player-owned powered ore choices retain exact custody and live authorization.

use super::*;

use crate::content::{
    ENERGY_MECHANICAL_SMALL_DRIVE, EQUIPMENT_STONE_CRUSHER, FORM_ORE, MATERIAL_CASSITERITE,
    MATERIAL_GALENA, PROCESS_CRUSH_ORE, build_registries,
};
use crate::core::quantity::Temperature;
use crate::core::state::validate_loaded_state;
use crate::energy::add_energy_store_with_initial_for_fixture;
use crate::equipment::validate_assemble_equipment;
use crate::inventory::{
    add_solid_stockpile_for_test, deposit_lot_for_test, project_material_stacks,
};
use crate::logistics::{
    place_energy_store_for_fixture, place_equipment_for_fixture, validate_place_ground_stockpile,
};
use crate::material::CommodityKey;
use crate::player::validate_admit_player;
use crate::spatial::VoxelCoord;
use crate::survival::{Vitality, player_record_with_thermal_comfort};

#[test]
fn dead_actor_cannot_inspect_a_retained_powered_ore_choice_before_authorization() {
    let registries = build_registries();
    let mut state = AppState::new();
    let carried = validate_admit_player(&registries, &state, VoxelCoord::new(0, 0, 0))
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let ore = CommodityKey::new(MATERIAL_GALENA, FORM_ORE);
    let mass = Mass::from_milligrams(100_000);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        ore,
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .into_iter()
        .find(|stack| stack.commodity() == ore)
        .unwrap();
    // The original stack and observed quantity are real custody. Unused machine
    // identities are not inspected when the player is no longer alive.
    let option = PlayerPoweredOreOption {
        stack,
        process: PROCESS_CRUSH_ORE,
        equipment: EquipmentId::new(98_101),
        store: EnergyStoreId::new(98_102),
        destination: carried,
        maximum_mass: mass,
        duration: TickSpan::new(1),
        required_energy: Energy::ZERO,
        deferred_until_boundary: false,
    };
    let player = state.survival().player().copied().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            player.metabolic_energy(),
            player.hydration(),
            Vitality::ZERO,
            player.nutrition(),
            player.vitality_recovery_remainder(),
            player.thermal_comfort_ppm(),
        ),
    );
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        ore,
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    for requested in [Mass::ZERO, mass, Mass::from_milligrams(100_001)] {
        assert!(matches!(
            validate_start_player_powered_ore_option(&registries, &state, &option, requested),
            Err(PlayerPoweredOreOptionError::Start(
                StartPlayerProcessError::PlayerDead
            ))
        ));
    }
    assert_eq!(state, before);
}

#[test]
fn separate_ore_stacks_share_provider_limits_without_merging_choices_or_custody() {
    let registries = build_registries();
    let mut state = AppState::new();
    let at = VoxelCoord::new(0, 0, 0);
    let temperature = Temperature::from_millikelvin(293_150);
    let profile = registries
        .equipment()
        .get_equipment(EQUIPMENT_STONE_CRUSHER)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let assembly = add_solid_stockpile_for_test(&mut state, profile.input_mass()).unwrap();
    for component in profile.inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            assembly,
            component.commodity(),
            component.mass(),
            temperature,
        )
        .unwrap();
    }
    let crusher =
        validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_CRUSHER, assembly)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    place_equipment_for_fixture(&mut state, crusher, at);
    let power = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(500_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, power, at);
    let mut feeds = Vec::new();
    for material in [MATERIAL_GALENA, MATERIAL_CASSITERITE] {
        let source =
            add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000)).unwrap();
        deposit_lot_for_test(
            &registries,
            &mut state,
            source,
            CommodityKey::new(material, FORM_ORE),
            Mass::from_milligrams(100_000),
            temperature,
        )
        .unwrap();
        validate_place_ground_stockpile(&state, source, at)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        feeds.push(source);
    }
    let output = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(60_000)).unwrap();
    validate_place_ground_stockpile(&state, output, at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_admit_player(&registries, &state, at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let before = state.clone();
    let choices = player_local_powered_ore_options(
        &registries,
        &state,
        PlayerPoweredOreOperation::Comminution,
    )
    .unwrap();
    assert_eq!(
        choices,
        player_local_powered_ore_options(
            &registries,
            &state,
            PlayerPoweredOreOperation::Comminution
        )
        .unwrap(),
        "the read-only catalog is deterministic"
    );
    assert_eq!(
        state, before,
        "menu inspection must not reserve any provider or lot"
    );
    let relevant = choices
        .iter()
        .filter(|choice| {
            choice.process() == PROCESS_CRUSH_ORE
                && choice.equipment() == crusher
                && choice.energy_store() == power
                && choice.destination() == output
        })
        .collect::<Vec<_>>();
    assert_eq!(
        relevant.len(),
        2,
        "both distinct ore sources remain visible"
    );
    for (source, material) in feeds
        .into_iter()
        .zip([MATERIAL_GALENA, MATERIAL_CASSITERITE])
    {
        let matching = relevant
            .iter()
            .filter(|choice| {
                choice.source() == source && choice.feed() == CommodityKey::new(material, FORM_ORE)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            matching.len(),
            1,
            "distinct source and material must not be conflated"
        );
        assert_eq!(matching[0].maximum_mass(), Mass::from_milligrams(60_000));
        assert!(!matching[0].deferred_until_boundary());
    }
    let first = relevant[0];
    let second = relevant[1];
    let job =
        validate_start_player_powered_ore_option(&registries, &state, first, first.maximum_mass())
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert!(state.production().get_job(job).is_some());
    assert!(matches!(
        validate_start_player_powered_ore_option(
            &registries,
            &state,
            second,
            second.maximum_mass(),
        ),
        Err(PlayerPoweredOreOptionError::Stack(
            MaterialStackProjectionError::StaleInventoryRevision { .. }
        ))
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

fn assert_unattended_crusher_contention(
    reg: &Registries,
    state: &AppState,
    [first, second]: [crate::production::ProductionJobId; 2],
    output: StockpileId,
    conserved: crate::core::quantity::AggregateMass,
) {
    use crate::logistics::relocate_player_for_test;
    use crate::matter::calculate_matter_accounting;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::production::set_order_charge_resume;
    use crate::simulation::advance_control_tick;
    let mut away = state.clone();
    let mut disabled = state.clone();
    for id in [first, second] {
        set_order_charge_resume(&mut away, id, true).unwrap();
    }
    for branch in [&mut away, &mut disabled] {
        relocate_player_for_test(branch, VoxelCoord::new(1, 0, 0));
    }
    let saved = serde_json::to_vec(&SaveEnvelope::new(reg, &away)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(reg)
        .unwrap();
    for _ in 0..10_000 {
        if away.production().jobs().next().is_none() {
            break;
        }
        for branch in [&mut away, &mut replay, &mut disabled] {
            let _ = advance_control_tick(reg, branch).unwrap();
        }
    }
    assert_eq!(away, replay);
    assert!(
        away.production()
            .powered_ore_order(Some(first))
            .unwrap()
            .is_finished()
    );
    let blocked = away.production().powered_ore_order(Some(second)).unwrap();
    assert_eq!((blocked.completed(), blocked.active_job()), (1, None));
    assert_eq!(
        away.inventory()
            .get_stockpile(output)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(150_000)
    );
    assert_eq!(
        disabled
            .inventory()
            .get_stockpile(output)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(100_000)
    );
    for id in [first, second] {
        let order = disabled.production().powered_ore_order(Some(id)).unwrap();
        assert_eq!((order.completed(), order.active_job()), (1, None));
    }
    assert_eq!(
        calculate_matter_accounting(&away).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(reg, &away), Ok(()));
}

#[test]
fn independent_crusher_orders_contend_for_real_capacity_and_keep_stable_ids() {
    use crate::logistics::validate_transfer_local_stack;
    use crate::matter::calculate_matter_accounting;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::production::{
        LocalOrderError, cancel_powered_ore_order, resume_powered_ore_order,
        start_powered_ore_order, validate_resume_powered_ore_order,
    };
    use crate::simulation::advance_control_tick;

    let reg = build_registries();
    let mut state = AppState::new();
    let at = VoxelCoord::new(0, 0, 0);
    let temperature = Temperature::from_millikelvin(293_150);
    let profile = reg
        .equipment()
        .get_equipment(EQUIPMENT_STONE_CRUSHER)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let mut stations = Vec::new();
    for _ in 0..2 {
        let assembly = add_solid_stockpile_for_test(&mut state, profile.input_mass()).unwrap();
        for component in profile.inputs() {
            deposit_lot_for_test(
                &reg,
                &mut state,
                assembly,
                component.commodity(),
                component.mass(),
                temperature,
            )
            .unwrap();
        }
        let id = validate_assemble_equipment(&reg, &state, EQUIPMENT_STONE_CRUSHER, assembly)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        place_equipment_for_fixture(&mut state, id, at);
        stations.push(id);
    }
    let powers = [0, 1].map(|_| {
        let power = add_energy_store_with_initial_for_fixture(
            &reg,
            &mut state,
            ENERGY_MECHANICAL_SMALL_DRIVE,
            Energy::from_nanojoules(500_000_000_000),
        )
        .unwrap();
        place_energy_store_for_fixture(&mut state, power, at);
        power
    });
    let mut feeds = Vec::new();
    for material in [MATERIAL_GALENA, MATERIAL_CASSITERITE] {
        let source =
            add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000)).unwrap();
        deposit_lot_for_test(
            &reg,
            &mut state,
            source,
            CommodityKey::new(material, FORM_ORE),
            Mass::from_milligrams(100_000),
            temperature,
        )
        .unwrap();
        validate_place_ground_stockpile(&state, source, at)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        feeds.push(source);
    }
    let output = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(150_000)).unwrap();
    let overflow = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(50_000)).unwrap();
    for pile in [output, overflow] {
        validate_place_ground_stockpile(&state, pile, at)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&reg, &state, at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let batch = Mass::from_milligrams(50_000);
    let mut ids = Vec::new();
    for ((station, source), power) in stations.into_iter().zip(feeds).zip(powers) {
        let choices =
            player_local_powered_ore_options(&reg, &state, PlayerPoweredOreOperation::Comminution)
                .unwrap();
        let option = choices
            .iter()
            .find(|c| {
                c.process() == PROCESS_CRUSH_ORE
                    && c.equipment() == station
                    && c.source() == source
                    && c.destination() == output
                    && c.energy_store() == power
            })
            .unwrap();
        ids.push(start_powered_ore_order(&reg, &mut state, option, batch, None, 2).unwrap());
        let before = state.clone();
        assert_eq!(
            start_powered_ore_order(&reg, &mut state, option, batch, None, 2),
            Err(LocalOrderError::AlreadyAssigned)
        );
        assert_eq!(state, before);
    }
    let [first, second] = [ids[0], ids[1]];
    assert!(first < second);
    assert_unattended_crusher_contention(&reg, &state, [first, second], output, conserved);
    assert_eq!(
        state
            .production()
            .powered_ore_orders()
            .map(|o| o.id())
            .collect::<Vec<_>>(),
        ids
    );
    let before = state.clone();
    assert_eq!(
        resume_powered_ore_order(&reg, &mut state, None),
        Err(LocalOrderError::AmbiguousOrder)
    );
    assert_eq!(
        cancel_powered_ore_order(&mut state, None),
        Err(LocalOrderError::AmbiguousOrder)
    );
    assert_eq!(state, before);
    let save = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    for mutation in 0..3 {
        let mut forged = save.clone();
        let orders = forged["state"]["systems"]["production"]["local_orders"]["powered_ore"]
            .as_array_mut()
            .unwrap();
        match mutation {
            0 => orders[1]["progress"]["id"] = serde_json::json!(first.value()),
            1 => orders.swap(0, 1),
            _ => orders[0]["progress"]["id"] = serde_json::json!(0),
        }
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&reg)
                .is_err()
        );
    }
    let mut replay = serde_json::from_value::<LoadedSaveEnvelope>(save)
        .unwrap()
        .into_state(&reg)
        .unwrap();
    for _ in 0..10_000 {
        if state.production().jobs().next().is_none() {
            break;
        }
        let _ = advance_control_tick(&reg, &mut state).unwrap();
        let _ = advance_control_tick(&reg, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    let a = state.production().powered_ore_order(Some(first)).unwrap();
    let b = state.production().powered_ore_order(Some(second)).unwrap();
    assert!(a.is_finished());
    assert_eq!((b.completed(), b.active_job()), (1, None));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(output)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(150_000)
    );
    let before = state.clone();
    assert!(validate_resume_powered_ore_order(&reg, &state, Some(second)).is_err());
    assert_eq!(state, before);
    let stack = project_material_stacks(&reg, &state, output)
        .unwrap()
        .remove(0);
    validate_transfer_local_stack(&reg, &state, &stack, overflow, batch)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let resumed = resume_powered_ore_order(&reg, &mut state, Some(second)).unwrap();
    assert!(resumed > second);
    assert_eq!(
        state
            .production()
            .powered_ore_order(Some(second))
            .unwrap()
            .id(),
        second
    );
    cancel_powered_ore_order(&mut state, Some(first)).unwrap();
    assert_eq!(state.production().powered_ore_orders().count(), 1);
    assert!(state.production().get_job(resumed).is_some());
    for _ in 0..10_000 {
        if state.production().jobs().next().is_none() {
            break;
        }
        let _ = advance_control_tick(&reg, &mut state).unwrap();
    }
    assert!(
        state
            .production()
            .powered_ore_order(Some(second))
            .unwrap()
            .is_finished()
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(output)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(150_000)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(overflow)
            .unwrap()
            .stored_mass(),
        batch
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
}

#[test]
fn receipt_bound_ore_handoffs_preserve_split_custody_and_continue_three_stages() {
    use crate::content::{
        EQUIPMENT_STONE_ROTARY_QUERN, EQUIPMENT_STONE_SEPARATOR,
        EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN, FORM_CRUSHED, FORM_LUMP, FORM_NATIVE_METAL,
        MATERIAL_COPPER, MATERIAL_STONE, PROCESS_GRIND_CRUSHED_ORE, PROCESS_SCREEN_CRUSHED_ORE,
        PROCESS_SEPARATE_NATIVE_COPPER,
    };
    use crate::inventory::deposit_lot_spec_for_test;
    use crate::logistics::validate_transfer_local_stack;
    use crate::material::{CompositionComponent, MaterialComposition, MaterialLotSpec};
    use crate::matter::calculate_matter_accounting;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::production::{
        ProductionHandoffError, ProductionHandoffRequest, ProductionHandoffStatus, ProductionJobId,
        assign_production_handoff, cancel_production_handoff, production_handoff_candidates,
        resume_production_handoff, validate_resume_production_handoff,
    };
    use crate::simulation::advance_control_tick;

    let reg = build_registries();
    let mut state = AppState::new();
    let at = VoxelCoord::new(0, 0, 0);
    let temperature = Temperature::from_millikelvin(293_150);
    let [crusher, separator, grinder, screen] = [
        EQUIPMENT_STONE_CRUSHER,
        EQUIPMENT_STONE_SEPARATOR,
        EQUIPMENT_STONE_ROTARY_QUERN,
        EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN,
    ]
    .map(|definition| {
        let profile = reg
            .equipment()
            .get_equipment(definition)
            .unwrap()
            .assembly_profile()
            .unwrap();
        let assembly = add_solid_stockpile_for_test(&mut state, profile.input_mass()).unwrap();
        for part in profile.inputs() {
            deposit_lot_for_test(
                &reg,
                &mut state,
                assembly,
                part.commodity(),
                part.mass(),
                temperature,
            )
            .unwrap();
        }
        let id = validate_assemble_equipment(&reg, &state, definition, assembly)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        place_equipment_for_fixture(&mut state, id, at);
        id
    });
    let power = add_energy_store_with_initial_for_fixture(
        &reg,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(500_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, power, at);
    let mass = Mass::from_milligrams(100_000);
    let [
        source,
        crushed,
        product,
        waste,
        overflow,
        ground,
        fine,
        coarse,
    ] = [mass; 8].map(|capacity| {
        let pile = add_solid_stockpile_for_test(&mut state, capacity).unwrap();
        validate_place_ground_stockpile(&state, pile, at)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        pile
    });
    let ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    let composition = MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_COPPER, 100_000),
        CompositionComponent::new(MATERIAL_STONE, 900_000),
    ])
    .unwrap();
    deposit_lot_spec_for_test(
        &reg,
        &mut state,
        source,
        MaterialLotSpec::with_composition(ore, mass, temperature, composition.clone()).unwrap(),
    )
    .unwrap();
    deposit_lot_for_test(
        &reg,
        &mut state,
        waste,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        mass,
        temperature,
    )
    .unwrap();
    validate_admit_player(&reg, &state, at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let stack = project_material_stacks(&reg, &state, source)
        .unwrap()
        .remove(0);
    let parent = validate_exact_powered_ore_batch(
        &reg,
        &state,
        &stack,
        mass,
        ExactPoweredOreRoute {
            process: PROCESS_CRUSH_ORE,
            equipment: crusher,
            store: power,
            destination: crushed,
            secondary: None,
        },
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let start = state.clone();

    // Each boundary is exercised through a trusted reload, not a synthetic receipt.
    let finish = |state: &mut AppState, job: ProductionJobId| {
        let saved = serde_json::to_vec(&SaveEnvelope::new(&reg, state)).unwrap();
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&reg)
            .unwrap();
        for _ in 0..40_000 {
            if state.production().get_job(job).is_none() {
                break;
            }
            let _ = advance_control_tick(&reg, state).unwrap();
            let _ = advance_control_tick(&reg, &mut replay).unwrap();
        }
        assert!(state.production().get_job(job).is_none());
        assert_eq!(*state, replay);
    };
    let separate = ProductionHandoffRequest {
        parent,
        stream: ProcessOutputStreamId::PRIMARY,
        process: PROCESS_SEPARATE_NATIVE_COPPER,
        equipment: separator,
        energy: power,
        destination: product,
        secondary: Some(waste),
    };
    assert!(
        production_handoff_candidates(&reg, &state)
            .iter()
            .any(|entry| entry.request() == separate)
    );
    assert_eq!(state, start);
    let wrong = ProductionHandoffRequest {
        process: PROCESS_GRIND_CRUSHED_ORE,
        equipment: grinder,
        ..separate
    };
    assert_eq!(
        assign_production_handoff(&reg, &mut state, wrong),
        Err(ProductionHandoffError::UnsupportedRecipe)
    );
    assign_production_handoff(&reg, &mut state, separate).unwrap();
    let saved = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    let mut forged = saved.clone();
    forged["state"]["systems"]["production"]["local_orders"]["handoffs"][0]["request"]["secondary"] =
        serde_json::json!(999_999);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&reg)
            .is_err()
    );
    finish(&mut state, parent);
    assert_eq!(
        state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        ProductionHandoffStatus::AwaitingResume
    );
    let blocked = state.clone();
    assert!(validate_resume_production_handoff(&reg, &state, parent).is_err());
    assert!(resume_production_handoff(&reg, &mut state, parent).is_err());
    assert_eq!(state, blocked);
    let stone = project_material_stacks(&reg, &state, waste)
        .unwrap()
        .remove(0);
    validate_transfer_local_stack(&reg, &state, &stone, overflow, mass)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let child = resume_production_handoff(&reg, &mut state, parent).unwrap();
    let running = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    let mut forged = running.clone();
    forged["state"]["systems"]["production"]["local_orders"]["handoffs"][0]["request"]["secondary"] =
        serde_json::json!(product.value());
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&reg)
            .is_err()
    );
    finish(&mut state, child);
    let native = CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL);
    let recovered = state
        .inventory()
        .get_stockpile(product)
        .unwrap()
        .get_mass(native);
    assert_eq!(recovered, Mass::from_milligrams(9_000));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(waste)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(91_000)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(crushed)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );

    // A separate replay branches from the same physically admitted crusher.
    // Its child can itself become the parent of a new exact-output handoff.
    state = start;
    let grind = ProductionHandoffRequest {
        process: PROCESS_GRIND_CRUSHED_ORE,
        equipment: grinder,
        destination: ground,
        secondary: None,
        ..separate
    };
    assign_production_handoff(&reg, &mut state, grind).unwrap();
    finish(&mut state, parent);
    let ProductionHandoffStatus::Running(grinding) = state
        .production()
        .production_handoff(parent)
        .unwrap()
        .status()
    else {
        panic!("grind did not start");
    };
    let screening = ProductionHandoffRequest {
        parent: grinding,
        process: PROCESS_SCREEN_CRUSHED_ORE,
        equipment: screen,
        destination: fine,
        secondary: Some(coarse),
        ..grind
    };
    assert!(
        production_handoff_candidates(&reg, &state)
            .iter()
            .any(|entry| entry.request() == screening)
    );
    assign_production_handoff(&reg, &mut state, screening).unwrap();
    finish(&mut state, grinding);
    let ProductionHandoffStatus::Running(sizing) = state
        .production()
        .production_handoff(grinding)
        .unwrap()
        .status()
    else {
        panic!("screen did not start");
    };
    assert_eq!(
        state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        ProductionHandoffStatus::Complete(grinding)
    );
    let last = ProductionHandoffRequest {
        parent: sizing,
        ..separate
    };
    // Keep the already admitted screen and release the completed first link.
    cancel_production_handoff(&mut state, parent).unwrap();
    assert!(state.production().get_job(sizing).is_some());
    // Free residue capacity before the selected undersize lands.
    let stone = project_material_stacks(&reg, &state, waste)
        .unwrap()
        .remove(0);
    validate_transfer_local_stack(&reg, &state, &stone, overflow, mass)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assign_production_handoff(&reg, &mut state, last).unwrap();
    crate::logistics::relocate_player_for_test(&mut state, VoxelCoord::new(1, 0, 0));
    finish(&mut state, sizing);
    let ProductionHandoffStatus::Running(last_job) = state
        .production()
        .production_handoff(sizing)
        .unwrap()
        .status()
    else {
        panic!("separation of undersize did not start");
    };
    finish(&mut state, last_job);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(product)
            .unwrap()
            .get_mass(native),
        Mass::from_milligrams(4_500)
    );
    let coarse_stack = project_material_stacks(&reg, &state, coarse)
        .unwrap()
        .remove(0);
    assert_eq!(
        coarse_stack.commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(coarse_stack.composition(), &composition);
    assert_eq!(coarse_stack.mass(), Mass::from_milligrams(50_000));
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
}

#[test]
fn screening_catalog_floors_exact_partition_and_retains_distinct_size_cohorts() {
    use crate::content::{
        EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN, FORM_CRUSHED, MATERIAL_COPPER,
        PROCESS_SCREEN_CRUSHED_ORE,
    };
    use crate::core::quantity::Length;
    use crate::inventory::deposit_lot_spec_for_test;
    use crate::material::{
        MaterialComposition, MaterialLotSpec, ParticleSizeClass, ParticleSizeDistribution,
        ParticleSizeRange,
    };
    use crate::matter::calculate_matter_accounting;
    use crate::simulation::advance_control_tick;

    let registries = build_registries();
    let mut state = AppState::new();
    let at = VoxelCoord::new(0, 0, 0);
    let temperature = Temperature::from_millikelvin(293_150);
    let definition = EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN;
    let profile = registries
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let assembly = add_solid_stockpile_for_test(&mut state, profile.input_mass()).unwrap();
    for part in profile.inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            assembly,
            part.commodity(),
            part.mass(),
            temperature,
        )
        .unwrap();
    }
    let machine = validate_assemble_equipment(&registries, &state, definition, assembly)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    place_equipment_for_fixture(&mut state, machine, at);
    let power = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(500_000_000_000),
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, power, at);
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_001)).unwrap();
    let destination =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(60_001)).unwrap();
    let coarse = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(30_000)).unwrap();
    let too_small =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(29_999)).unwrap();
    let class = |min, max| {
        ParticleSizeClass::new(
            ParticleSizeRange::new(Length::from_micrometers(min), Length::from_micrometers(max))
                .unwrap(),
            1,
        )
        .unwrap()
    };
    let distribution =
        ParticleSizeDistribution::new(vec![class(500, 2000), class(2001, 4000)]).unwrap();
    let feed = CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED);
    let lot = MaterialLotSpec::with_composition_and_particle_size(
        feed,
        Mass::from_milligrams(100_001),
        temperature,
        MaterialComposition::pure(MATERIAL_COPPER),
        distribution,
    )
    .unwrap();
    deposit_lot_spec_for_test(&registries, &mut state, source, lot).unwrap();
    for bin in [source, destination, coarse, too_small] {
        validate_place_ground_stockpile(&state, bin, at)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&registries, &state, at)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let options =
        player_local_powered_ore_options(&registries, &state, PlayerPoweredOreOperation::Screening)
            .unwrap();
    let option = options
        .iter()
        .find(|option| {
            option.source() == source
                && option.destination() == destination
                && option.equipment() == machine
                && option.process() == PROCESS_SCREEN_CRUSHED_ORE
        })
        .unwrap();
    assert_eq!(option.maximum_mass(), Mass::from_milligrams(60_000));
    assert_eq!(
        option.required_energy_for_maximum(),
        Energy::from_nanojoules(6_000_000_000)
    );
    assert!(matches!(
        validate_start_player_powered_ore_option(
            &registries,
            &state,
            option,
            Mass::from_milligrams(59_999)
        ),
        Err(PlayerPoweredOreOptionError::Screening(_))
    ));
    assert_eq!(state, before);
    assert!(
        validate_start_player_powered_ore_option(
            &registries,
            &state,
            option,
            option.maximum_mass()
        )
        .is_ok()
    );
    for invalid in [too_small, assembly] {
        assert!(matches!(
            validate_start_player_powered_ore_option_routed(
                &registries,
                &state,
                option,
                option.maximum_mass(),
                Some(invalid)
            ),
            Err(PlayerPoweredOreOptionError::Start(_))
        ));
        assert_eq!(state, before);
    }
    // Exercise a durable, split-output order from the exact same observed row.
    {
        use crate::logistics::validate_transfer_local_stack;
        use crate::production::{
            LocalOrderError, cancel_powered_ore_order, powered_ore_order_feed_limit,
            resume_powered_ore_order, start_powered_ore_order, validate_resume_powered_ore_order,
        };
        let mut queued = state.clone();
        let batch = Mass::from_milligrams(20_000);
        assert_eq!(
            powered_ore_order_feed_limit(&queued, option, batch, Some(coarse)),
            5
        );
        assert_eq!(
            start_powered_ore_order(&registries, &mut queued, option, batch, Some(coarse), 6),
            Err(LocalOrderError::InsufficientSelectedFeed)
        );
        assert_eq!(queued, state);
        let first =
            start_powered_ore_order(&registries, &mut queued, option, batch, Some(coarse), 5)
                .unwrap();
        assert_eq!(
            queued
                .production()
                .powered_ore_order(None)
                .unwrap()
                .active_job(),
            Some(first)
        );
        let snapshot =
            serde_json::to_value(crate::persistence::SaveEnvelope::new(&registries, &queued))
                .unwrap();
        let mut replay =
            serde_json::from_value::<crate::persistence::LoadedSaveEnvelope>(snapshot.clone())
                .unwrap()
                .into_state(&registries)
                .unwrap();
        for (key, value) in [
            ("batch_mass", serde_json::json!(0)),
            ("equipment", serde_json::json!(999999)),
            ("secondary", serde_json::json!(999999)),
        ] {
            let mut invalid = snapshot.clone();
            invalid["state"]["systems"]["production"]["local_orders"]["powered_ore"][0][key] =
                value;
            assert!(
                serde_json::from_value::<crate::persistence::LoadedSaveEnvelope>(invalid)
                    .unwrap()
                    .into_state(&registries)
                    .is_err()
            );
        }
        for _ in 0..10_000 {
            if queued
                .production()
                .powered_ore_order(None)
                .unwrap()
                .active_job()
                .is_none()
            {
                break;
            }
            let _ = advance_control_tick(&registries, &mut queued).unwrap();
            let _ = advance_control_tick(&registries, &mut replay).unwrap();
        }
        assert_eq!(queued, replay);
        let order = queued.production().powered_ore_order(None).unwrap();
        assert_eq!(order.completed(), 3);
        assert_eq!(order.active_job(), None);
        let blocked = queued.clone();
        assert_eq!(
            validate_resume_powered_ore_order(&registries, &queued, None).unwrap_err(),
            resume_powered_ore_order(&registries, &mut queued, None).unwrap_err()
        );
        assert_eq!(queued, blocked);
        let coarse_stack = project_material_stacks(&registries, &queued, coarse)
            .unwrap()
            .remove(0);
        validate_transfer_local_stack(&registries, &queued, &coarse_stack, too_small, batch)
            .unwrap()
            .commit(&mut queued)
            .unwrap();
        assert_eq!(
            validate_resume_powered_ore_order(&registries, &queued, None),
            Ok(())
        );
        let resumed = resume_powered_ore_order(&registries, &mut queued, None).unwrap();
        let mut cancelled = queued.clone();
        assert!(cancel_powered_ore_order(&mut cancelled, None).is_ok());
        assert_eq!(
            queued.production().get_job(resumed),
            cancelled.production().get_job(resumed)
        );
        for _ in 0..10_000 {
            if queued
                .production()
                .powered_ore_order(None)
                .unwrap()
                .is_finished()
            {
                break;
            }
            let _ = advance_control_tick(&registries, &mut queued).unwrap();
        }
        assert!(
            queued
                .production()
                .powered_ore_order(None)
                .unwrap()
                .is_finished()
        );
        assert_eq!(
            queued
                .inventory()
                .get_stockpile(destination)
                .unwrap()
                .stored_mass(),
            Mass::from_milligrams(50_000)
        );
        assert_eq!(
            queued
                .inventory()
                .get_stockpile(coarse)
                .unwrap()
                .stored_mass(),
            Mass::from_milligrams(30_000)
        );
        assert_eq!(
            queued
                .inventory()
                .get_stockpile(too_small)
                .unwrap()
                .stored_mass(),
            batch
        );
        assert_eq!(
            calculate_matter_accounting(&queued).unwrap().total(),
            conserved
        );
        assert_eq!(validate_loaded_state(&registries, &queued), Ok(()));
    }
    let job = validate_start_player_powered_ore_option_routed(
        &registries,
        &state,
        option,
        option.maximum_mass(),
        Some(coarse),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for bin in [destination, coarse] {
        assert_eq!(
            state
                .inventory()
                .get_stockpile(bin)
                .unwrap()
                .reserved_inbound(),
            Mass::from_milligrams(30_000)
        );
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let checkpoint = crate::persistence::SaveEnvelope::new(&registries, &state);
    let bytes = serde_json::to_vec(&checkpoint).unwrap();
    let mut restored = serde_json::from_slice::<crate::persistence::LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for _ in 0..10_000 {
        if state.production().get_job(job).is_none() {
            break;
        }
        let _ = advance_control_tick(&registries, &mut state).unwrap();
        let _ = advance_control_tick(&registries, &mut restored).unwrap();
    }
    assert!(state.production().get_job(job).is_none());
    assert_eq!(state, restored);
    for (bin, range) in [
        (destination, class(500, 2000).range()),
        (coarse, class(2001, 4000).range()),
    ] {
        let stacks = project_material_stacks(&registries, &state, bin).unwrap();
        assert_eq!(stacks.len(), 1);
        assert_eq!(stacks[0].mass(), Mass::from_milligrams(30_000));
        assert_eq!(
            stacks[0].particle_size_distribution().unwrap().envelope(),
            range
        );
        assert_eq!(
            state
                .inventory()
                .get_stockpile(bin)
                .unwrap()
                .reserved_inbound(),
            Mass::ZERO
        );
    }
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
