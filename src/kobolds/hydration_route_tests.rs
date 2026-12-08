//! Water destination choice must agree with the exact serving the fluid owner can withdraw.

#[test]
fn renewable_den_provision_requires_real_scheduled_food_and_water() {
    use crate::inventory::deposit_bulk_for_test;
    use crate::kobolds::{
        assess_den_supply, authorize_den_supply, available_den_passage, offer_den_provision,
    };
    use crate::logistics::relocate_player_for_test;
    use crate::simulation::advance_control_tick;
    use crate::surface::validate_drop_player_material;

    let (registries, mut state, [den, junction, _, _]) = water_route();
    validate_admit_player(&registries, &state, junction)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let advance_to = |state: &mut AppState, tick: u64| {
        while state.tick().value() < tick {
            let _ = advance_control_tick(&registries, state).unwrap();
        }
    };
    advance_to(&mut state, 580);
    assert!(state.kobold_state().colony.as_ref().unwrap().hungry);
    assert_eq!(state.kobold_state().colony.as_ref().unwrap().scout_step, 0);
    relocate_player_for_test(&mut state, den);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let commodity = CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD);
    deposit_bulk_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        Mass::from_milligrams(100_000),
    )
    .unwrap();
    let drop = validate_drop_player_material(&registries, &state, commodity)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let source = drop.resources()[0];
    relocate_player_for_test(&mut state, junction);
    let initial_matter = calculate_matter_accounting(&state).unwrap().total();
    let agreement = offer_den_provision(&registries, &mut state).unwrap();
    assert!(agreement.provisioned());
    assert_eq!(agreement.expires_at(), SimulationTick::new(980));
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        Mass::from_milligrams(80_000)
    );
    let mut dry = state.clone();

    let water = place_water(&registries, &mut state, den, SCOUT_DRINK_VOLUME);
    let initial_fluid = calculate_fluid_volume_accounting(&state).unwrap().total();
    advance_to(&mut state, 979);
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    advance_to(&mut state, 980);
    advance_to(&mut replay, 980);
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        Mass::from_milligrams(60_000)
    );
    assert_eq!(
        available_den_passage(&registries, &state)
            .unwrap()
            .expires_at(),
        SimulationTick::new(1380)
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap().total(),
        initial_fluid
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        initial_matter
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // Replacing a supply changes authorization, not the paid meal or
    // matter ledger. The original food must not fund the next renewal.
    let mut resupplied = state.clone();
    relocate_player_for_test(&mut resupplied, den);
    deposit_bulk_for_test(
        &registries,
        &mut resupplied,
        carried,
        commodity,
        Mass::from_milligrams(50_000),
    )
    .unwrap();
    let replacement = validate_drop_player_material(&registries, &resupplied, commodity)
        .unwrap()
        .commit(&mut resupplied)
        .unwrap()
        .resources()[0];
    relocate_player_for_test(&mut resupplied, junction);
    let replacement_total = calculate_matter_accounting(&resupplied).unwrap().total();
    let preview = assess_den_supply(&registries, &resupplied).unwrap();
    assert_eq!(preview.mass(), Mass::from_milligrams(50_000));
    assert_eq!(preview.next_meal(), SimulationTick::new(1380));
    assert_eq!(
        authorize_den_supply(&registries, &mut resupplied).unwrap(),
        preview
    );
    assert_eq!(
        resupplied
            .surface()
            .get(replacement)
            .unwrap()
            .remaining_mass(),
        preview.mass()
    );
    assert_eq!(
        resupplied.surface().get(source).unwrap().remaining_mass(),
        Mass::from_milligrams(60_000)
    );
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &resupplied)).unwrap();
    let mut resupply_replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    advance_to(&mut resupplied, 1380);
    advance_to(&mut resupply_replay, 1380);
    assert_eq!(resupplied, resupply_replay);
    assert_eq!(
        resupplied
            .surface()
            .get(replacement)
            .unwrap()
            .remaining_mass(),
        Mass::from_milligrams(30_000)
    );
    assert_eq!(
        resupplied.surface().get(source).unwrap().remaining_mass(),
        Mass::from_milligrams(60_000)
    );
    assert_eq!(
        calculate_matter_accounting(&resupplied).unwrap().total(),
        replacement_total
    );
    assert_eq!(validate_loaded_state(&registries, &resupplied), Ok(()));

    advance_to(&mut state, 1380);
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        Mass::from_milligrams(40_000)
    );
    assert_eq!(
        available_den_passage(&registries, &state)
            .unwrap()
            .expires_at(),
        SimulationTick::new(1780)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    advance_to(&mut state, 1780);
    assert!(
        state
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .den_passage
            .is_none()
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap().total(),
        initial_fluid
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        initial_matter
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    advance_to(&mut dry, 980);
    assert!(
        dry.kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .den_passage
            .is_none()
    );
    assert_eq!(
        dry.kobold_state().colony.as_ref().unwrap().next_drink_at,
        SimulationTick::new(980)
    );
    assert_eq!(
        calculate_matter_accounting(&dry).unwrap().total(),
        initial_matter
    );
    assert_eq!(validate_loaded_state(&registries, &dry), Ok(()));
}

use super::*;
use crate::content::{FORM_FOOD, MATERIAL_WILD_NUTS, build_registries};
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::validate_loaded_state;
use crate::fluid::{
    GeneratedFluidStoreSpec, calculate_fluid_volume_accounting, validate_generate_fluid_store,
};
use crate::logistics::{add_traversable_edge_for_test, validate_place_fluid_store};
use crate::material::{CommodityKey, MaterialComposition};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::surface::{SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources};

fn water_route() -> (Registries, AppState, [VoxelCoord; 4]) {
    let registries = build_registries();
    let mut state = AppState::new();
    let den = VoxelCoord::new(-1, 0, 0);
    let junction = VoxelCoord::new(0, 0, 0);
    let tip = VoxelCoord::new(1, 0, 0);
    let side = VoxelCoord::new(0, 0, 1);
    for (from, to) in [(den, junction), (junction, tip), (junction, side)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    (registries, state, [den, junction, tip, side])
}

fn place_water(
    registries: &Registries,
    state: &mut AppState,
    at: VoxelCoord,
    volume: Volume,
) -> FluidStoreId {
    let store = validate_generate_fluid_store(
        registries,
        state,
        GeneratedFluidStoreSpec::new(
            SCOUT_DRINK_VOLUME,
            FLUID_WATER,
            volume,
            Temperature::from_millikelvin(293_150),
        ),
    )
    .unwrap()
    .commit(state)
    .unwrap();
    validate_place_fluid_store(state, store, at)
        .unwrap()
        .commit(state)
        .unwrap();
    store
}

fn observed_route(
    registries: &Registries,
    state: &AppState,
) -> Option<(VoxelCoord, Option<VoxelCoord>)> {
    reachable_water_from_junction(
        registries,
        state,
        state.kobold_state().colony.as_ref().unwrap(),
        None,
    )
}

#[test]
fn water_route_uses_current_sight_then_rechecks_the_guard_at_the_next_real_step() {
    let (registries, mut state, [_, junction, _, side]) = water_route();
    let far = VoxelCoord::new(0, 0, 2);
    let player_position = VoxelCoord::new(1, 0, 2);
    add_traversable_edge_for_test(&mut state, side, far);
    let water = place_water(&registries, &mut state, far, SCOUT_DRINK_VOLUME);

    while state.tick().value() < 979 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    validate_admit_player(&registries, &state, player_position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(
        !crate::kobolds::patrol::scout_sees_guarded_cell(&registries, &state, junction, far),
        "the distant player is not observable from the scout's current junction"
    );
    assert!(
        crate::kobolds::patrol::scout_sees_guarded_cell(&registries, &state, side, far),
        "the player becomes observable only after the actual first traversal edge"
    );
    // The reverse case must still stop a raid when the threat is visible
    // from the current junction, not merely from a hypothetical future step.
    let mut visibly_guarded = state.clone();
    crate::logistics::relocate_player_for_test(&mut visibly_guarded, VoxelCoord::new(1, 0, 1));
    assert!(crate::kobolds::patrol::scout_sees_guarded_cell(
        &registries,
        &visibly_guarded,
        junction,
        side,
    ));
    assert_eq!(
        reachable_water_from_junction(
            &registries,
            &visibly_guarded,
            visibly_guarded.kobold_state().colony.as_ref().unwrap(),
            visibly_guarded
                .logistics()
                .player()
                .map(|player| player.position()),
        ),
        None,
        "a genuinely observed guard must still block the water approach"
    );
    let before = state.clone();
    assert_eq!(
        reachable_water_from_junction(
            &registries,
            &state,
            state.kobold_state().colony.as_ref().unwrap(),
            Some(player_position),
        ),
        Some((side, Some(far))),
        "water planning must not use a future intermediate viewpoint to reject a route"
    );
    assert_eq!(state, before);
    let fluid_before = calculate_fluid_volume_accounting(&state).unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();

    for _ in 0..6 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert_eq!(
        state
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .scout_position(),
        side,
        "the scout actually travels to its first water waypoint"
    );
    for _ in 0..5 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert_eq!(
        state
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .scout_position(),
        junction,
        "the scout detects the player from its new physical position and retreats"
    );
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        SCOUT_DRINK_VOLUME
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        fluid_before
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn scout_can_reach_water_beyond_its_normal_patrol_tip_and_replay_the_trip() {
    let (registries, mut state, [_, _, tip, _]) = water_route();
    let beyond_tip = VoxelCoord::new(tip.x() + 1, tip.y(), tip.z());
    add_traversable_edge_for_test(&mut state, tip, beyond_tip);
    let water = place_water(&registries, &mut state, beyond_tip, SCOUT_DRINK_VOLUME);
    assert_eq!(
        observed_route(&registries, &state),
        Some((tip, Some(beyond_tip))),
        "the normal patrol tip is a legitimate intermediate walking edge"
    );
    let fluid_before = calculate_fluid_volume_accounting(&state).unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();

    let mut reached_water = false;
    for _ in 0..1_400 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
        let colony = state.kobold_state().colony.as_ref().unwrap();
        reached_water |= colony.scout_position() == beyond_tip;
        if colony.last_drink_at.is_some() {
            break;
        }
    }
    assert!(
        reached_water,
        "water must be reached by actual walking edges"
    );
    assert!(
        state
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .last_drink_at
            .is_some(),
        "the visible water route must end in a physical drink"
    );
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        fluid_before
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn scout_chooses_a_full_side_drink_over_one_microliter_on_its_regular_patrol() {
    let (registries, mut state, [_, _, tip, side]) = water_route();
    let tiny = Volume::from_microliters(1);
    let tip_source = place_water(&registries, &mut state, tip, tiny);
    let full_source = place_water(&registries, &mut state, side, SCOUT_DRINK_VOLUME);
    assert_eq!(
        observed_route(&registries, &state),
        Some((side, None)),
        "a real one-edge complete serving must outrank a token drop on the regular route"
    );
    let total = calculate_fluid_volume_accounting(&state).unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(observed_route(&registries, &replay), Some((side, None)));
    for _ in 0..1_400 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
        if state
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .last_drink_at
            .is_some()
        {
            break;
        }
    }
    assert_eq!(state, replay);
    let colony = state.kobold_state().colony.as_ref().unwrap();
    assert!(
        colony.last_drink_at.is_some(),
        "the scout must finish a real hydration need"
    );
    assert_eq!(colony.partial_drink, Volume::ZERO);
    assert_eq!(
        state.fluid().get_store(tip_source).unwrap().stored_volume(),
        tiny
    );
    assert_eq!(
        state
            .fluid()
            .get_store(full_source)
            .unwrap()
            .stored_volume(),
        Volume::ZERO
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn full_two_edge_water_beats_a_tiny_nearby_serving_without_hidden_search() {
    let (registries, mut state, [_, _, tip, side]) = water_route();
    let far = VoxelCoord::new(side.x(), side.y(), side.z() + 1);
    add_traversable_edge_for_test(&mut state, side, far);
    let _near = place_water(&registries, &mut state, side, Volume::from_microliters(1));
    let _far = place_water(&registries, &mut state, far, SCOUT_DRINK_VOLUME);
    assert_eq!(
        observed_route(&registries, &state),
        Some((side, Some(far))),
        "a complete locally sighted serving warrants one additional traversable edge"
    );
    // Adding a complete source on the regular tip restores the cheaper route.
    let _tip = place_water(&registries, &mut state, tip, SCOUT_DRINK_VOLUME);
    assert_eq!(observed_route(&registries, &state), Some((tip, None)));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn scout_retains_its_patrol_tip_when_two_water_sources_supply_equal_full_drinks() {
    let (registries, mut state, [_, _, tip, side]) = water_route();
    let _tip_source = place_water(&registries, &mut state, tip, SCOUT_DRINK_VOLUME);
    let _side_source = place_water(&registries, &mut state, side, SCOUT_DRINK_VOLUME);
    assert_eq!(observed_route(&registries, &state), Some((tip, None)));
}

#[test]
fn thirsty_hungry_scout_takes_reachable_water_before_competing_forage() {
    let (registries, mut state, [_, junction, _, water_side]) = water_route();
    let food_side = VoxelCoord::new(junction.x(), junction.y(), junction.z() - 1);
    add_traversable_edge_for_test(&mut state, junction, food_side);
    let water = place_water(&registries, &mut state, water_side, SCOUT_DRINK_VOLUME);

    // Hunger is established by the first missed den meal, while thirst becomes
    // due later. Publish a fresh food source just before that deadline so
    // neither choice is hypothetical or based on a stale target.
    for _ in 0..979 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert!(state.kobold_state().colony.as_ref().unwrap().hungry);
    let offered_food = Mass::from_milligrams(300_000);
    let food = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        food_side,
        CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
        offered_food,
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_WILD_NUTS),
    )
    .unwrap();
    validate_create_surface_resources(&registries, &state, [food])
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let water_before = calculate_fluid_volume_accounting(&state).unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let mut first_branch = None;
    let mut drank = false;
    for _ in 0..150 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
        let colony = state.kobold_state().colony.as_ref().unwrap();
        let position = colony.scout_position();
        if first_branch.is_none() && (position == water_side || position == food_side) {
            first_branch = Some(position);
        }
        if colony.last_drink_at.is_some() {
            drank = true;
            break;
        }
    }
    assert_eq!(first_branch, Some(water_side));
    assert!(drank, "a water expedition must end with an actual drink");
    assert_eq!(
        state, replay,
        "saved continuation must choose the same physical route"
    );
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        state
            .surface()
            .available_resources_at(Some(food_side))
            .next()
            .unwrap()
            .remaining_mass(),
        offered_food,
        "unforaged food must remain in world custody"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        water_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn due_water_trip_preempts_industrial_extraction_at_junction_and_waypoint() {
    use crate::content::{ENERGY_ELECTRICAL_BUFFER, FORM_REINFORCEMENT, MATERIAL_COPPER};
    use crate::core::quantity::Energy;
    use crate::energy::add_energy_store_with_initial_for_fixture;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{place_energy_store_for_fixture, validate_allocate_ground_stockpile};

    let (registries, mut state, [den, junction, _, side]) = water_route();
    let far = VoxelCoord::new(side.x(), side.y(), side.z() + 1);
    add_traversable_edge_for_test(&mut state, side, far);
    let machine = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, machine, junction);

    while state.tick().value() < 979 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    let colony = state.kobold_state().colony.as_ref().unwrap();
    assert_eq!(colony.scout_position(), den);
    assert!(colony.mobilized_at.is_some());
    assert!(colony.hungry);

    // One real meal makes the scout fit for industrial work on this trip.
    // The watchman cannot take a second serving from an exhausted parcel.
    let meal = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        den,
        CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
        super::super::SCOUT_MEAL_MASS,
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_WILD_NUTS),
    )
    .unwrap();
    validate_create_surface_resources(&registries, &state, [meal])
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let water = place_water(&registries, &mut state, far, SCOUT_DRINK_VOLUME);
    let commodity = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);
    let mass = Mass::from_milligrams(100_000);
    let mut stores = Vec::new();
    for position in [junction, side] {
        let store = validate_allocate_ground_stockpile(&state, position, mass)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        deposit_lot_for_test(
            &registries,
            &mut state,
            store,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
        stores.push(store);
    }
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let water_total = calculate_fluid_volume_accounting(&state).unwrap();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();

    for (tick, position) in [(980, junction), (985, side), (990, far), (995, side)] {
        while state.tick().value() < tick {
            assert_eq!(
                advance_tick(&registries, &mut state).unwrap(),
                advance_tick(&registries, &mut replay).unwrap()
            );
        }
        let colony = state.kobold_state().colony.as_ref().unwrap();
        assert_eq!(
            colony.scout_position(),
            position,
            "water trip at tick {tick}"
        );
        assert!(!colony.hungry);
        for &store in &stores {
            assert_eq!(
                state
                    .inventory()
                    .get_stockpile(store)
                    .unwrap()
                    .get_mass(commodity),
                mass
            );
        }
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    }
    assert_eq!(
        state.fluid().get_store(water).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(state, replay);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        water_total
    );
}
