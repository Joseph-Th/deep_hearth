//! Greedy and shaped terrain highlight geometry contracts.
use super::*;

fn quad(points: [P; 4]) -> [SurfaceVertex; 4] {
    points.map(|p| SurfaceVertex::new(p, [0.0; 2], [1.0, 0.0], [0.0, 1.0, 0.0], 1.0, 0, [1.0; 4]))
}

#[test]
fn greedy_faces_highlight_only_the_selected_cell_and_reject_other_faces() {
    let verts = quad([
        [0.0, 3.0, 0.0],
        [0.0, 3.0, 4.0],
        [5.0, 3.0, 4.0],
        [5.0, 3.0, 0.0],
    ]);
    let corners = face_corners(&verts, [2.0, 2.0, 1.0], CubeFace::Top).unwrap();
    let mesh = corner_marks(corners, None, CubeFace::Top);
    assert_eq!(mesh.indices().len(), 48);
    for v in mesh.vertices() {
        let [x, y, z] = v.position();
        assert!((2.0..=3.0).contains(&x) && (1.0..=2.0).contains(&z));
        assert!((y - 3.022).abs() < 0.0001);
    }
    assert!(face_corners(&verts, [2.0, 3.0, 1.0], CubeFace::Bottom).is_none());
    assert!(face_corners(&verts, [5.0, 2.0, 1.0], CubeFace::Top).is_none());
}
