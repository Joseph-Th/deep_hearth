//! Exact local member recovery and carried or stored worksite construction.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{
    FORM_BOARD, FORM_HANDLE, FORM_LOG, MATERIAL_WOOD,
    STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER as HAND_SET,
};
use deep_hearth::inventory::{MaterialStackChoice, StockpileId, resolve_material_stack_choice};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::CommodityKey;
use deep_hearth::simulation::{SecondaryActionOutcome, validate_start_player_timber_at};
use deep_hearth::spatial::{CubeFace, VoxelCoord};
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralConstructionError,
    PlayerSupportOption, StructuralElementId, StructuralLifecycle,
    available_player_local_structural_members, player_structural_support_options,
    validate_cancel_player_structural_plan, validate_start_player_structural_construction,
    validate_start_player_structural_dismantling, validate_start_player_structural_dismantling_to,
};

#[derive(Clone)]
pub(super) enum MemberAction {
    Support(PlayerSupportOption),
    Finish(StructuralElementId),
    Dismantle(StructuralElementId, Option<StockpileId>),
    Cancel(StructuralElementId),
    Build(MaterialStackChoice, VoxelCoord),
}

impl MemberAction {
    pub(super) fn needs_boundary(&self) -> bool {
        !matches!(self, Self::Cancel(_) | Self::Support(_))
    }

    pub(super) fn execute(self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Support(option) => {
                option.execute(reg, state).map_err(|e| e.to_string())?;
                Ok(format!("Completed: {option}"))
            }
            Self::Finish(id) => {
                let _ =
                    validate_start_player_structural_construction(reg, state, HAND_SET, id, &[])
                        .map_err(|e| e.to_string())?
                        .commit(state)
                        .map_err(|e| e.to_string())?;
                Ok(format!("Resumed member #{}", id.value()))
            }
            Self::Dismantle(id, destination) => {
                let _ = validate_start_player_structural_dismantling_to(
                    reg,
                    state,
                    id,
                    HAND_SET,
                    destination,
                )
                .map_err(|e| e.to_string())?
                .commit(state)
                .map_err(|e| e.to_string())?;
                let destination = destination.map_or_else(
                    || "pack".to_owned(),
                    |pile| format!("storage #{}", pile.value()),
                );
                Ok(format!(
                    "Dismantling member #{} into {destination}",
                    id.value()
                ))
            }
            Self::Cancel(id) => {
                let _ = validate_cancel_player_structural_plan(reg, state, id)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Cancelled empty plan #{}", id.value()))
            }
            Self::Build(choice, position) => {
                let stack =
                    resolve_material_stack_choice(reg, state, choice).map_err(|e| e.to_string())?;
                let source = if state
                    .logistics()
                    .player()
                    .is_some_and(|player| player.carried_stockpile() == stack.stockpile())
                {
                    "pack"
                } else {
                    "local storage"
                };
                let plan = validate_start_player_timber_at(reg, state, &stack, position)
                    .map_err(|error| placement_blocker(&error))?;
                let _ = plan.commit(state).map_err(|e| e.to_string())?;
                Ok(format!(
                    "Building at ({},{},{}) from {source}",
                    position.x(),
                    position.y(),
                    position.z()
                ))
            }
        }
    }
}

fn placement_blocker(outcome: &SecondaryActionOutcome) -> String {
    match outcome {
        SecondaryActionOutcome::StructuralPlacementRejected(error) => error.to_string(),
        _ => format!("{outcome:?}"),
    }
}

const SIDES: [CubeFace; 4] = [
    CubeFace::North,
    CubeFace::South,
    CubeFace::East,
    CubeFace::West,
];

