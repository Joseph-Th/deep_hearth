//! Player-facing diagnostics for exact powered ore processing.

use super::*;
use deep_hearth::core::quantity::Mass;

#[test]
fn screening_partition_blocker_uses_player_mass_units_and_preserves_ratio() {
    let error = PlayerPoweredOreOptionError::Screening(ScreeningResolutionError::Batch(
        ScreeningBatchError::UnrepresentableClassMass {
            mass: Mass::from_milligrams(99_999),
            undersize_weight: 1,
            total_weight: 2,
        },
    ));
    assert_eq!(
        batch_blocker(error),
        "99.999 g cannot be split exactly at milligram precision (fine fraction 1/2); choose a representable amount or omit grams to use the listed maximum"
    );
}
