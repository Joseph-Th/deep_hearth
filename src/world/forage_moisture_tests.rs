//! Naturally seeded basin water, rooted fruit, and exact custody under drought.

use super::*;

use crate::content::{BLOCK_STATE_STONE, MATERIAL_BERRIES, build_registries};
use crate::core::quantity::Volume;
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
use crate::spatial::VoxelCoord;
use crate::surface::SurfaceResourceId;
use crate::world::{
    ChunkCoord, WorldGenerationSeed, validate_generate_chunk, validate_generate_player_neighborhood,
};

#[test]
fn spring_survey_selects_the_wettest_reachable_basin_at_spatial_boundaries() {
    let mut springs = vec![
        (VoxelCoord::new(13, 0, 0), 900_000),
        (VoxelCoord::new(0, 0, 13), 900_000),
        (VoxelCoord::new(0, 4, 0), 900_000),
        (VoxelCoord::new(12, 0, 12), 990_000),
        (VoxelCoord::new(12, 0, 0), 700_000),
        (VoxelCoord::new(-12, 0, 0), 100_000),
        (VoxelCoord::new(0, 0, 0), 400_000),
        (VoxelCoord::new(i64::MIN, 0, 0), 300_000),
        (VoxelCoord::new(i64::MAX, 0, 0), 600_000),
    ];
    // Remote springs with the same X coordinate must not contaminate a
    // local wettest-basin query or require a world-length Z scan.
    for z in -2_000_i64..=2_000 {
        if z.abs() > BASIN_ROOT_REACH_VOXELS as i64 {
            springs.push((VoxelCoord::new(0, 0, z), 1_000_000));
        }
    }
    let survey = RootMoistureSurvey::from_springs(springs);
    assert_eq!(
        survey.at_with_soil(VoxelCoord::new(0, 0, 0), |_| true),
        RootMoisture::Basin {
            fraction_ppm: 400_000
        },
        "a long soil path cannot outrank a nearer source with greater delivered potential"
    );
    assert_eq!(
        survey.at_with_soil(VoxelCoord::new(0, 4, 0), |_| true),
        RootMoisture::Basin {
            fraction_ppm: 900_000
        },
    );
    assert_eq!(
        survey.at_with_soil(VoxelCoord::new(i64::MIN, 0, 0), |_| true),
        RootMoisture::Basin {
            fraction_ppm: 300_000
        },
    );
    assert_eq!(
        survey.at_with_soil(VoxelCoord::new(i64::MAX, 0, 0), |_| true),
        RootMoisture::Basin {
            fraction_ppm: 600_000
        },
    );
    assert_eq!(
        survey.at_with_soil(VoxelCoord::new(50, 0, 0), |_| true),
        RootMoisture::NoBasin
    );
}

#[test]
fn soil_path_attenuates_moisture_and_cannot_cross_rock_or_unknown_cells() {
    let basin = VoxelCoord::new(0, 1, 0);
    let source = || RootMoistureSurvey::from_springs([(basin, 1_000_000)]);
    let soil = |cell: VoxelCoord| {
        cell.y() == 0 && (0..=10).contains(&cell.x()) && (0..=1).contains(&cell.z())
    };
    let plant = |x| VoxelCoord::new(x, 1, 0);
    let survey = source();
    assert_eq!(
        survey.at_with_soil(plant(0), soil),
        RootMoisture::Basin {
            fraction_ppm: 1_000_000
        }
    );
    assert_eq!(
        survey.at_with_soil(plant(3), soil),
        RootMoisture::Basin {
            fraction_ppm: 750_000
        }
    );
    assert_eq!(
        survey.at_with_soil(plant(6), soil),
        RootMoisture::Basin {
            fraction_ppm: 500_000
        }
    );
    let detour = |cell: VoxelCoord| soil(cell) && cell != VoxelCoord::new(2, 0, 0);
    assert_eq!(
        source().at_with_soil(plant(3), detour),
        RootMoisture::Basin {
            fraction_ppm: 583_333
        }
    );
    let disconnected = |cell: VoxelCoord| soil(cell) && cell.x() != 2;
    assert_eq!(
        source().at_with_soil(plant(3), disconnected),
        RootMoisture::NoBasin
    );
    assert_eq!(
        source().at_with_soil(plant(3), |_| false),
        RootMoisture::NoBasin
    );
}

