//! Trusted-load replay validation for active direct block excavation.

use crate::core::quantity::{Energy, Volume};
use crate::core::state::AppState;
use crate::core::time::{CONTROL_TICKS_PER_SIMULATION_TICK, TickSpan};
use crate::equipment::{EquipmentOccupancy, equipment_occupancy};
use crate::inventory::validate_stockpile_storage;
use crate::labor::{BlockExcavationOutputCustody, BlockExcavationWork};
use crate::logistics::{
    player_stationary_placement_supported, validate_player_equipment_access,
    validate_player_stockpile_access,
};
use crate::mining::resolve_mining_physics;
use crate::registry::Registries;
use crate::survival::{SurvivalExertion, control_exertion_between};
use crate::world::BlockExcavationDefinition;

use super::{
    ActivePlayerJobs, PlayerWorkValidationError, calculate_player_work_resource_budget,
    validate_work_reserves_with_pending_locomotion,
};

pub(super) fn validate_block_excavation_work(
    registries: &Registries,
    state: &AppState,
    active_jobs: &ActivePlayerJobs,
    work: BlockExcavationWork,
    available_energy: Energy,
    available_hydration: Volume,
) -> Result<(), PlayerWorkValidationError> {
    if active_jobs.has_any() {
        return Err(PlayerWorkValidationError::MultiplePlayerJobs);
    }
    let method = registries
        .mining()
        .get_method(work.method())
        .ok_or(PlayerWorkValidationError::BlockExcavationMethodMissing)?;
    let current_state = state
        .world()
        .block_at(work.target())
        .ok_or(PlayerWorkValidationError::BlockExcavationTargetMissing)?;
    if current_state != work.state() {
        return Err(PlayerWorkValidationError::BlockExcavationTargetStateMismatch);
    }
    let block = registries
        .world()
        .block_for_state(work.state())
        .ok_or(PlayerWorkValidationError::BlockExcavationTargetStateMismatch)?;
    let excavation = block
        .excavation()
        .ok_or(PlayerWorkValidationError::BlockExcavationDefinitionMissing)?;
    let source_mass = state
        .world()
        .represented_mass_at(registries.world(), work.target())
        .ok_or(PlayerWorkValidationError::BlockExcavationTargetMissing)?;
    if source_mass != work.source_mass_before() {
        return Err(PlayerWorkValidationError::BlockExcavationSourceMassMismatch);
    }
    if work.excavated_mass().is_zero() || work.excavated_mass() > source_mass {
        return Err(PlayerWorkValidationError::BlockExcavationMassInvalid);
    }
    validate_excavation_target_ray(registries, state, work)?;

    let trace = work.equipment_trace();
    let record = state
        .equipment()
        .get_equipment(work.equipment())
        .ok_or(PlayerWorkValidationError::BlockExcavationEquipmentMissing)?;
    validate_player_equipment_access(state, work.equipment())
        .map_err(PlayerWorkValidationError::BlockExcavationEquipmentAccess)?;
    if record.definition() != trace.definition() {
        return Err(PlayerWorkValidationError::BlockExcavationEquipmentDefinitionMismatch);
    }
    if record.condition() != trace.condition() {
        return Err(PlayerWorkValidationError::BlockExcavationEquipmentConditionMismatch);
    }
    if record.supported_by().is_some() {
        return Err(PlayerWorkValidationError::BlockExcavationEquipmentMounted);
    }
    if !matches!(
        equipment_occupancy(state, work.equipment()),
        Some(EquipmentOccupancy::BlockExcavation { completes_at })
            if completes_at == work.completes_at()
    ) {
        return Err(PlayerWorkValidationError::BlockExcavationEquipmentResourceDoubleBooked);
    }
    let definition = registries
        .equipment()
        .get_equipment(record.definition())
        .ok_or(PlayerWorkValidationError::BlockExcavationEquipmentDefinitionMismatch)?;

    validate_excavation_output_custody(registries, state, work, excavation)?;

    let physics = resolve_mining_physics(
        registries.core().physical_tick_duration(),
        method,
        definition,
        trace.condition(),
        excavation.hardness(),
        work.excavated_mass(),
    )
    .map_err(|_| PlayerWorkValidationError::BlockExcavationPhysicsInvalid)?;
    if physics.condition_after() != work.condition_after() {
        return Err(PlayerWorkValidationError::BlockExcavationConditionOutcomeMismatch);
    }
    let current = state.control_tick();
    if work.started_at() > current || work.completes_at() <= current {
        return Err(PlayerWorkValidationError::BlockExcavationScheduleInvalid);
    }
    let duration_control_ticks = work
        .duration_control_ticks()
        .ok_or(PlayerWorkValidationError::BlockExcavationScheduleInvalid)?;
    let expected_control_ticks = physics
        .duration()
        .value()
        .checked_mul(CONTROL_TICKS_PER_SIMULATION_TICK)
        .ok_or(PlayerWorkValidationError::BlockExcavationDurationMismatch)?;
    if duration_control_ticks != expected_control_ticks {
        return Err(PlayerWorkValidationError::BlockExcavationDurationMismatch);
    }
    // Control time since the last slow boundary has not been charged yet.
    let settled_control_ticks = work
        .elapsed_control_ticks_at_boundary(current.simulation_tick())
        .ok_or(PlayerWorkValidationError::BlockExcavationScheduleInvalid)?;
    let remaining_exertion = control_exertion_between(
        method.exertion(),
        settled_control_ticks,
        duration_control_ticks,
    )
    .ok_or(PlayerWorkValidationError::MetabolicCostOverflow)?;
    let slow_boundaries_remaining = work
        .completes_at()
        .simulation_tick()
        .value()
        .checked_sub(current.simulation_tick().value())
        .ok_or(PlayerWorkValidationError::BlockExcavationScheduleInvalid)?;
    let basal = calculate_player_work_resource_budget(
        registries.survival().physiology(),
        SurvivalExertion::REST,
        TickSpan::new(slow_boundaries_remaining),
    )
    .map_err(|error| match error {
        crate::labor::PlayerWorkResourceBudgetError::EnergyOverflow => {
            PlayerWorkValidationError::MetabolicCostOverflow
        }
        crate::labor::PlayerWorkResourceBudgetError::HydrationOverflow => {
            PlayerWorkValidationError::HydrationCostOverflow
        }
    })?;
    let required_energy = basal
        .metabolic_energy()
        .checked_add(remaining_exertion.energy_cost_per_tick())
        .ok_or(PlayerWorkValidationError::MetabolicCostOverflow)?;
    let required_hydration = basal
        .hydration()
        .checked_add(remaining_exertion.hydration_loss_per_tick())
        .ok_or(PlayerWorkValidationError::HydrationCostOverflow)?;
    validate_work_reserves_with_pending_locomotion(
        registries,
        state,
        available_energy,
        available_hydration,
        required_energy,
        required_hydration,
    )?;
    let survival_revision_demand = slow_boundaries_remaining
        .checked_add(u64::from(!work.completes_at().is_simulation_boundary()))
        .ok_or(PlayerWorkValidationError::SurvivalRevisionExhausted)?;
    if !state
        .survival()
        .can_advance_revision_by(survival_revision_demand)
    {
        return Err(PlayerWorkValidationError::SurvivalRevisionExhausted);
    }
    Ok(())
}

