//! Campfire landmarks are physical sightings, not remote interaction rights.

use super::*;
use crate::content::{
    BLOCK_STATE_STONE, CAMPFIRE_FUEL_MASS, ENERGY_STONE_RING_CAMPFIRE, FORM_LOG, FORM_LUMP,
    MATERIAL_STONE, MATERIAL_WOOD, build_registries,
};
use crate::core::quantity::{Mass, Temperature};
use crate::energy::{validate_assemble_energy_store, validate_combust_selected_fuel};
use crate::inventory::deposit_lot_for_test;
use crate::logistics::relocate_player_for_test;
use crate::material::CommodityKey;
use crate::player::validate_admit_player;
use crate::world::{
    BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk,
};

#[test]
fn campfire_landmarks_respect_range_occlusion_and_local_access() {
    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(0x5741_5445_5253_4947);
    for chunk in [ChunkCoord::new(0, 0), ChunkCoord::new(1, 0)] {
        validate_generate_chunk(&registries, &state, seed, chunk, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let y = WORLD_MAX_Y_EXCLUSIVE - 4;
    let observer = VoxelCoord::new(2, y, 2);
    let lit = VoxelCoord::new(21, y, 2);
    let cold = VoxelCoord::new(5, y, 2);
    let remote = VoxelCoord::new(30, y, 2);
    for position in [observer, lit, cold, remote] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(position.x(), y - 1, position.z()),
            BLOCK_STATE_STONE,
        );
        set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    }
    assert!(available_visible_campfires(&registries, &state).is_empty());
    validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    for (commodity, mass) in [
        (stone, Mass::from_milligrams(3_000_000)),
        (timber, CAMPFIRE_FUEL_MASS),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    for (position, burning) in [(lit, true), (cold, false), (remote, false)] {
        relocate_player_for_test(&mut state, position);
        let id = validate_assemble_energy_store(
            &registries,
            &state,
            ENERGY_STONE_RING_CAMPFIRE,
            carried,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        if burning {
            validate_combust_selected_fuel(&registries, &state, id, carried, timber)
                .unwrap()
                .commit(&mut state)
                .unwrap();
        }
    }
    relocate_player_for_test(&mut state, observer);
    assert_eq!(
        available_visible_campfires(&registries, &state),
        [
            VisibleCampfire {
                position: lit,
                definition: ENERGY_STONE_RING_CAMPFIRE,
                burning: true,
            },
            VisibleCampfire {
                position: cold,
                definition: ENERGY_STONE_RING_CAMPFIRE,
                burning: false,
            },
        ]
    );
    assert_eq!(state.available_local_energy_stores().count(), 0);
    assert!(crate::energy::project_player_nearby_warmth_sources(&registries, &state).is_empty());
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(10, y + 1, 2),
        BLOCK_STATE_STONE,
    );
    let remaining = available_visible_campfires(&registries, &state);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].position, cold);
}
