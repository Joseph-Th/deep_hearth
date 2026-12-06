//! Construction messages must agree with the resolved structural lifecycle.

use super::{StructuralLifecycle, construction_status};

#[test]
fn short_structural_stack_reports_exact_grams_and_remedy() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::inventory::MaterialStackProjectionError;
    use deep_hearth::simulation::SecondaryActionOutcome;
    use deep_hearth::structural::PlayerGroundedStructuralConstructionError;

    let outcome = SecondaryActionOutcome::StructuralPlacementRejected(
        PlayerGroundedStructuralConstructionError::Stack(
            MaterialStackProjectionError::MassExceedsStack {
                requested: Mass::from_milligrams(3_250_000),
                available: Mass::from_milligrams(61_013),
            },
        ),
    );
    let message = super::secondary(&deep_hearth::build_registries(), &outcome);
    assert!(message.contains("Placement requires 3250 g; selected stack contains 61.013 g"));
    assert!(message.contains("Gather more material"));
}

#[test]
fn completed_construction_never_claims_failed_or_unactivated_members_are_load_bearing() {
    let active = construction_status(Some(StructuralLifecycle::Active));
    assert!(active.contains("now load-bearing"));

    let failed = construction_status(Some(StructuralLifecycle::Failed));
    assert!(failed.contains("failed under structural load"));
    assert!(failed.contains("recover"));

    let planned = construction_status(Some(StructuralLifecycle::Planned));
    assert!(planned.contains("remains planned"));

    for absent_or_unusable in [
        Some(StructuralLifecycle::Failed),
        Some(StructuralLifecycle::Planned),
        None,
    ] {
        assert!(
            !construction_status(absent_or_unusable).contains("now load-bearing"),
            "only an active member can be reported as load-bearing"
        );
    }
}
