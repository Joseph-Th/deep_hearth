//! Natural pools change without player action while retaining exact water custody.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::{AppState, validate_loaded_state};
use crate::energy::calculate_explicit_energy_accounting;
use crate::fluid::calculate_fluid_volume_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;
use crate::world::{
    ChunkCoord, WorldGenerationSeed, validate_generate_chunk, validate_generate_player_neighborhood,
};

fn actual_natural_pool() -> (Registries, AppState, super::super::FluidStoreId, VoxelCoord) {
    natural_pool_with(|_, _, _| true)
}

fn natural_pool_with(
    accepts: impl Fn(&Registries, &AppState, VoxelCoord) -> bool,
) -> (Registries, AppState, super::super::FluidStoreId, VoxelCoord) {
    let registries = build_registries();
    for seed_number in 0..256_u64 {
        let seed = WorldGenerationSeed::new(seed_number);
        let mut state = AppState::new();
        validate_generate_chunk(
            &registries,
            &state,
            seed,
            ChunkCoord::new(0, 0),
            BLOCK_STATE_STONE,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let surface = (crate::world::WORLD_MIN_Y..crate::world::WORLD_MAX_Y_EXCLUSIVE - 1)
            .find(|y| {
                state.world().block_at(VoxelCoord::new(0, *y, 0))
                    == Some(crate::world::BlockStateId::AIR)
                    && state
                        .world()
                        .block_at(VoxelCoord::new(0, *y - 1, 0))
                        .is_some_and(crate::world::BlockStateId::is_natural_ground)
            })
            .unwrap();
        let spawn = VoxelCoord::new(0, surface, 0);
        validate_admit_player(&registries, &state, spawn)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let candidate = state.fluid().spring_soil().find(|(_, soil)| {
            state.world().has_rootable_soil_floor(soil.position)
                && accepts(&registries, &state, soil.position)
        });
        if let Some((id, soil)) = candidate {
            return (registries, state, id, soil.position);
        }
    }
    panic!("sparse local wilderness never generated a natural water pocket");
}

#[test]
fn natural_lower_spring_scoop_preserves_exact_water_and_heat_and_revalidates_reach() {
    use crate::content::{FORM_FIRED_CROCK, MATERIAL_CLAY};
    use crate::core::quantity::Temperature;
    use crate::fluid::{
        FluidTransferError, PlayerFluidTransferRoute, WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY,
        WaterJarAction, player_fluid_transfer_routes, validate_water_jar_action,
    };
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::relocate_player_for_test;
    use crate::material::CommodityKey;
    use crate::world::set_generated_block_for_test;

    fn upper(reg: &Registries, state: &AppState, lower: VoxelCoord) -> Option<VoxelCoord> {
        let reach = VoxelCoord::new(lower.x(), lower.y().checked_add(1)?, lower.z());
        if state.world().full_cell_collision_at(reg.world(), reach) != Some(false) {
            return None;
        }
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter_map(|(dx, dz)| {
                Some(VoxelCoord::new(
                    lower.x().checked_add(dx)?,
                    reach.y(),
                    lower.z().checked_add(dz)?,
                ))
            })
            .find(|position| state.world().has_standing_clearance(reg.world(), *position))
    }
    let (reg, mut state, spring, lower) = natural_pool_with(|reg, state, pos| {
        upper(reg, state, pos).is_some()
            && state.logistics().fluid_stores_at(pos).any(|id| {
                state
                    .fluid()
                    .get_store(id)
                    .is_some_and(|store| store.stored_volume() >= WATER_JAR_CAPACITY)
            })
    });
    let position = upper(&reg, &state, lower).unwrap();
    relocate_player_for_test(&mut state, position);
    let pack = state.logistics().player().unwrap().carried_stockpile();
    deposit_lot_for_test(
        &reg,
        &mut state,
        pack,
        CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
        WATER_JAR_BODY_MASS,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let jar = validate_water_jar_action(&reg, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let scoops = |state: &AppState| {
        player_fluid_transfer_routes(&reg, state)
            .unwrap()
            .into_iter()
            .filter(|route| route.route() == PlayerFluidTransferRoute::AdjacentTerraceScoop)
            .collect::<Vec<_>>()
    };
    assert!(scoops(&state).is_empty(), "ground jar cannot scoop");
    validate_water_jar_action(&reg, &state, WaterJarAction::Pickup(jar))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let route = scoops(&state)
        .into_iter()
        .find(|route| route.source() == spring)
        .unwrap();
    assert_eq!(route.destination(), jar);
    let before = state.clone();
    assert!(
        route
            .validate(&reg, &state, Some(Volume::from_microliters(1_000_001)))
            .is_err()
    );
    assert_eq!(state, before);
    let amount = Volume::from_microliters(250_125);
    let plan = route.validate(&reg, &state, Some(amount)).unwrap();
    let mut obstructed = state.clone();
    let reach = VoxelCoord::new(lower.x(), lower.y() + 1, lower.z());
    set_generated_block_for_test(reg.world(), &mut obstructed, reach, BLOCK_STATE_STONE);
    assert_eq!(
        route.validate(&reg, &obstructed, Some(amount)).err(),
        Some(FluidTransferError::BlockedDownhillPath { position: reach })
    );
    assert!(scoops(&obstructed).iter().all(|r| r.source() != spring));
    let blocked_before = obstructed.clone();
    assert!(plan.commit(&mut obstructed).is_err());
    assert_eq!(obstructed, blocked_before);
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let heat = calculate_explicit_energy_accounting(&reg, &state)
        .unwrap()
        .total()
        .unwrap();
    let spring_before = state.fluid().get_store(spring).unwrap().stored_volume();
    let mut replay = restored_water_state(&reg, &state);
    for branch in [&mut state, &mut replay] {
        let _ = route
            .validate(&reg, branch, Some(amount))
            .unwrap()
            .commit(branch)
            .unwrap();
        assert_eq!(
            branch.fluid().get_store(jar).unwrap().stored_volume(),
            amount
        );
        let fill = route.validate(&reg, branch, None).unwrap();
        assert_eq!(
            fill.volume(),
            WATER_JAR_CAPACITY.checked_sub(amount).unwrap()
        );
        let _ = fill.commit(branch).unwrap();
    }
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(jar).unwrap().stored_volume(),
        WATER_JAR_CAPACITY
    );
    assert_eq!(
        state.fluid().get_store(spring).unwrap().stored_volume(),
        spring_before.checked_sub(WATER_JAR_CAPACITY).unwrap()
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        calculate_explicit_energy_accounting(&reg, &state)
            .unwrap()
            .total()
            .unwrap(),
        heat
    );
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
    assert_eq!(restored_water_state(&reg, &state), state);
}

fn deep_pool() -> (Registries, AppState, super::super::FluidStoreId, VoxelCoord) {
    natural_pool_with(|registries, state, position| {
        deep_soil_capacity(registries.world(), state, position) >= WATER_PER_FRONT
    })
}

fn exchange_next_front(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
    direction: SpringMoistureFlux,
) {
    let current = state.tick().value() / WEATHER_FRONT_TICKS;
    let at = (1..=500)
        .map(|step| SimulationTick::new((current + step) * WEATHER_FRONT_TICKS))
        .find(|at| {
            spring_moisture_flux(registries, state, position, *at) == direction
                && state.fluid().spring_soil().all(|(_, soil)| {
                    generated_air_at(registries, state, soil.position, *at)
                        .is_none_or(|weather| rate(weather.precipitation()) == 0)
                })
        })
        .unwrap();
    crate::core::state::apply_clock_advance(state, at);
    let plan = decide_natural_water_cycle(registries, state, at).unwrap();
    apply_natural_water_cycle(state, plan);
}

fn restored_water_state(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

#[test]
fn second_soil_horizon_retains_and_returns_finite_water_with_exact_heat() {
    let (registries, mut state, pool, position) = deep_pool();
    let volume = calculate_fluid_volume_accounting(&state).unwrap();
    let heat = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let initial = state.fluid().get_store(pool).unwrap().stored_volume();
    for _ in 0..3 {
        exchange_next_front(
            &registries,
            &mut state,
            position,
            SpringMoistureFlux::Drying,
        );
    }
    let soil = state.fluid().spring_soil.get(&pool).unwrap();
    assert_eq!(soil.deep_soil.unwrap().volume(), DEEP_WATER_PER_FRONT);
    assert_eq!(
        soil.soaked.microliters(),
        3 * WATER_PER_FRONT.microliters() - DEEP_WATER_PER_FRONT.microliters()
    );
    assert_eq!(
        state
            .fluid()
            .get_store(pool)
            .unwrap()
            .stored_volume()
            .microliters(),
        initial.microliters() - 3 * WATER_PER_FRONT.microliters()
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), volume);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        heat
    );
    assert_eq!(state, restored_water_state(&registries, &state));
    let mut loaded = restored_water_state(&registries, &state);
    for _ in 0..3 {
        for branch in [&mut state, &mut loaded] {
            exchange_next_front(&registries, branch, position, SpringMoistureFlux::Returning);
            assert_eq!(calculate_fluid_volume_accounting(branch).unwrap(), volume);
            assert_eq!(
                calculate_explicit_energy_accounting(&registries, branch)
                    .unwrap()
                    .fluid_material_thermal(),
                heat
            );
            assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
        }
        assert_eq!(state, loaded);
    }
    assert!(
        state
            .fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .deep_soil
            .is_none()
    );
    assert!(
        state
            .fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .soaked
            .is_zero()
    );
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        initial
    );
}

