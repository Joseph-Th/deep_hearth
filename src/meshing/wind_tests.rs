//! Wind encoding and flexibility contracts.

use super::*;

#[test]
fn encoding_keeps_front_identity_separate_from_root_compliance() {
    for (condition, start) in [(WindCondition::Breeze, 2), (WindCondition::Gusting, 6)] {
        for (i, direction) in [
            WindDirection::East,
            WindDirection::West,
            WindDirection::North,
            WindDirection::South,
        ]
        .into_iter()
        .enumerate()
        {
            let wind = Wind::from_conditions(condition, Some(direction));
            let code = (start + i) as f32;
            assert_eq!(wind.marker(0.0), -code);
            assert_eq!(wind.marker(1.0), -code - 0.5);
            assert_eq!((-wind.marker(0.35)).floor(), code);
        }
    }
    assert_eq!(Wind::default().marker(1.0), -1.5);
}
