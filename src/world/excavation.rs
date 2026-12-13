//! Timed conserved player excavation of targeted block-world matter.

mod errors;
mod footing;
mod runtime;
mod selection;

use super::FixedFootingOwner;
pub(crate) use runtime::{
    BlockExcavationCancellationPlan, BlockExcavationTickError, apply_block_excavation_cancellation,
    apply_block_excavation_tick, decide_block_excavation_cancellation,
    decide_block_excavation_completion, decide_block_excavation_tick,
};
pub use runtime::{BlockExcavationOutcome, BlockExcavationOutputReceipt};
pub(crate) use selection::{
    validate_start_player_block_excavation_active, validate_start_player_block_excavation_routed,
};

use crate::core::quantity::{Mass, Volume};
use crate::core::state::AppState;
use crate::core::time::ControlTick;
use crate::equipment::{EquipmentId, resolve_available_equipment_provider};
use crate::inventory::{
    StockpileId, ValidatedInboundReservation, validate_inbound_reservation,
    validate_stockpile_storage,
};
use crate::labor::{
    BlockExcavationOutputCustody, BlockExcavationWork, PlayerWork, ValidatedPlayerWorkStart,
    validate_player_work_start_control_rate,
};
use crate::logistics::{
    player_stationary_placement_supported, validate_player_equipment_access,
    validate_player_stockpile_access,
};
use crate::mining::{MiningMethodId, resolve_mining_physics};
use crate::registry::Registries;
use crate::spatial::{ViewDirection, VoxelCoord};

use super::{BlockStateId, PlayerBlockTarget, raycast_player_block};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockExcavationRequest {
    direction: ViewDirection,
    method: MiningMethodId,
    equipment: EquipmentId,
    mass: Mass,
    destination: Option<StockpileId>,
}

impl BlockExcavationRequest {
    #[must_use]
    pub const fn new(
        direction: ViewDirection,
        method: MiningMethodId,
        equipment: EquipmentId,
        mass: Mass,
    ) -> Self {
        Self {
            direction,
            method,
            equipment,
            mass,
            destination: None,
        }
    }

    #[must_use]
    pub const fn to_stockpile(mut self, destination: StockpileId) -> Self {
        self.destination = Some(destination);
        self
    }
}

pub use errors::{BlockExcavationCommitError, BlockExcavationError};

/// One authoritative work reservation can remove a solid world cell entirely.
/// Residents inspect this read-only fact before moving onto future footing,
/// while trusted-load validation rejects forged overlapping custody.
pub(crate) fn full_block_excavation_reserved_at(state: &AppState, floor: VoxelCoord) -> bool {
    matches!(
        state.player_work().active(),
        Some(PlayerWork::BlockExcavation { work })
            if work.target() == floor && work.excavated_mass() == work.source_mass_before()
    )
}

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockExcavationStartOutcome {
    target: VoxelCoord,
    excavated_mass: Mass,
    output: BlockExcavationOutputCustody,
    completes_at: ControlTick,
}

impl BlockExcavationStartOutcome {
    #[must_use]
    pub const fn target(self) -> VoxelCoord {
        self.target
    }

    #[must_use]
    pub const fn excavated_mass(self) -> Mass {
        self.excavated_mass
    }

    #[must_use]
    pub const fn output(self) -> BlockExcavationOutputCustody {
        self.output
    }

    #[must_use]
    pub const fn completes_at(self) -> ControlTick {
        self.completes_at
    }
}

#[must_use]
pub struct ValidatedPlayerBlockExcavationStart {
    expected_world_revision: u64,
    expected_structure_revision: Option<u64>,
    expected_logistics_revision: u64,
    expected_equipment_revision: u64,
    expected_state: BlockStateId,
    retained_soil_pore_capacity: Option<Volume>,
    reservation: Option<ValidatedInboundReservation>,
    expected_surface_revision: Option<u64>,
    expected_surface_resource_id: Option<u32>,
    work: BlockExcavationWork,
    player_work: ValidatedPlayerWorkStart,
}

