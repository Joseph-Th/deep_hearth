//! Text-only activity labels and completion estimates from persisted work schedules.

use std::fmt::Write as _;

use super::view;
use deep_hearth::core::time::{CONTROL_TICK_DURATION, CONTROL_TICKS_PER_SIMULATION_TICK};
use deep_hearth::energy::project_player_nearby_warmth_loss_horizon;
use deep_hearth::labor::PlayerWork;
use deep_hearth::production::{ProductionOccupancyRelease, project_player_local_production_jobs};
use deep_hearth::surface::active_player_surface_gathering_commodity;
use deep_hearth::{AppState, Registries};

/// Six simulated minutes for ordinary waits and short work waits.
pub(super) const SHORT_WAIT_LIMIT: u64 = 7_200;
/// One simulated hour per completion attempt, including repeated work.
pub(super) const COMPLETION_WAIT_LIMIT: u64 = 72_000;

pub fn label(registries: &Registries, state: &AppState, work: PlayerWork) -> String {
    match work {
        PlayerWork::TreeFelling { .. } => "Felling a tree".to_owned(),
        PlayerWork::SurfaceGathering { work } => {
            // Active work already owns an exact source ID. Avoid re-running the
            // available-action planner, whose options can change during work.
            let commodity = active_player_surface_gathering_commodity(state);
            let name = commodity
                .and_then(|key| registries.materials().commodity_name(key))
                .unwrap_or("loose material");
            format!(
                "Gathering {} g of {name}",
                view::grams(work.gathered_mass())
            )
        }
        PlayerWork::BlockExcavation { .. } => "Excavating a block".to_owned(),
        PlayerWork::ManualProduction { job } => state
            .production()
            .get_job(job)
            .and_then(|record| registries.production().get_process(record.process()))
            .map_or_else(
                || "Manual production".to_owned(),
                |process| process.name().to_owned(),
            ),
        PlayerWork::Mining { job } => state
            .mining()
            .get_job(job)
            .and_then(|record| registries.mining().get_method(record.method()))
            .map_or_else(|| "Mining".to_owned(), |method| method.name().to_owned()),
        PlayerWork::ManualPower { .. } => "Generating manual power".to_owned(),
        PlayerWork::Prospecting { .. } => "Prospecting".to_owned(),
        PlayerWork::Eating { work } => {
            format!("Eating {} g", view::grams(work.mass()))
        }
        PlayerWork::Drinking { work } => {
            format!("Drinking {} mL", view::milliliters(work.volume()))
        }
        PlayerWork::Sleeping { .. } => "Sleeping".to_owned(),
        PlayerWork::EquipmentMaintenance { .. } => "Maintaining equipment".to_owned(),
        PlayerWork::StorageEnclosureDismantling { .. } => "Dismantling storage".to_owned(),
        PlayerWork::StructuralConstruction { .. } => "Building".to_owned(),
        PlayerWork::StructuralDismantling { .. } => "Dismantling a structure".to_owned(),
    }
}

/// 20 Hz deadlines for player work; manual jobs and mining are scheduled in their own owners.
fn due_at_control_ticks(state: &AppState, work: PlayerWork) -> Option<u128> {
    let slow_tick = match work {
        PlayerWork::BlockExcavation { work } => {
            return Some(u128::from(work.completes_at().value()));
        }
        PlayerWork::ManualProduction { job } => state
            .production()
            .get_job(job)
            .filter(|job| !job.is_suspended())?
            .completes_at()
            .value(),
        PlayerWork::Mining { job } => state
            .mining()
            .get_job(job)
            .filter(|record| record.is_working())?
            .completes_at()
            .value(),
        _ => work.inline_schedule()?.1.value(),
    };
    Some(u128::from(slow_tick) * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK))
}

fn time_label(control_ticks: u128) -> String {
    // Round upward rather than claiming a completion before its scheduled boundary.
    let seconds =
        (control_ticks * u128::from(CONTROL_TICK_DURATION.microseconds())).div_ceil(1_000_000);
    if seconds >= 86_400 {
        format!(
            "{}d {}h {}m {}s",
            seconds / 86_400,
            seconds / 3600 % 24,
            seconds / 60 % 60,
            seconds % 60
        )
    } else if seconds >= 60 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

/// Compare the owner's passive heat-loss boundary with the actual work deadline.
/// The earliest loss of one emitter need not mean loss of all warmth.
pub(super) fn work_warmth_notice(registries: &Registries, state: &AppState, due: u128) -> String {
    let Some(loss) = project_player_nearby_warmth_loss_horizon(registries, state) else {
        return String::new();
    };
    let expiry = (u128::from(state.tick().value()) + u128::from(loss.value()))
        * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK);
    if expiry >= due {
        return String::new();
    }
    format!(
        " Warning: at current charge, a nearby fire may stop providing warmth in {} before work ends. Fuel before starting; free your hands before tending fuel.",
        time_label(remaining_control_ticks(state, expiry))
    )
}

