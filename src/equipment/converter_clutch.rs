//! Exact-local control of the integral shaft converter clutch.

use std::fmt::{Display, Formatter};

use crate::content::{EQUIPMENT_SHAFT_DYNAMO, EQUIPMENT_SHAFT_MOTOR};
use crate::core::time::ControlTick;
use crate::logistics::player_stationary_placement_supported;
use crate::player::{PlayerActionGuard, validate_player_action};
use crate::{AppState, Registries};

use super::{EquipmentDefinitionId, EquipmentId, equipment_occupancy};

pub(super) const fn is_shaft_converter(definition: EquipmentDefinitionId) -> bool {
    matches!(definition, EQUIPMENT_SHAFT_DYNAMO | EQUIPMENT_SHAFT_MOTOR)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConverterClutchError {
    PlayerUnavailable,
    PlayerBusy,
    PreparedStrike,
    NeedFixedFooting,
    NotLocalConverter,
    MachineOccupied,
    Unchanged,
    RevisionExhausted,
    Stale,
}

impl Display for ConverterClutchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerUnavailable => "a living admitted player is required",
            Self::PlayerBusy => "finish current or queued work before operating the clutch",
            Self::PreparedStrike => "cancel the prepared strike before operating the clutch",
            Self::NeedFixedFooting => "stand still on fixed ground to operate the clutch",
            Self::NotLocalConverter => "approach a grounded shaft dynamo or motor in your cell",
            Self::MachineOccupied => "converter is occupied by other work",
            Self::Unchanged => "clutch is already in that position",
            Self::RevisionExhausted => "equipment revision space exhausted",
            Self::Stale => "clutch action became stale; inspect the converter again",
        })
    }
}

impl std::error::Error for ConverterClutchError {}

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
pub struct ValidatedConverterClutch {
    action: PlayerActionGuard,
    expected: Snapshot,
    machine: EquipmentId,
    disengaged: bool,
}

impl ValidatedConverterClutch {
    pub fn commit(self, state: &mut AppState) -> Result<(), ConverterClutchError> {
        if self.expected != Snapshot::capture(state) || self.action.precheck(state).is_err() {
            return Err(ConverterClutchError::Stale);
        }
        if !state.can_spend_equipment_revisions(1) {
            return Err(ConverterClutchError::RevisionExhausted);
        }
        state.equipment_state_mut().apply_converter_clutch(
            self.machine,
            self.disengaged,
            self.expected.equipment + 1,
        );
        Ok(())
    }
}

pub fn validate_converter_clutch(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    disengaged: bool,
) -> Result<ValidatedConverterClutch, ConverterClutchError> {
    let action =
        validate_player_action(state).map_err(|_| ConverterClutchError::PlayerUnavailable)?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(ConverterClutchError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(ConverterClutchError::PreparedStrike);
    }
    if !player_stationary_placement_supported(registries, state)
        || state.logistics().player().is_none_or(|player| {
            let body = player.body();
            body.horizontal_velocity() != crate::spatial::HorizontalVelocity::ZERO
                || body.vertical_velocity() != crate::spatial::VerticalVelocity::ZERO
        })
    {
        return Err(ConverterClutchError::NeedFixedFooting);
    }
    let position = state
        .player_observation_position()
        .ok_or(ConverterClutchError::PlayerUnavailable)?;
    let record = state
        .equipment()
        .get_equipment(machine)
        .filter(|record| {
            is_shaft_converter(record.definition())
                && record.supported_by().is_none()
                && state.logistics().stationary_equipment_position(machine) == Some(position)
        })
        .ok_or(ConverterClutchError::NotLocalConverter)?;
    if equipment_occupancy(state, machine).is_some() {
        return Err(ConverterClutchError::MachineOccupied);
    }
    if record.converter_disengaged() == disengaged {
        return Err(ConverterClutchError::Unchanged);
    }
    if !state.can_spend_equipment_revisions(1) {
        return Err(ConverterClutchError::RevisionExhausted);
    }
    Ok(ValidatedConverterClutch {
        action,
        expected: Snapshot::capture(state),
        machine,
        disengaged,
    })
}
