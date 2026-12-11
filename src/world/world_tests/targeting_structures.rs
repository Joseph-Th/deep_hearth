//! Pointed interaction respects physically built structures and their exposed shapes.

use super::*;

use crate::content::{FORM_LOG, MATERIAL_WOOD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION};
use crate::core::quantity::{Area, Length};
use crate::spatial::VoxelBounds;
use crate::structural::{
    StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
    validate_activate_structural_element,
};

#[test]
fn built_uprights_occlude_only_rays_intersecting_their_physical_sections() {
    use crate::content::BasicStructuralMember;
    let bypass = ViewDirection::new(995_037, 0, 99_504).unwrap();
    for (kind, bypass_clear, close_clear) in [
        (BasicStructuralMember::Post, true, true),
        (BasicStructuralMember::StoneColumn, true, true),
        (BasicStructuralMember::WallX, true, false),
        (BasicStructuralMember::WallZ, false, true),
    ] {
        let (registries, mut state, floor_y) = generated_targeting_player_at(0, 0);
        let y = floor_y + 1;
        let barrier = VoxelCoord::new(2, y, 0);
        let beyond = VoxelCoord::new(3, y, 0);
        let terrain = VoxelCoord::new(4, y, 0);
        for x in 1..=4 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 0),
                BlockStateId::AIR,
            );
        }
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(2, y - 1, 0),
            BLOCK_STATE_STONE,
        );
        set_generated_block_for_test(registries.world(), &mut state, terrain, BLOCK_STATE_STONE);
        let (length, section) = kind.dimensions();
        let member = add_structural_element(
            &registries,
            &mut state,
            kind.profile(),
            kind.commodity().material(),
            StructuralElementGeometry::new(
                VoxelBounds::new(barrier, VoxelCoord::new(3, y + 1, 1)).unwrap(),
                length,
                section,
            )
            .unwrap(),
            true,
        )
        .unwrap();
        let select_far = |voxel, _face| (voxel == beyond).then_some(voxel);
        let terrain_hit = |state: &AppState, direction| {
            raycast_player_block(&registries, state, direction)
                .map(|target| target.map(PlayerBlockTarget::voxel))
        };
        assert_eq!(terrain_hit(&state, positive_x_view()), Ok(Some(terrain)));
        materialize_structural_element_for_test(
            &registries,
            &mut state,
            member,
            kind.commodity().form(),
        );
        let _ = validate_activate_structural_element(&registries, &state, member)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let before = state.clone();
        assert_eq!(terrain_hit(&state, positive_x_view()), Ok(None));
        assert_eq!(
            terrain_hit(&state, bypass),
            Ok(bypass_clear.then_some(terrain))
        );
        assert_eq!(
            raycast_player_air_voxel(&registries, &state, positive_x_view(), select_far),
            Ok(None)
        );
        assert_eq!(
            raycast_player_air_voxel(&registries, &state, bypass, select_far),
            Ok(bypass_clear.then_some(beyond))
        );
        for (direction, expected) in [
            (positive_x_view(), Some(member)),
            (bypass, (!bypass_clear).then_some(member)),
        ] {
            assert_eq!(
                crate::simulation::project_pointed_structural_break_target(
                    &registries,
                    &state,
                    direction
                ),
                Ok(expected)
            );
        }
        let close = |voxel, _face| (voxel == barrier).then_some(voxel);
        assert_eq!(
            raycast_player_air_voxel_with_reach(
                &registries,
                &state,
                positive_x_view(),
                3_000,
                close
            ),
            Ok(None)
        );
        assert_eq!(
            raycast_player_air_voxel_with_reach(&registries, &state, bypass, 3_000, close),
            Ok(bypass_clear.then_some(barrier))
        );
        // Only a prism spanning X reaches the coarse cell entry face.
        assert_eq!(
            raycast_player_air_voxel_with_reach(
                &registries,
                &state,
                positive_x_view(),
                1_600,
                close
            ),
            Ok(close_clear.then_some(barrier))
        );
        assert_eq!(state, before);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    }
}

