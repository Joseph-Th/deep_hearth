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
use crate::labor::validate_player_attention;
use crate::player::validate_player_action;
use crate::registry::Registries;

use super::structural_execution::{validate_link_support, validate_remove_support};
use super::{
    StructuralCommitError, StructuralDamageEvent, StructuralElementId, StructuralLifecycle,
    StructuralMutationError, ValidatedStructuralMutation,
    available_player_local_structural_members, bounds_are_within_player_reach,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSupportTarget {
    Equipment(EquipmentId),
    Stockpile(StockpileId),
    Member(StructuralElementId),
}

impl Display for PlayerSupportTarget {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Equipment(id) => write!(f, "equipment #{}", id.value()),
            Self::Stockpile(id) => write!(f, "storage #{}", id.value()),
            Self::Member(id) => write!(f, "member #{}", id.value()),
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
    Structural(StructuralMutationError),
    MemberAttentionRequired,
    PendingInteraction,
    MemberChangeWouldDamage(Vec<StructuralDamageEvent>),
}

impl Display for PlayerSupportBlocker {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("support choice is no longer local or current"),
            Self::Equipment(error) => error.fmt(f),
            Self::Stockpile(error) => error.fmt(f),
            Self::Structural(error) => error.fmt(f),
            Self::MemberAttentionRequired => f.write_str(
                "stand still on fixed footing, finish work and lower any prepared strike",
            ),
            Self::PendingInteraction => f.write_str("resolve the queued interaction first"),
            Self::MemberChangeWouldDamage(events) => {
                f.write_str("blocked: support change would damage")?;
                for event in events {
                    write!(f, " member #{}", event.element().value())?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Debug)]
pub enum PlayerSupportExecutionError {
    Blocked(PlayerSupportBlocker),
    ObservationChanged,
    Equipment(EquipmentSupportCommitError),
    Stockpile(StockpileSupportCommitError),
    Structural(StructuralCommitError),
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
            Self::Structural(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PlayerSupportExecutionError {}
impl std::error::Error for PlayerSupportBlocker {}

enum SupportPlan {
    Equipment(ValidatedEquipmentSupportChange),
    Stockpile(ValidatedStockpileSupportChange),
    Member(ValidatedStructuralMutation),
}

impl SupportPlan {
    fn damage(&self) -> &[StructuralDamageEvent] {
        match self {
            Self::Equipment(plan) => plan.structural_analysis(),
            Self::Stockpile(plan) => plan.structural_analysis(),
            Self::Member(plan) => Some(plan.analysis()),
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
            Self::Member(plan) => plan
                .commit(state)
                .map(|_| ())
                .map_err(PlayerSupportExecutionError::Structural),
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

    /// A destructive detachment is a distinct operation from ordinary support
    /// reconfiguration. Only a currently observed damage-producing removal
    /// qualifies; an invalid or previously safe choice cannot authorize it.
    pub fn collapse_label(&self) -> Option<String> {
        let events = self.collapse_damage()?;
        let mut label = format!(
            "Collapse {} from member #{} | WARNING:",
            self.target,
            self.member.value()
        );
        use std::fmt::Write;
        for event in events {
            let (kind, id) = match event {
                StructuralDamageEvent::Cracked { element, .. } => ("crack", element),
                StructuralDamageEvent::Failed { element, .. } => ("fail", element),
            };
            let _ = write!(label, " {kind} #{}", id.value());
        }
        Some(label)
    }

    fn collapse_damage(&self) -> Option<&[StructuralDamageEvent]> {
        match (&self.target, self.mounting, self.assessment()) {
            (
                PlayerSupportTarget::Member(_),
                false,
                Err(PlayerSupportBlocker::MemberChangeWouldDamage(events)),
            ) if !events.is_empty() => Some(events),
            _ => None,
        }
    }

    /// Commit deliberate removal only if the live damage prediction is
    /// identical to the explicitly selected warning. Failed members retain
    /// their matter and remain available for separate ordinary recovery.
    pub fn execute_collapse(
        &self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(), PlayerSupportExecutionError> {
        let expected = self
            .collapse_damage()
            .ok_or(PlayerSupportExecutionError::ObservationChanged)?;
        let PlayerSupportTarget::Member(element) = self.target else {
            unreachable!("collapse choice must target a member");
        };
        validate_player_action(state)
            .map_err(|_| PlayerSupportExecutionError::Blocked(PlayerSupportBlocker::Unavailable))?;
        let plan = plan_member_support_change(registries, state, element, self.member, false)
            .map_err(PlayerSupportExecutionError::Blocked)?;
        if plan.analysis().damage_events() != expected {
            return Err(PlayerSupportExecutionError::ObservationChanged);
        }
        SupportPlan::Member(plan).commit(state)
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
            PlayerSupportTarget::Member(id) => {
                let plan =
                    plan_member_support_change(registries, state, id, self.member, self.mounting)?;
                if !plan.analysis().damage_events().is_empty() {
                    return Err(PlayerSupportBlocker::MemberChangeWouldDamage(
                        plan.analysis().damage_events().to_vec(),
                    ));
                }
                Ok(SupportPlan::Member(plan))
            }
        }
    }
}

impl Display for PlayerSupportOption {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let (verb, preposition) = match (self.target, self.mounting) {
            (PlayerSupportTarget::Member(_), true) => ("Link", "to"),
            (PlayerSupportTarget::Member(_), false) => ("Detach", "from"),
            (_, true) => ("Mount", "on"),
            (_, false) => ("Unmount", "from"),
        };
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

/// Discover co-located stationary custody and reachable member load paths.
/// Failed supports remain discoverable for unloading and detachment.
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
    append_member_support_options(registries, state, &mut options);
    options
}

/// Reconfigure only an existing, reachable face contact. Neither movement
/// of a member nor creation of a new joint material is modeled here.
/// Return the canonical consequences for safe or explicitly destructive detachment.
fn plan_member_support_change(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    support: StructuralElementId,
    linking: bool,
) -> Result<ValidatedStructuralMutation, PlayerSupportBlocker> {
    let _ = validate_player_attention(registries, state)
        .map_err(|_| PlayerSupportBlocker::MemberAttentionRequired)?;
    if state.logistics().has_pending_direct_action() {
        return Err(PlayerSupportBlocker::PendingInteraction);
    }
    let structures = state.structures();
    let target = structures
        .get_element(element)
        .ok_or(PlayerSupportBlocker::Unavailable)?;
    let bearing = structures
        .get_element(support)
        .ok_or(PlayerSupportBlocker::Unavailable)?;
    if (target.lifecycle() != StructuralLifecycle::Active
        && (linking || target.lifecycle() != StructuralLifecycle::Failed))
        || target.is_grounded()
        || (linking && bearing.lifecycle() != StructuralLifecycle::Active)
        || !bounds_are_within_player_reach(registries, state, target.bounds())
        || !bounds_are_within_player_reach(registries, state, bearing.bounds())
    {
        return Err(PlayerSupportBlocker::Unavailable);
    }
    if !state.can_spend_structure_revisions(1) {
        return Err(PlayerSupportBlocker::Structural(
            StructuralMutationError::RevisionExhausted,
        ));
    }
    if linking {
        validate_link_support(registries, state, element, support)
    } else {
        validate_remove_support(registries, state, element, support)
    }
    .map_err(PlayerSupportBlocker::Structural)
}

fn append_member_support_options(
    registries: &Registries,
    state: &AppState,
    options: &mut Vec<PlayerSupportOption>,
) {
    let local = available_player_local_structural_members(registries, state);
    for target in local.iter().filter(|member| {
        member.lifecycle() != StructuralLifecycle::Planned && !member.is_grounded()
    }) {
        for support in &local {
            if support.id() == target.id() || !target.bounds().has_face_contact(support.bounds()) {
                continue;
            }
            let linked = state
                .structures()
                .supports(target.id())
                .is_some_and(|mut ids| ids.any(|id| id == support.id()));
            if linked
                || (target.lifecycle() == StructuralLifecycle::Active
                    && support.lifecycle() == StructuralLifecycle::Active)
            {
                options.push(observe(
                    registries,
                    state,
                    PlayerSupportTarget::Member(target.id()),
                    support.id(),
                    !linked,
                ));
            }
        }
    }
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
