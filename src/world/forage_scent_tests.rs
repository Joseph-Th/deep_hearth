//! Real sparse forage becomes an uncertain, wind-dependent clue before eyesight resolves it.

use super::*;

use crate::content::{BLOCK_STATE_STONE, FORM_FOOD, build_registries};
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::{AppState, apply_clock_advance, validate_loaded_state};
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, CompositionComponent, MaterialComposition};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::surface::{
    AdjacentSurfaceResource, SurfaceResourceSpec, player_surface_gathering_options,
    validate_create_surface_resources, validate_start_player_surface_gathering_option,
};
use crate::world::weather::weather_at;
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, assess_player_weather,
    set_generated_block_for_test, validate_generate_chunk,
};

#[test]
fn air_visit_bitmap_has_no_aliases_at_checked_world_edges() {
    // Include centers where the absolute coordinate envelope crosses an i64
    // boundary. Checked neighbor creation must never wrap to another cell.
    for origin in [
        VoxelCoord::new(0, 0, 0),
        VoxelCoord::new(i64::MIN, i64::MAX, i64::MIN),
        VoxelCoord::new(i64::MAX, i64::MIN, i64::MAX),
    ] {
        let mut visited = VisitedAir::new(origin);
        assert!(!visited.insert(origin));
        let radius = i64::from(MAX_AIR_STEPS);
        let vertical = MAX_VERTICAL_DEVIATION as i64;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                for dy in -vertical..=vertical {
                    let (Some(x), Some(y), Some(z)) = (
                        origin.x().checked_add(dx),
                        origin.y().checked_add(dy),
                        origin.z().checked_add(dz),
                    ) else {
                        continue;
                    };
                    let voxel = VoxelCoord::new(x, y, z);
                    assert_eq!(visited.insert(voxel), voxel != origin);
                    assert!(!visited.insert(voxel));
                }
            }
        }
    }
}

fn potentially_scented_forage_nearby(
    registries: &Registries,
    state: &AppState,
    observer: VoxelCoord,
) -> bool {
    scent_candidates(registries, state, observer).is_none_or(|positions| !positions.is_empty())
}

fn berry_patch_with_profile(
    temperature: Temperature,
    composition: MaterialComposition,
) -> (Registries, AppState, VoxelCoord) {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x5343_454E_545F_4652),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let site = (5..11)
        .flat_map(|x| (5..11).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            let floor_y = (-10..=5).rev().find(|&y| {
                state
                    .world()
                    .block_at(VoxelCoord::new(x, y, z))
                    .is_some_and(crate::world::BlockStateId::is_natural_ground)
            })?;
            let position = VoxelCoord::new(x, floor_y + 1, z);
            (state.world().block_at(position) == Some(BlockStateId::AIR)
                && state.world().block_at(VoxelCoord::new(x, floor_y + 2, z))
                    == Some(BlockStateId::AIR)
                && state.world().tree_trunk_at(position).is_none()
                && state
                    .world()
                    .tree_trunk_at(VoxelCoord::new(x, floor_y + 2, z))
                    .is_none())
            .then_some(position)
        })
        .expect("standard stone terrain has a clear rooted food location");
    validate_admit_player(&registries, &state, site)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let spec = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        site,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(300_000),
        temperature,
        composition,
    )
    .unwrap();
    validate_create_surface_resources(&registries, &state, [spec])
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    (registries, state, site)
}

#[test]
fn sparse_source_pruning_matches_full_bounded_search_with_detours_and_multiple_sources() {
    let (registries, original, site) = single_real_berry_patch();
    let (mut world, observer) = find_downwind_witness(&registries, &original, site);
    let nuts = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        observer,
        CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_WILD_NUTS),
    )
    .unwrap();
    validate_create_surface_resources(&registries, &world, [nuts])
        .unwrap()
        .commit(&mut world)
        .unwrap();
    let mut obstructed = world.clone();
    let (dx, dz) = assess_player_weather(&registries, &world)
        .unwrap()
        .wind_direction()
        .unwrap()
        .delta();
    let barrier = VoxelCoord::new(site.x() + dx, site.y(), site.z() + dz);
    if passable_air(&registries, &obstructed, barrier) {
        set_generated_block_for_test(
            registries.world(),
            &mut obstructed,
            barrier,
            BLOCK_STATE_STONE,
        );
    }
    for mut branch in [world, obstructed] {
        let start_at = branch.tick();
        for front in 0..6 {
            apply_clock_advance(
                &mut branch,
                SimulationTick::new(start_at.value() + front * 200),
            );
            for start in [
                site,
                observer,
                VoxelCoord::new(site.x() + dx, site.y() + 1, site.z() + dz),
            ] {
                if !passable_air(&registries, &branch, start) {
                    continue;
                }
                let candidates = scent_candidates(&registries, &branch, start);
                assert!(candidates.is_some(), "sparse case must exercise pruning");
                for reach in 0..=MAX_AIR_STEPS {
                    assert_eq!(
                        search_air(&registries, &branch, start, reach, candidates.clone()),
                        search_air(&registries, &branch, start, reach, None),
                        "source pruning must preserve full air search at {start:?}, {reach} steps, front {front}"
                    );
                }
            }
        }
    }
    assert!(!can_reach_candidate(
        Some(&[VoxelCoord::new(i64::MAX, 0, i64::MAX)]),
        VoxelCoord::new(i64::MIN, 0, i64::MIN),
        MAX_AIR_STEPS
    ));
}

