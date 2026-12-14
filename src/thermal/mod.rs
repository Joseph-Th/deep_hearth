//! Owns deterministic material heat calculations and thermal process resolution.

mod casting_execution;
mod equipment_physics;
mod melting_execution;
mod phase_change_batch;
mod physics;
mod planning;
mod player_batch;
mod player_options;
mod processes;

pub use casting_execution::{
    CastingBatchError, CastingJobValidationError, CastingRequest, CastingResolutionError,
    ResolvedCasting, resolve_casting_process,
};
pub use melting_execution::{
    MeltingBatchError, MeltingJobValidationError, MeltingRequest, MeltingResolutionError,
    ResolvedMelting, resolve_melting_process,
};
pub use physics::{
    FusionHeat, FusionHeatError, HeatDirection, MaterialThermalEnergyError, PhaseSensibleHeatError,
    SensibleHeat, SensibleHeatError, calculate_fusion_heat, calculate_material_thermal_energy,
    calculate_phase_sensible_heat, calculate_sensible_heat,
};
pub use planning::{
    CastingLotMassConstraint, CastingLotMassEnvelope, CastingLotMassRequest,
    MeltingLotMassConstraint, MeltingLotMassEnvelope, MeltingLotMassRequest,
    assess_casting_lot_mass_envelope, assess_melting_lot_mass_envelope,
};
pub(crate) use player_batch::validate_order_thermal_batch;
pub use player_batch::{
    PlayerThermalBatchError, PlayerThermalTarget, validate_start_player_thermal_batch_from_stack,
    validate_start_player_thermal_target_from_stack,
};
pub use player_options::{
    PlayerThermalBatchChoice, PlayerThermalBatchPreview, PlayerThermalRecipe,
    player_thermal_batch_choices, player_thermal_recipes,
};
pub use processes::{
    CastingPhaseChange, CastingProcessDefinition, HeatConversion, MeltingProcessDefinition,
    PhaseChangeForms, PhaseChangeProcessProfile, ResolvedSensibleCooling, ResolvedSensibleHeating,
    SensibleCoolingBatchError, SensibleCoolingProcessDefinition, SensibleCoolingRequest,
    SensibleCoolingResolutionError, SensibleHeatingProcessDefinition, SensibleHeatingRequest,
    SensibleHeatingResolutionError, ThermalJobValidationError, ThermalRegistry,
    resolve_sensible_cooling_process, resolve_sensible_heating_process,
};

pub(crate) use processes::validate_loaded_thermal_job;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
