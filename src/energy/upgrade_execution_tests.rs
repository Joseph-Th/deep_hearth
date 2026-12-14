//! Identity, occupancy, persistence, and recovery contracts for additive energy-store upgrades.

use super::*;

use crate::content::{
    ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE, ENERGY_MECHANICAL_SMALL_DRIVE,
    ENERGY_STONE_FLYWHEEL_DRIVE, EQUIPMENT_STONE_HAND_CRANK, FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG,
    FORM_REINFORCEMENT, MANUAL_POWER_HAND_CRANK, MATERIAL_COPPER, MATERIAL_STONE, MATERIAL_WOOD,
    PROCESS_SHAPE_WOOD_BOARDS, build_registries,
};
use crate::core::quantity::{Energy, Mass, Temperature};
use crate::core::state::{AppState, StateValidationError, validate_loaded_state};
use crate::core::time::SimulationTick;
use crate::crafting::validate_start_player_manual_craft;
use crate::energy::{
    EnergySinkError, EnergyStoreRecord, EnergyValidationError,
    PlayerEnergyStoreUpgradeCatalogError, add_energy_store, calculate_explicit_energy_accounting,
    player_energy_store_upgrade_options, validate_assemble_energy_store,
    validate_disassemble_energy_store, validate_upgrade_player_energy_store_option,
};
use crate::equipment::validate_assemble_equipment;
use crate::inventory::{add_solid_stockpile_for_test, deposit_lot_for_test};
use crate::labor::{ManualPowerError, ManualPowerRequest, validate_start_manual_power};
use crate::logistics::{
    PlayerEnergyStoreAccessError, validate_initialize_player_logistics,
    validate_place_ground_stockpile,
};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;
use crate::survival::initialize_player_survival;
use std::num::NonZeroU64;

const TEMPERATURE: Temperature = Temperature::from_millikelvin(293_150);

