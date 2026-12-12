//! Owns inventory custody, deterministic material selection, and validated matter mutation.

pub(crate) mod allocation;
mod capacity;
mod coalescing;
mod enclosure_dismantling;
mod enclosure_execution;
mod enclosure_validation;
#[cfg(any(test, feature = "test-gameplay"))]
mod fixture;
mod inbound_reservation;
mod ingress;
mod lot_identity;
mod reserved_ingress;
mod selection;
mod stack_projection;
mod state;
mod storage;
mod storage_validation;
pub use state::{AmbientSolidCoolingProjection, project_player_ambient_solid_cooling};
pub(crate) use state::{ambient_at_ground, apply_ambient_solid_cooling};
mod structural_integration;
#[cfg(test)]
mod test_support;
mod transactions;

pub(crate) use capacity::{
    StockpileCapacityChangeCommitError, StockpileCapacityChangeError,
    ValidatedStockpileCapacityChange, validate_stockpile_capacity_change,
};

pub(crate) use enclosure_dismantling::{
    StorageEnclosureDismantlingCancellationPlan, StorageEnclosureDismantlingTickError,
    StorageEnclosureDismantlingTickPlan, apply_storage_enclosure_dismantling_cancellation,
    apply_storage_enclosure_dismantling_tick, decide_storage_enclosure_dismantling_cancellation,
    decide_storage_enclosure_dismantling_tick, validate_storage_dismantling_target_for_completion,
};
pub use enclosure_dismantling::{
    StorageEnclosureDismantlingCommitError, StorageEnclosureDismantlingError,
    StorageEnclosureDismantlingOutcome, StorageEnclosureDismantlingStartOutcome,
    ValidatedStorageEnclosureDismantlingStart, validate_start_storage_enclosure_dismantling,
};
pub(crate) use enclosure_execution::validate_place_player_storage_at;
pub use enclosure_execution::{
    PlayerStoragePlacementCommitError, PlayerStoragePlacementError, StorageEnclosureCommitError,
    StorageEnclosureConstructionError, ValidatedPlayerStoragePlacement,
    ValidatedStorageEnclosureConstruction, validate_build_storage_enclosure,
    validate_place_player_storage, validate_place_player_storage_from,
};
pub use enclosure_validation::StorageEnclosureValidationError;
pub(crate) use enclosure_validation::validate_loaded_storage_enclosures;
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use fixture::add_stockpile;
#[cfg(feature = "test-gameplay")]
pub(crate) use fixture::{deposit_composed_lot_for_fixture, deposit_lot_for_fixture};
pub(crate) use inbound_reservation::{
    InboundReservationError, InboundReservationReleaseError, ValidatedInboundReservation,
    ValidatedInboundReservationRelease, validate_inbound_reservation,
    validate_inbound_reservation_release,
};
pub(crate) use ingress::{
    MaterialIngressEntry, MaterialIngressError, ValidatedMaterialIngress, apply_material_ingress,
    validate_material_ingress, validate_material_ingress_after_egress,
    validate_reserved_material_ingress,
};
pub(crate) use reserved_ingress::{
    ReservedDepositPlan, ReservedDepositPlanError, ReservedDepositReceipt, ReservedDepositRequest,
    apply_reserved_deposits, decide_reserved_deposits,
};
pub(crate) use selection::{
    ConsumptionReservation, ConsumptionSelection, ConsumptionSelectionError, ReservationError,
    TemperatureLimitedSelectionError, apply_prechecked_consumption_reservation,
    first_unsafe_hand_input, validate_consumption_reservation_from_selection,
    validate_consumption_selection, validate_explicit_consumption_selection,
    validate_temperature_limited_consumption_selection,
};
pub use selection::{ExplicitConsumptionSelectionError, MaterialLotSelection};
pub(crate) use stack_projection::RetainedMaterialStack;
pub use stack_projection::{
    MaterialStackChoice, MaterialStackProjection, MaterialStackProjectionError,
    project_material_stacks, resolve_material_stack_choice,
};
pub(crate) use state::{
    AMBIENT_PRESERVATION_MULTIPLIER_PPM, HandAssemblyTraceValidationError, MaterialLotProfile,
    MaterialLotProvenance, MaterialStorageHistory, STORAGE_AGE_PARTS_PER_TICK,
    checked_consumed_material_mass, validate_loaded_inventory,
};
pub use state::{
    ConsumedMaterialTrace, InventoryState, InventoryValidationError, MaterialLotId,
    MaterialLotRecord, StockpileEnclosureRecord, StockpileId, StockpileRecord,
    StockpileStorageProfile, StockpileStorageProfileError,
};
pub use storage::{StorageDefinition, StorageDefinitionId, StorageRegistry};
pub use storage_validation::StockpileStorageError;
pub(crate) use storage_validation::validate_stockpile_storage;
pub(crate) use structural_integration::{
    StockpileStoredMassChange, StockpileStructuralLoadConsistencyError,
    ValidatedStockpileStructuralLoad, validate_existing_stockpile_structural_load,
    validate_reserved_stockpile_structural_load_headroom, validate_stockpile_stored_mass_changes,
    validate_stockpile_support_for_new_inbound,
    validate_unreserved_stockpile_structural_load_headroom,
};
pub use structural_integration::{
    StockpileStructuralLoadError, StockpileSupportCommitError, StockpileSupportError,
    StockpileSupportOutcome, ValidatedStockpileSupportChange, validate_mount_stockpile,
    validate_unmount_stockpile,
};
pub(crate) use transactions::{
    MaterialEgressError, MaterialReformCommitError, MaterialReformError, ValidatedMaterialEgress,
    ValidatedMaterialReform, ValidatedMaterialRelocation, apply_material_egress,
    validate_material_egress_from_selection, validate_material_reform_from_selection,
    validate_material_relocation_from_selection,
};
pub use transactions::{MaterialRelocationCommitError, MaterialRelocationError};

#[cfg(test)]
pub(crate) use test_support::{
    MaterialFixtureError, MaterialRelocationTestError, add_solid_stockpile_for_test,
    deposit_bulk_for_test, deposit_composed_lot_for_test, deposit_lot_for_test,
    deposit_lot_spec_for_test, validate_material_relocation_for_test,
};
