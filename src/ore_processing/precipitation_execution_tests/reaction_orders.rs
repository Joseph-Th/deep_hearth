//! Durable reaction orders across actual completed charges and finite blockers.
use super::*;
use crate::content::{
    ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER, PROCESS_COOL_CAPTURED_EXHAUST,
    STORAGE_COOLED_EXHAUST_BANK,
};
use crate::energy::validate_upgrade_energy_store;
use crate::production::{
    LocalOrderError, ProductionValidationError, cancel_reaction_order, reaction_order_feed_limit,
    resume_reaction_order, start_reaction_order, validate_resume_reaction_order,
};

fn order_workshop() -> Workshop {
    let mut w = workshop_with_charges(ChemicalReactionKind::HematiteReduction, 3);
    let profile = w
        .reg
        .energy()
        .get_store(ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER)
        .unwrap()
        .upgrade_profile()
        .unwrap()
        .additions();
    for input in profile.inputs() {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_upgrade_energy_store(
        &w.reg,
        &w.state,
        w.store,
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER,
        w.parts,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    let energy = chemical_reaction_energy(&w.reg, PROCESS_REDUCE_HEMATITE).unwrap();
    charge_electricity(
        &mut w,
        energy
            .checked_add(energy)
            .unwrap()
            .checked_add(energy)
            .unwrap(),
    );
    w
}

fn assign(w: &mut Workshop) -> crate::production::ProductionJobId {
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let stacks = project_material_stacks(&w.reg, &w.state, w.feed).unwrap();
    let request = PlayerReactionRequest {
        process: PROCESS_REDUCE_HEMATITE,
        ore: stacks
            .iter()
            .find(|stack| stack.commodity() == charge.ore)
            .unwrap(),
        reductant: stacks
            .iter()
            .find(|stack| stack.commodity() == charge.reductant)
            .unwrap(),
        equipment: w.furnace,
        energy_store: w.store,
        primary_destination: w.parts,
        residue_destination: w.exhaust,
    };
    let before = w.state.clone();
    assert_eq!(reaction_order_feed_limit(&w.reg, &w.state, request), 3);
    assert_eq!(
        validate_resume_reaction_order(&w.reg, &w.state, None),
        Err(LocalOrderError::NoOrder)
    );
    let carried = w.state.logistics().player().unwrap().carried_stockpile();
    assert_eq!(
        reaction_order_feed_limit(
            &w.reg,
            &w.state,
            PlayerReactionRequest {
                primary_destination: carried,
                ..request
            }
        ),
        0
    );
    for count in [0, 33] {
        assert_eq!(
            start_reaction_order(&w.reg, &mut w.state, request, count),
            Err(LocalOrderError::InvalidCount)
        );
    }
    assert_eq!(
        start_reaction_order(&w.reg, &mut w.state, request, 4),
        Err(LocalOrderError::InsufficientSelectedFeed)
    );
    assert_eq!(w.state, before);
    let first = start_reaction_order(&w.reg, &mut w.state, request, 3).unwrap();
    let after = w.state.clone();
    assert_eq!(reaction_order_feed_limit(&w.reg, &w.state, request), 0);
    assert_eq!(
        validate_resume_reaction_order(&w.reg, &w.state, None),
        Err(LocalOrderError::Running)
    );
    assert_eq!(
        start_reaction_order(&w.reg, &mut w.state, request, 3),
        Err(LocalOrderError::AlreadyAssigned)
    );
    assert_eq!(
        resume_reaction_order(&w.reg, &mut w.state, None),
        Err(LocalOrderError::Running)
    );
    assert_eq!(w.state, after);
    first
}

#[test]
fn recurring_reaction_handoff_turns_over_exhaust_before_each_charge() {
    use crate::production::{
        ProcessOutputStreamId, ProductionHandoffRequest, ProductionHandoffStatus as Status,
        assign_recurring_handoff, recurring_handoff_candidate,
    };
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let profile = w
        .reg
        .storage()
        .get(STORAGE_COOLED_EXHAUST_BANK)
        .unwrap()
        .assembly_profile();
    for input in profile.inputs() {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let bank =
        validate_place_player_storage_from(&w.reg, &w.state, STORAGE_COOLED_EXHAUST_BANK, w.parts)
            .unwrap()
            .commit(&mut w.state)
            .unwrap();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let first = assign(&mut w);
    let request = ProductionHandoffRequest {
        parent: first,
        stream: ProcessOutputStreamId::RESIDUE,
        process: PROCESS_COOL_CAPTURED_EXHAUST,
        equipment: w.furnace,
        energy: w.cooling_bed,
        destination: bank,
        secondary: None,
    };
    assert_eq!(recurring_handoff_candidate(&w.state, request), Some(first));
    assign_recurring_handoff(&w.reg, &mut w.state, first, request).unwrap();
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
    let mut cancelled = w.state.clone();
    cancel_reaction_order(&mut cancelled, Some(first)).unwrap();
    assert_eq!(
        cancelled
            .production()
            .production_handoff(first)
            .unwrap()
            .recurring_order(),
        None
    );
    assert_eq!(validate_loaded_state(&w.reg, &cancelled), Ok(()));
    crate::logistics::relocate_player_for_test(&mut w.state, VoxelCoord::new(1, 0, 0));
    for completed in 1..=3 {
        let parent = w
            .state
            .production()
            .reaction_order(Some(first))
            .unwrap()
            .active_job()
            .expect("next charge");
        finish_banked_job_with_replay(&mut w, parent);
        let order = w.state.production().reaction_order(Some(first)).unwrap();
        assert_eq!(order.completed(), completed);
        assert!(order.active_job().is_none());
        let link = w.state.production().production_handoff(parent).unwrap();
        assert_eq!(
            link.recurring_order(),
            Some(first),
            "even the final charge retains its pending exhaust handoff"
        );
        let Status::Running(child) = link.status() else {
            panic!("exhaust did not start cooling: {link:?}");
        };
        assert_eq!(
            w.state
                .inventory()
                .get_stockpile(w.exhaust)
                .unwrap()
                .stored_mass(),
            Mass::ZERO
        );
        assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
        assert_eq!(
            validate_resume_reaction_order(&w.reg, &w.state, Some(first)),
            Err(LocalOrderError::DownstreamHandoffPending)
        );
        finish_banked_job_with_replay(&mut w, child);
        assert_eq!(
            w.state
                .inventory()
                .get_stockpile(bank)
                .unwrap()
                .stored_mass()
                .milligrams(),
            u64::from(completed) * charge.residue_mass.milligrams()
        );
        assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
    }
    assert!(
        w.state
            .production()
            .reaction_order(Some(first))
            .unwrap()
            .is_finished()
    );
    assert!(w.state.production().recurring_handoff(first).is_none());
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(charge.primary)
            .milligrams(),
        3 * charge.primary_mass.milligrams()
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
}

#[test]
fn thermal_handoff_follows_exact_receipt_and_rejects_merged_or_blocked_feed() {
    use crate::production::{
        ProcessOutputStreamId, ProductionHandoffError, ProductionHandoffRequest,
        ProductionHandoffStatus, assign_production_handoff, cancel_production_handoff,
        production_handoff_candidates, resume_production_handoff,
        validate_resume_production_handoff,
    };
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let profile = w
        .reg
        .storage()
        .get(STORAGE_COOLED_EXHAUST_BANK)
        .unwrap()
        .assembly_profile();
    for input in profile.inputs() {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let bank =
        validate_place_player_storage_from(&w.reg, &w.state, STORAGE_COOLED_EXHAUST_BANK, w.parts)
            .unwrap()
            .commit(&mut w.state)
            .unwrap();
    let output = add_solid_stockpile_for_test(&mut w.state, charge.primary_mass).unwrap();
    validate_place_ground_stockpile(&w.state, output, VoxelCoord::new(0, 0, 0))
        .unwrap()
        .commit(&mut w.state)
        .unwrap();
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        output,
        CommodityKey::new(crate::content::MATERIAL_STONE, crate::content::FORM_LUMP),
        charge.primary_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let parent = assign(&mut w);
    cancel_reaction_order(&mut w.state, Some(parent)).unwrap();
    let base = w.state.clone();
    let request = ProductionHandoffRequest {
        parent,
        stream: ProcessOutputStreamId::RESIDUE,
        process: PROCESS_COOL_CAPTURED_EXHAUST,
        equipment: w.furnace,
        energy: w.cooling_bed,
        destination: bank,
        secondary: None,
    };
    assert!(
        production_handoff_candidates(&w.reg, &w.state)
            .iter()
            .any(|entry| entry.request() == request)
    );
    assert_eq!(w.state, base);
    assert_eq!(
        assign_production_handoff(
            &w.reg,
            &mut w.state,
            ProductionHandoffRequest {
                stream: ProcessOutputStreamId::PRIMARY,
                ..request
            }
        ),
        Err(ProductionHandoffError::UnsupportedRecipe)
    );
    assert_eq!(w.state, base);
    assign_production_handoff(&w.reg, &mut w.state, request).unwrap();
    let armed = w.state.clone();
    assert_eq!(
        assign_production_handoff(&w.reg, &mut w.state, request),
        Err(ProductionHandoffError::AlreadyAssigned)
    );
    assert_eq!(w.state, armed);
    let saved = serde_json::to_value(SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    for (field, bad) in [
        ("parent", serde_json::json!(999999)),
        ("stream", serde_json::json!(1)),
        ("process", serde_json::json!(17)),
    ] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["production"]["local_orders"]["handoffs"][0]["request"][field] =
            bad;
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&w.reg)
                .is_err()
        );
    }
    // Assignment authorizes a stationary successor, not a remote player action.
    crate::logistics::relocate_player_for_test(&mut w.state, VoxelCoord::new(1, 0, 0));
    finish_banked_job_with_replay(&mut w, parent);
    let ProductionHandoffStatus::Running(child) = w
        .state
        .production()
        .production_handoff(parent)
        .unwrap()
        .status()
    else {
        panic!(
            "expected automatic child: {:?}",
            w.state.production().production_handoff(parent)
        );
    };
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    finish_banked_job_with_replay(&mut w, child);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        ProductionHandoffStatus::Complete(child)
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(bank)
            .unwrap()
            .stored_mass(),
        charge.residue_mass
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );

    // An occupied output bin blocks the follow-up without consuming the
    // landed bloom. Free it at the same boundary, then explicitly resume.
    w.state = base.clone();
    let bloom = ProductionHandoffRequest {
        stream: ProcessOutputStreamId::PRIMARY,
        process: PROCESS_COOL_IRON_BLOOM,
        equipment: w.cooling_mold,
        destination: output,
        ..request
    };
    assign_production_handoff(&w.reg, &mut w.state, bloom).unwrap();
    finish_banked_job_with_replay(&mut w, parent);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        ProductionHandoffStatus::AwaitingResume
    );
    let blocked = w.state.clone();
    assert!(
        validate_resume_production_handoff(&w.reg, &w.state, parent)
            .unwrap_err()
            .to_string()
            .contains("capacity")
    );
    assert!(resume_production_handoff(&w.reg, &mut w.state, parent).is_err());
    assert_eq!(w.state, blocked);
    let serialized = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    w.state = serde_json::from_slice::<LoadedSaveEnvelope>(&serialized)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    let stone = project_material_stacks(&w.reg, &w.state, output)
        .unwrap()
        .remove(0);
    validate_transfer_local_stack(&w.reg, &w.state, &stone, w.parts, stone.mass())
        .unwrap()
        .commit(&mut w.state)
        .unwrap();
    let child = resume_production_handoff(&w.reg, &mut w.state, parent).unwrap();
    let mut cancelled = w.state.clone();
    cancel_production_handoff(&mut cancelled, parent).unwrap();
    assert_eq!(
        cancelled.production().get_job(child),
        w.state.production().get_job(child)
    );
    finish_banked_job_with_replay(&mut w, child);
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );

    // The same commodity and temperature do not identify the receipt's
    // contribution once it coalesces with an unrelated pre-existing lot.
    w.state = base;
    let spec = w
        .state
        .production()
        .get_job(parent)
        .unwrap()
        .output_streams()
        .iter()
        .find(|stream| stream.id() == ProcessOutputStreamId::RESIDUE)
        .unwrap()
        .outputs()[0]
        .clone();
    deposit_lot_spec_for_test(&w.reg, &mut w.state, w.exhaust, spec).unwrap();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    assign_production_handoff(&w.reg, &mut w.state, request).unwrap();
    finish_banked_job_with_replay(&mut w, parent);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        ProductionHandoffStatus::ChangedLanding
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .stored_mass()
            .milligrams(),
        2 * charge.residue_mass.milligrams()
    );
    let before = w.state.clone();
    assert_eq!(
        resume_production_handoff(&w.reg, &mut w.state, parent),
        Err(ProductionHandoffError::ChangedLanding)
    );
    assert_eq!(w.state, before);
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

