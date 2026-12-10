//! Pointed placement of carried equipment on actual terrain.
use crate::core::{state::AppState, time::ControlTick};
use crate::equipment::EquipmentId;
use crate::registry::Registries;
use crate::spatial::{CubeFace, HorizontalVelocity, ViewDirection, VoxelCoord};
use crate::world::{BlockStateId, PlayerBlockTargetError, raycast_player_block};

use super::{
    EquipmentCarryDirection, PlayerEquipmentCarryError, ValidatedPlayerEquipmentCarry,
    validate_drop_equipment,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerEquipmentPlacementError {
    Carry(PlayerEquipmentCarryError),
    Target(PlayerBlockTargetError),
    NoTarget,
    RequiresTopFace,
    DestinationBlocked { position: VoxelCoord },
    Unsupported { position: VoxelCoord },
    PlayerMoving,
    Stale,
}

impl std::fmt::Display for PlayerEquipmentPlacementError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Carry(error) => error.fmt(f),
            Self::Target(error) => error.fmt(f),
            Self::NoTarget => f.write_str("aim at the top of a reachable terrain block"),
            Self::RequiresTopFace => f.write_str("equipment placement requires a terrain top face"),
            Self::DestinationBlocked { position } => write!(
                f,
                "equipment placement site ({},{},{}) is occupied",
                position.x(),
                position.y(),
                position.z()
            ),
            Self::Unsupported { position } => write!(
                f,
                "equipment placement site ({},{},{}) needs unreserved fixed footing",
                position.x(),
                position.y(),
                position.z()
            ),
            Self::PlayerMoving => f.write_str("stand still before placing equipment"),
            Self::Stale => f.write_str("equipment placement changed; inspect again"),
        }
    }
}

impl std::error::Error for PlayerEquipmentPlacementError {}

/// The same drop transaction owns the equipment and pack-capacity changes.
/// The additional placement guard binds the exact visible destination.
#[must_use]
pub struct ValidatedPlayerEquipmentPlacement {
    carry: ValidatedPlayerEquipmentCarry,
    direction: ViewDirection,
    destination: VoxelCoord,
    expected_control: ControlTick,
}

impl ValidatedPlayerEquipmentPlacement {
    #[must_use]
    pub const fn destination(&self) -> VoxelCoord {
        self.destination
    }

    pub fn commit(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<VoxelCoord, PlayerEquipmentPlacementError> {
        if state.control_tick() != self.expected_control
            || placement_site(registries, state, self.direction).ok() != Some(self.destination)
        {
            return Err(PlayerEquipmentPlacementError::Stale);
        }
        self.carry
            .commit(state)
            .map_err(|_| PlayerEquipmentPlacementError::Stale)?;
        Ok(self.destination)
    }
}

fn placement_site(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Result<VoxelCoord, PlayerEquipmentPlacementError> {
    let hit = raycast_player_block(registries, state, direction)
        .map_err(PlayerEquipmentPlacementError::Target)?
        .ok_or(PlayerEquipmentPlacementError::NoTarget)?;
    if hit.face() != CubeFace::Top {
        return Err(PlayerEquipmentPlacementError::RequiresTopFace);
    }
    let position = hit
        .face()
        .adjacent_voxel(hit.voxel())
        .ok_or(PlayerEquipmentPlacementError::NoTarget)?;
    if state.world().block_at(position) != Some(BlockStateId::AIR)
        || crate::logistics::player_body_occupies_voxel(registries, state, position)
        || state.world().tree_trunk_at(position).is_some()
        || state.structures().has_embodied_member_at(position)
        || state.logistics().has_stationary_occupant_at(position)
        || state
            .surface()
            .available_resources_at(Some(position))
            .next()
            .is_some()
        || state.surface().rooted_biomass_occupies_voxel(position)
        || crate::kobolds::opening_kobold_occupies_voxel(state, position)
        || crate::kobolds::temple_caste_occupies_voxel(registries, state, position)
    {
        return Err(PlayerEquipmentPlacementError::DestinationBlocked { position });
    }
    if crate::world::generated_position_lacks_fixed_footing(registries, state, position) {
        return Err(PlayerEquipmentPlacementError::Unsupported { position });
    }
    Ok(position)
}

/// Place an already carried piece of equipment without walking onto its site.
/// Only the actual reachable top face and its clear air cell authorize placement.
pub fn validate_place_carried_equipment(
    registries: &Registries,
    state: &AppState,
    equipment: EquipmentId,
    direction: ViewDirection,
) -> Result<ValidatedPlayerEquipmentPlacement, PlayerEquipmentPlacementError> {
    let mut carry = validate_drop_equipment(registries, state, equipment)
        .map_err(PlayerEquipmentPlacementError::Carry)?;
    if state.logistics().has_pending_direct_action() {
        return Err(PlayerEquipmentPlacementError::Carry(
            PlayerEquipmentCarryError::PlayerBusy,
        ));
    }
    let body = state
        .logistics()
        .player()
        .expect("validated carried equipment")
        .body();
    if body.horizontal_velocity() != HorizontalVelocity::ZERO
        || body.vertical_velocity().nanometers_per_second() != 0
    {
        return Err(PlayerEquipmentPlacementError::PlayerMoving);
    }
    let destination = placement_site(registries, state, direction)?;
    carry.direction = EquipmentCarryDirection::Drop {
        position: destination,
    };
    Ok(ValidatedPlayerEquipmentPlacement {
        carry,
        direction,
        destination,
        expected_control: state.control_tick(),
    })
}
