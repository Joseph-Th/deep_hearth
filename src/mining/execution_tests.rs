//! Contract tests for mining admission, lifecycle, and settlement.

use super::*;
use crate::content::{
    BLOCK_STATE_STONE, EQUIPMENT_COPPER_REINFORCED_PICK, EQUIPMENT_STONE_DIGGING_SHOVEL,
    EQUIPMENT_STONE_HAND_CRANK, EQUIPMENT_STONE_PICK, EQUIPMENT_STONE_QUARRY_PICK, FORM_CHEST_BODY,
    FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG, FORM_LUMP, FORM_ORE, FORM_REINFORCEMENT, FORM_TOOL,
    MATERIAL_CLAY, MATERIAL_COPPER, MATERIAL_STONE, MATERIAL_WOOD, MINING_METHOD_HAND_DIGGING,
    MINING_METHOD_HAND_PICK, PROCESS_KNAP_STONE_TOOL, PROCESS_SHAPE_WOOD_HANDLE,
    PROSPECTING_DETAILED_FIELD_SURVEY, PROSPECTING_FIELD_INSPECTION,
    STORAGE_TIMBER_PROVISIONS_CHEST, STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    SURFACE_GATHERING_HAND_COLLECT_STONE, build_registries,
};
use crate::core::quantity::{Area, Energy, Force, Length, Mass, Pressure, Temperature, Volume};
use crate::core::state::{
    AppState, StateValidationError, apply_clock_advance, validate_loaded_state,
};
use crate::core::time::{SimulationTick, TickSpan};
use crate::crafting::{
    ManualCraftStartRequest, StartManualCraftError, validate_start_manual_craft,
};
use crate::energy::calculate_explicit_energy_accounting;
use crate::equipment::{
    EquipmentId, degrade_equipment_condition_for_test, validate_assemble_equipment,
    validate_mount_equipment, validate_upgrade_equipment,
};
#[cfg(feature = "test-soak")]
use crate::geology::GeologicalDepositLifecycle;
use crate::geology::{
    ExcavationHardnessEstimate, GeneratedDepositSpec, GeologicalDepositId, GeologicalEvidenceKind,
    MaterialAbundanceEstimate, ProspectingResolution, record_prospecting_for_test,
};
use crate::inventory::{
    MaterialLotSelection, StockpileId, StockpileStructuralLoadError, add_solid_stockpile_for_test,
    deposit_lot_for_test, validate_build_storage_enclosure, validate_mount_stockpile,
    validate_start_storage_enclosure_dismantling, validate_unmount_stockpile,
};
use crate::labor::{
    PlayerWork, PlayerWorkStartError, PlayerWorkValidationError, apply_player_work_tick,
    calculate_player_work_resource_budget, decide_player_work_tick,
};
use crate::logistics::{
    HorizontalControlInput, PlayerControlInput, PlayerEquipmentAccessError,
    PlayerStockpileAccessError, validate_allocate_ground_stockpile,
    validate_allocate_player_ground_stockpile, validate_initialize_player_logistics,
    validate_place_ground_stockpile,
};
use crate::maintenance::{Condition, calculate_condition_after_active_ticks};
use crate::material::{CommodityKey, CompositionComponent, MaterialComposition, MaterialId};
use crate::matter::calculate_matter_accounting;
use crate::mining::{
    MiningJobId, MiningJobRecord, MiningJobValidationError, MiningMethodId, MiningOutputReceipt,
    MiningTargetRequest, MiningValidationError, resolve_mining_target,
};
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::registry::Registries;
use crate::simulation::{advance_control_tick_with_input, advance_tick};
use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::structural::{
    StructuralElementId, StructuralLifecycle, StructuralLoadKind, add_structural_element,
    materialize_structural_element_for_test, validate_activate_structural_element,
    validate_set_structural_load,
};
use crate::surface::{
    SurfaceResourceSpec, insert_surface_resource_for_test, validate_start_player_surface_gathering,
};
use crate::survival::{Vitality, assess_survival, initialize_player_survival, player_record};
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk,
};

fn deposit_spec() -> GeneratedDepositSpec {
    deposit_spec_with_mass(Mass::from_milligrams(1_000_000))
}

fn clay_earth_deposit_spec(mass: Mass, hardness: Pressure) -> GeneratedDepositSpec {
    let bounds = VoxelBounds::new(VoxelCoord::new(0, -2, 0), VoxelCoord::new(4, 0, 4))
        .unwrap_or_else(|error| panic!("clay-earth mining bounds failed: {error}"));
    GeneratedDepositSpec::new(
        bounds,
        CommodityKey::new(MATERIAL_CLAY, FORM_LUMP),
        mass,
        Temperature::from_millikelvin(288_150),
        hardness,
        MaterialComposition::pure(MATERIAL_CLAY),
    )
    .unwrap_or_else(|error| panic!("clay-earth mining deposit failed: {error}"))
}

fn complete_mining_job(
    registries: &Registries,
    state: &mut AppState,
    job: MiningJobId,
    context: &'static str,
) -> MiningOutputReceipt {
    let completes_at = state
        .mining()
        .get_job(job)
        .map(MiningJobRecord::completes_at)
        .unwrap_or_else(|| panic!("{context} mining job disappeared before completion"));
    let mut receipt = None;
    while state.tick() < completes_at {
        let outcome = advance_tick(registries, state)
            .unwrap_or_else(|error| panic!("{context} mining tick failed: {error}"));
        if let Some(output) = outcome.mining_output() {
            assert_eq!(
                output.job(),
                job,
                "{context} landed an unrelated mining job"
            );
            assert!(
                receipt.is_none(),
                "{context} landed mining output more than once"
            );
            receipt = Some(output.clone());
        }
    }
    receipt.unwrap_or_else(|| panic!("{context} produced no automatic mining output landing"))
}

