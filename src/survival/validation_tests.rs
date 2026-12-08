//! Contract tests for persisted survival-state validation.

use super::*;
use crate::content::{FLUID_WATER, FORM_FOOD, MATERIAL_GRAIN, build_registries};
use crate::core::quantity::Temperature;
use crate::core::state::{AppState, StateValidationError};
use crate::fluid::add_fluid_store_with_contents_for_fixture;
use crate::inventory::{MaterialLotSelection, add_solid_stockpile_for_test, deposit_lot_for_test};
use crate::labor::PlayerWork;
use crate::material::CommodityKey;
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope};
use crate::registry::Registries;
use crate::simulation::advance_tick;
use crate::survival::{initialize_player_survival, validate_drink, validate_eat};

fn finish_pending_consumption(registries: &Registries, state: &mut AppState) {
    let completes_at = match state
        .player_work()
        .active()
        .unwrap_or_else(|| panic!("pending-consumption fixture has no active player work"))
    {
        PlayerWork::Eating { work } => work.completes_at(),
        PlayerWork::Drinking { work } => work.completes_at(),
        other @ (PlayerWork::SurfaceGathering { .. }
        | PlayerWork::TreeFelling { .. }
        | PlayerWork::BlockExcavation { .. }
        | PlayerWork::ManualProduction { .. }
        | PlayerWork::Mining { .. }
        | PlayerWork::ManualPower { .. }
        | PlayerWork::Prospecting { .. }
        | PlayerWork::Sleeping { .. }
        | PlayerWork::EquipmentMaintenance { .. }
        | PlayerWork::StorageEnclosureDismantling { .. }
        | PlayerWork::StructuralConstruction { .. }
        | PlayerWork::StructuralDismantling { .. }) => {
            panic!("pending-consumption fixture has wrong active work: {other:?}")
        }
    };
    while state.tick() < completes_at {
        let _ = advance_tick(registries, state)
            .unwrap_or_else(|error| panic!("pending-consumption fixture tick failed: {error}"));
    }
}

#[test]
fn trusted_intake_history_requires_reachable_meal_and_drink_admissions() {
    let registries = build_registries();
    let mut state = AppState::new();
    let origin = crate::spatial::VoxelCoord::new(0, 0, 0);
    let source = crate::player::validate_admit_player(&registries, &state, origin)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let direct = registries.survival().physiology().direct_consumption();
    let mass = direct.maximum_meal_mass();
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD),
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let volume = direct.maximum_drink_volume();
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        volume,
        FLUID_WATER,
        volume,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    crate::logistics::validate_place_fluid_store(&state, store, origin)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_eat(
        &registries,
        &state,
        source,
        &[MaterialLotSelection::new(lot, mass)],
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    finish_pending_consumption(&registries, &mut state);
    let _ = validate_drink(&registries, &state, store, volume)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    finish_pending_consumption(&registries, &mut state);
    let base = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(base.clone())
            .unwrap()
            .into_state(&registries),
        Ok(state.clone())
    );
    let revision = state.survival().revision();
    for (field, key, amount) in [
        (
            "consumed_matter",
            MATERIAL_GRAIN.value().to_string(),
            mass.milligrams() * revision + 1,
        ),
        (
            "consumed_fluids",
            FLUID_WATER.value().to_string(),
            volume.microliters() * revision + 1,
        ),
    ] {
        let mut forged = base.clone();
        forged["state"]["systems"]["survival"][field][key] = serde_json::json!(amount);
        assert_eq!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries),
            Err(LoadError::InvalidState(StateValidationError::Survival(
                SurvivalValidationError::ConsumptionHistoryExceedsRevisionBudget
            ))),
            "accepted impossible {field}"
        );
    }

    let mut combined = base;
    // A single survival revision after initialization cannot admit both a meal and a drink.
    combined["state"]["systems"]["survival"]["revision"] = serde_json::json!(2);
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(combined)
            .unwrap()
            .into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::ConsumptionHistoryExceedsRevisionBudget
        )))
    );
}

