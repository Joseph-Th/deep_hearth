//! A second den resident undertakes food-funded watch patrols and bounded raid escorts.
//! No population growth or offscreen troop spawning is inferred from player progress.

use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::energy::assess_local_illumination;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::survival::Vitality;

use super::feeding::consume_complete_den_ration;
use super::junkworks::{KoboldAlarmPulse, locally_audible_alarm_pulses, relay_watch_alarm};
use super::patrol::{
    living_player_deters_scout, opening_patrol_edge_has_authority, opening_resident_can_depart,
    opening_resident_can_enter, scout_sees_guarded_cell,
};
use super::tracks::KoboldTrailKind;
use super::visibility::scout_visible_from;
use super::{
    FIRST_SCOUT_TICK, KoboldColony, SCOUT_DETERRENT_LIGHT_LEVEL, SCOUT_STEP_TICKS,
    SCOUT_WARY_INTERVAL_TICKS, WATCH_DURATION_TICKS, WATCH_RECOVERY_TICKS,
};

impl KoboldColony {
    /// The watchman exists at the den from the beginning, independent of scout cargo.
    pub(super) fn watch_position(&self) -> VoxelCoord {
        if self.watch_deployed_at.is_none() {
            self.route[0]
        } else if self.watch_leg == 1 {
            self.watch_raid_post.unwrap_or(self.route[2])
        } else {
            self.route[1]
        }
    }

    /// Danger can be passed to a scout only while both residents physically
    /// occupy the same sheltered den, not while one remains afield.
    pub(super) fn deliver_watch_alarm_at_den(&mut self, at: SimulationTick) {
        if !self.watch_alarm_pending || self.watch_deployed_at.is_some() || self.scout_step != 0 {
            return;
        }
        let until = at
            .checked_add_span(TickSpan::new(SCOUT_WARY_INTERVAL_TICKS))
            .expect("bounded scout caution cannot overflow");
        self.wary_until = Some(self.wary_until.map_or(until, |old| old.max(until)));
        self.watch_alarm_pending = false;
        // The colony cannot order an outer picket before it has both an
        // industrial report and a real prior provisioned watch. An ordinary
        // den resident can still warn the scout without conjuring a sortie.
        if self.mobilized_at.is_some() && self.watch_ready_at.value() > FIRST_SCOUT_TICK {
            self.watch_counterpatrol_pending = true;
        }
    }

    pub(super) fn validate_watchman(&self, now: SimulationTick) -> Result<(), &'static str> {
        let ready = self.watch_ready_at.value();
        if ready < FIRST_SCOUT_TICK
            || !(ready - FIRST_SCOUT_TICK).is_multiple_of(SCOUT_STEP_TICKS)
            || (ready != FIRST_SCOUT_TICK
                && ready > now.value().saturating_add(WATCH_RECOVERY_TICKS))
            || (self.mobilized_at.is_none()
                && (ready != FIRST_SCOUT_TICK || self.watch_deployed_at.is_some()))
            || (self.watch_alarm_pending
                && self.watch_deployed_at.is_none()
                && self.scout_step == 0)
            || self.watch_leg > 2
            || (self.watch_deployed_at.is_none()
                && (self.watch_leg != 0 || self.watch_raid_post.is_some()))
            || (self.watch_counterpatrol_pending
                && (self.mobilized_at.is_none()
                    || ready == FIRST_SCOUT_TICK
                    || self.watch_leg > 0
                    || self.watch_deployed_at.is_some_and(|start| {
                        self.mobilized_at.is_some_and(|reported| {
                            start.value() <= reported.value().saturating_add(SCOUT_STEP_TICKS)
                        })
                    })))
        {
            return Err("kobold watchman's food-backed patrol cooldown is invalid");
        }
        if let Some(deployed) = self.watch_deployed_at
            && (deployed > now
                || deployed.value() < FIRST_SCOUT_TICK
                || !(deployed.value() - FIRST_SCOUT_TICK).is_multiple_of(SCOUT_STEP_TICKS)
                || self.mobilized_at.is_none_or(|report| report >= deployed)
                || deployed.checked_add_span(TickSpan::new(WATCH_RECOVERY_TICKS))
                    != Some(self.watch_ready_at)
                || (self.watch_leg == 1
                    && now.value() < deployed.value().saturating_add(SCOUT_STEP_TICKS))
                || (self.watch_leg == 2
                    && now.value() < deployed.value().saturating_add(2 * SCOUT_STEP_TICKS)))
        {
            return Err("kobold watchman lacks a possible provisioned deployment");
        }
        Ok(())
    }
}

