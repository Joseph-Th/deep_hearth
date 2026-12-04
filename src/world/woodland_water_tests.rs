//! End-to-end woodland uptake, finite water, replay and protected work.

use super::*;
use crate::content::{BLOCK_STATE_SOIL, BLOCK_STATE_STONE, build_registries};
use crate::core::quantity::Mass;
use crate::core::state::{apply_clock_advance, validate_loaded_state};
use crate::energy::calculate_explicit_energy_accounting;
use crate::fluid::{
    add_fluid_store, calculate_fluid_volume_accounting,
    validate_transfer_fluid_between_local_stores,
};
use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, validate_generate_chunk,
    validate_generate_player_neighborhood,
};

fn rooted_tree() -> (
    Registries,
    AppState,
    VoxelCoord,
    VoxelCoord,
    VoxelCoord,
    FluidStoreId,
) {
    let registries = build_registries();
    for number in 0..256 {
        let seed = WorldGenerationSeed::new(number);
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
        let spawn = VoxelCoord::new(
            0,
            super::super::generation::terrain_height(seed, 0, 0) + 1,
            0,
        );
        let Ok(admit) = validate_admit_player(&registries, &state, spawn) else {
            continue;
        };
        admit.commit(&mut state).unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let candidates = state.world().trees().copied().collect::<Vec<_>>();
        for tree in candidates {
            if tree.initial_wood().milligrams() != 8_000_000 {
                continue;
            }
            let root = tree.root();
            let mut sources = root_water_sources(&state).filter(|&(position, ppm)| {
                let survey = RootMoistureSurvey::from_springs([(position, ppm)]);
                matches!(survey.best_at(registries.world(), state.world(), root).0, RootMoisture::Basin { fraction_ppm } if fraction_ppm > 0)
            });
            let Some((basin, _)) = sources.next() else {
                continue;
            };
            if sources.next().is_some()
                || root.x().abs_diff(basin.x()) + root.z().abs_diff(basin.z()) < 3
            {
                continue;
            }
            let id = state
                .fluid()
                .spring_soil()
                .find(|(_, soil)| soil.position == basin)
                .unwrap()
                .0;
            drop(sources);
            for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let player = VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz);
                let to = VoxelCoord::new(root.x() + 2 * dx, root.y(), root.z() + 2 * dz);
                if !state
                    .world()
                    .has_standing_clearance(registries.world(), player)
                {
                    continue;
                }
                relocate_player_for_test(&mut state, player);
                if super::super::validate_transplant_juvenile(&registries, &state, root, to).is_ok()
                {
                    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
                    return (registries, state, root, to, basin, id);
                }
            }
        }
    }
    panic!(
        "natural generation must contain a reachable juvenile near a single soil-connected spring"
    );
}

