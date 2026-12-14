//! Ground custody and stationary occupancy share one rebuildable local index.

use super::*;
use crate::content::build_registries;
use crate::core::state::{StateValidationError, validate_loaded_state};
use crate::inventory::add_solid_stockpile_for_test;
use crate::logistics::validate_place_ground_stockpile;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::{validate_admit_player, validate_respawn_player};
use crate::survival::{Vitality, player_record};

#[test]
fn stationary_occupancy_uses_exact_positions_and_survives_reconstruction() {
    let registries = build_registries();
    let mut state = AppState::new();
    let shared = VoxelCoord::new(1, 2, 3);
    let far = VoxelCoord::new(10_000, 2, 3);
    let empty = VoxelCoord::new(2, 2, 3);
    for index in 0..128 {
        let stockpile = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
            .expect("finite test stockpile");
        let location = if index < 2 {
            shared
        } else if index % 2 == 0 {
            VoxelCoord::new(shared.x(), shared.y(), -far.x() - i64::from(index))
        } else {
            VoxelCoord::new(far.x() + i64::from(index), far.y(), far.z())
        };
        validate_place_ground_stockpile(&state, stockpile, location)
            .expect("canonical ground placement")
            .commit(&mut state)
            .expect("ground placement commit");
    }
    assert!(state.logistics().has_valid_stockpile_position_index());
    assert!(state.logistics().has_stationary_occupant_at(shared));
    assert!(
        state
            .logistics()
            .has_stationary_occupant_at(VoxelCoord::new(far.x() + 127, 2, 3))
    );
    assert!(!state.logistics().has_stationary_occupant_at(empty));
    assert!(!state.logistics().has_stationary_occupant_at(far));
    let local_ids = state.logistics().stockpiles_at(shared).collect::<Vec<_>>();
    assert_eq!(local_ids.len(), 2);
    assert!(local_ids[0] < local_ids[1]);
    assert_eq!(
        state
            .logistics()
            .stockpiles_in_chunk(crate::world::ChunkCoord::containing(shared))
            .collect::<Vec<_>>(),
        local_ids.iter().map(|id| (*id, shared)).collect::<Vec<_>>()
    );
    let last = VoxelCoord::new(i64::MAX, 2, i64::MAX);
    let edge_stockpile = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .expect("far-edge stockpile");
    validate_place_ground_stockpile(&state, edge_stockpile, last)
        .expect("far-edge ground placement")
        .commit(&mut state)
        .expect("far-edge ground commit");
    assert_eq!(
        state
            .logistics()
            .stockpiles_in_chunk(crate::world::ChunkCoord::containing(last))
            .collect::<Vec<_>>(),
        vec![(edge_stockpile, last)]
    );
    assert_eq!(state.logistics().stockpiles_at(empty).count(), 0);
    for chunk in [
        crate::world::ChunkCoord::new(i64::MAX, 0),
        crate::world::ChunkCoord::new(0, i64::MIN),
    ] {
        assert_eq!(state.logistics().stockpiles_in_chunk(chunk).count(), 0);
    }
    assert_eq!(
        state
            .logistics()
            .stockpiles_at(VoxelCoord::new(far.x() + 127, 2, 3))
            .count(),
        1
    );
    assert!(
        state.available_local_ground_stockpiles().next().is_none(),
        "unadmitted actors cannot browse globally indexed ground custody"
    );
    validate_admit_player(&registries, &state, shared)
        .expect("admit player into unenclosed ground custody")
        .commit(&mut state)
        .expect("admission commit");
    assert_eq!(
        state
            .available_local_ground_stockpiles()
            .map(|stockpile| stockpile.id())
            .collect::<Vec<_>>(),
        local_ids,
        "local ground projection must preserve ID order and exclude distant stockpiles"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let bytes =
        serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).expect("valid persistence");
    assert!(!String::from_utf8_lossy(&bytes).contains("stockpiles_by_position"));
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .expect("saved envelope")
        .into_state(&registries)
        .expect("trusted reconstruction");
    assert_eq!(state, restored);
    for branch in [&state, &restored] {
        let logistics = branch.logistics();
        let local = crate::world::ChunkCoord::containing(shared);
        let edge = crate::world::ChunkCoord::containing(last);
        let remote = crate::world::ChunkCoord::containing(VoxelCoord::new(far.x() + 127, 2, 3));
        let chunks = [edge, local, remote, local, edge];
        let expected = logistics
            .stockpile_locations()
            .filter(|(_, position)| {
                chunks.contains(&crate::world::ChunkCoord::containing(*position))
            })
            .collect::<Vec<_>>();
        assert_eq!(logistics.stockpile_locations_in_chunks(&chunks), expected);
        assert!(logistics.stockpile_locations_in_chunks(&[]).is_empty());
    }
    assert!(restored.logistics().has_stationary_occupant_at(shared));
    assert!(!restored.logistics().has_stationary_occupant_at(empty));
    assert_eq!(
        restored
            .available_local_ground_stockpiles()
            .map(|stockpile| stockpile.id())
            .collect::<Vec<_>>(),
        local_ids,
        "trusted load reconstructs exact-local stockpile lookup"
    );
}