/// Drives a canonical mining job to durable awaiting-settlement custody by making its mounted destination
/// physically unable to accept the output before the completion tick.
///
/// Ordinary gameplay must never need this state. Tests use it to exercise persistence and
/// recovery contracts for the internal settlement boundary that remains authoritative when a
/// physical blocker appears after admission.
fn complete_mining_into_blocked_settlement_state(
    registries: &Registries,
    state: &mut AppState,
    job: MiningJobId,
    destination: StockpileId,
    context: &'static str,
) -> StructuralElementId {
    let position = state
        .logistics()
        .player()
        .map(|player| player.position())
        .unwrap_or_else(|| panic!("{context} mining player disappeared"));
    let support = active_stockpile_support_at(registries, state, position);
    let _ = validate_mount_stockpile(registries, state, destination, support)
        .unwrap_or_else(|error| panic!("{context} destination mount failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("{context} destination mount commit failed: {error}"));

    let completes_at = state
        .mining()
        .get_job(job)
        .map(MiningJobRecord::completes_at)
        .unwrap_or_else(|| panic!("{context} mining job disappeared before blocked completion"));
    while state.tick().value() + 1 < completes_at.value() {
        let outcome = advance_tick(registries, state)
            .unwrap_or_else(|error| panic!("{context} mining setup tick failed: {error}"));
        assert_eq!(outcome.mining_output(), None);
    }

    let _ = validate_set_structural_load(
        registries,
        state,
        support,
        StructuralLoadKind::Snow,
        Force::from_millinewtons(50_000_000),
    )
    .unwrap_or_else(|error| panic!("{context} support overload failed: {error}"))
    .commit(state)
    .unwrap_or_else(|error| panic!("{context} support overload commit failed: {error}"));
    assert_eq!(
        state
            .structures()
            .get_element(support)
            .map(|record| record.lifecycle()),
        Some(StructuralLifecycle::Failed)
    );

    let outcome = advance_tick(registries, state)
        .unwrap_or_else(|error| panic!("{context} blocked completion tick failed: {error}"));
    assert_eq!(outcome.mining_output(), None);
    assert!(
        state
            .mining()
            .get_job(job)
            .is_some_and(MiningJobRecord::is_awaiting_settlement),
        "{context} blocked output must remain in durable mining custody"
    );
    assert_eq!(state.player_work().active(), None);
    support
}

#[test]
fn hand_digging_extracts_soft_clay_without_blurring_pick_and_shovel_roles() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("clay digging survival setup failed: {error}"));
    let shovel = assemble_shovel_for_test(&registries, &mut state);
    let pick = assemble_pick_for_test(&registries, &mut state);
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(500_000))
        .unwrap_or_else(|error| panic!("clay digging destination failed: {error}"));
    let deposit = insert_known_deposit(
        &registries,
        &mut state,
        clay_earth_deposit_spec(
            Mass::from_milligrams(500_000),
            Pressure::from_pascals(50_000_000),
        ),
    )
    .unwrap_or_else(|error| panic!("clay digging deposit failed: {error}"));

    let digging = registries
        .mining()
        .get_method(MINING_METHOD_HAND_DIGGING)
        .unwrap_or_else(|| panic!("hand digging method disappeared"));
    let picking = registries
        .mining()
        .get_method(MINING_METHOD_HAND_PICK)
        .unwrap_or_else(|| panic!("hand pick method disappeared"));
    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_DIGGING,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::MissingCapability {
            capability: digging.mass_flow_capability(),
        })
    );
    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            shovel,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::MissingCapability {
            capability: picking.mass_flow_capability(),
        })
    );

    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("clay digging matter setup failed: {error}"))
        .total();
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_DIGGING,
        deposit,
        destination,
        shovel,
        Mass::from_milligrams(200_000),
    )
    .unwrap_or_else(|error| panic!("clay digging start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("clay digging commit failed: {error}"));
    let receipt = complete_mining_job(&registries, &mut state, job, "clay digging");
    assert_eq!(
        receipt.output().commodity(),
        CommodityKey::new(MATERIAL_CLAY, FORM_LUMP)
    );
    assert_eq!(receipt.output().mass(), Mass::from_milligrams(200_000));
    assert_eq!(
        state
            .geology()
            .get_deposit(deposit)
            .map(|record| record.remaining_mass()),
        Some(Mass::from_milligrams(300_000))
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("clay digging matter audit failed: {error}"))
            .total(),
        matter_before
    );
}

fn deposit_spec_with_mass(mass: Mass) -> GeneratedDepositSpec {
    let bounds = VoxelBounds::new(VoxelCoord::new(0, -8, 0), VoxelCoord::new(4, -4, 4))
        .unwrap_or_else(|error| panic!("mining test bounds failed: {error}"));
    GeneratedDepositSpec::new(
        bounds,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        mass,
        Temperature::from_millikelvin(300_000),
        Pressure::from_pascals(350_000_000),
        MaterialComposition::pure(MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("mining test deposit failed: {error}"))
}

fn assemble_shovel_for_test(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(900_000))
        .unwrap_or_else(|error| panic!("shovel assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(600_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(300_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("shovel assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_DIGGING_SHOVEL, source)
        .unwrap_or_else(|error| panic!("shovel assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("shovel assembly commit failed: {error}"))
}

fn make_next_tick_fatal(registries: &Registries, state: &mut AppState) {
    let physiology = registries.survival().physiology();
    let player = state
        .survival()
        .player()
        .copied()
        .unwrap_or_else(|| panic!("fatal mining fixture player disappeared"));
    let expected_revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        expected_revision,
        expected_revision + 1,
        player_record(
            Energy::ZERO,
            player.hydration(),
            Vitality::from_parts_per_million_unchecked(
                physiology.starvation_vitality_loss_ppm_per_tick(),
            ),
            player.nutrition(),
            player.vitality_recovery_remainder(),
        ),
    );
}

#[test]
fn voluntary_mining_stop_releases_output_and_preserves_deposit() {
    let (registries, mut state, deposit, destination, pick) = ordinary_unstarted_mining_fixture();
    let remaining = state
        .geology()
        .get_deposit(deposit)
        .unwrap()
        .remaining_mass();
    let condition = state.equipment().get_equipment(pick).unwrap().condition();
    let wear = registries
        .mining()
        .get_method(MINING_METHOD_HAND_PICK)
        .unwrap()
        .condition_wear_ppm_per_active_tick();
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let active = state.player_work().active().unwrap();
    assert!(state.mining().get_job(job).unwrap().completes_at().value() > state.tick().value() + 1);
    for elapsed in [0, 1] {
        let mut branch = state.clone();
        for _ in 0..elapsed {
            let _ = advance_tick(&registries, &mut branch).unwrap();
        }
        let clock = branch.control_tick();
        assert_eq!(
            crate::labor::cancel_player_work(&registries, &mut branch),
            Ok(active)
        );
        assert_eq!(branch.control_tick(), clock);
        assert!(branch.player_work().active().is_none());
        assert!(branch.mining().get_job(job).is_none());
        assert_eq!(
            branch
                .geology()
                .get_deposit(deposit)
                .unwrap()
                .remaining_mass(),
            remaining
        );
        assert_eq!(
            branch
                .inventory()
                .get_stockpile(destination)
                .unwrap()
                .reserved_inbound(),
            Mass::ZERO
        );
        assert_eq!(
            branch.equipment().get_equipment(pick).unwrap().condition(),
            calculate_condition_after_active_ticks(wear, condition, TickSpan::new(elapsed))
        );
        assert_eq!(validate_loaded_state(&registries, &branch), Ok(()));
        let _ = validate_known_mining(
            &registries,
            &branch,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .unwrap()
        .commit(&mut branch)
        .unwrap();
        assert_eq!(validate_loaded_state(&registries, &branch), Ok(()));
    }
}

#[test]
fn fatal_tick_cancels_unfinished_mining_without_extraction_but_with_elapsed_tool_wear() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal mining survival setup failed: {error}"));
    let pick = assemble_pick_for_test(&registries, &mut state);
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(200_000))
        .unwrap_or_else(|error| panic!("fatal mining destination failed: {error}"));
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
        .unwrap_or_else(|error| panic!("fatal mining deposit failed: {error}"));
    let remaining_before = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.remaining_mass())
        .unwrap_or_else(|| panic!("fatal mining deposit disappeared before start"));
    let condition_before = state
        .equipment()
        .get_equipment(pick)
        .map(|record| record.condition())
        .unwrap_or_else(|| panic!("fatal mining pick disappeared before start"));
    let expected_condition = calculate_condition_after_active_ticks(
        registries
            .mining()
            .get_method(MINING_METHOD_HAND_PICK)
            .unwrap_or_else(|| panic!("fatal mining method disappeared"))
            .condition_wear_ppm_per_active_tick(),
        condition_before,
        TickSpan::new(1),
    );
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("fatal mining start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("fatal mining start commit failed: {error}"));
    let record = state
        .mining()
        .get_job(job)
        .unwrap_or_else(|| panic!("fatal mining job disappeared after start"));
    assert!(
        record.completes_at().value() > state.tick().value() + 1,
        "fatal mining proof requires unfinished work after the next tick"
    );
    let reserved_output = record.output().mass();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile.reserved_inbound()),
        Some(reserved_output)
    );
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal mining tick failed: {error}"));

    assert_eq!(outcome.mining_output(), None);
    assert!(state.mining().get_job(job).is_none());
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.survival().player().map(|player| player.vitality()),
        Some(Vitality::ZERO)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile.reserved_inbound()),
        Some(Mass::ZERO),
        "canceled mining must return its unused output reservation"
    );
    assert_eq!(
        state
            .geology()
            .get_deposit(deposit)
            .map(|record| record.remaining_mass()),
        Some(remaining_before),
        "unfinished canceled mining must not extract geological matter"
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(pick)
            .map(|record| record.condition()),
        Some(expected_condition),
        "fatal cancellation must retain wear from the elapsed mining tick"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("fatal mining state failed trusted-load audit: {error}"));
}