#[test]
fn shallow_rock_and_partial_deep_soil_bound_percolation_and_excavation() {
    use crate::content::BLOCK_STATE_SOIL;
    use crate::core::quantity::Mass;
    let (registries, mut state, pool, position) = deep_pool();
    let deep = VoxelCoord::new(position.x(), position.y() - 2, position.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    let mut rock = state.clone();
    crate::world::set_generated_block_for_test(
        registries.world(),
        &mut rock,
        deep,
        BLOCK_STATE_STONE,
    );
    for _ in 0..3 {
        exchange_next_front(&registries, &mut rock, position, SpringMoistureFlux::Drying);
    }
    assert!(
        rock.fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .deep_soil
            .is_none()
    );
    assert_eq!(
        rock.fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .soaked
            .microliters(),
        3 * WATER_PER_FRONT.microliters()
    );

    // Retain a small but nonzero physical pore volume in the second horizon.
    let retained = Mass::from_milligrams(full.milligrams() / 16_000);
    let capacity = super::super::pore_capacity_for_mass(registries.world(), retained);
    assert_eq!(capacity.microliters(), 25_000);
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        deep,
        BLOCK_STATE_SOIL,
        full,
        retained,
        SimulationTick::ZERO,
    );
    let volume = calculate_fluid_volume_accounting(&state).unwrap();
    for _ in 0..4 {
        exchange_next_front(
            &registries,
            &mut state,
            position,
            SpringMoistureFlux::Drying,
        );
    }
    assert_eq!(
        state
            .fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .deep_soil
            .unwrap()
            .volume(),
        capacity
    );
    assert_eq!(
        super::super::spring_pore_cut_blocker(&state, deep, Some(Volume::ZERO)),
        Some(pool)
    );
    assert_eq!(
        super::super::spring_pore_cut_blocker(&state, deep, Some(capacity)),
        None
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), volume);
    assert_eq!(state, restored_water_state(&registries, &state));

    let mut forged = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let key = pool.value().to_string();
    forged["state"]["systems"]["fluid"]["spring_soil"][&key]["deep_soil"]["volume"] =
        serde_json::json!(capacity.microliters() + 1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    exchange_next_front(
        &registries,
        &mut state,
        position,
        SpringMoistureFlux::Returning,
    );
    assert!(
        state
            .fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .deep_soil
            .is_none()
    );
    assert_eq!(
        super::super::spring_pore_cut_blocker(&state, deep, Some(Volume::ZERO)),
        None
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), volume);
    assert_eq!(state, restored_water_state(&registries, &state));
}