/// Offer nearby ground cells, one-cell terraces and faces of reachable active
/// supports. Every candidate still goes through the exact placement owner.
fn local_build_candidates(
    scene: &Scene,
    player: VoxelCoord,
) -> std::collections::BTreeSet<VoxelCoord> {
    let mut candidates = std::collections::BTreeSet::new();
    for neighbor in SIDES
        .into_iter()
        .filter_map(|face| face.adjacent_voxel(player))
    {
        candidates.insert(neighbor);
        candidates.extend(
            [CubeFace::Top, CubeFace::Bottom]
                .into_iter()
                .filter_map(|face| face.adjacent_voxel(neighbor)),
        );
    }
    for member in available_player_local_structural_members(&scene.registries, &scene.state) {
        if member.lifecycle() == StructuralLifecycle::Active {
            let cell = member.bounds().min();
            candidates.extend(
                SIDES
                    .into_iter()
                    .chain([CubeFace::Top, CubeFace::Bottom])
                    .filter_map(|face| face.adjacent_voxel(cell)),
            );
        }
    }
    candidates
}

fn append_build_rows(scene: &Scene, player: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let Ok(inventory) = project_player_inventory(reg, state) else {
        return;
    };
    let candidates = local_build_candidates(scene, player);
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        for (index, stack) in pile.stacks().iter().enumerate() {
            let commodity = stack.commodity();
            if commodity.material() != MATERIAL_WOOD {
                continue;
            }
            let kind = match commodity.form() {
                FORM_LOG => "framing",
                FORM_BOARD => "panel",
                FORM_HANDLE => "roller",
                _ => continue,
            };
            let icon = Icon::Material(commodity);
            if state
                .inventory()
                .get_stockpile(pile.stockpile())
                .is_some_and(|record| record.supported_by().is_some())
            {
                rows.push(CraftRow {
                    label: format!(
                        "Supply #{0}:{1} {kind} mounted | withdraw before building",
                        pile.stockpile().value(),
                        index + 1
                    ),
                    icon,
                    action: None,
                });
                continue;
            }
            for &position in &candidates {
                let result = validate_start_player_timber_at(reg, state, stack, position);
                let status = match &result {
                    Ok(_) => "ready".to_owned(),
                    Err(SecondaryActionOutcome::StructuralPlacementRejected(
                        PlayerGroundedStructuralConstructionError::Construction(
                            PlayerStructuralConstructionError::Work(error),
                        ),
                    )) => error.to_string(),
                    _ => continue,
                };
                let source = if pile.stockpile() == inventory.carried().stockpile() {
                    format!("P:{}", index + 1)
                } else {
                    format!("#{}:{}", pile.stockpile().value(), index + 1)
                };
                let label = format!(
                    "Build {kind} E{:+} Y{:+} S{:+} from {source} | {status}",
                    position.x() - player.x(),
                    position.y() - player.y(),
                    position.z() - player.z(),
                );
                rows.push(CraftRow {
                    label,
                    icon,
                    action: result
                        .ok()
                        .map(|_| Action::Member(MemberAction::Build(stack.choice(), position))),
                });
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
    let inventory = project_player_inventory(reg, state).ok();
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
            MemberAction::Dismantle(id, None),
            validate_start_player_structural_dismantling(reg, state, id, HAND_SET),
        ));
        if let Some(inventory) = &inventory {
            for pile in inventory.local_containers() {
                let destination = pile.stockpile();
                rows.push(row(
                    &format!("Dismantle {label} > #{}", destination.value()),
                    icon,
                    MemberAction::Dismantle(id, Some(destination)),
                    validate_start_player_structural_dismantling_to(
                        reg,
                        state,
                        id,
                        HAND_SET,
                        Some(destination),
                    ),
                ));
            }
        }
    }
    for option in player_structural_support_options(reg, state) {
        let icon = state.structures().get_element(option.member()).map_or_else(
            || Icon::Material(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
            |member| Icon::Material(CommodityKey::new(member.material(), FORM_LOG)),
        );
        let label = option.to_string();
        let action = option
            .assessment()
            .is_ok()
            .then_some(Action::Member(MemberAction::Support(option)));
        rows.push(CraftRow {
            label,
            icon,
            action,
        });
    }
    append_build_rows(scene, player, &mut rows);
    rows
}
