//! Fail-closed checks for observable canonical tick outcomes.

use deep_hearth::labor::PlayerWork;
use deep_hearth::mining::MiningJobId;
use deep_hearth::production::ProductionJobId;
use deep_hearth::simulation::TickOutcome;
use deep_hearth::structural::StructuralElementId;
use deep_hearth::surface::SurfaceResourceId;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct TickEventAllowance<'a> {
    pub(super) production_jobs: &'a [ProductionJobId],
    pub(super) production_availability_changes: bool,
    pub(super) mining_jobs: &'a [MiningJobId],
    pub(super) surface_resources: &'a [SurfaceResourceId],
    pub(super) manual_power: bool,
    pub(super) equipment_maintenance: bool,
    pub(super) storage_enclosure_dismantling: bool,
    pub(super) structural_construction: Option<StructuralElementId>,
    pub(super) structural_dismantling: Option<StructuralElementId>,
    pub(super) field_prospecting: bool,
    pub(super) direct_consumption: Option<PlayerWork>,
}

/// Rejects every observable work event except those a stepper explicitly expects.
///
/// Keep the complete current TickOutcome work surface here so simulation changes have one harness
/// observation boundary to audit instead of many independent field lists.
pub(super) fn assert_tick_events_within(
    outcome: &TickOutcome,
    allowance: TickEventAllowance<'_>,
    context: &str,
) {
    let recognized_event_categories = [
        outcome.released_player_work().is_some(),
        !outcome.production_availability_changes().is_empty(),
        !outcome.production_completions().is_empty(),
        outcome.mining_output().is_some(),
        outcome.surface_gathering().is_some(),
        outcome.manual_power().is_some(),
        outcome.equipment_maintenance().is_some(),
        outcome.storage_enclosure_dismantling().is_some(),
        outcome.structural_construction().is_some(),
        outcome.structural_dismantling().is_some(),
        outcome.field_prospecting().is_some(),
        outcome.kobold_scout().is_some(),
    ]
    .into_iter()
    .filter(|present| *present)
    .count();
    assert_eq!(
        recognized_event_categories,
        outcome.discrete_event_category_count(),
        "gameplay harness {context} tick observer is stale relative to the runtime event surface"
    );
    assert_production_events_within(outcome, allowance, context);
    assert_player_work_events_within(outcome, allowance, context);
}

fn assert_production_events_within(
    outcome: &TickOutcome,
    allowance: TickEventAllowance<'_>,
    context: &str,
) {
    if allowance.production_jobs.is_empty() {
        assert!(
            outcome.production_availability_changes().is_empty(),
            "gameplay harness {context} crossed a production availability change"
        );
        assert!(
            outcome.production_completions().is_empty(),
            "gameplay harness {context} crossed a production completion"
        );
        return;
    }

    if allowance.production_availability_changes {
        assert!(
            outcome
                .production_availability_changes()
                .iter()
                .all(|change| allowance.production_jobs.contains(&change.job())),
            "gameplay harness {context} crossed an unrelated production availability change"
        );
    } else {
        assert!(
            outcome.production_availability_changes().is_empty(),
            "gameplay harness {context} crossed a production availability change"
        );
    }
    assert!(
        outcome
            .production_completions()
            .iter()
            .all(|completion| allowance.production_jobs.contains(&completion.job())),
        "gameplay harness {context} crossed an unrelated production completion"
    );
}

fn assert_player_work_events_within(
    outcome: &TickOutcome,
    allowance: TickEventAllowance<'_>,
    context: &str,
) {
    assert!(
        outcome
            .released_player_work()
            .is_none_or(|work| match work {
                PlayerWork::ManualProduction { job } => allowance.production_jobs.contains(&job),
                PlayerWork::Mining { job } => allowance.mining_jobs.contains(&job),
                PlayerWork::SurfaceGathering { work } =>
                    allowance.surface_resources.contains(&work.resource()),
                PlayerWork::ManualPower { .. } => allowance.manual_power,
                PlayerWork::Prospecting { .. } => allowance.field_prospecting,
                PlayerWork::EquipmentMaintenance { .. } => allowance.equipment_maintenance,
                PlayerWork::StorageEnclosureDismantling { .. } =>
                    allowance.storage_enclosure_dismantling,
                PlayerWork::StructuralConstruction { work } =>
                    allowance.structural_construction == Some(work.element()),
                PlayerWork::StructuralDismantling { work } =>
                    allowance.structural_dismantling == Some(work.element()),
                PlayerWork::Eating { .. } | PlayerWork::Drinking { .. } =>
                    allowance.direct_consumption == Some(work),
                PlayerWork::TreeFelling { .. }
                | PlayerWork::BlockExcavation { .. }
                | PlayerWork::Sleeping { .. } => false,
            }),
        "gameplay harness {context} crossed an unrelated player-work release"
    );
    assert!(
        outcome
            .mining_output()
            .is_none_or(|output| allowance.mining_jobs.contains(&output.job())),
        "gameplay harness {context} crossed an unrelated mining completion"
    );
    assert!(
        outcome
            .surface_gathering()
            .is_none_or(|gathered| allowance.surface_resources.contains(&gathered.resource())),
        "gameplay harness {context} crossed an unrelated surface-gathering completion"
    );
    assert!(
        allowance.manual_power || outcome.manual_power().is_none(),
        "gameplay harness {context} crossed unrelated manual-power work"
    );
    assert!(
        allowance.equipment_maintenance || outcome.equipment_maintenance().is_none(),
        "gameplay harness {context} crossed unrelated equipment-maintenance work"
    );
    assert!(
        allowance.storage_enclosure_dismantling
            || outcome.storage_enclosure_dismantling().is_none(),
        "gameplay harness {context} crossed unrelated storage-dismantling work"
    );
    assert!(
        outcome
            .structural_construction()
            .is_none_or(|element| allowance.structural_construction == Some(element)),
        "gameplay harness {context} crossed unrelated structural-construction work"
    );
    assert!(
        outcome
            .structural_dismantling()
            .is_none_or(|completed| allowance.structural_dismantling == Some(completed.element())),
        "gameplay harness {context} crossed unrelated structural-dismantling work"
    );
    assert!(
        allowance.field_prospecting || outcome.field_prospecting().is_none(),
        "gameplay harness {context} crossed unrelated field-prospecting work"
    );
}
