//! Support-driven suspension, attention release, and deterministic resume contracts.

use super::*;

#[test]
fn voluntary_manual_pause_retains_batch_and_requires_explicit_local_resume() {
    use crate::labor::cancel_player_work;
    use crate::production::{PlayerProductionResumeError, resume_player_production};

    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let total = calculate_matter_accounting(&state).unwrap().total();
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let active = PlayerWork::ManualProduction { job };
    let initial_due = state.production().get_job(job).unwrap().completes_at();
    for _ in 0..9 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    let clock = state.control_tick();
    let before_pause = state.production().get_job(job).unwrap().clone();
    let remaining = initial_due.checked_duration_since(state.tick()).unwrap();
    let reserves = state.survival().clone();
    let inventory = state.inventory().clone();
    assert_eq!(cancel_player_work(&registries, &mut state), Ok(active));
    assert_eq!(state.control_tick(), clock);
    assert_eq!(state.survival(), &reserves);
    assert_eq!(state.inventory(), &inventory);
    assert!(state.player_work().active().is_none());
    let pause = state
        .production()
        .get_job(job)
        .unwrap()
        .suspension()
        .unwrap();
    assert_eq!(pause.reason(), ProductionSuspensionReason::PlayerPaused);
    assert_eq!(pause.remaining_active_time(), remaining);
    assert_eq!(
        state.production().get_job(job).unwrap().output_streams(),
        before_pause.output_streams()
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let receipt = advance_tick(&registries, &mut state).unwrap();
    assert!(receipt.production_availability_changes().is_empty());
    let blocked = state.clone();
    assert_eq!(
        resume_player_production(&registries, &mut state, job),
        Err(PlayerProductionResumeError::PhysicalSupportUnavailable)
    );
    assert_eq!(state, blocked);
    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, VoxelCoord::new(1, 0, 0));
    let remote = state.clone();
    assert_eq!(
        resume_player_production(&registries, &mut state, job),
        Err(PlayerProductionResumeError::NotLocalPausedJob)
    );
    assert_eq!(state, remote);
    while state.tick() <= initial_due {
        let receipt = advance_tick(&registries, &mut state).unwrap();
        assert!(receipt.production_availability_changes().is_empty());
        assert!(receipt.production_completions().is_empty());
    }
    assert_eq!(
        state.production().get_job(job).unwrap().suspension(),
        Some(pause)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .unwrap()
            .reserved_inbound(),
        Mass::from_milligrams(1_000_000)
    );
    relocate_player_for_test(&mut state, VoxelCoord::new(0, 0, 0));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let due = state.tick().checked_add_span(remaining).unwrap();
    assert_eq!(
        resume_player_production(&registries, &mut state, job),
        Ok(due)
    );
    assert_eq!(
        resume_player_production(&registries, &mut replay, job),
        Ok(due)
    );
    assert_eq!(state, replay);
    assert_eq!(state.player_work().active(), Some(active));
    while state.tick() < due {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert!(state.production().get_job(job).is_none());
    assert!(state.player_work().active().is_none());
    let output = state.inventory().get_stockpile(destination).unwrap();
    assert_eq!(output.reserved_inbound(), Mass::ZERO);
    assert_eq!(
        output.get_mass(CommodityKey::new(MATERIAL_STONE, FORM_TOOL)),
        Mass::from_milligrams(800_000)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn voluntary_manual_pause_reserves_resume_revision_as_well_as_completion() {
    use crate::labor::{PlayerWorkCancellationError, cancel_player_work};
    use crate::production::resume_player_production;

    let (registries, mut state, source, lot, destination) = make_fixture();
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let save = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let with_revision = |revision: u64| {
        let mut save = save.clone();
        save["state"]["systems"]["production"]["revision"] = serde_json::json!(revision);
        serde_json::from_value::<LoadedSaveEnvelope>(save)
            .unwrap()
            .into_state(&registries)
            .unwrap()
    };
    let mut short = with_revision(u64::MAX - 2);
    let before = short.clone();
    assert_eq!(
        cancel_player_work(&registries, &mut short),
        Err(PlayerWorkCancellationError::SettlementRevisionExhausted)
    );
    assert_eq!(short, before);
    let mut exact = with_revision(u64::MAX - 3);
    assert_eq!(
        cancel_player_work(&registries, &mut exact),
        Ok(PlayerWork::ManualProduction { job })
    );
    assert_eq!(validate_loaded_state(&registries, &exact), Ok(()));
    let mut tampered = serde_json::to_value(SaveEnvelope::new(&registries, &exact)).unwrap();
    tampered["state"]["systems"]["production"]["revision"] = serde_json::json!(u64::MAX - 1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(tampered)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let due = resume_player_production(&registries, &mut exact, job).unwrap();
    assert_eq!(validate_loaded_state(&registries, &exact), Ok(()));
    while exact.tick() < due {
        let _ = advance_tick(&registries, &mut exact).unwrap();
    }
    assert!(exact.production().get_job(job).is_none());
    assert_eq!(validate_loaded_state(&registries, &exact), Ok(()));
}

#[test]
fn suspended_craft_preserves_its_equipment_support_mode() {
    use crate::equipment::{
        EquipmentSupportError, validate_mount_equipment, validate_unmount_equipment,
    };
    use crate::production::ProductionOccupancyRelease;

    let (registries, mut state, source, _, destination) = make_fixture();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let temperature = Temperature::from_millikelvin(293_150);
    for (commodity, mass) in [
        (CommodityKey::new(MATERIAL_STONE, FORM_TOOL), 800_000),
        (CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE), 200_000),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            Mass::from_milligrams(mass),
            temperature,
        )
        .unwrap();
    }
    let equipment = validate_assemble_equipment(
        &registries,
        &state,
        EQUIPMENT_STONE_WOODWORKING_ADZE,
        carried,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let log = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(1_000_000),
        temperature,
    )
    .unwrap();
    let output_support = active_stockpile_support(&registries, &mut state);
    let equipment_support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, output_support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    for mounted_at_start in [false, true] {
        let mut state = state.clone();
        if mounted_at_start {
            let _ = validate_mount_equipment(&registries, &state, equipment, equipment_support)
                .unwrap()
                .commit(&mut state)
                .unwrap();
        }
        let job = validate_start_manual_craft(
            &registries,
            &state,
            ManualCraftStartRequest::new(
                ManualCraftRequest::single(
                    PROCESS_SHAPE_WOOD_BOARDS,
                    source,
                    MaterialLotSelection::new(log, Mass::from_milligrams(1_000_000)),
                )
                .with_equipment(equipment),
                destination,
            ),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let record = state.production().get_job(job).unwrap();
        assert_eq!(record.has_required_active_support(), mounted_at_start);
        let expected_condition = record.equipment_condition_after().unwrap();
        let reserved = state
            .inventory()
            .get_stockpile(destination)
            .unwrap()
            .reserved_inbound();
        assert_eq!(reserved, Mass::from_milligrams(1_000_000));
        let _ = validate_set_structural_load(
            &registries,
            &state,
            output_support,
            StructuralLoadKind::Snow,
            Force::from_millinewtons(50_000_000),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let paused = advance_tick(&registries, &mut state).unwrap();
        assert!(matches!(
            paused.production_availability_changes(),
            [ProductionAvailabilityChange::Suspended {
                job: id,
                reason: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
                ..
            }] if *id == job && *stockpile == destination
        ));
        assert_eq!(state.player_work().active(), None);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        if mounted_at_start {
            // A forged freestanding job may not retain a mounted provider even during a pause.
            let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
            encoded["state"]["systems"]["production"]["jobs"][job.value().to_string()]["equipment"]
                ["requires_active_support"] = serde_json::json!(false);
            let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded).unwrap();
            assert_eq!(
                decoded.into_state(&registries),
                Err(LoadError::InvalidState(
                    StateValidationError::JobEquipmentSupportStateMismatch {
                        job,
                        equipment,
                        requires_active_support: false,
                        supported_by: Some(equipment_support)
                    }
                ))
            );
            let _ = validate_unmount_equipment(&registries, &state, equipment)
                .unwrap()
                .commit(&mut state)
                .unwrap();
            assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
            let _ = advance_tick(&registries, &mut state).unwrap();
            assert_eq!(
                state
                    .production()
                    .get_job(job)
                    .unwrap()
                    .suspension()
                    .unwrap()
                    .reason(),
                ProductionSuspensionReason::EquipmentSupportUnavailable { equipment }
            );
            let _ = validate_mount_equipment(&registries, &state, equipment, equipment_support)
                .unwrap()
                .commit(&mut state)
                .unwrap();
        } else {
            let before = state.clone();
            assert_eq!(
                validate_mount_equipment(&registries, &state, equipment, equipment_support).err(),
                Some(EquipmentSupportError::EquipmentBusy {
                    equipment,
                    job,
                    release: ProductionOccupancyRelease::AwaitingResume,
                })
            );
            assert_eq!(state, before);
        }
        assert_eq!(
            state
                .inventory()
                .get_stockpile(destination)
                .unwrap()
                .reserved_inbound(),
            reserved
        );
        let _ = validate_unmount_stockpile(&registries, &state, destination)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let _ = advance_tick(&registries, &mut state).unwrap();
        let record = state.production().get_job(job).unwrap();
        assert!(!record.is_suspended());
        let completes_at = record.completes_at();
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        while state.tick() < completes_at {
            assert_eq!(
                advance_tick(&registries, &mut state).unwrap(),
                advance_tick(&registries, &mut replay).unwrap(),
            );
        }
        assert_eq!(state, replay);
        assert!(state.production().get_job(job).is_none());
        let output = state.inventory().get_stockpile(destination).unwrap();
        assert_eq!(output.stored_mass(), reserved);
        assert_eq!(output.reserved_inbound(), Mass::ZERO);
        assert_eq!(
            state
                .equipment()
                .get_equipment(equipment)
                .unwrap()
                .condition(),
            expected_condition
        );
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        if !mounted_at_start {
            let _ = validate_mount_equipment(&registries, &state, equipment, equipment_support)
                .unwrap()
                .commit(&mut state)
                .unwrap();
            assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        }
    }
}

#[test]
fn early_manual_craft_suspension_preserves_boundary_pickup() {
    use crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use crate::simulation::{TickError, advance_control_tick};
    use crate::surface::{
        SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources,
    };

    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert!(
        state
            .production()
            .get_job(job)
            .unwrap()
            .completes_at()
            .value()
            > 1
    );
    let player = state.logistics().player().unwrap();
    let carried = player.carried_stockpile();
    let commodity = CommodityKey::new(MATERIAL_STONE, FORM_CHIP);
    let mass = Mass::from_milligrams(60_000);
    let creation = validate_create_surface_resources(
        &registries,
        &state,
        [SurfaceResourceSpec::new(
            SurfaceResourceKind::Drop,
            player.position(),
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
            MaterialComposition::pure(MATERIAL_STONE),
        )
        .unwrap()],
    )
    .unwrap();
    let drop = creation.first_resource_id();
    creation.commit(&mut state).unwrap();
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    assert_eq!(
        advance_tick(&registries, &mut state),
        Err(TickError::ControlSteppingRequired {
            current: before.control_tick(),
        })
    );
    assert_eq!(state, before);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let frame = advance_control_tick(&registries, &mut state).unwrap();
        assert_eq!(
            frame,
            advance_control_tick(&registries, &mut replay).unwrap()
        );
        assert!(frame.surface_drop_pickup().is_none());
    }
    let frame = advance_control_tick(&registries, &mut state).unwrap();
    assert_eq!(
        frame,
        advance_control_tick(&registries, &mut replay).unwrap()
    );
    assert_eq!(frame.surface_drop_pickup().unwrap().resource(), drop);
    assert_eq!(state.player_work().active(), None);
    assert!(state.production().get_job(job).unwrap().is_suspended());
    assert_eq!(
        state.surface().get(drop).unwrap().remaining_mass(),
        Mass::ZERO
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(commodity),
        mass
    );
    assert_eq!(state, replay);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn suspended_manual_craft_resumes_at_a_real_control_boundary_and_replays() {
    use crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::simulation::advance_control_tick;

    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let paused = advance_tick(&registries, &mut state).unwrap();
    assert!(matches!(
        paused.production_availability_changes(),
        [ProductionAvailabilityChange::Suspended {
            job: suspended,
            reason: ProductionSuspensionReason::OutputSupportUnavailable { .. },
            ..
        }] if *suspended == job
    ));
    assert_eq!(state.player_work().active(), None);
    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let mut expected = state.clone();
    let fast = advance_tick(&registries, &mut expected).unwrap();
    assert!(matches!(
        fast.production_availability_changes(),
        [ProductionAvailabilityChange::Resumed { job: resumed, .. }] if *resumed == job
    ));
    for _ in 1..CONTROL_TICKS_PER_SIMULATION_TICK {
        let frame = advance_control_tick(&registries, &mut state).unwrap();
        assert!(frame.simulation().is_none());
    }
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let final_frame = advance_control_tick(&registries, &mut state).unwrap();
    let resumed_frame = advance_control_tick(&registries, &mut replay).unwrap();
    assert_eq!(final_frame, resumed_frame);
    assert_eq!(state, replay);
    assert_eq!(state, expected);
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn manual_craft_output_support_failure_pauses_work_and_exertion_until_recovered() {
    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap_or_else(|error| panic!("manual craft destination mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("manual craft destination mount commit failed: {error}"));
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap_or_else(|error| panic!("supported manual craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("supported manual craft start commit failed: {error}"));

    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("supported manual craft active tick failed: {error}"));
    let before_pause = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("manual craft survival state disappeared before suspension"));
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("manual craft support failure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("manual craft support failure commit failed: {error}"));
    assert_eq!(
        state
            .structures()
            .get_element(support)
            .map(|record| record.lifecycle()),
        Some(StructuralLifecycle::Failed)
    );

    let paused = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("manual craft suspension tick failed: {error}"));
    assert!(matches!(
        paused.production_availability_changes(),
        [ProductionAvailabilityChange::Suspended {
            job: suspended_job,
            reason: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
            ..
        }] if *suspended_job == job && *stockpile == destination
    ));
    assert_eq!(state.player_work().active(), None);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let after_pause = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("manual craft survival state disappeared after suspension"));
    let physiology = registries.survival().physiology();
    assert_eq!(
        before_pause
            .metabolic_energy()
            .checked_sub(after_pause.metabolic_energy()),
        Some(physiology.basal_energy_cost_per_tick())
    );
    assert_eq!(
        before_pause
            .hydration()
            .checked_sub(after_pause.hydration()),
        Some(physiology.hydration_loss_per_tick())
    );

    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap_or_else(|error| {
            panic!("suspended manual craft destination unmount failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("suspended manual craft destination unmount commit failed: {error}")
        });
    let before_resume = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("manual craft survival state disappeared before resume"));
    let resumed = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("manual craft resume tick failed: {error}"));
    assert!(matches!(
        resumed.production_availability_changes(),
        [ProductionAvailabilityChange::Resumed {
            job: resumed_job,
            reason: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
            ..
        }] if *resumed_job == job && *stockpile == destination
    ));
    let after_resume = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("manual craft survival state disappeared after resume"));
    let exertion = registries
        .crafting()
        .get_manual(PROCESS_KNAP_STONE_TOOL)
        .unwrap_or_else(|| panic!("manual craft definition disappeared"))
        .exertion();
    assert_eq!(
        before_resume
            .metabolic_energy()
            .checked_sub(after_resume.metabolic_energy()),
        physiology
            .basal_energy_cost_per_tick()
            .checked_add(exertion.energy_cost_per_tick())
    );
    assert_eq!(
        before_resume
            .hydration()
            .checked_sub(after_resume.hydration()),
        physiology
            .hydration_loss_per_tick()
            .checked_add(exertion.hydration_loss_per_tick())
    );
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn suspended_manual_craft_does_not_resume_after_player_leaves_retained_site() {
    let (registries, mut state, source, lot, destination) = make_fixture();
    let remote = VoxelCoord::new(1, 0, 0);
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap_or_else(|error| panic!("remote-resume destination mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote-resume destination mount commit failed: {error}"));
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap_or_else(|error| panic!("remote-resume manual craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote-resume manual craft commit failed: {error}"));

    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("remote-resume support failure failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote-resume support failure commit failed: {error}"));
    let paused = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote-resume suspension tick failed: {error}"));
    assert!(matches!(
        paused.production_availability_changes(),
        [ProductionAvailabilityChange::Suspended {
            job: suspended_job,
            reason: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
            ..
        }] if *suspended_job == job && *stockpile == destination
    ));
    assert_eq!(state.player_work().active(), None);

    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap_or_else(|error| panic!("remote-resume destination recovery failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote-resume destination recovery commit failed: {error}")
        });
    relocate_player_for_test(&mut state, remote);
    let moved = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote-resume movement tick failed: {error}"));
    assert!(matches!(
        moved.production_availability_changes(),
        [ProductionAvailabilityChange::SuspensionReasonChanged {
            job: changed_job,
            previous: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
            reason: ProductionSuspensionReason::PlayerLaborUnavailable,
        }] if *changed_job == job && *stockpile == destination
    ));
    assert_eq!(
        state.logistics().player().map(|player| player.position()),
        Some(remote)
    );
    assert_eq!(state.player_work().active(), None);

    let blocked = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote-resume locality tick failed: {error}"));
    assert!(blocked.production_availability_changes().is_empty());
    assert_eq!(
        state
            .production()
            .get_job(job)
            .and_then(|record| record.suspension())
            .map(|suspension| suspension.reason()),
        Some(ProductionSuspensionReason::PlayerLaborUnavailable)
    );
    assert_eq!(state.player_work().active(), None);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn suspended_manual_craft_releases_attention_and_waits_while_other_player_work_runs() {
    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap_or_else(|error| {
            panic!("manual craft parallel-work destination mount failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("manual craft parallel-work destination mount commit failed: {error}")
        });
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap_or_else(|error| panic!("manual craft parallel-work start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("manual craft parallel-work start commit failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("manual craft parallel-work active tick failed: {error}"));
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("manual craft parallel-work support failure failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| {
        panic!("manual craft parallel-work support failure commit failed: {error}")
    });
    let _ = advance_tick(&registries, &mut state).unwrap_or_else(|error| {
        panic!("manual craft parallel-work suspension tick failed: {error}")
    });
    assert_eq!(state.player_work().active(), None);

    let region = VoxelBounds::new(VoxelCoord::new(0, 0, 0), VoxelCoord::new(1, 1, 1))
        .unwrap_or_else(|error| {
            panic!("manual craft parallel-work prospecting bounds failed: {error}")
        });
    let prospecting = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("manual craft parallel-work prospecting start failed: {error}"));
    let prospecting_work = prospecting.work();
    prospecting.commit(&mut state).unwrap_or_else(|error| {
        panic!("manual craft parallel-work prospecting commit failed: {error}")
    });
    assert!(matches!(
        state.player_work().active(),
        Some(PlayerWork::Prospecting { .. })
    ));

    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap_or_else(|error| {
            panic!("manual craft parallel-work recovery validation failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("manual craft parallel-work recovery commit failed: {error}")
        });
    let blocked = advance_tick(&registries, &mut state).unwrap_or_else(|error| {
        panic!("manual craft parallel-work blocked-resume tick failed: {error}")
    });
    assert!(matches!(
        blocked.production_availability_changes(),
        [ProductionAvailabilityChange::SuspensionReasonChanged {
            job: changed_job,
            previous: ProductionSuspensionReason::OutputSupportUnavailable { stockpile },
            reason: ProductionSuspensionReason::PlayerLaborUnavailable,
        }] if *changed_job == job && *stockpile == destination
    ));
    assert!(matches!(
        state.player_work().active(),
        Some(PlayerWork::Prospecting { .. })
    ));

    while state.tick() < prospecting_work.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap_or_else(|error| {
            panic!("manual craft parallel-work prospecting tick failed: {error}")
        });
    }
    assert_eq!(state.player_work().active(), None);

    let resumed = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("manual craft parallel-work resume tick failed: {error}"));
    assert!(matches!(
        resumed.production_availability_changes(),
        [ProductionAvailabilityChange::Resumed {
            job: resumed_job,
            reason: ProductionSuspensionReason::PlayerLaborUnavailable,
            ..
        }] if *resumed_job == job
    ));
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn simultaneously_recoverable_manual_crafts_resume_one_at_a_time_in_job_order() {
    let (registries, mut state, source, first_lot, first_destination) = make_fixture();
    let second_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        stone_lump(),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("second manual craft input failed: {error}"));
    let second_destination =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(2_000_000))
            .unwrap_or_else(|error| panic!("second manual craft destination failed: {error}"));
    validate_place_ground_stockpile(&state, second_destination, VoxelCoord::new(0, 0, 0))
        .unwrap_or_else(|error| panic!("second manual craft destination placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("second manual craft destination placement commit failed: {error}")
        });
    let first_support = active_stockpile_support_at(&registries, &mut state, 0);
    let second_support = active_stockpile_support_at(&registries, &mut state, 0);
    for (destination, support) in [
        (first_destination, first_support),
        (second_destination, second_support),
    ] {
        let _ = validate_mount_stockpile(&registries, &state, destination, support)
            .unwrap_or_else(|error| panic!("manual craft destination mount failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| {
                panic!("manual craft destination mount commit failed: {error}")
            });
    }

    let first = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(first_lot, Mass::from_milligrams(1_000_000)),
            first_destination,
        ),
    )
    .unwrap_or_else(|error| panic!("first serial-resume craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("first serial-resume craft commit failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("first serial-resume active tick failed: {error}"));
    let _ = validate_set_structural_load(
        &registries,
        &state,
        first_support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("first serial-resume support failure failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("first serial-resume support failure commit failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("first serial-resume suspension tick failed: {error}"));
    assert_eq!(state.player_work().active(), None);

    let second = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(second_lot, Mass::from_milligrams(1_000_000)),
            second_destination,
        ),
    )
    .unwrap_or_else(|error| panic!("second serial-resume craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("second serial-resume craft commit failed: {error}"));
    let _ = validate_set_structural_load(
        &registries,
        &state,
        second_support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("second serial-resume support failure failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("second serial-resume support failure commit failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("second serial-resume suspension tick failed: {error}"));
    assert_eq!(state.player_work().active(), None);

    for destination in [first_destination, second_destination] {
        let _ = validate_unmount_stockpile(&registries, &state, destination)
            .unwrap_or_else(|error| panic!("serial-resume destination recovery failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| {
                panic!("serial-resume destination recovery commit failed: {error}")
            });
    }

    let first_resume_at = state.tick();
    let first_remaining = state
        .production()
        .get_job(first)
        .and_then(|job| job.suspension())
        .map(|suspension| suspension.remaining_active_time())
        .unwrap_or_else(|| panic!("first serial-resume job was not suspended before recovery"));
    let first_due = first_resume_at
        .checked_add_span(first_remaining)
        .unwrap_or_else(|| panic!("first serial-resume completion tick overflowed"));
    let recovered = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("serial-resume arbitration tick failed: {error}"));
    assert_eq!(
        recovered.production_availability_changes(),
        &[
            ProductionAvailabilityChange::Resumed {
                job: first,
                reason: ProductionSuspensionReason::OutputSupportUnavailable {
                    stockpile: first_destination,
                },
                resumed_at: first_resume_at,
                scheduled_completion: first_due,
            },
            ProductionAvailabilityChange::SuspensionReasonChanged {
                job: second,
                previous: ProductionSuspensionReason::OutputSupportUnavailable {
                    stockpile: second_destination,
                },
                reason: ProductionSuspensionReason::PlayerLaborUnavailable,
            },
        ]
    );
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job: first })
    );
    assert_eq!(
        state
            .production()
            .get_job(second)
            .and_then(|job| job.suspension())
            .map(|suspension| suspension.reason()),
        Some(ProductionSuspensionReason::PlayerLaborUnavailable)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    while state.production().get_job(first).is_some() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("first serial-resume completion failed: {error}"));
    }
    assert_eq!(state.player_work().active(), None);
    let second_resume = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("second serial-resume arbitration failed: {error}"));
    assert!(matches!(
        second_resume.production_availability_changes(),
        [ProductionAvailabilityChange::Resumed {
            job,
            reason: ProductionSuspensionReason::PlayerLaborUnavailable,
            ..
        }] if *job == second
    ));
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job: second })
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn one_tick_manual_craft_resume_completes_without_leaking_player_work() {
    let (registries, mut state, source, lot, destination) = make_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_stockpile(&registries, &state, destination, support)
        .unwrap_or_else(|error| panic!("one-tick resume destination mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("one-tick resume destination mount commit failed: {error}"));
    let job = validate_start_manual_craft(
        &registries,
        &state,
        ManualCraftStartRequest::single(
            PROCESS_KNAP_STONE_TOOL,
            source,
            MaterialLotSelection::new(lot, Mass::from_milligrams(1_000_000)),
            destination,
        ),
    )
    .unwrap_or_else(|error| panic!("one-tick resume craft start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("one-tick resume craft start commit failed: {error}"));
    for _ in 0..39 {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("one-tick resume active craft tick failed: {error}"));
    }
    let _ = validate_set_structural_load(
        &registries,
        &state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("one-tick resume support failure validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("one-tick resume support failure commit failed: {error}"));
    let paused = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("one-tick resume suspension tick failed: {error}"));
    assert!(matches!(
        paused.production_availability_changes(),
        [ProductionAvailabilityChange::Suspended {
            job: suspended_job,
            remaining_active_time,
            ..
        }] if *suspended_job == job && *remaining_active_time == TickSpan::new(1)
    ));
    assert_eq!(state.player_work().active(), None);

    let _ = validate_unmount_stockpile(&registries, &state, destination)
        .unwrap_or_else(|error| panic!("one-tick resume recovery validation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("one-tick resume recovery commit failed: {error}"));
    let before_resume = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("one-tick resume survival state disappeared"));
    let completed = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("one-tick resume completion tick failed: {error}"));
    assert!(matches!(
        completed.production_availability_changes(),
        [ProductionAvailabilityChange::Resumed {
            job: resumed_job,
            scheduled_completion,
            ..
        }] if *resumed_job == job && *scheduled_completion == state.tick()
    ));
    assert_eq!(
        completed
            .production_completions()
            .iter()
            .map(|completion| completion.job())
            .collect::<Vec<_>>(),
        vec![job]
    );
    assert!(state.production().get_job(job).is_none());
    assert_eq!(state.player_work().active(), None);
    let after_resume = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("one-tick resume post-completion survival state disappeared"));
    let physiology = registries.survival().physiology();
    let exertion = registries
        .crafting()
        .get_manual(PROCESS_KNAP_STONE_TOOL)
        .unwrap_or_else(|| panic!("one-tick resume craft definition disappeared"))
        .exertion();
    assert_eq!(
        before_resume
            .metabolic_energy()
            .checked_sub(after_resume.metabolic_energy()),
        physiology
            .basal_energy_cost_per_tick()
            .checked_add(exertion.energy_cost_per_tick())
    );
    assert_eq!(
        before_resume
            .hydration()
            .checked_sub(after_resume.hydration()),
        physiology
            .hydration_loss_per_tick()
            .checked_add(exertion.hydration_loss_per_tick())
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