#[test]
fn reaction_order_continues_by_receipt_and_resumes_after_exhaust_turnover() {
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let energy = chemical_reaction_energy(&w.reg, PROCESS_REDUCE_HEMATITE).unwrap();
    let profile = w
        .reg
        .storage()
        .get(STORAGE_COOLED_EXHAUST_BANK)
        .unwrap()
        .assembly_profile();
    for input in profile.inputs() {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let bank =
        validate_place_player_storage_from(&w.reg, &w.state, STORAGE_COOLED_EXHAUST_BANK, w.parts)
            .unwrap()
            .commit(&mut w.state)
            .unwrap();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let first = assign(&mut w);
    let saved = serde_json::to_value(SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut missing = saved.clone();
    missing["state"]["systems"]["production"]
        .as_object_mut()
        .unwrap()
        .remove("local_orders");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(missing).is_err());
    for (field, value) in [
        ("total", 0),
        ("completed", 4),
        ("active", 999_999),
        ("equipment", 0),
    ] {
        let mut forged = saved.clone();
        let order = &mut forged["state"]["systems"]["production"]["local_orders"]["reaction"][0];
        if field == "equipment" {
            order[field] = serde_json::json!(value);
        } else {
            order["progress"][field] = serde_json::json!(value);
        }
        assert!(matches!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&w.reg),
            Err(LoadError::InvalidState(StateValidationError::Production(
                ProductionValidationError::InvalidReactionOrder
                    | ProductionValidationError::InvalidLocalOrderIdentity
            )))
        ));
    }
    let mut forged = saved.clone();
    forged["state"]["systems"]["production"]["local_orders"]["reaction"][0]["feed"] =
        serde_json::Value::Null;
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&w.reg)
            .is_err()
    );

    finish_banked_job_with_replay(&mut w, first);
    let order = w.state.production().reaction_order(None).unwrap();
    assert_eq!(order.completed(), 1);
    let second = order
        .active_job()
        .expect("funded second charge is admitted automatically");
    assert_ne!(first, second);
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        energy
    );
    finish_banked_job_with_replay(&mut w, second);
    let order = w.state.production().reaction_order(None).unwrap();
    assert_eq!(order.completed(), 2);
    assert_eq!(order.active_job(), None);
    assert!(!order.is_finished());
    let blocked = w.state.clone();
    let preview = validate_resume_reaction_order(&w.reg, &w.state, None).unwrap_err();
    let error = resume_reaction_order(&w.reg, &mut w.state, None).unwrap_err();
    assert_eq!(preview, error);
    assert!(error.to_string().contains("capacity"), "{error}");
    assert_eq!(w.state, blocked);
    let gas = project_material_stacks(&w.reg, &w.state, w.exhaust).unwrap();
    let mass = gas[0].mass();
    let cooling = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_COOL_CAPTURED_EXHAUST,
        &gas[0],
        mass,
        w.furnace,
        w.cooling_bed,
        bank,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    finish_banked_job_with_replay(&mut w, cooling);
    assert_eq!(
        w.state
            .production()
            .reaction_order(None)
            .unwrap()
            .active_job(),
        None,
        "unrelated completion must not retry a blocked order"
    );
    let feed = project_material_stacks(&w.reg, &w.state, w.feed).unwrap();
    let ore = feed
        .iter()
        .find(|stack| stack.commodity() == charge.ore)
        .unwrap();
    let mut changed = w.state.clone();
    validate_transfer_local_stack(&w.reg, &changed, ore, w.parts, Mass::from_milligrams(1))
        .unwrap()
        .commit(&mut changed)
        .unwrap();
    let after_transfer = changed.clone();
    assert!(matches!(
        resume_reaction_order(&w.reg, &mut changed, None),
        Err(LocalOrderError::Stack(_))
    ));
    assert_eq!(changed, after_transfer);
    assert_eq!(
        validate_loaded_state(&w.reg, &changed),
        Ok(()),
        "stale intent is valid but cannot admit work"
    );

    let ready = w.state.clone();
    assert_eq!(
        validate_resume_reaction_order(&w.reg, &w.state, None),
        Ok(())
    );
    assert_eq!(w.state, ready);
    let third = resume_reaction_order(&w.reg, &mut w.state, None).unwrap();
    finish_banked_job_with_replay(&mut w, third);
    assert!(
        w.state
            .production()
            .reaction_order(None)
            .unwrap()
            .is_finished()
    );
    assert_eq!(
        validate_resume_reaction_order(&w.reg, &w.state, None),
        Err(LocalOrderError::Finished)
    );
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(bank)
            .unwrap()
            .stored_mass(),
        mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .stored_mass(),
        charge.residue_mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(charge.primary)
            .milligrams(),
        3 * charge.primary_mass.milligrams()
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

