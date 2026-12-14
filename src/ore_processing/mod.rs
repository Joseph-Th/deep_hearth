//! Owns ore/material preparation definitions, shared physics, and execution APIs.

mod comminution_execution;
mod definitions;
mod manual_physics;
mod order;
mod planning;
mod player_powered_ore;
mod player_precipitation;
mod powered_physics;
mod precipitation_execution;
mod registry;
mod screening_execution;
mod separation_execution;
mod validation;

pub use order::{
    PoweredOreOrderBatch, PoweredOreOrderError, PoweredOreOrderMaintenancePolicy,
    PoweredOreOrderRequest, PoweredOreOrderResolution, project_powered_ore_order,
    project_powered_ore_replenished_batch_capacity,
};
pub use planning::{
    PoweredOreMassConstraint, PoweredOreMassEnvelope, PoweredOreMassEnvelopeError,
    PoweredOreReplenishmentConstraint, assess_powered_ore_mass_envelope,
};
pub(crate) use player_powered_ore::{
    ExactPoweredOreRoute, validate_exact_order_ore_batch, validate_exact_powered_ore_batch,
};
pub use player_powered_ore::{
    PlayerPoweredOreCatalog, PlayerPoweredOreChargeNeed, PlayerPoweredOreOperation,
    PlayerPoweredOreOption, PlayerPoweredOreOptionError, player_local_powered_ore_catalog,
    player_local_powered_ore_options, validate_start_player_powered_ore_option,
    validate_start_player_powered_ore_option_routed,
};
pub(crate) use player_precipitation::validate_order_reaction;
pub use player_precipitation::{
    MissingReactionPrerequisite, PlayerReactionCatalog, PlayerReactionChoice, PlayerReactionError,
    PlayerReactionPreview, PlayerReactionRequest, chemical_reaction_energy,
    player_reaction_catalog, validate_start_player_reaction,
};
pub use powered_physics::{PoweredOreBottleneck, PoweredOreJobValidationError};
pub(crate) use precipitation_execution::validate_loaded_chemical_reaction_job;
pub use precipitation_execution::{
    ChemicalReactionBatchError, ChemicalReactionJobValidationError, ChemicalReactionRequest,
    ChemicalReactionResolutionError, ResolvedChemicalReaction, resolve_chemical_reaction,
};
pub use registry::OreProcessingRegistry;

pub use comminution_execution::{
    ComminutionBatchError, ComminutionJobValidationError, ComminutionRequest,
    ComminutionResolutionError, ManualComminutionCommitError, ManualComminutionRequest,
    ManualComminutionResolutionError, ResolvedComminution, ResolvedManualComminution,
    StartManualComminutionError, ValidatedManualComminutionStart, resolve_comminution_process,
    resolve_manual_comminution_from_stack, resolve_manual_comminution_process,
    validate_start_manual_comminution,
};

pub(crate) use comminution_execution::validate_loaded_comminution_job;

pub use definitions::{
    ChemicalCharge, ChemicalReactionDefinition, ChemicalReactionKind, ComminutionProcessDefinition,
    ConstituentRecoveryProfile, ConstituentSeparationProcessDefinition,
    ManualComminutionProcessDefinition, ManualConstituentSeparationProcessDefinition,
    ManualOreEquipmentProfile, ManualOreProcessProfile, PoweredOreProcessProfile,
    ScreeningProcessDefinition,
};
pub use manual_physics::{
    ManualOreEquipmentError, ManualOreJobValidationError, ManualOrePhysicsError,
    project_manual_ore_duration,
};

pub use separation_execution::{
    ConstituentSeparationBatchError, ConstituentSeparationJobValidationError,
    ConstituentSeparationRequest, ConstituentSeparationResolutionError,
    ManualConstituentSeparationCommitError, ManualConstituentSeparationRequest,
    ManualConstituentSeparationResolutionError, ResolvedConstituentSeparation,
    ResolvedManualConstituentSeparation, StartManualConstituentSeparationError,
    ValidatedManualConstituentSeparationStart, resolve_constituent_separation_process,
    resolve_manual_constituent_separation_from_stack,
    resolve_manual_constituent_separation_process, validate_start_manual_constituent_separation,
};

pub(crate) use separation_execution::validate_loaded_constituent_separation_job;

pub use screening_execution::{
    ResolvedScreening, ScreeningBatchError, ScreeningJobValidationError, ScreeningRequest,
    ScreeningResolutionError, resolve_representable_screening_mass, resolve_screening_process,
};

pub(crate) use screening_execution::validate_loaded_screening_job;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
