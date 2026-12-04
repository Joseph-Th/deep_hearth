//! A player may stand on bare rock or a trunk, but rooted trees require soil.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::world::{BlockStateId, ChunkCoord, WorldGenerationSeed, validate_generate_chunk};

#[test]
fn transplant_destination_rejects_clear_bare_rock_and_excavated_bedrock() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(5, 7),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let root = VoxelCoord::new(86, -8, 116);
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), root)
    );
    assert!(!destination_clear(&registries, &state, root));

    // Carve away the original soil-bearing surface on a level column:
    // a lower exposed stone floor does not acquire a fresh root bed.
    let seed = WorldGenerationSeed::new(41);
    let x = 84;
    let z = 116;
    let floor_y = crate::world::generation::terrain_height(seed, x, z);
    let top = VoxelCoord::new(x, floor_y, z);
    let depth = state.world().rooting_soil_at(top).unwrap().depth();
    for dy in 0..depth {
        let soil = VoxelCoord::new(x, floor_y - dy, z);
        assert_eq!(
            state.world().block_at(soil),
            Some(crate::content::BLOCK_STATE_SOIL)
        );
        crate::world::set_generated_block_for_test(
            registries.world(),
            &mut state,
            soil,
            BlockStateId::AIR,
        );
    }
    let floor = VoxelCoord::new(x, floor_y - depth + 1, z);
    assert_eq!(
        state.world().block_at(VoxelCoord::new(x, floor.y() - 1, z)),
        Some(BLOCK_STATE_STONE)
    );
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), floor)
    );
    assert!(!destination_clear(&registries, &state, floor));
}

#[test]
fn transplant_destination_cannot_root_on_another_living_tree() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(48_219),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let lower_tree = state
        .world()
        .trees()
        .next()
        .copied()
        .expect("seeded stone chunk contains a standing tree");
    let trunk_head = VoxelCoord::new(
        lower_tree.root().x(),
        lower_tree.root().y() + 1,
        lower_tree.root().z(),
    );
    let upper_root = VoxelCoord::new(
        lower_tree.root().x(),
        lower_tree.root().y() + 2,
        lower_tree.root().z(),
    );
    assert_eq!(state.world().block_at(trunk_head), Some(BlockStateId::AIR));
    assert!(state.world().tree_trunk_at(trunk_head).is_some());
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), upper_root),
        "the existing lower trunk can physically support a player's feet"
    );
    assert!(
        !destination_clear(&registries, &state, upper_root),
        "a transplant cannot root in air above a tree that can later be felled"
    );
}