#[test]
fn emptied_natural_spring_cannot_be_refilled_with_a_different_liquid() {
    use crate::content::{
        FLUID_WATER, MATERIAL_BERRIES, MATERIAL_WATER, make_test_registries_with_fluids,
    };
    use crate::core::quantity::Temperature;
    use crate::fluid::{
        FluidDefinition, FluidDefinitionId, add_fluid_store,
        add_fluid_store_with_contents_for_fixture, validate_transfer_fluid_between_local_stores,
    };
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};

    let (ordinary, mut state, spring, position) = actual_natural_pool();
    relocate_player_for_test(&mut state, position);
    let original_water = state.fluid().get_store(spring).unwrap().stored_volume();
    let receiving_vessel = add_fluid_store(&mut state, original_water).unwrap();
    validate_place_fluid_store(&state, receiving_vessel, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &ordinary,
        &state,
        spring,
        receiving_vessel,
        original_water,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert!(
        state
            .fluid()
            .get_store(spring)
            .unwrap()
            .contents()
            .is_none()
    );
    assert_eq!(validate_loaded_state(&ordinary, &state), Ok(()));

    // A different, hand-safe registered liquid cannot replace the basin's
    // seed-authored water identity just because its standing pool was drained.
    const JUICE: FluidDefinitionId = FluidDefinitionId::new(931_700);
    let with_juice = make_test_registries_with_fluids(vec![
        FluidDefinition::new(FLUID_WATER, "water", MATERIAL_WATER),
        FluidDefinition::new(JUICE, "berry juice", MATERIAL_BERRIES),
    ]);
    let amount = Volume::from_microliters(10_000);
    let donor = add_fluid_store_with_contents_for_fixture(
        &with_juice,
        &mut state,
        amount,
        JUICE,
        amount,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_fluid_store(&state, donor, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let unchanged = state.clone();
    assert_eq!(
        validate_transfer_fluid_between_local_stores(&with_juice, &state, donor, spring, amount)
            .err(),
        Some(
            crate::fluid::FluidTransferError::NaturalSpringRequiresWater {
                store: spring,
                found: JUICE,
            }
        ),
    );
    assert_eq!(state, unchanged);
}

#[test]
fn completely_drained_natural_spring_stays_inert_until_real_refill() {
    use crate::content::FLUID_WATER;
    use crate::core::quantity::Temperature;
    use crate::core::state::apply_clock_advance;
    use crate::fluid::{
        add_fluid_store, add_fluid_store_with_contents_for_fixture,
        validate_transfer_fluid_between_local_stores,
    };
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};

    let (registries, mut state, pool, position) = actual_natural_pool();
    assert_eq!(
        state.fluid().spring_soil().next().unwrap().1.soaked,
        Volume::ZERO
    );
    relocate_player_for_test(&mut state, position);
    let standing = state.fluid().get_store(pool).unwrap().stored_volume();
    let vessel = add_fluid_store(&mut state, standing).unwrap();
    validate_place_fluid_store(&state, vessel, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ =
        validate_transfer_fluid_between_local_stores(&registries, &state, pool, vessel, standing)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    let baseline = calculate_fluid_volume_accounting(&state).unwrap();
    let revision = state.fluid().revision();
    let serialized = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&serialized)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for at in [200_u64, 400, 600] {
        for current in [&mut state, &mut replay] {
            apply_clock_advance(current, SimulationTick::new(at));
            let decision =
                decide_natural_water_cycle(&registries, current, SimulationTick::new(at)).unwrap();
            assert!(
                decision.is_none(),
                "an empty catchment cannot exchange nonexistent water"
            );
            apply_natural_water_cycle(current, decision);
            assert_eq!(current.fluid().revision(), revision);
            assert_eq!(
                calculate_fluid_volume_accounting(current).unwrap(),
                baseline
            );
            assert_eq!(validate_loaded_state(&registries, current), Ok(()));
        }
        assert_eq!(state, replay);
    }

    // Real water entering the same persisted basin must restore exchange.
    let replenishment = WATER_PER_FRONT;
    let donor = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        replenishment,
        FLUID_WATER,
        replenishment,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_fluid_store(&state, donor, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &registries,
        &state,
        donor,
        pool,
        replenishment,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let next_drying = (4..=500_u64)
        .map(|index| SimulationTick::new(index * WEATHER_FRONT_TICKS))
        .find(|&at| {
            spring_moisture_flux(&registries, &state, position, at) == SpringMoistureFlux::Drying
        })
        .expect("seeded weather has a drying front after the empty-basin checks");
    apply_clock_advance(&mut state, next_drying);
    let before = calculate_fluid_volume_accounting(&state).unwrap();
    let plan = decide_natural_water_cycle(&registries, &state, next_drying).unwrap();
    assert!(
        plan.is_some(),
        "refilled natural water must resume finite weather exchange"
    );
    apply_natural_water_cycle(&mut state, plan);
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn exposed_drained_basin_refills_from_rain_and_replays_the_actual_tick() {
    use crate::fluid::{add_fluid_store, validate_transfer_fluid_between_local_stores};
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
    use crate::world::Precipitation;

    let (registries, mut state, pool, position) =
        natural_pool_with(|reg, state, pos| has_open_sky(reg, state, pos));
    relocate_player_for_test(&mut state, position);
    let standing = state.fluid().get_store(pool).unwrap().stored_volume();
    let vessel = add_fluid_store(&mut state, standing).unwrap();
    validate_place_fluid_store(&state, vessel, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ =
        validate_transfer_fluid_between_local_stores(&registries, &state, pool, vessel, standing)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    let front = (1..120)
        .map(|index| SimulationTick::new(index * WEATHER_FRONT_TICKS))
        .find(|at| {
            generated_air_at(&registries, &state, position, *at)
                .unwrap()
                .precipitation()
                == Precipitation::Rain
        })
        .expect("seeded regional rain");
    let weather = generated_air_at(&registries, &state, position, front).unwrap();
    crate::core::state::apply_clock_advance(&mut state, SimulationTick::new(front.value() - 1));
    let baseline = calculate_fluid_volume_accounting(&state).unwrap();
    let mut restored = restored_water_state(&registries, &state);
    let mut covered = state.clone();
    let roof = VoxelCoord::new(position.x(), position.y() + 3, position.z());
    crate::world::set_generated_block_for_test(
        registries.world(),
        &mut covered,
        roof,
        BLOCK_STATE_STONE,
    );
    assert!(!has_open_sky(&registries, &covered, position));
    for branch in [&mut state, &mut restored, &mut covered] {
        let _ = advance_tick(&registries, branch).unwrap();
        assert_accounted_rain(branch, &baseline);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, restored);
    let recovered = state.fluid().get_store(pool).unwrap().contents().unwrap();
    assert_eq!(
        recovered.volume(),
        Volume::from_microliters(100 * WEATHER_FRONT_TICKS)
    );
    assert_eq!(recovered.temperature(), weather.ambient_temperature());
    assert_eq!(
        covered.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        state.fluid().rainwater_received_ul() - covered.fluid().rainwater_received_ul(),
        u128::from(recovered.volume().microliters())
    );
}

#[test]
fn exposed_snow_stays_frozen_until_a_warm_front_supplies_melt_heat() {
    use crate::core::quantity::{Energy, PreciseEnergy};
    use crate::fluid::{add_fluid_store, validate_transfer_fluid_between_local_stores};
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
    let (reg, mut state, pool, position) =
        natural_pool_with(|reg, state, pos| has_open_sky(reg, state, pos));
    relocate_player_for_test(&mut state, position);
    let standing = state.fluid().get_store(pool).unwrap().stored_volume();
    let vessel = add_fluid_store(&mut state, standing).unwrap();
    validate_place_fluid_store(&state, vessel, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(&reg, &state, pool, vessel, standing)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let all_dry_or_snow = |state: &AppState, at| {
        state.fluid().spring_soil().all(|(_, soil)| {
            rate(
                generated_air_at(&reg, state, soil.position, at)
                    .unwrap()
                    .precipitation(),
            ) == 0
        })
    };
    let front = (1..=crate::content::DEFAULT_TICKS_PER_DAY * 360 / WEATHER_FRONT_TICKS)
        .map(|n| SimulationTick::new(n * WEATHER_FRONT_TICKS))
        .find(|&at| {
            generated_air_at(&reg, &state, position, at)
                .unwrap()
                .precipitation()
                == Precipitation::Snow
                && all_dry_or_snow(&state, at)
        })
        .expect("seeded snowy front");
    crate::core::state::apply_clock_advance(&mut state, SimulationTick::new(front.value() - 1));
    let baseline = calculate_fluid_volume_accounting(&state).unwrap();
    let heat = |state: &AppState| {
        calculate_explicit_energy_accounting(&reg, state)
            .unwrap()
            .fluid_material_thermal()
    };
    let before_heat = heat(&state);
    let mut covered = state.clone();
    crate::world::set_generated_block_for_test(
        reg.world(),
        &mut covered,
        VoxelCoord::new(position.x(), position.y() + 3, position.z()),
        BLOCK_STATE_STONE,
    );
    for branch in [&mut state, &mut covered] {
        let _ = advance_tick(&reg, branch).unwrap();
        assert_accounted_rain(branch, &baseline);
    }
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        crate::world::assess_player_local_snowpack(&state),
        Some(SNOW_PER_FRONT)
    );
    assert_eq!(
        crate::world::assess_player_local_snowpack(&covered),
        Some(Volume::ZERO)
    );
    let frozen = calculate_fluid_volume_accounting(&state).unwrap();
    assert!(frozen.snowwater_ingress().microliters() >= u128::from(SNOW_PER_FRONT.microliters()));
    assert_eq!(frozen.snowwater_melted().microliters(), 0);
    // Water's modeled sensible heat at 273.15 K; frozen water has no latent heat.
    let sensible = frozen.snowwater_ingress().microliters() * 273_150 * 4_184;
    assert_eq!(
        heat(&state),
        before_heat
            .checked_add(PreciseEnergy::from_energy(Energy::from_nanojoules(
                sensible
            )))
            .unwrap()
    );
    let saved = serde_json::to_value(SaveEnvelope::new(&reg, &state)).unwrap();
    let mut forged = saved.clone();
    forged["state"]["systems"]["fluid"]["spring_soil"][pool.value().to_string()]["snowpack"] =
        serde_json::json!(u64::MAX);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&reg)
            .is_err()
    );
    let mut replay = restored_water_state(&reg, &state);
    let warm = (1..18000)
        .map(|n| SimulationTick::new(front.value() + n * WEATHER_FRONT_TICKS))
        .find(|&at| {
            let air = generated_air_at(&reg, &state, position, at).unwrap();
            air.ambient_temperature().millikelvin() >= 274_150
                && state.fluid().spring_soil().all(|(_, soil)| {
                    generated_air_at(&reg, &state, soil.position, at)
                        .unwrap()
                        .precipitation()
                        == Precipitation::Dry
                })
        })
        .expect("seeded dry thaw");
    let before_thaw = heat(&state);
    for branch in [&mut state, &mut replay] {
        crate::core::state::apply_clock_advance(branch, SimulationTick::new(warm.value() - 1));
        let _ = advance_tick(&reg, branch).unwrap();
        assert_eq!(validate_loaded_state(&reg, branch), Ok(()));
        assert_accounted_rain(branch, &baseline);
    }
    assert_eq!(state, replay);
    assert_eq!(
        crate::world::assess_player_local_snowpack(&state),
        Some(Volume::ZERO)
    );
    let melt = state.fluid().get_store(pool).unwrap().contents().unwrap();
    assert_eq!(melt.volume(), SNOW_PER_FRONT);
    assert_eq!(melt.temperature(), crate::content::WATER_MELTING_POINT);
    let after = calculate_fluid_volume_accounting(&state).unwrap();
    assert_eq!(after.total(), frozen.total());
    let latent = after.snowwater_melted().microliters() * 1000 * 333_550;
    assert_eq!(
        heat(&state),
        before_thaw
            .checked_add(PreciseEnergy::from_energy(Energy::from_nanojoules(latent)))
            .unwrap()
    );
}

#[test]
fn frozen_reserve_respects_capacity_and_only_melts_into_real_space() {
    let (reg, mut state, pool, _) = actual_natural_pool();
    let capacity = state.fluid().get_store(pool).unwrap().capacity();
    let mut catchment = CatchmentWater::observe(&state, pool).unwrap();
    assert_eq!(catchment.capture_snow(capacity), capacity);
    assert_eq!(catchment.capture_snow(SNOW_PER_FRONT), Volume::ZERO);
    assert_eq!(
        catchment.melt_snow(SNOW_PER_FRONT, Volume::ZERO),
        Volume::ZERO
    );
    let frozen = catchment.settle();
    assert_eq!(frozen.snowpack, capacity);
    assert_eq!(frozen.snow_melted, Volume::ZERO);
    assert_eq!(frozen.snow_received_ul, u128::from(capacity.microliters()));
    // Owner settlement retains the frozen reserve; an actual shallow pore
    // receives the next thaw without spilling into the full standing store.
    let at = SimulationTick::new(
        capacity
            .microliters()
            .div_ceil(SNOW_PER_FRONT.microliters())
            * WEATHER_FRONT_TICKS,
    );
    crate::core::state::apply_clock_advance(&mut state, at);
    let revision = state.fluid().revision() + 1;
    state
        .fluid_state_mut()
        .apply_spring_soil_exchange(vec![frozen], revision);
    let mut catchment = CatchmentWater::observe(&state, pool).unwrap();
    let shallow = spring_soil_capacity(reg.world(), &state, catchment.position);
    assert!(shallow >= SNOW_PER_FRONT);
    assert_eq!(catchment.melt_snow(SNOW_PER_FRONT, shallow), SNOW_PER_FRONT);
    let thawed = catchment.settle();
    assert_eq!(thawed.soaked, SNOW_PER_FRONT);
    assert_eq!(
        thawed.soaked_temperature,
        Some(crate::content::WATER_MELTING_POINT)
    );
    assert_eq!(
        thawed.snowpack,
        capacity.checked_sub(SNOW_PER_FRONT).unwrap()
    );
    let before = calculate_fluid_volume_accounting(&state).unwrap();
    let revision = state.fluid().revision() + 1;
    state
        .fluid_state_mut()
        .apply_spring_soil_exchange(vec![thawed], revision);
    let after = calculate_fluid_volume_accounting(&state).unwrap();
    assert_eq!(after.total(), before.total());
    assert_eq!(
        after.snowwater_melted().microliters(),
        u128::from(SNOW_PER_FRONT.microliters())
    );
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
}

#[test]
fn seasonal_fronts_change_actual_pool_volume_only_with_accounted_rainfall() {
    let (registries, mut state, id, _) = actual_natural_pool();
    let baseline = calculate_fluid_volume_accounting(&state).unwrap();
    let original = state.fluid().get_store(id).unwrap().stored_volume();
    let mut saw_loss = false;
    let mut saw_return = false;
    let mut previous = original;
    for _ in 0..6_000 {
        let _ = advance_tick(&registries, &mut state).unwrap();
        let visible = state.fluid().get_store(id).unwrap().stored_volume();
        if visible < previous {
            saw_loss = true;
        } else if visible > previous {
            saw_return = true;
        }
        previous = visible;
        if saw_loss && saw_return {
            break;
        }
    }
    assert!(
        saw_loss,
        "dry fronts should move actual surface water into the catchment"
    );
    assert!(
        saw_return,
        "cool calm fronts should return previously retained water"
    );
    assert_accounted_rain(&state, &baseline);
    assert!(
        state.fluid().rainwater_received_ul() > 0,
        "exercise a real wet front"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let serialized = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&serialized)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for _ in 0..440 {
        let _ = advance_tick(&registries, &mut loaded).unwrap();
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(loaded, state);
    assert_accounted_rain(&state, &baseline);
}

fn assert_accounted_rain(state: &AppState, baseline: &crate::fluid::FluidVolumeAccounting) {
    let after = calculate_fluid_volume_accounting(state).unwrap();
    assert_eq!(
        after.total().microliters(),
        baseline.total().microliters() + after.rainwater_ingress().microliters()
            - baseline.rainwater_ingress().microliters()
            + after.snowwater_ingress().microliters()
            - baseline.snowwater_ingress().microliters(),
        "only admitted precipitation may increase natural water custody"
    );
}

fn assert_returning_soil_water_mixes_exactly(
    warm_temperature: crate::core::quantity::Temperature,
    returned: Volume,
    expected_temperature: crate::core::quantity::Temperature,
) {
    use crate::content::FLUID_WATER;
    use crate::core::quantity::Temperature;
    use crate::core::state::apply_clock_advance;
    use crate::fluid::{
        add_fluid_store, add_fluid_store_with_contents_for_fixture,
        validate_transfer_fluid_between_local_stores,
    };
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};

    let (registries, mut state, pool, position) = actual_natural_pool();
    let next_front_with = |state: &AppState, direction| {
        let current_front = state.tick().value() / WEATHER_FRONT_TICKS;
        (1..=500)
            .map(|step| SimulationTick::new((current_front + step) * WEATHER_FRONT_TICKS))
            .find(|&at| spring_moisture_flux(&registries, state, position, at) == direction)
            .expect("a regional weather front with the required moisture exchange exists")
    };
    let dry = next_front_with(&state, SpringMoistureFlux::Drying);
    apply_clock_advance(&mut state, dry);
    let plan = decide_natural_water_cycle(&registries, &state, dry).unwrap();
    apply_natural_water_cycle(&mut state, plan);
    let soil = state.fluid().spring_soil.get(&pool).unwrap();
    assert_eq!(soil.soaked, WATER_PER_FRONT);
    assert_eq!(
        soil.soaked_temperature,
        Some(Temperature::from_millikelvin(293_150))
    );

    // Decant cool surface water first, then replenish the empty pool with warm
    // water through the canonical player transfer. Groundwater stays cooler.
    relocate_player_for_test(&mut state, position);
    let remaining = state.fluid().get_store(pool).unwrap().stored_volume();
    let holding = add_fluid_store(&mut state, remaining).unwrap();
    validate_place_fluid_store(&state, holding, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ =
        validate_transfer_fluid_between_local_stores(&registries, &state, pool, holding, remaining)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );

    let warm = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        WATER_PER_FRONT,
        FLUID_WATER,
        WATER_PER_FRONT,
        warm_temperature,
    )
    .unwrap();
    validate_place_fluid_store(&state, warm, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &registries,
        &state,
        warm,
        pool,
        WATER_PER_FRONT,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(
        state
            .fluid()
            .get_store(pool)
            .unwrap()
            .contents()
            .unwrap()
            .temperature(),
        warm_temperature
    );
    let volume_before = calculate_fluid_volume_accounting(&state).unwrap();
    let heat_before = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let return_front = next_front_with(&state, SpringMoistureFlux::Returning);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for actor in [&mut state, &mut replay] {
        apply_clock_advance(actor, return_front);
        let plan = decide_natural_water_cycle(&registries, actor, return_front).unwrap();
        apply_natural_water_cycle(actor, plan);
    }
    assert_eq!(
        state, replay,
        "restored catchment temperature must determine the same return"
    );
    let after = state.fluid().get_store(pool).unwrap().contents().unwrap();
    assert_eq!(
        after.volume(),
        WATER_PER_FRONT.checked_add(returned).unwrap()
    );
    assert_eq!(after.temperature(), expected_temperature);
    let soil = state.fluid().spring_soil.get(&pool).unwrap();
    let residual = WATER_PER_FRONT.checked_sub(returned).unwrap();
    assert_eq!(soil.soaked, residual);
    assert_eq!(
        soil.soaked_temperature,
        (!residual.is_zero()).then_some(Temperature::from_millikelvin(293_150))
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        volume_before
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        heat_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    if !residual.is_zero() {
        // The same mismatched water must also admit a finite, exact return to
        // the soil on a later drying front. Neither direction can round heat.
        let dry_front = next_front_with(&state, SpringMoistureFlux::Drying);
        for actor in [&mut state, &mut replay] {
            apply_clock_advance(actor, dry_front);
            let plan = decide_natural_water_cycle(&registries, actor, dry_front).unwrap();
            apply_natural_water_cycle(actor, plan);
        }
        assert_eq!(state, replay);
        let water = state.fluid().get_store(pool).unwrap().contents().unwrap();
        assert_eq!(water.volume(), WATER_PER_FRONT);
        assert_eq!(water.temperature(), expected_temperature);
        let soil = state.fluid().spring_soil.get(&pool).unwrap();
        assert_eq!(soil.soaked, WATER_PER_FRONT);
        assert_eq!(
            soil.soaked_temperature,
            Some(Temperature::from_millikelvin(293_151))
        );
        assert_eq!(
            calculate_fluid_volume_accounting(&state).unwrap(),
            volume_before
        );
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, &state)
                .unwrap()
                .fluid_material_thermal(),
            heat_before
        );
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    }
}

#[test]
fn returning_soil_water_mixes_with_warmer_replenished_pool_without_creating_heat() {
    assert_returning_soil_water_mixes_exactly(
        crate::core::quantity::Temperature::from_millikelvin(303_150),
        WATER_PER_FRONT,
        crate::core::quantity::Temperature::from_millikelvin(298_150),
    );
}

#[test]
fn mismatched_spring_temperatures_transfer_exact_partial_batches_in_both_directions() {
    assert_returning_soil_water_mixes_exactly(
        crate::core::quantity::Temperature::from_millikelvin(293_153),
        Volume::from_microliters(125_000),
        crate::core::quantity::Temperature::from_millikelvin(293_152),
    );
}

#[test]
fn spring_exchange_chooses_largest_exact_batch_with_bounded_arithmetic() {
    use crate::core::quantity::Temperature;

    let cold = Temperature::from_millikelvin(293_150);
    for stored in 1..=32_u64 {
        for delta in 1..=32_u32 {
            let warmer = Temperature::from_millikelvin(cold.millikelvin() + delta);
            for limit in 1..=32_u64 {
                let expected = (1..=limit)
                    .rev()
                    .find(|&amount| {
                        (u128::from(stored) * u128::from(delta))
                            .is_multiple_of(u128::from(stored + amount))
                    })
                    .map(Volume::from_microliters);
                assert_eq!(
                    largest_exact_mixing_exchange(
                        (Volume::from_microliters(stored), cold),
                        warmer,
                        Volume::from_microliters(limit),
                    ),
                    expected,
                    "stored={stored}, delta={delta}, limit={limit}"
                );
            }
        }
    }
    assert_eq!(
        largest_exact_mixing_exchange(
            (Volume::from_microliters(4), cold),
            Temperature::from_millikelvin(293_153),
            Volume::from_microliters(3),
        ),
        Some(Volume::from_microliters(2)),
    );
    assert_eq!(
        largest_exact_mixing_exchange(
            (Volume::from_microliters(u64::MAX - 2), cold),
            Temperature::from_millikelvin(293_151),
            Volume::from_microliters(2),
        ),
        None,
    );
}

#[test]
fn competing_root_draws_share_one_finite_water_budget_and_discharge_later() {
    use crate::core::state::apply_clock_advance;
    use crate::fluid::{RootWaterAllocation, root_water_sources};
    let (registries, mut state, pool, position) = actual_natural_pool();
    let standing = state.fluid().get_store(pool).unwrap().stored_volume();
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let heat = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let revision = state.fluid().revision();
    let mut allocation = RootWaterAllocation::default();
    let first = standing.checked_sub(Volume::from_microliters(1)).unwrap();
    assert_eq!(allocation.draw(&state, position, first), Some((first, 0)));
    assert_eq!(
        allocation.draw(&state, position, WATER_PER_FRONT),
        Some((Volume::from_microliters(1), 0))
    );
    assert_eq!(
        allocation.draw(&state, position, WATER_PER_FRONT),
        Some((Volume::ZERO, 0))
    );
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        standing,
        "planning may not mutate the owner before crop settlement"
    );
    allocation.apply(&mut state);
    assert_eq!(state.fluid().revision(), revision + 1);
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        state
            .fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .root_zone
            .unwrap()
            .volume(),
        standing
    );
    assert_eq!(
        root_water_sources(&state).find(|(at, _)| *at == position),
        Some((position, 0))
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        heat
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let returning = (1..500)
        .map(|i| SimulationTick::new(i * WEATHER_FRONT_TICKS))
        .find(|&at| {
            spring_moisture_flux(&registries, &state, position, at) == SpringMoistureFlux::Returning
        })
        .unwrap();
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for current in [&mut state, &mut replay] {
        apply_clock_advance(current, returning);
        let plan = decide_natural_water_cycle(&registries, current, returning).unwrap();
        apply_natural_water_cycle(current, plan);
        assert_eq!(
            current.fluid().get_store(pool).unwrap().stored_volume(),
            WATER_PER_FRONT
        );
        assert_eq!(
            current
                .fluid()
                .spring_soil
                .get(&pool)
                .unwrap()
                .root_zone
                .unwrap()
                .volume(),
            standing.checked_sub(WATER_PER_FRONT).unwrap()
        );
        assert_eq!(calculate_fluid_volume_accounting(current).unwrap(), water);
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, current)
                .unwrap()
                .fluid_material_thermal(),
            heat
        );
        assert_eq!(validate_loaded_state(&registries, current), Ok(()));
    }
    assert_eq!(state, replay);
}