fn assemble_stone_flywheel(registries: &Registries, state: &mut AppState) -> EnergyStoreId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_100_000))
        .unwrap_or_else(|error| panic!("flywheel upgrade assembly stockpile failed: {error}"));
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
        deposit_lot_for_test(registries, state, source, commodity, mass, TEMPERATURE)
            .unwrap_or_else(|error| panic!("flywheel upgrade assembly material failed: {error}"));
    }
    validate_assemble_energy_store(registries, state, ENERGY_STONE_FLYWHEEL_DRIVE, source)
        .unwrap_or_else(|error| panic!("flywheel upgrade assembly validation failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("flywheel upgrade assembly commit failed: {error}"))
}

#[test]
fn energy_store_upgrade_rejects_exclusive_work_without_consuming_reinforcement() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let source = reinforcement_source(&registries, &mut state);
    let position = VoxelCoord::new(0, 0, 0);
    crate::logistics::place_energy_store_for_fixture(&mut state, store, position);
    validate_place_ground_stockpile(&state, source, position)
        .unwrap_or_else(|error| panic!("busy store upgrade source placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("busy store upgrade source commit failed: {error}"));
    let carried = validate_admit_player(&registries, &state, position)
        .unwrap_or_else(|error| panic!("busy store upgrade player admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("busy store upgrade player commit failed: {error}"))
        .carried_stockpile();
    let _ = deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(3_000_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("busy store upgrade woodworking supply failed: {error}"));
    let pending = validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        source,
    )
    .unwrap_or_else(|error| panic!("busy store upgrade initial validation failed: {error}"));
    let job = validate_start_player_manual_craft(
        &registries,
        &state,
        PROCESS_SHAPE_WOOD_BOARDS,
        NonZeroU64::new(1).unwrap_or_else(|| panic!("one batch must exist")),
        None,
    )
    .unwrap_or_else(|error| panic!("busy store upgrade woodworking admission failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("busy store upgrade woodworking commit failed: {error}"));
    let before = state.clone();
    assert_eq!(
        validate_upgrade_energy_store(
            &registries,
            &state,
            store,
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            source,
        )
        .err(),
        Some(EnergyStoreUpgradeError::PlayerBusy)
    );
    assert_eq!(
        pending.commit(&mut state),
        Err(EnergyStoreUpgradeCommitError::PlayerBecameBusy)
    );
    assert_eq!(state, before);
    let total = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("busy store upgrade baseline failed: {error}"))
        .total();
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("busy store upgrade serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("busy store upgrade decode failed: {error}"));
    let mut replay = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("busy store upgrade trusted load failed: {error}"));
    let completes_at = state
        .production()
        .get_job(job)
        .unwrap_or_else(|| panic!("busy store upgrade job disappeared"))
        .completes_at();
    while state.tick() < completes_at {
        let next = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("busy store upgrade completion failed: {error}"));
        let replayed = advance_tick(&registries, &mut replay)
            .unwrap_or_else(|error| panic!("busy store upgrade replay failed: {error}"));
        assert_eq!(next, replayed);
    }
    assert_eq!(state, replay);
    assert!(state.player_work().active().is_none());
    let upgraded = validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        source,
    )
    .unwrap_or_else(|error| panic!("idle store upgrade denied: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("idle store upgrade commit failed: {error}"));
    assert_eq!(upgraded, store);
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("post-work store conservation failed: {error}"))
            .total(),
        total
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn energy_store_upgrade_rejects_known_remote_store() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let source = reinforcement_source(&registries, &mut state);
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote store upgrade logistics failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote store upgrade logistics commit failed: {error}"));
    let store_position = VoxelCoord::new(1, 0, 0);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_energy_store_placement(
        revision,
        revision + 1,
        store,
        store_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_upgrade_energy_store(
            &registries,
            &state,
            store,
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            source,
        )
        .err(),
        Some(EnergyStoreUpgradeError::StoreAccess(
            PlayerEnergyStoreAccessError::RemoteKnownEnergyStore {
                store,
                store_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn remote_energy_upgrade_rejects_access_before_base_definition_state() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = add_energy_store(&registries, &mut state, ENERGY_MECHANICAL_SMALL_DRIVE)
        .unwrap_or_else(|error| panic!("wrong-base remote store fixture failed: {error}"));
    let source = reinforcement_source(&registries, &mut state);
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("wrong-base remote store logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("wrong-base remote store logistics commit failed: {error}"));
    let store_position = VoxelCoord::new(1, 0, 0);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_energy_store_placement(
        revision,
        revision + 1,
        store,
        store_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_upgrade_energy_store(
            &registries,
            &state,
            store,
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            source,
        )
        .err(),
        Some(EnergyStoreUpgradeError::StoreAccess(
            PlayerEnergyStoreAccessError::RemoteKnownEnergyStore {
                store,
                store_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn upgraded_store_load_rejects_post_construction_base_material_provenance() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("flywheel chronology audit tick failed: {error}"));
    let reinforcement = reinforcement_source(&registries, &mut state);
    validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("flywheel chronology upgrade validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("flywheel chronology upgrade commit failed: {error}"));

    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("flywheel chronology serialization failed: {error}"));
    encoded["state"]["systems"]["energy"]["records"][store.value().to_string()]["embodied_material"]
        [0]["provenance"]["latest_created_at"] = serde_json::json!(1_u64);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("flywheel chronology tamper decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Energy(
            EnergyValidationError::EmbodiedProvenanceAfterConstruction {
                store,
                latest_created_at: SimulationTick::new(1),
                created_at: SimulationTick::ZERO,
            }
        )))
    );
}

#[test]
fn player_energy_upgrade_catalog_exposes_the_material_gate_and_locality() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(20_000))
        .unwrap_or_else(|error| panic!("energy upgrade catalog source failed: {error}"));
    assert_eq!(
        player_energy_store_upgrade_options(&registries, &state, source).err(),
        Some(PlayerEnergyStoreUpgradeCatalogError::PlayerNotAdmitted)
    );
    let origin = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&state, origin, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("energy catalog admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("energy catalog admission commit failed: {error}"));
    validate_place_ground_stockpile(&state, source, origin)
        .unwrap_or_else(|error| panic!("energy catalog source placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("energy catalog source placement commit failed: {error}"));
    let revision = state.logistics().revision();
    state
        .logistics_state_mut()
        .apply_energy_store_placement(revision, revision + 1, store, origin);
    let offered = player_energy_store_upgrade_options(&registries, &state, source)
        .unwrap_or_else(|error| panic!("energy catalog lookup failed: {error}"));
    assert_eq!(
        offered.len(),
        2,
        "stone flywheel has both banding and pairing choices"
    );
    let banded = offered
        .iter()
        .find(|option| option.target() == ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE)
        .unwrap_or_else(|| panic!("copper banding missing from energy upgrade catalog"));
    assert_eq!(banded.store(), store);
    assert!(!banded.material_ready());
    assert_eq!(banded.additions()[0].mass(), Mass::from_milligrams(20_000));

    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        Mass::from_milligrams(20_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("energy catalog replacement failed: {error}"));
    let ready = player_energy_store_upgrade_options(&registries, &state, source)
        .unwrap_or_else(|error| panic!("energy catalog readiness failed: {error}"));
    assert_eq!(ready.len(), 2);
    let ready_banding = ready
        .into_iter()
        .find(|option| option.target() == ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE)
        .unwrap_or_else(|| panic!("ready banding missing from energy catalog"));
    assert!(ready_banding.material_ready());
    // A visible choice is not a remote-authorization capability.
    let revision = state.logistics().revision();
    state
        .logistics_state_mut()
        .apply_energy_store_location_removal(revision, revision + 1, store, origin);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_energy_store_placement(
        revision,
        revision + 1,
        store,
        VoxelCoord::new(1, 0, 0),
    );
    assert!(
        player_energy_store_upgrade_options(&registries, &state, source)
            .unwrap_or_else(|error| panic!("remote catalog lookup failed: {error}"))
            .iter()
            .all(|option| option.store() != store)
    );
    assert!(
        validate_upgrade_player_energy_store_option(&registries, &state, &ready_banding).is_err(),
        "retained catalog option must not authorize a now-remote energy store"
    );
}

fn reinforcement_source(registries: &Registries, state: &mut AppState) -> StockpileId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(20_000))
        .unwrap_or_else(|error| panic!("flywheel reinforcement stockpile failed: {error}"));
    deposit_lot_for_test(
        registries,
        state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        Mass::from_milligrams(20_000),
        TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("flywheel reinforcement material failed: {error}"));
    source
}

#[test]
fn energy_store_upgrade_and_catalog_reject_hot_reinforcement_but_accept_cool_stock() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let origin = VoxelCoord::new(0, 0, 0);
    crate::logistics::place_energy_store_for_fixture(&mut state, store, origin);
    initialize_player_survival(&registries, &mut state).unwrap();
    validate_initialize_player_logistics(&state, origin, Mass::from_milligrams(25_000_000))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(40_000)).unwrap();
    validate_place_ground_stockpile(&state, source, origin)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let reinforcement = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);
    let mass = Mass::from_milligrams(20_000);
    let hot = Temperature::from_millikelvin(400_000);
    let older_hot =
        deposit_lot_for_test(&registries, &mut state, source, reinforcement, mass, hot).unwrap();
    let before = state.clone();
    let hot_option = player_energy_store_upgrade_options(&registries, &state, source)
        .unwrap()
        .into_iter()
        .find(|option| option.target() == ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE)
        .unwrap();
    assert!(!hot_option.material_ready());
    assert_eq!(
        validate_upgrade_player_energy_store_option(&registries, &state, &hot_option).err(),
        Some(EnergyStoreUpgradeError::UpgradeMaterialTooHot {
            commodity: reinforcement,
            temperature: hot,
            maximum: crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
        }),
    );
    assert_eq!(
        state, before,
        "hot-only upgrades must not modify stored matter or store identity"
    );

    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        reinforcement,
        mass,
        TEMPERATURE,
    )
    .unwrap();
    let ready_option = player_energy_store_upgrade_options(&registries, &state, source)
        .unwrap()
        .into_iter()
        .find(|option| option.target() == ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE)
        .unwrap();
    assert!(ready_option.material_ready());
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let energy_before = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .total();
    let upgraded = validate_upgrade_player_energy_store_option(&registries, &state, &ready_option)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(upgraded, store);
    assert_eq!(state.inventory().get_lot(older_hot).unwrap().mass(), mass);
    let record = state.energy().get_store(store).unwrap();
    assert_eq!(
        record.definition(),
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE
    );
    assert!(record.embodied_material().iter().any(|trace| {
        trace.profile().commodity() == reinforcement
            && trace.mass() == mass
            && trace.profile().temperature() == TEMPERATURE
    }));
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .total(),
        energy_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let save = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded: LoadedSaveEnvelope = serde_json::from_slice(&save).unwrap();
    assert_eq!(loaded.into_state(&registries), Ok(state));
}

#[test]
fn energy_store_upgrade_reports_the_exact_missing_addition() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(20_000))
        .unwrap_or_else(|error| panic!("missing-flywheel-upgrade stockpile failed: {error}"));

    assert_eq!(
        validate_upgrade_energy_store(
            &registries,
            &state,
            store,
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            source,
        )
        .err(),
        Some(EnergyStoreUpgradeError::InsufficientMaterial {
            stockpile: source,
            commodity: CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
            available: Mass::ZERO,
            required: Mass::from_milligrams(20_000),
        })
    );
}

fn assemble_stone_crank(
    registries: &Registries,
    state: &mut AppState,
) -> crate::equipment::EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_100_000))
        .unwrap_or_else(|error| panic!("flywheel race crank stockpile failed: {error}"));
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
        deposit_lot_for_test(registries, state, source, commodity, mass, TEMPERATURE)
            .unwrap_or_else(|error| panic!("flywheel race crank material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_HAND_CRANK, source)
        .unwrap_or_else(|error| panic!("flywheel race crank assembly failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("flywheel race crank commit failed: {error}"))
}

#[test]
fn copper_banded_flywheel_upgrade_preserves_identity_matter_and_replay() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let created_at = state
        .energy()
        .get_store(store)
        .unwrap_or_else(|| panic!("flywheel disappeared after assembly"))
        .created_at();
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("flywheel provenance tick failed: {error}"));
    let reinforcement = reinforcement_source(&registries, &mut state);
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("flywheel upgrade matter-before failed: {error}"))
        .total();
    let energy_before = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap_or_else(|error| panic!("flywheel upgrade energy-before failed: {error}"))
        .total();

    let upgraded = validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("flywheel upgrade validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("flywheel upgrade commit failed: {error}"));

    assert_eq!(upgraded, store);
    let record = state
        .energy()
        .get_store(store)
        .unwrap_or_else(|| panic!("upgraded flywheel disappeared"));
    assert_eq!(
        record.definition(),
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE
    );
    assert_eq!(record.created_at(), created_at);
    assert_eq!(record.stored(), Energy::ZERO);
    assert_eq!(record.embodied_mass(), Mass::from_milligrams(1_120_000));
    assert_eq!(record.embodied_material().len(), 3);
    assert!(record.embodied_material().iter().any(|trace| {
        trace.profile().commodity() == CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT)
            && trace.mass() == Mass::from_milligrams(20_000)
            && trace.provenance().latest_created_at() == state.tick()
    }));
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("flywheel upgrade matter-after failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap_or_else(|error| panic!("flywheel upgrade energy-after failed: {error}"))
            .total(),
        energy_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("flywheel upgrade serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("flywheel upgrade decode failed: {error}"));
    assert_eq!(
        decoded
            .into_state(&registries)
            .unwrap_or_else(|error| panic!("flywheel upgrade trusted load failed: {error}")),
        state
    );
}

#[test]
fn flywheel_upgrade_requires_empty_store_without_mutation() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let reinforcement = reinforcement_source(&registries, &mut state);
    state
        .energy_state_mut()
        .add_stored_energy(store, Energy::from_nanojoules(1));
    let before = state.clone();

    assert_eq!(
        validate_upgrade_energy_store(
            &registries,
            &state,
            store,
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            reinforcement,
        )
        .err(),
        Some(EnergyStoreUpgradeError::StoreNotEmpty {
            store,
            stored: Energy::from_nanojoules(1),
        })
    );
    assert_eq!(state, before);
}

#[test]
fn electrical_rack_expansion_preserves_charge_and_embodiment() {
    use crate::content::{
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
        ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER, ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
        ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
    };
    let registries = build_registries();
    let mut state = AppState::new();
    let site = VoxelCoord::new(0, 0, 0);
    let source =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000_000)).unwrap();
    validate_place_ground_stockpile(&state, source, site)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_admit_player(&registries, &state, site)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let base = ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER;
    let full = ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER;
    for input in registries
        .energy()
        .get_store(full)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .inputs()
    {
        deposit_lot_for_test(
            &registries,
            &mut state,
            source,
            input.commodity(),
            input.mass(),
            TEMPERATURE,
        )
        .unwrap();
    }
    let store = validate_assemble_energy_store(&registries, &state, base, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let retained = Energy::from_nanojoules(29_999_999_999_999);
    state.energy_state_mut().add_stored_energy(store, retained);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let energy = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .total();
    for target in [
        ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
        ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
        ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
        full,
    ] {
        let before = state.clone();
        let options = player_energy_store_upgrade_options(&registries, &state, source).unwrap();
        let option = options
            .iter()
            .find(|option| option.store() == store && option.target() == target)
            .unwrap();
        assert!(option.material_ready());
        let pending =
            validate_upgrade_player_energy_store_option(&registries, &state, option).unwrap();
        assert_eq!(state, before);
        assert_eq!(pending.commit(&mut state).unwrap(), store);
        let record = state.energy().get_store(store).unwrap();
        assert_eq!(record.definition(), target);
        assert_eq!(record.stored(), retained);
        assert_eq!(state.logistics().energy_store_position(store), Some(site));
        let groups: Vec<_> = state.energy().nonempty_store_groups().collect();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].0, target);
        assert!(groups[0].1.contains(&store));
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, &state)
                .unwrap()
                .total(),
            energy
        );
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
        assert_eq!(
            serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
                .unwrap()
                .into_state(&registries),
            Ok(state.clone())
        );
        assert!(validate_disassemble_energy_store(&registries, &state, store, source).is_err());
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
}