#[test]
fn dense_food_patches_fall_back_to_exact_air_search_without_losing_categories() {
    let (registries, mut state, site) = single_real_berry_patch();
    let positions: Vec<_> = (-4..=4)
        .flat_map(|dx| (-4..=4).map(move |dz| (dx, dz)))
        .filter_map(|(dx, dz)| {
            if dx == 0 && dz == 0 {
                return None;
            }
            (-2..=2).find_map(|dy| {
                let position = VoxelCoord::new(site.x() + dx, site.y() + dy, site.z() + dz);
                (crate::world::within_manhattan_reach(site, position, u64::from(MAX_AIR_STEPS))
                    && passable_air(&registries, &state, position)
                    && !crate::world::generated_position_lacks_fixed_footing(
                        &registries,
                        &state,
                        position,
                    ))
                .then_some(position)
            })
        })
        .take(MAX_PRUNED_SOURCES)
        .collect();
    assert_eq!(positions.len(), MAX_PRUNED_SOURCES);
    let mut all_positions = positions;
    all_positions.push(site);
    let specs = all_positions.iter().copied().map(|position| {
        SurfaceResourceSpec::new(
            SurfaceResourceKind::Opportunity,
            position,
            CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
            // A faint local nut scent cannot end the search immediately.
            // Distant patches may still raise it to distinct.
            Mass::from_milligrams(if position == site { 100_000 } else { 300_000 }),
            Temperature::from_millikelvin(293_150),
            MaterialComposition::pure(MATERIAL_WILD_NUTS),
        )
        .unwrap()
    });
    validate_create_surface_resources(&registries, &state, specs)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(scent_candidates(&registries, &state, site).is_none());
    let before = state.clone();
    for reach in 0..=MAX_AIR_STEPS {
        assert_eq!(
            search_air(&registries, &state, site, reach, None),
            search_air(
                &registries,
                &state,
                site,
                reach,
                Some(all_positions.clone())
            ),
            "dense fallback must preserve every scent at {reach} steps"
        );
    }
    let cues = assess_player_forage_scents(&registries, &state);
    assert_eq!(
        cues.iter().map(|cue| cue.kind()).collect::<Vec<_>>(),
        [ForageScentKind::SweetFruit, ForageScentKind::WildNuts],
    );
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn diffusion_is_local_and_distant_scents_still_follow_the_wind() {
    let source = VoxelCoord::new(0, 0, 0);
    for (wind, dx, dz) in [
        (WindDirection::East, 1_i64, 0_i64),
        (WindDirection::West, -1, 0),
        (WindDirection::North, 0, -1),
        (WindDirection::South, 0, 1),
    ] {
        for distance in 0..=LOCAL_DIFFUSION_STEPS {
            let step = i64::from(distance);
            let upwind = VoxelCoord::new(-dx * step, 0, -dz * step);
            assert!(scent_reaches_player(source, upwind, Some(wind), distance));
        }
        let beyond = LOCAL_DIFFUSION_STEPS + 1;
        let step = i64::from(beyond);
        assert!(
            !scent_reaches_player(
                source,
                VoxelCoord::new(-dx * step, 0, -dz * step),
                Some(wind),
                beyond,
            ),
            "upwind sensing beyond the diffusion envelope would leak a remote clue"
        );
        assert!(scent_reaches_player(
            source,
            VoxelCoord::new(dx * step, 0, dz * step),
            Some(wind),
            beyond,
        ));
    }
}

#[test]
fn fresh_forage_remains_smellable_in_adjacent_open_air_on_its_upwind_side() {
    let (registries, original, source) = single_real_berry_patch();
    let seed = original
        .world()
        .generation_profile()
        .unwrap()
        .seed()
        .value();
    let (witnessed, neighbor) = (0..30_u64)
        .find_map(|front| {
            let at = SimulationTick::new(front * 200);
            let wind = weather_at(&registries, seed, source, at).wind_direction()?;
            let (dx, dz) = wind.delta();
            let neighbor = VoxelCoord::new(source.x() - dx, source.y(), source.z() - dz);
            if !original
                .world()
                .has_standing_clearance(registries.world(), neighbor)
            {
                return None;
            }
            let mut state = original.clone();
            apply_clock_advance(&mut state, at);
            crate::logistics::relocate_player_for_test(&mut state, neighbor);
            Some((state, neighbor))
        })
        .expect("regional fronts and an adjacent clearing provide a nearby upwind food witness");
    assert_eq!(neighbor.y(), source.y());
    assert!(neighbor.is_face_adjacent_to(source));
    let before = witnessed.clone();
    assert_eq!(
        assess_player_forage_scents(&registries, &witnessed),
        vec![ForageScent {
            kind: ForageScentKind::SweetFruit,
            intensity: ForageScentIntensity::Distinct,
        }],
        "a wind plume can extend downwind, but cannot eliminate scent one open cell from food"
    );
    assert_eq!(witnessed, before);
    assert_eq!(validate_loaded_state(&registries, &witnessed), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &witnessed)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, before);
    assert!(
        assess_player_forage_scents(&registries, &restored)
            .iter()
            .any(|scent| scent.kind() == ForageScentKind::SweetFruit)
    );
}

