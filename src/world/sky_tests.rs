//! Daylight uses actual generated geometry and the authoritative calendar.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::{AppState, apply_clock_advance, validate_loaded_state};
use crate::core::time::SimulationTick;
use crate::energy::assess_local_illumination;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::world::{
    BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk,
};

#[test]
fn sparse_sky_column_scan_matches_exact_voxel_opacity_after_world_changes() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x534B_594C_4947_4854),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    // Include excavated ground, a high opaque ceiling, and the restored opening.
    // Sparse and populated sections must agree with the voxel-level opacity rule.
    for (voxel, block) in [
        (VoxelCoord::new(2, 0, 2), BlockStateId::AIR),
        (
            VoxelCoord::new(2, WORLD_MAX_Y_EXCLUSIVE - 1, 2),
            BLOCK_STATE_STONE,
        ),
        (
            VoxelCoord::new(2, WORLD_MAX_Y_EXCLUSIVE - 1, 2),
            BlockStateId::AIR,
        ),
    ] {
        set_generated_block_for_test(registries.world(), &mut state, voxel, block);
        let chunk = state.world().get_chunk(ChunkCoord::new(0, 0)).unwrap();
        for (x, z) in [(0, 0), (2, 2), (15, 15)] {
            for y in [WORLD_MIN_Y, -1, 0, 1, 8, 15, 16, 17, 31, 32, 319] {
                let position = VoxelCoord::new(x, y, z);
                let exact = (y..WORLD_MAX_Y_EXCLUSIVE).any(|height| {
                    let block = chunk.block_at(VoxelCoord::new(x, height, z));
                    registries
                        .world()
                        .block_for_state(block)
                        .is_none_or(|definition| definition.is_opaque())
                });
                assert_eq!(
                    chunk.has_opaque_block_at_or_above(registries.world(), position),
                    exact,
                    "sparse section sky scan diverged at {position:?}"
                );
            }
        }
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn generated_sky_has_morning_afternoon_evening_and_night_but_no_light_in_old_graph() {
    let registries = build_registries();
    let mut state = AppState::new();
    let coord = VoxelCoord::new(2, 8, 2);
    assert_eq!(assess_generated_skylight(&registries, &state, coord), 0);
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x534B_594C_4947_4854),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let floor = (-20..=8)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(2, y, 2))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let outside = VoxelCoord::new(2, floor + 1, 2);
    assert_eq!(state.world().block_at(outside), Some(BlockStateId::AIR));
    let day_ticks = registries.core().calendar().ticks_per_day();
    for (tick, expected) in [
        (0, 9_u8),
        (day_ticks / 4, 14),
        (day_ticks / 2, 6),
        (day_ticks * 3 / 4, 0),
    ] {
        apply_clock_advance(&mut state, SimulationTick::new(tick));
        assert_eq!(
            assess_generated_skylight(&registries, &state, outside),
            expected
        );
        assert_eq!(
            assess_local_illumination(&registries, &state, outside).level(),
            0
        );
        assert_eq!(
            assess_local_illumination(&registries, &state, outside).strongest_source(),
            None
        );
    }
    let before = state.clone();
    assert_eq!(assess_generated_skylight(&registries, &state, outside), 0);
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    assert_eq!(assess_generated_skylight(&registries, &loaded, outside), 0);
}

