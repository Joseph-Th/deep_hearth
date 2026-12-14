//! Continuous text-play stepping and event observation over the canonical simulation boundary.

use std::fmt::Write as _;

use super::{Session, activity, view};
mod construction;
#[path = "stepping/excavation.rs"]
mod excavation;
pub(super) use excavation::QuarryOrder;
mod feedback;
#[path = "stepping/settlement.rs"]
mod settlement;
#[path = "stepping/travel.rs"]
mod travel;
use deep_hearth::core::time::DayPhase;
use deep_hearth::energy::{
    NearbyWarmthSource, player_nearby_warmth_source_lost, project_player_nearby_warmth_sources,
};
use deep_hearth::labor::PlayerWork;
use deep_hearth::mining::MiningJobId;
use deep_hearth::production::ProductionJobId;
use deep_hearth::simulation::{
    PlayerDirectControlInput, PrimaryActionOutcome, SecondaryActionOutcome,
    advance_control_tick_with_direct_input, advance_neutral_control_span,
};
use deep_hearth::spatial::{HorizontalVelocity, VerticalVelocity, VoxelCoord};
use deep_hearth::surface::{SurfaceGatheringError, SurfaceResourceId};
use deep_hearth::survival::Vitality;
use deep_hearth::world::assess_player_weather;
pub(super) use travel::{TrekAttention, TrekTerrain};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BatchReceipt {
    Gathered(SurfaceResourceId),
    Mined(MiningJobId),
    Produced(ProductionJobId),
    UnattendedProduced(ProductionJobId),
    Excavated(VoxelCoord),
}

#[derive(Clone, Copy)]
pub(super) struct BatchCompletion {
    receipt: BatchReceipt,
    surface: Option<SurfaceResourceId>,
    pub(super) mined: Option<(
        deep_hearth::material::CommodityKey,
        deep_hearth::core::quantity::Mass,
    )>,
}

pub(super) struct StepReport {
    noteworthy: bool,
    travel_interrupt: bool,
    independent_event: bool,
    pickup: Option<SurfaceResourceId>,
    direct_event: DirectEvent,
    batch: Option<BatchCompletion>,
    pub(super) stale_gathering_option: bool,
}

impl StepReport {
    fn other_event(&self) -> bool {
        self.independent_event || self.pickup.is_some()
    }

    pub(super) fn interrupts_wait(&self, admitted: bool) -> bool {
        self.other_event()
            || self.batch.is_some()
            || (self.direct_event != DirectEvent::None && !admitted)
    }

    /// Continue across only the watched unattended completion, never an
    /// unrelated completion, pickup, or direct interaction on the same frame.
    fn interrupts_timed_wait(&self, admitted: bool, watched_job: Option<ProductionJobId>) -> bool {
        if watched_job.is_some() && self.batch.is_some_and(|batch| matches!(batch.receipt, BatchReceipt::UnattendedProduced(job) if Some(job) == watched_job)) {
            self.other_event() || self.direct_event != DirectEvent::None
        } else {
            self.interrupts_wait(admitted)
        }
    }

    /// A pickup that invalidated this exact option may be recovered, but
    /// never at the expense of a separate event on the same control frame.
    pub(super) fn gathering_retry_pickup(&self) -> Option<SurfaceResourceId> {
        self.pickup.filter(|_| self.stale_gathering_option)
    }

    pub(super) fn interrupts_gathering_admission(&self) -> bool {
        self.independent_event
            || self.batch.is_some()
            || (self.pickup.is_some() && self.gathering_retry_pickup().is_none())
    }
}

/// Observations taken before an adapter-managed admission frame. A follow-up
/// input or automatic wait must not absorb a new warning into its baseline.
pub(super) struct AdmissionWatch {
    urgency: Option<view::Urgency>,
    cues: view::LocalCues,
}

impl AdmissionWatch {
    pub(super) fn capture(session: &Session) -> Self {
        Self {
            urgency: view::urgency(&session.registries, &session.state),
            cues: view::local_cues(&session.registries, &session.state, view::CueScope::Work),
        }
    }

