//! Exclusive ownership of the local player's attention across labor and direct consumption.

mod attention;
mod cancellation;
mod definitions;
mod lifecycle;
mod power_execution;
mod power_physics;
mod power_projection;
mod prospecting_projection;
mod sleep;
mod state;
mod validation;
mod work;
mod work_resources;

pub use cancellation::{PlayerWorkCancellationError, cancel_player_work, player_work_can_cancel};
pub use definitions::{
    LaborRegistry, ManualPowerDefinition, ManualPowerMethodId, ProspectingDefinition,
    ProspectingEquipmentProfile, ProspectingMethodId, ProspectingSpatialResolution,
    StructuralConstructionDefinition, StructuralConstructionMethodId, SurfaceGatheringDefinition,
    SurfaceGatheringMethodId,
};
pub use lifecycle::{PlayerWorkCommitError, PlayerWorkStartError};
pub use power_execution::{
    ManualPowerCommitError, ManualPowerError, ManualPowerOutcome, ManualPowerRequest,
    ValidatedManualPowerStart, validate_start_manual_power,
};
pub use power_projection::{
    ManualPowerDestinationTargetAssessment, ManualPowerDestinationTargetBlocker,
    ManualPowerDestinationTargetProjection, ManualPowerDestinationTargetRequest,
    ManualPowerEnergyEnvelope, ManualPowerEnergyEnvelopeRequest, ManualPowerFillAssessment,
    ManualPowerProjection, ManualPowerProjectionError, assess_manual_power_destination_target,
    assess_manual_power_energy_envelope, assess_manual_power_fill, project_manual_power,
};
pub use prospecting_projection::{
    ProspectingWorkProjection, ProspectingWorkProjectionError, project_prospecting_work,
};
pub use sleep::{
    MAX_SLEEP_TICKS, SleepError, SleepSurface, SleepWork, ValidatedSleepStart,
    local_sleep_platform, local_sleep_surface, validate_start_player_sleep, wake_player,
};
pub use state::PlayerWorkState;
pub use validation::PlayerWorkValidationError;
pub use work::{
    BlockExcavationOutputCustody, BlockExcavationWork, DrinkingWork, EatingWork,
    EquipmentMaintenanceWork, ManualPowerWork, PlayerWork, ProspectingWork,
    StorageEnclosureDismantlingWork, StructuralConstructionWork, StructuralDismantlingWork,
    SurfaceGatheringWork, TreeFellingWork,
};
pub use work_resources::PlayerWorkResourceBudget;

pub(crate) use attention::{
    PlayerAttentionConflict, PlayerAttentionError, ValidatedPlayerAttention,
    ValidatedPlayerAttentionHold, validate_player_attention,
};
pub(crate) use definitions::ProspectingRegionError;
pub(crate) use lifecycle::{
    PlayerWorkTickError, ValidatedPlayerWorkStart, apply_player_work_tick,
    decide_manual_production_player_work_start, decide_player_work_control_tick,
    decide_player_work_tick, player_work_exertion, validate_player_work_start,
    validate_player_work_start_control_rate,
};
pub(crate) use power_execution::{
    ManualPowerInterruptionPlan, apply_manual_power_interruption, apply_manual_power_tick,
    decide_manual_power_interruption, decide_manual_power_tick,
};
pub(crate) use power_projection::project_manual_power_configuration;
pub(crate) use validation::validate_loaded_player_work;
pub(crate) use work_resources::{
    PlayerWorkResourceBudgetError, calculate_player_work_resource_budget,
};