#[test]
fn root_uptake_reduces_a_warm_water_request_to_an_exact_thermal_batch() {
    use crate::content::FLUID_WATER;
    use crate::core::quantity::Temperature;
    use crate::fluid::{
        RootWaterAllocation, add_fluid_store, add_fluid_store_with_contents_for_fixture,
        validate_transfer_fluid_between_local_stores,
    };
    use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
    let (registries, mut state, pool, position) = actual_natural_pool();
    relocate_player_for_test(&mut state, position);
    let mut first = RootWaterAllocation::default();
    assert_eq!(
        first
            .draw(&state, position, Volume::from_microliters(4))
            .unwrap()
            .0,
        Volume::from_microliters(4)
    );
    first.apply(&mut state);
    let cold = state.fluid().get_store(pool).unwrap().stored_volume();
    let receiver = add_fluid_store(&mut state, cold).unwrap();
    validate_place_fluid_store(&state, receiver, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(&registries, &state, pool, receiver, cold)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let three = Volume::from_microliters(3);
    let donor = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        three,
        FLUID_WATER,
        three,
        Temperature::from_millikelvin(293_153),
    )
    .unwrap();
    validate_place_fluid_store(&state, donor, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(&registries, &state, donor, pool, three)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let volume = calculate_fluid_volume_accounting(&state).unwrap();
    let heat = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let mut allocation = RootWaterAllocation::default();
    assert_eq!(
        allocation.draw(&state, position, three).unwrap().0,
        Volume::from_microliters(2)
    );
    allocation.apply(&mut state);
    let roots = state
        .fluid()
        .spring_soil
        .get(&pool)
        .unwrap()
        .root_zone
        .unwrap();
    assert_eq!(roots.volume(), Volume::from_microliters(6));
    assert_eq!(roots.temperature(), Temperature::from_millikelvin(293_151));
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        Volume::from_microliters(1)
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), volume);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        heat
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn tampered_catchment_coordinates_and_impossible_storage_are_rejected() {
    let (registries, state, id, _) = actual_natural_pool();
    let save = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let key = id.value().to_string();
    let mut misplaced = save.clone();
    misplaced["state"]["systems"]["fluid"]["spring_soil"][&key]["position"] =
        serde_json::to_value(VoxelCoord::new(900, 4, 900)).unwrap();
    let decoded: LoadedSaveEnvelope = serde_json::from_value(misplaced).unwrap();
    assert!(decoded.into_state(&registries).is_err());

    let mut nonexistent_heat = save.clone();
    nonexistent_heat["state"]["systems"]["fluid"]["spring_soil"][&key]["soaked_temperature"] =
        serde_json::json!(293_150);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(nonexistent_heat).unwrap();
    assert!(decoded.into_state(&registries).is_err());

    let mut overfilled = save.clone();
    overfilled["state"]["systems"]["fluid"]["spring_soil"][&key]["soaked"] =
        serde_json::json!(u64::MAX);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(overfilled).unwrap();
    assert!(decoded.into_state(&registries).is_err());

    let capacity = state
        .fluid()
        .get_store(id)
        .unwrap()
        .capacity()
        .microliters();
    for (fluid, volume, temperature) in [
        (crate::content::FLUID_WATER.value(), 0, 293_150),
        (crate::content::FLUID_WATER.value(), capacity + 1, 293_150),
        (crate::content::FLUID_WATER.value(), 1, 1),
        (crate::content::FLUID_WATER.value() + 100, 1, 293_150),
    ] {
        let mut invalid = save.clone();
        invalid["state"]["systems"]["fluid"]["spring_soil"][&key]["root_zone"] =
            serde_json::json!({"fluid": fluid, "volume": volume, "temperature": temperature});
        let decoded: LoadedSaveEnvelope = serde_json::from_value(invalid).unwrap();
        assert!(decoded.into_state(&registries).is_err());
    }
    let mut without_roots = save.clone();
    without_roots["state"]["systems"]["fluid"]["spring_soil"][&key]
        .as_object_mut()
        .unwrap()
        .remove("root_zone");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(without_roots).is_err());

    let mut old_shape = save;
    old_shape["state"]["systems"]["fluid"]["spring_soil"][&key]
        .as_object_mut()
        .unwrap()
        .remove("soaked_temperature");
    assert!(serde_json::from_value::<LoadedSaveEnvelope>(old_shape).is_err());
}