fn single_real_berry_patch() -> (Registries, AppState, VoxelCoord) {
    berry_patch_with_profile(
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
}

#[test]
fn dual_local_food_scents_preserve_each_category_and_its_strongest_intensity() {
    for (nut_mass, nut_intensity) in [
        (300_000, ForageScentIntensity::Distinct),
        (100_000, ForageScentIntensity::Faint),
    ] {
        let (registries, mut state, site) = single_real_berry_patch();
        let nuts = SurfaceResourceSpec::new(
            SurfaceResourceKind::Opportunity,
            site,
            CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
            Mass::from_milligrams(nut_mass),
            Temperature::from_millikelvin(293_150),
            MaterialComposition::pure(MATERIAL_WILD_NUTS),
        )
        .unwrap();
        validate_create_surface_resources(&registries, &state, [nuts])
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let before = state.clone();
        let scents = assess_player_forage_scents(&registries, &state);
        assert_eq!(
            scents,
            vec![
                ForageScent {
                    kind: ForageScentKind::SweetFruit,
                    intensity: ForageScentIntensity::Distinct,
                },
                ForageScent {
                    kind: ForageScentKind::WildNuts,
                    intensity: nut_intensity,
                },
            ],
            "each locally emitted food scent must retain its own strength"
        );
        assert_eq!(state, before, "scent assessment must remain read-only");
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
        let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        assert_eq!(restored, state);
        assert_eq!(assess_player_forage_scents(&registries, &restored), scents);
    }
}

#[test]
fn old_or_inedible_food_patches_do_not_trigger_scent_air_search() {
    let (registries, mut state, position) = single_real_berry_patch();
    assert!(potentially_scented_forage_nearby(
        &registries,
        &state,
        position
    ));
    let source = state
        .surface()
        .available_resources_at(Some(position))
        .next()
        .unwrap()
        .id();
    assert!(matches!(
        assess_surface_food_freshness(
            &registries,
            state.surface().get(source).unwrap(),
            state.tick()
        ),
        Some(FoodFreshness::Fresh { .. })
    ));

    // The original dropped-off opportunity stays physically available but
    // cannot produce an edible scent after its actual ambient shelf life.
    apply_clock_advance(&mut state, SimulationTick::new(120_000));
    assert!(matches!(
        assess_surface_food_freshness(
            &registries,
            state.surface().get(source).unwrap(),
            state.tick()
        ),
        Some(FoodFreshness::Spoiled { .. })
    ));
    assert!(!potentially_scented_forage_nearby(
        &registries,
        &state,
        position
    ));
    assert!(assess_player_forage_scents(&registries, &state).is_empty());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // Temperature and composition are also identical to the eventual
    // live-source admission. A physically present unsafe parcel cannot
    // trigger a traversal that is certain to produce no edible clue.
    let (_, cold, cold_site) = berry_patch_with_profile(
        Temperature::from_millikelvin(273_149),
        MaterialComposition::pure(MATERIAL_BERRIES),
    );
    assert_eq!(cold_site, position);
    assert!(!potentially_scented_forage_nearby(
        &registries,
        &cold,
        cold_site
    ));
    assert!(assess_player_forage_scents(&registries, &cold).is_empty());
}

#[test]
fn unsafe_or_contaminated_food_cannot_emit_an_edible_forage_scent() {
    use crate::content::MATERIAL_STONE;

    let (registries, ordinary, site) = single_real_berry_patch();
    let (witness, observer) = find_downwind_witness(&registries, &ordinary, site);
    let ordinary_option = player_surface_gathering_options(&registries, &ordinary)
        .unwrap()
        .into_iter()
        .next()
        .expect("the actual berry patch has an ordinary gathering option");
    assert!(matches!(
        ordinary_option.food_value(&registries, &ordinary),
        Ok(Some(value)) if matches!(value.current_freshness(), FoodFreshness::Fresh { .. })
    ));
    assert_eq!(
        assess_player_forage_scents(&registries, &witness)
            .into_iter()
            .map(ForageScent::kind)
            .collect::<Vec<_>>(),
        vec![ForageScentKind::SweetFruit]
    );

    let contaminated = MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_BERRIES, 900_000),
        CompositionComponent::new(MATERIAL_STONE, 100_000),
    ])
    .unwrap();
    for (temperature, composition) in [
        (
            Temperature::from_millikelvin(273_149),
            MaterialComposition::pure(MATERIAL_BERRIES),
        ),
        (
            Temperature::from_millikelvin(333_151),
            MaterialComposition::pure(MATERIAL_BERRIES),
        ),
        (Temperature::from_millikelvin(293_150), contaminated),
    ] {
        let (_, mut inedible, actual_site) = berry_patch_with_profile(temperature, composition);
        assert_eq!(actual_site, site);
        let option = player_surface_gathering_options(&registries, &inedible)
            .unwrap()
            .into_iter()
            .next()
            .expect("physical gathering can still describe unsafe or impure berries");
        assert_eq!(
            option.food_value(&registries, &inedible),
            Ok(None),
            "the player's food planner must agree with actual consumption and the scout's scent"
        );
        crate::logistics::relocate_player_for_test(&mut inedible, observer);
        apply_clock_advance(&mut inedible, witness.tick());
        assert_eq!(validate_loaded_state(&registries, &inedible), Ok(()));
        let before = inedible.clone();
        assert!(
            assess_player_forage_scents(&registries, &inedible).is_empty(),
            "inedible local forage must not advertise an actionable food scent"
        );
        assert_eq!(inedible, before);
        let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &inedible)).unwrap();
        let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        assert_eq!(loaded, inedible);
        assert!(assess_player_forage_scents(&registries, &loaded).is_empty());
    }
}

#[test]
fn dead_player_cannot_observe_generated_surface_resources_until_respawn() {
    use crate::player::validate_respawn_player;
    use crate::survival::{Vitality, player_record_with_thermal_comfort};

    let (registries, mut state, site) = single_real_berry_patch();
    let sighted = AdjacentSurfaceResource::visible_in_generated_world(&registries, &state)
        .collect::<Vec<_>>();
    assert_eq!(sighted.len(), 1);
    assert_eq!(sighted[0].position(), site);
    assert!(!assess_player_forage_scents(&registries, &state).is_empty());

    let before = state.survival().player().copied().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            before.metabolic_energy(),
            before.hydration(),
            Vitality::ZERO,
            before.nutrition(),
            before.vitality_recovery_remainder(),
            before.thermal_comfort_ppm(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert!(assess_player_forage_scents(&registries, &state).is_empty());
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &state)
            .next()
            .is_none(),
        "dead player must not receive live sight of generated resources"
    );

    let save = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &replay)
            .next()
            .is_none()
    );

    let _ = validate_respawn_player(&registries, &state)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_respawn_player(&registries, &replay)
        .unwrap()
        .commit(&mut replay)
        .unwrap();
    assert_eq!(state, replay);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &state)
            .any(|resource| resource.position() == site),
        "live player sight is restored at the real respawn location"
    );
}