fn replay(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

fn drain(
    registries: &Registries,
    state: &mut AppState,
    basin: VoxelCoord,
    store: FluidStoreId,
) -> (FluidStoreId, Volume) {
    let original = state.logistics().player().unwrap().position();
    relocate_player_for_test(state, basin);
    let standing = state.fluid().get_store(store).unwrap().stored_volume();
    let container = add_fluid_store(state, standing).unwrap();
    validate_place_fluid_store(state, container, basin)
        .unwrap()
        .commit(state)
        .unwrap();
    let _ =
        validate_transfer_fluid_between_local_stores(registries, state, store, container, standing)
            .unwrap()
            .commit(state)
            .unwrap();
    relocate_player_for_test(state, original);
    (container, standing)
}

#[test]
fn daily_water_uptake_uses_real_connected_spring_and_conserves_all_owners() {
    let (registries, mut wet, root, _, basin, store) = rooted_tree();
    let original = *wet.world().tree_at(root).unwrap();
    let at = SimulationTick::new(WOODLAND_WATER_TICKS);
    let mut dry = wet.clone();
    drain(&registries, &mut dry, basin, store);
    assert_eq!(
        dry.fluid().get_store(store).unwrap().stored_volume(),
        Volume::ZERO
    );
    let mut half = dry.clone();
    let vessel = half
        .logistics()
        .fluid_stores_at(basin)
        .find(|id| *id != store)
        .unwrap();
    let original_position = half.logistics().player().unwrap().position();
    relocate_player_for_test(&mut half, basin);
    let amount = Volume::from_microliters(
        half.fluid()
            .get_store(vessel)
            .unwrap()
            .stored_volume()
            .microliters()
            / 2,
    );
    let _ = validate_transfer_fluid_between_local_stores(&registries, &half, vessel, store, amount)
        .unwrap()
        .commit(&mut half)
        .unwrap();
    relocate_player_for_test(&mut half, original_position);
    let water = calculate_fluid_volume_accounting(&wet).unwrap();
    let energy = calculate_explicit_energy_accounting(&registries, &wet)
        .unwrap()
        .fluid_material_thermal();
    let matter = calculate_matter_accounting(&wet).unwrap().total();
    for state in [&mut wet, &mut dry, &mut half] {
        apply_clock_advance(state, SimulationTick::new(at.value() - 1));
        assert_eq!(validate_loaded_state(&registries, state), Ok(()));
        let mut control = replay(&registries, state);
        let _ = advance_tick(&registries, state).unwrap();
        for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
            let _ = advance_control_tick(&registries, &mut control).unwrap();
        }
        assert_eq!(*state, control);
        assert_eq!(state.tick(), at);
        assert_eq!(calculate_fluid_volume_accounting(state).unwrap(), water);
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, state)
                .unwrap()
                .fluid_material_thermal(),
            energy
        );
        assert_eq!(calculate_matter_accounting(state).unwrap().total(), matter);
        assert_eq!(validate_loaded_state(&registries, state), Ok(()));
        assert_eq!(*state, replay(&registries, state));
    }
    let wood = |state: &AppState| state.world().tree_at(root).unwrap().wood_at(at);
    assert_eq!(wood(&dry), original.wood_at(at));
    assert!(wood(&half) > wood(&dry));
    assert!(wood(&wet) > wood(&half));
    let receipt = wet
        .world()
        .woodland_water()
        .find(|receipt| receipt.root == root)
        .unwrap();
    assert_eq!(
        (receipt.basin, receipt.store, receipt.at),
        (basin, store, at)
    );
    assert!(!receipt.water.is_zero());
    let gained = wood(&wet).checked_sub(wood(&dry)).unwrap();
    assert!(gained.milligrams() <= receipt.water.microliters());
    let soil = wet
        .fluid()
        .spring_soil()
        .find(|(id, _)| *id == store)
        .unwrap()
        .1;
    assert!(soil.root_zone.unwrap().volume() >= receipt.water);
    let total = wet
        .world()
        .woodland_water()
        .filter(|receipt| receipt.store == store)
        .map(|receipt| u128::from(receipt.water.microliters()))
        .sum::<u128>();
    assert_eq!(soil.woodland_withdrawn_ul, total);
    let already = wet.clone();
    apply_natural_woodland_water_cycle(&registries, &mut wet, at);
    assert_eq!(wet, already, "a pulse cannot be paid twice");
}

#[test]
fn water_growth_survives_relocation_soil_damage_and_felling_with_audited_history() {
    let (registries, mut state, root, to, _, _) = rooted_tree();
    let at = SimulationTick::new(WOODLAND_WATER_TICKS);
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let _ = advance_tick(&registries, &mut state).unwrap();
    let tree = *state.world().tree_at(root).unwrap();
    assert_eq!(tree.last_water_at(), at);
    let wood = tree.wood_at(at);
    let _ = super::super::validate_transplant_juvenile(&registries, &state, root, to)
        .unwrap()
        .commit(&registries, &mut state)
        .unwrap();
    assert_eq!(state.world().tree_at(to).unwrap().wood_at(at), wood);
    assert_eq!(state, replay(&registries, &state));

    // Severe excavation interrupts the actual soil network and stops both
    // baseline and water-backed growth, without deleting acquired biomass.
    let floor = VoxelCoord::new(to.x(), to.y() - 1, to.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    // The former root's historical path is no longer present. Replaying
    // the paid pulse must recover the prior soil from its cut receipt.
    let former = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        former,
        BLOCK_STATE_SOIL,
        full,
        Mass::ZERO,
        at,
    );
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        Mass::from_milligrams(1),
        at,
    );
    let next = SimulationTick::new(at.value() * 2);
    apply_clock_advance(&mut state, next);
    apply_natural_woodland_water_cycle(&registries, &mut state, next);
    assert_eq!(state.world().tree_at(to).unwrap().wood_at(next), wood);
    assert_eq!(state.world().tree_at(to).unwrap().last_water_at(), at);
    assert_eq!(state, replay(&registries, &state));

    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let world = &saved["state"]["systems"]["world"];
    let index = world["woodland_water"]
        .as_array()
        .unwrap()
        .iter()
        .position(|receipt| receipt["origin"] == serde_json::to_value(root).unwrap())
        .unwrap();
    for field in ["water", "at", "store"] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["woodland_water"][index][field] =
            serde_json::json!(u64::MAX);
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "forged {field}"
        );
    }
    let mut forged = saved.clone();
    let receipts = forged["state"]["systems"]["world"]["woodland_water"]
        .as_array_mut()
        .unwrap();
    receipts.insert(index, receipts[index].clone());
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut forged = saved.clone();
    let trees = forged["state"]["systems"]["world"]["trees"]
        .as_array_mut()
        .unwrap();
    let entry = trees
        .iter_mut()
        .find(|entry| entry["root"] == serde_json::to_value(to).unwrap())
        .unwrap();
    entry["water_uptake_ul"] = serde_json::json!(0);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );

    let mut forged = saved.clone();
    let water_store = world["woodland_water"][index]["store"]
        .as_u64()
        .unwrap()
        .to_string();
    forged["state"]["systems"]["fluid"]["spring_soil"][water_store]["woodland_withdrawn_ul"] =
        serde_json::json!(0);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );

    let mut loaded = replay(&registries, &state);
    for branch in [&mut state, &mut loaded] {
        let before = calculate_matter_accounting(branch).unwrap().total();
        let felled = super::super::felling::validate_fell_tree(&registries, branch, to)
            .unwrap()
            .commit(branch)
            .unwrap();
        assert_eq!(felled.wood(), wood);
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), before);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
        assert_eq!(*branch, replay(&registries, branch));
    }
    assert_eq!(state, loaded);
}

