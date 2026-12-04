//! Familiar selected-stack/vessel direct-consumption contracts.

use super::*;
use crate::content::{FLUID_WATER, FORM_FOOD, MATERIAL_BERRIES, MATERIAL_GRAIN, build_registries};
use crate::core::quantity::{Energy, Mass, Temperature, Volume};
use crate::core::state::AppState;
use crate::fluid::add_fluid_store_with_contents_for_fixture;
use crate::inventory::{
    add_solid_stockpile_for_test, deposit_lot_for_test, project_material_stacks,
};
use crate::logistics::{
    PlayerFluidStoreAccessError, PlayerStockpileAccessError, validate_initialize_player_logistics,
    validate_place_fluid_store, validate_place_ground_stockpile,
};
use crate::material::CommodityKey;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;
use crate::survival::{
    FoodCategory, NutritionReserves, Vitality, initialize_player_survival, player_record,
};

fn set_player_reserves(state: &mut AppState, metabolic_energy: Energy, hydration: Volume) {
    let expected_revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        expected_revision,
        expected_revision + 1,
        player_record(
            metabolic_energy,
            hydration,
            Vitality::MAXIMUM,
            NutritionReserves::FULL,
            0,
        ),
    );
}

#[test]
fn final_subminimum_food_lot_is_edible_and_replays_through_stack_adapters() {
    use crate::core::quantity::AggregateMass;
    use crate::core::state::validate_loaded_state;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::player::validate_admit_player;

    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(0, 0, 0);
    validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..5 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }

    let minimum = registries
        .survival()
        .physiology()
        .direct_consumption()
        .minimum_meal_mass();
    let last_mass = minimum.checked_sub(Mass::from_milligrams(1)).unwrap();
    let source = add_solid_stockpile_for_test(&mut state, minimum).unwrap();
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        last_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_ground_stockpile(&state, source, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);
    let energy_before = state.survival().player().unwrap().metabolic_energy();
    let reachable_target = energy_before
        .checked_add(Energy::from_nanojoules(1))
        .unwrap();

    let lot_plan = validate_eat(
        &registries,
        &state,
        source,
        &[crate::inventory::MaterialLotSelection::new(lot, last_mass)],
    )
    .unwrap();
    let stack_plan =
        validate_eat_stack_to_metabolic_target(&registries, &state, &stack, reachable_target)
            .unwrap()
            .expect("selected-stack target must accept the same finite remainder");
    let default_plan = validate_eat_stack_to_full(&registries, &state, &stack)
        .unwrap()
        .expect("default food use must not strand an edible remainder");

    let mut lot_state = state.clone();
    let mut default_state = state.clone();
    let outcome = stack_plan.commit(&mut state).unwrap();
    assert_eq!(outcome, lot_plan.commit(&mut lot_state).unwrap());
    assert_eq!(outcome, default_plan.commit(&mut default_state).unwrap());
    assert_eq!(state, lot_state);
    assert_eq!(state, default_state);
    assert_eq!(outcome.total_mass(), last_mass);
    assert!(state.inventory().get_lot(lot).is_none());
    assert_eq!(
        state.survival().consumed_mass(MATERIAL_BERRIES),
        AggregateMass::from_mass(last_mass)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < outcome.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
        let _ = advance_tick(&registries, &mut replay).unwrap();
        assert_eq!(state, replay);
    }
    assert!(state.survival().player().unwrap().metabolic_energy() > energy_before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn partial_subminimum_food_slice_from_a_larger_lot_remains_rejected() {
    use crate::inventory::MaterialLotSelection;
    use crate::player::validate_admit_player;

    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(0, 0, 0);
    validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let minimum = registries
        .survival()
        .physiology()
        .direct_consumption()
        .minimum_meal_mass();
    let portion = minimum.checked_sub(Mass::from_milligrams(1)).unwrap();
    let source = add_solid_stockpile_for_test(&mut state, minimum).unwrap();
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        minimum,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_ground_stockpile(&state, source, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let before = state.clone();
    assert_eq!(
        validate_eat(
            &registries,
            &state,
            source,
            &[MaterialLotSelection::new(lot, portion)],
        )
        .err(),
        Some(EatError::MealMassBelowIntakeMinimum {
            mass: portion,
            minimum,
        })
    );
    assert_eq!(state, before);
}

#[test]
fn visible_stack_meal_composes_multiple_food_categories_without_lot_ids() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("stack meal survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    set_player_reserves(&mut state, Energy::ZERO, physiology.maximum_hydration());
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(500_000))
        .unwrap_or_else(|error| panic!("stack meal stockpile failed: {error}"));
    for material in [MATERIAL_BERRIES, MATERIAL_GRAIN] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            source,
            CommodityKey::new(material, FORM_FOOD),
            Mass::from_milligrams(100_000),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("stack meal food fixture failed: {error}"));
    }
    let stacks = project_material_stacks(&registries, &state, source)
        .unwrap_or_else(|error| panic!("stack meal projection failed: {error}"));
    assert_eq!(stacks.len(), 2);
    for stack in &stacks {
        assert!(matches!(
            assess_food_stack_freshness(&registries, &state, stack),
            Ok(FoodFreshness::Fresh { .. })
        ));
    }
    let portion_mass = Mass::from_milligrams(10_000);
    let portions = stacks
        .iter()
        .map(|stack| FoodStackPortion::new(stack, portion_mass))
        .collect::<Vec<_>>();
    let outcome = validate_eat_stack_portions(&registries, &state, &portions)
        .unwrap_or_else(|error| panic!("stack meal validation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stack meal commit failed: {error}"));
    assert_eq!(outcome.total_mass(), Mass::from_milligrams(20_000));
    assert_eq!(outcome.portions().len(), 2);
}

