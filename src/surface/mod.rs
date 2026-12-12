//! Finite loose matter in world space, actor-local observation, and direct player gathering.

mod creation;
mod cultivation;
mod drop_projection;
mod footing;
mod gathering;
mod ground_stockpile_raid;
mod material_drop;
mod observation;
mod pickup;
mod scavenging;
mod shrub;
mod state;

#[cfg(test)]
pub(crate) use creation::insert_surface_resource_for_test;
pub(crate) use creation::{
    SurfaceResourceCreationCommitError, SurfaceResourceCreationError, SurfaceResourceSpec,
    SurfaceResourceSpecError, ValidatedSurfaceResourceCreation, validate_create_surface_resources,
    validate_create_surface_resources_after_tree_felling_at, validate_create_surface_resources_at,
};
pub(crate) use cultivation::{
    ANNUAL_DRY_CROP, ANNUAL_MAX_CROP, ANNUAL_RECOVERY_TICKS, annual_crop_fertility,
    fertility_scaled_crop, is_annual_seed,
};
pub use cultivation::{
    ANNUAL_SEED_MASS, AnnualPlantingError, AnnualPlantingOption, AnnualRecoveryOption,
    plant_annual_crop, player_annual_planting_options, player_annual_recovery_options,
    recover_annual_seed,
};
pub use drop_projection::{PlayerWorldDropProjection, available_player_world_drops};
pub(crate) use footing::{OBSTRUCTING_RESIDUE_COMPACT_DEPTH_UM, exposed_residue_compact_depth_um};
pub use gathering::{
    PlayerSurfaceFoodValue, PlayerSurfaceGatheringOption, SurfaceGatheringCancellationError,
    SurfaceGatheringCommitError, SurfaceGatheringError, SurfaceGatheringOutcome,
    SurfaceGatheringRequest, ValidatedSurfaceGatheringStart,
    active_player_surface_gathering_commodity, assess_affordable_player_gathering_mass,
    assess_player_surface_gathering_option_admission, cancel_player_surface_gathering,
    player_surface_gathering_options, validate_start_player_surface_gathering,
    validate_start_player_surface_gathering_option, validate_start_surface_gathering,
};
pub(crate) use gathering::{
    SurfaceGatheringCancellationPlan, SurfaceGatheringTickError, SurfaceGatheringTickPlan,
    apply_surface_gathering_cancellation, apply_surface_gathering_tick,
    assess_player_surface_gathering_reservation, decide_surface_gathering_cancellation,
    decide_surface_gathering_tick, validate_start_player_surface_gathering_option_control_rate,
};
pub(crate) use ground_stockpile_raid::{
    ScavengedGroundStockpileRequest, scavenge_unenclosed_ground_stockpile_material,
};
pub use material_drop::{
    PlayerMaterialDropCommitError, PlayerMaterialDropError, PlayerMaterialDropOutcome,
    ValidatedPlayerMaterialDrop, validate_drop_player_material, validate_drop_player_stack,
};
pub use observation::{
    AdjacentSurfaceResource, SurfaceResourceLandmark, available_adjacent_surface_resources,
    available_visible_dormant_shrub_landmarks, available_visible_surface_landmarks,
};
pub use pickup::SurfaceDropPickupOutcome;
pub(crate) use pickup::{
    apply_automatic_surface_drop_pickup, automatic_surface_pickup_requires_control_stepping,
    decide_automatic_surface_drop_pickup,
};
pub use shrub::{
    PlayerShrubOption, PlayerShrubPlot, ShrubTransplantError, ValidatedShrubTransplant,
    player_shrub_options, player_shrub_plot, player_shrub_plots, validate_player_shrub_option,
    validate_transplant_shrub,
};

pub(crate) use scavenging::{
    ScavengedPortionRequest, abrade_scavenged_tool_head, forage_food_to_adjacent_den,
    relocate_scavenged_drop_pair, relocate_scavenged_drop_step,
    resource_reserved_for_player_gathering, split_bulk_scavenged_drop_step,
    split_bulk_scavenged_drop_with_head_wear,
};

pub(crate) use state::{
    OrganicTransfer, OrganicTransferAudit, SurfaceResourceState, serialize_surface_resource_state,
    validate_loaded_surface_resources,
};
pub use state::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceLifecycle, SurfaceResourceRecord,
    SurfaceResourceValidationError,
};

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "pickup_tests.rs"]
mod pickup_tests;