#[test]
fn indexed_scent_absence_preserves_envelope_edges_and_excludes_drops() {
    let (registries, mut state, site) = single_real_berry_patch();
    let before = state.clone();
    assert!(potentially_scented_forage_nearby(&registries, &state, site));
    for (dx, dy, dz) in [
        (8, 0, 0),
        (-8, 0, 0),
        (0, 2, 0),
        (0, -2, 0),
        (0, 0, 8),
        (0, 0, -8),
    ] {
        assert!(
            potentially_scented_forage_nearby(
                &registries,
                &state,
                VoxelCoord::new(site.x() + dx, site.y() + dy, site.z() + dz),
            ),
            "a live source exactly on the scent envelope's boundary must not be excluded"
        );
    }
    for (dx, dy, dz) in [
        (9, 0, 0),
        (0, 3, 0),
        (0, 0, -9),
        (8, 0, 1),
        (-8, 1, 0),
        (5, 2, 2),
    ] {
        assert!(!potentially_scented_forage_nearby(
            &registries,
            &state,
            VoxelCoord::new(site.x() + dx, site.y() + dy, site.z() + dz),
        ));
    }
    // Bounds that cannot be represented fail open into the normal physical
    // air search, rather than inventing a missing-source observation.
    assert!(potentially_scented_forage_nearby(
        &registries,
        &state,
        VoxelCoord::new(i64::MAX, site.y(), site.z()),
    ));
    assert_eq!(state, before, "indexed scent lookup is read-only");
    assert_eq!(
        assess_player_forage_scents(&registries, &state)
            .iter()
            .map(|cue| cue.kind())
            .collect::<Vec<_>>(),
        vec![ForageScentKind::SweetFruit],
    );

    let source = state
        .surface()
        .available_resources_at(Some(site))
        .next()
        .unwrap();
    let id = source.id();
    let remaining = source.remaining_mass();
    let revision = state.surface().revision() + 1;
    let tick = state.tick();
    state
        .surface_state_mut()
        .apply_gathering(id, remaining, tick, revision);
    assert!(!potentially_scented_forage_nearby(
        &registries,
        &state,
        site
    ));
    assert!(assess_player_forage_scents(&registries, &state).is_empty());

    let spec = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        site,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(100_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    validate_create_surface_resources(&registries, &state, [spec])
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(!potentially_scented_forage_nearby(
        &registries,
        &state,
        site
    ));
    assert!(assess_player_forage_scents(&registries, &state).is_empty());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let json = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&json)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert!(!potentially_scented_forage_nearby(
        &registries,
        &restored,
        site
    ));
}

