//! Actor-local structural load attachment choices. The equipment and inventory owners
//! retain all physical validation, accounting and commit authority.

use std::fmt::{self, Display, Formatter};

use crate::core::state::AppState;
use crate::equipment::{
    EquipmentId, EquipmentSupportCommitError, EquipmentSupportError,
    ValidatedEquipmentSupportChange, validate_mount_equipment, validate_unmount_equipment,
};
use crate::inventory::{
    StockpileId, StockpileSupportCommitError, StockpileSupportError,
    ValidatedStockpileSupportChange, validate_mount_stockpile, validate_unmount_stockpile,
};
use crate::player::validate_player_action;
use crate::registry::Registries;

use super::{StructuralDamageEvent, StructuralElementId, StructuralLifecycle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSupportTarget {
    Equipment(EquipmentId),
    Stockpile(StockpileId),
}

impl Display for PlayerSupportTarget {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Equipment(id) => write!(f, "equipment #{}", id.value()),
            Self::Stockpile(id) => write!(f, "storage #{}", id.value()),
        }
    }
}

/// The observation is deliberately not a commit token. A menu may retain it
/// across ticks, so executing it must reproduce the projected damage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerSupportOption {
    target: PlayerSupportTarget,
    member: StructuralElementId,
    mounting: bool,
    assessment: Result<Vec<StructuralDamageEvent>, PlayerSupportBlocker>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerSupportBlocker {
    Unavailable,
    Equipment(EquipmentSupportError),
    Stockpile(StockpileSupportError),
}

impl Display for PlayerSupportBlocker {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("support choice is no longer local or current"),
            Self::Equipment(error) => error.fmt(f),
            Self::Stockpile(error) => error.fmt(f),
        }
    }
}

#[derive(Debug)]
pub enum PlayerSupportExecutionError {
    Blocked(PlayerSupportBlocker),
    ObservationChanged,
    Equipment(EquipmentSupportCommitError),
    Stockpile(StockpileSupportCommitError),
}

