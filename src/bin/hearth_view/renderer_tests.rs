//! Retention preserves ordered drawables and their actual buffer allocations.

use super::*;

fn placed(mesh: Arc<SectionMesh>) -> Placed {
    Placed {
        min: [0.0; 3],
        max: [1.0; 3],
        mesh,
    }
}

#[test]
fn drawable_reconciliation_reuses_ordered_allocations_and_evicts_removed_ones() {
    let a = Arc::new(SectionMesh::default());
    let b = Arc::new(SectionMesh::default());
    let c = Arc::new(SectionMesh::default());
    let d = Arc::new(SectionMesh::default());
    let old = [
        placed(a.clone()),
        placed(b.clone()),
        placed(c.clone()),
        placed(a.clone()),
    ];
    let mut created = 0;
    let mut build = |p: &Placed| {
        created += 1;
        Drawable {
            source: p.mesh.clone(),
            min: [created as f32; 3],
            max: p.max,
            opaque: None,
            cutout: None,
            water: None,
        }
    };
    let previous = reconcile_drawables(Vec::new(), &old, &mut build);
    let current = [
        placed(c.clone()),
        placed(a.clone()),
        placed(d.clone()),
        placed(a.clone()),
    ];
    let result = reconcile_drawables(previous, &current, &mut build);
    assert_eq!(created, 5);
    assert!(
        result
            .iter()
            .zip(&current)
            .all(|(drawable, p)| Arc::ptr_eq(&drawable.source, &p.mesh))
    );
    assert_eq!(result[0].min, [3.0; 3]);
    assert_eq!(result[2].min, [5.0; 3]);
    assert_ne!(result[1].min, result[3].min);
    assert_eq!(
        Arc::strong_count(&b),
        2,
        "removed drawable released its source"
    );
}

#[test]
#[ignore = "requires a usable desktop GPU adapter"]
fn retained_models_keep_real_gpu_buffers_across_reordering() {
    let scene = Scene::generate(&crate::args::Options {
        seed: 1837596006,
        radius: 1,
        ..Default::default()
    })
    .unwrap();
    let instance = crate::capture::instance();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        apply_limit_buckets: false,
    }))
    .expect("GPU adapter");
    let (device, _) = crate::capture::request_device(&adapter).unwrap();
    let sources: Vec<_> = scene
        .models
        .iter()
        .filter(|p| !p.mesh.opaque().is_empty())
        .take(3)
        .map(|p| p.mesh.clone())
        .collect();
    assert_eq!(sources.len(), 3);
    let initial: Vec<_> = sources.iter().cloned().map(placed).collect();
    let old = drawables(&device, &initial);
    let first_vertex = old[0].opaque.as_ref().unwrap().vertex.clone();
    let first_index = old[0].opaque.as_ref().unwrap().index.clone();
    let replaced_vertex = old[1].opaque.as_ref().unwrap().vertex.clone();
    let replaced_index = old[1].opaque.as_ref().unwrap().index.clone();
    let last_vertex = old[2].opaque.as_ref().unwrap().vertex.clone();
    let replacement = Arc::new((*sources[1]).clone());
    let next = [
        placed(sources[2].clone()),
        placed(replacement),
        placed(sources[0].clone()),
    ];
    let updated = reconcile_drawables(old, &next, |p| drawable(&device, p));
    assert_eq!(updated[2].opaque.as_ref().unwrap().vertex, first_vertex);
    assert_eq!(updated[2].opaque.as_ref().unwrap().index, first_index);
    assert_eq!(updated[0].opaque.as_ref().unwrap().vertex, last_vertex);
    assert_ne!(updated[1].opaque.as_ref().unwrap().vertex, replaced_vertex);
    assert_ne!(updated[1].opaque.as_ref().unwrap().index, replaced_index);
}