#[test]
fn scent_crossing_a_weather_front_follows_the_source_wind_not_the_observers() {
    let registries = build_registries();
    let (seed, z, height) = (0..128_u64)
        .find_map(|number| {
            let seed = WorldGenerationSeed::new(0x5343_454E_545F_4652 ^ number);
            (0..16).find_map(|z| {
                let height = super::super::generation::terrain_height(seed, 127, z);
                (128..=130)
                    .all(|x| super::super::generation::terrain_height(seed, x, z) == height)
                    .then_some((seed, z, height + 1))
            })
        })
        .expect("seeded terrain includes an open walking crossing of a weather front");
    let mut original = AppState::new();
    for coord in [ChunkCoord::new(7, 0), ChunkCoord::new(8, 0)] {
        validate_generate_chunk(&registries, &original, seed, coord, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut original)
            .unwrap();
    }
    // Both points are in real generated air, three open steps apart, but on
    // opposite sides of the 128-voxel regional wind boundary. Derive the
    // shared real walking surface instead of assuming a uniform 6 m height
    // after introducing larger seeded ridges and valleys.
    let source = VoxelCoord::new(127, height, z);
    let observer = VoxelCoord::new(130, height, z);
    for x in source.x()..=observer.x() {
        assert_eq!(
            original.world().block_at(VoxelCoord::new(x, height, z)),
            Some(BlockStateId::AIR)
        );
    }
    validate_admit_player(&registries, &original, observer)
        .unwrap()
        .commit(&mut original)
        .unwrap();
    let spec = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        source,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(300_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    validate_create_surface_resources(&registries, &original, [spec])
        .unwrap()
        .commit(&mut original)
        .unwrap();
    let conserved = calculate_matter_accounting(&original).unwrap().total();

    let mut saw_source_downwind = false;
    let mut saw_source_upwind = false;
    for front in 0..400_u64 {
        let at = SimulationTick::new(front * 200);
        let source_wind = weather_at(&registries, seed.value(), source, at).wind_direction();
        let observer_wind = weather_at(&registries, seed.value(), observer, at).wind_direction();
        let expected = match (source_wind, observer_wind) {
            (Some(WindDirection::East), Some(WindDirection::West)) => true,
            (Some(WindDirection::West), Some(WindDirection::East)) => false,
            _ => continue,
        };
        let mut state = original.clone();
        apply_clock_advance(&mut state, at);
        let before = state.clone();
        let cues = assess_player_forage_scents(&registries, &state);
        assert_eq!(
            cues.iter()
                .any(|cue| cue.kind() == ForageScentKind::SweetFruit),
            expected,
            "scent must follow the source wind across opposing regional fronts at {at:?}"
        );
        assert_eq!(state, before, "weather sensing cannot mutate world custody");
        if expected {
            saw_source_downwind = true;
            let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
            let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
                .unwrap()
                .into_state(&registries)
                .unwrap();
            assert_eq!(restored, state);
            assert_eq!(assess_player_forage_scents(&registries, &restored), cues);
            assert_eq!(
                calculate_matter_accounting(&state).unwrap().total(),
                conserved
            );
        } else {
            saw_source_upwind = true;
        }
        if saw_source_downwind && saw_source_upwind {
            break;
        }
    }
    assert!(
        saw_source_downwind && saw_source_upwind,
        "seeded regional fronts must supply both opposing-wind observations"
    );
}

/// No resource coordinate is supplied to the player. The test controls weather
/// and location to establish a repeatable *witness* of a real windborne clue.
fn try_find_downwind_witness(
    registries: &Registries,
    original: &AppState,
    site: VoxelCoord,
    kind: ForageScentKind,
) -> Option<(AppState, VoxelCoord)> {
    for front in 0..30 {
        let mut state = original.clone();
        apply_clock_advance(&mut state, SimulationTick::new(front * 200));
        let Some(direction) =
            assess_player_weather(registries, &state).and_then(|weather| weather.wind_direction())
        else {
            continue;
        };
        let (dx, dz) = direction.delta();
        for range in 3..=6_i64 {
            let x = site.x() + dx * range;
            let z = site.z() + dz * range;
            if state.world().block_at(VoxelCoord::new(x, 0, z)).is_none() {
                continue;
            }
            let Some(y) = (-10..=5).rev().find(|&y| {
                state.world().block_at(VoxelCoord::new(x, y, z)) != Some(BlockStateId::AIR)
            }) else {
                continue;
            };
            let observer = VoxelCoord::new(x, y + 1, z);
            if state.world().block_at(observer) != Some(BlockStateId::AIR)
                || state.world().tree_trunk_at(observer).is_some()
            {
                continue;
            }
            crate::logistics::relocate_player_for_test(&mut state, observer);
            if assess_player_forage_scents(registries, &state)
                .iter()
                .any(|cue| cue.kind() == kind)
            {
                return Some((state, observer));
            }
        }
    }
    None
}

fn find_downwind_witness(
    registries: &Registries,
    original: &AppState,
    site: VoxelCoord,
) -> (AppState, VoxelCoord) {
    try_find_downwind_witness(registries, original, site, ForageScentKind::SweetFruit)
        .expect("seeded wind, generated air and finite berry patch provide a real sensory trail")
}

#[test]
fn a_roofed_open_air_patch_still_carries_wind_until_an_upwind_wall_shields_it() {
    let (registries, original, source) = single_real_berry_patch();
    let seed = original
        .world()
        .generation_profile()
        .unwrap()
        .seed()
        .value();
    let (outdoor, observer) = (0..60_u64)
        .find_map(|front| {
            let at = SimulationTick::new(front * 200);
            let direction = weather_at(&registries, seed, source, at).wind_direction()?;
            let (dx, dz) = direction.delta();
            let mut state = original.clone();
            apply_clock_advance(&mut state, at);
            let upwind = VoxelCoord::new(source.x() - dx, source.y(), source.z() - dz);
            // Source-local wind can enter beneath the roof only from this
            // genuinely open, sky-exposed upstream cell.
            if state
                .world()
                .full_cell_collision_at(registries.world(), upwind)
                != Some(false)
                || !crate::world::sky::has_open_sky(&registries, &state, upwind)
            {
                return None;
            }
            for range in 4..=6_i64 {
                let x = source.x() + dx * range;
                let z = source.z() + dz * range;
                let Some(y) = (-10..=5).rev().find(|&y| {
                    state.world().block_at(VoxelCoord::new(x, y, z)) != Some(BlockStateId::AIR)
                }) else {
                    continue;
                };
                let position = VoxelCoord::new(x, y + 1, z);
                if state.world().block_at(position) != Some(BlockStateId::AIR)
                    || state.world().tree_trunk_at(position).is_some()
                {
                    continue;
                }
                crate::logistics::relocate_player_for_test(&mut state, position);
                if assess_player_forage_scents(&registries, &state)
                    .iter()
                    .any(|cue| cue.kind() == ForageScentKind::SweetFruit)
                {
                    return Some((state, position));
                }
            }
            None
        })
        .expect("generated outdoor wind carries the real berry scent at least four air steps");
    assert!(source.x().abs_diff(observer.x()) + source.z().abs_diff(observer.z()) >= 4);
    assert!(
        crate::world::weather::exposed_air_at(&registries, &outdoor, source, outdoor.tick())
            .is_some()
    );
    let wind = weather_at(&registries, seed, source, outdoor.tick());
    let (dx, dz) = wind.wind_direction().unwrap().delta();
    let upwind = VoxelCoord::new(source.x() - dx, source.y(), source.z() - dz);
    let mut open_windbreak = outdoor.clone();
    set_generated_block_for_test(
        registries.world(),
        &mut open_windbreak,
        upwind,
        BLOCK_STATE_STONE,
    );
    assert!(crate::world::sky::has_open_sky(
        &registries,
        &open_windbreak,
        source
    ));
    assert_eq!(
        crate::world::weather::wind_at_generated_position(
            &registries,
            &open_windbreak,
            source,
            open_windbreak.tick()
        ),
        None,
        "the same upwind wall must shelter an exposed scent source"
    );
    assert!(
        assess_player_forage_scents(&registries, &open_windbreak).is_empty(),
        "a sky opening above the source cannot carry berries through an upwind stone windbreak"
    );
    let mut roofed = outdoor.clone();
    let roof = VoxelCoord::new(source.x(), source.y() + 2, source.z());
    assert_eq!(roofed.world().block_at(roof), Some(BlockStateId::AIR));
    set_generated_block_for_test(registries.world(), &mut roofed, roof, BLOCK_STATE_STONE);
    assert!(
        crate::world::weather::exposed_air_at(&registries, &roofed, source, roofed.tick())
            .is_none()
    );
    assert_eq!(
        crate::world::weather::wind_at_generated_position(
            &registries,
            &roofed,
            source,
            roofed.tick()
        ),
        Some(wind.wind()),
        "a small overhang cannot eliminate wind entering through a sky-exposed upstream face"
    );
    assert_eq!(
        assess_player_forage_scents(&registries, &roofed),
        assess_player_forage_scents(&registries, &outdoor)
    );

    // The same wall shelters an open or roofed source. It is upstream,
    // so the downwind scent corridor itself remains unobstructed.
    set_generated_block_for_test(registries.world(), &mut roofed, upwind, BLOCK_STATE_STONE);
    assert_eq!(
        crate::world::weather::wind_at_generated_position(
            &registries,
            &roofed,
            source,
            roofed.tick()
        ),
        None
    );
    let conserved = calculate_matter_accounting(&roofed).unwrap().total();
    assert!(
        assess_player_forage_scents(&registries, &roofed).is_empty(),
        "a real upstream barrier shields the covered source from its outdoor wind"
    );
    let near = VoxelCoord::new(source.x() + 2 * dx, source.y(), source.z() + 2 * dz);
    let beyond = VoxelCoord::new(source.x() + 3 * dx, source.y(), source.z() + 3 * dz);
    assert_eq!(
        live_food_scent(&registries, &roofed, source, LOCAL_DIFFUSION_STEPS, near).count(),
        1,
        "a sheltered food source still emits its short-range scent"
    );
    assert_eq!(
        live_food_scent(
            &registries,
            &roofed,
            source,
            LOCAL_DIFFUSION_STEPS + 1,
            beyond,
        )
        .count(),
        0,
        "a wind-sheltered source must not inherit the wider calm-outdoor plume"
    );

    crate::logistics::relocate_player_for_test(&mut roofed, source);
    assert_eq!(
        assess_player_forage_scents(&registries, &roofed),
        vec![ForageScent {
            kind: ForageScentKind::SweetFruit,
            intensity: ForageScentIntensity::Distinct,
        }],
        "covered berries must still diffuse scent to someone beside them"
    );
    assert_eq!(
        calculate_matter_accounting(&roofed).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&registries, &roofed), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &roofed)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, roofed);
    assert_eq!(
        assess_player_forage_scents(&registries, &replay),
        assess_player_forage_scents(&registries, &roofed)
    );
}

