//! Local structural-index membership, overlap, and bounded broad-geometry coverage.

use super::*;

#[test]
fn small_overlapping_and_oversized_bounds_have_exact_local_candidates() {
    let small = VoxelBounds::new(VoxelCoord::new(-2, -1, 0), VoxelCoord::new(1, 2, 2)).unwrap();
    let overlapping = VoxelBounds::new(VoxelCoord::new(0, 0, 1), VoxelCoord::new(1, 1, 2)).unwrap();
    let broad = VoxelBounds::new(
        VoxelCoord::new(i64::MIN, 0, 1),
        VoxelCoord::new(i64::MAX, 1, 2),
    )
    .unwrap();
    let mut index = ElementSpatialIndex::new();
    let profile_a = StructuralProfileId::new(950_001);
    let profile_b = StructuralProfileId::new(950_002);
    index.insert(StructuralElementId::new(1), profile_a, small);
    index.insert(StructuralElementId::new(2), profile_a, overlapping);
    index.insert(StructuralElementId::new(3), profile_b, broad);

    assert_eq!(
        index
            .candidates(VoxelCoord::new(0, 0, 1))
            .collect::<Vec<_>>(),
        [1, 2, 3].map(StructuralElementId::new)
    );
    assert_eq!(
        index
            .candidates(VoxelCoord::new(-2, -1, 0))
            .collect::<Vec<_>>(),
        [StructuralElementId::new(1)]
    );
    assert_eq!(
        index
            .candidates(VoxelCoord::new(5, 0, 1))
            .collect::<Vec<_>>(),
        [StructuralElementId::new(3)]
    );
    assert!(index.candidates(VoxelCoord::new(5, 4, 6)).next().is_none());
    assert_eq!(
        index.column_candidates(0, 1).collect::<Vec<_>>(),
        [1, 2, 3].map(StructuralElementId::new)
    );
    assert_eq!(
        index.column_candidates(-2, 0).collect::<Vec<_>>(),
        [StructuralElementId::new(1)]
    );
    assert_eq!(
        index.column_candidates(i64::MAX - 1, 1).collect::<Vec<_>>(),
        [StructuralElementId::new(3)],
        "large prisms remain discoverable by column without expanding every voxel"
    );
    assert!(index.column_candidates(0, 5).next().is_none());
    assert_eq!(
        index.profile_candidates(profile_a).collect::<Vec<_>>(),
        [1, 2].map(StructuralElementId::new),
        "profile lookup keeps stable identity order and excludes other profiles"
    );
    assert_eq!(
        index.profile_candidates(profile_b).collect::<Vec<_>>(),
        [StructuralElementId::new(3)],
        "a broad member is still discoverable by its authored profile"
    );

    index.remove(StructuralElementId::new(1), profile_a, small);
    index.remove(StructuralElementId::new(2), profile_a, overlapping);
    index.remove(StructuralElementId::new(3), profile_b, broad);
    assert!(index.by_voxel.is_empty());
    assert!(index.by_column.is_empty());
    assert!(index.by_profile.is_empty());
    assert!(index.broad_elements.is_empty());
}

#[test]
fn horizontal_projection_seeks_both_axes_and_ignores_unrelated_z_rows() {
    // A dense X row with distant Z neighbors is the shape that made the old
    // single-key projection walk every member sharing an X coordinate. Keep the
    // derived index keyed by X and then Z so both bounds are seeked.
    let mut index = ElementSpatialIndex::new();
    let profile = StructuralProfileId::new(950_001);
    let column = |x: i64, z: i64| {
        VoxelBounds::new(VoxelCoord::new(x, 0, z), VoxelCoord::new(x + 1, 2, z + 1)).unwrap()
    };
    index.insert(StructuralElementId::new(7), profile, column(2, 900));
    index.insert(StructuralElementId::new(3), profile, column(1, 1));
    index.insert(StructuralElementId::new(9), profile, column(1, 40_000));
    index.insert(StructuralElementId::new(5), profile, column(1, 2));

    assert_eq!(
        index.candidates_in_columns(0, 4, 0, 4).collect::<Vec<_>>(),
        [3, 5].map(StructuralElementId::new),
        "a match is found without enumerating the distant Z rows of the same X"
    );
    assert_eq!(
        index
            .candidates_in_columns(0, 4, 39_999, 40_000)
            .collect::<Vec<_>>(),
        [StructuralElementId::new(9)]
    );
    assert_eq!(
        index
            .candidates_in_columns(0, 4, 3, 39_999)
            .collect::<Vec<_>>(),
        [StructuralElementId::new(7)],
        "only the member whose Z is inside the requested span matches"
    );
    assert!(
        index
            .candidates_in_columns(0, 4, 901, 39_999)
            .next()
            .is_none()
    );
    assert_eq!(
        index.column_candidates(1, 2).collect::<Vec<_>>(),
        [StructuralElementId::new(5)]
    );
    assert!(index.column_candidates(1, 3).next().is_none());

    // The two levels are pruned back to empty after removal, so a large world
    // that drops its last member in a row does not retain a stray X entry.
    for (id, x, z) in [(7, 2, 900), (3, 1, 1), (9, 1, 40_000), (5, 1, 2)] {
        index.remove(StructuralElementId::new(id), profile, column(x, z));
    }
    assert!(index.by_column.is_empty());
}