    pub(super) fn changed(
        &self,
        session: &Session,
        expected_pickup: Option<SurfaceResourceId>,
        output: &mut String,
    ) -> Result<bool, String> {
        if session.report_urgency_change(self.urgency, output) {
            return Ok(true);
        }
        let current = view::local_cues(&session.registries, &session.state, view::CueScope::Work);
        if let Some(description) =
            self.cues
                .work_attention(&current, session.player_position()?, expected_pickup)
        {
            let _ = writeln!(output, "{description}");
            return Ok(true);
        }
        Ok(false)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DirectEvent {
    None,
    WorkAdmitted,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionWatch {
    Ordinary,
    Selected(ProductionJobId),
    Personal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TimedWaitMode {
    Ordinary,
    Work,
    Personal,
    Production,
    QueuedAdmission,
    Order(ProductionJobId),
    EnergyAtMost(
        deep_hearth::energy::EnergyStoreId,
        deep_hearth::core::quantity::Energy,
    ),
    LineCharge(
        deep_hearth::energy::EnergyStoreId,
        deep_hearth::core::quantity::Energy,
    ),
    AmbientCooling(deep_hearth::inventory::StockpileId),
    Crop(SurfaceResourceId, VoxelCoord),
    WaterCollection(
        deep_hearth::fluid::FluidStoreId,
        deep_hearth::core::quantity::Volume,
    ),
}

impl TimedWaitMode {
    fn completion_watch(self, watched_job: Option<ProductionJobId>) -> CompletionWatch {
        if self == Self::Personal {
            CompletionWatch::Personal
        } else {
            watched_job.map_or(CompletionWatch::Ordinary, CompletionWatch::Selected)
        }
    }

    fn watched_job(self, state: &deep_hearth::AppState) -> Option<ProductionJobId> {
        match self {
            Self::Order(id) => super::power::watched_order_job(state, id),
            _ => None,
        }
    }

    fn cue_scope(self) -> view::CueScope {
        match self {
            Self::Ordinary => view::CueScope::Ordinary,
            Self::Work | Self::Personal | Self::QueuedAdmission => view::CueScope::Work,
            Self::Production => view::CueScope::Production,
            Self::EnergyAtMost(..)
            | Self::Order(..)
            | Self::LineCharge(..)
            | Self::AmbientCooling(..)
            | Self::Crop(..)
            | Self::WaterCollection(..) => view::CueScope::Residents,
        }
    }

    fn is_local_watch(self) -> bool {
        matches!(
            self,
            Self::EnergyAtMost(..)
                | Self::Order(..)
                | Self::LineCharge(..)
                | Self::AmbientCooling(_)
                | Self::Crop(..)
                | Self::WaterCollection(..)
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TimedStop {
    HorizonReached,
    WorkAdmitted,
    Interrupted,
}

pub(super) struct TimedAdvanceReport {
    pub(super) output: String,
    pub(super) stop: TimedStop,
    /// Byte offset where the elapsed-time summary and terminal observation begin.
    pub(super) summary_start: usize,
}

impl Session {
    /// Explicitly concentrate on an admitted personal task. Only stationary
    /// output receipts lose their interruption role; all still reach the log.
    pub(super) fn wait_personal(&mut self) -> Result<String, String> {
        if matches!(
            self.state.player_work().active(),
            Some(PlayerWork::Sleeping { .. })
        ) {
            return Err("use 'wait sleep' for scheduled rest".to_owned());
        }
        let remaining = activity::remaining_work_control_ticks(&self.state)
            .ok_or("no active personal work with a scheduled completion; start work first")?;
        let mut report = self.advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            remaining.min(activity::COMPLETION_WAIT_LIMIT),
            false,
            TimedWaitMode::Personal,
        )?;
        if self.state.player_work().active().is_some() {
            let reason = if report.stop == TimedStop::HorizonReached {
                "Personal watch reached its one-hour limit."
            } else {
                "Personal watch interrupted."
            };
            let _ = writeln!(
                report.output,
                "{reason} Reassess before repeating 'wait personal'."
            );
        }
        Ok(report.output)
    }

    fn report_urgency_change(&self, before: Option<view::Urgency>, output: &mut String) -> bool {
        let Some(description) =
            view::Urgency::change_description(before, view::urgency(&self.registries, &self.state))
        else {
            return false;
        };
        let _ = writeln!(output, "Survival condition changed: {description}.");
        true
    }

    /// Wait awake for the next requested daylight phase, eliding only neutral
    /// control intervals proven inert by simulation. Events, changing local threats, expired heat and new
    /// survival warnings end the watch before its requested horizon.
    pub(super) fn advance_until_phase(&mut self, target: DayPhase) -> Result<String, String> {
        let phase_name = match target {
            DayPhase::Morning => "morning",
            DayPhase::Afternoon => "afternoon",
            DayPhase::Evening => "evening",
            DayPhase::Night => "night",
        };
        let current = assess_player_weather(&self.registries, &self.state)
            .ok_or("current local daylight phase is unavailable")?;
        if current.phase() == target {
            return Ok(format!(
                "It is already {phase_name}.\n{}",
                view::status(&self.registries, &self.state),
            ));
        }
        if self.state.player_work().active().is_some() {
            return Err("finish active work with 'wait work' before a daylight watch".to_owned());
        }
        let urgency = view::urgency(&self.registries, &self.state);
        if urgency.is_none_or(view::Urgency::requires_provisions_or_warmth) {
            return Err(
                "resolve current survival warnings before a long daylight watch".to_owned(),
            );
        }
        let calendar = self.registries.core().calendar();
        let slow_ticks = calendar
            .ticks_until_day_phase(self.state.tick(), target)
            .ok_or("requested daylight phase is absent from this calendar")?
            .value();
        let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
        let maximum = slow_ticks
            .checked_mul(scale)
            .and_then(|ticks| ticks.checked_sub(self.state.control_tick().value() % scale))
            .ok_or("daylight wait exceeds the control-clock range")?;
        let mut residents =
            view::ResidentWatch::capture(&self.registries, &self.state, self.player_position()?);
        let initial_lit_fires = project_player_nearby_warmth_sources(&self.registries, &self.state);
        let mut output = String::new();
        let mut actual = 0_u64;
        while actual < maximum {
            let previous_tick = self.state.tick();
            let (report, elapsed) = self.step_bounded(
                PlayerDirectControlInput::NEUTRAL,
                maximum - actual,
                &mut output,
            )?;
            let noteworthy = report.noteworthy;
            actual += elapsed;
            if noteworthy {
                output.push_str("Daylight watch interrupted by an event.\n");
                break;
            }
            if let Some(description) = view::Urgency::change_description(
                urgency,
                view::urgency(&self.registries, &self.state),
            ) {
                let _ = writeln!(
                    output,
                    "Daylight watch interrupted by a changed survival condition: {description}."
                );
                break;
            }
            if self.state.tick() != previous_tick {
                if player_nearby_warmth_source_lost(
                    &self.registries,
                    &self.state,
                    &initial_lit_fires,
                ) {
                    output.push_str(
                        "Daylight watch interrupted: a nearby fire stopped providing warmth.\n",
                    );
                    break;
                }
                if let Some(description) = residents.observe(view::ResidentWatch::capture(
                    &self.registries,
                    &self.state,
                    self.player_position()?,
                )) {
                    let _ = writeln!(output, "{description}");
                    output.push_str("Daylight watch interrupted by a local change.\n");
                    break;
                }
                if calendar.day_phase_at(self.state.tick()) == target {
                    let _ = writeln!(output, "Reached {phase_name}.");
                    break;
                }
            }
        }
        let _ = writeln!(
            output,
            "Advanced {actual} control ticks ({} ms).",
            actual * 50
        );
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }

    pub(super) fn advance_one(
        &mut self,
        input: PlayerDirectControlInput,
    ) -> Result<String, String> {
        let mut output = String::new();
        let _ = self.step(input, &mut output)?;
        output.push_str(&view::status(&self.registries, &self.state));
        Ok(output)
    }

    pub(super) fn advance_many(
        &mut self,
        input: PlayerDirectControlInput,
        limit: u64,
        walking: bool,
    ) -> Result<String, String> {
        self.advance_many_with_report(input, limit, walking, TimedWaitMode::Ordinary)
            .map(|report| report.output)
    }

    /// Wait only for the exact admitted unattended job, preserving the
    /// normal completion and interruption contract for repeated production.
    pub(super) fn await_unattended_batch(
        &mut self,
        job: ProductionJobId,
        output: &mut String,
    ) -> Result<(bool, bool), String> {
        let record = self
            .state
            .production()
            .get_job(job)
            .ok_or("production job is no longer active")?;
        let wait = (record.completes_at().value() - self.state.tick().value())
            .saturating_mul(deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK)
            .min(activity::COMPLETION_WAIT_LIMIT);
        self.await_batch(BatchReceipt::UnattendedProduced(job), wait, output)
    }

    /// Wait for the exact completion receipt. Work disappearing through
    /// cancellation (including death) is not a successful batch. Other events
    /// on the completion frame still prohibit automatic admission of another.
    pub(super) fn await_batch(
        &mut self,
        expected: BatchReceipt,
        limit: u64,
        output: &mut String,
    ) -> Result<(bool, bool), String> {
        let (receipt, interrupted) = self.await_batch_receipt(expected, limit, output)?;
        Ok((receipt.is_some(), interrupted))
    }

    pub(super) fn await_batch_receipt(
        &mut self,
        expected: BatchReceipt,
        limit: u64,
        output: &mut String,
    ) -> Result<(Option<BatchCompletion>, bool), String> {
        let watched_production = match expected {
            BatchReceipt::UnattendedProduced(job) => Some(job),
            _ => None,
        };
        let mode = if watched_production.is_some() {
            TimedWaitMode::Production
        } else {
            TimedWaitMode::Work
        };
        let initial = view::urgency(&self.registries, &self.state);
        let mut visible = view::local_cues(&self.registries, &self.state, mode.cue_scope());
        let watched_fires = self.watched_fires(mode);
        let mut actual = 0;
        let mut completed = None;
        let mut interrupted = false;
        while actual < limit {
            let previous = self.state.tick();
            let (report, elapsed) = self.step_bounded_watching(
                PlayerDirectControlInput::NEUTRAL,
                limit - actual,
                output,
                watched_production.map_or(CompletionWatch::Ordinary, CompletionWatch::Selected),
            )?;
            actual += elapsed;
            let matching = report.batch.filter(|batch| batch.receipt == expected);
            completed = matching;
            let changed = self.report_urgency_change(initial, output);
            interrupted =
                report.other_event() || report.direct_event != DirectEvent::None || changed;
            // Ignore only the expected receipt's own resource change. A
            // simultaneous new threat or other supply change still stops the
            // repeat, even on an off-boundary excavation completion frame.
            if !interrupted
                && (completed.is_some() || self.state.tick() != previous)
                && let Some(description) = self.wait_attention(
                    &mut visible,
                    mode,
                    matching.and_then(|batch| batch.surface),
                    &watched_fires,
                )?
            {
                let _ = writeln!(output, "{description}");
                interrupted = true;
            }
            if completed.is_some()
                || interrupted
                || report.noteworthy
                || match watched_production {
                    Some(job) => self.state.production().get_job(job).is_none(),
                    None => self.state.player_work().active().is_none(),
                }
            {
                break;
            }
        }
        let _ = writeln!(
            output,
            "Advanced {actual} control ticks ({} ms).",
            actual * 50
        );
        Ok((completed, interrupted))
    }

    /// Return a typed interruption result even when the event occurred on the
    /// requested final frame. Queued admission is an expected stop, not an
    /// independent event authorizing an additional work wait.
    pub(super) fn advance_many_with_report(
        &mut self,
        input: PlayerDirectControlInput,
        limit: u64,
        walking: bool,
        mode: TimedWaitMode,
    ) -> Result<TimedAdvanceReport, String> {
        let mut output = String::new();
        let starting_position = self.player_position()?;
        let before = view::urgency(&self.registries, &self.state);
        let mut visible = view::local_cues(&self.registries, &self.state, mode.cue_scope());
        let watched_fires = self.watched_fires(mode);
        // A directional jump is one impulse followed by continued horizontal
        // control. Do not hold the jump button across a landing: the motion
        // owner would legitimately launch another jump on the next grounded
        // sample. Nearby changes must not interrupt the first jump mid-ledge.
        let directional_jump = walking && input.movement().jump();
        let mut actual = 0;
        let mut stop = TimedStop::HorizonReached;
        while actual < limit {
            let body_before = walking
                .then(|| self.state.logistics().player().map(|player| player.body()))
                .flatten();
            let slow_tick_before = self.state.tick();
            let sampled_input = if directional_jump && actual != 0 {
                PlayerDirectControlInput::new(input.movement().with_jump(false))
            } else {
                input
            };
            let watched_job = mode.watched_job(&self.state);
            let (report, elapsed) = self.step_bounded_watching(
                sampled_input,
                limit - actual,
                &mut output,
                mode.completion_watch(watched_job),
            )?;
            actual += elapsed;
            let admitted = mode == TimedWaitMode::QueuedAdmission
                && report.direct_event == DirectEvent::WorkAdmitted;
            let changed = self.report_urgency_change(before, &mut output);
            if report.interrupts_timed_wait(admitted, watched_job) || changed {
                stop = TimedStop::Interrupted;
                break;
            }
            if !directional_jump
                && self.state.tick() != slow_tick_before
                && let Some(description) =
                    self.wait_attention(&mut visible, mode, None, &watched_fires)?
            {
                let _ = writeln!(output, "{description}");
                stop = TimedStop::Interrupted;
                break;
            }
            if let Some(reason) = self.wait_mode_stop(
                mode,
                admitted,
                starting_position,
                self.state.tick() != slow_tick_before,
            )? {
                stop = reason;
                break;
            }
            // A held walk into a wall can make no continuous progress for the entire
            // requested interval. Stop once the real motion owner has settled at
            // zero velocity and an unchanged horizontal position. A mere lack of
            // voxel crossing is not enough: acceleration moves within a voxel.
            // A single jump may need to push against a ledge while ascending.
            // Once its vertical motion ends, a blocked horizontal input can
            // terminate normally rather than wasting the remaining command.
            if let (Some(previous), Some(current)) = (
                body_before,
                self.state.logistics().player().map(|player| player.body()),
            ) && (!directional_jump || current.vertical_velocity() == VerticalVelocity::ZERO)
                && previous.foot_position().x_nanometers() == current.foot_position().x_nanometers()
                && previous.foot_position().z_nanometers() == current.foot_position().z_nanometers()
                && current.horizontal_velocity() == HorizontalVelocity::ZERO
            {
                output.push_str("Movement stopped: no horizontal progress.\n");
                stop = TimedStop::Interrupted;
                break;
            }
            let position = self.player_position()?;
            // A directional jump crosses the vertical voxel before its horizontal
            // destination. Do not release movement while the player is still overhead.
            if walking
                && (position.x() != starting_position.x() || position.z() != starting_position.z())
            {
                stop = TimedStop::Interrupted;
                break;
            }
            if self
                .state
                .survival()
                .player()
                .is_some_and(|s| s.vitality() == Vitality::ZERO)
            {
                stop = TimedStop::Interrupted;
                break;
            }
        }
        let summary_start = output.len();
        let _ = writeln!(
            output,
            "Advanced {actual} control ticks ({} ms).",
            actual * 50
        );
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(TimedAdvanceReport {
            output,
            stop,
            summary_start,
        })
    }

    fn wait_mode_stop(
        &self,
        mode: TimedWaitMode,
        admitted: bool,
        starting_position: VoxelCoord,
        slow_advanced: bool,
    ) -> Result<Option<TimedStop>, String> {
        if admitted {
            return Ok(Some(TimedStop::WorkAdmitted));
        }
        if mode == TimedWaitMode::Personal
            && (self.state.player_work().active().is_none()
                || self.player_position()? != starting_position)
        {
            return Ok(Some(TimedStop::Interrupted));
        }
        if mode.is_local_watch() && self.player_position()? != starting_position {
            return Ok(Some(TimedStop::Interrupted));
        }
        if let TimedWaitMode::Order(id) = mode {
            return Ok(slow_advanced
                .then(|| super::power::order_watch_stop(&self.registries, &self.state, id))
                .flatten());
        }
        if let TimedWaitMode::LineCharge(store, target) = mode {
            return Ok(slow_advanced
                .then(|| self.line_charge_watch_stop(store, target))
                .flatten());
        }
        if let TimedWaitMode::EnergyAtMost(store, target) = mode {
            let Some(record) = self
                .state
                .available_local_energy_stores()
                .find(|record| record.id() == store)
            else {
                return Ok(Some(TimedStop::Interrupted));
            };
            if record.stored() <= target {
                return Ok(Some(TimedStop::HorizonReached));
            }
        }
        if let TimedWaitMode::AmbientCooling(pile) = mode {
            let Some(projection) = deep_hearth::inventory::project_player_ambient_solid_cooling(
                &self.registries,
                &self.state,
                pile,
            ) else {
                return Ok(Some(TimedStop::Interrupted));
            };
            match projection.ready_horizon() {
                Some(ticks) if ticks.is_zero() => return Ok(Some(TimedStop::HorizonReached)),
                None => return Ok(Some(TimedStop::Interrupted)),
                Some(_) => {}
            }
        }
        if let TimedWaitMode::WaterCollection(store, target) = mode {
            return Ok(self.water_watch_stop(store, target));
        }
        if let TimedWaitMode::Crop(resource, position) = mode {
            if slow_advanced {
                return Ok(self.crop_watch_stop(resource, position));
            }
        }
        Ok(None)
    }

    fn crop_watch_stop(
        &self,
        resource: SurfaceResourceId,
        position: VoxelCoord,
    ) -> Option<TimedStop> {
        let Some(plot) = deep_hearth::surface::player_shrub_plot(
            &self.registries,
            &self.state,
            resource,
            position,
        ) else {
            return Some(TimedStop::Interrupted);
        };
        if plot.ripe {
            return Some(TimedStop::HorizonReached);
        }
        (!plot.can_watch()).then_some(TimedStop::Interrupted)
    }

    fn line_charge_watch_stop(
        &self,
        store: deep_hearth::energy::EnergyStoreId,
        target: deep_hearth::core::quantity::Energy,
    ) -> Option<TimedStop> {
        let Some(status) =
            deep_hearth::energy::player_passive_charge_status(&self.registries, &self.state, store)
        else {
            return Some(TimedStop::Interrupted);
        };
        if status.stored >= target {
            return Some(TimedStop::HorizonReached);
        }
        (!status.can_watch()).then_some(TimedStop::Interrupted)
    }

    fn water_watch_stop(
        &self,
        store: deep_hearth::fluid::FluidStoreId,
        target: deep_hearth::core::quantity::Volume,
    ) -> Option<TimedStop> {
        let Some(status) = deep_hearth::fluid::player_water_collection_status(
            &self.registries,
            &self.state,
            store,
        ) else {
            return Some(TimedStop::Interrupted);
        };
        if status.stored >= target {
            return Some(TimedStop::HorizonReached);
        }
        (!status.can_watch()).then_some(TimedStop::Interrupted)
    }

    fn watched_fires(&self, mode: TimedWaitMode) -> Vec<NearbyWarmthSource> {
        if matches!(
            self.state.player_work().active(),
            Some(PlayerWork::Sleeping { .. })
        ) || mode.is_local_watch()
            || mode == TimedWaitMode::Production
            || matches!(
                mode,
                TimedWaitMode::Work | TimedWaitMode::Personal | TimedWaitMode::QueuedAdmission
            )
        {
            project_player_nearby_warmth_sources(&self.registries, &self.state)
        } else {
            Vec::new()
        }
    }

    fn wait_attention(
        &self,
        previous: &mut view::LocalCues,
        mode: TimedWaitMode,
        completed_surface: Option<SurfaceResourceId>,
        watched_fires: &[NearbyWarmthSource],
    ) -> Result<Option<&'static str>, String> {
        if player_nearby_warmth_source_lost(&self.registries, &self.state, watched_fires) {
            if matches!(
                self.state.player_work().active(),
                Some(PlayerWork::Sleeping { .. })
            ) {
                return Ok(Some(
                    "Sleep watch interrupted: a nearby fire stopped providing warmth. Use 'wake' to end sleep before tending fuel, or reassess before continuing.",
                ));
            }
            if matches!(
                mode,
                TimedWaitMode::Work | TimedWaitMode::Personal | TimedWaitMode::QueuedAdmission
            ) {
                return Ok(Some(
                    "Work wait interrupted: a nearby fire stopped providing warmth. Reassess before continuing; free your hands before tending fuel.",
                ));
            }
            if mode.is_local_watch() || mode == TimedWaitMode::Production {
                let message = match mode {
                    TimedWaitMode::Production => {
                        "Production wait interrupted: a nearby fire stopped providing warmth. Reassess or tend fuel before continuing."
                    }
                    TimedWaitMode::WaterCollection(..) => {
                        "Water collection watch interrupted: a nearby fire stopped providing warmth. Reassess or tend fuel before continuing."
                    }
                    TimedWaitMode::AmbientCooling(_) => {
                        "Cooling watch interrupted: a nearby fire stopped providing warmth. Reassess or tend fuel before continuing."
                    }
                    TimedWaitMode::Crop(..) => {
                        "Crop watch interrupted: a nearby fire stopped providing warmth. Reassess or tend fuel before continuing."
                    }
                    _ => {
                        "Energy watch interrupted: a nearby fire stopped providing warmth. Reassess or tend fuel before continuing."
                    }
                };
                return Ok(Some(message));
            }
        }
        let current = view::local_cues(&self.registries, &self.state, mode.cue_scope());
        let attention = match mode {
            TimedWaitMode::Ordinary => previous.changed(&current),
            TimedWaitMode::Production => {
                previous.production_attention(&current, self.player_position()?)
            }
            TimedWaitMode::WaterCollection(..)
            | TimedWaitMode::Order(..)
            | TimedWaitMode::AmbientCooling(_)
            | TimedWaitMode::Crop(..)
            | TimedWaitMode::LineCharge(..)
            | TimedWaitMode::EnergyAtMost(..) => {
                previous.watch_attention(&current, self.player_position()?)
            }
            TimedWaitMode::Work | TimedWaitMode::Personal | TimedWaitMode::QueuedAdmission => {
                previous.work_attention(&current, self.player_position()?, completed_surface)
            }
        };
        *previous = current;
        Ok(attention)
    }

    pub(super) fn player_position(&self) -> Result<VoxelCoord, String> {
        self.state
            .logistics()
            .player()
            .map(|player| player.position())
            .ok_or("player not admitted".to_owned())
    }

    /// Reports observable events and their interruption semantics for one control frame.
    pub(super) fn step(
        &mut self,
        input: PlayerDirectControlInput,
        output: &mut String,
    ) -> Result<StepReport, String> {
        self.step_bounded(input, 1, output)
            .map(|(report, _)| report)
    }

    /// The same transcript path handles both one physical control sample and
    /// one guarded neutral span. Every caller supplies its remaining horizon.
    fn step_bounded(
        &mut self,
        input: PlayerDirectControlInput,
        limit: u64,
        output: &mut String,
    ) -> Result<(StepReport, u64), String> {
        self.step_bounded_watching(input, limit, output, CompletionWatch::Ordinary)
    }

    fn step_bounded_watching(
        &mut self,
        input: PlayerDirectControlInput,
        limit: u64,
        output: &mut String,
        completion_watch: CompletionWatch,
    ) -> Result<(StepReport, u64), String> {
        let before = self.player_position()?;
        let control_before = self.state.control_tick().value();
        let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
        let remaining_to_boundary = scale - control_before % scale;
        // Capture the label before settlement can remove its job or change the
        // active source. Ordinary off-boundary frames need no allocation.
        let previous_work_label = if remaining_to_boundary == 1
            || (input == PlayerDirectControlInput::NEUTRAL && limit >= remaining_to_boundary)
        {
            self.state
                .player_work()
                .active()
                .map(|work| activity::label(&self.registries, &self.state, work))
        } else {
            None
        };
        let outcome = if input == PlayerDirectControlInput::NEUTRAL {
            let budget =
                std::num::NonZeroU64::new(limit).expect("positive remaining control limit");
            advance_neutral_control_span(&self.registries, &mut self.state, budget)
        } else {
            advance_control_tick_with_direct_input(&self.registries, &mut self.state, input)
        }
        .map_err(|error| format!("simulation tick failed: {error}"))?;
        let elapsed = self.state.control_tick().value() - control_before;
        let stale_gathering_option = matches!(
            outcome.secondary_action(),
            Some(SecondaryActionOutcome::SurfaceGatheringRejected(
                SurfaceGatheringError::StalePlayerOption { .. }
            ))
        );
        let work_admitted = matches!(
            outcome.primary_action(),
            Some(
                PrimaryActionOutcome::BlockExcavationStarted(_)
                    | PrimaryActionOutcome::TreeFellingStarted(_)
                    | PrimaryActionOutcome::StructuralDismantlingStarted(_)
            )
        ) || matches!(
            outcome.secondary_action(),
            Some(
                SecondaryActionOutcome::EatingStarted(_)
                    | SecondaryActionOutcome::DrinkingStarted(_)
                    | SecondaryActionOutcome::SurfaceGatheringStarted(_)
                    | SecondaryActionOutcome::StructuralConstructionStarted(_)
            )
        );
        // Report slow settlement before its boundary's motion and direct actions.
        // Off-boundary excavation instead follows physical motion.
        let mut batch = outcome.block_excavation().map(|receipt| BatchCompletion {
            receipt: BatchReceipt::Excavated(receipt.target()),
            mined: None,
            surface: match receipt.output() {
                deep_hearth::world::BlockExcavationOutputReceipt::Surface { resource } => {
                    Some(resource)
                }
                deep_hearth::world::BlockExcavationOutputReceipt::Carried { .. }
                | deep_hearth::world::BlockExcavationOutputReceipt::Local { .. } => None,
            },
        });
        let mut interrupt = false;
        if let Some(simulation) = outcome.simulation() {
            let _ = note_text(
                output,
                "Excavated",
                outcome.block_excavation().map(feedback::excavation),
            );
            let (slow_interrupt, slow_batch) = self.note_simulation_events(
                simulation,
                before,
                previous_work_label.as_deref(),
                output,
                completion_watch,
            );
            interrupt |= slow_interrupt;
            batch = slow_batch.or(batch);
        }
        let fall = outcome
            .body_motion()
            .and_then(|motion| motion.fall_impact());
        // Ordinary downhill travel makes frequent low-speed landings. Keep
        // those real physics receipts, but don't flood the transcript with
        // identical harmless impacts. A damaging landing still reports and
        // interrupts immediately before its vitality cost settles.
        // Harmless impacts stay observable to movement and work scheduling:
        // suppress only their repetitive transcript, not the physical event.
        let landed = fall.is_some();
        let _ = note_text(
            output,
            "Fall impact",
            fall.filter(|impact| impact.vitality_loss_ppm() > 0)
                .map(feedback::landing),
        );
        if outcome.simulation().is_none() {
            let _ = note_text(
                output,
                "Excavated",
                outcome.block_excavation().map(feedback::excavation),
            );
        }
        let pickup = outcome.surface_drop_pickup();
        let picked_up = note_text(
            output,
            "Picked up",
            pickup.map(|event| feedback::pickup(&self.registries, event)),
        );
        let mut direct_event = note_text(
            output,
            "Slot",
            outcome
                .quick_access_selection()
                .map(|event| feedback::slot(&self.registries, &self.state, event)),
        );
        direct_event |= note_text(
            output,
            "Primary",
            outcome.primary_action().map(feedback::primary),
        );
        direct_event |= note_secondary(output, &self.registries, outcome.secondary_action());
        direct_event |= note_text(
            output,
            "Drop",
            outcome
                .active_selection_drop()
                .map(|event| feedback::drop(&self.registries, event)),
        );
        if self.player_position()? != before {
            Self::expand_neighborhood(&self.registries, &mut self.state)?;
        }
        Ok((
            StepReport {
                noteworthy: interrupt || picked_up || direct_event || landed || batch.is_some(),
                travel_interrupt: interrupt
                    || picked_up
                    || direct_event
                    || batch.is_some()
                    || fall.is_some_and(|impact| impact.vitality_loss_ppm() > 0),
                independent_event: interrupt || landed,
                pickup: pickup.map(|event| event.resource()),
                direct_event: if work_admitted {
                    DirectEvent::WorkAdmitted
                } else if direct_event {
                    DirectEvent::Other
                } else {
                    DirectEvent::None
                },
                batch,
                stale_gathering_option,
            },
            elapsed,
        ))
    }
}

/// Project only visible intake and gathering facts into the player transcript.
/// Debug formatting the canonical eating receipt would expose private lot IDs,
/// internal energy units and hidden consumption accounting.
fn note_secondary(
    output: &mut String,
    registries: &deep_hearth::Registries,
    event: Option<&SecondaryActionOutcome>,
) -> bool {
    match event {
        Some(SecondaryActionOutcome::EatingStarted(meal)) => {
            let _ = writeln!(
                output,
                "Eating started: {} g of food; finishes at simulation tick {}.",
                view::grams(meal.total_mass()),
                meal.completes_at().value(),
            );
            true
        }
        Some(SecondaryActionOutcome::DrinkingStarted(drink)) => {
            let _ = writeln!(
                output,
                "Drinking started: {} mL; finishes at simulation tick {}.",
                view::milliliters(drink.volume()),
                drink.completes_at().value(),
            );
            true
        }
        Some(SecondaryActionOutcome::SurfaceGatheringStarted(work)) => {
            let _ = writeln!(
                output,
                "Gathering started: {} g; finishes at simulation tick {}.",
                view::grams(work.gathered_mass()),
                work.completes_at().value(),
            );
            true
        }
        Some(other) => note_text(output, "Use", Some(feedback::secondary(registries, other))),
        None => false,
    }
}

fn note_text(output: &mut String, label: &str, event: Option<String>) -> bool {
    if let Some(value) = event {
        let _ = writeln!(output, "{label}: {value}");
        true
    } else {
        false
    }
}
