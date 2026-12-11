//! Exact upright ray boundaries and finite reach.
use super::*;

#[test]
fn exact_face_and_reach_at_negative_coordinates() {
    let cell = VoxelCoord::new(-2, -1, -1);
    let offsets = (464_644_660, 535_355_339);
    let face = -2 * NANOMETERS_PER_VOXEL + offsets.1;
    let origin = WorldPoint::new(face + 500_000_000, -500_000_000, -500_000_000);
    let west = ViewDirection::new(-1_000_000, 0, 0).unwrap();
    assert!(
        UprightRay::new(origin, west, 499_999_999)
            .hit(cell, [offsets; 2])
            .is_none()
    );
    assert_eq!(
        UprightRay::new(origin, west, 500_000_000)
            .hit(cell, [offsets; 2])
            .unwrap()
            .face,
        Some(CubeFace::East)
    );
    let north_edge = WorldPoint::new(
        origin.x_nanometers(),
        origin.y_nanometers(),
        -NANOMETERS_PER_VOXEL + offsets.0,
    );
    assert!(
        UprightRay::new(north_edge, west, 500_000_000)
            .hit(cell, [offsets; 2])
            .is_some()
    );
    let outside = WorldPoint::new(
        north_edge.x_nanometers(),
        north_edge.y_nanometers(),
        north_edge.z_nanometers() - 1,
    );
    assert!(
        UprightRay::new(outside, west, 500_000_000)
            .hit(cell, [offsets; 2])
            .is_none()
    );
    let top = WorldPoint::new(-1_500_000_000, 500_000_000, -500_000_000);
    let down = ViewDirection::new(0, -1_000_000, 0).unwrap();
    assert_eq!(
        UprightRay::new(top, down, 500_000_000)
            .hit(cell, [offsets; 2])
            .unwrap()
            .face,
        Some(CubeFace::Top)
    );
}