#[test]
fn horizontal_rectangle_query_deduplicates_and_preserves_member_id_priority() {
    let mut index = ElementSpatialIndex::new();
    let broad = VoxelBounds::new(
        VoxelCoord::new(i64::MIN, -1, 1),
        VoxelCoord::new(i64::MAX, 2, 2),
    )
    .unwrap();
    let local = VoxelBounds::new(VoxelCoord::new(1, 0, 1), VoxelCoord::new(3, 2, 3)).unwrap();
    let remote = VoxelBounds::new(VoxelCoord::new(30, 0, 1), VoxelCoord::new(31, 1, 2)).unwrap();
    let profile = StructuralProfileId::new(950_001);
    index.insert(StructuralElementId::new(50), profile, local);
    index.insert(StructuralElementId::new(2), profile, broad);
    index.insert(StructuralElementId::new(1), profile, remote);
    index.insert(
        StructuralElementId::new(4),
        profile,
        VoxelBounds::new(VoxelCoord::new(2, 0, 1), VoxelCoord::new(3, 1, 2)).unwrap(),
    );
    assert_eq!(
        index
            .candidates_in_columns(0, 15, 0, 15)
            .collect::<Vec<_>>(),
        [2, 4, 50].map(StructuralElementId::new),
        "a panel spanning multiple columns must appear once, sorted with broad geometry"
    );
    assert_eq!(
        index
            .candidates_in_columns(16, 31, 0, 15)
            .collect::<Vec<_>>(),
        [1, 2].map(StructuralElementId::new)
    );
    assert!(index.candidates_in_columns(0, 15, 3, 15).next().is_none());
    assert_eq!(
        index
            .candidates_in_columns(i64::MAX - 16, i64::MAX, 1, 1)
            .collect::<Vec<_>>(),
        [StructuralElementId::new(2)],
        "the broad fallback remains exact at coordinate extremes"
    );
}

#[test]
fn structural_creation_removal_and_trusted_load_keep_local_occupancy_in_sync() {
    use crate::content::{MATERIAL_WOOD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION, build_registries};
    use crate::core::quantity::{Area, Length};
    use crate::core::state::AppState;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::structural::{
        StructuralElementGeometry, StructuralElementRecord, add_structural_element,
        validate_remove_structural_element,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let near = VoxelCoord::new(3, 0, -2);
    let remote = VoxelCoord::new(4, 0, -2);
    let geometry = |at: VoxelCoord| {
        StructuralElementGeometry::new(
            VoxelBounds::new(at, VoxelCoord::new(at.x() + 1, at.y() + 1, at.z() + 1)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(5_000),
        )
        .unwrap()
    };
    let first = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry(near),
        true,
    )
    .unwrap();
    let second = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry(remote),
        true,
    )
    .unwrap();
    assert_eq!(
        state
            .structures()
            .elements_covering(near)
            .map(StructuralElementRecord::id)
            .collect::<Vec<_>>(),
        vec![first]
    );
    assert!(
        !state
            .structures()
            .has_active_overhead_cover(near.x(), near.z(), -1, 2),
        "an indexed plan without physical activation cannot shelter an actor"
    );
    assert_eq!(
        state
            .structures()
            .elements_covering(remote)
            .map(StructuralElementRecord::id)
            .collect::<Vec<_>>(),
        vec![second]
    );
    let serialized = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&serialized)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(
        loaded, state,
        "derived structure indexes rebuild identically"
    );
    let _ = validate_remove_structural_element(&registries, &state, first)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(state.structures().elements_covering(near).next().is_none());
    assert!(
        state
            .structures()
            .spatial_index
            .column_candidates(near.x(), near.z())
            .next()
            .is_none(),
        "removing an element must remove its horizontal projection"
    );
    assert_eq!(
        state
            .structures()
            .elements_covering(remote)
            .map(StructuralElementRecord::id)
            .collect::<Vec<_>>(),
        vec![second],
        "removing one member cannot discard a different voxel's occupancy"
    );
}

