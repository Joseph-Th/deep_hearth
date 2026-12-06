//! Exact local member recovery; owner validation still decides every action.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{FORM_LOG, STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER as HAND_SET};
use deep_hearth::material::CommodityKey;
use deep_hearth::structural::{
    StructuralElementId, StructuralLifecycle, available_player_local_structural_members,
    validate_cancel_player_structural_plan, validate_start_player_structural_construction,
    validate_start_player_structural_dismantling,
};

#[derive(Clone, Copy)]
pub(super) enum MemberAction {
    Finish(StructuralElementId),
    Dismantle(StructuralElementId),
    Cancel(StructuralElementId),
}

impl MemberAction {
    pub(super) fn needs_boundary(self) -> bool {
        !matches!(self, Self::Cancel(_))
    }

    pub(super) fn execute(self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Finish(id) => {
                let _ =
                    validate_start_player_structural_construction(reg, state, HAND_SET, id, &[])
                        .map_err(|e| e.to_string())?
                        .commit(state)
                        .map_err(|e| e.to_string())?;
                Ok(format!("Resumed member #{}", id.value()))
            }
            Self::Dismantle(id) => {
                let _ = validate_start_player_structural_dismantling(reg, state, id, HAND_SET)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Dismantling member #{}", id.value()))
            }
            Self::Cancel(id) => {
                let _ = validate_cancel_player_structural_plan(reg, state, id)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Cancelled empty plan #{}", id.value()))
            }
        }
    }
}

fn row<T, E: std::fmt::Display>(
    label: &str,
    icon: Icon,
    choice: MemberAction,
    result: Result<T, E>,
) -> CraftRow {
    let (status, action) = match result {
        Ok(_) => ("ready".to_owned(), Some(Action::Member(choice))),
        Err(error) => (error.to_string(), None),
    };
    CraftRow {
        label: format!("{label} | {status}"),
        icon,
        action,
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let reg = &scene.registries;
    let state = &scene.state;
    let Some(player) = state.logistics().player().map(|p| p.position()) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for member in available_player_local_structural_members(reg, state) {
        let id = member.id();
        let p = member.bounds().min();
        let commodity = member.embodied_material().first().map_or_else(
            || CommodityKey::new(member.material(), FORM_LOG),
            |trace| trace.profile().commodity(),
        );
        let icon = Icon::Material(commodity);
        let material = reg
            .materials()
            .get_material(member.material())
            .map_or("material", |definition| definition.name());
        let shape = if member.geometry().covers_horizontal_footprint() {
            "panel"
        } else {
            "member"
        };
        let label = format!(
            "#{} {material} {shape} E{:+} Y{:+} S{:+}",
            id.value(),
            p.x() - player.x(),
            p.y() - player.y(),
            p.z() - player.z()
        );
        if member.embodied_mass().is_zero() {
            rows.push(row(
                &format!("Cancel {label}"),
                icon,
                MemberAction::Cancel(id),
                validate_cancel_player_structural_plan(reg, state, id),
            ));
            continue;
        }
        if member.lifecycle() == StructuralLifecycle::Planned {
            rows.push(row(
                &format!("Finish {label}"),
                icon,
                MemberAction::Finish(id),
                validate_start_player_structural_construction(reg, state, HAND_SET, id, &[]),
            ));
        }
        rows.push(row(
            &format!("Dismantle {label}"),
            icon,
            MemberAction::Dismantle(id),
            validate_start_player_structural_dismantling(reg, state, id, HAND_SET),
        ));
    }
    rows
}
