//! Population fronts use real generated trees and physical surface custody.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::{apply_clock_advance, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::world::{ChunkCoord, validate_generate_chunk, validate_generate_player_neighborhood};

fn restored(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

fn generated_population() -> (Registries, AppState, TreeBirthRecord) {
    let registries = build_registries();
    let at = SimulationTick::new(RECRUITMENT_TICKS);
    for number in 1..128 {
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
        let spawn = VoxelCoord::new(0, terrain_height(seed, 0, 0) + 1, 0);
        let Ok(admit) = validate_admit_player(&registries, &state, spawn) else {
            continue;
        };
        admit.commit(&mut state).unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let profile = state.world().generation_profile().unwrap();
        let candidate = state.world().trees().copied().find_map(|parent| {
            choose_birth(&registries, &state, profile, parent, at, &BTreeSet::new())
        });
        if let Some(birth) = candidate
            && adjacent_approach(&registries, &state, birth.origin).is_some()
        {
            assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
            return (registries, state, birth);
        }
    }
    panic!("seeded woodland must offer a viable dispersal site");
}

#[test]
fn annual_recruitment_inherits_species_and_conserves_explicit_external_input() {
    let (registries, mut state, first) = generated_population();
    let at = first.at;
    let before = calculate_matter_accounting(&state).unwrap().total();
    let trees_before = state.world().trees().count();
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let mut replay = restored(&registries, &state);
    let _ = advance_tick(&registries, &mut state).unwrap();
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    let births = state.world().woodland_births().copied().collect::<Vec<_>>();
    assert!(!births.is_empty());
    assert_eq!(state.world().trees().count(), trees_before + births.len());
    let birth = *state.world().birth_at(first.identity()).unwrap();
    assert_eq!(birth, first);
    for birth in &births {
        let tree = *state.world().tree_at(birth.origin).unwrap();
        let parent = *state.world().tree_at(birth.parent_root).unwrap();
        assert_eq!(tree.species(), parent.species());
        assert_eq!(tree.sprouted_at(), at);
        assert_eq!(tree.wood_at(at), RECRUIT_WOOD);
        assert!(tree.wood_at(SimulationTick::new(at.value() + RECRUITMENT_TICKS)) > RECRUIT_WOOD);
        assert!(state.world().has_rootable_soil_floor(tree.root()));
        assert_eq!(
            state
                .world()
                .trees_near_horizontal(tree.root(), CROWN_CLEARANCE)
                .count(),
            1
        );
        assert!(tree.wanted_water(at, 1_000_000).is_zero());
        assert!(tree.wanted_nutrients(at, 1_000_000).is_zero());
    }
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(state, restored(&registries, &state));
    let once = state.clone();
    apply_natural_woodland_population_cycle(&registries, &mut state, at);
    assert_eq!(
        state, once,
        "one recruitment attempt per successful parent per year"
    );
}

#[test]
fn real_root_loss_requires_a_full_season_and_transfers_exact_deadwood() {
    let (registries, mut state, birth) = generated_population();
    let root = birth.parent_root;
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    // Establish an exact persistent soil-cut receipt through the world owner.
    // Excavation's separate inventory-output contract is covered by its tests.
    let cut_at = SimulationTick::new(POPULATION_TICKS);
    apply_clock_advance(&mut state, cut_at);
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        Mass::from_milligrams(1),
        cut_at,
    );
    let damaged = *state.world().tree_at(root).unwrap();
    let before = calculate_matter_accounting(&state).unwrap().total();
    for month in 1..3 {
        let early = SimulationTick::new(cut_at.value() + month * POPULATION_TICKS);
        apply_clock_advance(&mut state, early);
        apply_natural_woodland_population_cycle(&registries, &mut state, early);
        assert!(state.world().tree_at(root).is_some());
    }
    let at = SimulationTick::new(cut_at.value() + STRESS_TICKS);
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let mut replay = restored(&registries, &state);
    let _ = advance_tick(&registries, &mut state).unwrap();
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    assert!(state.world().tree_at(root).is_none());
    let record = *state
        .world()
        .felled_trees()
        .find(|record| record.root() == root)
        .unwrap();
    let death = record.natural_death().unwrap();
    assert_eq!(death.cause, MortalityCause::RootLoss);
    assert_eq!(death.wood, damaged.wood_at(at));
    let wood = state.surface().get(death.drop).unwrap();
    assert_eq!(wood.remaining_mass(), death.wood);
    assert_eq!(wood.position(), root);
    assert_eq!(wood.created_at(), at);
    assert!(super::super::is_decay_substrate(wood));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(state, restored(&registries, &state));
    let once = state.clone();
    apply_natural_woodland_population_cycle(&registries, &mut state, at);
    assert_eq!(state, once);

    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let index = state
        .world()
        .felled_trees()
        .position(|record| record.root() == root)
        .unwrap();
    for field in ["drop", "wood"] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["felled_trees"][index]["natural_death"][field] =
            serde_json::json!(u32::MAX);
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "forged death {field}"
        );
    }
    let mut forged = saved;
    forged["state"]["systems"]["world"]["felled_trees"][index]["natural_death"]["cause"] =
        serde_json::json!("Senescence");
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
}

