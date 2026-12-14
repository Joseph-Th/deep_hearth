//! Sky propagation must depend only on the gathered volume, not on how its
//! initial full-sky front happens to be discovered.

use crate::content::BLOCK_STATE_STONE;
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::{ChunkCoord, WorldGenerationSeed, validate_generate_natural_chunk};

use super::StateLooks;
use super::volume::{PaddedVolume, SIDE, SKY_LEVEL_MAX};

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x4D45_5348_4552);

fn mixed_terrain() -> (crate::registry::Registries, AppState, i64) {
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

    (registries, state, surface)
}

/// Check the exact shadow boundary against both the prior full-front kernel
/// and an independent full-cell rescan, including empty and opaque volumes.
#[test]
fn recorded_sky_front_matches_a_full_cell_rescan() {
    let (registries, state, _) = mixed_terrain();
    let textures = registries.textures().bake_texture_array();
    let looks = StateLooks::new(registries.world(), &textures);
    let mut attenuated_sections = 0;
    let mut compared = 0_usize;
    let mut open_sky_sections = 0_usize;
    for chunk in state.world().chunks() {
        let coord = chunk.coord();
        for section in chunk.sections() {
            let y = section.y();
            let min = [
                coord.x() * SIDE as i64,
                y * SIDE as i64,
                coord.z() * SIDE as i64,
            ];
            let volume = PaddedVolume::gather(state.world(), &looks, min);
            let recorded = volume.sky_snapshot();
            assert_eq!(
                recorded,
                PaddedVolume::gather_full_front(state.world(), &looks, min).sky_snapshot()
            );
            if recorded
                .iter()
                .any(|&level| level > 0 && level < SKY_LEVEL_MAX)
            {
                attenuated_sections += 1;
            }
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
        attenuated_sections > 0,
        "fixture must exercise actual light detours"
    );
    assert!(
        open_sky_sections > 0,
        "fixture must contain real open-sky cells to exercise both seed paths"
    );
    for (min, level) in [
        (
            [0, crate::world::WORLD_MAX_Y_EXCLUSIVE + 16, 0],
            SKY_LEVEL_MAX,
        ),
        ([0, crate::world::WORLD_MIN_Y - 48, 0], 0),
        (
            [
                i64::MIN,
                crate::world::WORLD_MAX_Y_EXCLUSIVE + 16,
                i64::MAX - 15,
            ],
            SKY_LEVEL_MAX,
        ),
    ] {
        let actual = PaddedVolume::gather(state.world(), &looks, min).sky_snapshot();
        assert!(actual.iter().all(|&value| value == level));
        assert_eq!(
            actual,
            PaddedVolume::gather_full_front(state.world(), &looks, min).sky_snapshot()
        );
    }
}

fn sky_workload(boundary: bool) {
    let (registries, state, surface) = mixed_terrain();
    let textures = registries.textures().bake_texture_array();
    let looks = StateLooks::new(registries.world(), &textures);
    let y = surface.div_euclid(SIDE as i64) * SIDE as i64;
    let jobs = [
        [0, y, 0],
        [0, y + SIDE as i64, 0],
        [-16, y, -16],
        [16, y, 16],
    ];
    for min in jobs {
        assert_eq!(
            PaddedVolume::gather(state.world(), &looks, min).sky_snapshot(),
            PaddedVolume::gather_full_front(state.world(), &looks, min).sky_snapshot(),
        );
    }
    for _ in 0..64 {
        for min in jobs {
            let volume = if boundary {
                PaddedVolume::gather(state.world(), &looks, min)
            } else {
                PaddedVolume::gather_full_front(state.world(), &looks, min)
            };
            std::hint::black_box(volume);
        }
    }
}

#[test]
#[ignore = "external full-front skylight workload comparison"]
fn skylight_full_front_workload() {
    sky_workload(false);
}

#[test]
#[ignore = "external boundary skylight workload comparison"]
fn skylight_boundary_workload() {
    sky_workload(true);
}
