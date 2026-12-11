//! Local player control of embodied utility members and timber gates.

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
    NotUsableTimberGate,
    GateSwingOccupied,
    GateSupportsLoad,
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
            Self::NotUsableTimberGate => {
                "timber gate requires a completed sound grounded board leaf"
            }
            Self::GateSwingOccupied => {
                "clear the gate cell of people and stored matter before swinging it"
            }
            Self::GateSupportsLoad => {
                "remove attached loads and dependent members before swinging the gate"
            }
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
    surface: u64,
    inventory: u64,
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
            surface: state.surface().revision(),
            inventory: state.inventory().revision(),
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

/// Turn the integral wooden hinge between its two physical end positions.
/// The entire cell must be clear of other occupancy for the swing.
pub fn validate_timber_gate_change(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    open: bool,
) -> Result<ValidatedMemberControlChange, MemberControlError> {
    validate_control(registries, state, element, open, ControlKind::TimberGate)
}

#[derive(Clone, Copy)]
enum ControlKind {
    Channel,
    Conductor,
    Shaft,
    TimberGate,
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
        ControlKind::TimberGate => (
            member.has_timber_gate(),
            member.timber_gate_open(),
            MemberControlError::NotUsableTimberGate,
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
    if matches!(kind, ControlKind::TimberGate) {
        validate_gate_swing(registries, state, member)?;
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

fn validate_gate_swing(
    registries: &Registries,
    state: &AppState,
    member: &super::StructuralElementRecord,
) -> Result<(), MemberControlError> {
    // Reach admission already excludes any portion of the player's body
    // from the swept cell. Check the remaining physical occupants.
    let cell = member.bounds().min();
    if crate::logistics::player_body_stands_above_structure(registries, state, member.id())
        || gate_cell_has_stationary_matter(state, cell)
        || state
            .surface()
            .available_resources_at(Some(cell))
            .next()
            .is_some()
        || state.surface().rooted_biomass_occupies_voxel(cell)
        || crate::kobolds::first_kobold_member_overlap(registries, state, member.bounds(), true)
            .is_some()
    {
        return Err(MemberControlError::GateSwingOccupied);
    }
    if member
        .loads()
        .any(|(kind, _)| kind != super::StructuralLoadKind::SelfWeight)
        || state
            .structures()
            .dependents(member.id())
            .is_some_and(|mut entries| entries.next().is_some())
    {
        return Err(MemberControlError::GateSupportsLoad);
    }
    Ok(())
}

/// A designation is not a physical obstacle. Unlike an empty unenclosed
/// marker, stored/reserved matter and enclosure bodies claim swept space.
fn gate_cell_has_stationary_matter(state: &AppState, cell: crate::spatial::VoxelCoord) -> bool {
    let logistics = state.logistics();
    logistics.equipment_at(cell).next().is_some()
        || logistics.energy_stores_at(cell).next().is_some()
        || logistics.fluid_stores_at(cell).next().is_some()
        || logistics.stockpiles_at(cell).any(|id| {
            state.inventory().get_stockpile(id).is_none_or(|store| {
                store.enclosure().is_some()
                    || !store.stored_mass().is_zero()
                    || !store.reserved_inbound().is_zero()
            })
        })
}