#[test]
fn load_requires_survival_revision_to_record_player_initialization() {
    let registries = build_registries();
    let mut state = AppState::new();
    let empty = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let mut forged_empty = empty.clone();
    forged_empty["state"]["systems"]["survival"]["revision"] = serde_json::json!(1);
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged_empty)
            .unwrap()
            .into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::InitializationRevisionMismatch
        )))
    );
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(empty)
            .unwrap()
            .into_state(&registries),
        Ok(state.clone())
    );

    crate::player::validate_admit_player(
        &registries,
        &state,
        crate::spatial::VoxelCoord::new(0, 0, 0),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let mut initialized = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(initialized.clone())
            .unwrap()
            .into_state(&registries),
        Ok(state)
    );
    initialized["state"]["systems"]["survival"]["revision"] = serde_json::json!(0);
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(initialized)
            .unwrap()
            .into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::InitializationRevisionMismatch
        )))
    );
}

#[test]
fn load_rejects_primary_player_reserves_above_their_authoritative_maxima() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("primary-reserve validation setup failed: {error}"));
    let physiology = registries.survival().physiology();
    let base = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("primary-reserve serialization failed: {error}"));

    let mut excessive_energy = base.clone();
    excessive_energy["state"]["systems"]["survival"]["player"]["metabolic_energy"] =
        serde_json::json!(physiology.maximum_metabolic_energy().nanojoules() + 1);
    let excessive_energy: LoadedSaveEnvelope = serde_json::from_value(excessive_energy)
        .unwrap_or_else(|error| panic!("excessive-energy decode failed: {error}"));
    assert_eq!(
        excessive_energy.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::EnergyExceedsMaximum
        )))
    );

    let mut excessive_hydration = base.clone();
    excessive_hydration["state"]["systems"]["survival"]["player"]["hydration"] =
        serde_json::json!(physiology.maximum_hydration().microliters() + 1);
    let excessive_hydration: LoadedSaveEnvelope = serde_json::from_value(excessive_hydration)
        .unwrap_or_else(|error| panic!("excessive-hydration decode failed: {error}"));
    assert_eq!(
        excessive_hydration.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::HydrationExceedsMaximum
        )))
    );

    let mut excessive_warmth = base.clone();
    excessive_warmth["state"]["systems"]["survival"]["player"]["thermal_comfort_ppm"] =
        serde_json::json!(crate::core::arithmetic::NORMALIZED_PARTS_PER_MILLION + 1);
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(excessive_warmth)
            .unwrap()
            .into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::ThermalComfortExceedsMaximum
        )))
    );

    let mut excessive_vitality = base;
    excessive_vitality["state"]["systems"]["survival"]["player"]["vitality"] =
        serde_json::json!(NUTRITION_PARTS_PER_MILLION + 1);
    let excessive_vitality: LoadedSaveEnvelope = serde_json::from_value(excessive_vitality)
        .unwrap_or_else(|error| panic!("excessive-vitality decode failed: {error}"));
    assert_eq!(
        excessive_vitality.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::VitalityExceedsMaximum
        )))
    );
}

