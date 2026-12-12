//! Real seeded deadwood and fungal nutrient cycling through the slow simulation.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::{apply_clock_advance, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::surface::{
    SurfaceResourceLifecycle, player_surface_gathering_options,
    validate_start_player_surface_gathering_option,
};
use crate::world::{
    ChunkCoord, WorldGenerationSeed, validate_generate_chunk, validate_generate_player_neighborhood,
};

fn seeded_colony() -> (Registries, AppState, SurfaceResourceId, SurfaceResourceId) {
    seeded_colony_at(SimulationTick::new(DECOMPOSITION_TICKS), |_, _| true)
}

fn seeded_colony_at(
    at: SimulationTick,
    suitable: impl Fn(&AppState, &SurfaceResourceRecord) -> bool,
) -> (Registries, AppState, SurfaceResourceId, SurfaceResourceId) {
    let registries = build_registries();
    for value in 0..512 {
        let seed = WorldGenerationSeed::new(value);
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
        let y = super::super::generation::terrain_height(seed, 0, 0) + 1;
        let Ok(admit) = validate_admit_player(&registries, &state, VoxelCoord::new(0, y, 0)) else {
            continue;
        };
        admit.commit(&mut state).unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let found = plan_decomposition(&registries, &state, at)
            .into_iter()
            .find_map(|plan| {
                let fungus = state.surface().get(plan.fungus)?;
                let wood = state.surface().get(plan.wood)?;
                (fungus.position() != wood.position()
                    && fungus.remaining_mass().milligrams() >= 25_000
                    && suitable(&state, fungus))
                .then_some((plan.fungus, plan.wood))
            });
        if let Some((fungus, wood)) = found {
            return (registries, state, fungus, wood);
        }
    }
    panic!("a generated fungal colony must have access to real deadwood");
}

