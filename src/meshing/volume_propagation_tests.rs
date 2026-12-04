//! Sky propagation must depend only on the gathered volume, not on how its
//! initial full-sky front happens to be discovered.

use crate::content::BLOCK_STATE_STONE;
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::{ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk};

use super::StateLooks;
use super::volume::{PaddedVolume, SIDE, SKY_LEVEL_MAX};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x4D45_5348_4552);

/// `propagate_sky` seeds its queue from the cells recorded as full-sky during the
/// gather instead of rescanning every padded cell for level `SKY_LEVEL_MAX`.
/// Both seeding strategies must produce bit-identical skylight.
#[test]
fn recorded_sky_front_matches_a_full_cell_rescan() {
    let registries = crate::build_registries();
    let mut state = AppState::new();
    for x in -1..=1 {
        for z in -1..=1 {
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
    // Force mixed sky paths: a stone roof with open sides and an excavated shaft.
    let surface = (crate::world::WORLD_MIN_Y..crate::world::WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(1, y, 1))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    for x in 4..=12 {
        for z in 4..=12 {
            crate::world::set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, surface + 3, z),
                BLOCK_STATE_STONE,
            );
        }
    }
    for y in surface - 3..=surface {
        crate::world::set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(0, y, 0),
            crate::world::BlockStateId::AIR,
        );
    }

    let textures = registries.textures().bake_texture_array();
    let looks = StateLooks::new(registries.world(), &textures);

    let mut compared = 0_usize;
    let mut open_sky_sections = 0_usize;
    for chunk in state.world().chunks() {
        let coord = chunk.coord();
        for section in chunk.sections() {
            let y = section.y();
            let volume = PaddedVolume::gather(
                state.world(),
                &looks,
                [
                    coord.x() * SIDE as i64,
                    y * SIDE as i64,
                    coord.z() * SIDE as i64,
                ],
            );
            let recorded = volume.sky_snapshot();
            let rescanned = volume.rescan_and_propagate();
            assert_eq!(
                recorded, rescanned,
                "chunk {coord:?} section {y}: recorded front diverged from a full rescan"
            );
            if recorded.contains(&SKY_LEVEL_MAX) {
                open_sky_sections += 1;
            }
            compared += 1;
        }
    }
    assert!(compared > 0);
    assert!(
        open_sky_sections > 0,
        "fixture must contain real open-sky cells to exercise both seed paths"
    );
}