#[test]
fn a_real_patch_is_detectable_downwind_before_sight_but_not_upwind_or_through_rock() {
    let (registries, state, site) = single_real_berry_patch();
    let (downwind, observer) = find_downwind_witness(&registries, &state, site);
    let before = downwind.clone();
    let smell = assess_player_forage_scents(&registries, &downwind);
    assert_eq!(smell.len(), 1);
    assert_eq!(smell[0].kind(), ForageScentKind::SweetFruit);
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &downwind)
            .all(|sighting| sighting.position() != site),
        "the source is not inside two-cell visual reach when its scent becomes apparent"
    );
    assert_eq!(before, downwind, "scent observation is read-only");
    let (wx, wz) = assess_player_weather(&registries, &downwind)
        .unwrap()
        .wind_direction()
        .unwrap()
        .delta();
    let span = observer
        .x()
        .abs_diff(site.x())
        .max(observer.z().abs_diff(site.z())) as i64;
    let upwind = VoxelCoord::new(site.x() - wx * span, site.y(), site.z() - wz * span);
    let mut reversed = downwind.clone();
    crate::logistics::relocate_player_for_test(&mut reversed, upwind);
    assert!(
        assess_player_forage_scents(&registries, &reversed).is_empty(),
        "airflow away from the player cannot reveal remote food"
    );

    // Enclose the *source* on every open face. Air cannot teleport through
    // a physical stone barrier even when the player is in the downwind fan.
    let mut walled = downwind.clone();
    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)] {
        let voxel = VoxelCoord::new(site.x() + dx, site.y() + dy, site.z() + dz);
        if walled.world().block_at(voxel) == Some(BlockStateId::AIR) {
            set_generated_block_for_test(registries.world(), &mut walled, voxel, BLOCK_STATE_STONE);
        }
    }
    assert!(assess_player_forage_scents(&registries, &walled).is_empty());
    assert_eq!(validate_loaded_state(&registries, &downwind), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &downwind)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, downwind);
    assert_eq!(assess_player_forage_scents(&registries, &restored), smell);
}

#[test]
fn scent_fades_with_true_source_depletion_and_does_not_leak_spoiled_food() {
    let (registries, state, site) = single_real_berry_patch();
    let (mut witness, observer) = find_downwind_witness(&registries, &state, site);
    let old_cues = assess_player_forage_scents(&registries, &witness);
    assert_eq!(old_cues.len(), 1);
    let original_total = calculate_matter_accounting(&witness).unwrap().total();
    let spoiled_at = SimulationTick::new(registries.core().calendar().ticks_per_day() * 5);
    let mut spoiled = witness.clone();
    apply_clock_advance(&mut spoiled, spoiled_at);
    assert!(
        assess_player_forage_scents(&registries, &spoiled).is_empty(),
        "five ambient days must spoil four-day berries without mysteriously refreshing their scent"
    );

    crate::logistics::relocate_player_for_test(&mut witness, site);
    let source_id = witness
        .surface()
        .available_resources_at(Some(site))
        .next()
        .unwrap()
        .id();
    let batch = Mass::from_milligrams(100_000);
    let option = player_surface_gathering_options(&registries, &witness)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == source_id)
        .unwrap();
    validate_start_player_surface_gathering_option(&registries, &witness, option, batch)
        .unwrap()
        .commit(&mut witness)
        .unwrap();
    for _ in 0..300 {
        if witness.player_work().active().is_none() {
            break;
        }
        let _ = advance_tick(&registries, &mut witness).unwrap();
    }
    assert!(witness.player_work().active().is_none());
    assert_eq!(
        witness.surface().get(source_id).unwrap().remaining_mass(),
        Mass::from_milligrams(200_000)
    );
    assert_eq!(
        calculate_matter_accounting(&witness).unwrap().total(),
        original_total
    );
    crate::logistics::relocate_player_for_test(&mut witness, observer);
    let reduced = assess_player_forage_scents(&registries, &witness);
    assert!(
        reduced
            .first()
            .is_some_and(|cue| cue.intensity() <= old_cues[0].intensity()),
        "removing most fragrant biomass cannot strengthen a scent"
    );
    assert_eq!(reduced[0].intensity(), ForageScentIntensity::Faint);
    crate::logistics::relocate_player_for_test(&mut witness, site);
    for _ in 0..2 {
        let option = player_surface_gathering_options(&registries, &witness)
            .unwrap()
            .into_iter()
            .find(|option| option.resource() == source_id)
            .unwrap();
        validate_start_player_surface_gathering_option(&registries, &witness, option, batch)
            .unwrap()
            .commit(&mut witness)
            .unwrap();
        for _ in 0..300 {
            if witness.player_work().active().is_none() {
                break;
            }
            let _ = advance_tick(&registries, &mut witness).unwrap();
        }
        assert!(witness.player_work().active().is_none());
    }
    assert!(
        witness
            .surface()
            .get(source_id)
            .unwrap()
            .remaining_mass()
            .is_zero()
    );
    crate::logistics::relocate_player_for_test(&mut witness, observer);
    assert!(assess_player_forage_scents(&registries, &witness).is_empty());
    assert_eq!(
        calculate_matter_accounting(&witness).unwrap().total(),
        original_total
    );
    assert_eq!(validate_loaded_state(&registries, &witness), Ok(()));
}

