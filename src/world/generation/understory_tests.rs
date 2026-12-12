//! Habitat-specific edible understory must be physical, finite, and replayable.

use super::*;
use crate::content::{BLOCK_STATE_STONE, FORM_FOOD, build_registries};
use crate::core::state::{AppState, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::surface::{
    player_surface_gathering_options, validate_start_player_surface_gathering_option,
};
use crate::world::{
    BlockStateId, WorldGenerationSeed, validate_generate_chunk,
    validate_generate_player_neighborhood,
};
use std::collections::BTreeSet;

#[test]
fn biome_transition_does_not_discard_a_valid_understory_alternative() {
    let registries = build_registries();
    let state = AppState::new();
    let mut recovered_species = BTreeSet::new();
    'seeds: for seed_value in 0..8 {
        let seed = WorldGenerationSeed::new(seed_value);
        let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
        for district_x in -24..24_i64 {
            for district_z in -24..24_i64 {
                let district = ChunkCoord::new(district_x * 2, district_z * 2);
                let hash = district_hash(profile, district);
                let coord = ChunkCoord::new(
                    district.x() + (hash & 1) as i64,
                    district.z() + ((hash >> 1) & 1) as i64,
                );
                let (_, x, z) = site_origin(profile, coord).unwrap();
                if understory_crop(super::super::habitat_at(seed, x, z), hash).is_some() {
                    continue;
                }
                if seeded_understory_candidates(profile, coord)
                    .next()
                    .is_none()
                {
                    continue;
                }
                let chunk = super::super::build_generated_chunk(registries.world(), profile, coord)
                    .unwrap();
                let Some(spec) = seeded_understory_spec(&registries, &state, profile, &chunk, &[])
                else {
                    continue;
                };
                let position = spec.position();
                assert_ne!(
                    (position.x(), position.z()),
                    (x, z),
                    "the first site has no suitable crop in this habitat"
                );
                let (_, commodity, mass) = seeded_understory_candidates(profile, coord)
                    .find(|(candidate, _, _)| *candidate == position)
                    .expect("world generation selects only seeded sites");
                let material = commodity.material();
                assert!(
                    seeded_understory_perennial_matches(profile, position, commodity, mass),
                    "generated understory must have a valid seed-bound trusted-load identity"
                );
                recovered_species.insert(material);
                if recovered_species.len() == 2 {
                    break 'seeds;
                }
            }
        }
    }
    assert_eq!(
        recovered_species,
        BTreeSet::from([MATERIAL_WILD_TUBERS, MATERIAL_EDIBLE_FUNGI]),
        "both understory crops should survive physical site fallback at habitat boundaries"
    );
}

#[test]
fn roots_and_fungi_offer_distinct_real_survival_tradeoffs() {
    use crate::survival::FoodCategory;
    let registries = build_registries();
    let tubers = registries
        .survival()
        .get_food(CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_FOOD))
        .expect("registered tubers must be edible");
    let fungi = registries
        .survival()
        .get_food(CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_FOOD))
        .expect("registered fungi must be edible");
    assert_eq!(tubers.category(), FoodCategory::Grain);
    assert_eq!(fungi.category(), FoodCategory::Protein);
    assert!(tubers.dietary_energy() > fungi.dietary_energy());
    assert!(fungi.hydration_multiplier_ppm() > tubers.hydration_multiplier_ppm());
    assert!(fungi.shelf_life() < tubers.shelf_life());
}

