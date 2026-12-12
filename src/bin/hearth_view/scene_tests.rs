//! Viewer startup and physical mesh extent contracts.

use super::*;

#[test]
fn preview_uses_the_natural_start_and_bounds_every_rendered_tree_vertex() {
    let options = Options {
        seed: 4_909_227_005_684_505_656,
        radius: 1,
        ..Options::default()
    };
    let registries = build_registries();
    let (initial, spawn) =
        generate_natural_world_start(&registries, WorldGenerationSeed::new(options.seed), None)
            .unwrap();
    let scene = Scene::generate(&options).unwrap();
    assert_eq!(scene.origin, spawn);
    let chunk = ChunkCoord::containing(spawn);
    assert_eq!(
        scene.state.world().get_chunk(chunk),
        initial.world().get_chunk(chunk)
    );
    assert!(scene.state.logistics().player().is_none());
    assert_eq!(
        scene.spawn_eye()[1],
        registries
            .survival()
            .physiology()
            .locomotion()
            .standing_eye_height()
            .micrometers() as f32
            / 1_000_000.0
    );
    assert!(!scene.trees.is_empty());
    for placed in &scene.trees {
        let vertices = placed
            .mesh
            .opaque()
            .vertices()
            .iter()
            .chain(placed.mesh.cutout().vertices());
        for vertex in vertices.clone() {
            let position = vertex.position();
            for (axis, coordinate) in position.into_iter().enumerate() {
                assert!((placed.min[axis]..=placed.max[axis]).contains(&coordinate));
            }
        }
        for axis in 0..3 {
            assert!(
                vertices
                    .clone()
                    .any(|vertex| vertex.position()[axis] == placed.min[axis])
            );
            assert!(
                vertices
                    .clone()
                    .any(|vertex| vertex.position()[axis] == placed.max[axis])
            );
        }
    }
}

#[test]
fn saved_preview_keeps_the_validated_state_and_saved_clock() {
    use deep_hearth::persistence::SaveEnvelope;
    use deep_hearth::player::validate_admit_player;
    let registries = build_registries();
    let (mut state, spawn) =
        generate_natural_world_start(&registries, WorldGenerationSeed::new(1), None).unwrap();
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let path = std::env::temp_dir().join(format!("deep-hearth-preview-{}.sav", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let options = Options {
        load: Some(path.clone()),
        radius: 1,
        ..Options::default()
    };
    let preview = Scene::generate(&options);
    let persisted = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let preview = preview.unwrap();
    assert_eq!(preview.origin, spawn);
    assert_eq!(preview.tick, state.tick());
    assert_eq!(
        serde_json::to_vec(&SaveEnvelope::new(&registries, &preview.state)).unwrap(),
        bytes
    );
    assert_eq!(bytes, persisted);
    assert_eq!(preview.chunks.len(), state.world().chunks().count());
    let override_options = Options {
        hour: Some(12.0),
        ..options
    };
    assert_ne!(
        preview_tick(&registries, &state, &override_options),
        state.tick()
    );
}

#[test]
fn studio_renders_generated_landscape_and_catalog_without_spawning_samples() {
    let options = Options {
        gallery: Some(deep_hearth::meshing::ModelGallery::Kobolds),
        ..Options::default()
    };
    let scene = Scene::generate(&options).unwrap();
    assert_eq!(scene.chunks.len(), 25);
    assert!(!scene.terrain.is_empty());
    assert!(!scene.trees.is_empty());
    assert_eq!(scene.models.len(), 5);
    assert!(scene.state.logistics().player().is_none());
    let (low, high) = studio_ground(&scene.state, scene.origin.x(), scene.origin.z()).unwrap();
    assert_eq!(scene.origin.y(), high + 2);
    assert!(scene.origin.y() - low <= 8);
    let stage = scene.models.last().unwrap();
    assert!(stage.min[1] < -8.0 && stage.max[1] > 0.0);
}

#[test]
fn live_window_includes_newly_generated_columns_without_a_chunk_crossing() {
    let mut scene = Scene::generate(&Options {
        seed: 1,
        radius: 2,
        play: true,
        ..Options::default()
    })
    .unwrap();
    let origin = scene.origin;
    let center = ChunkCoord::containing(origin);
    let nearby = ChunkCoord::new(center.x() + 2, center.z());
    let distant = ChunkCoord::new(center.x() + 3, center.z());
    assert!(!scene.chunks.contains(&nearby));
    assert!(!scene.chunks.contains(&distant));
    let seed = WorldGenerationSeed::new(1);
    for chunk in [nearby, distant] {
        generate_chunk(&scene.registries, &mut scene.state, seed, chunk).unwrap();
    }
    assert!(scene.refresh_live().unwrap().landscape);
    assert_eq!(scene.origin, origin);
    assert!(scene.chunks.contains(&nearby));
    assert!(!scene.chunks.contains(&distant));
    assert!(scene.state.world().get_chunk(distant).is_some());
    assert_eq!(scene.chunks, nearby_chunks(&scene.state, origin, 2));
    assert!(!scene.refresh_live().unwrap().landscape);
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn empty_mesh_has_no_render_bounds() {
    assert_eq!(mesh_bounds(&SectionMesh::default()), None);
}