fn restored(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

fn harvest(registries: &Registries, state: &mut AppState, id: SurfaceResourceId, amount: Mass) {
    let position = state.surface().get(id).unwrap().position();
    crate::logistics::relocate_player_for_test(state, position);
    let option = player_surface_gathering_options(registries, state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == id)
        .expect("local physical resource must be gatherable");
    let _ = validate_start_player_surface_gathering_option(registries, state, option, amount)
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
}

#[test]
fn transplanted_fungal_colony_retains_decay_history_and_recovers_at_new_site() {
    use crate::surface::{player_shrub_options, validate_transplant_shrub};
    let reg = build_registries();
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
    let neighbors = |root: VoxelCoord| {
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .flat_map(move |(dx, dz)| {
                [0, -1, 1]
                    .into_iter()
                    .map(move |dy| VoxelCoord::new(root.x() + dx, root.y() + dy, root.z() + dz))
            })
    };
    let (registries, mut state, fungus, _) = seeded_colony_at(at, |state, colony| {
        neighbors(colony.position())
            .any(|to| super::super::rooted_transplant_destination_clear(&reg, state, to))
    });
    let origin = state.surface().get(fungus).unwrap().position();
    crate::logistics::relocate_player_for_test(&mut state, origin);
    let to = neighbors(origin)
        .find(|to| super::super::rooted_transplant_destination_clear(&registries, &state, *to))
        .unwrap();
    assert!(validate_transplant_shrub(&registries, &state, origin, to).is_err());
    let total = calculate_matter_accounting(&state).unwrap().total();
    while state.surface().get(fungus).unwrap().remaining_mass() > Mass::ZERO {
        let amount = state
            .surface()
            .get(fungus)
            .unwrap()
            .remaining_mass()
            .min(Mass::from_milligrams(500_000));
        harvest(&registries, &mut state, fungus, amount);
    }
    apply_clock_advance(&mut state, at);
    apply_natural_decomposition_cycle(&registries, &mut state, at);
    let receipt = *state
        .surface()
        .decomposition_receipts()
        .iter()
        .find(|r| r.fungus == fungus)
        .unwrap();
    let colony = state.surface().get(fungus).unwrap().clone();
    assert!(receipt.assimilated() > Mass::ZERO);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    let ready = player_shrub_options(&registries, &state)
        .into_iter()
        .any(|option| option.from == origin && option.to == to && option.blocker.is_none());
    assert!(ready);
    let mut replay = restored(&registries, &state);
    for branch in [&mut state, &mut replay] {
        validate_transplant_shrub(&registries, branch, origin, to)
            .unwrap()
            .commit(&registries, branch)
            .unwrap();
        let moved = branch.surface().get(fungus).unwrap();
        assert_eq!(moved.position(), to);
        assert_eq!(moved.perennial_origin(), origin);
        assert_eq!(moved.perennial, colony.perennial);
        assert_eq!(
            moved.shrub_position_at_revision(receipt.observed_revision),
            origin
        );
        assert_eq!(moved.last_shrub_transplant_at(), Some(at));
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
    assert_eq!(restored(&registries, &state), state);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    let moved = state.surface().get(fungus).unwrap();
    assert!(matches!(
        super::super::assess_forage_growth(&registries, &state, moved),
        Err(super::super::ForageGrowthBlocker::Recovery { .. })
            | Err(super::super::ForageGrowthBlocker::Season)
    ));
}

#[test]
fn natural_deadwood_replenishes_harvested_mycelium_and_creates_collectable_humus() {
    let (registries, mut state, fungus, wood) = seeded_colony();
    let initial = state.surface().get(fungus).unwrap().initial_mass();
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
    let before = calculate_matter_accounting(&state).unwrap().total();
    let mut untouched = state.clone();
    apply_clock_advance(&mut untouched, at);
    apply_natural_decomposition_cycle(&registries, &mut untouched, at);
    let natural = *untouched
        .surface()
        .decomposition_receipts()
        .iter()
        .find(|receipt| receipt.fungus == fungus)
        .expect("healthy colony naturally decomposes wood without player harvesting");
    assert_eq!(natural.assimilated(), Mass::ZERO);
    assert_eq!(natural.residue(), natural.decomposed);
    assert_eq!(
        untouched
            .surface()
            .get(fungus)
            .unwrap()
            .perennial
            .unwrap()
            .assimilated,
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&untouched).unwrap().total(),
        before
    );
    assert_eq!(untouched, restored(&registries, &untouched));

    let taken = Mass::from_milligrams(25_000);
    harvest(&registries, &mut state, fungus, taken);
    assert_eq!(
        state
            .surface()
            .get(fungus)
            .unwrap()
            .perennial
            .unwrap()
            .harvested,
        taken
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let wood_before = state.surface().get(wood).unwrap().remaining_mass();
    let mut replay = restored(&registries, &state);
    let _ = advance_tick(&registries, &mut state).unwrap();
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    let receipt = *state
        .surface()
        .decomposition_receipts()
        .iter()
        .find(|receipt| receipt.fungus == fungus)
        .expect("monthly cycle must replenish from actual substrate");
    assert_eq!(receipt.wood, wood);
    assert_eq!(receipt.at, at);
    assert!(receipt.assimilated() > Mass::ZERO);
    assert_eq!(
        receipt.assimilated().checked_add(receipt.residue()),
        Some(receipt.decomposed)
    );
    assert_eq!(
        state.surface().get(wood).unwrap().remaining_mass(),
        wood_before.checked_sub(receipt.decomposed).unwrap()
    );
    let colony = state.surface().get(fungus).unwrap();
    let live = colony
        .perennial_root_mass()
        .checked_add(colony.remaining_mass())
        .unwrap();
    assert_eq!(
        live,
        initial
            .checked_sub(taken)
            .unwrap()
            .checked_add(receipt.assimilated())
            .unwrap()
    );
    assert!(live <= initial);
    let residue = state.surface().get(receipt.humus).unwrap();
    assert_eq!(
        residue.commodity(),
        CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP)
    );
    assert_eq!(residue.remaining_mass(), receipt.residue());
    assert_eq!(
        residue.position(),
        state.surface().get(wood).unwrap().position()
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(state, restored(&registries, &state));
    let once = state.clone();
    apply_natural_decomposition_cycle(&registries, &mut state, at);
    assert_eq!(
        state, once,
        "the same monthly settlement cannot be repeated"
    );

    let gather = Mass::from_milligrams(1_000).min(receipt.residue());
    harvest(&registries, &mut state, receipt.humus, gather);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP)),
        gather
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn exhausted_or_disconnected_substrate_cannot_replenish_and_history_survives_later_soil_cuts() {
    let (registries, mut state, fungus, wood) = seeded_colony();
    harvest(
        &registries,
        &mut state,
        fungus,
        Mass::from_milligrams(25_000),
    );
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
    let mut depleted = state.clone();
    // Fixture establishes earlier gathering of every reachable natural log.
    // The production gathering owner is exercised by the other test.
    let logs = depleted
        .surface()
        .resources()
        .filter(|source| {
            is_decay_substrate(source) && source.lifecycle() == SurfaceResourceLifecycle::Available
        })
        .map(|source| (source.id(), source.remaining_mass()))
        .collect::<Vec<_>>();
    for (id, mass) in logs {
        let revision = depleted.surface().revision() + 1;
        let now = depleted.tick();
        depleted
            .surface_state_mut()
            .apply_gathering(id, mass, now, revision);
    }
    apply_clock_advance(&mut depleted, at);
    apply_natural_decomposition_cycle(&registries, &mut depleted, at);
    assert!(depleted.surface().decomposition_receipts().is_empty());

    // The fungus still has intact topsoil but its neighbors become too thin
    // to conduct. Keep the same legitimate seed-derived organism and log.
    let root = state.surface().get(fungus).unwrap().position();
    let floor = floor(root).unwrap();
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    let thin_neighbors = |branch: &mut AppState, cut_at: SimulationTick| {
        for (dx, dy, dz) in [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0)] {
            let cell = VoxelCoord::new(floor.x() + dx, floor.y() + dy, floor.z() + dz);
            if branch.world().block_at(cell) == Some(BLOCK_STATE_SOIL) {
                let revision = branch.world().revision();
                branch.world_state_mut().apply_timed_excavated_cell_mass(
                    revision,
                    revision + 1,
                    cell,
                    BLOCK_STATE_SOIL,
                    full,
                    Mass::from_milligrams(1),
                    cut_at,
                );
            }
        }
    };
    let mut disconnected = state.clone();
    let cut_at = disconnected.tick();
    thin_neighbors(&mut disconnected, cut_at);
    apply_clock_advance(&mut disconnected, at);
    assert!(local_substrate(&registries, &disconnected, root, at, &BTreeSet::new()).is_none());
    apply_natural_decomposition_cycle(&registries, &mut disconnected, at);
    assert!(
        disconnected
            .surface()
            .decomposition_receipts()
            .iter()
            .all(|receipt| receipt.fungus != fungus)
    );
    assert_eq!(disconnected, restored(&registries, &disconnected));

    apply_clock_advance(&mut state, at);
    apply_natural_decomposition_cycle(&registries, &mut state, at);
    assert!(
        state
            .surface()
            .decomposition_receipts()
            .iter()
            .any(|r| r.wood == wood)
    );
    let next = SimulationTick::new(at.value() + 1);
    apply_clock_advance(&mut state, next);
    thin_neighbors(&mut state, next);
    assert!(
        local_substrate(
            &registries,
            &state,
            root,
            SimulationTick::new(at.value() * 2),
            &BTreeSet::new()
        )
        .is_none()
    );
    assert_eq!(
        state,
        restored(&registries, &state),
        "later severed soil cannot invalidate a real previous decomposition"
    );
}