/// Generated-world vision depends on ambient daylight or genuine artificial
/// illumination, not the existence of a known source in hidden state.
#[test]
fn night_hides_real_surface_food_from_player_sight_without_erasing_custody() {
    use crate::content::{
        CAMPFIRE_FUEL_MASS, ENERGY_STONE_RING_CAMPFIRE, FORM_FOOD, FORM_LOG, FORM_LUMP,
        MATERIAL_BERRIES, MATERIAL_STONE, MATERIAL_WOOD,
    };
    use crate::core::quantity::{Mass, Temperature};
    use crate::energy::{validate_assemble_energy_store, validate_combust_fuel};
    use crate::inventory::deposit_bulk_for_test;
    use crate::material::{CommodityKey, MaterialComposition};
    use crate::player::validate_admit_player;
    use crate::surface::{
        AdjacentSurfaceResource, SurfaceResourceKind, SurfaceResourceSpec,
        validate_create_surface_resources,
    };
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x534B_594C_4947_4854),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let floor = (-20..=8)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(2, y, 2))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    let patch = VoxelCoord::new(2, floor + 1, 2);
    let carried = validate_admit_player(&registries, &state, patch)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let source = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        patch,
        CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
        Mass::from_milligrams(400_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(MATERIAL_BERRIES),
    )
    .unwrap();
    let plan = validate_create_surface_resources(&registries, &state, [source]).unwrap();
    let source_id = plan.resource_ids().next().unwrap();
    plan.commit(&mut state).unwrap();
    let visible = |state: &AppState| {
        AdjacentSurfaceResource::visible_in_generated_world(&registries, state)
            .any(|sighting| sighting.resource() == source_id)
    };
    assert!(visible(&state));
    let day_ticks = registries.core().calendar().ticks_per_day();
    apply_clock_advance(&mut state, SimulationTick::new(3 * day_ticks / 4));
    assert_eq!(assess_generated_skylight(&registries, &state, patch), 0);
    assert!(
        !visible(&state),
        "unlit night must hide even a previously observed patch"
    );
    assert_eq!(
        state.surface().get(source_id).unwrap().remaining_mass(),
        Mass::from_milligrams(400_000)
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    assert!(!visible(&loaded));

    // A legitimately fueled campfire gives the player back local sight at night.
    let mut lit = loaded.clone();
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_000_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            CAMPFIRE_FUEL_MASS,
        ),
    ] {
        deposit_bulk_for_test(&registries, &mut lit, carried, commodity, mass).unwrap();
    }
    let fire =
        validate_assemble_energy_store(&registries, &lit, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut lit)
            .unwrap();
    validate_combust_fuel(&registries, &lit, fire, carried)
        .unwrap()
        .commit(&mut lit)
        .unwrap();
    assert_eq!(assess_generated_skylight(&registries, &lit, patch), 0);
    assert!(assess_local_illumination(&registries, &lit, patch).level() > 0);
    assert!(
        visible(&lit),
        "real finite campfire light must restore sight in darkness"
    );
    assert_eq!(validate_loaded_state(&registries, &lit), Ok(()));

    apply_clock_advance(&mut state, SimulationTick::new(day_ticks));
    assert!(
        visible(&state),
        "daybreak should reveal the same persisted food"
    );
}

#[test]
fn crown_shade_falls_toward_the_perimeter_and_daylight_budget_matches_sky_levels() {
    assert_eq!(
        (0..=4)
            .map(|distance| crown_shade_at_distance(3, distance))
            .collect::<Vec<_>>(),
        vec![6, 6, 4, 2, 0]
    );
    assert_eq!(crown_shade_at_distance(1, 0), 2);
    assert_eq!(crown_shade_at_distance(1, 1), 2);
    assert_eq!(crown_shade_at_distance(0, 0), 0);
    let calendar = build_registries().core().calendar();
    let phase_ticks = u128::from(calendar.ticks_per_day() / 4);
    assert_eq!(
        daylight_exposure_after_canopy(calendar, 0),
        29 * phase_ticks
    );
    assert_eq!(daylight_exposure_after_canopy(calendar, 8), 7 * phase_ticks);
    assert_eq!(
        daylight_exposure_after_canopy(calendar, 12),
        2 * phase_ticks
    );
    assert_eq!(daylight_exposure_after_canopy(calendar, 14), 0);
}

#[test]
fn short_valid_day_exposes_the_actual_daylight_integral() {
    use crate::core::time::CalendarDefinition;

    // Five 3.6-second ticks form a physically valid 18-second day. The sky's
    // four phases last 2, 1, 1, and 1 ticks, not 1.25 ticks each.
    let calendar = CalendarDefinition::new(5, 18, 8, 12);
    let actual_daylight = [9_u128, 9, 14, 6, 0].into_iter().sum::<u128>();
    assert_eq!(daylight_exposure_after_canopy(calendar, 0), actual_daylight);
    assert_eq!(daylight_exposure_after_canopy(calendar, 8), 8);
    assert_eq!(daylight_exposure_after_canopy(calendar, 12), 2);
    assert_eq!(daylight_exposure_after_canopy(calendar, 14), 0);
}

