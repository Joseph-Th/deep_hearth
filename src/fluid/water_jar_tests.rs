//! Portable water custody, full-load reservations, stale actions and strict saves.

use super::*;
use crate::content::{FLUID_WATER, FORM_LUMP, MATERIAL_STONE, build_registries};
use crate::fluid::{
    add_fluid_store_with_contents_for_fixture, calculate_fluid_volume_accounting,
    validate_transfer_fluid_between_local_stores,
};
use crate::inventory::deposit_lot_for_test;
use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::{validate_admit_player, validate_respawn_player};
use crate::survival::{Vitality, player_record};

const ORIGIN: VoxelCoord = VoxelCoord::new(0, 0, 0);
const ROOM: Temperature = Temperature::from_millikelvin(293_150);

fn fixture() -> (Registries, AppState, FluidStoreId) {
    let registries = build_registries();
    let mut state = AppState::new();
    let pack = validate_admit_player(&registries, &state, ORIGIN)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        WATER_JAR_BODY,
        WATER_JAR_BODY_MASS,
        ROOM,
    )
    .unwrap();
    let jar = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    (registries, state, jar)
}

#[test]
fn travel_jar_capacity_and_creation_history_are_authoritative() {
    let (registries, mut state, _) = fixture();
    let pack = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        TRAVEL_WATER_JAR_BODY,
        TRAVEL_WATER_JAR_BODY_MASS,
        ROOM,
    )
    .unwrap();
    let ground = crate::logistics::validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        TRAVEL_WATER_JAR_BODY_MASS,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();
    assert!(
        matches!(validate_water_jar_action(&registries, &state, WaterJarAction::CreateTravelFrom(ground)), Err(WaterJarError::MissingTravelBody { available }) if available.is_zero())
    );
    assert_eq!(state, before);
    let jar = validate_water_jar_action(&registries, &state, WaterJarAction::CreateTravel)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let vessel = state.fluid().get_store(jar).unwrap();
    assert!(vessel.is_travel_water_jar());
    assert!(!vessel.is_stone_water_bank());
    assert_eq!(vessel.capacity(), TRAVEL_WATER_JAR_CAPACITY);
    assert_eq!(vessel.jar_body_mass(), Some(TRAVEL_WATER_JAR_BODY_MASS));
    assert_eq!(
        vessel.jar_reserved_mass(),
        Some(Mass::from_milligrams(1_700_000))
    );
    let before = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::Extend(jar)),
        Err(WaterJarError::NotStoneVessel)
    ));
    assert_eq!(state, before);
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(saved.clone())
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    // A travel body cannot be used to authorize a full-size vessel.
    let mut forged = saved;
    let capacity =
        &mut forged["state"]["systems"]["fluid"]["records"][jar.value().to_string()]["capacity"];
    assert!(!capacity.is_null());
    *capacity = serde_json::to_value(WATER_JAR_CAPACITY).unwrap();
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
}