#[test]
fn fatal_tick_preserves_due_mining_completion_and_automatic_settlement() {
    let (registries, mut state, deposit, destination, pick) = ordinary_unstarted_mining_fixture();
    let remaining_before = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.remaining_mass())
        .unwrap_or_else(|| panic!("fatal-completion mining deposit disappeared before start"));
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("fatal-completion mining start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("fatal-completion mining commit failed: {error}"));
    let record = state
        .mining()
        .get_job(job)
        .unwrap_or_else(|| panic!("fatal-completion mining job disappeared after start"));
    let completes_at = record.completes_at();
    let output_mass = record.output().mass();

    while state.tick().value() + 1 < completes_at.value() {
        let outcome = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("fatal-completion setup tick failed: {error}"));
        assert_eq!(outcome.mining_output(), None);
    }
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal mining completion tick failed: {error}"));

    assert_eq!(outcome.tick(), completes_at);
    assert_eq!(
        outcome.mining_output().map(MiningOutputReceipt::job),
        Some(job)
    );
    assert!(state.mining().get_job(job).is_none());
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.survival().player().map(|player| player.vitality()),
        Some(Vitality::ZERO)
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| (stockpile.stored_mass(), stockpile.reserved_inbound())),
        Some((output_mass, Mass::ZERO)),
        "mining due on the fatal tick must settle its already-completed output exactly once"
    );
    assert_eq!(
        state
            .geology()
            .get_deposit(deposit)
            .map(|record| record.remaining_mass()),
        remaining_before.checked_sub(output_mass),
        "fatality on the completion tick must not cancel authoritative geological extraction"
    );
    validate_loaded_state(&registries, &state).unwrap_or_else(|error| {
        panic!("fatal-completion mining state failed trusted-load audit: {error}")
    });
}

#[test]
fn fatal_mining_cancellation_consumes_reserved_headroom_at_owner_limits() {
    let (registries, mut state, deposit, destination, pick) = ordinary_unstarted_mining_fixture();
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("fatal headroom mining start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("fatal headroom mining commit failed: {error}"));
    assert!(
        state
            .mining()
            .get_job(job)
            .is_some_and(|record| record.completes_at().value() > state.tick().value() + 1),
        "fatal headroom proof requires unfinished mining after the next tick"
    );

    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("fatal headroom mining serialization failed: {error}"));
    encoded["state"]["systems"]["inventory"]["next_lot_id"] = serde_json::json!(u64::MAX - 1);
    encoded["state"]["systems"]["inventory"]["revision"] = serde_json::json!(u64::MAX - 1);
    encoded["state"]["systems"]["mining"]["revision"] = serde_json::json!(u64::MAX - 2);
    encoded["state"]["systems"]["equipment"]["revision"] = serde_json::json!(u64::MAX - 1);
    encoded["state"]["systems"]["structures"]["revision"] = serde_json::json!(u64::MAX - 1);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("fatal headroom mining decode failed: {error}"));
    let mut loaded = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("exact mining cancellation headroom must load: {error}"));
    make_next_tick_fatal(&registries, &mut loaded);

    let _ = advance_tick(&registries, &mut loaded)
        .unwrap_or_else(|error| panic!("fatal headroom cancellation tick failed: {error}"));

    assert!(loaded.mining().get_job(job).is_none());
    assert_eq!(loaded.inventory().revision(), u64::MAX);
    assert_eq!(loaded.inventory().next_lot_id(), u64::MAX - 1);
    assert_eq!(loaded.mining().revision(), u64::MAX - 1);
    assert_eq!(loaded.equipment().revision(), u64::MAX);
    assert_eq!(loaded.structures().revision(), u64::MAX - 1);
    assert_eq!(
        loaded
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile.reserved_inbound()),
        Some(Mass::ZERO)
    );
    assert_eq!(validate_loaded_state(&registries, &loaded), Ok(()));
}

#[test]
fn fatal_tick_allows_mining_due_that_tick_to_finish_work() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal due mining survival setup failed: {error}"));
    let pick = assemble_pick_for_test(&registries, &mut state);
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(200_000))
        .unwrap_or_else(|error| panic!("fatal due mining destination failed: {error}"));
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
        .unwrap_or_else(|error| panic!("fatal due mining deposit failed: {error}"));
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("fatal due mining start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("fatal due mining start commit failed: {error}"));
    let record = state
        .mining()
        .get_job(job)
        .unwrap_or_else(|| panic!("fatal due mining job disappeared after start"));
    let completes_at = record.completes_at();
    let output_mass = record.output().mass();
    let condition_after = record.equipment_condition_after();
    let remaining_before = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.remaining_mass())
        .unwrap_or_else(|| panic!("fatal due mining deposit disappeared before work"));
    while state.tick().value() + 1 < completes_at.value() {
        let outcome = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("fatal due mining setup tick failed: {error}"));
        assert_eq!(outcome.mining_output(), None);
    }
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal due mining completion tick failed: {error}"));

    assert_eq!(
        outcome.mining_output().map(|output| output.job()),
        Some(job)
    );
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.survival().player().map(|player| player.vitality()),
        Some(Vitality::ZERO)
    );
    assert!(state.mining().get_job(job).is_none());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile.reserved_inbound()),
        Some(Mass::ZERO),
        "mining due on the fatal tick must settle its reserved output automatically"
    );
    assert_eq!(
        state
            .geology()
            .get_deposit(deposit)
            .map(|record| record.remaining_mass()),
        remaining_before.checked_sub(output_mass),
        "mining due on the fatal tick must extract its bound output"
    );
    assert_eq!(
        state
            .equipment()
            .get_equipment(pick)
            .map(|record| record.condition()),
        Some(condition_after),
        "mining due on the fatal tick must apply its completion wear"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("fatal due mining state invalid: {error}"));
}

