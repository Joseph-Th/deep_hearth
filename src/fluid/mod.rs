//! Finite fluid ownership, withdrawal, structural loads, and conservation accounting.

mod accounting;
mod catchment;
mod channel_flow;
mod definitions;
mod egress;
#[cfg(any(test, feature = "test-gameplay"))]
mod fixture_execution;
mod generation;
mod physics;
mod pump;
mod rain_collection;
mod receiving;
mod soil_pores;
mod spring_cycle;
mod state;
mod structural_integration;
mod transfer;
mod water_jar;

pub(crate) use channel_flow::apply_gravity_channel_flow;
pub use channel_flow::{
    GRAVITY_CHANNEL_VOLUME_PER_TICK, GravityChannelFeed, player_gravity_channel_feeds,
};
pub use pump::{WaterLiftFlow, WaterLiftStatus, player_water_lift_status};
pub(crate) use pump::{apply_water_lift_pumps, idle_pump_drives};
pub use rain_collection::rain_collection_aperture_per_tick;
pub use receiving::{
    IncomingWaterFeed, PlayerWaterCollectionStatus, SpringRecharge, player_incoming_water_feeds,
    player_water_collection_status,
};

pub use accounting::{
    FluidVolumeAccounting, FluidVolumeAccountingError, calculate_fluid_volume_accounting,
};
pub use definitions::{FluidDefinition, FluidDefinitionId, FluidRegistry};
pub use state::{FluidContents, FluidState, FluidStoreId, FluidStoreRecord, FluidValidationError};
pub use structural_integration::{
    FluidStructuralLoadError, FluidSupportCommitError, FluidSupportError, FluidSupportOutcome,
    ValidatedFluidSupportChange, validate_mount_fluid_store, validate_unmount_fluid_store,
};
pub use transfer::{
    FluidTransferCommitError, FluidTransferError, FluidTransferOutcome, PlayerFluidRoute,
    PlayerFluidTransferOption, PlayerFluidTransferRoute, ValidatedFluidTransfer,
    player_fluid_transfer_options, player_fluid_transfer_routes, suggest_exact_local_pour,
    validate_fill_fluid_between_local_stores, validate_gravity_feed_fluid_to_lower_store,
    validate_player_fluid_transfer_option, validate_transfer_fluid_between_local_stores,
};
pub use water_jar::{
    RAIN_BASIN_BODY_MASS, RAIN_BASIN_CAPACITY, STONE_WATER_BANK_BODY_MASS,
    STONE_WATER_BANK_CAPACITY, STONE_WATER_JAR_BODY_MASS, TRAVEL_WATER_JAR_BODY_MASS,
    TRAVEL_WATER_JAR_CAPACITY, ValidatedWaterJarAction, WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY,
    WATER_JAR_RESERVED_MASS, WaterJarAction, WaterJarError, validate_water_jar_action,
};

pub(crate) use catchment::{RootWaterAllocation, root_water_sources};
pub(crate) use egress::{
    FluidEgressCommitError, FluidEgressError, ValidatedFluidEgress, validate_fluid_egress,
};
pub(crate) use generation::{
    FluidGenerationCommitError, FluidGenerationError, GeneratedFluidStoreSpec,
    ValidatedFluidGeneration, ValidatedFluidGenerationBatch, validate_generate_fluid_store,
    validate_generate_fluid_stores,
};
pub(crate) use physics::{
    FluidMassProjectionError, project_fluid_material_mass, project_retained_spring_water,
    project_spring_snow,
};
pub(crate) use soil_pores::{pore_capacity_for_mass, spring_pore_cut_blocker};
pub(crate) use spring_cycle::{
    NaturalWaterCycleError, apply_natural_water_cycle, decide_natural_water_cycle,
};
pub(crate) use state::{
    validate_loaded_fluid, validate_loaded_natural_spring_locations,
    validate_loaded_water_jar_custody,
};
pub(crate) use structural_integration::validate_existing_fluid_load;

#[cfg(test)]
pub(crate) use fixture_execution::add_fluid_store;
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use fixture_execution::add_fluid_store_with_contents_for_fixture;