#[test]
fn manual_power_start_invalidates_prior_flywheel_upgrade_without_energy_revision_change() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("flywheel race survival setup failed: {error}"));
    let crank = assemble_stone_crank(&registries, &mut state);
    let store = assemble_stone_flywheel(&registries, &mut state);
    let reinforcement = reinforcement_source(&registries, &mut state);
    let token = validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("flywheel race upgrade validation failed: {error}"));
    let energy_revision = state.energy().revision();
    validate_start_manual_power(
        &registries,
        &state,
        ManualPowerRequest::new(
            MANUAL_POWER_HAND_CRANK,
            crank,
            store,
            Energy::from_nanojoules(1_000_000_000),
        ),
    )
    .unwrap_or_else(|error| panic!("flywheel race manual-power validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("flywheel race manual-power commit failed: {error}"));
    assert_eq!(state.energy().revision(), energy_revision);
    let before_commit = state.clone();

    assert_eq!(
        token.commit(&mut state),
        Err(EnergyStoreUpgradeCommitError::StoreBusyManualPower { store })
    );
    assert_eq!(state, before_commit);
}

#[test]
fn intervening_energy_mutation_invalidates_flywheel_upgrade_token() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let reinforcement = reinforcement_source(&registries, &mut state);
    let token = validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("stale flywheel upgrade validation failed: {error}"));
    let expected = state.energy().revision();
    add_energy_store(&registries, &mut state, ENERGY_MECHANICAL_SMALL_DRIVE)
        .unwrap_or_else(|error| panic!("stale flywheel competing mutation failed: {error}"));
    let before_commit = state.clone();

    assert_eq!(
        token.commit(&mut state),
        Err(EnergyStoreUpgradeCommitError::StaleEnergy {
            expected,
            actual: expected + 1,
        })
    );
    assert_eq!(state, before_commit);
}

