//! Ray-authorized pickup of a unique nearby stationary item.
use crate::core::{state::AppState, time::ControlTick};
use crate::equipment::EquipmentId;
use crate::registry::Registries;
use crate::spatial::{HorizontalVelocity, ViewDirection, VoxelCoord};
use crate::world::raycast_player_air_voxel_with_reach;

use super::{
    CarryAccess, PlayerEquipmentCarryError, ValidatedPlayerEquipmentCarry, player_action,
    validate_pickup_equipment_with_access,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointedEquipmentPickupTarget {
    Unique {
        equipment: EquipmentId,
        position: VoxelCoord,
    },
    Ambiguous {
        count: usize,
    },
}

/// Only the first reachable occupied equipment cell is observed. The
/// player's own cell retains ordinary exact-local inventory/gathering use;
/// no implicit remote access or ID-based selection is granted.
pub fn project_pointed_equipment_pickup_target(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Option<PointedEquipmentPickupTarget> {
    let player = state.player_observation_position()?;
    raycast_player_air_voxel_with_reach(registries, state, direction, u32::MAX, |position, _| {
        if position == player {
            return None;
        }
        let mut equipment = state.logistics().equipment_at(position);
        let first = equipment.next()?;
        let additional = equipment.count();
        Some(if additional == 0 {
            PointedEquipmentPickupTarget::Unique {
                equipment: first,
                position,
            }
        } else {
            PointedEquipmentPickupTarget::Ambiguous {
                count: additional + 1,
            }
        })
    })
    .ok()
    .flatten()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerEquipmentPickupError {
    Carry(PlayerEquipmentCarryError),
    NoTarget,
    Ambiguous { count: usize },
    PlayerMoving,
    Stale,
}

impl std::fmt::Display for PlayerEquipmentPickupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Carry(error) => error.fmt(f),
            Self::NoTarget => f.write_str("no visibly reachable equipment target"),
            Self::Ambiguous { count } => write!(
                f,
                "{count} items overlap; approach and take the exact item through inventory"
            ),
            Self::PlayerMoving => {
                f.write_str("stand still on fixed ground before taking equipment")
            }
            Self::Stale => f.write_str("pointed equipment pickup changed; inspect again"),
        }
    }
}
impl std::error::Error for PlayerEquipmentPickupError {}

#[must_use]
pub struct ValidatedPointedEquipmentPickup {
    carry: ValidatedPlayerEquipmentCarry,
    target: PointedEquipmentPickupTarget,
    direction: ViewDirection,
    expected_control: ControlTick,
}

impl ValidatedPointedEquipmentPickup {
    pub fn commit(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<EquipmentId, PlayerEquipmentPickupError> {
        if state.control_tick() != self.expected_control
            || !crate::logistics::player_stationary_placement_supported(registries, state)
            || project_pointed_equipment_pickup_target(registries, state, self.direction)
                != Some(self.target)
        {
            return Err(PlayerEquipmentPickupError::Stale);
        }
        let PointedEquipmentPickupTarget::Unique { equipment, .. } = self.target else {
            unreachable!("validated pickup must have unique equipment")
        };
        self.carry
            .commit(state)
            .map_err(|_| PlayerEquipmentPickupError::Stale)?;
        Ok(equipment)
    }
}

/// Use the existing pickup transaction; only the source access proof differs.
/// All capacity, mounting, occupancy and survival guards remain canonical.
pub fn validate_pointed_equipment_pickup(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Result<ValidatedPointedEquipmentPickup, PlayerEquipmentPickupError> {
    let _guard = player_action(state).map_err(PlayerEquipmentPickupError::Carry)?;
    let target = project_pointed_equipment_pickup_target(registries, state, direction)
        .ok_or(PlayerEquipmentPickupError::NoTarget)?;
    let (equipment, position) = match target {
        PointedEquipmentPickupTarget::Unique {
            equipment,
            position,
        } => (equipment, position),
        PointedEquipmentPickupTarget::Ambiguous { count } => {
            return Err(PlayerEquipmentPickupError::Ambiguous { count });
        }
    };
    let body = state.logistics().player().expect("validated player").body();
    if !crate::logistics::player_stationary_placement_supported(registries, state)
        || body.horizontal_velocity() != HorizontalVelocity::ZERO
        || body.vertical_velocity().nanometers_per_second() != 0
    {
        return Err(PlayerEquipmentPickupError::PlayerMoving);
    }
    if state.logistics().has_pending_direct_action() {
        return Err(PlayerEquipmentPickupError::Carry(
            PlayerEquipmentCarryError::PlayerBusy,
        ));
    }
    let carry = validate_pickup_equipment_with_access(
        registries,
        state,
        equipment,
        CarryAccess::Pointed(position),
    )
    .map_err(PlayerEquipmentPickupError::Carry)?;
    Ok(ValidatedPointedEquipmentPickup {
        carry,
        target,
        direction,
        expected_control: state.control_tick(),
    })
}