impl ValidatedPlayerBlockExcavationStart {
    /// Observe the exact authorized batch before spending any time or resources.
    #[must_use]
    pub const fn work(&self) -> BlockExcavationWork {
        self.work
    }

    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<BlockExcavationStartOutcome, BlockExcavationCommitError> {
        let actual_world = state.world().revision();
        if actual_world != self.expected_world_revision {
            return Err(BlockExcavationCommitError::StaleWorldRevision {
                expected: self.expected_world_revision,
                actual: actual_world,
            });
        }
        if let Some(expected) = self.expected_structure_revision {
            let actual = state.structures().revision();
            if actual != expected {
                return Err(BlockExcavationCommitError::StaleStructureRevision {
                    expected,
                    actual,
                });
            }
        }
        let actual_logistics = state.logistics().revision();
        if actual_logistics != self.expected_logistics_revision {
            return Err(BlockExcavationCommitError::StaleLogisticsRevision {
                expected: self.expected_logistics_revision,
                actual: actual_logistics,
            });
        }
        let actual_equipment = state.equipment().revision();
        if actual_equipment != self.expected_equipment_revision {
            return Err(BlockExcavationCommitError::StaleEquipmentRevision {
                expected: self.expected_equipment_revision,
                actual: actual_equipment,
            });
        }
        if let Some(reservation) = &self.reservation {
            let actual_inventory = state.inventory().revision();
            if actual_inventory != reservation.expected_revision() {
                return Err(BlockExcavationCommitError::StaleInventoryRevision {
                    expected: reservation.expected_revision(),
                    actual: actual_inventory,
                });
            }
        }
        if let Some(expected) = self.expected_surface_revision {
            let actual = state.surface().revision();
            if actual != expected {
                return Err(BlockExcavationCommitError::StaleSurfaceRevision { expected, actual });
            }
        }
        if let Some(expected) = self.expected_surface_resource_id {
            let actual = state.surface().next_resource_id();
            if actual != expected {
                return Err(BlockExcavationCommitError::StaleSurfaceIdentity { expected, actual });
            }
        }
        if state.world().block_at(self.work.target()) != Some(self.expected_state) {
            return Err(BlockExcavationCommitError::TargetChanged);
        }
        if self.work.excavated_mass() == self.work.source_mass_before()
            && let Some(owner) = FixedFootingOwner::at(state, self.work.target())
        {
            return Err(owner.commit_error(self.work.target()));
        }
        if let Some(store) = crate::fluid::spring_pore_cut_blocker(
            state,
            self.work.target(),
            self.retained_soil_pore_capacity,
        ) {
            return Err(BlockExcavationCommitError::SaturatedSoilRequiresRetention {
                target: self.work.target(),
                store,
            });
        }
        let Some(equipment) = state.equipment().get_equipment(self.work.equipment()) else {
            return Err(BlockExcavationCommitError::EquipmentChanged);
        };
        if equipment.definition() != self.work.equipment_trace().definition()
            || equipment.condition() != self.work.equipment_trace().condition()
        {
            return Err(BlockExcavationCommitError::EquipmentChanged);
        }
        self.player_work
            .precheck(state)
            .map_err(BlockExcavationCommitError::PlayerWork)?;
        if let Some(reservation) = self.reservation {
            reservation.assert_matches_state(state.inventory());
            reservation.apply(state.inventory_state_mut());
        }
        self.player_work.apply(state);
        Ok(BlockExcavationStartOutcome {
            target: self.work.target(),
            excavated_mass: self.work.excavated_mass(),
            output: self.work.output(),
            completes_at: self.work.completes_at(),
        })
    }
}

pub fn validate_start_player_block_excavation(
    registries: &Registries,
    state: &AppState,
    request: BlockExcavationRequest,
) -> Result<ValidatedPlayerBlockExcavationStart, BlockExcavationError> {
    if request.mass.is_zero() {
        return Err(BlockExcavationError::ZeroMass);
    }
    let target = raycast_player_block(registries, state, request.direction)
        .map_err(BlockExcavationError::Target)?
        .ok_or(BlockExcavationError::NoTarget)?;
    validate_start_player_block_excavation_targeted(registries, state, request, target)
}

