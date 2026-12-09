//! Cover geometry classifications at exact body-footprint boundaries.

use super::*;

#[test]
fn panel_relation_distinguishes_full_partial_low_and_outside_cover() {
    let footprint = PlayerOverheadCoverFootprint {
        min_x: -2,
        max_x: -2,
        min_z: 3,
        max_z: 3,
        minimum_y: -4,
    };
    for (position, expected) in [
        (
            VoxelCoord::new(-2, -4, 3),
            PlayerPanelCoverRelation::EntireFootprint,
        ),
        (
            VoxelCoord::new(-2, -3, 3),
            PlayerPanelCoverRelation::EntireFootprint,
        ),
        (
            VoxelCoord::new(-2, -5, 3),
            PlayerPanelCoverRelation::BelowClearance,
        ),
        (
            VoxelCoord::new(-1, -4, 3),
            PlayerPanelCoverRelation::OutsideFootprint,
        ),
    ] {
        assert_eq!(footprint.panel_relation(position), expected);
    }
    let straddling = PlayerOverheadCoverFootprint {
        max_x: -1,
        ..footprint
    };
    for x in [-2, -1] {
        assert_eq!(
            straddling.panel_relation(VoxelCoord::new(x, -4, 3)),
            PlayerPanelCoverRelation::Partial
        );
    }
}
