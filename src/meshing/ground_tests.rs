//! Cosmetic woodland floor contracts.

use super::*;

fn soil_patch(moisture: f32, light: f32) -> [SurfaceVertex; 9] {
    let points = [
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.5],
        [0.5, 0.0, 1.0],
        [1.0, 0.0, 0.5],
        [0.5, 0.0, 0.0],
        [0.5, 0.0, 0.5],
    ];
    points.map(|p| {
        SurfaceVertex::new(
            p,
            [1.0, moisture],
            [light, 0.0],
            [0.0, 1.0, 0.0],
            1.0,
            0,
            [1.0; 4],
        )
        .with_blend(1, 0.0)
    })
}

fn scattered(face: &[SurfaceVertex], season: Season, shade: u8) -> SurfaceMesh {
    let mut mesh = SurfaceMesh::default();
    for x in 0..16 {
        for z in 0..16 {
            scatter_face(&mut mesh, face, [x, 0, z], season, shade, Wind::default());
        }
    }
    mesh
}

fn fern_vertices(mesh: &SurfaceMesh) -> usize {
    mesh.vertices()
        .iter()
        .filter(|v| {
            let [r, g, b, _] = v.tint();
            (g * 0.055 - r * 0.21).abs() < 0.00001 && (b * 0.055 - r * 0.085).abs() < 0.00001
        })
        .count()
}

fn litter_vertices(mesh: &SurfaceMesh) -> usize {
    mesh.vertices()
        .iter()
        .filter(|v| {
            let [r, g, b, _] = v.tint();
            (g - r * 0.58).abs() < 0.00001 && (b - r * 0.26).abs() < 0.00001
        })
        .count()
}

#[test]
fn shade_and_season_change_understory_without_inventing_food() {
    let patch = soil_patch(0.9, 1.0);
    let open = scattered(&patch, Season::Summer, 0);
    let shaded = scattered(&patch, Season::Summer, 8);
    let winter = scattered(&patch, Season::Winter, 8);
    assert_eq!(fern_vertices(&open), 0);
    assert_eq!(litter_vertices(&open), 0);
    assert!(fern_vertices(&shaded) > 0);
    assert!(litter_vertices(&shaded) > 0);
    assert_eq!(fern_vertices(&winter), 0);
    assert!(litter_vertices(&winter) > 0);
    assert_eq!(shaded, scattered(&patch, Season::Summer, 8));
    assert!(scattered(&soil_patch(0.9, 0.3), Season::Summer, 8).is_empty());
    for v in shaded.vertices() {
        assert_eq!(v.texture_key(), u32::MAX);
        assert!(v.position().into_iter().all(f32::is_finite));
        assert!((-0.5..=1.5).contains(&v.position()[0]));
        assert!((-0.5..=1.5).contains(&v.position()[2]));
    }
}