#[test]
fn load_rejects_pending_eating_reusing_historical_terminal_accounting() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("pending-eating baseline survival setup failed: {error}"));
    let meal_mass = registries
        .survival()
        .physiology()
        .direct_consumption()
        .minimum_meal_mass();
    let stored_mass = meal_mass
        .checked_add(meal_mass)
        .unwrap_or_else(|| panic!("pending-eating baseline stockpile mass overflowed"));
    let stockpile = add_solid_stockpile_for_test(&mut state, stored_mass)
        .unwrap_or_else(|error| panic!("pending-eating baseline stockpile failed: {error}"));
    let food = deposit_lot_for_test(
        &registries,
        &mut state,
        stockpile,
        CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD),
        stored_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("pending-eating baseline food failed: {error}"));

    let _ = validate_eat(
        &registries,
        &state,
        stockpile,
        &[MaterialLotSelection::new(food, meal_mass)],
    )
    .unwrap_or_else(|error| panic!("historical eating validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("historical eating commit failed: {error}"));
    finish_pending_consumption(&registries, &mut state);

    let _ = validate_eat(
        &registries,
        &state,
        stockpile,
        &[MaterialLotSelection::new(food, meal_mass)],
    )
    .unwrap_or_else(|error| panic!("pending eating validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("pending eating commit failed: {error}"));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("pending-eating baseline serialization failed: {error}"));
    let baseline = &mut encoded["state"]["systems"]["survival"]["direct_consumption"]["pending"]["Eating"]
        ["consumed_before"][0]["total_before"];
    assert_eq!(baseline.as_u64(), Some(meal_mass.milligrams()));
    *baseline = serde_json::json!(0_u64);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("pending-eating baseline tamper decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::PendingEatingAccountingMismatch {
                material: MATERIAL_GRAIN,
            }
        )))
    );
}

#[test]
fn load_rejects_pending_drinking_reusing_historical_terminal_accounting() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("pending-drinking baseline survival setup failed: {error}"));
    let drink_volume = registries
        .survival()
        .physiology()
        .direct_consumption()
        .minimum_drink_volume();
    let stored_volume = drink_volume
        .checked_add(drink_volume)
        .unwrap_or_else(|| panic!("pending-drinking baseline volume overflowed"));
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        stored_volume,
        FLUID_WATER,
        stored_volume,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("pending-drinking baseline water failed: {error}"));

    let _ = validate_drink(&registries, &state, store, drink_volume)
        .unwrap_or_else(|error| panic!("historical drinking validation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("historical drinking commit failed: {error}"));
    finish_pending_consumption(&registries, &mut state);

    let _ = validate_drink(&registries, &state, store, drink_volume)
        .unwrap_or_else(|error| panic!("pending drinking validation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("pending drinking commit failed: {error}"));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("pending-drinking baseline serialization failed: {error}"));
    let baseline = &mut encoded["state"]["systems"]["survival"]["direct_consumption"]["pending"]["Drinking"]
        ["consumed_before"];
    assert_eq!(baseline.as_u64(), Some(drink_volume.microliters()));
    *baseline = serde_json::json!(0_u64);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("pending-drinking baseline tamper decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::PendingDrinkingAccountingMismatch { fluid: FLUID_WATER }
        )))
    );
}

#[test]
fn load_rejects_nutrition_reserve_above_normalized_maximum() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("nutrition validation setup failed: {error}"));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("nutrition validation serialization failed: {error}"));
    encoded["state"]["systems"]["survival"]["player"]["nutrition"]["grain"] =
        serde_json::json!(NUTRITION_PARTS_PER_MILLION + 1);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("nutrition validation decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::NutritionExceedsMaximum {
                category: FoodCategory::Grain,
                value: NUTRITION_PARTS_PER_MILLION + 1,
            }
        )))
    );
}

#[test]
fn load_rejects_fractional_recovery_carry_at_maximum_vitality() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap_or_else(|error| {
        panic!("maximum-vitality recovery validation setup failed: {error}")
    });
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("maximum-vitality recovery serialization failed: {error}"));
    encoded["state"]["systems"]["survival"]["player"]["vitality_recovery_remainder"] =
        serde_json::json!(1);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("maximum-vitality recovery decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::VitalityRecoveryRemainderAtMaximum { value: 1 }
        )))
    );
}

#[test]
fn load_rejects_vitality_recovery_remainder_outside_fractional_scale() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("recovery remainder validation setup failed: {error}"));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("recovery remainder serialization failed: {error}"));
    encoded["state"]["systems"]["survival"]["player"]["vitality_recovery_remainder"] =
        serde_json::json!(NUTRITION_PARTS_PER_MILLION);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("recovery remainder decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Survival(
            SurvivalValidationError::VitalityRecoveryRemainderOutOfRange {
                value: NUTRITION_PARTS_PER_MILLION,
            }
        )))
    );
}
