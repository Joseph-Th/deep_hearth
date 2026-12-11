//! Bounded stone-and-air hearing contracts and save continuation for local clatter.

use super::*;

use crate::content::{
    BLOCK_STATE_STONE, ENERGY_ELECTRICAL_BUFFER, FORM_ELECTRICAL_WINDING, FORM_HANDLE, FORM_LOG,
    MATERIAL_COPPER, MATERIAL_WOOD, STRUCTURAL_PROFILE_AXIAL_COMPRESSION, build_registries,
};
use crate::core::quantity::{Area, Energy, Length, Mass, Temperature};
use crate::core::state::{AppState, validate_loaded_state};
use crate::energy::add_energy_store_with_initial_for_fixture;
use crate::logistics::{add_traversable_edge_for_test, place_energy_store_for_fixture};
use crate::material::{CommodityKey, MaterialComposition};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::spatial::VoxelBounds;
use crate::structural::{
    StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
    validate_activate_structural_element,
};
use crate::surface::{SurfaceResourceKind, SurfaceResourceSpec, validate_create_surface_resources};
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk,
};

fn solid_generated_chunk() -> (Registries, AppState) {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0x4143_4F55_5354_4943),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    (registries, state)
}

#[test]
fn timber_gate_changes_the_shortest_air_route_for_sound() {
    use crate::content::BasicStructuralMember;
    use crate::structural::validate_timber_gate_change;
    let registries = build_registries();
    let mut state = AppState::new();
    let source = VoxelCoord::new(1, 0, 2);
    let gate_cell = VoxelCoord::new(2, 0, 2);
    let listener = VoxelCoord::new(3, 0, 2);
    let kind = BasicStructuralMember::GateZ;
    let (length, area) = kind.dimensions();
    let gate = add_structural_element(
        &registries,
        &mut state,
        kind.profile(),
        kind.commodity().material(),
        StructuralElementGeometry::new(
            VoxelBounds::new(gate_cell, VoxelCoord::new(3, 1, 3)).unwrap(),
            length,
            area,
        )
        .unwrap(),
        true,
    )
    .unwrap();
    assert!(audible_with_reach(&registries, &state, source, listener, 2));
    materialize_structural_element_for_test(&registries, &mut state, gate, kind.commodity().form());
    let _ = validate_activate_structural_element(&registries, &state, gate)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(!audible_with_reach(
        &registries,
        &state,
        source,
        listener,
        2
    ));
    assert!(audible_with_reach(&registries, &state, source, listener, 4));
    validate_admit_player(&registries, &state, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_timber_gate_change(&registries, &state, gate, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(audible_with_reach(&registries, &state, source, listener, 2));
    assert!(!audible_with_reach(
        &registries,
        &state,
        VoxelCoord::new(2, 0, 1),
        gate_cell,
        1
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn distant_generated_chunk_does_not_mute_ungenerated_local_percussion() {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = VoxelCoord::new(0, 0, 0);
    let listener = VoxelCoord::new(3, 0, 0);
    let sound = |state: &AppState| {
        audible_path(
            &registries,
            state,
            source,
            listener,
            KoboldJunkRigKind::StoneClatter,
        )
    };
    assert!(sound(&state));
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(41),
        ChunkCoord::new(20, 20),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert!(state.world().block_at(source).is_none());
    assert!(state.world().block_at(listener).is_none());
    assert!(sound(&state));
}

#[test]
fn generated_to_unknown_chunk_boundary_remains_opaque_to_sight_and_sound() {
    let (registries, state) = solid_generated_chunk();
    let known_air = VoxelCoord::new(15, 100, 8);
    let unknown = VoxelCoord::new(16, 100, 8);
    assert_eq!(state.world().block_at(known_air), Some(BlockStateId::AIR));
    assert_eq!(state.world().block_at(unknown), None);
    assert!(
        !crate::kobolds::visibility::scout_visible_from(&registries, &state, known_air, unknown,),
        "local generation cannot make an unloaded sightline transparent"
    );
    assert!(
        !audible_path(
            &registries,
            &state,
            known_air,
            unknown,
            KoboldJunkRigKind::StoneClatter,
        ),
        "generated-to-unknown boundary cannot transmit local sound"
    );
}

#[test]
fn generated_tree_trunk_occludes_local_sight_and_short_acoustic_paths() {
    let (registries, state) = solid_generated_chunk();
    let tree = state
        .world()
        .trees()
        .next()
        .expect("seeded stone chunk has a tree");
    let root = tree.root();
    let left = VoxelCoord::new(root.x() - 1, root.y() + 1, root.z());
    let right = VoxelCoord::new(root.x() + 1, root.y() + 1, root.z());
    let trunk = VoxelCoord::new(root.x(), root.y() + 1, root.z());
    assert_eq!(state.world().block_at(left), Some(BlockStateId::AIR));
    assert_eq!(state.world().block_at(right), Some(BlockStateId::AIR));
    assert_eq!(state.world().block_at(trunk), Some(BlockStateId::AIR));
    assert!(state.world().tree_trunk_at(trunk).is_some());

    assert!(
        !crate::kobolds::visibility::scout_visible_from(&registries, &state, left, right),
        "wood cannot become transparent merely because the terrain block is air"
    );
    assert!(
        !audible_path(
            &registries,
            &state,
            left,
            right,
            KoboldJunkRigKind::TimberRatchet,
        ),
        "a short, face-connected sound path cannot pass through a solid trunk"
    );
}

fn carve(registries: &Registries, state: &mut AppState, voxels: &[VoxelCoord]) {
    for &voxel in voxels {
        assert_eq!(state.world().block_at(voxel), Some(BLOCK_STATE_STONE));
        set_generated_block_for_test(registries.world(), state, voxel, BlockStateId::AIR);
    }
}

fn drop_part(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
    commodity: CommodityKey,
) {
    let spec = SurfaceResourceSpec::new(
        SurfaceResourceKind::Drop,
        position,
        commodity,
        Mass::from_milligrams(50_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(commodity.material()),
    )
    .unwrap();
    validate_create_surface_resources(registries, state, [spec])
        .unwrap()
        .commit(state)
        .unwrap();
}

#[test]
fn distant_extreme_coordinates_do_not_wrap_local_sight_or_hearing() {
    let registries = build_registries();
    let state = AppState::new();
    let east = VoxelCoord::new(i64::MAX, 0, 0);
    let near = VoxelCoord::new(i64::MAX - 2, 0, 0);
    let within_iron = VoxelCoord::new(i64::MAX - 6, 0, 0);
    let beyond_iron = VoxelCoord::new(i64::MAX - 7, 0, 0);
    let opposite_extreme = VoxelCoord::new(i64::MIN, 0, 0);
    assert!(crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        east,
        near,
    ));
    assert!(!crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        east,
        within_iron,
    ));
    assert!(audible_path(
        &registries,
        &state,
        east,
        within_iron,
        KoboldJunkRigKind::IronChime,
    ));
    assert!(!audible_path(
        &registries,
        &state,
        east,
        within_iron,
        KoboldJunkRigKind::StoneClatter,
    ));
    assert!(!audible_path(
        &registries,
        &state,
        east,
        beyond_iron,
        KoboldJunkRigKind::IronChime,
    ));
    assert!(!audible_path(
        &registries,
        &state,
        east,
        opposite_extreme,
        KoboldJunkRigKind::IronChime,
    ));
    assert!(!crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        east,
        opposite_extreme,
    ));
    // Authored graph mode has no generated voxel opacity, but cannot leak
    // perception beyond the same bounded distance admitted in generated terrain.
    let south = VoxelCoord::new(i64::MIN, i64::MIN, i64::MIN);
    let near_south = VoxelCoord::new(i64::MIN + 1, i64::MIN + 1, i64::MIN);
    assert!(crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        south,
        near_south,
    ));
}

#[test]
fn ungenerated_full_cell_wall_forces_actual_bounded_sound_detour() {
    use crate::content::FORM_BOARD;

    let registries = build_registries();
    let mut state = AppState::new();
    let source = VoxelCoord::new(0, 0, 0);
    let listener = VoxelCoord::new(2, 0, 0);
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet,
    ));
    let member = add_structural_element(
        &registries,
        &mut state,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        StructuralElementGeometry::new(
            VoxelBounds::new(VoxelCoord::new(1, 0, 0), VoxelCoord::new(2, 1, 1)).unwrap(),
            Length::from_micrometers(1_000_000),
            Area::from_square_millimeters(1_000_000),
        )
        .unwrap(),
        true,
    )
    .unwrap();
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet,
    ));
    materialize_structural_element_for_test(&registries, &mut state, member, FORM_BOARD);
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet,
    ));
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter,
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, state);
    assert!(!audible_path(
        &registries,
        &loaded,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet,
    ));
}

