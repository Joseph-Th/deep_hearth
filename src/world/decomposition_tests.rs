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
    let registries = build_registries();
    let at = SimulationTick::new(DECOMPOSITION_TICKS);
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
                    && fungus.remaining_mass().milligrams() >= 25_000)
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
            is_natural_wood(source) && source.lifecycle() == SurfaceResourceLifecycle::Available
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
