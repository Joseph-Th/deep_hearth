//! Explicit player interruption and resumption of the same retained production job.

use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::labor::{
    PlayerWork, PlayerWorkStartError, ValidatedPlayerWorkStart, validate_player_work_start,
};
use crate::logistics::validate_player_stockpile_access;
use crate::registry::Registries;

use super::{ProductionJobId, ProductionSuspensionReason, current_physical_suspension_reason};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerProductionResumeError {
    NotLocalPausedJob,
    PhysicalSupportUnavailable,
    ScheduleOverflow,
    RevisionExhausted,
    Work(PlayerWorkStartError),
}

impl Display for PlayerProductionResumeError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotLocalPausedJob => {
                f.write_str("No voluntarily paused manual job at accessible output custody")
            }
            Self::PhysicalSupportUnavailable => {
                f.write_str("Restore the retained equipment or output support before resuming")
            }
            Self::ScheduleOverflow => {
                f.write_str("Remaining work would exceed executable simulation time")
            }
            Self::RevisionExhausted => f.write_str("Production revision space is exhausted"),
            Self::Work(error) => Display::fmt(error, f),
        }
    }
}

impl std::error::Error for PlayerProductionResumeError {}

/// Called only by the exclusive attention cancellation operation, which also releases
/// the active work hold. No physical inputs or reserved outputs change custody.
pub(crate) fn pause_active_manual_production(
    state: &mut AppState,
    job: ProductionJobId,
) -> Result<(), PlayerProductionResumeError> {
    assert_eq!(
        state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    let record = state
        .production()
        .get_job(job)
        .expect("active production job exists");
    let tick = state.tick();
    let remaining = record
        .completes_at()
        .checked_duration_since(tick)
        .expect("active production is not overdue");
    let next = state
        .production()
        .revision()
        .checked_add(1)
        .ok_or(PlayerProductionResumeError::RevisionExhausted)?;
    // Preserve both the existing completion obligation and the new explicit resume.
    if !state
        .production()
        .has_future_completion_revision_capacity_from(next, 1)
    {
        return Err(PlayerProductionResumeError::RevisionExhausted);
    }
    let production = state.production_state_mut();
    production.suspend_job(
        job,
        tick,
        remaining,
        ProductionSuspensionReason::PlayerPaused,
    );
    production.apply_revision(next);
    Ok(())
}

struct ResumePlan {
    completion: SimulationTick,
    revision: u64,
    work: ValidatedPlayerWorkStart,
}

fn plan_resume(
    registries: &Registries,
    state: &AppState,
    job: ProductionJobId,
) -> Result<ResumePlan, PlayerProductionResumeError> {
    use PlayerProductionResumeError as Error;
    let record = state
        .production()
        .get_job(job)
        .ok_or(Error::NotLocalPausedJob)?;
    let pause = record
        .suspension()
        .filter(|pause| pause.reason() == ProductionSuspensionReason::PlayerPaused)
        .ok_or(Error::NotLocalPausedJob)?;
    if record
        .output_streams()
        .iter()
        .any(|stream| validate_player_stockpile_access(state, stream.destination()).is_err())
    {
        return Err(Error::NotLocalPausedJob);
    }
    let exertion = registries
        .manual_process_exertion(record.process())
        .ok_or(Error::NotLocalPausedJob)?;
    if current_physical_suspension_reason(state, record).is_some() {
        return Err(Error::PhysicalSupportUnavailable);
    }
    let remaining = pause.remaining_active_time();
    let completion = state
        .tick()
        .checked_add_executable_span(remaining)
        .ok_or(Error::ScheduleOverflow)?;
    let revision = state
        .production()
        .revision()
        .checked_add(1)
        .ok_or(Error::RevisionExhausted)?;
    // This mutation spends the resume revision already retained by this job.
    let work = validate_player_work_start(
        registries,
        state,
        PlayerWork::ManualProduction { job },
        remaining,
        exertion,
    )
    .map_err(Error::Work)?;
    Ok(ResumePlan {
        completion,
        revision,
        work,
    })
}

/// Read-side admission check for the same explicit action used by both clients.
pub fn validate_player_production_resume(
    registries: &Registries,
    state: &AppState,
    job: ProductionJobId,
) -> Result<(), PlayerProductionResumeError> {
    plan_resume(registries, state, job).map(|_| ())
}

/// Revalidate the exact retained job and immediately restore its attention and due schedule.
/// No elapsed paused time counts as productive labor and no input is charged again.
pub fn resume_player_production(
    registries: &Registries,
    state: &mut AppState,
    job: ProductionJobId,
) -> Result<SimulationTick, PlayerProductionResumeError> {
    let plan = plan_resume(registries, state, job)?;
    let tick = state.tick();
    let production = state.production_state_mut();
    production.resume_job(job, tick, plan.completion);
    production.apply_revision(plan.revision);
    plan.work.apply(state);
    Ok(plan.completion)
}