#[test]
fn repeated_visible_stack_portions_coalesce_without_overdrawing_one_physical_lot() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    set_player_reserves(
        &mut state,
        Energy::ZERO,
        registries.survival().physiology().maximum_hydration(),
    );
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(50_000)).unwrap();
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(50_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);
    let before_rejection = state.clone();
    assert!(matches!(
        validate_eat_stack_portions(
            &registries,
            &state,
            &[
                FoodStackPortion::new(&stack, Mass::from_milligrams(30_000)),
                FoodStackPortion::new(&stack, Mass::from_milligrams(30_000)),
            ],
        ),
        Err(EatStackPortionsError::Stack {
            portion: 1,
            error: crate::inventory::MaterialStackProjectionError::MassExceedsStack {
                available,
                requested,
            },
        }) if available == Mass::from_milligrams(50_000)
            && requested == Mass::from_milligrams(60_000)
    ));
    assert_eq!(state, before_rejection);

    let independently_projected_copy = stack.clone();
    let outcome = validate_eat_stack_portions(
        &registries,
        &state,
        &[
            FoodStackPortion::new(&stack, Mass::from_milligrams(15_000)),
            FoodStackPortion::new(&independently_projected_copy, Mass::from_milligrams(20_000)),
        ],
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(outcome.total_mass(), Mass::from_milligrams(35_000));
    assert_eq!(outcome.portions().len(), 1);
    assert_eq!(outcome.portions()[0].lot(), lot);
    assert_eq!(
        state.inventory().get_lot(lot).map(|lot| lot.mass()),
        Some(Mass::from_milligrams(15_000))
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .stored_mass(),
        Mass::from_milligrams(15_000)
    );
}

#[test]
fn full_metabolic_reserves_do_not_block_a_needed_dietary_serving() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let physiology = registries.survival().physiology();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record(
            physiology.maximum_metabolic_energy(),
            physiology.maximum_hydration(),
            Vitality::MAXIMUM,
            NutritionReserves::from_parts_per_million(1_000_000, 500_000, 1_000_000),
            0,
        ),
    );
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(700_000)).unwrap();
    let berries = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stacks = project_material_stacks(&registries, &state, source).unwrap();
    let berry_stack = stacks
        .iter()
        .find(|stack| stack.commodity().material() == MATERIAL_BERRIES)
        .unwrap();
    let grain_stack = stacks
        .iter()
        .find(|stack| stack.commodity().material() == MATERIAL_GRAIN)
        .unwrap();
    assert!(
        validate_eat_stack_to_full(&registries, &state, grain_stack)
            .unwrap()
            .is_none()
    );
    assert!(
        validate_eat_stack_to_metabolic_target(
            &registries,
            &state,
            berry_stack,
            physiology.maximum_metabolic_energy(),
        )
        .unwrap()
        .is_none()
    );

    let stack_meal = validate_eat_stack_to_full(&registries, &state, berry_stack)
        .unwrap()
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let nutrition = physiology.nutrition();
    let decay = nutrition.decay_ppm_per_tick();
    let full_reserve_mass = nutrition.full_reserve_food_mass().milligrams();
    let duration = physiology
        .direct_consumption()
        .meal_duration(stack_meal.total_mass())
        .unwrap()
        .value();
    let target_gain = 500_000 + u64::from(decay) * (duration - 1);
    let expected_refill =
        Mass::from_milligrams((target_gain * full_reserve_mass).div_ceil(1_000_000));
    assert_eq!(stack_meal.total_mass(), expected_refill);
    assert_eq!(
        state.inventory().get_lot(berries).map(|lot| lot.mass()),
        Some(
            Mass::from_milligrams(500_000)
                .checked_sub(expected_refill)
                .unwrap()
        )
    );
    assert!(u64::from(stack_meal.nutrition_offered().get(FoodCategory::Fruit)) >= target_gain);
    while state.tick() < stack_meal.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    let player = state.survival().player().unwrap();
    assert_eq!(
        player.metabolic_energy(),
        physiology.maximum_metabolic_energy()
    );
    // Intake caps before the same tick's dietary decay, so this is the
    // highest reserve a completed meal can leave in ordinary play.
    assert_eq!(
        player.nutrition().get(FoodCategory::Fruit),
        1_000_000 - decay
    );
    let remaining = project_material_stacks(&registries, &state, source).unwrap();
    let berries = remaining
        .iter()
        .find(|stack| stack.commodity().material() == MATERIAL_BERRIES)
        .unwrap();
    let before = state.clone();
    assert!(
        validate_eat_stack_to_full(&registries, &state, berries)
            .unwrap()
            .is_none()
    );
    assert_eq!(state, before);
}