#[test]
fn a_new_wind_front_reorients_a_real_scent_without_moving_or_resetting_food() {
    let (registries, original, site) = single_real_berry_patch();
    let (initial, _) = find_downwind_witness(&registries, &original, site);
    let first_direction = assess_player_weather(&registries, &initial)
        .unwrap()
        .wind_direction();
    assert_eq!(assess_player_forage_scents(&registries, &initial).len(), 1);
    let original_source = initial
        .surface()
        .available_resources_at(Some(site))
        .next()
        .unwrap()
        .remaining_mass();
    let mut saw_shift = false;
    for later_front in initial.tick().value() / 200 + 1..initial.tick().value() / 200 + 40 {
        let mut later = initial.clone();
        apply_clock_advance(&mut later, SimulationTick::new(later_front * 200));
        let condition = assess_player_weather(&registries, &later).unwrap();
        if condition.wind_direction() == first_direction {
            continue;
        }
        if assess_player_forage_scents(&registries, &later).is_empty() {
            assert_eq!(
                later
                    .surface()
                    .available_resources_at(Some(site))
                    .next()
                    .unwrap()
                    .remaining_mass(),
                original_source,
                "a wind change cannot harvest or erase the underlying patch"
            );
            assert_eq!(validate_loaded_state(&registries, &later), Ok(()));
            saw_shift = true;
            break;
        }
    }
    assert!(
        saw_shift,
        "seeded shifting winds must change the location of the sensory plume"
    );
}

/// Walk one *horizontal* face-adjacent cell using the authoritative body
/// controller. No test fixture relocation occurs after the actual expedition
/// starts, and neutral control settles the body's inertia and metabolic cost.
fn walk_physical_for_scent(
    registries: &Registries,
    state: &mut AppState,
    destination: VoxelCoord,
) -> u64 {
    use crate::logistics::{
        CONTROL_INPUT_PARTS_PER_MILLION, HorizontalControlInput, PlayerControlInput,
        project_player_adjacent_walk,
    };
    use crate::simulation::{advance_control_tick, advance_control_tick_with_input};
    use crate::spatial::HorizontalVelocity;

    let from = state.logistics().player().unwrap().position();
    assert_eq!(from.y(), destination.y());
    assert!(from.is_face_adjacent_to(destination));
    let projected = project_player_adjacent_walk(registries, state, destination).unwrap();
    let x = i32::try_from(destination.x() - from.x()).unwrap() * CONTROL_INPUT_PARTS_PER_MILLION;
    let z = i32::try_from(destination.z() - from.z()).unwrap() * CONTROL_INPUT_PARTS_PER_MILLION;
    let movement = PlayerControlInput::new(HorizontalControlInput::new(x, z).unwrap());
    let mut controls = 0;
    while state.logistics().player().unwrap().position() != destination {
        assert!(controls < 80, "physical scent pursuit cannot stall");
        let _ = advance_control_tick_with_input(registries, state, movement).unwrap();
        controls += 1;
    }
    while state
        .logistics()
        .player()
        .unwrap()
        .body()
        .horizontal_velocity()
        != HorizontalVelocity::ZERO
    {
        assert!(controls < 100, "physical scent pursuit must brake safely");
        let _ = advance_control_tick(registries, state).unwrap();
        controls += 1;
        assert_eq!(state.logistics().player().unwrap().position(), destination);
    }
    assert_eq!(controls, projected.control_ticks());
    while !state.control_tick().is_simulation_boundary() {
        let _ = advance_control_tick(registries, state).unwrap();
        assert_eq!(state.logistics().player().unwrap().position(), destination);
    }
    controls
}

