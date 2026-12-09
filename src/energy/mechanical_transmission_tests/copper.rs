//! Electrical routing through materialized bends, branches and cycles.

use super::*;
use crate::content::{
    ENERGY_ELECTRICAL_BUFFER, FORM_ELECTRICAL_WINDING, MATERIAL_COPPER,
    STRUCTURAL_PROFILE_COPPER_CONDUCTOR, build_registries,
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

fn conductor(registries: &Registries, state: &mut AppState, x: i64, z: i64) -> StructuralElementId {
    conductor_at(registries, state, cell(x, z))
}

fn conductor_at(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
) -> StructuralElementId {
    let member = add_structural_element(
        registries,
        state,
        STRUCTURAL_PROFILE_COPPER_CONDUCTOR,
        MATERIAL_COPPER,
        make_test_structural_geometry(
            VoxelBounds::new(
                position,
                VoxelCoord::new(position.x() + 1, position.y() + 1, position.z() + 1),
            )
            .unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(6),
        ),
        true,
    )
    .unwrap();
    materialize_structural_element_for_test(registries, state, member, FORM_ELECTRICAL_WINDING);
    let _ = validate_activate_structural_element(registries, state, member)
        .unwrap()
        .commit(state)
        .unwrap();
    member
}

fn buffer(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
    charged: bool,
) -> EnergyStoreId {
    let energy = if charged {
        Energy::from_nanojoules(100_000_000_000_000)
    } else {
        Energy::ZERO
    };
    let store = add_energy_store_with_initial_for_fixture(
        registries,
        state,
        ENERGY_ELECTRICAL_BUFFER,
        energy,
    )
    .unwrap();
    place_energy_store_for_fixture(state, store, position);
    store
}

fn plan_without(
    registries: &Registries,
    state: &AppState,
    removed: Option<StructuralElementId>,
) -> LineTransmissionPlan {
    let passive = crate::energy::decide_passive_energy_dissipation(registries, state);
    decide_line_transmission(registries, state, state.structures(), &passive, removed)
}

#[test]
fn copper_branch_routes_around_corners_and_arbitrates_shared_cells() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = buffer(&registries, &mut state, cell(0, 0), true);
    let near = buffer(&registries, &mut state, cell(1, 3), false);
    let far = buffer(&registries, &mut state, cell(4, 1), false);
    let diagonal = buffer(&registries, &mut state, cell(2, 3), false);
    for (x, z) in [(1, 0), (1, 1), (1, 2), (2, 1), (3, 1)] {
        conductor(&registries, &mut state, x, z);
    }

    let initial = state.energy().get_store(source).unwrap().stored();
    let before_revision = state.energy().revision();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(outcome, advance_tick(&registries, &mut replay).unwrap());
    assert_eq!(state, replay);
    assert!(outcome.mechanical_transmissions().is_empty());
    let [transfer] = outcome.electrical_transmissions() else {
        panic!("shared conductors must not carry two competing transfers");
    };
    assert_eq!(transfer.source(), source);
    assert_eq!(transfer.destination(), near);
    assert_eq!(transfer.segments(), 3);
    assert_eq!(
        transfer.delivered().nanojoules(),
        LineMedium::Copper.delivered_after_segments(transfer.drawn().nanojoules(), 3)
    );
    assert_eq!(state.energy().revision(), before_revision + 1);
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
        state.energy().get_store(diagonal).unwrap().stored(),
        Energy::ZERO
    );
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}