#[test]
fn a_generated_unlit_stone_corner_conceals_both_alarm_origins_but_not_sound() {
    let (registries, mut state) = solid_generated_chunk();
    let den = VoxelCoord::new(8, -10, 8);
    let junction = VoxelCoord::new(9, -10, 8);
    let tip = VoxelCoord::new(10, -10, 8);
    let listener = VoxelCoord::new(9, -10, 9);
    for position in [den, junction, tip, listener] {
        carve(
            &registries,
            &mut state,
            &[
                position,
                VoxelCoord::new(position.x(), position.y() + 1, position.z()),
            ],
        );
    }
    assert_eq!(
        state.world().block_at(VoxelCoord::new(8, -10, 9)),
        Some(BLOCK_STATE_STONE)
    );
    for (from, to) in [(den, junction), (junction, tip)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    let machinery = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_ELECTRICAL_BUFFER,
        Energy::ZERO,
    )
    .unwrap();
    place_energy_store_for_fixture(&mut state, machinery, junction);
    while state.tick().value() < 205 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(state.kobold_state().colony.as_ref().unwrap().scout_step, 2);
    for position in [den, junction] {
        drop_part(
            &registries,
            &mut state,
            position,
            CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
        );
        drop_part(
            &registries,
            &mut state,
            position,
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
        );
    }
    validate_admit_player(&registries, &state, listener)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    // A report from an earlier encounter awaits a valid shared machine beat.
    // It is legal while the scout remains at the real outer patrol post.
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .unwrap()
        .watch_alarm_pending = true;
    assert!(!crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        den,
        listener
    ));
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    let mut heard = Vec::new();
    let mut replayed = Vec::new();
    for (branch, sounds) in [(&mut state, &mut heard), (&mut replay, &mut replayed)] {
        while branch.tick().value() < 210 {
            let control = advance_control_tick(&registries, branch).unwrap();
            if let Some(slow) = control.simulation() {
                sounds.extend_from_slice(slow.kobold_alarm_pulses());
            }
        }
    }
    assert_eq!(state, replay);
    assert_eq!(heard, replayed);
    assert_eq!(
        heard
            .iter()
            .map(|pulse| pulse.position())
            .collect::<Vec<_>>(),
        vec![None, None],
        "the den clatters around rock, but an unlit junction is not identified merely by hearing it"
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn around_a_rock_corner_a_clatter_is_audible_but_not_visible() {
    let (registries, mut state) = solid_generated_chunk();
    let source = VoxelCoord::new(8, -10, 8);
    let corner = VoxelCoord::new(8, -10, 9);
    let listener = VoxelCoord::new(9, -10, 9);
    carve(&registries, &mut state, &[source, corner, listener]);
    assert_eq!(
        state.world().block_at(VoxelCoord::new(9, -10, 8)),
        Some(BLOCK_STATE_STONE)
    );
    assert!(!crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        source,
        listener
    ));
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet
    ));
    let checkpoint = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&checkpoint)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
    assert!(audible_path(
        &registries,
        &replay,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet
    ));
    set_generated_block_for_test(registries.world(), &mut state, corner, BLOCK_STATE_STONE);
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn bare_stone_carries_five_air_steps_but_a_damped_timber_ratchet_does_not() {
    let (registries, mut state) = solid_generated_chunk();
    let path = [
        VoxelCoord::new(8, -10, 8),
        VoxelCoord::new(9, -10, 8),
        VoxelCoord::new(10, -10, 8),
        VoxelCoord::new(11, -10, 8),
        VoxelCoord::new(11, -10, 9),
        VoxelCoord::new(11, -10, 10),
    ];
    carve(&registries, &mut state, &path);
    let source = path[0];
    let listener = path[5];
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet
    ));
    set_generated_block_for_test(registries.world(), &mut state, path[3], BLOCK_STATE_STONE);
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
}