/// A generated forage patch becomes a player-controlled pursuit instead of
/// an ID oracle: smell first, walk upwind, see the resource, approach, gather,
/// and return real matter to carried custody. Only initial fixture placement
/// may consult the hidden world; the actor's subsequent steps use its senses.
#[test]
fn generated_wilderness_scent_leads_to_real_physical_walk_sighting_and_timed_food() {
    use crate::logistics::project_player_adjacent_walk;
    use crate::world::validate_generate_player_neighborhood;
    let registries = build_registries();
    let mut candidate = None;
    'seeds: for seed_value in 1..=25 {
        let seed = WorldGenerationSeed::new(seed_value);
        let mut world = AppState::new();
        validate_generate_chunk(
            &registries,
            &world,
            seed,
            ChunkCoord::new(0, 0),
            BLOCK_STATE_STONE,
        )
        .unwrap()
        .commit(&mut world)
        .unwrap();
        let origin = VoxelCoord::new(
            0,
            super::super::generation::terrain_height(seed, 0, 0) + 1,
            0,
        );
        validate_admit_player(&registries, &world, origin)
            .unwrap()
            .commit(&mut world)
            .unwrap();
        validate_generate_player_neighborhood(&registries, &world)
            .unwrap()
            .unwrap()
            .commit(&mut world)
            .unwrap();
        let sources = world
            .surface()
            .resources()
            .filter(|resource| resource.kind() == SurfaceResourceKind::Opportunity)
            .map(|resource| {
                (
                    resource.id(),
                    resource.position(),
                    resource.commodity().material(),
                )
            })
            .collect::<Vec<_>>();
        for (resource_id, site, material) in sources {
            let kind = if material == MATERIAL_BERRIES {
                ForageScentKind::SweetFruit
            } else {
                ForageScentKind::WildNuts
            };
            for (dx, dz) in [(1_i64, 0_i64), (-1, 0), (0, 1), (0, -1)] {
                let trail = (0..=3)
                    .map(|step| {
                        VoxelCoord::new(site.x() + dx * step, site.y(), site.z() + dz * step)
                    })
                    .collect::<Vec<_>>();
                if !trail.iter().all(|&voxel| {
                    world
                        .world()
                        .has_standing_clearance(registries.world(), voxel)
                }) {
                    continue;
                }
                let mut trial = world.clone();
                crate::logistics::relocate_player_for_test(&mut trial, trail[3]);
                for front in 0..12 {
                    let mut current = trial.clone();
                    apply_clock_advance(&mut current, SimulationTick::new(front * 200));
                    if assess_player_weather(&registries, &current)
                        .and_then(|weather| weather.wind_direction())
                        .map(|wind| wind.delta())
                        != Some((dx, dz))
                        || !assess_player_forage_scents(&registries, &current)
                            .iter()
                            .any(|scent| scent.kind() == kind)
                        || AdjacentSurfaceResource::visible_in_generated_world(
                            &registries,
                            &current,
                        )
                        .any(|visible| visible.resource() == resource_id)
                    {
                        continue;
                    }
                    if project_player_adjacent_walk(&registries, &current, trail[2]).is_err() {
                        continue;
                    }
                    candidate = Some((current, resource_id, trail[3], kind));
                    break 'seeds;
                }
            }
        }
    }
    let (mut state, source, initial_position, kind) = candidate
        .expect("bounded seed search has a safe, flat downwind path to real generated food");
    let starting_mass = state.surface().get(source).unwrap().remaining_mass();
    let accounting = calculate_matter_accounting(&state).unwrap().total();
    let beginning = state.tick();
    let weather = assess_player_weather(&registries, &state).unwrap();
    let (wx, wz) = weather.wind_direction().unwrap().delta();
    let first_step = VoxelCoord::new(
        initial_position.x() - wx,
        initial_position.y(),
        initial_position.z() - wz,
    );
    assert!(
        assess_player_forage_scents(&registries, &state)
            .iter()
            .any(|scent| scent.kind() == kind)
    );
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &state)
            .all(|visible| visible.resource() != source)
    );
    let initial_metabolic_energy = state.survival().player().unwrap().metabolic_energy();
    let control_ticks = walk_physical_for_scent(&registries, &mut state, first_step);
    assert!(control_ticks > 0);
    assert!(state.tick() > beginning);
    assert!(state.survival().player().unwrap().metabolic_energy() < initial_metabolic_energy);
    let seen = AdjacentSurfaceResource::visible_in_generated_world(&registries, &state)
        .find(|visible| visible.resource() == source)
        .expect("approaching upwind must reveal the real source inside sight reach");
    assert_eq!(seen.resource(), source);

    // Replay from the actual first sensory sighting, then approach and work.
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut restored = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    let finish = |state: &mut AppState| {
        let destination = seen.position();
        while state.logistics().player().unwrap().position() != destination {
            let current = state.logistics().player().unwrap().position();
            let next = VoxelCoord::new(
                current.x() + (destination.x() - current.x()).signum(),
                current.y(),
                current.z() + (destination.z() - current.z()).signum(),
            );
            walk_physical_for_scent(&registries, state, next);
        }
        let option = player_surface_gathering_options(&registries, state)
            .unwrap()
            .into_iter()
            .find(|choice| choice.resource() == source)
            .expect("physically reached fresh food must have an ordinary gather action");
        let food = option.food_value(&registries, state).unwrap().unwrap();
        assert!(food.dietary_energy().nanojoules() > 0);
        let batch = Mass::from_milligrams(50_000);
        validate_start_player_surface_gathering_option(&registries, state, option, batch)
            .unwrap()
            .commit(state)
            .unwrap();
        let mut worked = 0;
        while state.player_work().active().is_some() {
            assert!(worked < 300);
            let _ = advance_tick(&registries, state).unwrap();
            worked += 1;
        }
        assert!(worked > 0);
        assert_eq!(
            state.surface().get(source).unwrap().remaining_mass(),
            starting_mass.checked_sub(batch).unwrap(),
        );
        assert_eq!(validate_loaded_state(&registries, state), Ok(()));
    };
    finish(&mut state);
    finish(&mut restored);
    assert_eq!(
        state, restored,
        "save/load must preserve the physical expedition and timed work"
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        accounting
    );
}

#[test]
fn seeded_player_neighborhood_forage_is_detectable_beyond_eye_reach() {
    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x464F_5241_4745_434F);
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
    super::super::validate_generate_player_neighborhood(&registries, &state)
        .unwrap()
        .expect("generated world needs unseen terrain")
        .commit(&mut state)
        .unwrap();
    let sources = state
        .surface()
        .resources()
        .filter(|source| source.kind() == SurfaceResourceKind::Opportunity)
        .filter_map(|source| {
            let kind = match source.commodity().material() {
                MATERIAL_BERRIES => ForageScentKind::SweetFruit,
                MATERIAL_WILD_NUTS => ForageScentKind::WildNuts,
                _ => return None,
            };
            Some((source.position(), kind))
        })
        .collect::<Vec<_>>();
    assert!(!sources.is_empty());
    let (observed, origin, kind) = sources
        .into_iter()
        .find_map(|(site, kind)| {
            let (witness, _observer) = try_find_downwind_witness(&registries, &state, site, kind)?;
            Some((witness, site, kind))
        })
        .expect("a player should sometimes smell generated wilderness forage before seeing it");
    assert!(
        assess_player_forage_scents(&registries, &observed)
            .iter()
            .any(|scent| scent.kind() == kind)
    );
    assert!(
        AdjacentSurfaceResource::visible_in_generated_world(&registries, &observed)
            .all(|visible| visible.position() != origin),
        "the distant generated source must remain unidentified by short-range vision"
    );
    assert_eq!(validate_loaded_state(&registries, &observed), Ok(()));
}