#[test]
fn spring_infiltration_is_limited_by_actual_remaining_soil_pores() {
    use crate::content::BLOCK_STATE_SOIL;
    use crate::core::quantity::Mass;
    use crate::core::state::apply_clock_advance;
    use crate::world::set_generated_block_for_test;
    let (registries, mut state, pool, position) = actual_natural_pool();
    let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
    let full = state
        .world()
        .represented_mass_at(registries.world(), floor)
        .unwrap();
    assert_eq!(state.world().block_at(floor), Some(BLOCK_STATE_SOIL));
    let retained = Mass::from_milligrams(full.milligrams() / 4_000);
    let expected = super::super::pore_capacity_for_mass(registries.world(), retained);
    assert_eq!(expected.microliters(), 100_000);
    let dry = (1..500)
        .map(|front| SimulationTick::new(front * WEATHER_FRONT_TICKS))
        .find(|&at| {
            spring_moisture_flux(&registries, &state, position, at) == SpringMoistureFlux::Drying
        })
        .unwrap();
    let mut rock = state.clone();
    set_generated_block_for_test(registries.world(), &mut rock, floor, BLOCK_STATE_STONE);
    let rock_before = rock.fluid().get_store(pool).unwrap().stored_volume();
    let plan = decide_natural_water_cycle(&registries, &rock, dry).unwrap();
    apply_natural_water_cycle(&mut rock, plan);
    assert_eq!(
        rock.fluid().get_store(pool).unwrap().stored_volume(),
        rock_before
    );
    assert!(
        rock.fluid()
            .spring_soil
            .get(&pool)
            .unwrap()
            .soaked
            .is_zero()
    );

    let revision = state.world().revision();
    state.world_state_mut().apply_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        retained,
    );
    apply_clock_advance(&mut state, dry);
    let volume_before = calculate_fluid_volume_accounting(&state).unwrap();
    let heat_before = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let visible_before = state.fluid().get_store(pool).unwrap().stored_volume();
    let plan = decide_natural_water_cycle(&registries, &state, dry).unwrap();
    apply_natural_water_cycle(&mut state, plan);
    assert_eq!(
        state.fluid().spring_soil.get(&pool).unwrap().soaked,
        expected
    );
    assert_eq!(
        state.fluid().get_store(pool).unwrap().stored_volume(),
        visible_before.checked_sub(expected).unwrap()
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        volume_before
    );
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        heat_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // Partial soil removal, not just total block removal, can strand water.
    crate::logistics::relocate_player_for_test(&mut state, position);
    let down =
        crate::spatial::ViewDirection::new(0, -crate::spatial::VIEW_DIRECTION_PARTS_PER_MILLION, 0)
            .unwrap();
    let cut = crate::world::BlockExcavationRequest::new(
        down,
        crate::content::MINING_METHOD_HAND_PICK,
        crate::equipment::EquipmentId::new(1),
        Mass::from_milligrams(10_000),
    );
    let before = state.clone();
    assert_eq!(
        crate::world::validate_start_player_block_excavation(&registries, &state, cut).err(),
        Some(
            crate::world::BlockExcavationError::SaturatedSoilRequiresRetention {
                target: floor,
                store: pool
            }
        )
    );
    assert_eq!(state, before);

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        state
    );
    // The same soaked volume on less soil is not a physically valid saved world.
    let mut forged = state.clone();
    let revision = forged.world().revision();
    forged.world_state_mut().apply_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        Mass::from_milligrams(1),
    );
    assert_eq!(
        validate_loaded_state(&registries, &forged),
        Err(crate::core::state::StateValidationError::Fluid(
            crate::fluid::FluidValidationError::InvalidNaturalSpring { store: pool }
        ))
    );
}