#[test]
fn seeded_understory_has_real_biome_preferences_and_distinct_species() {
    let mut observed = [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()];
    let mut absent = [0_u32; 3];
    let mut biomass = [(u64::MAX, 0_u64); 2];
    let mut locations = BTreeSet::new();
    for seed_value in 0..4 {
        let seed = WorldGenerationSeed::new(seed_value);
        let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
        for district_x in -18..18_i64 {
            for district_z in -18..18_i64 {
                let district = ChunkCoord::new(district_x * 2, district_z * 2);
                let hash = district_hash(profile, district);
                let chunk = ChunkCoord::new(
                    district.x() + (hash & 1) as i64,
                    district.z() + ((hash >> 1) & 1) as i64,
                );
                let (_, x, z) = site_origin(profile, chunk).unwrap();
                assert_eq!(ChunkCoord::containing(VoxelCoord::new(x, 0, z)), chunk,);
                assert!(locations.insert((seed_value, x, z)));
                let biome = super::super::habitat_at(seed, x, z);
                let kind = match biome {
                    HabitatKind::DryScrub => 0,
                    HabitatKind::MixedWoodland => 1,
                    HabitatKind::DampGrove => 2,
                };
                match understory_crop(biome, hash) {
                    Some((commodity, mass)) => {
                        assert_eq!(commodity.form(), FORM_FOOD);
                        assert!(mass > Mass::ZERO);
                        observed[kind].insert(commodity.material());
                        let species = if commodity.material() == MATERIAL_WILD_TUBERS {
                            0
                        } else {
                            1
                        };
                        biomass[species].0 = biomass[species].0.min(mass.milligrams());
                        biomass[species].1 = biomass[species].1.max(mass.milligrams());
                    }
                    None => absent[kind] += 1,
                }
            }
        }
    }
    assert!(
        biomass
            .iter()
            .all(|(minimum, maximum)| maximum - minimum >= 100_000),
        "different districts must vary actual available plant biomass",
    );
    assert_eq!(observed[0], BTreeSet::from([MATERIAL_WILD_TUBERS]));
    assert_eq!(
        observed[1],
        BTreeSet::from([MATERIAL_WILD_TUBERS, MATERIAL_EDIBLE_FUNGI]),
        "mixed woodland must support both understory food niches",
    );
    assert_eq!(observed[2], BTreeSet::from([MATERIAL_EDIBLE_FUNGI]));
    assert!(
        absent.iter().all(|count| *count > 0),
        "each biome includes naturally bare undergrowth districts",
    );
}