#[test]
fn an_intact_root_floor_without_a_conductive_path_has_no_water_bonus() {
    let (registries, mut state, root, _, _, _) = rooted_tree();
    let original = *state.world().tree_at(root).unwrap();
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    // Leave the supporting floor untouched, but thin every adjacent soil
    // cell below the minimum conductive mass. A basin cannot deliver water
    // merely because its horizontal coordinate lies within the root radius.
    for (dx, dy, dz) in [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0)] {
        let cell = VoxelCoord::new(floor.x() + dx, floor.y() + dy, floor.z() + dz);
        if state.world().block_at(cell) == Some(BLOCK_STATE_SOIL) {
            let revision = state.world().revision();
            state.world_state_mut().apply_timed_excavated_cell_mass(
                revision,
                revision + 1,
                cell,
                BLOCK_STATE_SOIL,
                full,
                Mass::from_milligrams(1),
                SimulationTick::ZERO,
            );
        }
    }
    assert_eq!(state.world().tree_at(root), Some(&original));
    assert_eq!(
        RootMoistureSurvey::observe(&state)
            .best_at(registries.world(), state.world(), root)
            .0,
        RootMoisture::NoBasin
    );
    let at = SimulationTick::new(WOODLAND_WATER_TICKS);
    apply_clock_advance(&mut state, at);
    apply_natural_woodland_water_cycle(&registries, &mut state, at);
    assert_eq!(state.world().tree_at(root), Some(&original));
    assert_eq!(state, replay(&registries, &state));
}