#[test]
fn excavation_reserves_pores_against_later_water_exchange() {
    use crate::content::{
        BLOCK_STATE_SOIL, EQUIPMENT_STONE_PICK, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE,
        MATERIAL_WOOD, MINING_METHOD_HAND_PICK,
    };
    use crate::core::quantity::{Mass, Temperature};
    use crate::core::state::apply_clock_advance;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{relocate_player_for_test, validate_pickup_equipment};
    use crate::material::CommodityKey;
    use crate::spatial::{VIEW_DIRECTION_PARTS_PER_MILLION, ViewDirection};
    use crate::world::{
        BlockExcavationCommitError, BlockExcavationRequest, validate_start_player_block_excavation,
    };

    let (registries, mut state, pool, position) = actual_natural_pool();
    relocate_player_for_test(&mut state, position);
    let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
    let full = state
        .world()
        .represented_mass_at(registries.world(), floor)
        .unwrap();
    let retained = Mass::from_milligrams(full.milligrams() / 4_000);
    let starting = Mass::from_milligrams(retained.milligrams() + 100_000);
    let revision = state.world().revision();
    state.world_state_mut().apply_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        starting,
    );
    let source = state.logistics().player().unwrap().carried_stockpile();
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
            &registries,
            &mut state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let pick = validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_PICK, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_pickup_equipment(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let dry = (1..500)
        .map(|front| SimulationTick::new(front * WEATHER_FRONT_TICKS))
        .find(|&at| {
            spring_moisture_flux(&registries, &state, position, at) == SpringMoistureFlux::Drying
        })
        .unwrap();
    apply_clock_advance(&mut state, dry);
    let down = ViewDirection::new(0, -VIEW_DIRECTION_PARTS_PER_MILLION, 0).unwrap();
    let cut = BlockExcavationRequest::new(
        down,
        MINING_METHOD_HAND_PICK,
        pick,
        starting.checked_sub(retained).unwrap(),
    );
    let mut pending = state.clone();
    let stale = validate_start_player_block_excavation(&registries, &state, cut).unwrap();
    let plan = decide_natural_water_cycle(&registries, &state, dry).unwrap();
    apply_natural_water_cycle(&mut state, plan);
    let before = state.clone();
    assert_eq!(
        stale.commit(&mut state),
        Err(BlockExcavationCommitError::SaturatedSoilRequiresRetention {
            target: floor,
            store: pool
        })
    );
    assert_eq!(state, before);

    let _ = validate_start_player_block_excavation(&registries, &pending, cut)
        .unwrap()
        .commit(&mut pending)
        .unwrap();
    let volume_before = calculate_fluid_volume_accounting(&pending).unwrap();
    let plan = decide_natural_water_cycle(&registries, &pending, dry).unwrap();
    apply_natural_water_cycle(&mut pending, plan);
    assert_eq!(
        pending.fluid().spring_soil.get(&pool).unwrap().soaked,
        Volume::from_microliters(100_000)
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&pending).unwrap(),
        volume_before
    );
    assert_eq!(validate_loaded_state(&registries, &pending), Ok(()));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &pending)).unwrap();
    assert_eq!(
        serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
            .unwrap()
            .into_state(&registries)
            .unwrap(),
        pending
    );
}