/// Exclusive work retains the actor's physical stance and origin. The exact
/// admitted ray must still hit this cell first, including at tied boundaries.
fn validate_excavation_target_ray(
    registries: &Registries,
    state: &AppState,
    work: BlockExcavationWork,
) -> Result<(), PlayerWorkValidationError> {
    let direction = work
        .direction()
        .map_err(|_| PlayerWorkValidationError::BlockExcavationAimInvalid)?;
    let target = crate::world::raycast_player_block(registries, state, direction)
        .ok()
        .flatten();
    if !target
        .is_some_and(|target| target.voxel() == work.target() && target.state() == work.state())
    {
        return Err(PlayerWorkValidationError::BlockExcavationTargetRayMismatch);
    }
    Ok(())
}

/// Check the active output's exact owner and physical destination independently
/// from the tool trace, time budget and remaining player exertion.
fn validate_excavation_output_custody(
    registries: &Registries,
    state: &AppState,
    work: BlockExcavationWork,
    excavation: BlockExcavationDefinition,
) -> Result<(), PlayerWorkValidationError> {
    let player = state
        .logistics()
        .player()
        .copied()
        .ok_or(PlayerWorkValidationError::BlockExcavationPlayerNotLocated)?;
    match work.output() {
        BlockExcavationOutputCustody::Carried { stockpile }
        | BlockExcavationOutputCustody::Local { stockpile } => {
            if matches!(work.output(), BlockExcavationOutputCustody::Carried { .. })
                != (player.carried_stockpile() == stockpile)
            {
                return Err(PlayerWorkValidationError::BlockExcavationDestinationNotCarried);
            }
            if matches!(work.output(), BlockExcavationOutputCustody::Local { .. }) {
                if state.logistics().stationary_stockpile_position(stockpile)
                    != Some(player.position())
                {
                    return Err(PlayerWorkValidationError::BlockExcavationDestinationNotCarried);
                }
                if !player_stationary_placement_supported(registries, state)
                    || (work.excavated_mass() == work.source_mass_before()
                        && work.target().y().checked_add(1).is_some_and(|y| {
                            player.position()
                                == crate::spatial::VoxelCoord::new(
                                    work.target().x(),
                                    y,
                                    work.target().z(),
                                )
                        }))
                {
                    return Err(
                        PlayerWorkValidationError::BlockExcavationSurfaceRequiresFixedFloor,
                    );
                }
            }
            validate_player_stockpile_access(state, stockpile)
                .map_err(PlayerWorkValidationError::BlockExcavationDestinationAccess)?;
            let destination = state
                .inventory()
                .get_stockpile(stockpile)
                .ok_or(PlayerWorkValidationError::BlockExcavationDestinationMissing)?;
            if destination.supported_by().is_some() {
                return Err(PlayerWorkValidationError::BlockExcavationDestinationMounted);
            }
            let output = excavation.fragmented_lot(work.excavated_mass());
            validate_stockpile_storage(
                registries,
                destination,
                stockpile,
                output.commodity(),
                output.composition(),
                output.temperature(),
                output.particle_size_distribution(),
            )
            .map_err(PlayerWorkValidationError::BlockExcavationDestinationStorage)?;
            if destination.reserved_inbound() < work.excavated_mass() {
                return Err(PlayerWorkValidationError::BlockExcavationReservationMissing);
            }
        }
        BlockExcavationOutputCustody::Surface { position } => {
            if position != player.position() {
                return Err(
                    PlayerWorkValidationError::BlockExcavationSurfacePositionMismatch {
                        stored: position,
                        player: player.position(),
                    },
                );
            }
            if !player_stationary_placement_supported(registries, state) {
                return Err(PlayerWorkValidationError::BlockExcavationSurfaceRequiresFixedFloor);
            }
        }
    }
    Ok(())
}