#[test]
fn wild_dry_staples_are_sparse_and_harvestable_without_refilling() {
    use crate::survival::FoodCategory;
    use crate::world::validate_generate_natural_chunk;
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(1);
    let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
    for (material, category, minimum, maximum) in [
        (MATERIAL_GRAIN, FoodCategory::Grain, 180_000, 500_000),
        (MATERIAL_LEGUMES, FoodCategory::Protein, 160_000, 400_000),
    ] {
        let mut found = None;
        'districts: for x in -12..=12 {
            for z in -12..=12 {
                let district = ChunkCoord::new(x * 2, z * 2);
                let hash = district_hash(profile, district);
                let chunk = ChunkCoord::new(
                    district.x() + (hash & 1) as i64,
                    district.z() + ((hash >> 1) & 1) as i64,
                );
                if seeded_understory_candidates(profile, chunk)
                    .next()
                    .is_some()
                    || !seeded_low_growth_sites(profile, chunk).any(|(_, habitat, hash)| {
                        staple_crop(habitat, hash)
                            .is_some_and(|(key, _)| key.material() == material)
                    })
                {
                    continue;
                }
                let mut state = AppState::new();
                validate_generate_natural_chunk(
                    &registries,
                    &state,
                    seed,
                    chunk,
                    BLOCK_STATE_STONE,
                )
                .unwrap()
                .commit(&mut state)
                .unwrap();
                let source = state
                    .surface()
                    .resources()
                    .find(|r| r.commodity().material() == material)
                    .map(|r| (r.id(), r.position(), r.remaining_mass()));
                if let Some((id, position, mass)) = source {
                    found = Some((state, id, position, mass));
                    break 'districts;
                }
            }
        }
        let (mut state, id, position, crop) = found.expect("seed supports each dry staple");
        assert!((minimum..maximum).contains(&crop.milligrams()));
        assert!(state.world().has_rootable_soil_floor(position));
        validate_admit_player(&registries, &state, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        if let Some(expansion) = validate_generate_player_neighborhood(&registries, &state).unwrap()
        {
            expansion.commit(&mut state).unwrap();
        }
        let key = CommodityKey::new(material, FORM_FOOD);
        let before = calculate_matter_accounting(&state).unwrap().total();
        let option = player_surface_gathering_options(&registries, &state)
            .unwrap()
            .into_iter()
            .find(|option| option.resource() == id)
            .unwrap();
        let food = option.food_value(&registries, &state).unwrap().unwrap();
        assert_eq!(food.category(), category);
        assert_eq!(food.hydration_multiplier_ppm(), 0);
        assert_eq!(option.maximum_mass_at(&state), crop);
        validate_start_player_surface_gathering_option(&registries, &state, option, crop)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        for _ in 0..400 {
            if state.player_work().active().is_none() {
                break;
            }
            let _ = advance_tick(&registries, &mut state).unwrap();
            let _ = advance_tick(&registries, &mut replay).unwrap();
        }
        assert!(state.player_work().active().is_none());
        assert_eq!(state, replay);
        assert_eq!(
            state.surface().get(id).unwrap().remaining_mass(),
            Mass::ZERO
        );
        assert!(
            !state
                .surface()
                .get(id)
                .unwrap()
                .rooted_biomass_occupies_site()
        );
        let pack = state.logistics().player().unwrap().carried_stockpile();
        assert_eq!(
            state.inventory().get_stockpile(pack).unwrap().get_mass(key),
            crop
        );
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        assert!(
            player_surface_gathering_options(&registries, &state)
                .unwrap()
                .into_iter()
                .all(|option| option.resource() != id)
        );
        prove_annual_seed_loop(&registries, &mut state, material);
    }
}