#[test]
fn trusted_load_rejects_changed_seeded_spring_capacity() {
    use crate::core::state::StateValidationError;
    use crate::fluid::FluidValidationError;
    use crate::persistence::LoadError;

    let (registries, state, pool, position) = actual_natural_pool();
    let record = state.fluid().get_store(pool).unwrap();
    assert!(crate::world::seeded_spring_matches(
        state.world().generation_profile().unwrap(),
        position,
        record.capacity(),
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let mut forged = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let key = pool.value().to_string();
    forged["state"]["systems"]["fluid"]["records"][&key]["capacity"] =
        serde_json::json!(record.capacity().microliters() + 1);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(forged).unwrap();
    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Fluid(
            FluidValidationError::InvalidNaturalSpring { store: pool }
        )))
    );
}

#[test]
fn trusted_load_rejects_second_natural_spring_in_same_seeded_district() {
    use crate::core::state::StateValidationError;
    use crate::fluid::{FluidValidationError, add_fluid_store};
    use crate::logistics::validate_place_fluid_store;
    use crate::persistence::LoadError;

    let (registries, mut state, pool, position) = actual_natural_pool();
    let capacity = state.fluid().get_store(pool).unwrap().capacity();
    let ordinary_vessel = add_fluid_store(&mut state, capacity).unwrap();
    validate_place_fluid_store(&state, ordinary_vessel, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let mut forged = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let spring_key = pool.value().to_string();
    let ordinary_key = ordinary_vessel.value().to_string();
    let copied_soil = forged["state"]["systems"]["fluid"]["spring_soil"][&spring_key].clone();
    forged["state"]["systems"]["fluid"]["spring_soil"][&ordinary_key] = copied_soil;
    let decoded: LoadedSaveEnvelope = serde_json::from_value(forged).unwrap();
    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::Fluid(
            FluidValidationError::InvalidNaturalSpring {
                store: ordinary_vessel,
            }
        )))
    );
}

