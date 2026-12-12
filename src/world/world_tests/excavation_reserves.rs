//! Trusted-load reserve obligations for control-rate excavation.

use super::*;
use crate::core::quantity::Volume;

#[test]
fn voluntary_excavation_stop_settles_fractional_wear_and_exertion_exactly() {
    use crate::labor::cancel_player_work;
    use crate::maintenance::calculate_condition_after_active_control_ticks;
    use crate::survival::control_exertion_between;

    let (registries, mut state, pick, target) = generated_excavation_fixture();
    for _ in 0..37 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let batch = Mass::from_milligrams(200_000);
    let plan = validate_start_player_block_excavation(
        &registries,
        &state,
        BlockExcavationRequest::new(positive_x_view(), MINING_METHOD_HAND_PICK, pick, batch),
    )
    .unwrap();
    let work = plan.work();
    let _ = plan.commit(&mut state).unwrap();
    let active = state.player_work().active().unwrap();
    let method = registries
        .mining()
        .get_method(MINING_METHOD_HAND_PICK)
        .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let source_mass = state
        .world()
        .represented_mass_at(registries.world(), target);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let initial_condition = state.equipment().get_equipment(pick).unwrap().condition();
    for ticks in [0, 20, 93] {
        let mut branch = state.clone();
        for _ in 0..ticks {
            let _ = advance_control_tick(&registries, &mut branch).unwrap();
        }
        assert_eq!(branch.player_work().active(), Some(active));
        let clock = branch.control_tick();
        let elapsed = clock.checked_steps_since(work.started_at()).unwrap();
        let settled = work
            .elapsed_control_ticks_at_boundary(branch.tick())
            .unwrap();
        let tail = control_exertion_between(method.exertion(), settled, elapsed).unwrap();
        let player = *branch.survival().player().unwrap();
        let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &branch)).unwrap();
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        assert_eq!(cancel_player_work(&registries, &mut branch), Ok(active));
        assert_eq!(cancel_player_work(&registries, &mut replay), Ok(active));
        assert_eq!(branch, replay);
        assert_eq!(branch.control_tick(), clock);
        assert_eq!(branch.player_work().active(), None);
        let after = branch.survival().player().unwrap();
        assert_eq!(
            after.metabolic_energy(),
            player
                .metabolic_energy()
                .checked_sub(tail.energy_cost_per_tick())
                .unwrap()
        );
        assert_eq!(
            after.hydration(),
            player
                .hydration()
                .checked_sub(tail.hydration_loss_per_tick())
                .unwrap()
        );
        assert_eq!(
            branch.equipment().get_equipment(pick).unwrap().condition(),
            calculate_condition_after_active_control_ticks(
                method.condition_wear_ppm_per_active_tick(),
                initial_condition,
                elapsed
            )
        );
        assert_eq!(
            branch
                .world()
                .represented_mass_at(registries.world(), target),
            source_mass
        );
        let pile = branch.inventory().get_stockpile(carried).unwrap();
        assert_eq!(
            (pile.stored_mass(), pile.reserved_inbound()),
            (Mass::ZERO, Mass::ZERO)
        );
        assert_eq!(
            calculate_matter_accounting(&branch).unwrap().total(),
            matter
        );
        assert_eq!(validate_loaded_state(&registries, &branch), Ok(()));
        while branch.control_tick() <= work.completes_at() {
            let receipt = advance_control_tick(&registries, &mut branch).unwrap();
            assert!(receipt.block_excavation().is_none());
        }
        assert_eq!(
            branch
                .world()
                .represented_mass_at(registries.world(), target),
            source_mass
        );
    }
}

#[test]
fn off_boundary_excavation_load_requires_all_unsettled_exertion() {
    let (registries, mut state, pick, _) = generated_excavation_fixture();
    for _ in 0..37 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let started_at = state.control_tick();
    let start = validate_start_player_block_excavation(
        &registries,
        &state,
        BlockExcavationRequest::new(
            positive_x_view(),
            MINING_METHOD_HAND_PICK,
            pick,
            Mass::from_milligrams(200_000),
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let duration = TickSpan::new(
        start
            .completes_at()
            .checked_steps_since(started_at)
            .unwrap()
            / CONTROL_TICKS_PER_SIMULATION_TICK,
    );
    let method = registries
        .mining()
        .get_method(MINING_METHOD_HAND_PICK)
        .unwrap();
    let budget = project_survival_resource_budget(
        registries.survival().physiology(),
        method.exertion(),
        duration,
    )
    .unwrap();
    // Twenty control steps have passed, but no slow tick has paid for them.
    for _ in 0..20 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(state.tick(), started_at.simulation_tick());
    let mut save = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let energy = budget.metabolic_energy();
    let hydration = budget.hydration();
    save["state"]["systems"]["survival"]["player"]["metabolic_energy"] =
        serde_json::to_value(energy).unwrap();
    save["state"]["systems"]["survival"]["player"]["hydration"] =
        serde_json::to_value(hydration).unwrap();
    let load = |value| {
        serde_json::from_value::<LoadedSaveEnvelope>(value)
            .unwrap()
            .into_state(&registries)
    };
    assert!(load(save.clone()).is_ok());

    let short_energy = energy.checked_sub(Energy::from_nanojoules(1)).unwrap();
    let mut underfunded = save.clone();
    underfunded["state"]["systems"]["survival"]["player"]["metabolic_energy"] =
        serde_json::to_value(short_energy).unwrap();
    assert_eq!(
        load(underfunded),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::InsufficientMetabolicEnergy {
                available: short_energy,
                required: energy,
            }
        )))
    );
    let short_hydration = hydration.checked_sub(Volume::from_microliters(1)).unwrap();
    save["state"]["systems"]["survival"]["player"]["hydration"] =
        serde_json::to_value(short_hydration).unwrap();
    assert_eq!(
        load(save),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::InsufficientHydration {
                available: short_hydration,
                required: hydration,
            }
        )))
    );
}
