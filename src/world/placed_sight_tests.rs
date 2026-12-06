//! Placed asset discovery cannot grant remote custody or reveal hidden inventory.

use super::*;
use crate::content::{
    BLOCK_STATE_STONE, EQUIPMENT_STONE_PICK, FORM_HANDLE, FORM_ROUGH_BOX_BODY, FORM_TOOL,
    MATERIAL_STONE, MATERIAL_WOOD, STORAGE_ROUGH_TIMBER_FIELD_BOX, build_registries,
};
use crate::core::quantity::{Mass, Temperature};
use crate::equipment::validate_assemble_equipment;
use crate::inventory::{deposit_lot_for_test, validate_place_player_storage};
use crate::logistics::{
    PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, relocate_player_for_test,
    validate_allocate_player_ground_stockpile, validate_pickup_equipment,
};
use crate::material::CommodityKey;
use crate::player::validate_admit_player;
use crate::world::{
    BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk,
};

#[test]
fn placed_assets_respect_occlusion_range_and_custody() {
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
    let site = VoxelCoord::new(21, y, 2);
    let bare = VoxelCoord::new(5, y, 2);
    let remote = VoxelCoord::new(30, y, 2);
    for position in [observer, site, bare, remote] {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(position.x(), y - 1, position.z()),
            BLOCK_STATE_STONE,
        );
        set_generated_block_for_test(registries.world(), &mut state, position, BlockStateId::AIR);
    }
    assert!(available_placed_assets(&registries, &state).is_empty());
    let carried = validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(800_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
            Mass::from_milligrams(3_200_000),
        ),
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
    relocate_player_for_test(&mut state, remote);
    validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, bare);
    validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert!(
        available_placed_assets(&registries, &state)
            .iter()
            .any(|asset| { asset.position == bare && asset.kind == PlacedAssetKind::OpenGround })
    );
    relocate_player_for_test(&mut state, site);
    let pick = validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_PICK, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_place_player_storage(&registries, &state, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let expected = [
        PlacedAsset {
            position: site,
            kind: PlacedAssetKind::Equipment(EQUIPMENT_STONE_PICK),
        },
        PlacedAsset {
            position: site,
            kind: PlacedAssetKind::Storage(STORAGE_ROUGH_TIMBER_FIELD_BOX),
        },
    ];
    relocate_player_for_test(&mut state, observer);
    assert_eq!(available_placed_assets(&registries, &state), expected);
    assert!(validate_pickup_equipment(&registries, &state, pick).is_err());
    assert!(
        crate::logistics::project_player_inventory(&registries, &state)
            .unwrap()
            .local_containers()
            .is_empty()
    );
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(10, y + 1, 2),
        BLOCK_STATE_STONE,
    );
    assert!(available_placed_assets(&registries, &state).is_empty());
    relocate_player_for_test(&mut state, site);
    let newly_visible = PlacedAsset {
        position: remote,
        kind: PlacedAssetKind::Storage(STORAGE_ROUGH_TIMBER_FIELD_BOX),
    };
    assert_eq!(
        available_placed_assets(&registries, &state),
        [expected[0], expected[1], newly_visible]
    );
    validate_pickup_equipment(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        available_placed_assets(&registries, &state),
        [expected[1], newly_visible]
    );
}