/// A paid watch can follow the first real side edge of a visible scout's
/// outbound trip. The target itself need not be known to the watchman.
fn observed_raid_post(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
    at: SimulationTick,
) -> Option<VoxelCoord> {
    let post = colony.detour?;
    (colony.watch_deployed_at.is_none()
        && colony.scout_step == 2
        && !colony.returning
        && colony.detour_goal.is_some()
        && post != colony.route[2]
        && !colony.hungry
        && at < colony.next_drink_at
        && scout_visible_from(registries, state, colony.route[0], post))
    .then_some(post)
}

/// On a paid escort, the guard follows the scout across the first side edge
/// only while it sees the scout farther ahead, then clears each return cell
/// in order. If the scout turns back early, vacate the junction immediately.
fn plan_escort_step(
    colony: &KoboldColony,
    at: SimulationTick,
    pressured: bool,
    sees_scout: bool,
) -> Option<(VoxelCoord, u8)> {
    let post = colony.watch_raid_post?;
    let start = colony.watch_deployed_at?;
    match colony.watch_leg {
        0 if !pressured
            && sees_scout
            && colony.scout_step == 3
            && colony.detour == Some(post)
            && at.value()
                < start
                    .value()
                    .saturating_add(WATCH_DURATION_TICKS - SCOUT_STEP_TICKS) =>
        {
            Some((post, 1))
        }
        0 | 2 => Some((colony.route[0], 0)),
        1 => Some((colony.route[1], 2)),
        _ => None,
    }
}

/// A reported player intrusion can fund one wider, two-edge picket on the
/// next rationed sortie. Every leg follows the same authored traversal graph.
/// The guard never abandons its post by teleporting through an obstructed leg.
fn plan_watch_step(
    colony: &KoboldColony,
    at: SimulationTick,
    pressured: bool,
    sees_scout: bool,
) -> Option<(VoxelCoord, u8)> {
    let [den, junction, tip] = colony.route;
    if colony.is_staggered(super::KoboldRole::Watchman) {
        return None;
    }
    if colony.watch_raid_post.is_some() {
        return plan_escort_step(colony, at, pressured, sees_scout);
    }
    match colony.watch_deployed_at {
        None if colony.mobilized_at.is_some()
            && at >= colony.watch_ready_at
            && !colony.hungry
            && !pressured =>
        {
            Some((junction, 0))
        }
        Some(start) => match colony.watch_leg {
            0 if pressured || at.value() >= start.value().saturating_add(WATCH_DURATION_TICKS) => {
                Some((den, 0))
            }
            0 if colony.watch_counterpatrol_pending && at > start => Some((tip, 1)),
            1 if pressured
                || at.value()
                    >= start
                        .value()
                        .saturating_add(WATCH_DURATION_TICKS - SCOUT_STEP_TICKS) =>
            {
                Some((junction, 2))
            }
            2 => Some((den, 0)),
            _ => None,
        },
        _ => None,
    }
}

/// Preserve an alarm until the residents meet at home or transmit it locally.
fn record_watch_witness(state: &mut AppState, at: SimulationTick) {
    let witness = state.kobold_state_mut().colony.as_mut().unwrap();
    witness.watch_alarm_pending = true;
    if witness.watch_deployed_at.is_none() {
        witness.deliver_watch_alarm_at_den(at);
    }
}

/// A calm watchman respects visible guards and illumination. A frightened
/// resident can retreat into danger, but never through an occupied or blocked cell.
fn watch_step_is_clear(
    registries: &Registries,
    state: &AppState,
    destination: VoxelCoord,
    retreating: bool,
) -> bool {
    let colony = state
        .kobold_state()
        .colony
        .as_ref()
        .expect("watch requires a colony");
    let guard = colony.watch_position();
    let player = state.logistics().player().map(|record| record.position());
    state.logistics().has_traversal_edge(guard, destination)
        && opening_patrol_edge_has_authority(state, guard, destination)
        && opening_resident_can_depart(registries, state, guard)
        && opening_resident_can_enter(registries, state, destination, player)
        && (destination == colony.route[0] || colony.scout_position() != destination)
        && (retreating || !scout_sees_guarded_cell(registries, state, guard, destination))
        && (retreating
            || assess_local_illumination(registries, state, destination).level()
                < SCOUT_DETERRENT_LIGHT_LEVEL)
}