#[test]
fn stationary_stone_bank_conserves_bodies_and_water_and_rejects_transport() {
    let (registries, mut state, jar) = fixture();
    let ground = crate::logistics::validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        STONE_WATER_BANK_BODY_MASS,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::CreateBankFrom(ground)),
        Err(WaterJarError::MissingBankBodies { available }) if available.is_zero()
    ));
    assert_eq!(state, before);
    deposit_lot_for_test(
        &registries,
        &mut state,
        ground,
        STONE_WATER_JAR_BODY,
        STONE_WATER_BANK_BODY_MASS,
        ROOM,
    )
    .unwrap();
    let source = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        STONE_WATER_BANK_CAPACITY,
        FLUID_WATER,
        STONE_WATER_BANK_CAPACITY,
        ROOM,
    )
    .unwrap();
    validate_place_fluid_store(&state, source, ORIGIN)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let mut incremental = state.clone();
    let incremental_bank = validate_water_jar_action(
        &registries,
        &incremental,
        WaterJarAction::CreateStoneFrom(ground),
    )
    .unwrap()
    .commit(&mut incremental)
    .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &registries,
        &incremental,
        source,
        incremental_bank,
        WATER_JAR_CAPACITY,
    )
    .unwrap()
    .commit(&mut incremental)
    .unwrap();
    for count in 2..=10 {
        let request = WaterJarAction::ExtendFrom(incremental_bank, ground);
        let stale = validate_water_jar_action(&registries, &incremental, request).unwrap();
        assert_eq!(
            validate_water_jar_action(&registries, &incremental, request)
                .unwrap()
                .commit(&mut incremental)
                .unwrap(),
            incremental_bank
        );
        let after = incremental.clone();
        assert_eq!(
            stale.commit(&mut incremental),
            Err(WaterJarError::StaleAction)
        );
        assert_eq!(incremental, after);
        let store = incremental.fluid().get_store(incremental_bank).unwrap();
        assert!(store.is_stone_water_bank());
        assert_eq!(
            store.capacity(),
            Volume::from_microliters(count * 1_000_000)
        );
        assert_eq!(store.stored_volume(), WATER_JAR_CAPACITY);
        assert_eq!(
            store.jar_body_mass(),
            Some(Mass::from_milligrams(count * 2_400_000))
        );
    }
    assert!(matches!(
        validate_water_jar_action(
            &registries,
            &incremental,
            WaterJarAction::ExtendFrom(incremental_bank, ground)
        ),
        Err(WaterJarError::BankAtLimit)
    ));
    assert_eq!(
        calculate_matter_accounting(&incremental).unwrap().total(),
        matter
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&incremental).unwrap(),
        water
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &incremental),
        Ok(())
    );
    // Reverse all nine extensions while retaining the original filled jar.
    for count in (1..=9).rev() {
        let request = WaterJarAction::ReduceTo(incremental_bank, ground);
        let stale = validate_water_jar_action(&registries, &incremental, request).unwrap();
        validate_water_jar_action(&registries, &incremental, request)
            .unwrap()
            .commit(&mut incremental)
            .unwrap();
        let after = incremental.clone();
        assert_eq!(
            stale.commit(&mut incremental),
            Err(WaterJarError::StaleAction)
        );
        assert_eq!(incremental, after);
        let vessel = incremental.fluid().get_store(incremental_bank).unwrap();
        assert_eq!(
            vessel.capacity(),
            Volume::from_microliters(count * 1_000_000)
        );
        assert_eq!(vessel.stored_volume(), WATER_JAR_CAPACITY);
        assert_eq!(vessel.contents().unwrap().temperature(), ROOM);
        assert_eq!(
            vessel.jar_body_mass(),
            Some(Mass::from_milligrams(count * 2_400_000))
        );
        assert_eq!(
            calculate_matter_accounting(&incremental).unwrap().total(),
            matter
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&incremental).unwrap(),
            water
        );
        assert_eq!(
            crate::core::state::validate_loaded_state(&registries, &incremental),
            Ok(())
        );
    }
    assert!(matches!(
        validate_water_jar_action(
            &registries,
            &incremental,
            WaterJarAction::Reduce(incremental_bank)
        ),
        Err(WaterJarError::NotStoneBank)
    ));
    validate_water_jar_action(
        &registries,
        &incremental,
        WaterJarAction::Pickup(incremental_bank),
    )
    .unwrap()
    .commit(&mut incremental)
    .unwrap();
    assert_eq!(
        incremental.logistics().carried_water_jar(),
        Some(incremental_bank)
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &incremental),
        Ok(())
    );
    let create = WaterJarAction::CreateBankFrom(ground);
    let stale = validate_water_jar_action(&registries, &state, create).unwrap();
    let bank = validate_water_jar_action(&registries, &state, create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let empty = state.clone();
    assert_eq!(stale.commit(&mut state), Err(WaterJarError::StaleAction));
    assert_eq!(state, empty);
    let vessel = state.fluid().get_store(bank).unwrap();
    assert!(vessel.is_stone_water_bank());
    assert_eq!(vessel.capacity(), STONE_WATER_BANK_CAPACITY);
    assert_eq!(vessel.stored_volume(), Volume::ZERO);
    assert_eq!(vessel.jar_body_mass(), Some(STONE_WATER_BANK_BODY_MASS));
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(bank)),
        Err(WaterJarError::StationaryBank)
    ));
    assert_eq!(state, empty);

    let _ = validate_transfer_fluid_between_local_stores(
        &registries,
        &state,
        source,
        bank,
        STONE_WATER_BANK_CAPACITY,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let full = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::ReduceTo(bank, ground)),
        Err(WaterJarError::BankReductionWouldOverflow)
    ));
    assert_eq!(state, full);
    assert!(matches!(
        validate_water_jar_action(
            &registries,
            &state,
            WaterJarAction::DismantleTo(bank, ground)
        ),
        Err(WaterJarError::JarNotEmpty)
    ));
    assert_eq!(state, full);
    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded.clone())
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    let mut wrong_capacity = encoded;
    wrong_capacity["state"]["systems"]["fluid"]["records"][bank.value().to_string()]["capacity"] =
        serde_json::json!(11_000_000);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(wrong_capacity)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    for _ in 0..10 {
        let _ = validate_transfer_fluid_between_local_stores(
            &registries,
            &state,
            bank,
            jar,
            WATER_JAR_CAPACITY,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let _ = validate_transfer_fluid_between_local_stores(
            &registries,
            &state,
            jar,
            source,
            WATER_JAR_CAPACITY,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
    }
    // Direct full-size assembly can contain a single 24 kg trace. Reduction
    // must split it, not require extension-specific trace boundaries.
    let mut reduced = state.clone();
    for count in (1..=9).rev() {
        validate_water_jar_action(
            &registries,
            &reduced,
            WaterJarAction::ReduceTo(bank, ground),
        )
        .unwrap()
        .commit(&mut reduced)
        .unwrap();
        let vessel = reduced.fluid().get_store(bank).unwrap();
        assert_eq!(
            vessel.capacity(),
            Volume::from_microliters(count * 1_000_000)
        );
        assert_eq!(
            vessel.jar_body_mass(),
            Some(Mass::from_milligrams(count * 2_400_000))
        );
        assert_eq!(
            crate::core::state::validate_loaded_state(&registries, &reduced),
            Ok(())
        );
    }
    for branch in [&mut state, &mut reduced] {
        validate_water_jar_action(
            &registries,
            branch,
            WaterJarAction::DismantleTo(bank, ground),
        )
        .unwrap()
        .commit(branch)
        .unwrap();
        assert!(branch.fluid().get_store(bank).is_none());
        assert_eq!(
            branch
                .inventory()
                .get_stockpile(ground)
                .unwrap()
                .get_mass(STONE_WATER_JAR_BODY),
            STONE_WATER_BANK_BODY_MASS
        );
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), matter);
        assert_eq!(calculate_fluid_volume_accounting(branch).unwrap(), water);
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(STONE_WATER_JAR_BODY),
        STONE_WATER_BANK_BODY_MASS
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn jar_body_can_round_trip_through_local_ground_without_pack_capacity() {
    let (registries, mut state, jar) = fixture();
    let pack = state.logistics().player().unwrap().carried_stockpile();
    let ground = crate::logistics::validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        WATER_JAR_BODY_MASS,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let capacity = state.inventory().get_stockpile(pack).unwrap().capacity();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        capacity,
        ROOM,
    )
    .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let before = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::Dismantle(jar)),
        Err(WaterJarError::InventoryCapacity)
    ));
    assert_eq!(state, before);
    let recover = WaterJarAction::DismantleTo(jar, ground);
    let stale = validate_water_jar_action(&registries, &state, recover).unwrap();
    validate_water_jar_action(&registries, &state, recover)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let recovered = state.clone();
    assert_eq!(stale.commit(&mut state), Err(WaterJarError::StaleAction));
    assert_eq!(state, recovered);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(WATER_JAR_BODY),
        WATER_JAR_BODY_MASS
    );
    relocate_player_for_test(&mut state, VoxelCoord::new(1, 0, 0));
    let remote = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::CreateFrom(ground)),
        Err(WaterJarError::NotLocalStockpile)
    ));
    assert_eq!(state, remote);
    relocate_player_for_test(&mut state, ORIGIN);
    let jar = validate_water_jar_action(&registries, &state, WaterJarAction::CreateFrom(ground))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(ground)
            .unwrap()
            .get_mass(WATER_JAR_BODY),
        Mass::ZERO
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(pack)
            .unwrap()
            .get_mass(WATER_JAR_BODY),
        Mass::ZERO
    );
    assert_eq!(
        state.fluid().get_store(jar).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
}

