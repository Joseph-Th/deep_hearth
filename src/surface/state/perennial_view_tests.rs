//! The contiguous rooted view must equal the authoritative rooted records.

use crate::build_registries;
use crate::content::BLOCK_STATE_STONE;
use crate::core::state::AppState;
use crate::world::{ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x5350_5249_4E47_5300);

/// `perennial_resources` walks a derived contiguous view instead of resolving one
/// map lookup per id. Every mutator that can change a rooted record must keep that
/// view identical to the authoritative `resources` entries, including depletion,
/// senescence, and a trusted save/load rebuild.
#[test]
fn perennial_view_tracks_authoritative_records_through_mutation_and_load() {
    let registries = build_registries();
    let mut state = AppState::new();
    for x in 0..4 {
        for z in 0..4 {
            validate_generate_natural_chunk(
                &registries,
                &state,
                SEED,
                ChunkCoord::new(x, z),
                BLOCK_STATE_STONE,
            )
            .unwrap()
            .commit(&mut state)
            .unwrap();
        }
    }

    let assert_matches = |state: &AppState| {
        let authoritative = state
            .surface()
            .resources()
            .filter(|record| record.perennial.is_some())
            .cloned()
            .collect::<Vec<_>>();
        assert!(
            !authoritative.is_empty(),
            "fixture must produce rooted patches"
        );
        assert_eq!(
            state
                .surface()
                .perennial_resources()
                .cloned()
                .collect::<Vec<_>>(),
            authoritative,
            "contiguous rooted view must equal the authoritative rooted records in id order"
        );
        assert!(
            state.surface().has_valid_derived_indexes(),
            "derived indexes must stay consistent with authoritative records"
        );
    };

    assert_matches(&state);

    // Depleting one rooted patch mutates a record in place; the view must follow.
    let rooted = state
        .surface()
        .perennial_resources()
        .next()
        .expect("fixture has a rooted patch")
        .clone();
    let remaining = rooted.remaining_mass();
    assert!(!remaining.is_zero());
    let revision = state.surface().revision();
    let tick = state.tick();
    state
        .surface_state_mut()
        .apply_gathering(rooted.id(), remaining, tick, revision + 1);
    assert_eq!(
        state.surface().get(rooted.id()).unwrap().lifecycle(),
        crate::surface::SurfaceResourceLifecycle::Depleted
    );
    assert_matches(&state);

    // Trusted round-trip rebuilds the view from persisted records.
    let bytes =
        serde_json::to_vec(&crate::persistence::SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<crate::persistence::LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state, "save/load must rebuild the view identically");
    assert_matches(&loaded);
}