#[test]
fn upgraded_flywheel_disassembly_returns_reusable_reinforcement_exactly() {
    let registries = build_registries();
    let mut state = AppState::new();
    let store = assemble_stone_flywheel(&registries, &mut state);
    let reinforcement = reinforcement_source(&registries, &mut state);
    validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("flywheel recovery upgrade validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("flywheel recovery upgrade commit failed: {error}"));
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_120_000))
        .unwrap_or_else(|error| panic!("flywheel recovery destination failed: {error}"));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("flywheel recovery matter-before failed: {error}"))
        .total();

    let outcome = validate_disassemble_energy_store(&registries, &state, store, destination)
        .unwrap_or_else(|error| panic!("flywheel recovery disassembly failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("flywheel recovery disassembly commit failed: {error}"));
    assert_eq!(outcome.recovered_lots().len(), 3);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile
                .get_mass(CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT))),
        Some(Mass::from_milligrams(20_000))
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("flywheel recovery matter-after failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn flywheel_reinforcement_makes_a_seven_hundred_fifty_joule_manual_charge_reachable() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("flywheel capacity survival setup failed: {error}"));
    let crank = assemble_stone_crank(&registries, &mut state);
    let store = assemble_stone_flywheel(&registries, &mut state);
    let reinforcement = reinforcement_source(&registries, &mut state);
    let requested = Energy::from_nanojoules(750_000_000_000);

    assert_eq!(
        validate_start_manual_power(
            &registries,
            &state,
            ManualPowerRequest::new(MANUAL_POWER_HAND_CRANK, crank, store, requested),
        )
        .err(),
        Some(ManualPowerError::EnergySink(
            EnergySinkError::InsufficientCapacity {
                store,
                stored: Energy::ZERO,
                requested,
                capacity: Energy::from_nanojoules(500_000_000_000),
            }
        ))
    );

    validate_upgrade_energy_store(
        &registries,
        &state,
        store,
        ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("flywheel capacity upgrade validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("flywheel capacity upgrade commit failed: {error}"));
    let start = validate_start_manual_power(
        &registries,
        &state,
        ManualPowerRequest::new(MANUAL_POWER_HAND_CRANK, crank, store, requested),
    )
    .unwrap_or_else(|error| panic!("flywheel capacity manual power failed: {error}"));
    let duration = start.work().completes_at().value() - state.tick().value();
    assert_eq!(duration, 5);
    start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("flywheel capacity manual-power commit failed: {error}"));
    for _ in 0..duration {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("flywheel capacity charging tick failed: {error}"));
    }
    assert_eq!(
        state
            .energy()
            .get_store(store)
            .map(EnergyStoreRecord::stored),
        Some(requested)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