#[test]
fn intact_detour_beats_a_short_path_through_thinned_soil() {
    let basin = VoxelCoord::new(0, 1, 0);
    let survey = || RootMoistureSurvey::from_springs([(basin, 1_000_000)]);
    let plant = VoxelCoord::new(3, 1, 0);
    let corridor = |cell: VoxelCoord| {
        if cell.y() != 0 || !(0..=3).contains(&cell.x()) || !(0..=1).contains(&cell.z()) {
            return None;
        }
        Some(if cell == VoxelCoord::new(2, 0, 0) {
            4
        } else {
            1
        })
    };
    assert_eq!(
        survey().at_with_cost(plant, corridor),
        RootMoisture::Basin {
            fraction_ppm: 583_333
        }
    );
    let no_detour = |cell: VoxelCoord| (cell.z() == 0).then(|| corridor(cell)).flatten();
    assert_eq!(
        survey().at_with_cost(plant, no_detour),
        RootMoisture::Basin {
            fraction_ppm: 500_000
        }
    );
    let exhausted = |cell: VoxelCoord| if cell.x() == 2 { None } else { no_detour(cell) };
    assert_eq!(
        survey().at_with_cost(plant, exhausted),
        RootMoisture::NoBasin
    );
}

#[test]
fn depleted_physical_soil_limits_crop_and_leaves_unspent_root_biomass() {
    let (registries, mut intact, source, basin) = rooted_basin();
    let plant = intact.surface().get(source).unwrap();
    let position = plant.position();
    let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
    let visible = plant.remaining_mass();
    let revision = intact.surface().revision() + 1;
    intact
        .surface_state_mut()
        .apply_gathering(source, visible, SimulationTick::ZERO, revision);
    let original_roots = intact.surface().get(source).unwrap().perennial_root_mass();
    let full = intact
        .world()
        .represented_mass_at(registries.world(), floor)
        .unwrap();
    assert_eq!(
        intact.world().block_at(floor),
        Some(crate::content::BLOCK_STATE_SOIL)
    );
    let mut half = intact.clone();
    let mut remnant = intact.clone();
    // Set up already-excavated terrain; the authoritative block mass and
    // original rooted identity remain unchanged by the later cycle.
    for (branch, retained) in [
        (&mut half, Mass::from_milligrams(full.milligrams() / 2)),
        (&mut remnant, Mass::from_milligrams(1)),
    ] {
        let revision = branch.world().revision();
        branch.world_state_mut().apply_excavated_cell_mass(
            revision,
            revision + 1,
            floor,
            crate::content::BLOCK_STATE_SOIL,
            full,
            retained,
        );
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    let full_potential =
        RootMoistureSurvey::observe(&intact).at(registries.world(), intact.world(), position);
    let half_potential =
        RootMoistureSurvey::observe(&half).at(registries.world(), half.world(), position);
    let ppm = |moisture| match moisture {
        RootMoisture::Basin { fraction_ppm } => fraction_ppm,
        RootMoisture::NoBasin => 0,
    };
    assert!(ppm(half_potential) < ppm(full_potential));
    assert_eq!(
        RootMoistureSurvey::observe(&remnant).at(registries.world(), remnant.world(), position),
        RootMoisture::NoBasin
    );
    let half_matter = calculate_matter_accounting(&half).unwrap().total();
    let remnant_matter = calculate_matter_accounting(&remnant).unwrap().total();
    let water = calculate_fluid_volume_accounting(&intact).unwrap();
    let intact_crop = ready_crop(&registries, &mut intact, source);
    let half_crop = ready_crop(&registries, &mut half, source);
    assert!(half_crop > Mass::ZERO && half_crop.milligrams() <= intact_crop.milligrams() / 2);
    apply_clock_advance(&mut remnant, intact.tick());
    let before = remnant.clone();
    assert_eq!(
        assess_forage_growth(
            &registries,
            &remnant,
            remnant.surface().get(source).unwrap()
        ),
        Err(ForageGrowthBlocker::InsufficientYield)
    );
    assert_eq!(remnant, before, "garden inspection must not draw water");
    apply_natural_forage_cycle(&registries, &mut remnant, intact.tick()).unwrap();
    let plant = remnant.surface().get(source).unwrap();
    assert_eq!(plant.lifecycle(), SurfaceResourceLifecycle::Depleted);
    assert_eq!(plant.perennial_root_mass(), original_roots);
    assert!(
        remnant
            .fluid()
            .spring_soil
            .get(&basin)
            .unwrap()
            .root_zone
            .is_none()
    );
    assert_eq!(
        calculate_matter_accounting(&half).unwrap().total(),
        half_matter
    );
    assert_eq!(
        calculate_matter_accounting(&remnant).unwrap().total(),
        remnant_matter
    );
    for branch in [&intact, &half, &remnant] {
        assert_eq!(calculate_fluid_volume_accounting(branch).unwrap(), water);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
}

#[test]
fn crop_and_water_settlement_respect_both_owner_revision_limits() {
    use crate::simulation::{TickError, advance_tick};
    use crate::surface::SurfaceResourceState;
    let (registries, mut original, source, basin) = rooted_basin();
    let crop = original.surface().get(source).unwrap().remaining_mass();
    let revision = original.surface().revision() + 1;
    original
        .surface_state_mut()
        .apply_gathering(source, crop, SimulationTick::ZERO, revision);
    let mut funded = original.clone();
    let funded_crop = ready_crop(&registries, &mut funded, source);
    let at = funded.tick();
    assert!(
        funded
            .fluid()
            .spring_soil
            .get(&basin)
            .unwrap()
            .root_zone
            .is_some()
    );
    let mut exhausted_surface = original.clone();
    let save = serde_json::to_value(SaveEnvelope::new(&registries, &exhausted_surface)).unwrap();
    let mut persisted = save["state"]["systems"]["surface"].clone();
    persisted["revision"] = serde_json::json!(u64::MAX);
    let mut surface: SurfaceResourceState = serde_json::from_value(persisted).unwrap();
    surface.rebuild_derived_indexes();
    *exhausted_surface.surface_state_mut() = surface;
    apply_clock_advance(&mut exhausted_surface, SimulationTick::new(at.value() - 1));
    let before = exhausted_surface.clone();
    assert_eq!(
        advance_tick(&registries, &mut exhausted_surface),
        Err(TickError::SurfaceRevisionExhausted)
    );
    assert_eq!(
        exhausted_surface, before,
        "a failed crop cannot withdraw water or partially advance the weather front"
    );

    // The optional moisture increase yields to the unavailable fluid
    // revision, while the finite dry crop may still settle normally.
    let mut exhausted_fluid = original;
    let mut saved = serde_json::to_value(exhausted_fluid.fluid()).unwrap();
    saved["revision"] = serde_json::json!(u64::MAX);
    let mut fluid: crate::fluid::FluidState = serde_json::from_value(saved).unwrap();
    fluid.rebuild_derived_indexes();
    *exhausted_fluid.fluid_state_mut() = fluid;
    let unchanged_fluid = exhausted_fluid.fluid().clone();
    let dry_crop = ready_crop(&registries, &mut exhausted_fluid, source);
    assert!(dry_crop > Mass::ZERO && dry_crop < funded_crop);
    assert_eq!(exhausted_fluid.fluid(), &unchanged_fluid);
    assert_eq!(validate_loaded_state(&registries, &exhausted_fluid), Ok(()));
}

#[test]
fn newly_withdrawn_crop_water_survives_a_returning_front_and_control_replay() {
    use crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use crate::simulation::{advance_control_tick, advance_tick};
    let (registries, mut state, source, basin) = rooted_basin();
    let fruit = state.surface().get(source).unwrap().remaining_mass();
    let revision = state.surface().revision() + 1;
    state
        .surface_state_mut()
        .apply_gathering(source, fruit, SimulationTick::ZERO, revision);
    let spring = state.fluid().spring_soil.get(&basin).unwrap().position;
    let seed = state.world().generation_profile().unwrap().seed();
    let at = (1..500)
        .map(|index| SimulationTick::new(index * FIELD_CHECK_TICKS))
        .find(|&at| {
            super::super::weather::spring_moisture_flux(&registries, &state, spring, at)
                == super::super::weather::SpringMoistureFlux::Returning
                && ripening_site_shade(
                    &registries,
                    &state,
                    state.surface().get(source).unwrap(),
                    seed,
                    Season::Spring,
                    at,
                )
                .is_some()
        })
        .expect("a generated root must have a viable returning front");
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let standing = state.fluid().get_store(basin).unwrap().stored_volume();
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut control = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let slow = advance_tick(&registries, &mut state).unwrap();
    let mut result = None;
    for _ in 0..CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick(&registries, &mut control).unwrap();
        if let Some(simulation) = outcome.simulation() {
            result = Some(simulation.clone());
        }
    }
    assert_eq!(result, Some(slow));
    assert_eq!(control, state);
    assert_eq!(
        state.surface().get(source).unwrap().lifecycle(),
        SurfaceResourceLifecycle::Available
    );
    let roots = state
        .fluid()
        .spring_soil
        .get(&basin)
        .unwrap()
        .root_zone
        .unwrap();
    assert!(roots.volume() > Volume::ZERO);
    assert_eq!(
        state.fluid().get_store(basin).unwrap().stored_volume(),
        standing.checked_sub(roots.volume()).unwrap()
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn exhausted_basin_does_not_make_a_rooted_crop_worse_than_no_basin() {
    let calendar = build_registries().core().calendar();
    let roots = Mass::from_milligrams(200_000_000);
    let original_fruit = Mass::from_milligrams(100_000_000);
    let crop = |moisture| ripened_crop(calendar, roots, original_fruit, moisture, 0);

    let no_basin = crop(RootMoisture::NoBasin);
    let empty_basin = crop(RootMoisture::Basin { fraction_ppm: 0 });
    let half_full = crop(RootMoisture::Basin {
        fraction_ppm: 500_000,
    });
    let full = crop(RootMoisture::Basin {
        fraction_ppm: 1_000_000,
    });

    assert_eq!(empty_basin, no_basin);
    assert!(no_basin < half_full && half_full < full);
    assert!(full <= roots);

    let maximum = Mass::from_milligrams(u64::MAX);
    let maximum_crop = ripened_crop(
        calendar,
        maximum,
        maximum,
        RootMoisture::Basin {
            fraction_ppm: 1_000_000,
        },
        0,
    );
    assert!(maximum_crop <= maximum);
}

fn rooted_basin() -> (
    Registries,
    AppState,
    SurfaceResourceId,
    crate::fluid::FluidStoreId,
) {
    let registries = build_registries();
    for seed_number in 0..160 {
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
        let spawn = VoxelCoord::new(
            0,
            super::super::generation::terrain_height(seed, 0, 0) + 1,
            0,
        );
        validate_admit_player(&registries, &state, spawn)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();

        let mut found = None;
        for source in state.surface().perennial_resources() {
            if source.commodity().material() != MATERIAL_BERRIES {
                continue;
            }
            let mut connected = state.fluid().spring_soil().filter_map(|(id, soil)| {
                let survey = RootMoistureSurvey::from_springs([(soil.position, 1_000_000)]);
                match survey.at(registries.world(), state.world(), source.position()) {
                    RootMoisture::Basin { fraction_ppm } if fraction_ppm > 0 => Some(id),
                    _ => None,
                }
            });
            if let Some(id) = connected.next()
                && connected.next().is_none()
                && state
                    .fluid()
                    .spring_soil
                    .get(&id)
                    .is_some_and(|soil| state.world().has_rootable_soil_floor(soil.position))
            {
                found = Some((source.id(), id));
                break;
            }
        }
        if let Some((source, id)) = found {
            return (registries, state, source, id);
        }
    }
    panic!("no original generated woodland has a rooted food patch close to a finite spring");
}

fn ready_crop(registries: &Registries, state: &mut AppState, source: SurfaceResourceId) -> Mass {
    let profile = state.world().generation_profile().unwrap();
    let origin = state.surface().get(source).unwrap().position();
    let since = state.tick();
    let habitat = habitat_at(profile.seed(), origin.x(), origin.z());
    let due = (1..50)
        .map(|index| SimulationTick::new(since.value() + index * FIELD_CHECK_TICKS))
        .find(|&at| {
            at.value().saturating_sub(since.value()) >= recovery_ticks(habitat)
                && (283_150..=303_150).contains(
                    &weather_at(registries, profile.seed().value(), origin, at)
                        .ambient_temperature()
                        .millikelvin(),
                )
        })
        .unwrap();
    crate::core::state::apply_clock_advance(state, due);
    let before = state.clone();
    let forecast =
        assess_forage_growth(registries, state, state.surface().get(source).unwrap()).unwrap();
    assert_eq!(
        forecast
            .total_crop
            .checked_sub(forecast.dry_crop)
            .unwrap()
            .milligrams(),
        forecast.water_uptake.microliters()
    );
    assert_eq!(*state, before, "yield forecast is read-only");
    apply_natural_forage_cycle(registries, state, due).unwrap();
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        forecast.total_crop
    );
    assert_eq!(
        state.surface().get(source).unwrap().lifecycle(),
        SurfaceResourceLifecycle::Available
    );
    state.surface().get(source).unwrap().remaining_mass()
}

#[test]
fn recovering_crop_forecast_preserves_the_recovery_gate_and_water() {
    let (registries, mut state, source, _) = rooted_basin();
    let seed = state.world().generation_profile().unwrap().seed();
    let at = (1..50)
        .map(|n| SimulationTick::new(n * FIELD_CHECK_TICKS))
        .find(|&at| {
            ripening_environment(
                &registries,
                &state,
                state.surface().get(source).unwrap(),
                seed,
                at,
            )
            .is_ok()
        })
        .expect("a viable spring front");
    apply_clock_advance(&mut state, at);
    let crop = state.surface().get(source).unwrap().remaining_mass();
    let revision = state.surface().revision() + 1;
    state
        .surface_state_mut()
        .apply_gathering(source, crop, at, revision);
    let plant = state.surface().get(source).unwrap();
    let before = state.clone();
    assert!(matches!(
        assess_forage_growth(&registries, &state, plant),
        Err(ForageGrowthBlocker::Recovery { .. })
    ));
    let forecast = assess_recovering_forage_yield(&registries, &state, plant).unwrap();
    assert!(forecast.total_crop > Mass::ZERO);
    assert_eq!(
        forecast
            .total_crop
            .checked_sub(forecast.dry_crop)
            .unwrap()
            .milligrams(),
        forecast.water_uptake.microliters()
    );
    assert_eq!(state, before);
    apply_natural_forage_cycle(&registries, &mut state, at).unwrap();
    assert_eq!(
        state.surface().get(source).unwrap().lifecycle(),
        SurfaceResourceLifecycle::Depleted
    );
    assert_eq!(state.fluid(), before.fluid());
}

#[test]
fn moving_actual_spring_water_to_a_container_reduces_neighboring_fruit_yield() {
    let (registries, mut watered, source, basin) = rooted_basin();
    let plant = watered.surface().get(source).unwrap().position();
    let spring_position = watered
        .fluid()
        .spring_soil()
        .find(|(id, _)| *id == basin)
        .unwrap()
        .1
        .position;
    let full_potential =
        RootMoistureSurvey::observe(&watered).at(registries.world(), watered.world(), plant);
    let RootMoisture::Basin {
        fraction_ppm: full_ppm,
    } = full_potential
    else {
        panic!("a generated connected root must have a physical seepage path");
    };
    assert!(full_ppm > 0 && full_ppm < 1_000_000);

    let first_crop = watered.surface().get(source).unwrap().remaining_mass();
    let next_revision = watered.surface().revision() + 1;
    watered.surface_state_mut().apply_gathering(
        source,
        first_crop,
        SimulationTick::ZERO,
        next_revision,
    );
    let matter_baseline = calculate_matter_accounting(&watered).unwrap().total();
    let water_baseline = calculate_fluid_volume_accounting(&watered).unwrap();
    let heat_baseline = calculate_explicit_energy_accounting(&registries, &watered)
        .unwrap()
        .fluid_material_thermal();
    let mut drought = watered.clone();

    // Relocate existing source water by the player's canonical two-store
    // transfer; there is no test-only emptying, water deletion or loot reset.
    relocate_player_for_test(&mut drought, spring_position);
    let standing = drought.fluid().get_store(basin).unwrap().stored_volume();
    let container = add_fluid_store(&mut drought, standing).unwrap();
    validate_place_fluid_store(&drought, container, spring_position)
        .unwrap()
        .commit(&mut drought)
        .unwrap();
    let moved = validate_transfer_fluid_between_local_stores(
        &registries,
        &drought,
        basin,
        container,
        standing,
    )
    .unwrap();
    let _ = moved.commit(&mut drought).unwrap();
    assert_eq!(
        drought.fluid().get_store(basin).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        RootMoistureSurvey::observe(&drought).at(registries.world(), drought.world(), plant),
        RootMoisture::Basin { fraction_ppm: 0 }
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&drought).unwrap(),
        water_baseline
    );
    assert_eq!(
        calculate_matter_accounting(&drought).unwrap().total(),
        matter_baseline
    );

    // The same canonical transfer can put every microliter back in the
    // original basin. A vessel at this position cannot hydrate a root by
    // mere proximity; only restored natural custody does.
    let mut refilled = drought.clone();
    let returned = validate_transfer_fluid_between_local_stores(
        &registries,
        &refilled,
        container,
        basin,
        standing,
    )
    .unwrap();
    let _ = returned.commit(&mut refilled).unwrap();
    assert_eq!(
        RootMoistureSurvey::observe(&refilled).at(registries.world(), refilled.world(), plant),
        full_potential
    );
    let mut half_full = drought.clone();
    let half = Volume::from_microliters(standing.microliters() / 2);
    let partial = validate_transfer_fluid_between_local_stores(
        &registries,
        &half_full,
        container,
        basin,
        half,
    )
    .unwrap();
    let _ = partial.commit(&mut half_full).unwrap();
    let RootMoisture::Basin { fraction_ppm } =
        RootMoistureSurvey::observe(&half_full).at(registries.world(), half_full.world(), plant)
    else {
        panic!("half-filled spring must retain its original natural basin identity");
    };
    assert!(fraction_ppm.abs_diff(full_ppm / 2) <= 1);

    for (branch, expected) in [
        (&watered, full_ppm),
        (&drought, 0),
        (&half_full, fraction_ppm),
        (&refilled, full_ppm),
    ] {
        let before = branch.clone();
        let sites = assess_forage_sites(&registries, branch, [plant]);
        assert_eq!(sites[&plant].soil_ppm, 1_000_000);
        assert_eq!(sites[&plant].seepage_ppm, Some(expected));
        assert_eq!(*branch, before);
    }

    let watered_crop = ready_crop(&registries, &mut watered, source);
    let drought_crop = ready_crop(&registries, &mut drought, source);
    let restored_crop = ready_crop(&registries, &mut refilled, source);
    let half_crop = ready_crop(&registries, &mut half_full, source);
    assert!(
        watered_crop > drought_crop,
        "draining real nearby spring water must reduce the next edible crop"
    );
    assert_eq!(
        restored_crop, watered_crop,
        "returning water to the natural basin should restore the same fruit yield"
    );
    assert!(
        drought_crop < half_crop && half_crop < watered_crop,
        "fruit yield should reflect partial physical water depletion"
    );
    // The extra crop must be physically funded, not just correlated with a
    // water label. Only the selected shrub was depleted on this first front.
    for (state, crop, original_surface) in [
        (&watered, watered_crop, standing),
        (&drought, drought_crop, Volume::ZERO),
        (&refilled, restored_crop, standing),
        (&half_full, half_crop, half),
    ] {
        let expected =
            Volume::from_microliters(crop.checked_sub(drought_crop).unwrap().milligrams());
        let roots = state.fluid().spring_soil.get(&basin).unwrap().root_zone;
        assert_eq!(
            roots.map_or(Volume::ZERO, crate::fluid::FluidContents::volume),
            expected
        );
        assert_eq!(
            state.fluid().get_store(basin).unwrap().stored_volume(),
            original_surface.checked_sub(expected).unwrap()
        );
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, state)
                .unwrap()
                .fluid_material_thermal(),
            heat_baseline
        );
    }
    for state in [&watered, &drought, &refilled, &half_full] {
        assert_eq!(
            calculate_matter_accounting(state).unwrap().total(),
            matter_baseline
        );
        assert_eq!(
            calculate_fluid_volume_accounting(state).unwrap(),
            water_baseline
        );
        assert_eq!(validate_loaded_state(&registries, state), Ok(()));
    }
    // Retained root water is saved at its exact thermal state and becomes
    // available again only on a subsequent admissible discharge front.
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &watered)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, watered);
    let root_water = watered
        .fluid()
        .spring_soil
        .get(&basin)
        .unwrap()
        .root_zone
        .unwrap()
        .volume();
    let at = (1..500)
        .map(|index| SimulationTick::new(watered.tick().value() + index * FIELD_CHECK_TICKS))
        .find(|&at| {
            super::super::weather::spring_moisture_flux(&registries, &watered, spring_position, at)
                == super::super::weather::SpringMoistureFlux::Returning
        })
        .unwrap();
    let before_return = watered.fluid().get_store(basin).unwrap().stored_volume();
    let returned = root_water.min(Volume::from_microliters(250_000));
    for branch in [&mut watered, &mut replay] {
        apply_clock_advance(branch, at);
        let plan = crate::fluid::decide_natural_water_cycle(&registries, branch, at).unwrap();
        crate::fluid::apply_natural_water_cycle(branch, plan);
        assert_eq!(
            branch.fluid().get_store(basin).unwrap().stored_volume(),
            before_return.checked_add(returned).unwrap()
        );
        assert_eq!(
            branch
                .fluid()
                .spring_soil
                .get(&basin)
                .unwrap()
                .root_zone
                .map_or(Volume::ZERO, crate::fluid::FluidContents::volume),
            root_water.checked_sub(returned).unwrap()
        );
        assert_eq!(
            calculate_fluid_volume_accounting(branch).unwrap(),
            water_baseline
        );
        assert_eq!(
            calculate_explicit_energy_accounting(&registries, branch)
                .unwrap()
                .fluid_material_thermal(),
            heat_baseline
        );
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(replay, watered);
}