pub fn remaining_duration(registries: &Registries, state: &AppState, work: PlayerWork) -> String {
    let label = label(registries, state, work);
    if let PlayerWork::ManualProduction { job } = work
        && state
            .production()
            .get_job(job)
            .is_some_and(|job| job.is_suspended())
    {
        return format!("{label}; suspended pending physical recovery");
    }
    match due_at_control_ticks(state, work) {
        Some(due) => {
            let remaining = due.saturating_sub(u128::from(state.control_tick().value()));
            let warmth = if matches!(work, PlayerWork::Sleeping { .. }) {
                String::new()
            } else {
                work_warmth_notice(registries, state, due)
            };
            let cancel = if matches!(work, PlayerWork::SurfaceGathering { .. }) {
                " Use 'cancel-gather' to abandon unfinished gathering."
            } else if matches!(work, PlayerWork::ManualProduction { .. }) {
                " Use 'cancel-work' to pause and retain the batch."
            } else if deep_hearth::labor::player_work_can_cancel(work) {
                " Use 'cancel-work' to stop now."
            } else {
                ""
            };
            format!(
                "{label}; scheduled completion in {}. Use 'wait finish' to advance until completion or interruption.{cancel}{warmth}",
                time_label(remaining),
            )
        }
        None => label,
    }
}

fn remaining_control_ticks(state: &AppState, due: u128) -> u128 {
    due.saturating_sub(u128::from(state.control_tick().value()))
}

fn scheduled_production_due(release: ProductionOccupancyRelease) -> Option<u128> {
    match release {
        ProductionOccupancyRelease::Scheduled(tick) => {
            Some(u128::from(tick.value()) * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK))
        }
        ProductionOccupancyRelease::AwaitingResume => None,
    }
}

/// Do not repeat the active manual job already named by the personal work readout.
pub(super) fn local_production_report(registries: &Registries, state: &AppState) -> String {
    let mut output = String::new();
    if state.production().reaction_orders().next().is_some() {
        output.push_str(&super::smelting::order_status(registries, state));
    }
    if state.production().powered_ore_orders().next().is_some() {
        output.push_str(&super::powered_ore::order_status(registries, state));
    }
    if state.production().thermal_orders().next().is_some() {
        output.push_str(&super::thermal::order_status(registries, state));
    }
    if state.production().powered_craft_orders().next().is_some() {
        output.push_str(&super::workshop::order_status(registries, state));
    }
    if state.production().production_handoffs().next().is_some() {
        output.push_str(&super::thermal::handoff_status(registries, state));
    }
    for job in project_player_local_production_jobs(state) {
        if state.player_work().active() == Some(PlayerWork::ManualProduction { job: job.job }) {
            continue;
        }
        let name = registries
            .production()
            .get_process(job.process)
            .expect("validated job has an authored process")
            .name();
        let schedule = match scheduled_production_due(job.release) {
            Some(due) => format!(
                "scheduled completion in {}",
                time_label(remaining_control_ticks(state, due))
            ),
            None => job.player_pause.map_or_else(
                || "suspended awaiting recovery".to_owned(),
                |pause| {
                    format!(
                        "paused; {} active time left; 'resume-work {}' at a work boundary",
                        gathering_duration(pause.remaining_active_time().value()),
                        job.job.value()
                    )
                },
            ),
        };
        let _ = writeln!(
            output,
            "Local production: {name} (job {}); {schedule}",
            job.job.value()
        );
    }
    output
}

/// Bounded clients still step every control frame and interrupt on visible events.
pub fn remaining_work_control_ticks(state: &AppState) -> Option<u64> {
    let work = state.player_work().active()?;
    let due = due_at_control_ticks(state, work)?;
    Some(
        u64::try_from(remaining_control_ticks(state, due))
            .unwrap_or(u64::MAX)
            .max(1),
    )
}

/// Only running jobs with currently observable output custody provide a wait horizon.
pub(super) fn remaining_local_production_control_ticks(state: &AppState) -> Option<u64> {
    let due = project_player_local_production_jobs(state)
        .into_iter()
        .filter_map(|job| scheduled_production_due(job.release))
        .min()?;
    Some(
        u64::try_from(remaining_control_ticks(state, due))
            .unwrap_or(u64::MAX)
            .max(1),
    )
}

pub fn gathering_duration(slow_ticks: u64) -> String {
    time_label(u128::from(slow_ticks) * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK))
}
