//! Exact-local control of integral passive-machine clutches.

use std::fmt::{Display, Formatter};

use crate::content::{
    EQUIPMENT_COPPER_LIFT_PUMP, EQUIPMENT_SHAFT_DYNAMO, EQUIPMENT_SHAFT_MOTOR,
    EQUIPMENT_TIMBER_WIND_DRIVE,
};
use crate::core::time::ControlTick;
use crate::logistics::player_stationary_placement_supported;
use crate::player::{PlayerActionGuard, validate_player_action};
use crate::{AppState, Registries};

use super::{EquipmentDefinitionId, EquipmentId, equipment_occupancy};

pub(super) const fn has_machine_clutch(definition: EquipmentDefinitionId) -> bool {
    matches!(
        definition,
        EQUIPMENT_SHAFT_DYNAMO
            | EQUIPMENT_SHAFT_MOTOR
            | EQUIPMENT_COPPER_LIFT_PUMP
            | EQUIPMENT_TIMBER_WIND_DRIVE
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineClutchError {
    PlayerUnavailable,
    PlayerBusy,
    PreparedStrike,
    NeedFixedFooting,
    NotLocalMachine,
    MachineOccupied,
    Unchanged,
    RevisionExhausted,
    Stale,
}

impl Display for MachineClutchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerUnavailable => "a living admitted player is required",
            Self::PlayerBusy => "finish current or queued work before operating the clutch",
            Self::PreparedStrike => "cancel the prepared strike before operating the clutch",
            Self::NeedFixedFooting => "stand still on fixed ground to operate the clutch",
            Self::NotLocalMachine => {
                "approach a grounded shaft dynamo, motor, wind drive or water lift pump in your cell"
            }
            Self::MachineOccupied => "machine is occupied by other work",
            Self::Unchanged => "clutch is already in that position",
            Self::RevisionExhausted => "equipment revision space exhausted",
            Self::Stale => "clutch action became stale; inspect the machine again",
        })
    }
}

impl std::error::Error for MachineClutchError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Snapshot {
    tick: ControlTick,
    equipment: u64,
    logistics: u64,
    world: u64,
    structures: u64,
    work: u64,
    combat: u64,
    production: u64,
    mining: u64,
}

impl Snapshot {
    fn capture(state: &AppState) -> Self {
        Self {
            tick: state.control_tick(),
            equipment: state.equipment().revision(),
            logistics: state.logistics().revision(),
            world: state.world().revision(),
            structures: state.structures().revision(),
            work: state.player_work().revision(),
            combat: state.combat().revision(),
            production: state.production().revision(),
            mining: state.mining().revision(),
        }
    }
}

#[must_use]
pub struct ValidatedMachineClutch {
    action: PlayerActionGuard,
    expected: Snapshot,
    machine: EquipmentId,
    disengaged: bool,
}

impl ValidatedMachineClutch {
    pub fn commit(self, state: &mut AppState) -> Result<(), MachineClutchError> {
        if self.expected != Snapshot::capture(state) || self.action.precheck(state).is_err() {
            return Err(MachineClutchError::Stale);
        }
        if !state.can_spend_equipment_revisions(1) {
            return Err(MachineClutchError::RevisionExhausted);
        }
        state.equipment_state_mut().apply_machine_clutch(
            self.machine,
            self.disengaged,
            self.expected.equipment + 1,
        );
        Ok(())
    }
}

pub fn validate_machine_clutch(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    disengaged: bool,
) -> Result<ValidatedMachineClutch, MachineClutchError> {
    let action =
        validate_player_action(state).map_err(|_| MachineClutchError::PlayerUnavailable)?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(MachineClutchError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(MachineClutchError::PreparedStrike);
    }
    if !player_stationary_placement_supported(registries, state)
        || state.logistics().player().is_none_or(|player| {
            let body = player.body();
            body.horizontal_velocity() != crate::spatial::HorizontalVelocity::ZERO
                || body.vertical_velocity() != crate::spatial::VerticalVelocity::ZERO
        })
    {
        return Err(MachineClutchError::NeedFixedFooting);
    }
    let position = state
        .player_observation_position()
        .ok_or(MachineClutchError::PlayerUnavailable)?;
    let record = state
        .equipment()
        .get_equipment(machine)
        .filter(|record| {
            has_machine_clutch(record.definition())
                && record.supported_by().is_none()
                && state.logistics().stationary_equipment_position(machine) == Some(position)
        })
        .ok_or(MachineClutchError::NotLocalMachine)?;
    if equipment_occupancy(state, machine).is_some() {
        return Err(MachineClutchError::MachineOccupied);
    }
    if record.clutch_disengaged() == disengaged {
        return Err(MachineClutchError::Unchanged);
    }
    if !state.can_spend_equipment_revisions(1) {
        return Err(MachineClutchError::RevisionExhausted);
    }
    Ok(ValidatedMachineClutch {
        action,
        expected: Snapshot::capture(state),
        machine,
        disengaged,
    })
}
