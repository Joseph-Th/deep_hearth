//! Persistent player world location and carried inventory custody.
//!
//! Logistics owns *where* the player and carried custody are. Inventory remains authoritative for
//! the carried stockpile's lots, capacity, temperature, preservation, and matter accounting.
//! Logistics also owns an explicit persisted face-adjacent opening-access graph used for bounded
//! local observation and planning. Continuous body motion remains generated-world/collision driven;
//! direct drag-tray pulls use real adjacent level terrain; general pathfinding and autonomous haulage remain absent.

mod access;
mod body;
mod control;
mod drag_tray;
mod equipment_carry;
#[cfg(any(test, feature = "test-gameplay"))]
mod fixture;
#[cfg(any(test, feature = "test-gameplay"))]
mod fluid;
mod ground;
mod initialization;
mod inventory_view;
mod kinematics;
mod pending_direct;
mod quick_move;
mod respawn;
mod selection;
mod state;
mod traversal;
mod validation;

#[cfg(test)]
#[path = "control_tests.rs"]
mod control_tests;

pub use access::{
    PlayerEnergyStoreAccessError, PlayerEquipmentAccessError, PlayerFluidStoreAccessError,
    PlayerStockpileAccessError, validate_player_energy_store_access,
    validate_player_equipment_access, validate_player_fluid_store_access,
    validate_player_stockpile_access,
};
pub use body::{PlayerBodyState, PlayerStance};
pub use control::{
    CONTROL_INPUT_PARTS_PER_MILLION, HorizontalControlInput, HorizontalControlInputError,
    PlayerControlInput,
};
pub use drag_tray::{
    DragTrayError, DragTrayPull, assess_drag_tray_pull, assess_drag_tray_step, nearby_drag_trays,
    pull_drag_tray,
};
pub use equipment_carry::{
    PlayerEquipmentCarryCommitError, PlayerEquipmentCarryError, PlayerEquipmentPickupError,
    PlayerEquipmentPlacementError, PointedEquipmentPickupTarget, ValidatedPlayerEquipmentCarry,
    ValidatedPlayerEquipmentPlacement, ValidatedPointedEquipmentPickup,
    project_pointed_equipment_pickup_target, validate_drop_equipment, validate_pickup_equipment,
    validate_place_carried_equipment, validate_pointed_equipment_pickup,
};
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use fixture::place_energy_store_for_fixture;
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use fixture::place_equipment_for_fixture;
#[cfg(test)]
pub(crate) use fixture::relocate_player_for_test;
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use fluid::validate_place_fluid_store;
#[cfg(test)]
pub(crate) use fluid::{FluidStorePlacementCommitError, FluidStorePlacementError};
#[cfg(test)]
pub(crate) use ground::GroundStockpilePlacementCommitError;
pub(crate) use ground::validate_allocate_player_ground_stockpile_at;
pub use ground::{
    GroundMaterialTransferCommitError, GroundMaterialTransferError,
    GroundStockpileAllocationCommitError, GroundStockpileAllocationError,
    PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY, PlayerGroundStockpileAllocationError,
    ValidatedGroundMaterialTransfer, ValidatedGroundStockpileAllocation,
    player_open_ground_stockpile, validate_allocate_player_ground_stockpile,
    validate_drop_stack_to_ground, validate_drop_to_ground, validate_pickup_from_ground,
    validate_pickup_stack_from_ground, validate_transfer_cooled_gas, validate_transfer_local_stack,
};
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use ground::{validate_allocate_ground_stockpile, validate_place_ground_stockpile};
#[cfg(test)]
pub(crate) use initialization::validate_initialize_player_logistics;
pub(crate) use initialization::{
    InitializePlayerLogisticsCommitError, InitializePlayerLogisticsError,
    ValidatedPlayerLogisticsInitialization, validate_player_logistics_initialization,
};
pub use inventory_view::{
    PlayerEquipmentProjection, PlayerInventoryProjection, PlayerInventoryProjectionError,
    PlayerStockpileProjection, project_player_inventory,
};
pub use kinematics::{
    GroundTraction, MAX_LEDGE_CLIMB_METERS, PlayerBodyMotionError, PlayerBodyMotionOutcome,
    PlayerFallImpactOutcome, PlayerOverheadCoverAssessment, PlayerOverheadCoverFootprint,
    PlayerPanelCoverRelation, PlayerWalkProjection, PlayerWalkProjectionError,
    assess_player_ground_traction, assess_player_overhead_cover, player_body_has_fixed_floor,
    player_body_is_grounded, project_player_adjacent_walk, project_player_climb_target,
    project_player_descent_approach, project_player_jump_rise_bound, project_player_level_approach,
    project_player_overhead_cover_footprint, project_player_standing_space,
    project_player_walk_path, project_player_walk_path_for_load,
};
pub(crate) use kinematics::{
    apply_player_body_motion, body_has_fixed_placement_floor, decide_player_body_motion,
    first_player_body_collision, first_player_body_collision_in_chunk,
    first_player_body_overlap_with_bounds, first_player_body_overlap_with_member,
    first_player_structure_collision, first_player_temple_caste_collision,
    player_body_fits_continuous_world, player_body_floor_structures,
    player_body_footprint_intersects_chunk, player_body_occupies_voxel,
    player_body_stands_above_structure, player_body_stands_above_temple_caste,
    player_body_uses_generated_world, player_stationary_placement_supported,
};
pub use pending_direct::{PlayerPendingPrimaryBreakError, PlayerPendingSecondaryUseError};
pub(crate) use pending_direct::{
    take_player_pending_primary_break, take_player_pending_secondary_use,
    validate_buffer_player_primary_break, validate_buffer_player_secondary_use,
};
pub use quick_move::{
    PlayerQuickMoveError, PlayerQuickMoveOutcome, ValidatedPlayerQuickMove,
    validate_quick_move_player_stack,
};
pub(crate) use respawn::{
    PlayerLogisticsRespawnCommitError, PlayerLogisticsRespawnError,
    ValidatedPlayerLogisticsRespawn, validate_player_logistics_respawn,
};
pub use selection::{
    PlayerActiveSelectionCommitError, PlayerActiveSelectionError,
    PlayerQuickAccessSelectionCommitError, PlayerQuickAccessSelectionError,
    ValidatedPlayerActiveSelection, ValidatedPlayerQuickAccessSelection,
    validate_select_quick_access_slot, validate_set_active_selection,
    validate_set_quick_access_slot,
};
#[cfg(any(test, feature = "test-gameplay"))]
pub(crate) use state::add_traversable_edge_for_test;
pub(crate) use state::{
    BufferedSecondaryTarget, PlayerPendingPrimaryBreak, PlayerPendingSecondaryUse,
};
pub use state::{
    LogisticsState, PLAYER_QUICK_ACCESS_SLOT_COUNT, PlayerActiveSelection,
    PlayerCarryingAssessment, PlayerLogisticsRecord, PlayerQuickAccessSlot, assess_player_carrying,
};
pub(crate) use traversal::TraversalEdge;
pub use validation::LogisticsValidationError;
pub(crate) use validation::validate_loaded_logistics;

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
