//! Owns timed material-processing definitions, resolution, durable jobs, and canonical execution.

mod definitions;
mod local_order;
mod order_admission;
mod player_pause;
mod player_view;
mod powered_craft_order;
mod powered_ore_order;
mod production_execution;
mod production_handoff;
mod reaction_order;
mod resolution;
mod resource_contract;
mod single_feed_order;
mod site;
mod state;
#[cfg(test)]
mod test_support;
mod thermal_order;

pub use definitions::{ProcessDefinition, ProcessId, ProductionRegistry};
pub use local_order::{
    ChargeResumeSetting, LocalOrderError, local_charge_resume_settings, set_order_charge_resume,
};
pub(crate) use local_order::{continue_local_production_order, validate_loaded_local_order};
pub(crate) use order_admission::OrderAdmission;
pub(crate) use player_pause::pause_active_manual_production;
pub use player_pause::{
    PlayerProductionResumeError, resume_player_production, validate_player_production_resume,
};
pub use player_view::{PlayerProductionJobProjection, project_player_local_production_jobs};
pub use powered_craft_order::{
    PoweredCraftOrderRequest, cancel_powered_craft_order, powered_craft_order_feed_limit,
    resume_powered_craft_order, start_powered_craft_order, validate_resume_powered_craft_order,
};
pub use powered_ore_order::{
    cancel_powered_ore_order, powered_ore_order_feed_limit, resume_powered_ore_order,
    split_powered_ore_order, start_powered_ore_order, validate_resume_powered_ore_order,
};
pub use production_execution::{
    ProcessCompletion, ProcessOutputLanding, ProcessOutputRoute, ProcessParcelLanding,
    ProductionAvailabilityChange, StartPlayerProcessError, StartProcessCommitError,
    StartProcessError, ValidatedStartProcess, validate_start_player_process,
    validate_start_player_process_routed, validate_start_process, validate_start_process_routed,
};
pub use production_handoff::recurring::{
    assign_recurring_ore_handoff, recurring_ore_handoff_candidate,
};
pub use production_handoff::{
    ProductionHandoff, ProductionHandoffError, ProductionHandoffRequest, ProductionHandoffStatus,
    assign_production_handoff, cancel_production_handoff, production_handoff_candidates,
    resume_production_handoff, validate_assign_production_handoff,
    validate_automatic_production_handoff, validate_resume_production_handoff,
};
pub use reaction_order::{
    ReactionOrder, cancel_reaction_order, reaction_order_feed_limit, resume_reaction_order,
    start_reaction_order, validate_resume_reaction_order,
};
pub use resolution::{
    ProcessInputError, ProcessOutputStream, ProcessOutputStreamId, ProcessResolution,
    ProcessResolutionError,
};
pub use single_feed_order::SingleFeedOrder;
pub use site::ProductionSiteEndpoint;
pub(crate) use site::{
    player_retained_production_anchor, retained_player_anchor, validate_process_start_site,
    validate_retained_job_site,
};
pub use state::{
    ProductionJobId, ProductionJobRecord, ProductionOccupancyRelease, ProductionOutputStream,
    ProductionState, ProductionSuspension, ProductionSuspensionReason, ProductionValidationError,
};
pub use thermal_order::{
    ThermalOrderRequest, cancel_thermal_order, resume_thermal_order, start_thermal_order,
    thermal_order_feed_limit, validate_resume_thermal_order,
};

pub(crate) use production_execution::{
    CompletionApplication, CompletionCommitError, CompletionPlan, CompletionPlanError,
    apply_completion_plan, current_physical_suspension_reason, decide_due_completions,
    find_availability_change, plan_player_death_suspension, resumed_jobs_completing_next_tick,
    validate_start_manual_process, validate_start_manual_process_routed,
};
pub(crate) use resolution::{sum_lot_spec_mass, validate_process_inputs};
pub(crate) use resource_contract::{
    ProcessResourceContractError, ProcessResourceSnapshot, validate_process_resource_contract,
};
pub(crate) use state::{validate_loaded_production, validate_loaded_production_schedule_history};