#[test]
fn mining_shortage_is_revealed_only_after_committing_requested_work() {
    let registries = build_registries();
    let setup = |deposit_mass: Mass| {
        let mut state = AppState::new();
        initialize_player_survival(&registries, &mut state)
            .unwrap_or_else(|error| panic!("shortage mining survival setup failed: {error}"));
        let pick = assemble_pick_for_test(&registries, &mut state);
        let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(200_000))
            .unwrap_or_else(|error| panic!("shortage mining destination failed: {error}"));
        let deposit = insert_known_deposit(
            &registries,
            &mut state,
            deposit_spec_with_mass(deposit_mass),
        )
        .unwrap_or_else(|error| panic!("shortage mining deposit failed: {error}"));
        (state, deposit, destination, pick)
    };
    let requested = Mass::from_milligrams(100_000);
    let recoverable = Mass::from_milligrams(50_000);
    let (mut scarce, scarce_deposit, scarce_destination, scarce_pick) = setup(recoverable);
    let (mut ample, ample_deposit, ample_destination, ample_pick) =
        setup(Mass::from_milligrams(1_000_000));

    let scarce_before = scarce.clone();
    let scarce_start = validate_known_mining(
        &registries,
        &scarce,
        MINING_METHOD_HAND_PICK,
        scarce_deposit,
        scarce_destination,
        scarce_pick,
        requested,
    )
    .unwrap_or_else(|error| panic!("scarce target leaked shortage during validation: {error}"));
    let ample_start = validate_known_mining(
        &registries,
        &ample,
        MINING_METHOD_HAND_PICK,
        ample_deposit,
        ample_destination,
        ample_pick,
        requested,
    )
    .unwrap_or_else(|error| panic!("ample target mining validation failed: {error}"));
    assert_eq!(
        scarce, scarce_before,
        "mining validation must stay read-only"
    );
    let scarce_job = scarce_start
        .commit(&mut scarce)
        .unwrap_or_else(|error| panic!("scarce mining commit failed: {error}"));
    let ample_job = ample_start
        .commit(&mut ample)
        .unwrap_or_else(|error| panic!("ample mining commit failed: {error}"));
    let scarce_record = scarce
        .mining()
        .get_job(scarce_job)
        .unwrap_or_else(|| panic!("scarce mining job disappeared"));
    let ample_record = ample
        .mining()
        .get_job(ample_job)
        .unwrap_or_else(|| panic!("ample mining job disappeared"));
    assert_eq!(
        scarce_record.completes_at().value() - scarce_record.started_at().value(),
        ample_record.completes_at().value() - ample_record.started_at().value(),
        "requested effort, not hidden recoverable mass, must determine mining duration"
    );
    assert_eq!(
        scarce_record.equipment_condition_after(),
        ample_record.equipment_condition_after(),
        "requested effort, not hidden recoverable mass, must determine tool wear"
    );
    assert_eq!(
        scarce
            .inventory()
            .get_stockpile(scarce_destination)
            .map(|stockpile| stockpile.reserved_inbound()),
        Some(recoverable),
        "the committed job may reveal its now-irreversible actual output reservation"
    );

    let receipt = complete_mining_job(&registries, &mut scarce, scarce_job, "scarce mining");
    assert_eq!(receipt.output().mass(), recoverable);
    assert_eq!(
        scarce
            .geology()
            .get_deposit(scarce_deposit)
            .map(|deposit| deposit.remaining_mass()),
        Some(Mass::ZERO)
    );
    validate_loaded_state(&registries, &scarce)
        .unwrap_or_else(|error| panic!("scarce mining post-settlement state invalid: {error}"));
}

fn assemble_quarry_pick_for_test(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(2_000_000))
        .unwrap_or_else(|error| panic!("quarry-pick assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(1_600_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(400_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("quarry-pick assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_QUARRY_PICK, source)
        .unwrap_or_else(|error| panic!("quarry-pick assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("quarry-pick assembly commit failed: {error}"))
}

#[test]
fn mining_order_projection_matches_executed_quarry_batches() {
    use crate::mining::{MiningOrderRequest, resolve_mining_order};

    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("order survival setup failed: {error}"));
    let pick = assemble_quarry_pick_for_test(&registries, &mut state);
    let method = registries
        .mining()
        .get_method(MINING_METHOD_HAND_PICK)
        .unwrap_or_else(|| panic!("mining method missing"));
    let equipment = registries
        .equipment()
        .get_equipment(EQUIPMENT_STONE_QUARRY_PICK)
        .unwrap_or_else(|| panic!("quarry definition missing"));
    let crate::capability::CapabilityValue::Mass(batch) = equipment
        .capabilities()
        .get_capability(method.max_batch_mass_capability())
        .unwrap_or_else(|| panic!("batch capability missing"))
    else {
        panic!("batch kind changed")
    };
    let order = Mass::from_milligrams(batch.milligrams() * 40 + batch.milligrams() / 2);
    let destination = add_solid_stockpile_for_test(&mut state, order)
        .unwrap_or_else(|error| panic!("order destination failed: {error}"));
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec_with_mass(order))
        .unwrap_or_else(|error| panic!("order deposit failed: {error}"));
    let target = resolve_mining_target(
        &state,
        MiningTargetRequest::new(deposit_spec().bounds(), MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("order target failed: {error}"));
    let hardness = target
        .excavation_hardness()
        .unwrap_or_else(|| panic!("acquired hardness missing"))
        .upper();
    let projection = resolve_mining_order(
        registries.core().physical_tick_duration(),
        method,
        equipment,
        MiningOrderRequest::new(Condition::PRISTINE, hardness, order, batch, 41),
    )
    .unwrap_or_else(|error| panic!("order projection failed: {error}"));
    let started = state.tick();
    let mut remaining = order;
    let mut batches = 0;
    while !remaining.is_zero() {
        let requested = remaining.min(batch);
        let job = validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            requested,
        )
        .unwrap_or_else(|error| panic!("order admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("order commit failed: {error}"));
        let completes = state
            .mining()
            .get_job(job)
            .unwrap_or_else(|| panic!("order job missing"))
            .completes_at();
        let mut receipt = None;
        while state.tick() < completes {
            let outcome = advance_tick(&registries, &mut state)
                .unwrap_or_else(|error| panic!("order tick failed: {error}"));
            assert_eq!(
                outcome.mining_output().map(|output| output.job()),
                (state.tick() == completes).then_some(job)
            );
            if state.tick() == completes {
                receipt = outcome.mining_output().cloned();
            }
        }
        let receipt = receipt.unwrap_or_else(|| panic!("order mining produced no output receipt"));
        assert_eq!(receipt.output().mass(), requested);
        remaining = remaining
            .checked_sub(requested)
            .unwrap_or_else(|| panic!("order remainder underflow"));
        batches += 1;
    }
    assert_eq!(
        projection.duration(),
        state
            .tick()
            .checked_duration_since(started)
            .unwrap_or_else(|| panic!("order duration underflow"))
    );
    assert_eq!(projection.batches(), batches);
    assert_eq!(
        Some(projection.condition_after()),
        state
            .equipment()
            .get_equipment(pick)
            .map(|record| record.condition())
    );
    assert!(projection.condition_after() < Condition::PRISTINE);
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("executed order invalid: {error}"));
}

#[test]
fn heavy_quarry_pick_reduces_bulk_soft_rock_attention_through_canonical_mining() {
    let registries = build_registries();
    let mass = Mass::from_milligrams(200_000);

    let duration_for = |quarry: bool| {
        let mut state = AppState::new();
        initialize_player_survival(&registries, &mut state)
            .unwrap_or_else(|error| panic!("bulk-mining survival setup failed: {error}"));
        let equipment = if quarry {
            assemble_quarry_pick_for_test(&registries, &mut state)
        } else {
            assemble_pick_for_test(&registries, &mut state)
        };
        let destination = add_solid_stockpile_for_test(&mut state, mass)
            .unwrap_or_else(|error| panic!("bulk-mining destination failed: {error}"));
        let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
            .unwrap_or_else(|error| panic!("bulk-mining deposit failed: {error}"));
        let start_tick = state.tick();
        let token = validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            equipment,
            mass,
        )
        .unwrap_or_else(|error| panic!("bulk-mining validation failed: {error}"));
        let job = token
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("bulk-mining commit failed: {error}"));
        let record = state
            .mining()
            .get_job(job)
            .unwrap_or_else(|| panic!("bulk-mining job disappeared"));
        let ticks = record.completes_at().value() - start_tick.value();
        let method = registries
            .mining()
            .get_method(MINING_METHOD_HAND_PICK)
            .unwrap_or_else(|| panic!("bulk-mining method disappeared"));
        let budget = calculate_player_work_resource_budget(
            registries.survival().physiology(),
            method.exertion(),
            TickSpan::new(ticks),
        )
        .unwrap_or_else(|error| panic!("bulk-mining resource projection failed: {error:?}"));
        (ticks, budget)
    };

    let (stone_ticks, stone_budget) = duration_for(false);
    let (quarry_ticks, quarry_budget) = duration_for(true);
    assert_eq!(stone_ticks, 3);
    assert_eq!(quarry_ticks, 2);
    assert!(quarry_budget.metabolic_energy() < stone_budget.metabolic_energy());
    assert!(quarry_budget.hydration() < stone_budget.hydration());
}

