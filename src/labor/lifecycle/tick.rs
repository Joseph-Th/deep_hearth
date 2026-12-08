//! Deterministic player-work release and manual-production resume decisions per tick.

use crate::core::state::AppState;
use crate::core::time::{ControlTick, SimulationTick, TickSpan};
use crate::logistics::validate_player_stockpile_access;
use crate::production::{ProductionAvailabilityChange, find_availability_change};
use crate::registry::Registries;

use super::{
    PlayerWorkStartError, ValidatedPlayerWorkStart, validate_player_work_start_for_scheduled_resume,
};
use crate::labor::PlayerWork;

mod exertion;

pub(crate) use exertion::player_work_exertion;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayerWorkTickError {
    RevisionExhausted,
}

/// Releases control-rate player work exactly on its 20 Hz completion timestamp.
///
/// Slow-scheduled work remains owned by [`decide_player_work_tick`]. At present block excavation
/// is the only durable player-work variant with a control-rate schedule.
pub(crate) fn decide_player_work_control_tick(
    state: &AppState,
    next_control: ControlTick,
) -> Result<Option<PlayerWorkTickPlan>, PlayerWorkTickError> {
    let Some(work @ PlayerWork::BlockExcavation { work: excavation }) =
        state.player_work().active()
    else {
        return Ok(None);
    };
    if excavation.completes_at() != next_control {
        return Ok(None);
    }
    let expected_revision = state.player_work().revision();
    let next_revision = expected_revision
        .checked_add(1)
        .ok_or(PlayerWorkTickError::RevisionExhausted)?;
    Ok(Some(PlayerWorkTickPlan::Release {
        expected_revision,
        next_revision,
        work,
    }))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PlayerWorkTickPlan {
    Release {
        expected_revision: u64,
        next_revision: u64,
        work: PlayerWork,
    },
    Start(ValidatedPlayerWorkStart),
}

pub(crate) fn decide_manual_production_player_work_start(
    registries: &Registries,
    state: &AppState,
    job: crate::production::ProductionJobId,
    remaining: TickSpan,
) -> Result<Option<ValidatedPlayerWorkStart>, PlayerWorkTickError> {
    let record = state.production().get_job(job).unwrap_or_else(|| {
        panic!(
            "runtime invariant broken: manual production resume references missing production job"
        )
    });
    if record
        .output_streams()
        .iter()
        .any(|stream| validate_player_stockpile_access(state, stream.destination()).is_err())
    {
        return Ok(None);
    }
    let exertion = registries
        .manual_process_exertion(record.process())
        .unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: manual production resume references non-manual process"
            )
        });
    match validate_player_work_start_for_scheduled_resume(
        registries,
        state,
        PlayerWork::ManualProduction { job },
        remaining,
        exertion,
    ) {
        Ok(start) => Ok(Some(start)),
        Err(PlayerWorkStartError::RevisionExhausted) => Err(PlayerWorkTickError::RevisionExhausted),
        Err(PlayerWorkStartError::SimulationBoundary(_)) => {
            panic!(
                "runtime invariant broken: scheduled manual work resume unexpectedly required an already-committed boundary"
            )
        }
        Err(PlayerWorkStartError::MetabolicCostOverflow { .. })
        | Err(PlayerWorkStartError::HydrationCostOverflow { .. }) => {
            panic!(
                "runtime invariant broken: accepted manual production remaining-work budget overflowed"
            )
        }
        Err(PlayerWorkStartError::SurvivalNotInitialized)
        | Err(PlayerWorkStartError::PlayerDead)
        | Err(PlayerWorkStartError::PlayerAirborne)
        | Err(PlayerWorkStartError::PlayerMoving)
        | Err(PlayerWorkStartError::PreparedStrikeActive)
        | Err(PlayerWorkStartError::Busy { .. })
        | Err(PlayerWorkStartError::InsufficientMetabolicEnergy { .. })
        | Err(PlayerWorkStartError::InsufficientHydration { .. })
        | Err(PlayerWorkStartError::SurvivalRevisionExhausted { .. }) => Ok(None),
    }
}

fn decide_resumed_manual_production_start(
    registries: &Registries,
    state: &AppState,
    next_tick: SimulationTick,
    production_availability: &[ProductionAvailabilityChange],
) -> Result<Option<PlayerWorkTickPlan>, PlayerWorkTickError> {
    for change in production_availability {
        let ProductionAvailabilityChange::Resumed {
            job,
            scheduled_completion,
            ..
        } = *change
        else {
            continue;
        };
        let record = state.production().get_job(job).unwrap_or_else(|| {
            panic!("runtime invariant broken: resumed production job is missing")
        });
        if registries
            .manual_process_exertion(record.process())
            .is_none()
        {
            continue;
        }
        if scheduled_completion == next_tick {
            return Ok(None);
        }
        let remaining = record
            .suspension()
            .unwrap_or_else(|| {
                panic!("runtime invariant broken: resumed manual production was not suspended")
            })
            .remaining_active_time();
        let start = decide_manual_production_player_work_start(registries, state, job, remaining)?
            .unwrap_or_else(|| {
                panic!(
                    "runtime invariant broken: production resumed manual work without available player labor"
                )
            });
        return Ok(Some(PlayerWorkTickPlan::Start(start)));
    }
    Ok(None)
}

