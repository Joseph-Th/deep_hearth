//! Incremental landscape observations must retain the full-observation contract.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::quantity::Volume;
use crate::fluid::add_fluid_store;
use crate::world::{
    WorldGenerationSeed, apply_natural_forage_cycle, validate_generate_natural_chunk,
};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x4D45_5348_4552);

fn fixture() -> (Registries, AppState, Vec<ChunkCoord>) {
    let registries = build_registries();
    let mut state = AppState::new();
    let chunks: Vec<_> = (-1..=1)
        .flat_map(|x| (-1..=1).map(move |z| ChunkCoord::new(x, z)))
        .collect();
    for &chunk in &chunks {
        validate_generate_natural_chunk(&registries, &state, SEED, chunk, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    (registries, state, chunks)
}

/// The previous all-input refresh, using the same production observation.
fn full_refresh(
    visual: &mut LandscapeVisualState,
    registries: &Registries,
    state: &AppState,
    chunks: &[ChunkCoord],
    at: SimulationTick,
) -> bool {
    let next = LandscapeVisualState::new(registries, state, chunks, at);
    let changed = next.stamp.world != visual.stamp.world
        || next.chunks != visual.chunks
        || next.season != visual.season
        || next.appearance != visual.appearance;
    *visual = next;
    changed
}

#[test]
fn selective_refresh_matches_full_observation_across_owner_and_time_changes() {
    let (registries, mut state, mut chunks) = fixture();
    let mut visual = LandscapeVisualState::new(&registries, &state, &chunks, SimulationTick::ZERO);
    let mut reference =
        LandscapeVisualState::new(&registries, &state, &chunks, SimulationTick::ZERO);
    let mut compare = |state: &AppState, chunks: &[ChunkCoord], at: SimulationTick| {
        assert_eq!(
            visual.refresh(&registries, state, chunks, at),
            full_refresh(&mut reference, &registries, state, chunks, at),
            "invalidation mismatch at {at:?}"
        );
        assert!(visual.stamp == reference.stamp);
        assert!(visual.chunks == reference.chunks);
        assert!(visual.season == reference.season);
        assert!(
            visual.appearance == reference.appearance,
            "stale appearance at {at:?}"
        );
    };
    for at in [
        0,
        1,
        WEATHER_FRONT_TICKS - 1,
        WEATHER_FRONT_TICKS,
        WEATHER_FRONT_TICKS + 1,
        48_000,
        crate::world::BIOLOGICAL_YEAR_TICKS,
        0,
    ] {
        compare(&state, &chunks, SimulationTick::new(at));
    }
    add_fluid_store(&mut state, Volume::from_microliters(1000)).unwrap();
    compare(&state, &chunks, SimulationTick::ZERO);
    apply_natural_forage_cycle(&registries, &mut state, SimulationTick::new(48_000)).unwrap();
    compare(&state, &chunks, SimulationTick::ZERO);
    let neighbor = ChunkCoord::new(2, 0);
    validate_generate_natural_chunk(&registries, &state, SEED, neighbor, BLOCK_STATE_STONE)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    compare(&state, &chunks, SimulationTick::ZERO);
    chunks.push(neighbor);
    compare(&state, &chunks, SimulationTick::ZERO);
    chunks.reverse();
    compare(&state, &chunks, SimulationTick::ZERO);
    compare(&state, &[], SimulationTick::ZERO);
    compare(&state, &chunks, SimulationTick::new(1));
}

fn refresh_workload(incremental: bool) {
    let (registries, state, chunks) = fixture();
    let mut visual = LandscapeVisualState::new(&registries, &state, &chunks, SimulationTick::ZERO);
    for tick in 1..=2048 {
        let at = SimulationTick::new(tick);
        let changed = if incremental {
            visual.refresh(&registries, &state, &chunks, at)
        } else {
            full_refresh(&mut visual, &registries, &state, &chunks, at)
        };
        std::hint::black_box(changed);
    }
    let fresh = LandscapeVisualState::new(&registries, &state, &chunks, SimulationTick::new(2048));
    assert!(visual.appearance == fresh.appearance);
    assert!(visual.season == fresh.season);
}

#[test]
#[ignore = "external landscape full-refresh workload comparison"]
fn landscape_full_refresh_workload() {
    refresh_workload(false);
}

#[test]
#[ignore = "external landscape selective-refresh workload comparison"]
fn landscape_selective_refresh_workload() {
    refresh_workload(true);
}