/// A cancelled sowing returns the seed at its actual age and releases the plot.
fn prove_seed_recovery(
    registries: &crate::registry::Registries,
    state: &AppState,
    plot: crate::surface::SurfaceResourceId,
    expected_fertility: u32,
) {
    use crate::core::state::apply_clock_advance;
    use crate::inventory::{STORAGE_AGE_PARTS_PER_TICK, project_material_stacks};
    use crate::surface::{ANNUAL_SEED_MASS, player_annual_recovery_options, recover_annual_seed};
    let mut branch = state.clone();
    let source = branch.surface().get(plot).unwrap();
    let position = source.position();
    let commodity = source.commodity();
    let original_age = source.ambient_age_parts_at_created_at();
    let pack = branch.logistics().player().unwrap().carried_stockpile();
    let before_mass = branch
        .inventory()
        .get_stockpile(pack)
        .unwrap()
        .get_mass(commodity);
    let total = calculate_matter_accounting(&branch).unwrap().total();
    let now = SimulationTick::new(branch.tick().value() + 10);
    apply_clock_advance(&mut branch, now);
    let before = branch.clone();
    assert!(
        player_annual_recovery_options(registries, &branch)
            .iter()
            .any(|option| option.resource == plot && option.blocker.is_none())
    );
    assert_eq!(branch, before);
    let saved = serde_json::to_vec(&SaveEnvelope::new(registries, &branch)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(registries)
        .unwrap();
    for current in [&mut branch, &mut replay] {
        recover_annual_seed(registries, current, plot).unwrap();
        assert_eq!(
            current
                .inventory()
                .get_stockpile(pack)
                .unwrap()
                .get_mass(commodity),
            before_mass.checked_add(ANNUAL_SEED_MASS).unwrap()
        );
        let source = current.surface().get(plot).unwrap();
        assert!(!source.rooted_biomass_occupies_site());
        assert!(source.annual_photosynthetic_input().is_zero());
        assert_eq!(calculate_matter_accounting(current).unwrap().total(), total);
        let cleared = current.clone();
        assert!(recover_annual_seed(registries, current, plot).is_err());
        assert_eq!(*current, cleared);
        assert_eq!(validate_loaded_state(registries, current), Ok(()));
        let stack = project_material_stacks(registries, current, pack)
            .unwrap()
            .into_iter()
            .find(|stack| {
                stack.commodity() == commodity
                    && stack.ambient_storage_age_parts()
                        == original_age + 10 * STORAGE_AGE_PARTS_PER_TICK
                    && stack.mass() >= ANNUAL_SEED_MASS
            })
            .expect("original seed age preserved");
        assert!(
            crate::surface::player_annual_planting_options(registries, current)
                .iter()
                .any(|option| option.position == position
                    && option.fertility_ppm == expected_fertility
                    && option.blocker.is_none())
        );
        crate::surface::plant_annual_crop(registries, current, &stack, position).unwrap();
        assert_eq!(calculate_matter_accounting(current).unwrap().total(), total);
        assert_eq!(validate_loaded_state(registries, current), Ok(()));
    }
    assert_eq!(branch, replay);
}

/// A harvested wild staple is a real seed source, not a fixture deposit.
fn prove_annual_seed_loop(
    registries: &crate::registry::Registries,
    state: &mut AppState,
    material: crate::material::MaterialId,
) {
    use crate::core::state::apply_clock_advance;
    use crate::inventory::project_material_stacks;
    use crate::surface::{
        ANNUAL_MAX_CROP, ANNUAL_RECOVERY_TICKS, ANNUAL_SEED_MASS, annual_crop_fertility,
        fertility_scaled_crop, plant_annual_crop,
    };
    use crate::world::{WEATHER_FRONT_TICKS, apply_natural_forage_cycle};

    let origin = state.logistics().player().unwrap().position();
    let pack = state.logistics().player().unwrap().carried_stockpile();
    let key = CommodityKey::new(material, FORM_FOOD);
    let total = calculate_matter_accounting(state).unwrap().total();
    let destination = [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .flat_map(|(dx, dz)| {
            [-1, 0, 1]
                .into_iter()
                .map(move |dy| VoxelCoord::new(origin.x() + dx, origin.y() + dy, origin.z() + dz))
        })
        .find(|site| crate::world::rooted_transplant_destination_clear(registries, state, *site))
        .expect("adjacent natural soil for seed planting");

    let mut expected_fertility = 1_000_000;
    for _ in 0..2 {
        crate::logistics::relocate_player_for_test(state, origin);
        let stack = project_material_stacks(registries, state, pack)
            .unwrap()
            .into_iter()
            .find(|stack| stack.commodity() == key && stack.mass() >= ANNUAL_SEED_MASS)
            .expect("saved viable crop seed");
        let carried_before = state.inventory().get_stockpile(pack).unwrap().get_mass(key);
        let before = state.clone();
        assert!(
            crate::surface::player_annual_planting_options(registries, state)
                .iter()
                .any(|option| option.position == destination
                    && option.stack.commodity() == key
                    && option.fertility_ppm == expected_fertility
                    && option.blocker.is_none())
        );
        assert_eq!(*state, before);
        assert!(plant_annual_crop(registries, state, &stack, origin).is_err());
        assert_eq!(*state, before);
        let plot = plant_annual_crop(registries, state, &stack, destination).unwrap();
        assert_eq!(
            annual_crop_fertility(state, state.surface().get(plot).unwrap()),
            Some(expected_fertility)
        );
        assert_eq!(
            state.inventory().get_stockpile(pack).unwrap().get_mass(key),
            carried_before.checked_sub(ANNUAL_SEED_MASS).unwrap()
        );
        assert_eq!(
            state.surface().get(plot).unwrap().remaining_mass(),
            Mass::ZERO
        );
        assert_eq!(
            state.surface().get(plot).unwrap().perennial_root_mass(),
            ANNUAL_SEED_MASS
        );
        assert_eq!(calculate_matter_accounting(state).unwrap().total(), total);
        prove_seed_recovery(registries, state, plot, expected_fertility);
        let before = state.clone();
        assert!(plant_annual_crop(registries, state, &stack, destination).is_err());
        assert_eq!(*state, before);
        let saved = serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap();
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(registries)
            .unwrap();
        assert_eq!(*state, replay);
        let earliest = state.tick().value() + ANNUAL_RECOVERY_TICKS;
        let early = SimulationTick::new((earliest - 1) / WEATHER_FRONT_TICKS * WEATHER_FRONT_TICKS);
        for branch in [&mut *state, &mut replay] {
            apply_clock_advance(branch, early);
            apply_natural_forage_cycle(registries, branch, early).unwrap();
            assert_eq!(
                branch.surface().get(plot).unwrap().remaining_mass(),
                Mass::ZERO
            );
        }
        for n in 1..=crate::content::DEFAULT_TICKS_PER_DAY / WEATHER_FRONT_TICKS * 7 {
            let front = SimulationTick::new(early.value() + n * WEATHER_FRONT_TICKS);
            for branch in [&mut *state, &mut replay] {
                apply_clock_advance(branch, front);
                apply_natural_forage_cycle(registries, branch, front).unwrap();
            }
            if !state
                .surface()
                .get(plot)
                .unwrap()
                .remaining_mass()
                .is_zero()
            {
                break;
            }
        }
        assert_eq!(*state, replay);
        let record = state.surface().get(plot).unwrap();
        let crop = record.remaining_mass();
        assert!(
            crop > ANNUAL_SEED_MASS
                && crop <= fertility_scaled_crop(ANNUAL_MAX_CROP, expected_fertility),
            "annual yield {crop:?}"
        );
        assert_eq!(
            record.annual_photosynthetic_input(),
            crop.checked_sub(ANNUAL_SEED_MASS).unwrap()
        );
        assert_eq!(record.perennial_root_mass(), Mass::ZERO);
        assert_eq!(calculate_matter_accounting(state).unwrap().total(), total);
        assert_eq!(validate_loaded_state(registries, state), Ok(()));
        let mut forged = serde_json::to_value(SaveEnvelope::new(registries, state)).unwrap();
        forged["state"]["systems"]["surface"]["resources"][plot.value().to_string()]["perennial"]
            ["assimilated"] = serde_json::json!(999_999_999);
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(registries)
                .is_err()
        );

        crate::logistics::relocate_player_for_test(state, destination);
        let option = player_surface_gathering_options(registries, state)
            .unwrap()
            .into_iter()
            .find(|option| option.resource() == plot)
            .unwrap();
        validate_start_player_surface_gathering_option(registries, state, option, crop)
            .unwrap()
            .commit(state)
            .unwrap();
        for _ in 0..400 {
            if state.player_work().active().is_none() {
                break;
            }
            let _ = advance_tick(registries, state).unwrap();
        }
        assert!(state.player_work().active().is_none());
        assert_eq!(
            state.surface().get(plot).unwrap().remaining_mass(),
            Mass::ZERO
        );
        assert!(
            !state
                .surface()
                .get(plot)
                .unwrap()
                .rooted_biomass_occupies_site()
        );
        assert_eq!(
            state.inventory().get_stockpile(pack).unwrap().get_mass(key),
            carried_before
                .checked_sub(ANNUAL_SEED_MASS)
                .unwrap()
                .checked_add(crop)
                .unwrap()
        );
        assert_eq!(calculate_matter_accounting(state).unwrap().total(), total);
        assert_eq!(validate_loaded_state(registries, state), Ok(()));
        let cost = if material == MATERIAL_LEGUMES {
            125_000
        } else {
            250_000
        };
        let harvested = state.surface().get(plot).unwrap().depleted_at().unwrap();
        let elapsed = state.tick().value() - harvested.value();
        expected_fertility = (expected_fertility - cost).max(400_000)
            + (elapsed * 1_000_000 / (30 * crate::content::DEFAULT_TICKS_PER_DAY)) as u32;
        let cleared = crate::surface::player_annual_planting_options(registries, state);
        // The player is on the harvested cell; options are only for adjacent sites.
        assert!(cleared.iter().all(|option| option.position != destination));
        crate::logistics::relocate_player_for_test(state, origin);
        assert!(
            crate::surface::player_annual_planting_options(registries, state)
                .iter()
                .any(|option| option.position == destination
                    && option.fertility_ppm == expected_fertility)
        );
    }
}

fn tuber_world() -> (
    crate::registry::Registries,
    AppState,
    crate::surface::SurfaceResourceId,
) {
    let registries = build_registries();
    let key = CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_FOOD);
    for seed_value in 0..80 {
        let seed = WorldGenerationSeed::new(seed_value);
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
        let spawn = VoxelCoord::new(0, terrain_height(seed, 0, 0) + 1, 0);
        validate_admit_player(&registries, &state, spawn)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let candidate = state
            .surface()
            .perennial_resources()
            .find(|r| r.commodity() == key)
            .map(|r| (r.id(), r.position()));
        if let Some((id, position)) = candidate {
            crate::logistics::relocate_player_for_test(&mut state, position);
            if crate::surface::player_shrub_options(&registries, &state)
                .iter()
                .any(|option| {
                    option.from == position
                        && option.blocker
                            == Some(crate::surface::ShrubTransplantError::HarvestFirst)
                })
            {
                return (registries, state, id);
            }
        }
    }
    panic!("seeded wilderness should contain a tuber patch");
}