#[test]
fn dropped_boards_decay_and_moving_the_remaining_wood_preserves_the_historical_site() {
    use crate::core::quantity::Temperature;
    use crate::inventory::deposit_lot_for_test;
    use crate::surface::{relocate_scavenged_drop_step, validate_drop_player_material};
    let (registries, mut state, fungus, _) = seeded_colony();
    let root = state.surface().get(fungus).unwrap().position();
    crate::logistics::relocate_player_for_test(&mut state, root);
    let commodity = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let mass = Mass::from_milligrams(2_000_000);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        commodity,
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let before = calculate_matter_accounting(&state).unwrap().total();
    let drop = validate_drop_player_material(&registries, &state, commodity)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .resources()[0];
    assert_eq!(state.surface().get(drop).unwrap().position(), root);
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
    let source = state.surface().get(drop).unwrap();
    assert_eq!(substrate_rate(source), 150);
    assert_eq!(
        path_limit(100_000, 1, source),
        Mass::from_milligrams(150_000)
    );
    // A new exposure is not digested on an arbitrary nonmonthly tick.
    let early = SimulationTick::new(at.value() - 1);
    apply_clock_advance(&mut state, early);
    let unchanged = state.clone();
    apply_natural_decomposition_cycle(&registries, &mut state, early);
    assert_eq!(state, unchanged);
    apply_clock_advance(&mut state, at);
    apply_natural_decomposition_cycle(&registries, &mut state, at);
    let receipt = *state
        .surface()
        .decomposition_receipts()
        .iter()
        .find(|r| r.wood == drop)
        .expect("real dropped board is available to mycelium");
    assert_eq!(receipt.fungus, fungus);
    assert!(receipt.decomposed > Mass::ZERO && receipt.decomposed < mass);
    assert_eq!(
        state.surface().get(drop).unwrap().remaining_mass(),
        mass.checked_sub(receipt.decomposed).unwrap()
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);

    let destination = [(-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
        .find(|to| relocate_scavenged_drop_step(&registries, &mut state, drop, root, *to))
        .expect("generated soil permits an adjacent loose relocation");
    let source = state.surface().get(drop).unwrap();
    assert_eq!(source.position(), destination);
    assert_eq!(source.organic_position_at(receipt.observed_revision), root);
    assert_eq!(state.surface().get(receipt.humus).unwrap().position(), root);
    assert_eq!(state, restored(&registries, &state));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    let mut forged = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    forged["state"]["systems"]["surface"]["resources"][drop.value().to_string()]["organic_moves"] =
        serde_json::json!([]);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
}

#[test]
fn food_preparation_residue_funds_fungal_growth_and_humus() {
    use crate::content::{
        FORM_FOOD, FORM_WINTER_PROVISIONS, PROCESS_CURE_SMALL_TUBER_PORTION,
        PROCESS_SORT_SMALL_GRAIN_PORTION, PROCESS_SORT_SMALL_LEGUME_PORTION,
        PROCESS_SORT_SMALL_NUT_PORTION,
    };
    use crate::crafting::validate_start_player_manual_craft_from_stack;
    use crate::inventory::project_material_stacks;
    use crate::surface::validate_drop_player_material;
    use std::num::NonZeroU64;

    let at = SimulationTick::new(2 * DECOMPOSITION_TICKS);
    for (material, process, waste_mg) in [
        (MATERIAL_WILD_NUTS, PROCESS_SORT_SMALL_NUT_PORTION, 10_000),
        (
            MATERIAL_WILD_TUBERS,
            PROCESS_CURE_SMALL_TUBER_PORTION,
            20_000,
        ),
        (MATERIAL_GRAIN, PROCESS_SORT_SMALL_GRAIN_PORTION, 10_000),
        (MATERIAL_LEGUMES, PROCESS_SORT_SMALL_LEGUME_PORTION, 15_000),
    ] {
        let food = CommodityKey::new(material, FORM_FOOD);
        // The original harvested nut/tuber branches use a local natural
        // source. Sparse dry staples need not coexist with a viable colony
        // in the same generated neighborhood; supply only the raw input in
        // those controlled decomposition branches. Ordinary acquisition is
        // independently exercised by natural text-play regressions.
        let dry_staple = matches!(material, MATERIAL_GRAIN | MATERIAL_LEGUMES);
        let (registries, mut state, fungus, _) = seeded_colony_at(at, |state, _| {
            dry_staple
                || state.surface().resources().any(|source| {
                    source.commodity() == food && source.remaining_mass().milligrams() >= 100_000
                })
        });
        let carried = state.logistics().player().unwrap().carried_stockpile();
        if dry_staple {
            crate::inventory::deposit_lot_for_test(
                &registries,
                &mut state,
                carried,
                food,
                Mass::from_milligrams(100_000),
                crate::core::quantity::Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
        let before = calculate_matter_accounting(&state).unwrap().total();
        if !dry_staple {
            let source = state
                .surface()
                .resources()
                .find(|source| {
                    source.commodity() == food && source.remaining_mass().milligrams() >= 100_000
                })
                .unwrap()
                .id();
            harvest(
                &registries,
                &mut state,
                source,
                Mass::from_milligrams(100_000),
            );
        }
        harvest(
            &registries,
            &mut state,
            fungus,
            Mass::from_milligrams(25_000),
        );
        let carried = state.logistics().player().unwrap().carried_stockpile();
        let stack = project_material_stacks(&registries, &state, carried)
            .unwrap()
            .into_iter()
            .find(|stack| stack.commodity() == food)
            .unwrap();
        validate_start_player_manual_craft_from_stack(
            &registries,
            &state,
            process,
            NonZeroU64::MIN,
            &stack,
            None,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        for _ in 0..400 {
            if state.player_work().active().is_none() {
                break;
            }
            let _ = advance_tick(&registries, &mut state).unwrap();
        }
        assert!(state.player_work().active().is_none());
        let residue = CommodityKey::new(material, FORM_CHIP);
        let preserved = CommodityKey::new(material, FORM_WINTER_PROVISIONS);
        let drop = validate_drop_player_material(&registries, &state, residue)
            .unwrap()
            .commit(&mut state)
            .unwrap()
            .resources()[0];
        let site = state.surface().get(fungus).unwrap().position();
        let waste = state.surface().get(drop).unwrap();
        assert_eq!(waste.position(), site);
        assert_eq!(waste.remaining_mass(), Mass::from_milligrams(waste_mg));
        assert!(is_decay_substrate(waste));
        assert_eq!(substrate_rate(waste), 300);
        assert_eq!(
            state
                .inventory()
                .get_stockpile(carried)
                .unwrap()
                .get_mass(preserved),
            Mass::from_milligrams(100_000 - waste_mg)
        );
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);

        // The first monthly front cannot use a newly exposed parcel.
        let first = SimulationTick::new(DECOMPOSITION_TICKS);
        let mut young = state.clone();
        apply_clock_advance(&mut young, first);
        apply_natural_decomposition_cycle(&registries, &mut young, first);
        assert!(
            young
                .surface()
                .decomposition_receipts()
                .iter()
                .all(|r| r.wood != drop)
        );
        apply_clock_advance(&mut state, at);
        let mut replay = restored(&registries, &state);
        apply_natural_decomposition_cycle(&registries, &mut state, at);
        apply_natural_decomposition_cycle(&registries, &mut replay, at);
        assert_eq!(state, replay);
        let receipt = *state
            .surface()
            .decomposition_receipts()
            .iter()
            .find(|receipt| receipt.wood == drop)
            .expect("ordinary food trimmings are available to the soil-connected colony");
        assert_eq!(receipt.fungus, fungus);
        assert_eq!(receipt.decomposed, Mass::from_milligrams(waste_mg));
        assert_eq!(receipt.assimilated(), Mass::from_milligrams(waste_mg / 8));
        assert_eq!(
            state.surface().get(drop).unwrap().remaining_mass(),
            Mass::ZERO
        );
        assert_eq!(
            state.surface().get(receipt.humus).unwrap().remaining_mass(),
            Mass::from_milligrams(waste_mg - waste_mg / 8)
        );
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
        assert_eq!(state, restored(&registries, &state));
    }
}

#[test]
fn naturally_felled_timber_is_a_real_decay_donor_after_surface_aging() {
    let registries = build_registries();
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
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
        let full = registries
            .world()
            .represented_mass_for_state(BLOCK_STATE_SOIL)
            .unwrap();
        let candidate = state.surface().perennial_resources().find_map(|fungus| {
            if fungus.commodity().material() != MATERIAL_EDIBLE_FUNGI {
                return None;
            }
            climate_limit(&registries, state.world(), fungus.position(), at)?;
            let footprint = rooted_soil_footprint(fungus.position(), MYCELIUM_REACH, &|cell| {
                soil_step_cost(registries.world(), state.world(), full, cell)
            });
            let natural =
                local_substrate(&registries, &state, fungus.position(), at, &BTreeSet::new())
                    .map(|(_, cost)| cost);
            state.world().trees().find_map(|tree| {
                let root = tree.root();
                let cost = *footprint.get(&floor(root)?)?;
                if natural.is_some_and(|other| other <= cost) {
                    return None;
                }
                let approach = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                    .into_iter()
                    .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
                    .find(|position| {
                        state
                            .world()
                            .has_standing_clearance(registries.world(), *position)
                    })?;
                Some((root, approach))
            })
        });
        let Some((root, approach)) = candidate else {
            continue;
        };
        crate::logistics::relocate_player_for_test(&mut state, approach);
        let Ok(plan) = super::super::felling::validate_fell_tree(&registries, &state, root) else {
            continue;
        };
        let before = calculate_matter_accounting(&state).unwrap().total();
        let felled = plan.commit(&mut state).unwrap();
        let drop = felled.drop();
        apply_clock_advance(&mut state, at);
        apply_natural_decomposition_cycle(&registries, &mut state, at);
        let receipt = *state
            .surface()
            .decomposition_receipts()
            .iter()
            .find(|r| r.wood == drop)
            .expect("actual fallen tree must be eligible");
        assert_eq!(
            state.surface().get(drop).unwrap().remaining_mass(),
            felled.wood().checked_sub(receipt.decomposed).unwrap()
        );
        assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
        assert_eq!(state, restored(&registries, &state));
        return;
    }
    panic!("real seeded trees and fungal roots should share a conductive soil path");
}

#[test]
fn decoded_substrate_receipts_and_perennial_ledgers_are_strictly_validated() {
    let (registries, mut state, fungus, _) = seeded_colony();
    harvest(
        &registries,
        &mut state,
        fungus,
        Mass::from_milligrams(25_000),
    );
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
    apply_clock_advance(&mut state, at);
    apply_natural_decomposition_cycle(&registries, &mut state, at);
    let receipt = state.surface().decomposition_receipts()[0];
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    for field in [
        "wood",
        "fungus",
        "humus",
        "at",
        "decomposed",
        "wood_before",
        "root_before",
        "fruit_before",
        "free_capacity",
    ] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["surface"]["decomposition"][0][field] = serde_json::json!(1);
        if forged == saved {
            continue;
        }
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "forged {field}"
        );
    }
    let mut forged = saved.clone();
    forged["state"]["systems"]["surface"]["decomposition"] = serde_json::json!([]);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    for field in ["assimilated", "harvested"] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["surface"]["resources"][receipt.fungus.value().to_string()]["perennial"]
            [field] = serde_json::json!(u64::MAX);
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err()
        );
    }
    let mut exhausted = saved.clone();
    exhausted["state"]["systems"]["surface"]["revision"] = serde_json::json!(u64::MAX);
    let mut exhausted = serde_json::from_value::<LoadedSaveEnvelope>(exhausted)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let next = SimulationTick::new(at.value() * 2);
    apply_clock_advance(&mut exhausted, next);
    let before = exhausted.clone();
    apply_natural_decomposition_cycle(&registries, &mut exhausted, next);
    assert_eq!(exhausted, before);
}
