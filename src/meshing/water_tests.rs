//! Actual spring custody, drain/refill and render-origin contracts.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::quantity::Volume;
use crate::core::time::SimulationTick;
use crate::fluid::{add_fluid_store, validate_transfer_fluid_between_local_stores};
use crate::logistics::{relocate_player_for_test, validate_place_fluid_store};
use crate::meshing::SectionMesher;
use crate::player::validate_admit_player;
use crate::world::{
    HabitatKind, WorldGenerationSeed, generate_natural_world_start, validate_generate_natural_chunk,
};

#[test]
fn natural_water_mesh_tracks_finite_volume_and_render_origin() {
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let mesher = SectionMesher::new(&registries, &textures);
    let seed = WorldGenerationSeed::new(1);
    let (mut state, spawn) =
        generate_natural_world_start(&registries, seed, Some(HabitatKind::DampGrove)).unwrap();
    let center = ChunkCoord::containing(spawn);
    for dx in -2..=2 {
        for dz in -2..=2 {
            let chunk = ChunkCoord::new(center.x() + dx, center.z() + dz);
            if state.world().get_chunk(chunk).is_none() {
                validate_generate_natural_chunk(
                    &registries,
                    &state,
                    seed,
                    chunk,
                    BLOCK_STATE_STONE,
                )
                .unwrap()
                .commit(&mut state)
                .unwrap();
            }
        }
    }
    let (store, site) = state
        .fluid()
        .spring_soil()
        .map(|(id, soil)| (id, soil.position))
        .min_by_key(|(_, p)| p.x().abs_diff(spawn.x()) + p.z().abs_diff(spawn.z()))
        .expect("damp grove contains water");
    eprintln!(
        "spring relative to spawn: ({}, {}, {})",
        site.x() - spawn.x(),
        site.y() - spawn.y(),
        site.z() - spawn.z()
    );
    let chunk = ChunkCoord::containing(site);
    let y = (site.y() - 1).div_euclid(SECTION_SIDE as i64);
    let capture = |state: &AppState, origin| {
        mesher.mesh_landscape_section(state, chunk, y, origin, SimulationTick::ZERO)
    };
    let mut visual = crate::meshing::LandscapeVisualState::new(
        &registries,
        &state,
        &[chunk],
        SimulationTick::ZERO,
    );
    let before = state.clone();
    let mesh = capture(&state, site);
    assert_eq!(state, before);
    assert!(!mesh.water().is_empty());
    let bare = mesher.mesh_section(state.world(), chunk, y, site);
    let (_, start, _) = super::super::ground::upward_patches(&bare, site)
        .find(|(cell, _, _)| {
            *cell
                == [
                    i128::from(site.x()),
                    i128::from(site.y()),
                    i128::from(site.z()),
                ]
        })
        .expect("spring rests on a natural patch");
    assert_eq!(
        &mesh.opaque().vertices()[start..start + 8],
        &bare.opaque().vertices()[start..start + 8]
    );
    let basin = mesh.opaque().vertices()[start + 8].position();
    assert!(basin[1] <= bare.opaque().vertices()[start + 8].position()[1]);
    let vertices = mesh.water().vertices();
    let level = vertices[0].position()[1];
    assert!(vertices.iter().all(|v| v.position()[1] == level));
    assert!(
        vertices
            .iter()
            .all(|v| v.position().iter().all(|p| p.is_finite()))
    );
    let rebased = capture(
        &state,
        VoxelCoord::new(site.x() + 16, site.y() - 8, site.z() - 16),
    );
    assert_eq!(mesh.water().indices(), rebased.water().indices());
    for (a, b) in vertices.iter().zip(rebased.water().vertices()) {
        for (i, shift) in [16.0, -8.0, -16.0].into_iter().enumerate() {
            assert!((a.position()[i] - b.position()[i] - shift).abs() < 0.0001);
        }
    }
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, site);
    let standing = state.fluid().get_store(store).unwrap().stored_volume();
    let vessel = add_fluid_store(&mut state, standing).unwrap();
    validate_place_fluid_store(&state, vessel, site)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    // A new non-spring vessel is model custody, not terrain geometry.
    assert!(!visual.refresh(&registries, &state, &[chunk], SimulationTick::ZERO));
    let half = Volume::from_microliters(standing.microliters() / 2);
    let _ = validate_transfer_fluid_between_local_stores(&registries, &state, store, vessel, half)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(visual.refresh(&registries, &state, &[chunk], SimulationTick::ZERO));
    assert!(!visual.refresh(&registries, &state, &[chunk], SimulationTick::ZERO));
    let partial = capture(&state, site);
    assert!(!partial.water().is_empty());
    assert!(partial.water().vertices()[0].position()[1] < level);
    let remaining = state.fluid().get_store(store).unwrap().stored_volume();
    let _ =
        validate_transfer_fluid_between_local_stores(&registries, &state, store, vessel, remaining)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert!(visual.refresh(&registries, &state, &[chunk], SimulationTick::ZERO));
    let dry = capture(&state, site);
    assert!(dry.water().is_empty());
    assert_eq!(dry.opaque().vertices()[start + 8].position(), basin);
    let _ =
        validate_transfer_fluid_between_local_stores(&registries, &state, vessel, store, standing)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert!(visual.refresh(&registries, &state, &[chunk], SimulationTick::ZERO));
    assert_eq!(capture(&state, site).water(), mesh.water());
}

#[test]
fn clipped_water_volume_is_monotonic_and_exact_on_a_flat_patch() {
    let triangle = [[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]];
    let patch = [triangle; 8];
    assert_eq!(volume_at(&patch, 0.0), 0.0);
    assert!((volume_at(&patch, 0.25) - 1.0).abs() < 0.00001);
    let sloped = [[[0.0, 0.0, 0.0], [0.0, 1.0, 1.0], [1.0, 1.0, 0.0]]; 8];
    assert!((volume_at(&sloped, 0.5) - 1.0 / 6.0).abs() < 0.00001);
    assert!(volume_at(&sloped, 0.8) > volume_at(&sloped, 0.5));
}
