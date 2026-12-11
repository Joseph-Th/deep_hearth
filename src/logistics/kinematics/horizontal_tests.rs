//! Exact wall-face contact must be symmetric along X/Z and both signs, with no tunneling.

use super::*;
use crate::content::build_registries;

#[test]
fn centered_partial_prism_clips_both_axes_and_allows_clear_side_passage() {
    use crate::spatial::VerticalVelocity;
    let registries = build_registries();
    let locomotion = registries.survival().physiology().locomotion();
    let body = PlayerBodyState::centered_on_voxel_floor(VoxelCoord::new(0, 0, 0)).unwrap();
    let (lower, upper) = body_horizontal_extents(locomotion).unwrap();
    let shape = CellFootprint {
        x: (472_613_872, 527_386_128),
        z: (472_613_872, 527_386_128),
    };
    for axis in [HorizontalAxis::X, HorizontalAxis::Z] {
        for (sign, cell) in [(1_i64, 1_i64), (-1, -1)] {
            let obstacle = match axis {
                HorizontalAxis::X => VoxelCoord::new(cell, 0, 0),
                HorizontalAxis::Z => VoxelCoord::new(0, 0, cell),
            };
            let footprint = |at| (at == obstacle).then_some(shape);
            let proposed = 500_000_000 + sign * 3 * NANOMETERS_PER_VOXEL;
            let expected = cell * NANOMETERS_PER_VOXEL
                + if sign > 0 {
                    shape.x.0 - upper
                } else {
                    shape.x.1 + lower
                };
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, proposed, axis, &footprint),
                Ok((expected, true))
            );
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, expected, axis, &footprint),
                Ok((expected, true))
            );
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, expected - sign, axis, &footprint),
                Ok((expected - sign, false))
            );
            let offset = shape.x.0 - upper;
            let foot = match axis {
                HorizontalAxis::X => WorldPoint::new(500_000_000, 0, offset),
                HorizontalAxis::Z => WorldPoint::new(offset, 0, 500_000_000),
            };
            let bypass = body.with_motion(
                foot,
                HorizontalVelocity::ZERO,
                VerticalVelocity::ZERO,
                body.stance(),
            );
            assert_eq!(
                sweep_horizontal_axis(bypass, locomotion, proposed, axis, &footprint),
                Ok((proposed, false))
            );
        }
    }
}

#[test]
fn checked_horizontal_sweep_stops_at_the_first_wall_on_every_cardinal_axis() {
    let registries = build_registries();
    let locomotion = registries.survival().physiology().locomotion();
    let body = PlayerBodyState::centered_on_voxel_floor(VoxelCoord::new(0, 0, 0)).unwrap();
    let (lower, upper) = body_horizontal_extents(locomotion).unwrap();
    let origin = body.foot_position();
    for axis in [HorizontalAxis::X, HorizontalAxis::Z] {
        let current = match axis {
            HorizontalAxis::X => origin.x_nanometers(),
            HorizontalAxis::Z => origin.z_nanometers(),
        };
        for (sign, wall_cell) in [(1_i64, 2_i64), (-1, -2)] {
            let proposed = current + sign * 4 * NANOMETERS_PER_VOXEL;
            let wall = |voxel: VoxelCoord| {
                (voxel.y() == 0
                    && match axis {
                        HorizontalAxis::X => voxel.x() == wall_cell && voxel.z() == 0,
                        HorizontalAxis::Z => voxel.z() == wall_cell && voxel.x() == 0,
                    })
                .then_some(CellFootprint::FULL)
            };
            let (resolved, collided) =
                sweep_horizontal_axis(body, locomotion, proposed, axis, &wall).unwrap();
            assert!(collided, "sweep missed the first wall on the {sign} axis");
            let expected = if sign > 0 {
                wall_cell * NANOMETERS_PER_VOXEL - upper
            } else {
                (wall_cell + 1) * NANOMETERS_PER_VOXEL + lower
            };
            assert_eq!(
                resolved, expected,
                "body must stop flush with the contacted face"
            );
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, expected, axis, &wall).unwrap(),
                (expected, true),
                "an exact-face arrival must report contact immediately"
            );
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, expected - sign, axis, &wall).unwrap(),
                (expected - sign, false),
                "a body still one nanometer clear must not collide"
            );
            assert_eq!(
                sweep_horizontal_axis(body, locomotion, proposed, axis, &|_| None).unwrap(),
                (proposed, false),
                "open space must not clip motion"
            );
        }
    }
}
