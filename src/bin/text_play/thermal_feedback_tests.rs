//! Adapter tests for typed finite-energy blockers and recovery guidance.

use super::super::Session;
use super::*;

#[test]
fn sink_feedback_distinguishes_temporary_heat_from_impossible_capacity() {
    let mut session = Session::new(24318).unwrap();
    for command in [
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "e 20",
        "wait 10",
        "gather 1 1000",
        "wait finish",
        "build-heat 17",
    ] {
        session
            .command(command)
            .unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    let sink = stores(&session.registries, &session.state)[0];
    let snapshot = || {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &session.registries,
            &session.state,
        ))
        .unwrap()
    };
    let before = snapshot();
    let mj = |value: u128| Energy::from_nanojoules(value * 1_000_000_000_000_000);
    // These are typed owner-rejection examples for the display layer, not
    // injected energy or claims about the current empty store's state.
    let message = |stored, requested| {
        batch_blocker(
            &session.registries,
            &session.state,
            sink,
            PlayerThermalBatchError::Cooling(SensibleCoolingResolutionError::EnergySink(
                EnergySinkError::InsufficientCapacity {
                    store: sink,
                    stored,
                    requested,
                    capacity: mj(6),
                },
            )),
        )
    };
    let temporary = message(mj(5), mj(2));
    assert!(
        temporary.contains("5.000 MJ before completion / 6.000 MJ capacity"),
        "{temporary}"
    );
    assert!(temporary.contains("batch releases 2.000 MJ"), "{temporary}");
    assert!(
        temporary.contains(&format!("wait empty {}", sink.value())),
        "{temporary}"
    );
    let impossible = message(Energy::ZERO, mj(7));
    assert!(
        impossible.contains("Even an empty sink cannot accept this batch"),
        "{impossible}"
    );
    assert!(!impossible.contains("wait empty"), "{impossible}");
    assert_eq!(snapshot(), before);
}
