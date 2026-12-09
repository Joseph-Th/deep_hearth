//! Geared routing must preserve the physical distinction between shafts and gears.

use super::crossing::materialize_roller_at;
use super::*;
use crate::content::{
    ENERGY_MECHANICAL_SMALL_DRIVE, FORM_FLYWHEEL, MATERIAL_WOOD,
    STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION, build_registries,
};
use crate::core::quantity::{Area, Length};
use crate::energy::add_energy_store_with_initial_for_fixture;
use crate::logistics::place_energy_store_for_fixture;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::simulation::advance_tick;
use crate::spatial::VoxelBounds;
use crate::structural::{
    add_structural_element, make_test_structural_geometry, materialize_structural_element_for_test,
    validate_activate_structural_element,
};

fn cell(x: i64, z: i64) -> VoxelCoord {
    VoxelCoord::new(x, 0, z)
}

fn gear(registries: &Registries, state: &mut AppState, x: i64, z: i64) -> StructuralElementId {
    let member = add_structural_element(
        registries,
        state,
        STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION,
        MATERIAL_WOOD,
        make_test_structural_geometry(
            VoxelBounds::new(cell(x, z), VoxelCoord::new(x + 1, 1, z + 1)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(3_000),
        ),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(registries, state, member, FORM_FLYWHEEL);
    let _ = validate_activate_structural_element(registries, state, member)
        .unwrap()
        .commit(state)
        .unwrap();
    member
}

fn store(
    registries: &Registries,
    state: &mut AppState,
    x: i64,
    z: i64,
    charged: bool,
) -> EnergyStoreId {
    let definition = ENERGY_MECHANICAL_SMALL_DRIVE;
    let energy = if charged {
        registries
            .energy()
            .get_store(definition)
            .unwrap()
            .capacity()
    } else {
        Energy::ZERO
    };
    let id =
        add_energy_store_with_initial_for_fixture(registries, state, definition, energy).unwrap();
    place_energy_store_for_fixture(state, id, cell(x, z));
    id
}

fn plan(
    registries: &Registries,
    state: &AppState,
    removed: Option<StructuralElementId>,
) -> LineTransmissionPlan {
    let passive = crate::energy::decide_passive_energy_dissipation(registries, state);
    decide_line_transmission(registries, state, state.structures(), &passive, removed)
}

#[test]
fn gear_turns_a_shaft_and_arbitrates_competing_branches() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = store(&registries, &mut state, -1, 0, true);
    let near = store(&registries, &mut state, 1, 1, false);
    let far = store(&registries, &mut state, 4, 0, false);
    for x in [0, 2, 3] {
        materialize_roller_at(&registries, &mut state, x, 0);
    }
    assert!(plan(&registries, &state, None).transfers.is_empty());
    let junction = gear(&registries, &mut state, 1, 0);
    assert!(
        plan(&registries, &state, Some(junction))
            .transfers
            .is_empty()
    );
    let initial = state.energy().get_store(source).unwrap().stored();
    let revision = state.energy().revision();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(outcome, advance_tick(&registries, &mut replay).unwrap());
    assert_eq!(state, replay);
    let [transfer] = outcome.mechanical_transmissions() else {
        panic!("shared junction must not carry competing transfers");
    };
    assert_eq!(transfer.source(), source);
    assert_eq!(transfer.destination(), near);
    assert_eq!(transfer.segments(), 2);
    assert_eq!(
        transfer.delivered().nanojoules(),
        delivered_after_rollers(transfer.drawn().nanojoules(), 2)
    );
    assert_eq!(state.energy().revision(), revision + 1);
    assert_eq!(
        state.energy().get_store(source).unwrap().stored(),
        initial.checked_sub(transfer.drawn()).unwrap()
    );
    assert_eq!(
        state.energy().get_store(near).unwrap().stored(),
        transfer.delivered()
    );
    assert_eq!(
        state.energy().get_store(far).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn gear_elsewhere_does_not_turn_an_ordinary_crossing() {
    let registries = build_registries();
    let mut state = AppState::new();
    store(&registries, &mut state, -1, 0, true);
    let destination = store(&registries, &mut state, 2, 2, false);
    gear(&registries, &mut state, 0, 0);
    for (x, z) in [(1, 0), (2, 0), (3, 0), (2, -1), (2, 1)] {
        materialize_roller_at(&registries, &mut state, x, z);
    }
    assert!(plan(&registries, &state, None).transfers.is_empty());
    let vertical = store(&registries, &mut state, 2, -2, true);
    let outcome = advance_tick(&registries, &mut state).unwrap();
    let [transfer] = outcome.mechanical_transmissions() else {
        panic!("ordinary vertical run must still work");
    };
    assert_eq!(transfer.source(), vertical);
    assert_eq!(transfer.destination(), destination);
    assert_eq!(transfer.segments(), 3);
}