fn insert_known_deposit(
    registries: &Registries,
    state: &mut AppState,
    spec: GeneratedDepositSpec,
) -> Result<GeologicalDepositId, crate::geology::InsertGeneratedDepositError> {
    let region = spec.bounds();
    let excavation_hardness = spec.excavation_hardness();
    let min = region.min();
    let localized = VoxelBounds::new(min, VoxelCoord::new(min.x() + 1, min.y() + 1, min.z() + 1))
        .unwrap_or_else(|error| panic!("mining known-deposit localized bounds failed: {error}"));
    let material = spec.commodity().material();
    let abundance = spec.composition().parts_per_million(material);
    let detailed = registries
        .labor()
        .get_prospecting(PROSPECTING_DETAILED_FIELD_SURVEY)
        .copied()
        .unwrap_or_else(|| panic!("authored detailed prospecting definition disappeared"));
    let uncertainty = detailed.abundance_uncertainty_ppm();
    let estimate = MaterialAbundanceEstimate::new(
        material,
        abundance.saturating_sub(uncertainty),
        abundance.saturating_add(uncertainty).min(1_000_000),
    )
    .unwrap_or_else(|error| panic!("mining known-deposit estimate failed: {error}"));
    let hardness_resolution = detailed
        .excavation_hardness_resolution()
        .unwrap_or_else(|| panic!("authored detailed prospecting hardness resolution disappeared"));
    let resolution_pa = hardness_resolution.pascals();
    let hardness_pa = excavation_hardness.pascals();
    let lower_pa = hardness_pa
        .saturating_sub(1)
        .checked_div(resolution_pa)
        .and_then(|bucket| bucket.checked_mul(resolution_pa))
        .unwrap_or_else(|| panic!("mining known-deposit hardness lower bucket overflowed"));
    let upper_pa = if hardness_pa.is_multiple_of(resolution_pa) {
        hardness_pa
    } else {
        hardness_pa
            .checked_div(resolution_pa)
            .and_then(|bucket| bucket.checked_add(1))
            .and_then(|bucket| bucket.checked_mul(resolution_pa))
            .unwrap_or(u64::MAX)
    };
    let deposit =
        crate::geology::validate_generate_geological_deposit(registries, state, spec)?.apply(state);
    let evidence = ProspectingResolution::new_for_fixture(
        localized,
        GeologicalEvidenceKind::ExcavationSample,
        vec![estimate],
    )
    .with_excavation_hardness_for_fixture(
        ExcavationHardnessEstimate::new(
            Pressure::from_pascals(lower_pa),
            Pressure::from_pascals(upper_pa),
        )
        .unwrap_or_else(|error| panic!("mining known-deposit hardness evidence failed: {error}")),
    );
    let evidence = match detailed
        .resource_mass_resolution()
        .filter(|_| estimate.lower_ppm() > 0)
        .and_then(|resolution| {
            crate::geology::resolve_region_resource_mass(state, localized, material, resolution)
        }) {
        Some(resource_mass) => evidence.with_resource_mass_for_fixture(resource_mass),
        None => evidence,
    };
    record_prospecting_for_test(registries, state, evidence)
        .unwrap_or_else(|error| panic!("mining known-deposit evidence failed: {error}"));
    Ok(deposit)
}

fn insert_surface_known_deposit(
    registries: &Registries,
    state: &mut AppState,
    spec: GeneratedDepositSpec,
) -> Result<GeologicalDepositId, crate::geology::InsertGeneratedDepositError> {
    let region = spec.bounds();
    let min = region.min();
    let localized = VoxelBounds::new(min, VoxelCoord::new(min.x() + 1, min.y() + 1, min.z() + 1))
        .unwrap_or_else(|error| panic!("surface-known mining bounds failed: {error}"));
    let material = spec.commodity().material();
    let abundance = spec.composition().parts_per_million(material);
    let inspection = registries
        .labor()
        .get_prospecting(PROSPECTING_FIELD_INSPECTION)
        .copied()
        .unwrap_or_else(|| panic!("authored field-inspection definition disappeared"));
    let uncertainty = inspection.abundance_uncertainty_ppm();
    let deposit =
        crate::geology::validate_generate_geological_deposit(registries, state, spec)?.apply(state);
    let estimate = MaterialAbundanceEstimate::new(
        material,
        abundance.saturating_sub(uncertainty),
        abundance.saturating_add(uncertainty).min(1_000_000),
    )
    .unwrap_or_else(|error| panic!("surface-known mining estimate failed: {error}"));
    let evidence = ProspectingResolution::new_for_fixture(
        localized,
        GeologicalEvidenceKind::SurfaceExposure,
        vec![estimate],
    );
    record_prospecting_for_test(registries, state, evidence)
        .unwrap_or_else(|error| panic!("surface-known mining evidence failed: {error}"));
    Ok(deposit)
}