/// A real seed-rooted deciduous tree changes the understory as atmospheric
/// carbon becomes wood. It casts no solid voxel, so the same food can still
/// be seen, but the light read must track crown size and calendar season.
#[test]
fn seed_rooted_tree_growth_and_season_change_real_canopy_daylight() {
    use crate::world::WorldGenerationProfile;
    let registries = build_registries();
    let calendar = registries.core().calendar();
    let days_per_season =
        u64::from(calendar.days_per_month()) * u64::from(calendar.months_per_year() / 4);
    let season_ticks = calendar.ticks_per_day() * days_per_season;
    let year_ticks = season_ticks * 4;
    let mut observed = None;
    for seed_value in 1..300 {
        let seed = WorldGenerationSeed::new(seed_value);
        let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
        let Some(origin) =
            super::super::trees::seeded_tree_identity(profile, ChunkCoord::new(0, 0))
        else {
            continue;
        };
        if origin.canopy_radius_voxels(SimulationTick::ZERO) != 0
            || origin.canopy_radius_voxels(SimulationTick::new(year_ticks * 48 + season_ticks)) < 2
        {
            continue;
        }
        let root = origin.root();
        let position = VoxelCoord::new(root.x() + 1, root.y(), root.z());
        if super::super::generation::terrain_height(seed, position.x(), position.z())
            >= position.y()
        {
            continue;
        }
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
        if state.world().block_at(position) != Some(BlockStateId::AIR) {
            continue;
        }
        observed = Some((state, root, position));
        break;
    }
    let (mut state, root, position) = observed
        .expect("a finite seed search provides a juvenile tree with a clear understory cell");
    let tree = *state.world().tree_at(root).unwrap();
    assert_eq!(tree.canopy_radius_voxels(SimulationTick::ZERO), 0);
    assert!(
        !has_open_sky(&registries, &state, root),
        "the rooted trunk must occlude its own ground cell"
    );
    assert!(
        !has_open_sky(
            &registries,
            &state,
            VoxelCoord::new(root.x(), root.y() + 1, root.z())
        ),
        "the upper trunk cell must remain solid to the sky"
    );
    assert!(
        has_open_sky(&registries, &state, position),
        "diffuse canopy shade beside the trunk is not a full-cell ceiling"
    );
    apply_clock_advance(&mut state, SimulationTick::new(season_ticks));
    assert_eq!(calendar.date_at(state.tick()).season(), Season::Summer);
    let juvenile_summer = assess_generated_skylight(&registries, &state, position);
    assert_eq!(juvenile_summer, 9);
    let after_four_years = year_ticks * 4 + season_ticks;
    apply_clock_advance(&mut state, SimulationTick::new(after_four_years));
    assert_eq!(calendar.date_at(state.tick()).season(), Season::Summer);
    let sapling_radius = tree.canopy_radius_voxels(state.tick());
    assert!(sapling_radius >= 1);
    let sapling_summer = assess_generated_skylight(&registries, &state, position);
    assert!(sapling_summer < juvenile_summer);
    assert_eq!(
        sapling_summer,
        9 - crown_shade_at_distance(sapling_radius, 1)
    );

    let after_forty_eight_years = year_ticks * 48 + season_ticks;
    apply_clock_advance(&mut state, SimulationTick::new(after_forty_eight_years));
    let grown_radius = tree.canopy_radius_voxels(state.tick());
    assert!(
        grown_radius >= 2,
        "time alone enlarges the same rooted crown"
    );
    let grown_summer = assess_generated_skylight(&registries, &state, position);
    assert_eq!(grown_summer, 9 - crown_shade_at_distance(grown_radius, 1));
    assert!(grown_summer < sapling_summer);

    // With the same mature tree still rooted, leafless winter admits the
    // full open-column light. Neither transition moves or creates wood lots.
    let winter = year_ticks * 48 + season_ticks * 3;
    apply_clock_advance(&mut state, SimulationTick::new(winter));
    assert_eq!(calendar.date_at(state.tick()).season(), Season::Winter);
    assert_eq!(assess_generated_skylight(&registries, &state, position), 9);
    assert_eq!(state.world().tree_at(root).copied(), Some(tree));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert_eq!(
        assess_generated_skylight(&registries, &restored, position),
        9
    );
}

