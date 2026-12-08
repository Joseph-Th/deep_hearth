//! Sleep occupies the same exclusive attention as other scheduled activities.

use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

use crate::core::state::AppState;
use crate::core::time::{ControlTick, SimulationTick, TickSpan};
use crate::registry::Registries;
use crate::survival::SurvivalExertion;

use super::{
    PlayerWork, PlayerWorkCommitError, PlayerWorkStartError, ValidatedPlayerWorkStart,
    validate_player_work_start,
};

/// One sleep interval may last at most eight simulated hours.
pub const MAX_SLEEP_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY / 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SleepWork {
    started_at: SimulationTick,
    completes_at: SimulationTick,
}

impl SleepWork {
    #[must_use]
    pub const fn started_at(self) -> SimulationTick {
        self.started_at
    }

    #[must_use]
    pub const fn completes_at(self) -> SimulationTick {
        self.completes_at
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SleepError {
    InvalidDuration,
    ClockOverflow,
    PendingInteraction,
    Work(PlayerWorkStartError),
    Commit(PlayerWorkCommitError),
    NotSleeping,
}

impl Display for SleepError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDuration => {
                f.write_str("sleep requires a positive duration of at most eight hours")
            }
            Self::ClockOverflow => f.write_str("sleep deadline exceeds the control clock"),
            Self::PendingInteraction => {
                f.write_str("finish the queued interaction before sleeping")
            }
            Self::Work(error) => Display::fmt(error, f),
            Self::Commit(error) => Display::fmt(error, f),
            Self::NotSleeping => f.write_str("player is not sleeping"),
        }
    }
}

impl std::error::Error for SleepError {}

#[must_use]
pub struct ValidatedSleepStart {
    work: SleepWork,
    start: ValidatedPlayerWorkStart,
}

impl ValidatedSleepStart {
    pub fn commit(self, state: &mut AppState) -> Result<SleepWork, SleepError> {
        self.start.precheck(state).map_err(SleepError::Commit)?;
        self.start.apply(state);
        Ok(self.work)
    }
}

/// Local sleep surface. Recovery rates count recovered wake-debt ticks per
/// restorative slow tick. Insulation reduces generated-air cooling, not basal costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SleepSurface {
    Ground,
    Platform,
    BeddedPlatform,
}

impl SleepSurface {
    #[must_use]
    pub const fn recovery_rate(self) -> u64 {
        match self {
            Self::Ground => 2,
            Self::Platform => 3,
            Self::BeddedPlatform => 4,
        }
    }

    /// Bounded contact-insulation abstraction: raising the body from the
    /// ground reduces cooling; the contained shavings add more insulation.
    /// Saturated body dampness removes the benefit. This is not a bedding
    /// moisture store or an extra heat source.
    #[must_use]
    pub const fn cooling_reduction_ppm(self, wetness_ppm: u32) -> u32 {
        let dry_reduction = match self {
            Self::Ground => 0,
            Self::Platform => 100_000,
            Self::BeddedPlatform => 250_000,
        };
        let dry_fraction = 1_000_000_u32.saturating_sub(wetness_ppm);
        (dry_reduction as u64 * dry_fraction as u64 / 1_000_000) as u32
    }

    fn for_definition(definition: crate::equipment::EquipmentDefinitionId) -> Option<Self> {
        match definition {
            crate::content::EQUIPMENT_TIMBER_SLEEP_PLATFORM => Some(Self::Platform),
            crate::content::EQUIPMENT_BEDDED_SLEEP_PLATFORM => Some(Self::BeddedPlatform),
            _ => None,
        }
    }
}

/// Choose the best usable sleeping platform at the player's fixed local
/// floor, never a carried, remote, occupied, failed or mounted platform.
#[must_use]
pub fn local_sleep_platform(state: &AppState) -> Option<crate::equipment::EquipmentId> {
    let position = state.player_observation_position()?;
    state
        .available_local_equipment()
        .filter(|record| {
            record.condition() != crate::maintenance::Condition::FAILED
                && record.supported_by().is_none()
                && state.logistics().stationary_equipment_position(record.id()) == Some(position)
        })
        .filter_map(|record| {
            let surface = SleepSurface::for_definition(record.definition())?;
            Some((surface.recovery_rate(), std::cmp::Reverse(record.id())))
        })
        .max()
        .map(|(_, std::cmp::Reverse(id))| id)
}

/// The same read-only recovery assessment used by physiology and both clients.
#[must_use]
pub fn local_sleep_surface(state: &AppState) -> SleepSurface {
    local_sleep_platform(state)
        .and_then(|id| state.equipment().get_equipment(id))
        .and_then(|record| SleepSurface::for_definition(record.definition()))
        .unwrap_or(SleepSurface::Ground)
}

/// Admit a bounded real sleep interval. Basal metabolism, thirst, weather,
/// world events and the usual physical attention constraints still apply.
pub fn validate_start_player_sleep(
    registries: &Registries,
    state: &AppState,
    duration: TickSpan,
) -> Result<ValidatedSleepStart, SleepError> {
    if !(1..=MAX_SLEEP_TICKS).contains(&duration.value()) {
        return Err(SleepError::InvalidDuration);
    }
    if state.logistics().has_pending_direct_action() {
        return Err(SleepError::PendingInteraction);
    }
    let started_at = state.tick();
    let completes_at = started_at
        .checked_add_span(duration)
        .filter(|tick| ControlTick::from_simulation_tick(*tick).is_some())
        .ok_or(SleepError::ClockOverflow)?;
    let work = SleepWork {
        started_at,
        completes_at,
    };
    let start = validate_player_work_start(
        registries,
        state,
        PlayerWork::Sleeping { work },
        duration,
        SurvivalExertion::REST,
    )
    .map_err(SleepError::Work)?;
    Ok(ValidatedSleepStart { work, start })
}

/// Wake now, retaining only the rest actually earned on settled ticks.
/// There is no consumption, output reservation, or uncharged exertion to refund.
pub fn wake_player(state: &mut AppState) -> Result<(), SleepError> {
    let Some(work @ PlayerWork::Sleeping { .. }) = state.player_work().active() else {
        return Err(SleepError::NotSleeping);
    };
    let revision = state.player_work().revision();
    let next = revision
        .checked_add(1)
        .expect("active sleep reserved its release revision");
    state
        .player_work_state_mut()
        .apply_release(revision, next, work);
    Ok(())
}