/// Called only on the existing 5-slow-tick resident cadence, after the scout's
/// meal has had first claim on local food. One complete 20 g fresh den ration
/// pays for either a patrol or a raid escort. A direct warning requires real
/// adjacency and sight between the two residents.
pub(super) fn apply_watchman_tick(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) -> (bool, bool, Vec<KoboldAlarmPulse>) {
    let Some(colony) = state.kobold_state().colony.as_ref() else {
        return (false, false, Vec::new());
    };
    let den = colony.route[0];
    let guard = colony.watch_position();
    let player = state.logistics().player().map(|record| record.position());
    let player_nearby = living_player_deters_scout(registries, state, guard);
    // The permanent resident sees a living person at the edge of visual range,
    // at home or on patrol. Warnings require the shared den, a real alarm
    // transmission, or a direct adjacent sightline during an escort.
    let player_seen = state
        .survival()
        .player()
        .is_some_and(|record| record.vitality() != Vitality::ZERO)
        && player.is_some_and(|position| scout_visible_from(registries, state, guard, position));
    let pressured = player_nearby
        || colony.recently_shoved(super::KoboldRole::Watchman, state.control_tick())
        || assess_local_illumination(registries, state, guard).level()
            >= SCOUT_DETERRENT_LIGHT_LEVEL;
    // A resident with an intruder in direct sight protects the den instead
    // of starting a fresh food-funded excursion. An already deployed sentry
    // uses the ordinary close-range deterrence and physical return rules.
    let holding_den = colony.watch_deployed_at.is_none() && player_seen;
    let scout_position = colony.scout_position();
    let sees_scout = scout_visible_from(registries, state, guard, scout_position);
    let escort = colony.watch_raid_post.is_some();
    let escort_threat = escort && (pressured || player_seen);
    let direct_warning = escort_threat && sees_scout && guard.is_face_adjacent_to(scout_position);
    let next = plan_watch_step(
        colony,
        at,
        pressured || holding_den || escort_threat,
        sees_scout,
    );
    let raid_post = observed_raid_post(registries, state, colony, at);
    if player_seen {
        record_watch_witness(state, at);
    }
    let pending_before_strike = state
        .kobold_state()
        .colony
        .as_ref()
        .is_some_and(|resident| resident.watch_alarm_pending);
    let outward_scout = state
        .kobold_state()
        .colony
        .as_ref()
        .is_some_and(|resident| resident.scout_step == 2);
    let signaled = relay_watch_alarm(registries, state, at);
    let audible = locally_audible_alarm_pulses(
        registries,
        state,
        at,
        pending_before_strike,
        signaled && outward_scout,
    );
    let Some((destination, next_leg)) = next else {
        return (signaled, direct_warning, audible);
    };
    if !watch_step_is_clear(registries, state, destination, pressured || escort_threat) {
        return (signaled, direct_warning, audible);
    }
    let moved = if destination == den {
        let watcher = state.kobold_state_mut().colony.as_mut().unwrap();
        watcher.watch_deployed_at = None;
        watcher.watch_leg = 0;
        watcher.watch_raid_post = None;
        watcher.deliver_watch_alarm_at_den(at);
        true
    } else if state
        .kobold_state()
        .colony
        .as_ref()
        .unwrap()
        .watch_deployed_at
        .is_some()
    {
        let watcher = state.kobold_state_mut().colony.as_mut().unwrap();
        watcher.watch_leg = next_leg;
        if next_leg == 1 {
            watcher.watch_counterpatrol_pending = false;
        }
        true
    } else if consume_complete_den_ration(registries, state, den, at) {
        let watcher = state.kobold_state_mut().colony.as_mut().unwrap();
        watcher.watch_deployed_at = Some(at);
        watcher.watch_leg = 0;
        watcher.watch_raid_post = raid_post;
        watcher.watch_ready_at = at
            .checked_add_span(TickSpan::new(WATCH_RECOVERY_TICKS))
            .expect("bounded watch cooldown cannot overflow");
        true
    } else {
        false
    };
    if moved {
        let activity = if pressured || escort_threat {
            KoboldTrailKind::Fleeing
        } else {
            KoboldTrailKind::Walking
        };
        state
            .kobold_state_mut()
            .colony
            .as_mut()
            .unwrap()
            .record_watch_track(guard, destination, at, activity);
    }
    (signaled, direct_warning, audible)
}