/// The target was already resolved against this immutable state; never retrace it for each
/// supported mining method when choosing an admissible direct-action plan.
fn validate_start_player_block_excavation_targeted(
    registries: &Registries,
    state: &AppState,
    request: BlockExcavationRequest,
    target: PlayerBlockTarget,
) -> Result<ValidatedPlayerBlockExcavationStart, BlockExcavationError> {
    let block = registries
        .world()
        .block_for_state(target.state())
        .unwrap_or_else(|| unreachable!("targeted block state is registered"));
    let excavation = block
        .excavation()
        .ok_or(BlockExcavationError::TargetNotExcavatable {
            target: target.voxel(),
        })?;
    let source_mass = state
        .world()
        .represented_mass_at(registries.world(), target.voxel())
        .unwrap_or_else(|| unreachable!("target ray established generated world truth"));
    if request.mass > source_mass {
        return Err(BlockExcavationError::MassExceedsCell {
            requested: request.mass,
            available: source_mass,
        });
    }
    // Partial excavation retains a collidable block; complete removal must
    // honor existing material-backed stationary ownership of its footing.
    if request.mass == source_mass
        && let Some(owner) = FixedFootingOwner::at(state, target.voxel())
    {
        return Err(owner.admission_error(target.voxel()));
    }
    if request.mass == source_mass
        && target.voxel().y().checked_add(1).is_some_and(|y| {
            state
                .world()
                .tree_at(VoxelCoord::new(target.voxel().x(), y, target.voxel().z()))
                .is_some()
        })
    {
        return Err(BlockExcavationError::StandingTreeRequiresFloor {
            target: target.voxel(),
        });
    }
    let retained_soil_pore_capacity =
        (target.state() == crate::content::BLOCK_STATE_SOIL).then(|| {
            crate::fluid::pore_capacity_for_mass(
                registries.world(),
                source_mass
                    .checked_sub(request.mass)
                    .expect("validated cut is bounded"),
            )
        });
    if let Some(store) =
        crate::fluid::spring_pore_cut_blocker(state, target.voxel(), retained_soil_pore_capacity)
    {
        return Err(BlockExcavationError::SaturatedSoilRequiresRetention {
            target: target.voxel(),
            store,
        });
    }
    let method = registries.mining().get_method(request.method).ok_or(
        BlockExcavationError::UnknownMethod {
            method: request.method,
        },
    )?;
    validate_player_equipment_access(state, request.equipment)
        .map_err(BlockExcavationError::EquipmentAccess)?;
    let provider = resolve_available_equipment_provider(registries, state, request.equipment)
        .map_err(BlockExcavationError::Equipment)?;
    if state
        .equipment()
        .get_equipment(request.equipment)
        .is_some_and(|record| record.supported_by().is_some())
    {
        return Err(BlockExcavationError::EquipmentMounted {
            equipment: request.equipment,
        });
    }
    let physics = resolve_mining_physics(
        registries.core().physical_tick_duration(),
        method,
        provider.definition(),
        provider.condition(),
        excavation.hardness(),
        request.mass,
    )
    .map_err(BlockExcavationError::Physics)?;
    let completes_at = state
        .control_tick()
        .checked_add_simulation_span(physics.duration())
        .ok_or(BlockExcavationError::ScheduleOverflow)?;
    if !state.can_spend_equipment_revisions(1) {
        return Err(BlockExcavationError::EquipmentRevisionExhausted);
    }
    if !state.can_spend_world_revisions(1) {
        return Err(BlockExcavationError::WorldRevisionExhausted);
    }
    let ExcavationOutputPlan {
        output,
        reservation,
        expected_surface_revision,
        expected_surface_resource_id,
    } = validate_excavation_output(registries, state, request, target, source_mass, excavation)?;
    let work = BlockExcavationWork::new(
        target,
        request.direction,
        source_mass,
        request.mass,
        request.method,
        output,
        provider.validated_use().trace(),
        physics.condition_after(),
        state.control_tick(),
        completes_at,
    );
    let player_work = validate_player_work_start_control_rate(
        registries,
        state,
        PlayerWork::BlockExcavation { work },
        physics.duration(),
        method.exertion(),
    )
    .map_err(BlockExcavationError::PlayerWork)?;
    Ok(ValidatedPlayerBlockExcavationStart {
        expected_world_revision: state.world().revision(),
        expected_structure_revision: (!matches!(
            output,
            BlockExcavationOutputCustody::Carried { .. }
        ))
        .then(|| state.structures().revision()),
        expected_logistics_revision: state.logistics().revision(),
        expected_equipment_revision: state.equipment().revision(),
        expected_state: target.state(),
        retained_soil_pore_capacity,
        reservation,
        expected_surface_revision,
        expected_surface_resource_id,
        work,
        player_work,
    })
}
struct ExcavationOutputPlan {
    output: BlockExcavationOutputCustody,
    reservation: Option<ValidatedInboundReservation>,
    expected_surface_revision: Option<u64>,
    expected_surface_resource_id: Option<u32>,
}