#[test]
fn copper_loop_uses_shortest_route_and_recomputes_after_physical_cut() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = buffer(&registries, &mut state, cell(-1, 0), true);
    let destination = buffer(&registries, &mut state, cell(3, 0), false);
    let first = conductor(&registries, &mut state, 0, 0);
    let direct = conductor(&registries, &mut state, 1, 0);
    conductor(&registries, &mut state, 2, 0);
    for x in 0..=2 {
        conductor(&registries, &mut state, x, 1);
    }
    let baseline = state.clone();
    let original = plan_without(&registries, &state, None);
    let [short] = original.transfers.as_slice() else {
        panic!("one shortest route per port pair");
    };
    assert_eq!(short.segments(), 3);
    let alternate = plan_without(&registries, &state, Some(direct));
    let [long] = alternate.transfers.as_slice() else {
        panic!("intact detour must remain available on the cut tick");
    };
    assert_eq!(long.source(), source);
    assert_eq!(long.destination(), destination);
    assert_eq!(long.segments(), 5);
    assert!(long.delivered() < short.delivered());
    assert!(
        plan_without(&registries, &state, Some(first))
            .transfers
            .is_empty(),
        "cutting the sole source contact must disconnect all paths"
    );
    assert_eq!(state, baseline, "topology decisions are read-only");
}

#[test]
fn disjoint_copper_routes_share_one_revision_even_in_a_connected_network() {
    let registries = build_registries();
    let mut state = AppState::new();
    let a = buffer(&registries, &mut state, cell(0, -1), true);
    let b = buffer(&registries, &mut state, cell(0, 1), false);
    let c = buffer(&registries, &mut state, cell(4, -1), true);
    let d = buffer(&registries, &mut state, cell(4, 1), false);
    for x in 0..=4 {
        conductor(&registries, &mut state, x, 0);
    }
    let revision = state.energy().revision();
    let outcome = advance_tick(&registries, &mut state).unwrap();
    let paths: BTreeSet<_> = outcome
        .electrical_transmissions()
        .iter()
        .map(|receipt| (receipt.source(), receipt.destination(), receipt.segments()))
        .collect();
    assert_eq!(paths, BTreeSet::from([(a, b, 1), (c, d, 1)]));
    assert_eq!(state.energy().revision(), revision + 1);
}

#[test]
fn reachable_conductor_switch_recomputes_intact_detour_without_destroying_matter() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::matter::calculate_matter_accounting;
    use crate::player::validate_admit_player;
    use crate::structural::{MemberControlError, validate_conductor_switch_change};
    use crate::world::{
        BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x5A17_C0DE),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for x in 7..=11 {
        for z in 7..=9 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, 39, z),
                BLOCK_STATE_STONE,
            );
            for y in 40..=42 {
                set_generated_block_for_test(
                    registries.world(),
                    &mut state,
                    VoxelCoord::new(x, y, z),
                    BlockStateId::AIR,
                );
            }
        }
    }
    let source = buffer(&registries, &mut state, VoxelCoord::new(7, 40, 8), true);
    let destination = buffer(&registries, &mut state, VoxelCoord::new(11, 40, 8), false);
    let direct = conductor_at(&registries, &mut state, VoxelCoord::new(9, 40, 8));
    for (x, z) in [(8, 8), (10, 8), (8, 9), (9, 9), (10, 9)] {
        conductor_at(&registries, &mut state, VoxelCoord::new(x, 40, z));
    }
    assert_eq!(
        validate_conductor_switch_change(&registries, &state, direct, true).err(),
        Some(MemberControlError::PlayerNotAdmitted)
    );
    validate_admit_player(&registries, &state, VoxelCoord::new(9, 40, 7))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let short = plan_without(&registries, &state, None).transfers[0];
    assert_eq!(short.segments(), 3);
    validate_conductor_switch_change(&registries, &state, direct, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let isolated = state.structures().get_element(direct).unwrap();
    assert!(isolated.conductor_switch_open() && !isolated.is_cracked());
    let long = plan_without(&registries, &state, None).transfers[0];
    assert_eq!(
        (long.source(), long.destination(), long.segments()),
        (source, destination, 5)
    );
    assert!(long.delivered() < short.delivered());
    validate_conductor_switch_change(&registries, &state, direct, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        plan_without(&registries, &state, None).transfers,
        vec![short]
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );
}