/// Shared deterministic workload for an external, same-build CPU comparison.
/// The ordinary test verifies equality; optional repetitions isolate query work.
fn sparse_render_window_workload(repetitions: usize, indexed_query: bool) {
    use crate::world::ChunkCoord;
    use std::hint::black_box;

    let registries = build_registries();
    let mut state = AppState::new();
    for i in 0..4096_i64 {
        let pile = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100)).unwrap();
        let position = if i % 256 == 0 {
            VoxelCoord::new(i / 256, 0, 0)
        } else {
            VoxelCoord::new((i % 64) * 16, 0, 16_000 + i * 16)
        };
        validate_place_ground_stockpile(&state, pile, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let chunks = (-1..=1)
        .flat_map(|x| (-1..=1).map(move |z| ChunkCoord::new(x, z)))
        .collect::<Vec<_>>();
    let logistics = state.logistics();
    let global = || {
        logistics
            .stockpile_locations()
            .filter(|(_, at)| chunks.contains(&ChunkCoord::containing(*at)))
            .collect::<Vec<_>>()
    };
    let indexed = || logistics.stockpile_locations_in_chunks(&chunks);
    let expected = global();
    assert_eq!(expected.len(), 16);
    assert_eq!(indexed(), expected);
    for _ in 0..repetitions {
        let result = if indexed_query { indexed() } else { global() };
        assert_eq!(black_box(result), expected);
    }
}

#[test]
fn sparse_render_window_matches_global_at_scale() {
    sparse_render_window_workload(1, true);
}

#[test]
#[ignore = "external render-window performance comparison"]
fn sparse_render_window_reference_workload() {
    sparse_render_window_workload(2048, false);
}

#[test]
#[ignore = "external render-window performance comparison"]
fn sparse_render_window_indexed_workload() {
    sparse_render_window_workload(2048, true);
}

#[test]
fn inconsistent_stockpile_index_is_rejected_and_save_rebuilds_it() {
    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(-3, 5, 8);
    let stockpile = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .expect("finite ground stockpile");
    validate_place_ground_stockpile(&state, stockpile, position)
        .expect("ground placement")
        .commit(&mut state)
        .expect("ground placement commit");
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    assert!(
        state
            .logistics_state_mut()
            .stockpiles_by_position
            .get_mut(&position)
            .expect("indexed location")
            .remove(&stockpile)
    );
    assert_eq!(
        validate_loaded_state(&registries, &state),
        Err(StateValidationError::Logistics(
            crate::logistics::LogisticsValidationError::StockpilePositionIndexInconsistent,
        ))
    );
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .expect("index is derived and absent from save");
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .expect("decode saved ground stockpile")
        .into_state(&registries)
        .expect("rebuild index from authoritative locations");
    assert_eq!(validate_loaded_state(&registries, &restored), Ok(()));
    assert!(restored.logistics().has_valid_stockpile_position_index());
    assert!(restored.logistics().has_stationary_occupant_at(position));
}

#[test]
fn respawn_moves_only_the_old_carried_pack_into_stationary_index() {
    let registries = build_registries();
    let mut state = AppState::new();
    let death = VoxelCoord::new(1, 0, 0);
    validate_admit_player(&registries, &state, death)
        .expect("player admission")
        .commit(&mut state)
        .expect("player admission commit");
    let previous_pack = state
        .logistics()
        .player()
        .expect("player logistics")
        .carried_stockpile();
    assert!(!state.logistics().has_stationary_occupant_at(death));
    let player = state.survival().player().copied().expect("player survival");
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record(
            player.metabolic_energy(),
            player.hydration(),
            Vitality::ZERO,
            player.nutrition(),
            player.vitality_recovery_remainder(),
        ),
    );
    let outcome = validate_respawn_player(&registries, &state)
        .expect("valid respawn")
        .commit(&mut state)
        .expect("respawn commit");
    assert_eq!(outcome.death_cache(), previous_pack);
    assert_eq!(
        state
            .logistics()
            .stationary_stockpile_position(previous_pack),
        Some(death)
    );
    assert!(state.logistics().has_stationary_occupant_at(death));
    assert_eq!(state.logistics().stockpiles_by_position[&death].len(), 1);
    assert!(state.logistics().has_valid_stockpile_position_index());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes =
        serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).expect("persisted respawn");
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .expect("respawn decode")
        .into_state(&registries)
        .expect("respawn reconstruction");
    assert_eq!(state, restored);
}
