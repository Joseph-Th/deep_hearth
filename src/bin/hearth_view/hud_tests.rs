//! HUD compass projection contracts.

use super::*;

#[test]
fn compass_matches_world_axes_and_wraps() {
    for (yaw, expected) in [
        (0.0_f32, 180),
        (90.0, 90),
        (180.0, 0),
        (-90.0, 270),
        (180.1, 0),
        (540.0, 0),
    ] {
        assert_eq!(compass_bearing(yaw.to_radians()), expected);
    }
}