#[test]
fn daily_pulse_does_not_change_an_admitted_chopping_schedule() {
    use crate::content::{
        EQUIPMENT_STONE_WOODWORKING_ADZE, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE, MATERIAL_WOOD,
    };
    use crate::core::quantity::Temperature;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{
        PlayerActiveSelection, validate_pickup_equipment, validate_set_active_selection,
    };
    use crate::material::CommodityKey;

    let (registries, mut state, root, _, _, _) = rooted_tree();
    let carried = state.logistics().player().unwrap().carried_stockpile();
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
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let adze = validate_assemble_equipment(
        &registries,
        &state,
        EQUIPMENT_STONE_WOODWORKING_ADZE,
        carried,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    validate_pickup_equipment(&registries, &state, adze)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::Equipment(adze)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let at = SimulationTick::new(WOODLAND_WATER_TICKS);
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let original = *state.world().tree_at(root).unwrap();
    let work = super::super::validate_start_player_tree_felling(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(work.completes_at() > at);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let _ = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(state.tick(), at);
    assert_eq!(state.world().tree_at(root), Some(&original));
    assert!(
        state
            .world()
            .woodland_water()
            .all(|receipt| receipt.root != root)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let mut loaded = replay(&registries, &state);
    for branch in [&mut state, &mut loaded] {
        let mut result = None;
        while branch.tick() < work.completes_at() {
            let outcome = advance_tick(&registries, branch).unwrap();
            if let Some(felled) = outcome.tree_felling() {
                result = Some(felled);
            }
        }
        assert_eq!(
            result.unwrap().wood(),
            original.wood_at(work.completes_at())
        );
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), matter);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, loaded);
}

#[test]
fn roof_winter_and_reserved_world_revision_block_optional_water_growth() {
    let (registries, state, root, _, _, _) = rooted_tree();
    let at = SimulationTick::new(WOODLAND_WATER_TICKS);
    let mut roofed = state.clone();
    let roof = VoxelCoord::new(root.x(), root.y() + 2, root.z());
    super::super::set_generated_block_for_test(
        registries.world(),
        &mut roofed,
        roof,
        BLOCK_STATE_STONE,
    );
    apply_clock_advance(&mut roofed, at);
    apply_natural_woodland_water_cycle(&registries, &mut roofed, at);
    assert_eq!(roofed.world().tree_at(root), state.world().tree_at(root));
    assert_eq!(roofed.world().block_at(roof), Some(BLOCK_STATE_STONE));
    let mut winter = state.clone();
    let at_winter =
        SimulationTick::new(super::super::trees::WOODLAND_SEASON_TICKS * 3 + WOODLAND_WATER_TICKS);
    apply_clock_advance(&mut winter, at_winter);
    apply_natural_woodland_water_cycle(&registries, &mut winter, at_winter);
    assert_eq!(winter.world().tree_at(root), state.world().tree_at(root));

    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    encoded["state"]["systems"]["world"]["revision"] = serde_json::json!(u64::MAX);
    let mut exhausted = serde_json::from_value::<LoadedSaveEnvelope>(encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    apply_clock_advance(&mut exhausted, at);
    let before = exhausted.clone();
    apply_natural_woodland_water_cycle(&registries, &mut exhausted, at);
    assert_eq!(exhausted, before);
    assert_eq!(exhausted.world().block_at(root), Some(BlockStateId::AIR));
}

#[test]
fn finite_spring_depletion_causes_recoverable_stress_and_then_exact_mortality() {
    use super::super::woodland_drought::apply_natural_woodland_hydric_cycle;
    use super::super::woodland_population::{MortalityCause, POPULATION_TICKS};
    let (registries, mut wet, root, _, basin, store) = rooted_tree();
    let first = SimulationTick::new(POPULATION_TICKS);
    let initial = *wet.world().tree_at(root).unwrap();
    apply_clock_advance(&mut wet, first);
    apply_natural_woodland_hydric_cycle(&registries, &mut wet, first);
    let healthy = *wet.world().tree_at(root).unwrap();
    assert!(
        healthy.hydric().reliant,
        "adequate finite spring must establish reliance"
    );
    assert_eq!(healthy.hydric().stress, 0);
    assert_eq!(healthy.wood_at(first), initial.wood_at(first));
    assert_eq!(wet, replay(&registries, &wet));

    let volume = calculate_fluid_volume_accounting(&wet).unwrap();
    let matter = calculate_matter_accounting(&wet).unwrap().total();
    let energy = calculate_explicit_energy_accounting(&registries, &wet)
        .unwrap()
        .fluid_material_thermal();
    let mut dry = wet.clone();
    let (vessel, stored) = drain(&registries, &mut dry, basin, store);
    let second = SimulationTick::new(2 * POPULATION_TICKS);
    for state in [&mut wet, &mut dry] {
        apply_clock_advance(state, SimulationTick::new(second.value() - 1));
        let mut control = replay(&registries, state);
        let _ = advance_tick(&registries, state).unwrap();
        for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
            let _ = advance_control_tick(&registries, &mut control).unwrap();
        }
        assert_eq!(*state, control);
        assert_eq!(calculate_fluid_volume_accounting(state).unwrap(), volume);
        assert_eq!(calculate_matter_accounting(state).unwrap().total(), matter);
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, state)
                .unwrap()
                .fluid_material_thermal(),
            energy
        );
    }
    let stressed = *dry.world().tree_at(root).unwrap();
    let wet_tree = *wet.world().tree_at(root).unwrap();
    assert_eq!(stressed.hydric().stress, 2);
    assert_eq!(wet_tree.hydric().stress, 0);
    assert_eq!(stressed.hydric().productivity_ppm(), 750_000);
    let third = SimulationTick::new(3 * POPULATION_TICKS);
    let full_rate = stressed.with_hydric(second, wet_tree.hydric());
    assert!(full_rate.is_none(), "a sample cannot rewrite its own tick");
    assert!(stressed.wood_at(third) < wet_tree.wood_at(third));
    assert!(stressed.wanted_water(third, 1_000_000) < wet_tree.wanted_water(third, 1_000_000));

    // The same finite water can be returned by an ordinary local transfer;
    // no source is spawned and previously missed growth is not awarded.
    let mut recovered = dry.clone();
    let position = recovered.logistics().player().unwrap().position();
    relocate_player_for_test(&mut recovered, basin);
    let _ = validate_transfer_fluid_between_local_stores(
        &registries,
        &recovered,
        vessel,
        store,
        stored,
    )
    .unwrap()
    .commit(&mut recovered)
    .unwrap();
    relocate_player_for_test(&mut recovered, position);
    apply_clock_advance(&mut recovered, third);
    let wood = recovered.world().tree_at(root).unwrap().wood_at(third);
    apply_natural_woodland_hydric_cycle(&registries, &mut recovered, third);
    let tree = *recovered.world().tree_at(root).unwrap();
    assert_eq!(tree.hydric().stress, 0);
    assert_eq!(tree.wood_at(third), wood);
    assert_eq!(
        calculate_fluid_volume_accounting(&recovered).unwrap(),
        volume
    );
    assert_eq!(recovered, replay(&registries, &recovered));

    for month in 3..=5 {
        let at = SimulationTick::new(month * POPULATION_TICKS);
        apply_clock_advance(&mut dry, at);
        apply_natural_woodland_hydric_cycle(&registries, &mut dry, at);
        let tree = *dry.world().tree_at(root).unwrap();
        assert_eq!(tree.hydric().stress, ((month - 1) * 2) as u8);
        let before = tree.wood_at(at);
        super::super::apply_natural_woodland_population_cycle(&registries, &mut dry, at);
        if month < 5 {
            assert!(dry.world().tree_at(root).is_some());
        } else {
            assert!(dry.world().tree_at(root).is_none());
            let record = dry
                .world()
                .felled_trees()
                .find(|record| record.root() == root)
                .unwrap();
            let death = record.natural_death().unwrap();
            assert_eq!(death.cause, MortalityCause::Drought);
            assert_eq!(death.wood, before);
            assert_eq!(
                dry.surface().get(death.drop).unwrap().remaining_mass(),
                before
            );
        }
        assert_eq!(calculate_fluid_volume_accounting(&dry).unwrap(), volume);
        assert_eq!(calculate_matter_accounting(&dry).unwrap().total(), matter);
        assert_eq!(dry, replay(&registries, &dry));
    }

    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &dry)).unwrap();
    let index = dry
        .world()
        .woodland_hydric()
        .iter()
        .position(|receipt| receipt.root == root)
        .unwrap();
    for (field, value) in [
        ("delivered_ppm", serde_json::json!(1_000_001)),
        ("store", serde_json::json!(u64::MAX)),
        ("available_ppm", serde_json::json!(0)),
    ] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["woodland_hydric"][index]["source"][field] = value;
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "{field}"
        );
    }
    let mut forged = saved;
    forged["state"]["systems"]["world"]["woodland_hydric"]
        .as_array_mut()
        .unwrap()
        .remove(index);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
}