fn validate_excavation_output(
    registries: &Registries,
    state: &AppState,
    request: BlockExcavationRequest,
    target: PlayerBlockTarget,
    source_mass: Mass,
    excavation: super::BlockExcavationDefinition,
) -> Result<ExcavationOutputPlan, BlockExcavationError> {
    let player = state
        .logistics()
        .player()
        .copied()
        .unwrap_or_else(|| unreachable!("targeting requires admitted player"));
    let destination_id = request.destination.unwrap_or(player.carried_stockpile());
    let local = destination_id != player.carried_stockpile();
    if local {
        validate_local_excavation_destination(
            registries,
            state,
            destination_id,
            target.voxel(),
            request.mass == source_mass,
            player.position(),
        )?;
    }
    let destination = state
        .inventory()
        .get_stockpile(destination_id)
        .ok_or(BlockExcavationError::CarriedStockpileMissing)?;
    let output = excavation.fragmented_lot(request.mass);
    let storage_valid = destination.supported_by().is_none()
        && validate_stockpile_storage(
            registries,
            destination,
            destination_id,
            output.commodity(),
            output.composition(),
            output.temperature(),
            output.particle_size_distribution(),
        )
        .is_ok();
    if request.destination.is_some() && !storage_valid {
        return Err(BlockExcavationError::LocalDestinationUnavailable);
    }
    let reservation = (storage_valid
        && state.can_spend_inventory_revisions(2)
        && state.has_material_lot_id_headroom_from(state.inventory().next_lot_id(), 1))
    .then(|| validate_inbound_reservation(state.inventory(), destination_id, request.mass).ok())
    .flatten();
    let (output, expected_surface_revision, expected_surface_resource_id) = if reservation.is_some()
    {
        (
            if local {
                BlockExcavationOutputCustody::Local {
                    stockpile: destination_id,
                }
            } else {
                BlockExcavationOutputCustody::Carried {
                    stockpile: destination_id,
                }
            },
            None,
            None,
        )
    } else {
        if request.destination.is_some() {
            return Err(BlockExcavationError::LocalDestinationCapacity);
        }
        // Overflow creates stationary matter at the player's discrete voxel.
        // Support under a neighboring lip does not support the resulting drop.
        if !player_stationary_placement_supported(registries, state) {
            return Err(BlockExcavationError::OverflowOutputRequiresFixedFloor);
        }
        // The selected surface output must still have a floor after this
        // cut. Carried output can follow the falling player instead.
        if request.mass == source_mass
            && target.voxel().y().checked_add(1).is_some_and(|y| {
                player.position() == VoxelCoord::new(target.voxel().x(), y, target.voxel().z())
            })
        {
            return Err(BlockExcavationError::OverflowOutputRequiresFixedFloor);
        }
        if !state.can_spend_surface_revisions(1) {
            return Err(BlockExcavationError::SurfaceRevisionExhausted);
        }
        if !state.has_surface_resource_id_headroom(1) {
            return Err(BlockExcavationError::SurfaceResourceIdExhausted);
        }
        (
            BlockExcavationOutputCustody::Surface {
                position: player.position(),
            },
            Some(state.surface().revision()),
            Some(state.surface().next_resource_id()),
        )
    };
    Ok(ExcavationOutputPlan {
        output,
        reservation,
        expected_surface_revision,
        expected_surface_resource_id,
    })
}
fn validate_local_excavation_destination(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    target: VoxelCoord,
    full_cut: bool,
    position: VoxelCoord,
) -> Result<(), BlockExcavationError> {
    if validate_player_stockpile_access(state, destination).is_err()
        || state.logistics().stationary_stockpile_position(destination) != Some(position)
        || !player_stationary_placement_supported(registries, state)
    {
        return Err(BlockExcavationError::LocalDestinationUnavailable);
    }
    if full_cut
        && target
            .y()
            .checked_add(1)
            .is_some_and(|y| position == VoxelCoord::new(target.x(), y, target.z()))
    {
        return Err(BlockExcavationError::OverflowOutputRequiresFixedFloor);
    }
    Ok(())
}