/// Generated physical-custody setup shared by the locomotion/consumption boundary tests.
/// Leave one 20 Hz sample before the slow boundary, so the test selects the
/// exact movement input while physiology settles normally.
fn generated_consumption_player_before_boundary_input() -> (
    crate::registry::Registries,
    AppState,
    crate::inventory::MaterialLotId,
    crate::fluid::FluidStoreId,
    VoxelCoord,
) {
    use crate::content::BLOCK_STATE_STONE;
    use crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use crate::player::validate_admit_player;
    use crate::simulation::advance_control_tick;
    use crate::world::{
        ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let floor = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(8, y, 8))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let position = VoxelCoord::new(8, floor + 1, 8);
    let carried = validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(300_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let water = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(500_000),
        FLUID_WATER,
        Volume::from_microliters(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_fluid_store(&state, water, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK - 1 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    (registries, state, lot, water, position)
}

#[test]
fn visible_stack_meals_provision_unsettled_walk_energy() {
    use crate::core::state::validate_loaded_state;
    use crate::logistics::{HorizontalControlInput, PlayerControlInput, relocate_player_for_test};
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::simulation::{advance_control_tick, advance_control_tick_with_input};

    let (registries, mut state, _lot, water, position) =
        generated_consumption_player_before_boundary_input();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    // The boundary's final movement sample incurs a real exertion debt
    // after the slow physiology settlement. It cannot admit an exclusive
    // meal or drink while the body still has momentum.
    let walk = PlayerControlInput::new(HorizontalControlInput::new(1_000_000, 0).unwrap());
    let _ = advance_control_tick_with_input(&registries, &mut state, walk).unwrap();
    assert!(state.control_tick().is_simulation_boundary());
    let pending_energy = state
        .logistics()
        .player()
        .unwrap()
        .locomotion_exertion()
        .pending()
        .energy_cost_per_tick();
    assert!(!pending_energy.is_zero());
    let physiology = registries.survival().physiology();
    set_player_reserves(
        &mut state,
        physiology
            .maximum_metabolic_energy()
            .checked_sub(Energy::from_nanojoules(100_000_000_000))
            .unwrap(),
        physiology
            .maximum_hydration()
            .checked_sub(Volume::from_microliters(300_000))
            .unwrap(),
    );
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let moving = state.clone();
    assert_eq!(
        validate_eat_stack_to_metabolic_target(
            &registries,
            &state,
            &stack,
            physiology.maximum_metabolic_energy(),
        )
        .err(),
        Some(EatStackToTargetError::Eat(EatError::PlayerMoving)),
    );
    assert_eq!(
        validate_drink_store_to_full(&registries, &state, water).err(),
        Some(DrinkStoreToTargetError::Drink(DrinkError::PlayerMoving)),
    );
    assert_eq!(state, moving, "rejected input cannot consume food or water");

    // Focused owner setup stops the already-paid movement without erasing
    // its still-unsettled exertion. The meal planner must now recognize
    // that debt even when the displayed reserve itself is full.
    relocate_player_for_test(&mut state, position);
    set_player_reserves(
        &mut state,
        physiology.maximum_metabolic_energy(),
        physiology.maximum_hydration(),
    );
    assert_eq!(
        state
            .logistics()
            .player()
            .unwrap()
            .locomotion_exertion()
            .pending()
            .energy_cost_per_tick(),
        pending_energy
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let stack_meal = validate_eat_stack_to_metabolic_target(
        &registries,
        &state,
        &stack,
        physiology.maximum_metabolic_energy(),
    )
    .unwrap()
    .expect("the displayed stack recognizes pending walk energy")
    .commit(&mut state)
    .unwrap();
    assert!(!stack_meal.total_mass().is_zero());

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < stack_meal.completes_at() {
        assert_eq!(
            advance_control_tick(&registries, &mut state).unwrap(),
            advance_control_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn direct_consumption_targets_cover_movement_debt_beyond_empty_reserves() {
    use crate::logistics::{PlayerControlInput, relocate_player_for_test};
    use crate::simulation::{advance_control_tick, advance_control_tick_with_input};

    let (registries, mut state, _, water, position) =
        generated_consumption_player_before_boundary_input();
    let _ = advance_control_tick_with_input(
        &registries,
        &mut state,
        PlayerControlInput::NEUTRAL.with_jump(true),
    )
    .unwrap();
    relocate_player_for_test(&mut state, position);
    let pending = state
        .logistics()
        .player()
        .unwrap()
        .locomotion_exertion()
        .pending();
    assert!(!pending.energy_cost_per_tick().is_zero());
    assert!(!pending.hydration_loss_per_tick().is_zero());
    set_player_reserves(&mut state, Energy::ZERO, Volume::ZERO);

    let physiology = registries.survival().physiology();
    let food = registries
        .survival()
        .get_food(CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD))
        .unwrap();
    let serving = physiology.direct_consumption().minimum_meal_mass();
    let target_energy = food.dietary_energy_for_mass(serving.checked_add(serving).unwrap());
    let target_hydration = physiology
        .direct_consumption()
        .minimum_drink_volume()
        .checked_add(Volume::from_microliters(10_000))
        .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let mut drinking_state = state.clone();
    let meal = validate_eat_stack_to_metabolic_target(&registries, &state, &stack, target_energy)
        .unwrap()
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let drink = validate_drink_store_to_hydration_target(
        &registries,
        &drinking_state,
        water,
        target_hydration,
    )
    .unwrap()
    .unwrap()
    .commit(&mut drinking_state)
    .unwrap();
    while state.tick() < meal.completes_at() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    while drinking_state.tick() < drink.completes_at() {
        let _ = advance_control_tick(&registries, &mut drinking_state).unwrap();
    }
    let energy_after = state.survival().player().unwrap().metabolic_energy();
    let hydration_after = drinking_state.survival().player().unwrap().hydration();
    assert_eq!(
        (
            energy_after >= target_energy,
            hydration_after >= target_hydration
        ),
        (true, true),
        "meal {energy_after:?} versus {target_energy:?}; drink {hydration_after:?} versus {target_hydration:?}"
    );
}

#[test]
fn airborne_player_cannot_start_eating_or_drinking_work() {
    use crate::core::state::validate_loaded_state;
    use crate::logistics::{PlayerControlInput, player_body_is_grounded};
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::simulation::advance_control_tick_with_input;

    let (registries, mut state, _lot, water, _) =
        generated_consumption_player_before_boundary_input();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let _ = advance_control_tick_with_input(
        &registries,
        &mut state,
        PlayerControlInput::NEUTRAL.with_jump(true),
    )
    .unwrap();
    assert!(state.control_tick().is_simulation_boundary());
    assert!(!player_body_is_grounded(&registries, &state));
    let physiology = registries.survival().physiology();
    set_player_reserves(
        &mut state,
        physiology
            .maximum_metabolic_energy()
            .checked_sub(Energy::from_nanojoules(100_000_000_000))
            .unwrap(),
        physiology
            .maximum_hydration()
            .checked_sub(Volume::from_microliters(300_000))
            .unwrap(),
    );
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let before = state.clone();
    assert_eq!(
        validate_eat_stack_to_metabolic_target(
            &registries,
            &state,
            &stack,
            physiology.maximum_metabolic_energy(),
        )
        .err(),
        Some(EatStackToTargetError::Eat(EatError::PlayerAirborne)),
    );
    assert_eq!(
        validate_drink_store_to_full(&registries, &state, water).err(),
        Some(DrinkStoreToTargetError::Drink(DrinkError::PlayerAirborne)),
    );
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
}

#[test]
fn projected_food_stack_use_consumes_only_the_selected_physical_cohort() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("projected-stack survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("projected-stack depletion tick failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(2_000_000))
        .unwrap_or_else(|error| panic!("projected-stack stockpile failed: {error}"));
    let commodity = CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD);
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        Mass::from_milligrams(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("projected-stack first cohort failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("projected-stack age separation tick failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        commodity,
        Mass::from_milligrams(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("projected-stack second cohort failed: {error}"));
    let stacks = project_material_stacks(&registries, &state, source)
        .unwrap_or_else(|error| panic!("projected-stack projection failed: {error}"));
    assert_eq!(stacks.len(), 2);
    let fresh = stacks
        .iter()
        .min_by_key(|stack| stack.ambient_storage_age_parts())
        .unwrap_or_else(|| panic!("projected-stack fresh cohort disappeared"));
    let old = stacks
        .iter()
        .max_by_key(|stack| stack.ambient_storage_age_parts())
        .unwrap_or_else(|| panic!("projected-stack old cohort disappeared"));
    let old_mass = old.mass();
    let fresh_before = fresh.mass();

    let validated = validate_eat_stack_to_full(&registries, &state, fresh)
        .unwrap_or_else(|error| panic!("projected-stack eating failed: {error}"))
        .unwrap_or_else(|| panic!("projected-stack depleted player unexpectedly needs no meal"));
    let eaten = validated
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("projected-stack eating commit failed: {error}"))
        .total_mass();
    let remaining = project_material_stacks(&registries, &state, source)
        .unwrap_or_else(|error| panic!("projected-stack remaining projection failed: {error}"));
    let remaining_old = remaining
        .iter()
        .max_by_key(|stack| stack.ambient_storage_age_parts())
        .unwrap_or_else(|| panic!("projected-stack old cohort vanished"));
    let remaining_fresh = remaining
        .iter()
        .min_by_key(|stack| stack.ambient_storage_age_parts())
        .unwrap_or_else(|| panic!("projected-stack fresh cohort vanished"));
    assert_eq!(remaining_old.mass(), old_mass);
    assert_eq!(
        remaining_fresh.mass(),
        fresh_before
            .checked_sub(eaten)
            .unwrap_or_else(|| panic!("projected-stack meal exceeded fresh cohort"))
    );
}

#[test]
fn projected_food_stack_use_rejects_stale_inventory_revision_without_mutation() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("stale projected-stack survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("stale projected-stack depletion tick failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("stale projected-stack stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("stale projected-stack food failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap_or_else(|error| panic!("stale projected-stack projection failed: {error}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("stale projected-stack projection was empty"));

    let _unrelated = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("stale projected-stack revision mutation failed: {error}"));
    let before = state.clone();

    assert!(matches!(
        assess_food_stack_freshness(&registries, &state, &stack),
        Err(FoodStackFreshnessError::Stack(
            crate::inventory::MaterialStackProjectionError::StaleInventoryRevision { .. }
        ))
    ));

    assert!(matches!(
        validate_eat_stack_to_full(&registries, &state, &stack),
        Err(EatStackToTargetError::Stack(
            crate::inventory::MaterialStackProjectionError::StaleInventoryRevision { .. }
        ))
    ));
    assert_eq!(state, before);

    // Even with no remaining metabolic or dietary need, an old selection
    // must not be accepted as a current no-op.
    let physiology = registries.survival().physiology();
    set_player_reserves(
        &mut state,
        physiology.maximum_metabolic_energy(),
        physiology.maximum_hydration(),
    );
    let full_before = state.clone();
    assert!(matches!(
        validate_eat_stack_to_full(&registries, &state, &stack),
        Err(EatStackToTargetError::Stack(
            crate::inventory::MaterialStackProjectionError::StaleInventoryRevision { .. }
        ))
    ));
    assert_eq!(state, full_before);
}

#[test]
fn selected_food_stack_default_use_fills_toward_full_without_manual_mass_entry() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("selected-stack survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("selected-stack depletion tick failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(200_000))
        .unwrap_or_else(|error| panic!("selected-stack stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("selected-stack food failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);
    let validated = validate_eat_stack_to_full(&registries, &state, &stack)
        .unwrap_or_else(|error| panic!("selected-stack eating validation failed: {error}"))
        .unwrap_or_else(|| panic!("one depletion tick should require a meal"));
    let outcome = validated
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("selected-stack eating commit failed: {error}"));

    assert_eq!(
        outcome.total_mass(),
        registries
            .survival()
            .physiology()
            .direct_consumption()
            .minimum_meal_mass()
    );
}

#[test]
fn default_meal_replenishes_diet_when_calories_are_only_slightly_low() {
    let registries = build_registries();
    let mut initial = AppState::new();
    initialize_player_survival(&registries, &mut initial)
        .unwrap_or_else(|error| panic!("combined-reserve survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    let energy = physiology
        .maximum_metabolic_energy()
        .checked_sub(Energy::from_nanojoules(333_000_000_000))
        .unwrap_or_else(|| panic!("combined-reserve energy fixture underflowed"));
    let revision = initial.survival().revision();
    initial.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record(
            energy,
            physiology.maximum_hydration(),
            Vitality::MAXIMUM,
            NutritionReserves::from_parts_per_million(1_000_000, 500_000, 1_000_000),
            0,
        ),
    );
    let source = add_solid_stockpile_for_test(&mut initial, Mass::from_milligrams(500_000))
        .unwrap_or_else(|error| panic!("combined-reserve stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut initial,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("combined-reserve deposit failed: {error}"));
    let stack = project_material_stacks(&registries, &initial, source)
        .unwrap_or_else(|error| panic!("combined-reserve projection failed: {error}"))
        .remove(0);
    let initial_refill = Mass::from_milligrams(250_000);

    let mut calorie_state = initial.clone();
    let calorie_outcome = validate_eat_stack_to_metabolic_target(
        &registries,
        &calorie_state,
        &stack,
        physiology.maximum_metabolic_energy(),
    )
    .unwrap_or_else(|error| panic!("calorie target failed: {error}"))
    .unwrap_or_else(|| panic!("calorie deficit needs a meal"))
    .commit(&mut calorie_state)
    .unwrap_or_else(|error| panic!("calorie meal commit failed: {error}"));
    assert!(calorie_outcome.total_mass() < initial_refill);

    let mut stack_state = initial;
    let stack_outcome = validate_eat_stack_to_full(&registries, &stack_state, &stack)
        .unwrap_or_else(|error| panic!("stack default meal failed: {error}"))
        .unwrap_or_else(|| panic!("combined reserves need a meal"))
        .commit(&mut stack_state)
        .unwrap_or_else(|error| panic!("stack default meal commit failed: {error}"));
    assert!(stack_outcome.total_mass() > initial_refill);
    while stack_state.tick() < stack_outcome.completes_at() {
        let _ = advance_tick(&registries, &mut stack_state)
            .unwrap_or_else(|error| panic!("stack meal completion failed: {error}"));
    }
    let player = stack_state.survival().player().unwrap();
    assert_eq!(
        player.metabolic_energy(),
        physiology.maximum_metabolic_energy()
    );
    assert_eq!(
        player.nutrition().get(FoodCategory::Fruit),
        1_000_000 - physiology.nutrition().decay_ppm_per_tick()
    );
}

#[test]
fn selected_food_stack_default_use_makes_partial_progress_when_full_is_unreachable() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("partial-stack survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    set_player_reserves(&mut state, Energy::ZERO, physiology.maximum_hydration());
    let available = Mass::from_milligrams(500_000);
    let source = add_solid_stockpile_for_test(&mut state, available)
        .unwrap_or_else(|error| panic!("partial-stack stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        available,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("partial-stack food failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);

    assert!(matches!(
        validate_eat_stack_to_metabolic_target(
            &registries,
            &state,
            &stack,
            physiology.maximum_metabolic_energy(),
        ),
        Err(EatStackToTargetError::Projection(
            MealMetabolicProjectionError::TargetUnreachableWithinIntakeLimit { .. }
        ))
    ));
    let validated = validate_eat_stack_to_full(&registries, &state, &stack)
        .unwrap_or_else(|error| panic!("partial-stack default eating failed: {error}"))
        .unwrap_or_else(|| panic!("empty reserves require a meal"));
    let outcome = validated
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("partial-stack eating commit failed: {error}"));

    assert_eq!(outcome.total_mass(), available);
}

#[test]
fn selected_food_stack_default_use_consumes_available_legal_portion_when_refill_needs_more() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("short-stack survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    let metabolic_energy = physiology
        .maximum_metabolic_energy()
        .checked_sub(Energy::from_nanojoules(500_000_000_000_000))
        .unwrap_or_else(|| panic!("short-stack reserve fixture underflowed"));
    set_player_reserves(&mut state, metabolic_energy, physiology.maximum_hydration());
    let available = Mass::from_milligrams(100_000);
    let source = add_solid_stockpile_for_test(&mut state, available)
        .unwrap_or_else(|error| panic!("short-stack stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        available,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("short-stack food failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);

    assert!(matches!(
        validate_eat_stack_to_metabolic_target(
            &registries,
            &state,
            &stack,
            physiology.maximum_metabolic_energy(),
        ),
        Err(EatStackToTargetError::InsufficientStackMass {
            available: found,
            ..
        }) if found == available
    ));
    let outcome = validate_eat_stack_to_full(&registries, &state, &stack)
        .unwrap_or_else(|error| panic!("short-stack default eating failed: {error}"))
        .unwrap_or_else(|| panic!("partial reserve requires a meal"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("short-stack eating commit failed: {error}"));

    assert_eq!(outcome.total_mass(), available);
}

#[test]
fn selected_water_store_default_use_makes_partial_progress_when_full_is_unreachable() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("partial-vessel survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    set_player_reserves(
        &mut state,
        physiology.maximum_metabolic_energy(),
        Volume::ZERO,
    );
    let available = Volume::from_microliters(500_000);
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        available,
        FLUID_WATER,
        available,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("partial-vessel water fixture failed: {error}"));

    assert!(matches!(
        validate_drink_store_to_hydration_target(
            &registries,
            &state,
            store,
            physiology.maximum_hydration(),
        ),
        Err(DrinkStoreToTargetError::Projection(
            DrinkHydrationProjectionError::TargetUnreachableWithinIntakeLimit { .. }
        ))
    ));
    let validated = validate_drink_store_to_full(&registries, &state, store)
        .unwrap_or_else(|error| panic!("partial-vessel default drinking failed: {error}"))
        .unwrap_or_else(|| panic!("empty hydration requires a drink"));
    let outcome = validated
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("partial-vessel drinking commit failed: {error}"));

    assert_eq!(outcome.volume(), available);
}

#[test]
fn selected_water_store_default_use_consumes_one_maximum_serving_when_refill_needs_more() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("short-vessel survival setup failed: {error}"));
    let physiology = registries.survival().physiology();
    let hydration = Volume::from_microliters(3_000_000);
    set_player_reserves(&mut state, physiology.maximum_metabolic_energy(), hydration);
    let available = physiology.direct_consumption().maximum_drink_volume();
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        available,
        FLUID_WATER,
        available,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("short-vessel water fixture failed: {error}"));

    assert!(matches!(
        validate_drink_store_to_hydration_target(
            &registries,
            &state,
            store,
            physiology.maximum_hydration(),
        ),
        Err(DrinkStoreToTargetError::Projection(
            DrinkHydrationProjectionError::TargetUnreachableWithinIntakeLimit {
                maximum_drink_volume,
            }
        )) if maximum_drink_volume == available
    ));
    let outcome = validate_drink_store_to_full(&registries, &state, store)
        .unwrap_or_else(|error| panic!("short-vessel default drinking failed: {error}"))
        .unwrap_or_else(|| panic!("partial hydration requires a drink"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("short-vessel drinking commit failed: {error}"));

    assert_eq!(outcome.volume(), available);
}

#[test]
fn selected_water_store_default_use_fills_toward_full_without_manual_volume_entry() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("selected-vessel survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("selected-vessel depletion tick failed: {error}"));
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(500_000),
        FLUID_WATER,
        Volume::from_microliters(250_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("selected-vessel water fixture failed: {error}"));
    let validated = validate_drink_store_to_full(&registries, &state, store)
        .unwrap_or_else(|error| panic!("selected-vessel drink validation failed: {error}"))
        .unwrap_or_else(|| panic!("one depletion tick should require a drink"));
    let outcome = validated
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("selected-vessel drink commit failed: {error}"));

    assert_eq!(
        outcome.volume(),
        registries
            .survival()
            .physiology()
            .direct_consumption()
            .minimum_drink_volume()
    );
}

#[test]
fn selected_stack_default_use_is_a_noop_when_already_full() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("selected-stack noop survival setup failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000))
        .unwrap_or_else(|error| panic!("selected-stack noop stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("selected-stack noop food failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);
    let before = state.clone();

    assert!(
        validate_eat_stack_to_full(&registries, &state, &stack)
            .unwrap_or_else(|error| panic!("selected-stack noop validation failed: {error}"))
            .is_none()
    );
    assert_eq!(state, before);
}

#[test]
fn dead_player_full_reserve_use_rejects_before_reporting_no_meal_or_drink_needed() {
    use crate::core::state::validate_loaded_state;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::player::validate_admit_player;
    use crate::survival::player_record_with_thermal_comfort;

    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(0, 0, 0);
    let carried = validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let water = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(500_000),
        FLUID_WATER,
        Volume::from_microliters(500_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_fluid_store(&state, water, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let remote = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000)).unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        remote,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_ground_stockpile(&state, remote, VoxelCoord::new(1, 0, 0))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let remote_stack = project_material_stacks(&registries, &state, remote)
        .unwrap()
        .remove(0);
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap()
        .remove(0);
    let player = state.survival().player().copied().unwrap();
    let physiology = registries.survival().physiology();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            physiology.maximum_metabolic_energy(),
            physiology.maximum_hydration(),
            Vitality::ZERO,
            NutritionReserves::FULL,
            player.vitality_recovery_remainder(),
            player.thermal_comfort_ppm(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
    for candidate in [&state, &replay] {
        for selected in [&stack, &remote_stack] {
            assert_eq!(
                validate_eat_stack_portions(
                    &registries,
                    candidate,
                    &[FoodStackPortion::new(
                        selected,
                        Mass::from_milligrams(200_000)
                    )],
                )
                .err(),
                Some(EatStackPortionsError::Eat(EatError::PlayerDead)),
            );
        }
        assert_eq!(
            validate_eat_stack_to_full(&registries, candidate, &stack).err(),
            Some(EatStackToTargetError::Eat(EatError::PlayerDead)),
        );
        assert_eq!(
            validate_eat_stack_to_metabolic_target(
                &registries,
                candidate,
                &stack,
                physiology.maximum_metabolic_energy(),
            )
            .err(),
            Some(EatStackToTargetError::Eat(EatError::PlayerDead)),
        );
        assert_eq!(
            validate_drink_store_to_full(&registries, candidate, water).err(),
            Some(DrinkStoreToTargetError::Drink(DrinkError::PlayerDead)),
        );
        assert_eq!(
            validate_drink_store_to_hydration_target(
                &registries,
                candidate,
                water,
                physiology.maximum_hydration(),
            )
            .err(),
            Some(DrinkStoreToTargetError::Drink(DrinkError::PlayerDead)),
        );
    }
    assert_eq!(
        state, before,
        "rejected use must not change physical custody"
    );
}

#[test]
fn selected_food_stack_default_use_preserves_canonical_temperature_rejection() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("hot-food survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("hot-food depletion tick failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000))
        .unwrap_or_else(|error| panic!("hot-food stockpile failed: {error}"));
    let temperature = Temperature::from_millikelvin(340_000);
    let lot = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        temperature,
    )
    .unwrap_or_else(|error| panic!("hot-food lot failed: {error}"));
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);

    assert!(matches!(
        validate_eat_stack_to_full(&registries, &state, &stack),
        Err(EatStackToTargetError::Eat(
            EatError::TemperatureOutsideConsumptionRange {
                lot: rejected,
                temperature: found,
                ..
            }
        )) if rejected == lot && found == temperature
    ));
}

#[test]
fn selected_water_store_default_use_preserves_canonical_temperature_rejection() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("hot-water survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("hot-water depletion tick failed: {error}"));
    let temperature = Temperature::from_millikelvin(340_000);
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(500_000),
        FLUID_WATER,
        Volume::from_microliters(250_000),
        temperature,
    )
    .unwrap_or_else(|error| panic!("hot-water fixture failed: {error}"));

    assert!(matches!(
        validate_drink_store_to_full(&registries, &state, store),
        Err(DrinkStoreToTargetError::Drink(
            DrinkError::TemperatureOutsideConsumptionRange {
                store: rejected,
                temperature: found,
                ..
            }
        )) if rejected == store && found == temperature
    ));
}

#[test]
fn selected_food_stack_rejects_remote_source_before_disclosing_stack_mass() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote selected-stack survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote selected-stack depletion tick failed: {error}"));
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote selected-stack logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote selected-stack logistics commit failed: {error}"));
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote selected-stack stockpile failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(1),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("remote selected-stack food failed: {error}"));
    let source_position = VoxelCoord::new(1, 0, 0);
    validate_place_ground_stockpile(&state, source, source_position)
        .unwrap_or_else(|error| panic!("remote selected-stack placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote selected-stack placement commit failed: {error}"));
    let before = state.clone();
    let stack = project_material_stacks(&registries, &state, source)
        .unwrap()
        .remove(0);

    assert_eq!(
        validate_eat_stack_to_full(&registries, &state, &stack).err(),
        Some(EatStackToTargetError::Eat(EatError::Access(
            PlayerStockpileAccessError::RemoteKnownStockpile {
                stockpile: source,
                stockpile_position: source_position,
                player_position,
            }
        )))
    );
    // A remembered remote stack is not evidence of presently accessible food.
    // In particular, asking for more than it holds must not disclose its mass.
    assert_eq!(
        validate_eat_stack_portions(
            &registries,
            &state,
            &[FoodStackPortion::new(&stack, Mass::from_milligrams(2))],
        )
        .err(),
        Some(EatStackPortionsError::Eat(EatError::Access(
            PlayerStockpileAccessError::RemoteKnownStockpile {
                stockpile: source,
                stockpile_position: source_position,
                player_position,
            }
        )))
    );
    assert_eq!(state, before);
}

#[test]
fn selected_water_store_rejects_remote_source_before_disclosing_volume() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote selected-vessel survival setup failed: {error}"));
    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote selected-vessel depletion tick failed: {error}"));
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote selected-vessel logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote selected-vessel logistics commit failed: {error}"));
    let store = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(1),
        FLUID_WATER,
        Volume::from_microliters(1),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("remote selected-vessel water failed: {error}"));
    let store_position = VoxelCoord::new(1, 0, 0);
    validate_place_fluid_store(&state, store, store_position)
        .unwrap_or_else(|error| panic!("remote selected-vessel placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("remote selected-vessel placement commit failed: {error}"));
    let before = state.clone();

    assert_eq!(
        validate_drink_store_to_full(&registries, &state, store).err(),
        Some(DrinkStoreToTargetError::Drink(DrinkError::Access(
            PlayerFluidStoreAccessError::RemoteKnownFluidStore {
                store,
                store_position,
                player_position,
            }
        )))
    );
    assert_eq!(state, before);
}
