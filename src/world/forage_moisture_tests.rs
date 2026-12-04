//! Naturally seeded basin water, rooted fruit, and exact custody under drought.

use super::*;

use crate::content::{BLOCK_STATE_STONE, MATERIAL_BERRIES, build_registries};
use crate::core::quantity::Volume;
use crate::core::state::validate_loaded_state;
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
                match survey.at(state.world(), source.position()) {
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
    apply_natural_forage_cycle(registries, state, due).unwrap();
    assert_eq!(
        state.surface().get(source).unwrap().lifecycle(),
        SurfaceResourceLifecycle::Available
    );
    state.surface().get(source).unwrap().remaining_mass()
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
    let full_potential = RootMoistureSurvey::observe(&watered).at(watered.world(), plant);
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
        RootMoistureSurvey::observe(&drought).at(drought.world(), plant),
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
        RootMoistureSurvey::observe(&refilled).at(refilled.world(), plant),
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
        RootMoistureSurvey::observe(&half_full).at(half_full.world(), plant)
    else {
        panic!("half-filled spring must retain its original natural basin identity");
    };
    assert!(fraction_ppm.abs_diff(full_ppm / 2) <= 1);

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
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &drought)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, drought);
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
        })
        .expect("actual seeded weather should provide a drying front");
    let original_potential = RootMoistureSurvey::observe(&state).at(state.world(), location);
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
        RootMoistureSurvey::observe(&state).at(state.world(), location),
        original_potential
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&state).unwrap(),
        original_water
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