#[test]
fn senescence_transfers_real_wood_instead_of_an_immortal_capped_tree() {
    let (registries, mut state, birth) = generated_population();
    let tree = *state.world().tree_at(birth.parent_root).unwrap();
    let years = lifespan_years(tree) - tree.initial_wood().milligrams() / 20_000_000;
    let at = SimulationTick::new(years * RECRUITMENT_TICKS);
    assert!(!death_is_due(
        tree,
        SimulationTick::new(at.value() - POPULATION_TICKS),
        MortalityCause::Senescence
    ));
    assert!(death_is_due(tree, at, MortalityCause::Senescence));
    apply_clock_advance(&mut state, at);
    let before = calculate_matter_accounting(&state).unwrap().total();
    apply_natural_woodland_population_cycle(&registries, &mut state, at);
    let record = state
        .world()
        .felled_trees()
        .find(|r| r.origin_root() == tree.origin_root())
        .unwrap();
    assert_eq!(
        record.natural_death().unwrap().cause,
        MortalityCause::Senescence
    );
    assert_eq!(record.natural_death().unwrap().wood, tree.wood_at(at));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn recruitment_rejects_blocked_root_sites_and_forged_parentage() {
    let (registries, mut state, first) = generated_population();
    let at = first.at;
    let profile = state.world().generation_profile().unwrap();
    let parent = *state.world().tree_at(first.parent_root).unwrap();
    let floor = VoxelCoord::new(first.origin.x(), first.origin.y() - 1, first.origin.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        Mass::from_milligrams(1),
        SimulationTick::ZERO,
    );
    assert!(!physical_birth_site(
        &registries,
        &state,
        first.origin,
        &BTreeSet::new()
    ));
    assert_ne!(
        choose_birth(&registries, &state, profile, parent, at, &BTreeSet::new()),
        Some(first)
    );
    apply_clock_advance(&mut state, at);
    apply_natural_woodland_population_cycle(&registries, &mut state, at);
    assert!(state.world().birth_at(first.identity()).is_none());
    assert_eq!(state, restored(&registries, &state));

    let (registries, mut state, first) = generated_population();
    apply_clock_advance(&mut state, first.at);
    apply_natural_woodland_population_cycle(&registries, &mut state, first.at);
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let index = state
        .world()
        .woodland_births()
        .position(|birth| birth.origin == first.origin)
        .unwrap();
    for field in ["at", "species", "parent", "parent_born", "parent_root"] {
        let mut forged = saved.clone();
        let record = &mut forged["state"]["systems"]["world"]["woodland_births"][index];
        record[field] = match field {
            "at" => serde_json::json!(0),
            "parent_born" => serde_json::json!(u64::MAX),
            "species" => serde_json::json!(if first.species == TreeSpecies::Juniper {
                "Oak"
            } else {
                "Juniper"
            }),
            _ => serde_json::to_value(first.origin).unwrap(),
        };
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "forged birth {field}"
        );
    }
    let mut forged = saved;
    forged["state"]["systems"]["world"]["woodland_births"]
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
fn later_same_tick_soil_cuts_do_not_invalidate_a_successful_birth() {
    let (registries, mut state, first) = generated_population();
    apply_clock_advance(&mut state, first.at);
    apply_natural_woodland_population_cycle(&registries, &mut state, first.at);
    assert_eq!(state.world().birth_at(first.identity()), Some(&first));
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    // Both root floors can be excavated on subsequent control steps at
    // this slow tick. The already settled birth must remain historical fact.
    for root in [first.parent_root, first.origin] {
        let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
        let revision = state.world().revision();
        state.world_state_mut().apply_timed_excavated_cell_mass(
            revision,
            revision + 1,
            floor,
            BLOCK_STATE_SOIL,
            full,
            Mass::from_milligrams(1),
            first.at,
        );
    }
    assert_eq!(
        state
            .world()
            .tree_at(first.origin)
            .unwrap()
            .wood_at(first.at),
        RECRUIT_WOOD
    );
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn successive_generations_at_one_site_keep_independent_biomass_and_history() {
    let (registries, mut state, first) = generated_population();
    apply_clock_advance(&mut state, first.at);
    apply_natural_woodland_population_cycle(&registries, &mut state, first.at);
    let root = first.origin;
    let approach = adjacent_approach(&registries, &state, root).unwrap();
    crate::logistics::relocate_player_for_test(&mut state, approach);
    let before = calculate_matter_accounting(&state).unwrap().total();
    let felled = super::super::felling::validate_fell_tree(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(felled.wood(), RECRUIT_WOOD);
    assert!(state.world().tree_at(root).is_none());
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
    assert!(
        !physical_birth_site(&registries, &state, root, &BTreeSet::new()),
        "uncollected logs obstruct new roots"
    );
    // Remove real timber through the ordinary gathering owner, not by
    // deleting the old record or resetting its generation identity.
    use crate::surface::{
        player_surface_gathering_options, validate_start_player_surface_gathering_option,
    };
    crate::logistics::relocate_player_for_test(&mut state, root);
    let option = player_surface_gathering_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == felled.drop())
        .unwrap();
    validate_start_player_surface_gathering_option(&registries, &state, option, RECRUIT_WOOD)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(
        state
            .surface()
            .get(felled.drop())
            .unwrap()
            .remaining_mass()
            .is_zero()
    );
    crate::logistics::relocate_player_for_test(&mut state, approach);
    assert!(physical_birth_site(
        &registries,
        &state,
        root,
        &BTreeSet::new()
    ));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    let (mut regenerated, second) = (2..=64)
        .find_map(|year| {
            let at = SimulationTick::new(year * RECRUITMENT_TICKS);
            let mut branch = state.clone();
            apply_clock_advance(&mut branch, at);
            apply_natural_woodland_population_cycle(&registries, &mut branch, at);
            let birth = *branch.world().birth_at(TreeIdentity::new(root, at))?;
            Some((branch, birth))
        })
        .expect("vacated root must be eligible again on a later annual front");
    assert_ne!(first.identity(), second.identity());
    assert_eq!(regenerated.world().birth_at(first.identity()), Some(&first));
    assert_eq!(
        regenerated.world().birth_at(second.identity()),
        Some(&second)
    );
    let new_tree = *regenerated.world().tree_at(root).unwrap();
    assert_eq!(new_tree.identity(), second.identity());
    assert_eq!(new_tree.wood_at(second.at), RECRUIT_WOOD);
    assert_eq!(new_tree.mineral_uptake(), Mass::ZERO);
    assert_eq!(new_tree.last_water_at(), SimulationTick::ZERO);
    assert_eq!(
        calculate_matter_accounting(&regenerated).unwrap().total(),
        before
    );
    assert_eq!(regenerated, restored(&registries, &regenerated));

    // The same physical root can be felled again without colliding with
    // the first generation's permanent felling record.
    let felled_second = super::super::felling::validate_fell_tree(&registries, &regenerated, root)
        .unwrap()
        .commit(&mut regenerated)
        .unwrap();
    assert_eq!(felled_second.wood(), RECRUIT_WOOD);
    let identities = regenerated
        .world()
        .felled_trees()
        .filter(|record| record.root() == root)
        .map(|record| record.identity())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        identities,
        BTreeSet::from([first.identity(), second.identity()])
    );
    assert_eq!(
        calculate_matter_accounting(&regenerated).unwrap().total(),
        before
    );
    assert_eq!(regenerated, restored(&registries, &regenerated));

    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &regenerated)).unwrap();
    let mut forged = saved.clone();
    let records = forged["state"]["systems"]["world"]["felled_trees"]
        .as_array_mut()
        .unwrap();
    let record = records
        .iter_mut()
        .find(|record| {
            record["origin"] == serde_json::to_value(root).unwrap()
                && record["born"] == serde_json::json!(second.at.value())
        })
        .unwrap();
    record["born"] = serde_json::json!(first.at.value());
    // Duplicate biological identities must fail decoding or trusted load.
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .map_or(true, |save| save.into_state(&registries).is_err())
    );
}

fn adjacent_approach(
    registries: &Registries,
    state: &AppState,
    root: VoxelCoord,
) -> Option<VoxelCoord> {
    [(-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
        .find(|position| {
            state
                .world()
                .has_standing_clearance(registries.world(), *position)
        })
}

#[test]
fn dispersal_permutation_covers_every_cell_in_the_bounded_annulus() {
    for start in [0, 1, 78, DISPERSAL_CELLS - 1] {
        let offsets = (0..DISPERSAL_CELLS)
            .map(|step| dispersal_offset(start, step))
            .filter(|(dx, dz)| within_dispersal(dx.unsigned_abs(), dz.unsigned_abs()))
            .collect::<BTreeSet<_>>();
        assert_eq!(offsets.len(), 240);
        assert!(offsets.contains(&(5, 2)));
        assert!(offsets.contains(&(-7, 3)));
        assert!(!offsets.contains(&(3, 3)));
        assert!(!offsets.contains(&(9, 0)));
    }
}
