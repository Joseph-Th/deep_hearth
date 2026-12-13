//! Cooking uses finite heat, never rejuvenates spoiled food, and replays its admission.

use super::*;
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::{AppState, StateValidationError, apply_clock_advance};
use crate::core::time::SimulationTick;
use crate::energy::{validate_assemble_energy_store, validate_combust_fuel};
use crate::equipment::validate_assemble_equipment;
use crate::inventory::{
    MaterialLotSelection, STORAGE_AGE_PARTS_PER_TICK, add_solid_stockpile_for_test,
    deposit_lot_for_test,
};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope};
use crate::production::validate_start_process;
use crate::simulation::advance_tick;
use crate::survival::{FoodFreshness, assess_food_freshness};
use crate::thermal::{
    SensibleHeatingRequest, SensibleHeatingResolutionError, ThermalJobValidationError,
    resolve_sensible_heating_process,
};

#[test]
fn cooking_requires_fresh_food_and_persists_original_age_for_both_materials() {
    let registries = build_registries();
    for (material, process, input, output) in [
        (
            MATERIAL_WILD_TUBERS,
            PROCESS_COOK_TUBERS,
            FORM_FOOD,
            FORM_COOKED_FOOD,
        ),
        (
            MATERIAL_EDIBLE_FUNGI,
            PROCESS_COOK_FUNGI,
            FORM_FOOD,
            FORM_COOKED_FOOD,
        ),
        (
            MATERIAL_EDIBLE_FUNGI,
            PROCESS_COOK_TRIMMED_FUNGI,
            FORM_SORTED_FORAGE,
            FORM_COOKED_SORTED_FORAGE,
        ),
    ] {
        let raw = CommodityKey::new(material, input);
        let cooked = CommodityKey::new(material, output);
        let raw_food = registries.survival().get_food(raw).unwrap();
        let cooked_food = registries.survival().get_food(cooked).unwrap();
        assert_eq!(raw_food.shelf_life(), cooked_food.shelf_life());
        assert_eq!(raw_food.category(), cooked_food.category());
        let shelf = raw_food.shelf_life().value();
        let mut state = AppState::new();
        let source =
            add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(10_000_000)).unwrap();
        let destination =
            add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000)).unwrap();
        let room = Temperature::from_millikelvin(293_150);
        let mass = Mass::from_milligrams(200_000);
        let lot = deposit_lot_for_test(&registries, &mut state, source, raw, mass, room).unwrap();
        for (commodity, mass) in [
            (
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(3_500_000),
            ),
            (
                CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                Mass::from_milligrams(500_000),
            ),
            (
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                CAMPFIRE_FUEL_MASS,
            ),
        ] {
            deposit_lot_for_test(&registries, &mut state, source, commodity, mass, room).unwrap();
        }
        let slab =
            validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_COOKING_SLAB, source)
                .unwrap()
                .commit(&mut state)
                .unwrap();
        let hearth = validate_assemble_energy_store(
            &registries,
            &state,
            ENERGY_STONE_PIT_KILN_HEARTH,
            source,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        validate_combust_fuel(&registries, &state, hearth, source)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        apply_clock_advance(&mut state, SimulationTick::new(shelf - 1));
        let selection = [MaterialLotSelection::new(lot, mass)];
        let request = SensibleHeatingRequest::new(
            process,
            source,
            &selection,
            slab,
            hearth,
            Temperature::from_millikelvin(363_150),
        );
        let mut spoiled = state.clone();
        apply_clock_advance(&mut spoiled, SimulationTick::new(shelf));
        let before = spoiled.clone();
        assert_eq!(
            resolve_sensible_heating_process(&registries, &spoiled, request).unwrap_err(),
            SensibleHeatingResolutionError::FoodInputNotFresh
        );
        assert_eq!(spoiled, before);
        let total = calculate_matter_accounting(&state).unwrap().total();
        let resolution = resolve_sensible_heating_process(&registries, &state, request).unwrap();
        let energy = state.energy().get_store(hearth).unwrap().stored();
        let job = validate_start_process(
            &registries,
            &state,
            resolution.process_resolution(),
            source,
            destination,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        assert_eq!(
            state.energy().get_store(hearth).unwrap().stored(),
            energy.checked_sub(resolution.required_energy()).unwrap()
        );
        let _ = advance_tick(&registries, &mut state).unwrap();
        let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
        let mut restored = serde_json::from_value::<LoadedSaveEnvelope>(encoded.clone())
            .unwrap()
            .into_state(&registries)
            .unwrap();
        assert_eq!(restored, state);
        let mut forged = encoded;
        forged["state"]["systems"]["production"]["jobs"][job.value().to_string()]["resources"]["material_storage_history"]
            ["ambient_age_parts"] =
            serde_json::json!(u128::from(shelf) * STORAGE_AGE_PARTS_PER_TICK);
        assert_eq!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries),
            Err(LoadError::InvalidState(StateValidationError::ThermalJob(
                ThermalJobValidationError::FoodInputNotFresh { job }
            )))
        );
        let end = state.production().get_job(job).unwrap().completes_at();
        while state.tick() < end {
            let _ = advance_tick(&registries, &mut state).unwrap();
            let _ = advance_tick(&registries, &mut restored).unwrap();
        }
        assert_eq!(state, restored);
        let lot = state
            .inventory()
            .lot_ids_for_commodity(destination, cooked)
            .next()
            .unwrap();
        assert_eq!(state.inventory().get_lot(lot).unwrap().mass(), mass);
        assert!(matches!(
            assess_food_freshness(&registries, &state, lot),
            Ok(FoodFreshness::Spoiled { .. })
        ));
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    }
}