#[test]
fn a_built_roof_stops_weather_exchange_without_erasing_the_water() {
    let (registries, mut state, id, position) = actual_natural_pool();
    let roof = VoxelCoord::new(position.x(), position.y() + 3, position.z());
    assert_eq!(
        state.world().block_at(roof),
        Some(crate::world::BlockStateId::AIR),
        "the generated pool needs a genuine sky-facing column"
    );
    crate::world::set_generated_block_for_test(
        registries.world(),
        &mut state,
        roof,
        BLOCK_STATE_STONE,
    );
    let standing = state.fluid().get_store(id).unwrap().stored_volume();
    let total = calculate_fluid_volume_accounting(&state).unwrap();
    for _ in 0..1_800 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(
        state.fluid().get_store(id).unwrap().stored_volume(),
        standing
    );
    assert_eq!(
        state.fluid().spring_soil.get(&id).unwrap().soaked,
        Volume::ZERO
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn natural_pool_is_ground_bound_not_an_attachable_vessel() {
    use crate::fluid::{FluidSupportError, validate_mount_fluid_store};
    use crate::structural::StructuralElementId;

    let (registries, mut state, id, position) = actual_natural_pool();
    crate::logistics::relocate_player_for_test(&mut state, position);
    let original = state.clone();
    assert_eq!(
        validate_mount_fluid_store(&registries, &state, id, StructuralElementId::new(1),).err(),
        Some(FluidSupportError::NaturalPoolIsNotAVessel { store: id }),
    );
    assert_eq!(state, original);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn exhausted_spring_revision_rejects_whole_weather_front_without_moving_water_or_time() {
    use crate::core::state::apply_clock_advance;
    use crate::simulation::TickError;

    let (registries, mut state, pool, position) = actual_natural_pool();
    let dry = (1..=500)
        .map(|step| SimulationTick::new(step * WEATHER_FRONT_TICKS))
        .find(|&at| {
            spring_moisture_flux(&registries, &state, position, at) == SpringMoistureFlux::Drying
        })
        .expect("seeded spring must experience a drying front");
    apply_clock_advance(&mut state, SimulationTick::new(dry.value() - 1));

    // Construct the exceptional owner state through its serialized fields;
    // ordinary simulation still uses the canonical revision-checked path.
    let mut saved = serde_json::to_value(state.fluid()).unwrap();
    saved["revision"] = serde_json::json!(u64::MAX);
    let mut exhausted: crate::fluid::FluidState = serde_json::from_value(saved).unwrap();
    exhausted.rebuild_derived_indexes();
    *state.fluid_state_mut() = exhausted;

    let before = state.clone();
    assert_eq!(
        advance_tick(&registries, &mut state),
        Err(TickError::FluidRevisionExhausted),
    );
    assert_eq!(
        state, before,
        "rejection must roll back every prior slow-tick owner"
    );
    assert_eq!(
        state.fluid().get_store(pool),
        before.fluid().get_store(pool)
    );
}