#[test]
fn recovered_iron_chime_is_heard_one_cell_beyond_stone_but_not_through_rock() {
    let (registries, mut state) = solid_generated_chunk();
    let corridor = (8..=14)
        .map(|x| VoxelCoord::new(x, -10, 8))
        .collect::<Vec<_>>();
    carve(&registries, &mut state, &corridor);
    let source = corridor[0];
    let listener = corridor[6];
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::IronChime
    ));
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert!(audible_path(
        &registries,
        &replay,
        source,
        listener,
        KoboldJunkRigKind::IronChime
    ));
    set_generated_block_for_test(
        registries.world(),
        &mut state,
        corridor[3],
        BLOCK_STATE_STONE,
    );
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::IronChime
    ));
}

#[test]
fn missing_chunk_is_never_assumed_to_be_an_open_sound_passage() {
    let (registries, mut state) = solid_generated_chunk();
    let source = VoxelCoord::new(15, -10, 8);
    let outside = VoxelCoord::new(16, -10, 8);
    carve(&registries, &mut state, &[source]);
    assert_eq!(state.world().block_at(outside), None);
    assert!(!audible_path(
        &registries,
        &state,
        source,
        outside,
        KoboldJunkRigKind::StoneClatter
    ));
}

#[test]
fn materialized_member_obscures_a_scout_and_blocks_air_sound_until_a_bypass_opens() {
    let (registries, mut state) = solid_generated_chunk();
    let source = VoxelCoord::new(8, -10, 8);
    let barrier = VoxelCoord::new(9, -10, 8);
    let listener = VoxelCoord::new(10, -10, 8);
    carve(&registries, &mut state, &[source, barrier, listener]);
    let geometry = StructuralElementGeometry::new(
        VoxelBounds::new(barrier, VoxelCoord::new(10, -9, 9)).unwrap(),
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

    // The plan is not a wall until it owns physical material.
    assert!(crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        source,
        listener
    ));
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet
    ));
    materialize_structural_element_for_test(&registries, &mut state, member, FORM_LOG);
    assert!(state.structures().blocks_full_cell(barrier));
    assert!(!crate::kobolds::visibility::scout_visible_from(
        &registries,
        &state,
        source,
        listener
    ));
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
    assert!(!crate::kobolds::patrol::scout_can_enter(
        &registries,
        &state,
        barrier,
        None
    ));
    let _ = validate_activate_structural_element(&registries, &state, member)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    // Sound can still travel along a real four-edge air path around the member.
    carve(
        &registries,
        &mut state,
        &[
            VoxelCoord::new(8, -10, 9),
            VoxelCoord::new(9, -10, 9),
            VoxelCoord::new(10, -10, 9),
        ],
    );
    assert!(audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
    assert!(!audible_path(
        &registries,
        &state,
        source,
        listener,
        KoboldJunkRigKind::TimberRatchet
    ));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
    assert_eq!(validate_loaded_state(&registries, &restored), Ok(()));
    assert!(audible_path(
        &registries,
        &restored,
        source,
        listener,
        KoboldJunkRigKind::StoneClatter
    ));
}