fn record_local_hardness_evidence(
    registries: &Registries,
    state: &mut AppState,
    region: VoxelBounds,
    material: MaterialId,
    lower: Pressure,
    upper: Pressure,
) {
    let estimate = MaterialAbundanceEstimate::new(material, 1, 1_000_000)
        .unwrap_or_else(|error| panic!("local hardness abundance fixture failed: {error}"));
    let hardness = ExcavationHardnessEstimate::new(lower, upper)
        .unwrap_or_else(|error| panic!("local hardness band fixture failed: {error}"));
    let evidence = ProspectingResolution::new_for_fixture(
        region,
        GeologicalEvidenceKind::ExcavationSample,
        vec![estimate],
    )
    .with_excavation_hardness_for_fixture(hardness);
    record_prospecting_for_test(registries, state, evidence)
        .unwrap_or_else(|error| panic!("local hardness evidence failed: {error}"));
}

fn active_stockpile_support_at(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
) -> StructuralElementId {
    let bounds = VoxelBounds::new(
        position,
        VoxelCoord::new(position.x() + 1, position.y() + 1, position.z() + 1),
    )
    .unwrap_or_else(|error| panic!("mining support bounds failed: {error}"));
    let support = add_structural_element(
        registries,
        state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        crate::structural::make_test_structural_geometry(
            bounds,
            Length::from_micrometers(1),
            Area::from_square_millimeters(1_000),
        ),
        true,
    )
    .unwrap_or_else(|error| panic!("mining support allocation failed: {error}"));
    materialize_structural_element_for_test(registries, state, support, FORM_LOG);
    let _ = validate_activate_structural_element(registries, state, support)
        .unwrap_or_else(|error| panic!("mining support activation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("mining support activation commit failed: {error}"));
    support
}

fn active_stockpile_support(registries: &Registries, state: &mut AppState) -> StructuralElementId {
    active_stockpile_support_at(registries, state, VoxelCoord::new(8, 0, 0))
}

fn admit_known_mining_player_at_deposit(
    registries: &Registries,
    state: &mut AppState,
    deposit: GeologicalDepositId,
    destinations: &[StockpileId],
    equipment: &[EquipmentId],
) -> VoxelCoord {
    let position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("ordinary mining fixture deposit disappeared"));
    for &destination in destinations {
        validate_place_ground_stockpile(state, destination, position)
            .unwrap_or_else(|error| panic!("ordinary mining destination placement failed: {error}"))
            .commit(state)
            .unwrap_or_else(|error| {
                panic!("ordinary mining destination placement commit failed: {error}")
            });
    }
    for &item in equipment {
        let expected_revision = state.logistics().revision();
        let next_revision = expected_revision
            .checked_add(1)
            .unwrap_or_else(|| panic!("ordinary mining fixture exhausted logistics revision"));
        state.logistics_state_mut().apply_equipment_placement(
            expected_revision,
            next_revision,
            item,
            position,
        );
    }
    validate_admit_player(registries, state, position)
        .unwrap_or_else(|error| panic!("ordinary mining player admission failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("ordinary mining player admission commit failed: {error}"));
    position
}

fn validate_known_mining(
    registries: &Registries,
    state: &AppState,
    method: MiningMethodId,
    deposit: GeologicalDepositId,
    destination: StockpileId,
    equipment: EquipmentId,
    mass: Mass,
) -> Result<ValidatedMiningStart, MiningStartError> {
    let deposit_record = state
        .geology()
        .get_deposit(deposit)
        .unwrap_or_else(|| panic!("known mining fixture deposit disappeared"));
    let target = resolve_mining_target(
        state,
        MiningTargetRequest::new(
            deposit_record.bounds(),
            deposit_record.commodity().material(),
        ),
    )
    .unwrap_or_else(|error| panic!("known mining target resolution failed: {error}"));
    super::validate_start_mining(
        registries,
        state,
        method,
        target,
        destination,
        equipment,
        mass,
    )
}

/// Capability-level fixture with survival initialized but no logistics player.
///
/// This intentionally represents a partial actor boundary for tests that verify operations before
/// ordinary world admission. Persisted or ordinary gameplay fixtures must use atomic admission.
fn survival_only_mining_fixture() -> (
    Registries,
    AppState,
    GeologicalDepositId,
    StockpileId,
    EquipmentId,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("mining exhaustion survival setup failed: {error}"));
    let pick = assemble_pick_for_test(&registries, &mut state);
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000))
        .unwrap_or_else(|error| panic!("mining exhaustion destination failed: {error}"));
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
        .unwrap_or_else(|error| panic!("mining exhaustion deposit failed: {error}"));
    (registries, state, deposit, destination, pick)
}

fn ordinary_unstarted_mining_fixture() -> (
    Registries,
    AppState,
    GeologicalDepositId,
    StockpileId,
    EquipmentId,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    let pick = assemble_pick_for_test(&registries, &mut state);
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000))
        .unwrap_or_else(|error| panic!("ordinary mining destination failed: {error}"));
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
        .unwrap_or_else(|error| panic!("ordinary mining deposit failed: {error}"));
    admit_known_mining_player_at_deposit(&registries, &mut state, deposit, &[destination], &[pick]);
    (registries, state, deposit, destination, pick)
}

#[test]
fn dead_actor_cannot_use_retained_mining_target_to_inspect_remote_output_custody() {
    use crate::survival::player_record_with_thermal_comfort;

    let (registries, mut state, deposit, _destination, pick) = ordinary_unstarted_mining_fixture();
    let record = state.geology().get_deposit(deposit).unwrap();
    let target = resolve_mining_target(
        &state,
        MiningTargetRequest::new(record.bounds(), record.commodity().material()),
    )
    .unwrap();
    let remote = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000)).unwrap();
    let remote_position = VoxelCoord::new(8, 0, 0);
    validate_place_ground_stockpile(&state, remote, remote_position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let mass = Mass::from_milligrams(100_000);
    assert!(matches!(
        validate_start_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            target,
            remote,
            pick,
            mass,
        ),
        Err(MiningStartError::DestinationAccess(
            PlayerStockpileAccessError::RemoteKnownStockpile { .. }
        ))
    ));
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
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    assert_eq!(
        validate_start_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            target,
            remote,
            pick,
            mass,
        )
        .err(),
        Some(MiningStartError::Work(PlayerWorkStartError::PlayerDead)),
    );
    assert_eq!(state, before);
}