#[test]
fn full_load_reservation_blocks_pickup_even_when_empty() {
    let (registries, mut state, jar) = fixture();
    let pack = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(23_000_000),
        ROOM,
    )
    .unwrap();
    let before = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar)),
        Err(WaterJarError::InventoryCapacity)
    ));
    assert_eq!(before, state);
}

#[test]
fn stale_pickup_and_remote_jar_actions_do_not_mutate_state() {
    let (registries, mut state, jar) = fixture();
    let first =
        validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar)).unwrap();
    let stale =
        validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar)).unwrap();
    first.commit(&mut state).unwrap();
    let before = state.clone();
    assert_eq!(stale.commit(&mut state), Err(WaterJarError::StaleAction));
    assert_eq!(before, state);
    validate_water_jar_action(&registries, &state, WaterJarAction::Drop)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, VoxelCoord::new(1, 0, 0));
    let before = state.clone();
    assert!(matches!(
        validate_water_jar_action(&registries, &state, WaterJarAction::Dismantle(jar)),
        Err(WaterJarError::NotLocalJar)
    ));
    assert_eq!(before, state);
}

#[test]
fn filled_jar_remains_in_death_cache_and_loads_with_exact_custody() {
    let (registries, mut state, jar) = fixture();
    let source = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        WATER_JAR_CAPACITY,
        FLUID_WATER,
        WATER_JAR_CAPACITY,
        ROOM,
    )
    .unwrap();
    validate_place_fluid_store(&state, source, ORIGIN)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let volume = Volume::from_microliters(500_001);
    let _ = validate_transfer_fluid_between_local_stores(&registries, &state, source, jar, volume)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(saved.clone())
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    let mut duplicate = saved.clone();
    duplicate["state"]["systems"]["logistics"]["fluid_store_locations"][jar.value().to_string()] =
        serde_json::to_value(ORIGIN).unwrap();
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(duplicate)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut missing = saved.clone();
    missing["state"]["systems"]["logistics"]
        .as_object_mut()
        .unwrap()
        .remove("carried_water_jar")
        .unwrap();
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(missing).is_err());
    let mut altered = saved;
    altered["state"]["systems"]["fluid"]["records"][jar.value().to_string()]["capacity"] =
        serde_json::json!(1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(altered)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    relocate_player_for_test(&mut state, VoxelCoord::new(2, 0, 0));
    let p = *state.survival().player().unwrap();
    let rev = state.survival().revision();
    state.survival_state_mut().apply_player(
        rev,
        rev + 1,
        player_record(
            p.metabolic_energy(),
            p.hydration(),
            Vitality::ZERO,
            p.nutrition(),
            p.vitality_recovery_remainder(),
        ),
    );
    let matter = calculate_matter_accounting(&state).unwrap();
    let fluids = calculate_fluid_volume_accounting(&state).unwrap();
    let respawn = validate_respawn_player(&registries, &state)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(state.logistics().carried_water_jar(), None);
    assert_eq!(
        state.logistics().fluid_store_position(jar),
        Some(respawn.death_cache_position())
    );
    assert_eq!(
        state.fluid().get_store(jar).unwrap().stored_volume(),
        volume
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter.total()
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), fluids);
    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(encoded)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
}