impl Display for PlayerSupportExecutionError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blocked(error) => error.fmt(f),
            Self::ObservationChanged => {
                f.write_str("support consequences changed; refresh choices")
            }
            Self::Equipment(error) => error.fmt(f),
            Self::Stockpile(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PlayerSupportExecutionError {}
impl std::error::Error for PlayerSupportBlocker {}

enum SupportPlan {
    Equipment(ValidatedEquipmentSupportChange),
    Stockpile(ValidatedStockpileSupportChange),
}

impl SupportPlan {
    fn damage(&self) -> &[StructuralDamageEvent] {
        match self {
            Self::Equipment(plan) => plan.structural_analysis(),
            Self::Stockpile(plan) => plan.structural_analysis(),
        }
        .map_or(&[], super::StructuralAnalysis::damage_events)
    }

    fn commit(self, state: &mut AppState) -> Result<(), PlayerSupportExecutionError> {
        match self {
            Self::Equipment(plan) => plan
                .commit(state)
                .map(|_| ())
                .map_err(PlayerSupportExecutionError::Equipment),
            Self::Stockpile(plan) => plan
                .commit(state)
                .map(|_| ())
                .map_err(PlayerSupportExecutionError::Stockpile),
        }
    }
}

impl PlayerSupportOption {
    pub const fn target(&self) -> PlayerSupportTarget {
        self.target
    }
    pub const fn member(&self) -> StructuralElementId {
        self.member
    }
    pub const fn mounting(&self) -> bool {
        self.mounting
    }

    pub fn assessment(&self) -> Result<&[StructuralDamageEvent], &PlayerSupportBlocker> {
        self.assessment.as_deref()
    }

    /// A previously blocked choice or changed damage prediction is never
    /// silently authorized. All actual changes still use the owning validators.
    pub fn execute(
        &self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(), PlayerSupportExecutionError> {
        let plan = self
            .plan(registries, state)
            .map_err(PlayerSupportExecutionError::Blocked)?;
        if self.assessment().ok() != Some(plan.damage()) {
            return Err(PlayerSupportExecutionError::ObservationChanged);
        }
        plan.commit(state)
    }

    fn plan(
        &self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<SupportPlan, PlayerSupportBlocker> {
        if validate_player_action(state).is_err() {
            return Err(PlayerSupportBlocker::Unavailable);
        }
        let expected = if self.mounting {
            None
        } else {
            Some(self.member)
        };
        match self.target {
            PlayerSupportTarget::Equipment(id) => {
                let record = state
                    .available_local_equipment()
                    .find(|record| record.id() == id)
                    .ok_or(PlayerSupportBlocker::Unavailable)?;
                if record.supported_by() != expected {
                    return Err(PlayerSupportBlocker::Unavailable);
                }
                let result = if self.mounting {
                    validate_mount_equipment(registries, state, id, self.member)
                } else {
                    validate_unmount_equipment(registries, state, id)
                };
                result
                    .map(SupportPlan::Equipment)
                    .map_err(PlayerSupportBlocker::Equipment)
            }
            PlayerSupportTarget::Stockpile(id) => {
                let record = state
                    .available_local_ground_stockpiles()
                    .find(|record| record.id() == id)
                    .ok_or(PlayerSupportBlocker::Unavailable)?;
                if record.supported_by() != expected {
                    return Err(PlayerSupportBlocker::Unavailable);
                }
                let result = if self.mounting {
                    validate_mount_stockpile(registries, state, id, self.member)
                } else {
                    validate_unmount_stockpile(registries, state, id)
                };
                result
                    .map(SupportPlan::Stockpile)
                    .map_err(PlayerSupportBlocker::Stockpile)
            }
        }
    }
}

impl Display for PlayerSupportOption {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let verb = if self.mounting { "Mount" } else { "Unmount" };
        let preposition = if self.mounting { "on" } else { "from" };
        write!(
            f,
            "{verb} {} {preposition} member #{} | ",
            self.target,
            self.member.value()
        )?;
        match self.assessment() {
            Ok([]) => f.write_str("ready"),
            Ok(events) => {
                f.write_str("WARNING:")?;
                for event in events {
                    let (kind, id) = match event {
                        StructuralDamageEvent::Cracked { element, .. } => ("crack", element),
                        StructuralDamageEvent::Failed { element, .. } => ("fail", element),
                    };
                    write!(f, " {kind} #{}", id.value())?;
                }
                Ok(())
            }
            Err(error) => error.fmt(f),
        }
    }
}

/// Discover only co-located stationary custody and structural members covering
/// the player's voxel. A failed support remains discoverable for unloading.
pub fn player_structural_support_options(
    registries: &Registries,
    state: &AppState,
) -> Vec<PlayerSupportOption> {
    let Some(position) = state.player_observation_position() else {
        return Vec::new();
    };
    if validate_player_action(state).is_err() {
        return Vec::new();
    }
    let members: Vec<_> = state
        .structures()
        .elements_covering(position)
        .filter(|member| member.lifecycle() == StructuralLifecycle::Active)
        .map(|member| member.id())
        .collect();
    let equipment = state
        .available_local_equipment()
        .filter(|record| !state.logistics().is_equipment_carried(record.id()))
        .map(|record| {
            (
                PlayerSupportTarget::Equipment(record.id()),
                record.supported_by(),
            )
        });
    let storage = state.available_local_ground_stockpiles().map(|record| {
        (
            PlayerSupportTarget::Stockpile(record.id()),
            record.supported_by(),
        )
    });
    let mut options = Vec::new();
    for (target, support) in equipment.chain(storage) {
        if let Some(member) = support {
            options.push(observe(registries, state, target, member, false));
        } else {
            for &member in &members {
                options.push(observe(registries, state, target, member, true));
            }
        }
    }
    options
}

fn observe(
    registries: &Registries,
    state: &AppState,
    target: PlayerSupportTarget,
    member: StructuralElementId,
    mounting: bool,
) -> PlayerSupportOption {
    let mut option = PlayerSupportOption {
        target,
        member,
        mounting,
        assessment: Err(PlayerSupportBlocker::Unavailable),
    };
    option.assessment = option
        .plan(registries, state)
        .map(|plan| plan.damage().to_vec());
    option
}