#[test]
fn harvested_tuber_patch_transplants_and_regrows_from_finite_reserve() {
    use crate::core::state::apply_clock_advance;
    use crate::surface::{player_shrub_options, validate_player_shrub_option};
    use crate::world::{
        ForageGrowthBlocker, WEATHER_FRONT_TICKS, apply_natural_forage_cycle, assess_forage_growth,
    };

    let (registries, mut state, id) = tuber_world();
    let original = state.surface().get(id).unwrap().remaining_mass();
    let reserve = Mass::from_milligrams(original.milligrams() / 2);
    let total = calculate_matter_accounting(&state).unwrap().total();
    let origin = state.surface().get(id).unwrap().position();
    for _ in 0..2 {
        if state.surface().get(id).unwrap().remaining_mass().is_zero() {
            break;
        }
        let option = player_surface_gathering_options(&registries, &state)
            .unwrap()
            .into_iter()
            .find(|option| option.resource() == id)
            .unwrap();
        validate_start_player_surface_gathering_option(
            &registries,
            &state,
            option,
            option.maximum_mass_at(&state),
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        while state.player_work().active().is_some() {
            let _ = advance_tick(&registries, &mut state).unwrap();
        }
    }
    assert_eq!(
        state.surface().get(id).unwrap().remaining_mass(),
        Mass::ZERO
    );
    assert_eq!(
        state.surface().get(id).unwrap().perennial_root_mass(),
        reserve
    );
    let option = player_shrub_options(&registries, &state)
        .into_iter()
        .find(|option| option.from == origin && option.blocker.is_none())
        .expect("clear adjacent rootable garden");
    validate_player_shrub_option(&registries, &state, option)
        .unwrap()
        .commit(&registries, &mut state)
        .unwrap();
    assert_eq!(state.surface().get(id).unwrap().position(), option.to);
    assert!(matches!(
        assess_forage_growth(&registries, &state, state.surface().get(id).unwrap()),
        Err(ForageGrowthBlocker::Recovery { remaining_ticks })
            if remaining_ticks == crate::content::DEFAULT_TICKS_PER_DAY
    ));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, replay);

    let due = state.tick().value() + crate::content::DEFAULT_TICKS_PER_DAY;
    let early = SimulationTick::new((due - 1) / WEATHER_FRONT_TICKS * WEATHER_FRONT_TICKS);
    for branch in [&mut state, &mut replay] {
        apply_clock_advance(branch, early);
        apply_natural_forage_cycle(&registries, branch, early).unwrap();
        assert_eq!(
            branch.surface().get(id).unwrap().remaining_mass(),
            Mass::ZERO
        );
    }
    for n in 1..=crate::content::DEFAULT_TICKS_PER_DAY / WEATHER_FRONT_TICKS * 7 {
        let front = SimulationTick::new(early.value() + n * WEATHER_FRONT_TICKS);
        for branch in [&mut state, &mut replay] {
            apply_clock_advance(branch, front);
            apply_natural_forage_cycle(&registries, branch, front).unwrap();
        }
        if !state.surface().get(id).unwrap().remaining_mass().is_zero() {
            break;
        }
    }
    assert_eq!(state, replay);
    let patch = state.surface().get(id).unwrap();
    assert!(
        patch.remaining_mass() > Mass::ZERO,
        "viable spring regrowth"
    );
    assert_eq!(
        patch
            .remaining_mass()
            .checked_add(patch.perennial_root_mass()),
        Some(reserve)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn natural_understory_is_player_gatherable_conserved_and_survives_save_replay() {
    let registries = build_registries();
    let mut found = None;
    for seed_value in 0..32_u64 {
        let seed = WorldGenerationSeed::new(seed_value);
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
        let spawn = VoxelCoord::new(0, terrain_height(seed, 0, 0) + 1, 0);
        validate_admit_player(&registries, &state, spawn)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let observed = state
            .surface()
            .resources()
            .find(|record| {
                matches!(
                    record.commodity().material(),
                    MATERIAL_WILD_TUBERS | MATERIAL_EDIBLE_FUNGI
                )
            })
            .map(|record| (record.id(), record.position(), record.commodity()));
        if let Some((id, position, commodity)) = observed {
            found = Some((state, id, position, commodity));
            break;
        }
    }
    let (mut state, resource_id, position, commodity) =
        found.expect("sampled wilderness must contain a real understory food source");
    let before = state.surface().get(resource_id).unwrap().remaining_mass();
    assert_eq!(state.world().block_at(position), Some(BlockStateId::AIR));
    assert_eq!(
        state.world().block_at(VoxelCoord::new(
            position.x(),
            position.y() - 1,
            position.z()
        )),
        Some(crate::content::BLOCK_STATE_SOIL)
    );
    let total = calculate_matter_accounting(&state).unwrap().total();
    crate::logistics::relocate_player_for_test(&mut state, position);
    let gathering = player_surface_gathering_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == resource_id)
        .expect("real tubers and fungi must have a production gathering action");
    assert!(gathering.food_value(&registries, &state).unwrap().is_some());
    let harvest = Mass::from_milligrams(25_000);
    validate_start_player_surface_gathering_option(&registries, &state, gathering, harvest)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..400 {
        if state.player_work().active().is_none() {
            break;
        }
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert!(
        state.player_work().active().is_none(),
        "harvest must finish"
    );
    assert_eq!(
        state.surface().get(resource_id).unwrap().remaining_mass(),
        before.checked_sub(harvest).unwrap(),
    );
    let carried = state.logistics().player().unwrap().carried_stockpile();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(commodity),
        harvest,
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    if let Some(expansion) = validate_generate_player_neighborhood(&registries, &state).unwrap() {
        expansion.commit(&mut state).unwrap();
    }
    assert_eq!(
        state.surface().get(resource_id).unwrap().remaining_mass(),
        before.checked_sub(harvest).unwrap(),
        "exploration cannot refill the consumed fruiting body or tuber",
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
}
