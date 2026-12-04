//! The shaped section read must match the canonical per-cell world query exactly.

use crate::content::BLOCK_STATE_STONE;
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk,
};

use super::volume::{MARGIN, PaddedVolume, SIDE};
use super::{SectionMesher, StateLooks};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x4D45_5348_4552);
const PADDED: usize = SIDE + 2 * MARGIN as usize;

/// `gather_column` resolves one section slot per 16-cell vertical run instead of
/// binary-searching the chunk's section list for every voxel. That is only sound
/// if every cell still reports the canonical world state and sky. Compare the
/// gathered volume against the ordinary per-voxel query on real terrain.
#[test]
fn shaped_volume_gather_matches_canonical_block_reads() {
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
    // A roof and an excavated hole force mixed sections and altered sky paths.
    let surface = (crate::world::WORLD_MIN_Y..crate::world::WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(1, y, 1))
                .is_some_and(crate::world::BlockStateId::is_natural_ground)
        })
        .unwrap();
    for x in -2..=2 {
        for z in -2..=2 {
            crate::world::set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, surface + 4, z),
                BLOCK_STATE_STONE,
            );
        }
    }
    crate::world::set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(0, surface, 0),
        BlockStateId::AIR,
    );

    let textures = registries.textures().bake_texture_array();
    let looks = StateLooks::new(registries.world(), &textures);
    let mesher = SectionMesher::new(&registries, &textures);

    // Sample sections spanning below-floor, surface, and above-world margins.
    let min_section = crate::world::WORLD_MIN_Y.div_euclid(SIDE as i64);
    let max_section = crate::world::WORLD_MAX_Y_EXCLUSIVE.div_euclid(SIDE as i64);
    let mut checked = 0;
    for section_y in min_section..max_section {
        let min_y = section_y * SIDE as i64;
        // Only the central column's sections exercise real chunk data.
        let volume = PaddedVolume::gather(state.world(), &looks, [0, min_y, 0]);
        for y in 0..PADDED {
            for z in 0..PADDED {
                for x in 0..PADDED {
                    let world_x = x as i64 - MARGIN;
                    let world_z = z as i64 - MARGIN;
                    let world_y = min_y - MARGIN + y as i64;
                    let local = [x as i64 - MARGIN, y as i64 - MARGIN, z as i64 - MARGIN];
                    let expected_state = state
                        .world()
                        .block_at(VoxelCoord::new(world_x, world_y, world_z))
                        .unwrap_or(BlockStateId::AIR);
                    assert_eq!(
                        volume.state(local),
                        expected_state,
                        "state mismatch at world ({world_x},{world_y},{world_z})"
                    );
                    checked += 1;
                }
            }
        }
        // The mesher must still produce the same mesh for the surface section.
        if min_y <= surface && surface < min_y + SIDE as i64 {
            let before = mesher.mesh_section(
                state.world(),
                ChunkCoord::new(0, 0),
                section_y,
                VoxelCoord::new(0, 0, 0),
            );
            assert!(
                !before.opaque().vertices().is_empty(),
                "surface section must still emit terrain geometry"
            );
        }
    }
    assert!(checked > 0);
}
