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
        validate_resume_reaction_order(&w.reg, &w.state),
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
        validate_resume_reaction_order(&w.reg, &w.state),
        Err(LocalOrderError::Running)
    );
    assert_eq!(
        start_reaction_order(&w.reg, &mut w.state, request, 3),
        Err(LocalOrderError::AlreadyAssigned)
    );
    assert_eq!(
        resume_reaction_order(&w.reg, &mut w.state),
        Err(LocalOrderError::Running)
    );
    assert_eq!(w.state, after);
    first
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
        .remove("local_order");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(missing).is_err());
    for (field, value) in [
        ("total", 0),
        ("completed", 4),
        ("active", 999_999),
        ("equipment", 0),
    ] {
        let mut forged = saved.clone();
        let order = &mut forged["state"]["systems"]["production"]["local_order"]["order"];
        if field == "equipment" {
            order[field] = serde_json::json!(value);
        } else {
            order["progress"][field] = serde_json::json!(value);
        }
        assert_eq!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&w.reg),
            Err(LoadError::InvalidState(StateValidationError::Production(
                ProductionValidationError::InvalidReactionOrder
            )))
        );
    }
    let mut forged = saved.clone();
    forged["state"]["systems"]["production"]["local_order"]["order"]["feed"] =
        serde_json::Value::Null;
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&w.reg)
            .is_err()
    );

    finish_banked_job_with_replay(&mut w, first);
    let order = w.state.production().reaction_order().unwrap();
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
    let order = w.state.production().reaction_order().unwrap();
    assert_eq!(order.completed(), 2);
    assert_eq!(order.active_job(), None);
    assert!(!order.is_finished());
    let blocked = w.state.clone();
    let preview = validate_resume_reaction_order(&w.reg, &w.state).unwrap_err();
    let error = resume_reaction_order(&w.reg, &mut w.state).unwrap_err();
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
        w.state.production().reaction_order().unwrap().active_job(),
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
        resume_reaction_order(&w.reg, &mut changed),
        Err(LocalOrderError::Stack(_))
    ));
    assert_eq!(changed, after_transfer);
    assert_eq!(
        validate_loaded_state(&w.reg, &changed),
        Ok(()),
        "stale intent is valid but cannot admit work"
    );

    let ready = w.state.clone();
    assert_eq!(validate_resume_reaction_order(&w.reg, &w.state), Ok(()));
    assert_eq!(w.state, ready);
    let third = resume_reaction_order(&w.reg, &mut w.state).unwrap();
    finish_banked_job_with_replay(&mut w, third);
    assert!(w.state.production().reaction_order().unwrap().is_finished());
    assert_eq!(
        validate_resume_reaction_order(&w.reg, &w.state),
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
fn reaction_order_cancel_preserves_admitted_charge_but_starts_no_successor() {
    let mut w = order_workshop();
    let charge = ChemicalReactionKind::HematiteReduction.charge();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let first = assign(&mut w);
    let before = w.state.production().get_job(first).unwrap().clone();
    assert!(cancel_reaction_order(&mut w.state));
    assert_eq!(w.state.production().get_job(first), Some(&before));
    assert!(!cancel_reaction_order(&mut w.state));
    finish_banked_job_with_replay(&mut w, first);
    assert!(w.state.production().jobs().next().is_none());
    assert!(w.state.production().reaction_order().is_none());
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
