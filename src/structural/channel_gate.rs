//! Local player control of the integral flap on a built gravity channel.

use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::core::time::ControlTick;
use crate::logistics::player_stationary_placement_supported;
use crate::player::{PlayerActionGuard, PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;

use super::{StructuralElementId, StructuralLifecycle, bounds_are_within_player_reach};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelGateError {
    PlayerNotAdmitted,
    PlayerDead,
    PlayerBusy,
    PreparedStrike,
    NeedFixedFooting,
    NotReachable,
    NotUsableChannel,
    Unchanged,
    RevisionExhausted,
    Stale,
}

impl Display for ChannelGateError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerNotAdmitted => "channel control requires an admitted player",
            Self::PlayerDead => "dead player cannot operate a channel gate",
            Self::PlayerBusy => "finish active work before operating a channel gate",
            Self::PreparedStrike => "lower the prepared weapon before operating a channel gate",
            Self::NeedFixedFooting => "stand on fixed ground to operate a channel gate",
            Self::NotReachable => "approach a visible reachable channel",
            Self::NotUsableChannel => "gate requires a completed sound grounded copper channel",
            Self::Unchanged => "channel gate is already in the requested position",
            Self::RevisionExhausted => "structural revision space is exhausted",
            Self::Stale => "channel gate action became stale; inspect the channel again",
        })
    }
}

impl std::error::Error for ChannelGateError {}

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
pub struct ValidatedChannelGateChange {
    action: PlayerActionGuard,
    expected: Snapshot,
    element: StructuralElementId,
    closed: bool,
}

impl ValidatedChannelGateChange {
    pub fn commit(self, state: &mut AppState) -> Result<(), ChannelGateError> {
        if self.expected != Snapshot::capture(state) || self.action.precheck(state).is_err() {
            return Err(ChannelGateError::Stale);
        }
        if !state.can_spend_structure_revisions(1) {
            return Err(ChannelGateError::RevisionExhausted);
        }
        let structures = state.structure_state_mut();
        structures.set_channel_gate_closed(self.element, self.closed);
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
) -> Result<ValidatedChannelGateChange, ChannelGateError> {
    let action = validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => ChannelGateError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => ChannelGateError::PlayerDead,
    })?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(ChannelGateError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(ChannelGateError::PreparedStrike);
    }
    if !player_stationary_placement_supported(registries, state) {
        return Err(ChannelGateError::NeedFixedFooting);
    }
    let member = state
        .structures()
        .get_element(element)
        .filter(|member| bounds_are_within_player_reach(registries, state, member.bounds()))
        .ok_or(ChannelGateError::NotReachable)?;
    if !member.has_channel_gate()
        || member.lifecycle() != StructuralLifecycle::Active
        || member.is_cracked()
        || crate::world::generated_position_lacks_fixed_footing(
            registries,
            state,
            member.bounds().min(),
        )
    {
        return Err(ChannelGateError::NotUsableChannel);
    }
    if member.channel_gate_closed() == closed {
        return Err(ChannelGateError::Unchanged);
    }
    if !state.can_spend_structure_revisions(1) {
        return Err(ChannelGateError::RevisionExhausted);
    }
    Ok(ValidatedChannelGateChange {
        action,
        expected: Snapshot::capture(state),
        element,
        closed,
    })
}