#[test]
fn indexed_structural_overlap_preserves_lowest_id_and_real_voxel_intersection_after_load() {
    use crate::content::{
        FORM_LOG, MATERIAL_WOOD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION, build_registries,
    };
    use crate::core::quantity::{Area, Length};
    use crate::core::state::{AppState, validate_loaded_state};
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let geometry = |min: VoxelCoord, max: VoxelCoord, area| {
        StructuralElementGeometry::new(
            VoxelBounds::new(min, max).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(area),
        )
        .unwrap()
    };
    let mut built = Vec::new();
    for position in [
        VoxelCoord::new(9, 0, 9),
        VoxelCoord::new(0, 0, 0),
        VoxelCoord::new(30, 0, 30),
    ] {
        let max = VoxelCoord::new(position.x() + 1, 1, position.z() + 1);
        let member = add_structural_element(
            &registries,
            &mut state,
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            geometry(position, max, 1_000_000),
            true,
        )
        .unwrap();
        materialize_structural_element_for_test(&registries, &mut state, member, FORM_LOG);
        built.push(member);
    }
    // An inert overlapping plan is not embodied matter.
    let planned = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry(
            VoxelCoord::new(1, 0, 1),
            VoxelCoord::new(2, 1, 2),
            1_000_000,
        ),
        true,
    )
    .unwrap();
    let candidate = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry(
            VoxelCoord::new(0, 0, 0),
            VoxelCoord::new(10, 1, 10),
            100_000_000,
        ),
        true,
    )
    .unwrap();
    let verify = |state: &AppState| {
        let structure = state.structures();
        let record = structure.get_element(candidate).unwrap();
        use crate::world::ChunkCoord;
        for chunks in [
            vec![ChunkCoord::new(0, 0)],
            vec![
                ChunkCoord::new(1, 1),
                ChunkCoord::new(0, 0),
                ChunkCoord::new(1, 1),
            ],
        ] {
            let expected = structure
                .elements()
                .filter(|member| {
                    let bounds = member.bounds();
                    let hi = bounds.max_exclusive();
                    let first = ChunkCoord::containing(bounds.min());
                    let last =
                        ChunkCoord::containing(VoxelCoord::new(hi.x() - 1, hi.y() - 1, hi.z() - 1));
                    chunks.iter().any(|chunk| {
                        (first.x()..=last.x()).contains(&chunk.x())
                            && (first.z()..=last.z()).contains(&chunk.z())
                    })
                })
                .map(|member| member.id())
                .collect::<Vec<_>>();
            assert_eq!(
                structure
                    .elements_in_chunks(&chunks)
                    .iter()
                    .map(|member| member.id())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        assert_eq!(
            structure.overlapping_embodied_member(record),
            Some((built[0], VoxelCoord::new(9, 0, 9))),
            "lowest member ID must win even when its column sorts later"
        );
        assert!(structure.has_embodied_member_intersecting(record.bounds()));
        assert!(!structure.has_embodied_member_intersecting(
            VoxelBounds::new(VoxelCoord::new(0, 1, 0), VoxelCoord::new(10, 2, 10)).unwrap()
        ));
        assert!(!structure.has_embodied_member_intersecting(
            VoxelBounds::new(VoxelCoord::new(10, 0, 0), VoxelCoord::new(30, 1, 10)).unwrap()
        ));
        assert!(!structure.has_embodied_member_intersecting(
            VoxelBounds::new(VoxelCoord::new(1, 0, 1), VoxelCoord::new(2, 1, 2)).unwrap()
        ));
        assert!(
            structure
                .get_element(planned)
                .unwrap()
                .embodied_material()
                .is_empty()
        );
    };
    verify(&state);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    verify(&restored);
}