#[test]
fn unseen_scout_footsteps_change_to_real_cargo_dragging_and_then_fall_silent() {
    let registries = build_registries();
    let mut state = AppState::new();
    let [den, junction, tip] = [
        VoxelCoord::new(0, 0, 0),
        VoxelCoord::new(1, 0, 0),
        VoxelCoord::new(2, 0, 0),
    ];
    for (from, to) in [(den, junction), (junction, tip)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    drop_part(
        &registries,
        &mut state,
        tip,
        CommodityKey::new(crate::content::MATERIAL_STONE, crate::content::FORM_CHIP),
    );
    let matter = calculate_matter_accounting(&state).unwrap().total();
    while state.tick().value() < 180 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert!(
        available_nearby_kobold_footfalls(&registries, &state).is_empty(),
        "resident movement does not become an omniscient sound query"
    );
    let observer = VoxelCoord::new(1, 0, 3);
    validate_admit_player(&registries, &state, observer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let first = available_nearby_kobold_footfalls(&registries, &state);
    assert_eq!(
        first,
        vec![KoboldFootfall {
            kind: KoboldFootfallKind::Footsteps,
            bearing: KoboldFootfallBearing::North,
            occurred_at: SimulationTick::new(180),
        }]
    );
    assert!(
        super::super::tracks::available_nearby_kobold_tracks(&registries, &state)
            .next()
            .is_none(),
        "footsteps are detectable beyond the short visual track range"
    );
    while state.tick().value() < 183 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(
        available_nearby_kobold_footfalls(&registries, &state).is_empty(),
        "an old footprint cannot sound forever"
    );
    while state.tick().value() < 190 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(
        available_nearby_kobold_footfalls(&registries, &state),
        vec![KoboldFootfall {
            kind: KoboldFootfallKind::Dragging,
            bearing: KoboldFootfallBearing::North,
            occurred_at: SimulationTick::new(190),
        }],
        "the noise must reflect actual conserved loot carried on the return step"
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(
        available_nearby_kobold_footfalls(&registries, &state),
        available_nearby_kobold_footfalls(&registries, &replay)
    );
    while state.tick().value() < 193 {
        assert_eq!(
            advance_control_tick(&registries, &mut state).unwrap(),
            advance_control_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert!(available_nearby_kobold_footfalls(&registries, &state).is_empty());
}

#[test]
fn real_foraging_sound_origin_is_the_harvest_site_not_the_drop_destination() {
    let registries = build_registries();
    let mut state = AppState::new();
    let [den, junction, tip] = [
        VoxelCoord::new(-1, 0, 0),
        VoxelCoord::new(0, 0, 0),
        VoxelCoord::new(0, 0, 1),
    ];
    for (from, to) in [(den, junction), (junction, tip)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    while state.tick().value() < 579 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    // A fresh opportunity appears only after the scout becomes hungry. An
    // earlier patch would already have been consumed by previous patrols.
    let crop = SurfaceResourceSpec::new(
        SurfaceResourceKind::Opportunity,
        tip,
        CommodityKey::new(
            crate::content::MATERIAL_WILD_NUTS,
            crate::content::FORM_FOOD,
        ),
        Mass::from_milligrams(300_000),
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(crate::content::MATERIAL_WILD_NUTS),
    )
    .unwrap();
    let planted = validate_create_surface_resources(&registries, &state, [crop]).unwrap();
    let crop_id = planted.first_resource_id();
    planted.commit(&mut state).unwrap();
    // Tip to listener is three steps; the junction, where the scout leaves
    // its newly gathered parcel, is four steps away. Only the harvest can be
    // heard at this position, without visually revealing the crop.
    validate_admit_player(&registries, &state, VoxelCoord::new(0, 0, 4))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick().value() < 590 {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    let trail = state
        .kobold_state()
        .colony
        .as_ref()
        .unwrap()
        .tracks
        .last()
        .copied()
        .unwrap();
    assert_eq!(trail.position(), tip);
    assert_eq!(trail.toward(), junction);
    assert_eq!(trail.observed_activity(), KoboldTrailKind::Foraging);
    let heard = available_nearby_kobold_footfalls(&registries, &state);
    assert_eq!(
        heard.len(),
        2,
        "harvesting and the return edge are both audible"
    );
    let rustle = heard
        .iter()
        .find(|cue| cue.kind() == KoboldFootfallKind::Foraging)
        .expect("source-local harvesting must be audible");
    assert_eq!(rustle.bearing(), KoboldFootfallBearing::North);
    assert_eq!(rustle.occurred_at(), SimulationTick::new(590));
    assert!(
        heard
            .iter()
            .any(|cue| cue.kind() == KoboldFootfallKind::Footsteps)
    );
    // Harvesting is a source-local rustle, but the same return edge also
    // moves a body. Beyond rustle reach, that movement must remain audible.
    let mut return_listener = state.clone();
    crate::logistics::relocate_player_for_test(&mut return_listener, VoxelCoord::new(0, 0, -3));
    let return_steps = available_nearby_kobold_footfalls(&registries, &return_listener);
    assert_eq!(
        return_steps.len(),
        1,
        "real return footsteps are not masked by harvest"
    );
    assert_eq!(return_steps[0].kind(), KoboldFootfallKind::Footsteps);
    assert_eq!(return_steps[0].bearing(), KoboldFootfallBearing::South);
    assert_eq!(return_steps[0].occurred_at(), SimulationTick::new(590));
    assert_eq!(
        available_nearby_kobold_footfalls(&registries, &replay),
        heard
    );
    assert_eq!(
        state.surface().get(crop_id).unwrap().remaining_mass(),
        Mass::from_milligrams(200_000)
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn real_generated_scout_footsteps_can_be_heard_around_stone_but_not_through_it() {
    let (registries, mut state) = solid_generated_chunk();
    let den = VoxelCoord::new(7, -10, 8);
    let junction = VoxelCoord::new(8, -10, 8);
    let bend = VoxelCoord::new(8, -10, 9);
    let listener = VoxelCoord::new(9, -10, 9);
    for position in [den, junction, bend, listener] {
        carve(
            &registries,
            &mut state,
            &[
                position,
                VoxelCoord::new(position.x(), position.y() + 1, position.z()),
            ],
        );
    }
    for (from, to) in [(den, junction), (junction, bend)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, bend]);
    while state.tick().value() < 180 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    validate_admit_player(&registries, &state, listener)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(!super::super::visibility::scout_visible_from(
        &registries,
        &state,
        junction,
        listener
    ));
    assert_eq!(
        available_nearby_kobold_footfalls(&registries, &state),
        vec![KoboldFootfall {
            kind: KoboldFootfallKind::Footsteps,
            bearing: KoboldFootfallBearing::Nearby,
            occurred_at: SimulationTick::new(180),
        }]
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(
        available_nearby_kobold_footfalls(&registries, &state),
        available_nearby_kobold_footfalls(&registries, &restored)
    );
    // Closing the sole air bend silences the scout in this read-side
    // geometry probe, without replacing the actual authored patrol route.
    for voxel in [bend, VoxelCoord::new(bend.x(), bend.y() + 1, bend.z())] {
        set_generated_block_for_test(registries.world(), &mut state, voxel, BLOCK_STATE_STONE);
    }
    assert!(available_nearby_kobold_footfalls(&registries, &state).is_empty());
}

#[test]
fn a_real_sprint_behind_a_stone_corner_makes_the_scout_hold_back_but_quiet_play_does_not() {
    use crate::logistics::{HorizontalControlInput, PlayerControlInput};
    use crate::simulation::advance_control_tick_with_input;

    let (registries, mut state) = solid_generated_chunk();
    let den = VoxelCoord::new(7, -10, 8);
    let junction = VoxelCoord::new(8, -10, 8);
    let tip = VoxelCoord::new(8, -10, 9);
    let spawn = VoxelCoord::new(13, -10, 9);
    // A roofed L-shaped corridor. Sound follows actual air and the scout
    // cannot see through the rock between its den and the moving player.
    for position in [den, junction, tip]
        .into_iter()
        .chain((9..=13).map(|x| VoxelCoord::new(x, -10, 9)))
    {
        carve(
            &registries,
            &mut state,
            &[
                position,
                VoxelCoord::new(position.x(), position.y() + 1, position.z()),
            ],
        );
    }
    for (from, to) in [(den, junction), (junction, tip)] {
        add_traversable_edge_for_test(&mut state, from, to);
    }
    state
        .kobold_state_mut()
        .apply_opening_colony([den, junction, tip]);
    while state.tick().value() < 179 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..58 {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let mut quiet = state.clone();
    let mut loaded = state.clone();
    let load = registries.survival().physiology().carried_mass_capacity();
    let pack = loaded.logistics().player().unwrap().carried_stockpile();
    crate::inventory::deposit_lot_for_test(
        &registries,
        &mut loaded,
        pack,
        CommodityKey::new(crate::content::MATERIAL_STONE, crate::content::FORM_CHIP),
        load,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let mut loaded_walking = loaded.clone();
    let movement = PlayerControlInput::new(HorizontalControlInput::new(-1_000_000, 0).unwrap());
    let sprint = movement.with_sprint(true);
    assert!(!scout_hears_running_player(
        &registries,
        &state,
        den,
        state.tick()
    ));
    for _ in 0..13 {
        let _ = advance_control_tick_with_input(&registries, &mut state, sprint).unwrap();
        let _ = advance_control_tick_with_input(&registries, &mut quiet, movement).unwrap();
        let _ = advance_control_tick_with_input(&registries, &mut loaded, sprint).unwrap();
        let _ =
            advance_control_tick_with_input(&registries, &mut loaded_walking, movement).unwrap();
    }
    let player = state.logistics().player().unwrap().position();
    assert!(
        (9..=11).contains(&player.x()),
        "the actual sprint must stay in the carved passage"
    );
    assert!(
        !super::super::visibility::scout_visible_from(&registries, &state, den, player),
        "a scout cannot see through the corner to explain its response"
    );
    assert!(scout_hears_running_player(
        &registries,
        &state,
        den,
        state.tick()
    ));
    assert!(!scout_hears_running_player(
        &registries,
        &quiet,
        den,
        quiet.tick()
    ));
    let loaded_speed = loaded
        .logistics()
        .player()
        .unwrap()
        .body()
        .horizontal_velocity()
        .x_nanometers_per_second()
        .unsigned_abs();
    let locomotion = registries.survival().physiology().locomotion();
    assert!(loaded_speed < locomotion.walking_speed().nanometers_per_second());
    assert!(
        loaded_speed
            > locomotion
                .walking_speed_for_load(load, load)
                .nanometers_per_second(),
        "the carried player must actually be running above their loaded walking pace"
    );
    assert!(
        scout_hears_running_player(&registries, &loaded, den, loaded.tick()),
        "a real loaded sprint should not become silent merely because it is slower than unloaded walking"
    );
    assert!(
        !scout_hears_running_player(&registries, &loaded_walking, den, loaded_walking.tick()),
        "ordinary loaded walking must not be mistaken for a sprint"
    );

    let mut sealed = state.clone();
    for voxel in [tip, VoxelCoord::new(tip.x(), tip.y() + 1, tip.z())] {
        set_generated_block_for_test(registries.world(), &mut sealed, voxel, BLOCK_STATE_STONE);
    }
    assert!(
        !scout_hears_running_player(&registries, &sealed, den, sealed.tick()),
        "a sealed rock passage must block the runner's sound"
    );
    let _ = advance_control_tick_with_input(&registries, &mut state, sprint).unwrap();
    let _ = advance_control_tick_with_input(&registries, &mut quiet, movement).unwrap();
    let _ = advance_control_tick_with_input(&registries, &mut loaded, sprint).unwrap();
    let _ = advance_control_tick_with_input(&registries, &mut loaded_walking, movement).unwrap();
    assert_eq!(state.tick(), SimulationTick::new(180));
    assert_eq!(quiet.tick(), SimulationTick::new(180));
    assert_eq!(loaded.tick(), SimulationTick::new(180));
    assert_eq!(loaded_walking.tick(), SimulationTick::new(180));
    assert_eq!(
        state.kobold_state().colony.as_ref().unwrap().scout_step,
        0,
        "a scout hearing a sprint holds at its physical den"
    );
    assert_eq!(
        quiet.kobold_state().colony.as_ref().unwrap().scout_step,
        1,
        "ordinary walking leaves the unseen scout on its usual patrol"
    );
    assert_eq!(
        loaded.kobold_state().colony.as_ref().unwrap().scout_step,
        0,
        "a scout must react to an actual loaded sprint behind the corner"
    );
    assert_eq!(
        loaded_walking
            .kobold_state()
            .colony
            .as_ref()
            .unwrap()
            .scout_step,
        1,
        "a loaded walking player remains inaudible behind the corner"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(validate_loaded_state(&registries, &quiet), Ok(()));
    assert_eq!(validate_loaded_state(&registries, &loaded), Ok(()));
    assert_eq!(validate_loaded_state(&registries, &loaded_walking), Ok(()));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, restored);
    let loaded_save = serde_json::to_vec(&SaveEnvelope::new(&registries, &loaded)).unwrap();
    let loaded_replay = serde_json::from_slice::<LoadedSaveEnvelope>(&loaded_save)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(loaded, loaded_replay);
}

#[test]
fn actual_wind_fronts_mask_surface_steps_without_muffling_underground_passages() {
    let (registries, state) = solid_generated_chunk();
    // A local rise can obstruct one wind direction without a built wall.
    // Use a real open clearing so all three regional fronts remain observable
    // before testing their attenuation and a newly erected windbreak.
    let surface = (1..15_i64)
        .flat_map(|x| (1..15_i64).map(move |z| (x, z)))
        .find_map(|(x, z)| {
            (-10..=10).find_map(|y| {
                let position = VoxelCoord::new(x, y, z);
                let below = VoxelCoord::new(x, y - 1, z);
                if state.world().block_at(position) != Some(BlockStateId::AIR)
                    || state.world().block_at(below) == Some(BlockStateId::AIR)
                    || crate::world::assess_generated_skylight(&registries, &state, position) == 0
                {
                    return None;
                }
                [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .all(|(dx, dz)| {
                        let neighbor = VoxelCoord::new(x + dx, y, z + dz);
                        state
                            .world()
                            .full_cell_collision_at(registries.world(), neighbor)
                            == Some(false)
                            && crate::world::assess_generated_skylight(
                                &registries,
                                &state,
                                neighbor,
                            ) > 0
                    })
                    .then_some(position)
            })
        })
        .expect("generated terrain provides a sky-exposed clearing with four open inlets");
    assert_eq!(state.world().block_at(surface), Some(BlockStateId::AIR));
    let mut observed = [false; 3];
    for front in 0..40 {
        let at = SimulationTick::new(front * 200);
        let wind = wind_at_generated_position(&registries, &state, surface, at).unwrap();
        let (index, expected) = match wind {
            WindCondition::Calm => (0, 6),
            WindCondition::Breeze => (1, 5),
            WindCondition::Gusting => (2, 4),
        };
        observed[index] = true;
        assert_eq!(
            wind_masked_reach(&registries, &state, surface, at, 6),
            expected,
            "weather makes the same actual outdoor footsteps more or less audible"
        );
    }
    assert_eq!(
        observed, [true; 3],
        "the same site experiences all three wind conditions"
    );

    let subterranean = VoxelCoord::new(surface.x(), -10, surface.z());
    assert!(
        state.world().has_generated_terrain_at(subterranean),
        "the stone cavern belongs to known terrain"
    );
    assert_eq!(
        wind_at_generated_position(&registries, &state, subterranean, SimulationTick::new(200)),
        None
    );
    assert_eq!(
        wind_masked_reach(
            &registries,
            &state,
            subterranean,
            SimulationTick::new(200),
            6
        ),
        6,
        "surface gusts cannot mask sound in a rock tunnel"
    );
    let at = SimulationTick::new(200);
    let outdoor_wind = wind_at_generated_position(&registries, &state, surface, at).unwrap();
    assert_eq!(outdoor_wind, WindCondition::Breeze);
    let mut shielded_directions = 0;
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let mut walled = state.clone();
        let neighbor = VoxelCoord::new(surface.x() + dx, surface.y(), surface.z() + dz);
        set_generated_block_for_test(registries.world(), &mut walled, neighbor, BLOCK_STATE_STONE);
        if wind_at_generated_position(&registries, &walled, surface, at).is_none() {
            shielded_directions += 1;
            assert_eq!(wind_masked_reach(&registries, &walled, surface, at, 6), 6);
        } else {
            assert_eq!(wind_masked_reach(&registries, &walled, surface, at, 6), 5);
        }
    }
    assert_eq!(
        shielded_directions, 1,
        "only the upwind wall shields the sound source"
    );
    let mut covered = state.clone();
    let roof = VoxelCoord::new(surface.x(), surface.y() + 3, surface.z());
    assert_eq!(covered.world().block_at(roof), Some(BlockStateId::AIR));
    set_generated_block_for_test(registries.world(), &mut covered, roof, BLOCK_STATE_STONE);
    assert_eq!(
        wind_at_generated_position(&registries, &covered, surface, at),
        Some(outdoor_wind),
        "one roof cell leaves the windward side open to the outdoors"
    );
    assert_eq!(wind_masked_reach(&registries, &covered, surface, at, 6), 5);

    // Extend the roof across every windward neighbor. The air beneath still
    // transmits sound, but none of its immediate inlet cells sees the sky.
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let neighbor_roof = VoxelCoord::new(roof.x() + dx, roof.y(), roof.z() + dz);
        if covered.world().block_at(neighbor_roof) == Some(BlockStateId::AIR) {
            set_generated_block_for_test(
                registries.world(),
                &mut covered,
                neighbor_roof,
                BLOCK_STATE_STONE,
            );
        }
    }
    assert_eq!(
        wind_at_generated_position(&registries, &covered, surface, at),
        None,
        "the extended roof blocks the immediate sky-exposed wind inlet"
    );
    assert_eq!(wind_masked_reach(&registries, &covered, surface, at, 6), 6);
}