#[test]
fn mature_canopy_shades_an_open_downhill_column_but_not_air_above_its_crown() {
    use crate::world::WorldGenerationProfile;

    let registries = build_registries();
    let calendar = registries.core().calendar();
    let season_ticks = calendar.ticks_per_day()
        * u64::from(calendar.days_per_month())
        * u64::from(calendar.months_per_year() / 4);
    let summer = SimulationTick::new(season_ticks * (48 * 4 + 1));
    // Find real generated open ground at least two voxels below a nearby tree root.
    let (seed, root, valley, radius) = (1..2_000)
        .find_map(|value| {
            let seed = WorldGenerationSeed::new(value);
            let tree = super::super::trees::seeded_tree_identity(
                WorldGenerationProfile::new(seed, BLOCK_STATE_STONE),
                ChunkCoord::new(0, 0),
            )?;
            let root = tree.root();
            let radius = tree.canopy_radius_voxels(summer);
            if radius < 2 {
                return None;
            }
            (-2_i64..=2)
                .flat_map(|dx| (-2_i64..=2).map(move |dz| (dx, dz)))
                .filter(|&(dx, dz)| dx != 0 || dz != 0)
                .find_map(|(dx, dz)| {
                    let x = root.x() + dx;
                    let z = root.z() + dz;
                    let floor = super::super::generation::terrain_height(seed, x, z);
                    let site = VoxelCoord::new(x, floor + 1, z);
                    (site.y() <= root.y() - 2).then_some((seed, root, site, radius))
                })
        })
        .expect("generated terrain has a valley under a mature neighboring crown");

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
    assert!(state.world().tree_at(root).is_some());
    assert_eq!(state.world().block_at(valley), Some(BlockStateId::AIR));
    assert!(has_open_sky(&registries, &state, valley));
    apply_clock_advance(&mut state, summer);
    assert_eq!(calendar.date_at(state.tick()).season(), Season::Summer);

    let distance = root
        .x()
        .abs_diff(valley.x())
        .max(root.z().abs_diff(valley.z()));
    let shade = crown_shade_at_distance(radius, distance);
    assert!(shade > 0);
    assert_eq!(
        assess_generated_skylight(&registries, &state, valley),
        9_u8.saturating_sub(shade),
        "being two or more voxels downhill cannot make an overhead crown disappear"
    );
    let above = VoxelCoord::new(valley.x(), root.y() + 6, valley.z());
    assert!(has_open_sky(&registries, &state, above));
    assert_eq!(assess_generated_skylight(&registries, &state, above), 9);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn transplanted_overlapping_crowns_compound_actual_skylight_and_survive_load() {
    use crate::player::validate_admit_player;
    use crate::world::{WorldGenerationProfile, validate_transplant_juvenile};

    let registries = build_registries();
    let left_chunk = ChunkCoord::new(0, 0);
    let right_chunk = ChunkCoord::new(1, 0);
    // Adjacent naturally seeded trees are spaced apart. Relocating a real
    // juvenile closer to its neighbor makes their mature crowns overlap.
    let (seed, from, to, other, site) = (1..20_000)
        .find_map(|value| {
            let seed = WorldGenerationSeed::new(value);
            let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
            let left = super::super::trees::seeded_tree_identity(profile, left_chunk)?;
            let right = super::super::trees::seeded_tree_identity(profile, right_chunk)?;
            let from = left.root();
            let other = right.root();
            let to = VoxelCoord::new(from.x() + 2, from.y(), from.z());
            let player = VoxelCoord::new(from.x() + 1, from.y(), from.z());
            let site_x = if other.x() == to.x() + 3 {
                to.x() + 2
            } else {
                to.x() + 3
            };
            let site = VoxelCoord::new(site_x, from.y().max(other.y()) + 1, other.z());
            (left.initial_wood().milligrams() == 8_000_000
                && other.x() > to.x() + 2
                && other.x() - to.x() <= 6
                && from.z().abs_diff(other.z()) <= 3
                && from.y().abs_diff(other.y()) <= 4
                && super::super::generation::terrain_height(seed, player.x(), player.z())
                    == from.y() - 1
                && super::super::generation::terrain_height(seed, to.x(), to.z()) == to.y() - 1
                && super::super::generation::terrain_height(seed, site.x(), site.z()) < site.y())
            .then_some((seed, from, to, other, site))
        })
        .expect("nearby original trees and a clear juvenile transplant site exist");
    let mut state = AppState::new();
    validate_admit_player(
        &registries,
        &state,
        VoxelCoord::new(from.x() + 1, from.y(), from.z()),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for chunk in [left_chunk, right_chunk] {
        validate_generate_chunk(&registries, &state, seed, chunk, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    assert!(state.world().tree_at(from).is_some());
    assert!(state.world().tree_at(other).is_some());
    let transplanted = validate_transplant_juvenile(&registries, &state, from, to)
        .unwrap()
        .commit(&registries, &mut state)
        .unwrap();
    assert_eq!(transplanted.from(), from);
    assert_eq!(transplanted.to(), to);

    let calendar = registries.core().calendar();
    let season_ticks = calendar.ticks_per_day()
        * u64::from(calendar.days_per_month())
        * u64::from(calendar.months_per_year() / 4);
    let year_ticks = season_ticks * 4;
    let matured_summer = (super::super::trees::BIOLOGICAL_YEAR_TICKS * 40).div_ceil(year_ticks)
        * year_ticks
        + season_ticks;
    apply_clock_advance(&mut state, SimulationTick::new(matured_summer));
    let left_radius = state
        .world()
        .tree_at(to)
        .unwrap()
        .canopy_radius_voxels(state.tick());
    let right_radius = state
        .world()
        .tree_at(other)
        .unwrap()
        .canopy_radius_voxels(state.tick());
    assert_eq!((left_radius, right_radius), (3, 3));
    assert!(has_open_sky(&registries, &state, site));
    let local_shade = |root: VoxelCoord| {
        let distance = root.x().abs_diff(site.x()).max(root.z().abs_diff(site.z()));
        crown_shade_at_distance(3, distance)
    };
    let left_shade = local_shade(to);
    let right_shade = local_shade(other);
    let overlap_shade = left_shade + right_shade;
    assert!(left_shade > 0 && right_shade > 0);
    assert!(overlap_shade > left_shade.max(right_shade));
    assert_eq!(
        living_canopy_shade_at(&registries, &state, site, state.tick()),
        overlap_shade
    );
    assert_eq!(
        assess_generated_skylight(&registries, &state, site),
        9_u8.saturating_sub(overlap_shade)
    );
    apply_clock_advance(
        &mut state,
        SimulationTick::new(matured_summer + calendar.ticks_per_day() / 4),
    );
    assert_eq!(
        assess_generated_skylight(&registries, &state, site),
        14_u8.saturating_sub(overlap_shade),
        "overlapping canopy shade must use the same physical daylight scale"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert_eq!(
        assess_generated_skylight(&registries, &restored, site),
        14_u8.saturating_sub(overlap_shade)
    );
}

#[test]
fn physical_roof_and_tree_trunk_block_daylight_but_not_adjacent_outdoors() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x534B_594C_4947_4854),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let choose = (3..13)
        .flat_map(|x| (3..13).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            let floor = (-20..=8).rev().find(|&y| {
                state
                    .world()
                    .block_at(VoxelCoord::new(x, y, z))
                    .is_some_and(crate::world::BlockStateId::is_natural_ground)
            })?;
            let at = VoxelCoord::new(x, floor + 1, z);
            (state.world().block_at(at) == Some(BlockStateId::AIR)
                && state.world().tree_trunk_at(at).is_none()
                && state
                    .world()
                    .tree_trunk_at(VoxelCoord::new(x, floor + 2, z))
                    .is_none()
                && state.world().block_at(VoxelCoord::new(x, floor + 2, z))
                    == Some(BlockStateId::AIR))
            .then_some(at)
        })
        .unwrap();
    assert_eq!(assess_generated_skylight(&registries, &state, choose), 9);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(choose.x(), choose.y() + 2, choose.z()),
        BLOCK_STATE_STONE,
    );
    assert_eq!(assess_generated_skylight(&registries, &state, choose), 0);
    assert_eq!(
        assess_local_illumination(&registries, &state, choose).level(),
        0
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
