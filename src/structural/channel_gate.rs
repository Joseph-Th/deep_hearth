//! Local player control of embodied channel gates and conductor contacts.

use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::core::time::ControlTick;
use crate::logistics::player_stationary_placement_supported;
use crate::player::{PlayerActionGuard, PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;

use super::{StructuralElementId, StructuralLifecycle, bounds_are_within_player_reach};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberControlError {
    PlayerNotAdmitted,
    PlayerDead,
    PlayerBusy,
    PreparedStrike,
    NeedFixedFooting,
    NotReachable,
    NotUsableChannel,
    NotUsableConductor,
    NotUsableShaft,
    Unchanged,
    RevisionExhausted,
    Stale,
}

impl Display for MemberControlError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerNotAdmitted => "utility control requires an admitted player",
            Self::PlayerDead => "dead player cannot operate a utility control",
            Self::PlayerBusy => "finish active or queued work before operating a utility control",
            Self::PreparedStrike => "lower the prepared weapon before operating a utility control",
            Self::NeedFixedFooting => "stand on fixed ground to operate a utility control",
            Self::NotReachable => "approach a visible reachable utility member",
            Self::NotUsableConductor => {
                "switch requires a completed sound grounded copper conductor"
            }
            Self::NotUsableShaft => {
                "coupling requires a completed sound grounded crafted timber shaft member"
            }
            Self::NotUsableChannel => "gate requires a completed sound grounded copper channel",
            Self::Unchanged => "utility control is already in the requested position",
            Self::RevisionExhausted => "structural revision space is exhausted",
            Self::Stale => "utility control action became stale; inspect the member again",
        })
    }
}

impl std::error::Error for MemberControlError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    tick: ControlTick,
    structures: u64,
    world: u64,
    logistics: u64,
    work: u64,
    combat: u64,
}

impl Snapshot {
    fn capture(state: &AppState) -> Self {
        Self {
            tick: state.control_tick(),
            structures: state.structures().revision(),
            world: state.world().revision(),
            logistics: state.logistics().revision(),
            work: state.player_work().revision(),
            combat: state.combat().revision(),
        }
    }
}

#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct ValidatedMemberControlChange {
    action: PlayerActionGuard,
    expected: Snapshot,
    element: StructuralElementId,
    blocked: bool,
}

impl ValidatedMemberControlChange {
    pub fn commit(self, state: &mut AppState) -> Result<(), MemberControlError> {
        if self.expected != Snapshot::capture(state) || self.action.precheck(state).is_err() {
            return Err(MemberControlError::Stale);
        }
        if !state.can_spend_structure_revisions(1) {
            return Err(MemberControlError::RevisionExhausted);
        }
        let structures = state.structure_state_mut();
        structures.set_utility_blocked(self.element, self.blocked);
        structures.apply_revision(self.expected.structures + 1);
        Ok(())
    }
}

/// Inspect and authorize a gate movement without changing state.
/// The integral copper flap is accounted for in the channel's embodied stock.
pub fn validate_channel_gate_change(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    closed: bool,
) -> Result<ValidatedMemberControlChange, MemberControlError> {
    validate_control(registries, state, element, closed, ControlKind::Channel)
}

/// Open or close the integral four-face conductor isolation contact.
pub fn validate_conductor_switch_change(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    open: bool,
) -> Result<ValidatedMemberControlChange, MemberControlError> {
    validate_control(registries, state, element, open, ControlKind::Conductor)
}

/// Slide an integral timber coupling out of or back into engagement.
pub fn validate_shaft_coupling_change(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    disengaged: bool,
) -> Result<ValidatedMemberControlChange, MemberControlError> {
    validate_control(registries, state, element, disengaged, ControlKind::Shaft)
}

#[derive(Clone, Copy)]
enum ControlKind {
    Channel,
    Conductor,
    Shaft,
}

fn validate_control(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    blocked: bool,
    kind: ControlKind,
) -> Result<ValidatedMemberControlChange, MemberControlError> {
    let action = validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => MemberControlError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => MemberControlError::PlayerDead,
    })?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(MemberControlError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(MemberControlError::PreparedStrike);
    }
    if !player_stationary_placement_supported(registries, state) {
        return Err(MemberControlError::NeedFixedFooting);
    }
    let member = state
        .structures()
        .get_element(element)
        .filter(|member| bounds_are_within_player_reach(registries, state, member.bounds()))
        .ok_or(MemberControlError::NotReachable)?;
    let (supported, already_blocked, invalid) = match kind {
        ControlKind::Conductor => (
            member.has_conductor_switch(),
            member.conductor_switch_open(),
            MemberControlError::NotUsableConductor,
        ),
        ControlKind::Channel => (
            member.has_channel_gate(),
            member.channel_gate_closed(),
            MemberControlError::NotUsableChannel,
        ),
        ControlKind::Shaft => (
            member.has_shaft_coupling(),
            member.shaft_coupling_disengaged(),
            MemberControlError::NotUsableShaft,
        ),
    };
    if !supported
        || member.lifecycle() != StructuralLifecycle::Active
        || member.is_cracked()
        || crate::world::generated_position_lacks_fixed_footing(
            registries,
            state,
            member.bounds().min(),
        )
    {
        return Err(invalid);
    }
    if already_blocked == blocked {
        return Err(MemberControlError::Unchanged);
    }
    if !state.can_spend_structure_revisions(1) {
        return Err(MemberControlError::RevisionExhausted);
    }
    Ok(ValidatedMemberControlChange {
        action,
        expected: Snapshot::capture(state),
        element,
        blocked,
    })
}