fn manual_production_releases_now(
    state: &AppState,
    job: crate::production::ProductionJobId,
    next_tick: SimulationTick,
    production_availability: &[ProductionAvailabilityChange],
) -> bool {
    let record = state.production().get_job(job).unwrap_or_else(|| {
        panic!("runtime invariant broken: player work references missing manual production job")
    });
    match find_availability_change(production_availability, job) {
        Some(ProductionAvailabilityChange::Suspended { .. }) => true,
        Some(ProductionAvailabilityChange::SuspensionReasonChanged { .. }) => false,
        Some(ProductionAvailabilityChange::Resumed {
            scheduled_completion,
            ..
        }) => scheduled_completion == next_tick,
        None => !record.is_suspended() && record.completes_at() == next_tick,
    }
}

fn active_work_releases_now(
    state: &AppState,
    work: PlayerWork,
    next_tick: SimulationTick,
    production_availability: &[ProductionAvailabilityChange],
    player_dead_after_tick: bool,
) -> bool {
    if player_dead_after_tick {
        return true;
    }
    match work {
        PlayerWork::TreeFelling { work } => work.completes_at() == next_tick,
        PlayerWork::SurfaceGathering { work } => work.completes_at() == next_tick,
        PlayerWork::BlockExcavation { work } => {
            crate::core::time::ControlTick::from_simulation_tick(next_tick)
                .is_some_and(|control| work.completes_at() == control)
        }
        PlayerWork::ManualProduction { job } => {
            manual_production_releases_now(state, job, next_tick, production_availability)
        }
        PlayerWork::Mining { job } => {
            let record = state.mining().get_job(job).unwrap_or_else(|| {
                panic!("runtime invariant broken: player work references missing mining job")
            });
            record.is_working() && record.completes_at() == next_tick
        }
        PlayerWork::ManualPower { work } => work.completes_at() == next_tick,
        PlayerWork::Prospecting { work } => work.completes_at() == next_tick,
        PlayerWork::Eating { work } => work.completes_at() == next_tick,
        PlayerWork::Drinking { work } => work.completes_at() == next_tick,
        PlayerWork::Sleeping { work } => work.completes_at() == next_tick,
        PlayerWork::EquipmentMaintenance { work } => work.completes_at() == next_tick,
        PlayerWork::StorageEnclosureDismantling { work } => work.completes_at() == next_tick,
        PlayerWork::StructuralConstruction { work } => work.completes_at() == next_tick,
        PlayerWork::StructuralDismantling { work } => work.completes_at() == next_tick,
    }
}

pub(crate) fn decide_player_work_tick(
    registries: &Registries,
    state: &AppState,
    next_tick: SimulationTick,
    production_availability: &[ProductionAvailabilityChange],
    player_dead_after_tick: bool,
) -> Result<Option<PlayerWorkTickPlan>, PlayerWorkTickError> {
    let Some(work) = state.player_work().active() else {
        return decide_resumed_manual_production_start(
            registries,
            state,
            next_tick,
            production_availability,
        );
    };
    if !active_work_releases_now(
        state,
        work,
        next_tick,
        production_availability,
        player_dead_after_tick,
    ) {
        return Ok(None);
    }
    let expected_revision = state.player_work().revision();
    let next_revision = expected_revision
        .checked_add(1)
        .ok_or(PlayerWorkTickError::RevisionExhausted)?;
    Ok(Some(PlayerWorkTickPlan::Release {
        expected_revision,
        next_revision,
        work,
    }))
}

/// Return the exact attention hold released by this committed transition.
pub(crate) fn apply_player_work_tick(
    state: &mut AppState,
    plan: Option<PlayerWorkTickPlan>,
) -> Option<PlayerWork> {
    match plan {
        Some(PlayerWorkTickPlan::Release {
            expected_revision,
            next_revision,
            work,
        }) => {
            state
                .player_work_state_mut()
                .apply_release(expected_revision, next_revision, work);
            Some(work)
        }
        Some(PlayerWorkTickPlan::Start(start)) => {
            start.apply(state);
            None
        }
        None => None,
    }
}
