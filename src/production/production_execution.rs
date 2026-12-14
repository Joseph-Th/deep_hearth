//! Routes production start admission and in-flight completion through canonical execution paths.

mod completion;
mod start;

pub use completion::{
    ProcessCompletion, ProcessOutputLanding, ProcessParcelLanding, ProductionAvailabilityChange,
};
pub use start::{
    ProcessOutputRoute, StartPlayerProcessError, StartProcessCommitError, StartProcessError,
    ValidatedStartProcess, validate_start_player_process, validate_start_player_process_routed,
    validate_start_process, validate_start_process_routed,
};

pub(crate) use completion::{
    CompletionApplication, CompletionCommitError, CompletionPlan, CompletionPlanError,
    apply_completion_plan, current_physical_suspension_reason, decide_due_completions,
    find_availability_change, plan_player_death_suspension, resumed_jobs_completing_next_tick,
};
pub(super) use start::validate_start_retained_order_process;
pub(crate) use start::{validate_start_manual_process, validate_start_manual_process_routed};

#[cfg(test)]
#[path = "production_execution_tests.rs"]
mod tests;
