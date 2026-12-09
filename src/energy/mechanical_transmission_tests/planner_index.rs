//! The shaft planner must consider only authored drive couplings.

use super::crossing::materialize_roller_at;
use super::*;
use crate::content::{
    ENERGY_MECHANICAL_LARGE_DRIVE, ENERGY_MECHANICAL_SMALL_DRIVE, FORM_HANDLE, MATERIAL_WOOD,
    STRUCTURAL_PROFILE_AXIAL_COMPRESSION, STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
    build_registries,
};
use crate::core::quantity::{Area, Length};
use crate::core::state::validate_loaded_state;
use crate::energy::add_energy_store_with_initial_for_fixture;
use crate::logistics::place_energy_store_for_fixture;
use crate::spatial::VoxelBounds;
use crate::structural::{
    StructuralElementId, add_structural_element, make_test_structural_geometry,
    materialize_structural_element_for_test,
};

/// An unrelated post or panel anywhere in the settlement must not change which
/// rollers the planner discovers, nor how many members it has to walk.
#[test]
fn unrelated_settlement_members_never_enter_shaft_discovery() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(100_000_000_000),
    )
    .unwrap();
    let destination = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_LARGE_DRIVE,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, source, VoxelCoord::new(0, 0, 0));
    place_energy_store_for_fixture(&mut state, destination, VoxelCoord::new(2, 0, 0));
    let roller = materialize_roller_at(&registries, &mut state, 1, 0);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let passive = crate::energy::decide_passive_energy_dissipation(&registries, &state);
    let baseline =
        decide_line_transmission(&registries, &state, state.structures(), &passive, None);
    assert_eq!(baseline.transfers.len(), 1);
    assert_eq!(baseline.transfers[0].coupling(), roller);

    // Thousands of unrelated members sit far from the shaft. The profile index
    // must not expose any of them to the roller filter, so the plan is identical.
    let mut unrelated = Vec::new();
    for n in 0..2_000_i64 {
        let at = VoxelCoord::new(100 + (n % 64) * 2, 0, 100 + (n / 64) * 2);
        let member = add_structural_element(
            &registries,
            &mut state,
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            make_test_structural_geometry(
                VoxelBounds::new(at, VoxelCoord::new(at.x() + 1, 1, at.z() + 1)).unwrap(),
                Length::from_micrometers(1_000_000),
                Area::from_square_millimeters(300),
            ),
            true,
        )
        .unwrap();
        materialize_structural_element_for_test(&registries, &mut state, member, FORM_HANDLE);
        unrelated.push(member);
    }
    let profiles: Vec<StructuralElementId> = state
        .structures()
        .elements_with_profile(STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING)
        .map(|member| member.id())
        .collect();
    assert_eq!(
        profiles,
        vec![roller],
        "profile lookup must return only the authored roller"
    );
    assert_eq!(
        state
            .structures()
            .elements_with_profile(STRUCTURAL_PROFILE_AXIAL_COMPRESSION)
            .count(),
        2_000
    );

    let passive = crate::energy::decide_passive_energy_dissipation(&registries, &state);
    let planned = decide_line_transmission(&registries, &state, state.structures(), &passive, None);
    assert_eq!(
        planned.transfers, baseline.transfers,
        "unrelated settlement members cannot change shaft discovery or physics"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // Removing a planned member drops its profile entry without touching the
    // embodied roller; no post or panel leaks into the coupling profile.
    let planned = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
        MATERIAL_WOOD,
        make_test_structural_geometry(
            VoxelBounds::new(VoxelCoord::new(9, 0, 9), VoxelCoord::new(10, 1, 10)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(300),
        ),
        true,
    )
    .unwrap();
    assert_eq!(
        state
            .structures()
            .elements_with_profile(STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING)
            .map(|member| member.id())
            .collect::<Vec<_>>(),
        vec![roller, planned]
    );
    let _ = crate::structural::validate_remove_structural_element(&registries, &state, planned)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        state
            .structures()
            .elements_with_profile(STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING)
            .map(|member| member.id())
            .collect::<Vec<_>>(),
        vec![roller],
        "removing a planned coupling leaves the embodied roller and its profile entry"
    );
    assert_eq!(
        state
            .structures()
            .elements_with_profile(STRUCTURAL_PROFILE_AXIAL_COMPRESSION)
            .count(),
        2_000
    );
}