fn awaiting_carried_mining_settlement_fixture()
-> (Registries, AppState, MiningJobId, StockpileId, VoxelCoord) {
    let registries = build_registries();
    let mut state = AppState::new();
    let pick = assemble_pick_for_test(&registries, &mut state);
    let deposit = insert_known_deposit(&registries, &mut state, deposit_spec())
        .unwrap_or_else(|error| panic!("carried-settlement deposit failed: {error}"));
    let position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("carried-settlement deposit disappeared before terrain setup"));
    let movement_destination = VoxelCoord::new(position.x() + 1, position.y(), position.z());
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x4D49_4E45_4D4F_5645),
        ChunkCoord::containing(position),
        BLOCK_STATE_STONE,
    )
    .unwrap_or_else(|error| panic!("carried-settlement terrain generation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("carried-settlement terrain commit failed: {error}"));
    for x in [position.x(), movement_destination.x()] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, position.y() - 1, position.z()),
            BLOCK_STATE_STONE,
        );
        for y in [position.y(), position.y() + 1] {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, position.z()),
                BlockStateId::AIR,
            );
        }
    }
    let admitted_position =
        admit_known_mining_player_at_deposit(&registries, &mut state, deposit, &[], &[pick]);
    assert_eq!(admitted_position, position);
    let carried = state
        .logistics()
        .player()
        .map(|player| player.carried_stockpile())
        .unwrap_or_else(|| panic!("carried-settlement player disappeared"));

    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        carried,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("carried-settlement mining start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("carried-settlement mining start commit failed: {error}"));
    let completes_at = state
        .mining()
        .get_job(job)
        .map(MiningJobRecord::completes_at)
        .unwrap_or_else(|| panic!("carried-settlement mining job disappeared"));
    while state.tick().value() + 1 < completes_at.value() {
        let outcome = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("carried-settlement setup tick failed: {error}"));
        assert_eq!(outcome.mining_output(), None);
    }

    let mining_plan = decide_mining_tick(&state, completes_at);
    let player_work_plan = decide_player_work_tick(&registries, &state, completes_at, &[], false)
        .unwrap_or_else(|error| panic!("carried-settlement player-work release failed: {error:?}"));
    assert_eq!(apply_mining_tick(&mut state, mining_plan), Some(job));
    assert_eq!(
        apply_player_work_tick(&mut state, player_work_plan),
        Some(PlayerWork::Mining { job })
    );
    apply_clock_advance(&mut state, completes_at);
    assert!(
        state
            .mining()
            .get_job(job)
            .is_some_and(MiningJobRecord::is_awaiting_settlement)
    );
    assert_eq!(state.player_work().active(), None);
    crate::persistence::validate_persistable_state(&registries, &state)
        .unwrap_or_else(|error| panic!("carried-settlement baseline must be persistable: {error}"));
    (registries, state, job, carried, movement_destination)
}

#[test]
fn continuous_voxel_change_waits_for_pending_carried_mining_settlement() {
    let (registries, mut state, job, carried, movement_destination) =
        awaiting_carried_mining_settlement_fixture();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let origin = state
        .logistics()
        .player()
        .map(|player| player.position())
        .unwrap_or_else(|| panic!("carried-settlement movement fixture lost player"));
    assert_eq!(
        state
            .mining()
            .awaiting_settlement_destination_occupant(carried),
        Some(job)
    );
    let movement = PlayerControlInput::new(
        HorizontalControlInput::new(1_000_000, 0)
            .unwrap_or_else(|error| panic!("carried-settlement movement input failed: {error}")),
    );
    loop {
        let control = advance_control_tick_with_input(&registries, &mut state, movement)
            .unwrap_or_else(|error| panic!("carried-settlement blocked movement failed: {error}"));
        if let Some(settled) = control.simulation() {
            assert_eq!(
                settled.mining_output().map(|output| output.job()),
                Some(job)
            );
            break;
        }
        assert_eq!(
            state.logistics().player().map(|player| player.position()),
            Some(origin),
            "continuous locomotion must not move carried custody before pending mining output settles"
        );
    }
    assert!(state.mining().get_job(job).is_none());
    for _ in 0..40 {
        if state
            .logistics()
            .player()
            .is_some_and(|player| player.position() == movement_destination)
        {
            break;
        }
        let _ = advance_control_tick_with_input(&registries, &mut state, movement)
            .unwrap_or_else(|error| panic!("carried-settlement released movement failed: {error}"));
    }
    assert_eq!(
        state.logistics().player().map(|player| player.position()),
        Some(movement_destination),
        "continuous locomotion should become available after carried mining output settles"
    );
}

#[test]
fn jump_waits_for_pending_carried_mining_settlement() {
    let (registries, mut state, job, carried, _) = awaiting_carried_mining_settlement_fixture();
    let origin = state.logistics().player().unwrap().position();
    for y in origin.y() + 2..=origin.y() + 4 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(origin.x(), y, origin.z()),
            BlockStateId::AIR,
        );
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(
        state
            .mining()
            .awaiting_settlement_destination_occupant(carried),
        Some(job)
    );
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let jump = PlayerControlInput::NEUTRAL.with_jump(true);
    loop {
        let control = advance_control_tick_with_input(&registries, &mut state, jump).unwrap();
        if let Some(settled) = control.simulation() {
            assert_eq!(
                settled.mining_output().map(|output| output.job()),
                Some(job)
            );
            break;
        }
        assert!(
            control.body_motion().is_none(),
            "a jump must not launch while pending mining output pins the carried stockpile"
        );
    }
    assert!(state.mining().get_job(job).is_none());
    let control = advance_control_tick_with_input(&registries, &mut state, jump).unwrap();
    assert!(
        control.body_motion().is_some(),
        "jumping should become available after settlement"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn obsolete_player_step_save_shape_is_rejected_at_schema_boundary() {
    let (registries, state, _job, _carried, movement_destination) =
        awaiting_carried_mining_settlement_fixture();
    let origin = state
        .logistics()
        .player()
        .map(|player| player.position())
        .unwrap_or_else(|| panic!("carried-settlement load fixture lost player"));
    let started_at = state.tick();
    let completes_at = started_at
        .checked_add_span(TickSpan::new(1))
        .unwrap_or_else(|| panic!("obsolete-step payload schedule overflowed"));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("carried-settlement load serialization failed: {error}"));
    encoded["state"]["systems"]["player_work"]["active"] = serde_json::json!({
        "Step": {
            "work": {
                "origin": {"x": origin.x(), "y": origin.y(), "z": origin.z()},
                "destination": {
                    "x": movement_destination.x(),
                    "y": movement_destination.y(),
                    "z": movement_destination.z()
                },
                "started_at": started_at.value(),
                "completes_at": completes_at.value()
            }
        }
    });
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded).is_err(),
        "removed timed-step payloads must fail current-schema decoding instead of entering compatibility validation"
    );
}

#[test]
fn mining_rejects_player_outside_acquired_target_without_revealing_hidden_deposit() {
    let (registries, mut state, deposit, destination, pick) = survival_only_mining_fixture();
    let bounds = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds())
        .unwrap_or_else(|| panic!("remote-player mining deposit disappeared"));
    let target_region = VoxelBounds::new(
        bounds.min(),
        VoxelCoord::new(
            bounds.min().x() + 1,
            bounds.min().y() + 1,
            bounds.min().z() + 1,
        ),
    )
    .unwrap_or_else(|error| panic!("remote-player acquired target region failed: {error}"));
    assert_ne!(target_region, bounds);
    let player_position = VoxelCoord::new(10, 0, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote-player mining logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote-player mining logistics commit failed: {error}"));
    let before = state.clone();

    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::PlayerOutsideTarget {
            player_position,
            region: target_region,
        })
    );
    assert_eq!(state, before);
}