#[test]
fn dead_player_cannot_raycast_world_blocks_or_contact_targets() {
    use crate::player::validate_respawn_player;
    use crate::survival::{Vitality, player_record_with_thermal_comfort};

    let (registries, mut state, _) = generated_targeting_player_at(0, 0);
    let direction = positive_x_view();
    assert!(raycast_player_block(&registries, &state, direction).is_ok());
    assert!(
        raycast_player_air_voxel(&registries, &state, direction, |voxel, _| Some(voxel),).is_ok()
    );

    let before = *state.survival().player().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            before.metabolic_energy(),
            before.hydration(),
            Vitality::ZERO,
            before.nutrition(),
            before.vitality_recovery_remainder(),
            before.thermal_comfort_ppm(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let snapshot = state.clone();
    assert_eq!(
        raycast_player_block(&registries, &state, direction),
        Err(PlayerBlockTargetError::PlayerDead),
    );
    assert_eq!(
        raycast_player_air_voxel(&registries, &state, direction, |voxel, _| Some(voxel)),
        Err(PlayerBlockTargetError::PlayerDead),
    );
    assert_eq!(
        raycast_player_air_voxel_with_reach(
            &registries,
            &state,
            direction,
            1_000,
            |voxel, _| Some(voxel)
        ),
        Err(PlayerBlockTargetError::PlayerDead),
    );
    assert_eq!(
        state, snapshot,
        "denied targeting must not mutate the world"
    );

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert_eq!(
        raycast_player_block(&registries, &restored, direction),
        Err(PlayerBlockTargetError::PlayerDead),
    );
    let _ = validate_respawn_player(&registries, &state)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(raycast_player_block(&registries, &state, direction).is_ok());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn built_panel_occludes_terrain_and_distant_structural_air_targets() {
    let (registries, mut state, floor_y) = generated_targeting_player_at(0, 0);
    let y = floor_y + 1;
    let barrier = VoxelCoord::new(2, y, 0);
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        VoxelCoord::new(2, y - 1, 0),
        BLOCK_STATE_STONE,
    );
    let beyond = VoxelCoord::new(3, y, 0);
    let terrain = VoxelCoord::new(4, y, 0);
    for x in 1..=4 {
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, y, 0),
            BlockStateId::AIR,
        );
    }
    set_generated_block_for_test(registries.world(), &mut state, terrain, BLOCK_STATE_STONE);
    let geometry = StructuralElementGeometry::new(
        VoxelBounds::new(barrier, VoxelCoord::new(3, y + 1, 1)).unwrap(),
        Length::from_micrometers(1_000_000),
        Area::from_square_millimeters(1_000_000),
    )
    .unwrap();
    let member = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry,
        true,
    )
    .unwrap();
    let select_far = |voxel, _face| (voxel == beyond).then_some(voxel);

    // Configuration without embodied matter must not block sight or interaction.
    assert_eq!(
        raycast_player_block(&registries, &state, positive_x_view())
            .map(|target| target.map(PlayerBlockTarget::voxel)),
        Ok(Some(terrain))
    );
    assert_eq!(
        raycast_player_air_voxel(&registries, &state, positive_x_view(), select_far),
        Ok(Some(beyond))
    );

    assert_eq!(
        raycast_player_air_voxel_with_reach(
            &registries,
            &state,
            positive_x_view(),
            3_000,
            |voxel, _face| (voxel == barrier).then_some(voxel),
        ),
        Ok(Some(barrier)),
        "an unbuilt plan does not obstruct close contact"
    );

    materialize_structural_element_for_test(&registries, &mut state, member, FORM_LOG);
    assert_eq!(
        raycast_player_block(&registries, &state, positive_x_view()),
        Ok(None),
        "terrain cannot be mined through a materialized full-footprint panel"
    );
    assert_eq!(
        raycast_player_air_voxel(&registries, &state, positive_x_view(), select_far),
        Ok(None),
        "another interaction cannot target air past a materialized panel"
    );
    assert_eq!(
        raycast_player_air_voxel(&registries, &state, positive_x_view(), |voxel, _face| {
            (voxel == barrier).then_some(member)
        }),
        Ok(Some(member)),
        "the panel itself remains a valid pointed structural target"
    );
    assert_eq!(
        raycast_player_air_voxel_with_reach(
            &registries,
            &state,
            positive_x_view(),
            3_000,
            |voxel, _face| (voxel == barrier).then_some(voxel),
        ),
        Ok(None),
        "melee cannot contact a resident inside a materialized full-cell panel"
    );
    let _ = validate_activate_structural_element(&registries, &state, member)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let reloaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(reloaded, state);
    assert_eq!(
        raycast_player_block(&registries, &reloaded, positive_x_view()),
        Ok(None)
    );
}