#[test]
fn lost_soil_connectivity_does_not_erase_established_water_dependency() {
    use super::super::woodland_drought::apply_natural_woodland_hydric_cycle;
    use super::super::woodland_population::POPULATION_TICKS;
    let (registries, mut state, root, _, _, _) = rooted_tree();
    let first = SimulationTick::new(POPULATION_TICKS);
    apply_clock_advance(&mut state, first);
    apply_natural_woodland_hydric_cycle(&registries, &mut state, first);
    assert!(state.world().tree_at(root).unwrap().hydric().reliant);
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    for (dx, dy, dz) in [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0)] {
        let cell = VoxelCoord::new(floor.x() + dx, floor.y() + dy, floor.z() + dz);
        if state.world().block_at(cell) == Some(BLOCK_STATE_SOIL) {
            let revision = state.world().revision();
            state.world_state_mut().apply_timed_excavated_cell_mass(
                revision,
                revision + 1,
                cell,
                BLOCK_STATE_SOIL,
                full,
                Mass::from_milligrams(1),
                first,
            );
        }
    }
    let second = SimulationTick::new(2 * POPULATION_TICKS);
    apply_clock_advance(&mut state, second);
    apply_natural_woodland_hydric_cycle(&registries, &mut state, second);
    let tree = state.world().tree_at(root).unwrap();
    assert_eq!(tree.root_soil_ppm(), 1_000_000);
    assert_eq!(tree.hydric().stress, 2);
    let receipt = state
        .world()
        .woodland_hydric()
        .iter()
        .find(|r| r.root == root && r.at == second)
        .unwrap();
    assert!(receipt.source.is_none());
    assert_eq!(state, replay(&registries, &state));
    let once = state.clone();
    apply_natural_woodland_hydric_cycle(&registries, &mut state, second);
    assert_eq!(state, once);
}