#[test]
fn remote_mounted_mining_equipment_rejects_access_before_mount_state() {
    let (registries, mut state, deposit, destination, pick) = survival_only_mining_fixture();
    let support = active_stockpile_support(&registries, &mut state);
    let _ = validate_mount_equipment(&registries, &state, pick, support)
        .unwrap_or_else(|error| panic!("remote mounted mining pick mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote mounted mining pick mount commit failed: {error}"));
    let player_position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("remote mounted mining deposit disappeared"));
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote mounted mining logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote mounted mining logistics commit failed: {error}"));
    let equipment_position = VoxelCoord::new(8, 0, 0);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        pick,
        equipment_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::EquipmentAccess(
            PlayerEquipmentAccessError::RemoteKnownEquipment {
                equipment: pick,
                equipment_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn mining_rejects_known_remote_equipment() {
    let (registries, mut state, deposit, destination, pick) = survival_only_mining_fixture();
    let player_position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("remote-tool mining deposit disappeared"));
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote-tool mining logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote-tool mining logistics commit failed: {error}"));
    let equipment_position = VoxelCoord::new(
        player_position.x() + 1,
        player_position.y(),
        player_position.z(),
    );
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        pick,
        equipment_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::EquipmentAccess(
            PlayerEquipmentAccessError::RemoteKnownEquipment {
                equipment: pick,
                equipment_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn mining_rejects_known_remote_output_destination() {
    let (registries, mut state, deposit, destination, pick) = survival_only_mining_fixture();
    let player_position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("remote-output mining deposit disappeared"));
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote-output mining logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote-output mining logistics commit failed: {error}"));
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        pick,
        player_position,
    );
    let destination_position = VoxelCoord::new(
        player_position.x() + 1,
        player_position.y(),
        player_position.z(),
    );
    validate_place_ground_stockpile(&state, destination, destination_position)
        .unwrap_or_else(|error| {
            panic!("remote-output mining destination placement failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote-output mining destination placement commit failed: {error}")
        });
    let before = state.clone();

    assert_eq!(
        validate_known_mining(
            &registries,
            &state,
            MINING_METHOD_HAND_PICK,
            deposit,
            destination,
            pick,
            Mass::from_milligrams(100_000),
        )
        .err(),
        Some(MiningStartError::DestinationAccess(
            PlayerStockpileAccessError::RemoteKnownStockpile {
                stockpile: destination,
                stockpile_position: destination_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn mining_token_rejects_logistics_change_before_commit() {
    let (registries, mut state, deposit, destination, pick) = survival_only_mining_fixture();
    let player_position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("stale-logistics mining deposit disappeared"));
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("stale-logistics mining setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stale-logistics mining commit failed: {error}"));
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        pick,
        player_position,
    );
    validate_place_ground_stockpile(&state, destination, player_position)
        .unwrap_or_else(|error| panic!("stale-logistics destination placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("stale-logistics destination placement commit failed: {error}")
        });
    let validated = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("stale-logistics mining validation failed: {error}"));
    let expected = state.logistics().revision();
    validate_allocate_ground_stockpile(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("stale-logistics mining allocation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stale-logistics mining allocation commit failed: {error}"));
    let actual = state.logistics().revision();
    let before = state.clone();

    assert_eq!(
        validated.commit(&mut state),
        Err(MiningStartCommitError::Work(
            crate::labor::PlayerWorkCommitError::StaleLogisticsRevision { expected, actual }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn trusted_load_rejects_working_mining_with_player_outside_target() {
    let (registries, mut state, deposit, destination, pick) = ordinary_unstarted_mining_fixture();
    let bounds = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds())
        .unwrap_or_else(|| panic!("remote-load mining deposit disappeared"));
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("remote-load mining validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote-load mining commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    crate::persistence::validate_persistable_state(&registries, &state)
        .unwrap_or_else(|error| panic!("remote-load mining baseline must persist: {error}"));

    let remote_position = VoxelCoord::new(10, 0, 0);
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("remote-load mining serialization failed: {error}"));
    encoded["state"]["systems"]["logistics"]["player"]["body"]["foot_position"] = serde_json::json!({
        "x_nanometers": 10_500_000_000_i64,
        "y_nanometers": 0_i64,
        "z_nanometers": 500_000_000_i64
    });
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("remote-load mining decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::MiningJob(
            MiningJobValidationError::WorkingPlayerOutsideTarget {
                job,
                player_position: remote_position,
                bounds: VoxelBounds::new(
                    bounds.min(),
                    VoxelCoord::new(
                        bounds.min().x() + 1,
                        bounds.min().y() + 1,
                        bounds.min().z() + 1,
                    )
                )
                .unwrap(),
            }
        )))
    );
}

#[test]
fn trusted_load_rejects_remote_mining_equipment_before_condition_state() {
    let (registries, mut state, deposit, destination, pick) = ordinary_unstarted_mining_fixture();
    let player_position = state
        .geology()
        .get_deposit(deposit)
        .map(|record| record.bounds().min())
        .unwrap_or_else(|| panic!("remote equipment load mining deposit disappeared"));
    let job = validate_known_mining(
        &registries,
        &state,
        MINING_METHOD_HAND_PICK,
        deposit,
        destination,
        pick,
        Mass::from_milligrams(100_000),
    )
    .unwrap_or_else(|error| panic!("remote equipment load mining validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote equipment load mining commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    crate::persistence::validate_persistable_state(&registries, &state).unwrap_or_else(|error| {
        panic!("remote equipment load mining baseline must persist: {error}")
    });

    let equipment_position = VoxelCoord::new(
        player_position.x() + 1,
        player_position.y(),
        player_position.z(),
    );
    let mut encoded =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("remote equipment load mining serialization failed: {error}")
        });
    encoded["state"]["systems"]["logistics"]["equipment_locations"][pick.value().to_string()] = serde_json::json!({
        "x": equipment_position.x(),
        "y": equipment_position.y(),
        "z": equipment_position.z()
    });
    encoded["state"]["systems"]["equipment"]["records"][pick.value().to_string()]["condition"] =
        serde_json::json!(999_999_u32);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("remote equipment load mining decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::MiningJob(
            MiningJobValidationError::WorkingEquipmentAccess {
                job,
                error: PlayerEquipmentAccessError::RemoteKnownEquipment {
                    equipment: pick,
                    equipment_position,
                    player_position,
                },
            }
        )))
    );
}

#[path = "execution_tests/settlement_contracts.rs"]
mod settlement_contracts;

#[path = "execution_tests/start_commit.rs"]
mod start_commit;

#[path = "execution_tests/continuation.rs"]
mod continuation;

#[path = "execution_tests/target_history.rs"]
mod target_history;

fn assemble_pick_for_test(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("pick assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(800_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("pick assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_PICK, source)
        .unwrap_or_else(|error| panic!("pick assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("pick assembly commit failed: {error}"))
}

fn assemble_hand_crank_for_test(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_100_000))
        .unwrap_or_else(|error| panic!("hand-crank assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
            Mass::from_milligrams(900_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("hand-crank assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_HAND_CRANK, source)
        .unwrap_or_else(|error| panic!("hand-crank assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("hand-crank assembly commit failed: {error}"))
}

fn assemble_reinforced_pick_for_test(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_020_000))
        .unwrap_or_else(|error| panic!("reinforced pick assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(800_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
            Mass::from_milligrams(20_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("reinforced pick assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_COPPER_REINFORCED_PICK, source)
        .unwrap_or_else(|error| panic!("reinforced pick assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("reinforced pick assembly commit failed: {error}"))
}

#[path = "execution_tests/gameplay.rs"]
mod gameplay;

#[path = "execution_tests/terrain_custody.rs"]
mod terrain_custody;