#[test]
fn water_stored_beneath_a_dry_looking_spring_remains_available_to_roots() {
    let (registries, mut state, source, basin) = rooted_basin();
    let location = state.surface().get(source).unwrap().position();
    let natural = state
        .fluid()
        .spring_soil()
        .find(|(id, _)| *id == basin)
        .unwrap()
        .1
        .position;
    let seed = state.world().generation_profile().unwrap().seed().value();
    let drying_front = (1..90)
        .map(|front| SimulationTick::new(front * FIELD_CHECK_TICKS))
        .find(|&at| {
            super::super::weather::spring_moisture_flux(&registries, &state, natural, at)
                == super::super::weather::SpringMoistureFlux::Drying
                && (283_150..=303_150).contains(
                    &weather_at(&registries, seed, location, at)
                        .ambient_temperature()
                        .millikelvin(),
                )
                && state.fluid().spring_soil().all(|(_, soil)| {
                    matches!(
                        weather_at(&registries, seed, soil.position, at).precipitation(),
                        crate::world::Precipitation::Dry | crate::world::Precipitation::Snow
                    )
                })
        })
        .expect("actual seeded weather should provide a drying front without liquid rainfall");
    let original_potential =
        RootMoistureSurvey::observe(&state).at(registries.world(), state.world(), location);
    let original_water = calculate_fluid_volume_accounting(&state).unwrap();
    let previous = state.fluid().get_store(basin).unwrap().stored_volume();
    crate::core::state::apply_clock_advance(&mut state, drying_front);
    let plan = crate::fluid::decide_natural_water_cycle(&registries, &state, drying_front).unwrap();
    crate::fluid::apply_natural_water_cycle(&mut state, plan);
    assert_eq!(
        state
            .fluid()
            .get_store(basin)
            .unwrap()
            .stored_volume()
            .microliters(),
        previous.microliters() - 250_000,
    );
    assert_eq!(
        state
            .fluid()
            .spring_soil()
            .find(|(id, _)| *id == basin)
            .unwrap()
            .1
            .soaked,
        Volume::from_microliters(250_000)
    );
    assert_eq!(
        RootMoistureSurvey::observe(&state).at(registries.world(), state.world(), location),
        original_potential
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        original_water
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