#[test]
fn concurrent_local_orders_settle_matching_receipts_and_resume_in_job_order() {
    use crate::production::{ThermalOrderRequest, cancel_thermal_order, start_thermal_order};
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let source =
        add_solid_stockpile_for_test(&mut w.state, Mass::from_milligrams(1_000_000)).unwrap();
    validate_place_ground_stockpile(&w.state, source, VoxelCoord::new(0, 0, 0))
        .unwrap()
        .commit(&mut w.state)
        .unwrap();
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        source,
        charge.primary,
        Mass::from_milligrams(2 * charge.primary_mass.milligrams()),
        Temperature::from_millikelvin(1_325_000),
    )
    .unwrap();
    let conserved = calculate_matter_accounting(&w.state).unwrap().total();
    let reaction = assign(&mut w);
    let stack = project_material_stacks(&w.reg, &w.state, source)
        .unwrap()
        .remove(0);
    let preview = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_COOL_IRON_BLOOM,
        &stack,
        charge.primary_mass,
        w.cooling_mold,
        w.cooling_bed,
        w.parts,
    )
    .unwrap();
    let thermal_duration = preview.planned_job().active_duration().value();
    let reaction_due = w
        .state
        .production()
        .get_job(reaction)
        .unwrap()
        .completes_at()
        .value();
    let thermal_start = reaction_due
        .checked_sub(thermal_duration)
        .expect("reaction lasts longer than cooling");
    assert!(thermal_start >= w.state.tick().value());
    while w.state.tick().value() < thermal_start {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
    let stack = project_material_stacks(&w.reg, &w.state, source)
        .unwrap()
        .remove(0);
    let request = ThermalOrderRequest {
        process: PROCESS_COOL_IRON_BLOOM,
        stack: &stack,
        mass: charge.primary_mass,
        equipment: w.cooling_mold,
        energy: w.cooling_bed,
        destination: w.parts,
    };
    let thermal = start_thermal_order(&w.reg, &mut w.state, request, 2).unwrap();
    assert_eq!(
        w.state
            .production()
            .get_job(thermal)
            .unwrap()
            .completes_at()
            .value(),
        reaction_due
    );
    assert_eq!(w.state.production().jobs().count(), 2);
    let before = w.state.clone();
    assert_eq!(
        start_thermal_order(&w.reg, &mut w.state, request, 2),
        Err(LocalOrderError::AlreadyAssigned)
    );
    assert_eq!(w.state, before);
    let saved = serde_json::to_value(SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut missing = saved.clone();
    missing["state"]["systems"]["production"]["local_orders"]
        .as_object_mut()
        .unwrap()
        .remove("powered_craft");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(missing).is_err());
    let mut forged = saved.clone();
    forged["state"]["systems"]["production"]["local_orders"]["thermal"][0]["progress"]["active"] =
        serde_json::json!(reaction.value());
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&w.reg)
            .is_err()
    );
    let mut forged = saved.clone();
    forged["state"]["systems"]["production"]["local_orders"]["thermal"][0]["progress"]["active"] =
        serde_json::Value::Null;
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&w.reg)
            .is_err()
    );

    assert_unattended_reaction_and_thermal(&w, reaction, thermal, conserved);

    // Both real completions occur on the same boundary. The older completed
    // job gets the first new ID; neither completion advances the other slot.
    finish_banked_job_with_replay(&mut w, reaction);
    let r = w.state.production().reaction_order(None).unwrap();
    let t = w.state.production().thermal_order(None).unwrap();
    assert_eq!((r.completed(), t.completed()), (1, 1));
    let next_reaction = r.active_job().unwrap();
    let next_thermal = t.active_job().unwrap();
    assert!(next_reaction < next_thermal);
    let mut cancelled = w.state.clone();
    assert!(cancel_thermal_order(&mut cancelled, None).is_ok());
    assert_eq!(cancelled.production().reaction_order(None), Ok(r));
    assert!(cancelled.production().get_job(next_thermal).is_some());
    finish_banked_job_with_replay(&mut w, next_thermal);
    assert!(
        w.state
            .production()
            .thermal_order(None)
            .unwrap()
            .is_finished()
    );
    finish_banked_job_with_replay(&mut w, next_reaction);
    assert_eq!(
        w.state
            .production()
            .reaction_order(None)
            .unwrap()
            .completed(),
        2
    );
    assert_eq!(
        w.state
            .production()
            .reaction_order(None)
            .unwrap()
            .active_job(),
        None
    );
    assert!(
        w.state
            .production()
            .thermal_order(None)
            .unwrap()
            .is_finished()
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

fn assert_unattended_reaction_and_thermal(
    w: &Workshop,
    reaction: crate::production::ProductionJobId,
    thermal: crate::production::ProductionJobId,
    conserved: crate::core::quantity::AggregateMass,
) {
    use crate::logistics::relocate_player_for_test;
    use crate::production::set_order_charge_resume;
    let mut away = w.state.clone();
    let mut disabled = w.state.clone();
    for id in [reaction, thermal] {
        set_order_charge_resume(&mut away, id, true).unwrap();
    }
    for state in [&mut away, &mut disabled] {
        relocate_player_for_test(state, VoxelCoord::new(1, 0, 0));
    }
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &away)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    for _ in 0..10_000 {
        if away.production().get_job(reaction).is_none()
            && away.production().get_job(thermal).is_none()
        {
            break;
        }
        for state in [&mut away, &mut replay, &mut disabled] {
            let _ = advance_tick(&w.reg, state).unwrap();
        }
    }
    assert_eq!(away, replay);
    let r = away.production().reaction_order(Some(reaction)).unwrap();
    let t = away.production().thermal_order(Some(thermal)).unwrap();
    assert_eq!((r.completed(), t.completed()), (1, 1));
    assert!(r.active_job().unwrap() < t.active_job().unwrap());
    assert_eq!(
        disabled
            .production()
            .reaction_order(Some(reaction))
            .unwrap()
            .active_job(),
        None
    );
    assert_eq!(
        disabled
            .production()
            .thermal_order(Some(thermal))
            .unwrap()
            .active_job(),
        None
    );
    // The second reaction fills the finite exhaust receiver; the next charge
    // must not run even though power remains. The thermal order completes.
    for _ in 0..10_000 {
        if away.production().jobs().next().is_none() {
            break;
        }
        let _ = advance_tick(&w.reg, &mut away).unwrap();
        let _ = advance_tick(&w.reg, &mut replay).unwrap();
    }
    assert_eq!(away, replay);
    let r = away.production().reaction_order(Some(reaction)).unwrap();
    let t = away.production().thermal_order(Some(thermal)).unwrap();
    assert_eq!((r.completed(), r.active_job()), (2, None));
    assert!(t.is_finished());
    assert_eq!(
        calculate_matter_accounting(&away).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&w.reg, &away), Ok(()));
}

#[test]
fn reaction_order_cancel_preserves_admitted_charge_but_starts_no_successor() {
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let first = assign(&mut w);
    let before = w.state.production().get_job(first).unwrap().clone();
    cancel_reaction_order(&mut w.state, None).unwrap();
    assert_eq!(w.state.production().get_job(first), Some(&before));
    assert_eq!(
        cancel_reaction_order(&mut w.state, None),
        Err(LocalOrderError::NoOrder)
    );
    finish_banked_job_with_replay(&mut w, first);
    assert!(w.state.production().jobs().next().is_none());
    assert!(w.state.production().reaction_order(None).is_err());
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(charge.primary),
        charge.primary_mass
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}
