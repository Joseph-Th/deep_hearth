//! Exact local member recovery and carried or stored worksite construction.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{
    BasicStructuralMember, FORM_LOG, MATERIAL_WOOD,
    STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER as HAND_SET,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{
    MaterialStackChoice, MaterialStackProjection, StockpileId, resolve_material_stack_choice,
};
use deep_hearth::logistics::{
    PlayerOverheadCoverFootprint, PlayerPanelCoverRelation, project_player_inventory,
    project_player_overhead_cover_footprint,
};
use deep_hearth::material::CommodityKey;
use deep_hearth::simulation::{
    SecondaryActionOutcome, player_member_placement_candidates, player_terrain_span_candidates,
    validate_start_player_member_at, validate_start_player_oriented_member_at,
};
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralConstructionError,
    PlayerSupportOption, StructuralElementId, StructuralLifecycle,
    available_player_local_structural_members, player_structural_support_options,
    validate_cancel_player_structural_plan, validate_channel_gate_change,
    validate_conductor_switch_change, validate_shaft_coupling_change,
    validate_start_player_structural_construction, validate_start_player_structural_dismantling,
    validate_start_player_structural_dismantling_to, validate_timber_gate_change,
};
use deep_hearth::world::{
    aim_at_backfill_target, available_player_backfill_targets, backfill_terrain_from_stack,
    project_terrain_backfill_from_stack,
};

#[derive(Clone)]
pub(super) enum MemberAction {
    Support(PlayerSupportOption),
    CollapseSupport(PlayerSupportOption),
    Finish(StructuralElementId),
    Dismantle(StructuralElementId, Option<StockpileId>),
    Cancel(StructuralElementId),
    Gate(StructuralElementId, bool),
    Switch(StructuralElementId, bool),
    ShaftCoupling(StructuralElementId, bool),
    TimberGate(StructuralElementId, bool),
    Build(
        MaterialStackChoice,
        VoxelCoord,
        Option<BasicStructuralMember>,
    ),
    Backfill(MaterialStackChoice, VoxelCoord),
}

impl MemberAction {
    pub(super) fn supports_exact_mass(&self) -> bool {
        matches!(self, Self::Backfill(_, _))
    }

    pub(super) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        let Self::Backfill(choice, target) = self else {
            return Err("Select a terrain backfill row".to_owned());
        };
        execute_backfill(scene, *choice, *target, Some(mass))
    }

    pub(super) fn needs_boundary(&self) -> bool {
        !matches!(
            self,
            Self::Cancel(_)
                | Self::Support(_)
                | Self::CollapseSupport(_)
                | Self::Gate(_, _)
                | Self::Switch(_, _)
                | Self::ShaftCoupling(_, _)
                | Self::TimberGate(_, _)
                | Self::Backfill(_, _)
        )
    }

    pub(super) fn execute(self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Support(option) => {
                option.execute(reg, state).map_err(|e| e.to_string())?;
                Ok(format!("Completed: {option}"))
            }
            Self::CollapseSupport(option) => {
                let label = option
                    .collapse_label()
                    .ok_or("Collapse observation is no longer available")?;
                option
                    .execute_collapse(reg, state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Completed: {label}"))
            }
            Self::Gate(id, closed) => {
                validate_channel_gate_change(reg, state, id, closed)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Channel #{} gate {}",
                    id.value(),
                    if closed { "closed" } else { "opened" }
                ))
            }
            Self::Switch(id, open) => {
                validate_conductor_switch_change(reg, state, id, open)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Conductor #{} switch {}",
                    id.value(),
                    if open {
                        "opened (isolated)"
                    } else {
                        "closed (connected)"
                    }
                ))
            }
            Self::ShaftCoupling(id, disengaged) => {
                validate_shaft_coupling_change(reg, state, id, disengaged)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Shaft #{} coupling {}",
                    id.value(),
                    if disengaged { "disengaged" } else { "engaged" }
                ))
            }
            Self::TimberGate(id, open) => {
                validate_timber_gate_change(reg, state, id, open)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "Timber gate #{} {}",
                    id.value(),
                    if open { "opened" } else { "closed" }
                ))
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
                .map_err(|e| crate::feedback::dismantling_blocker(&e))?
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
            Self::Build(choice, position, oriented) => {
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
                let plan = if let Some(kind) = oriented {
                    validate_start_player_oriented_member_at(reg, state, &stack, position, kind)
                } else {
                    validate_start_player_member_at(reg, state, &stack, position)
                }
                .map_err(|error| placement_blocker(&error))?;
                let _ = plan.commit(state).map_err(|e| e.to_string())?;
                let label = oriented.map_or("member", BasicStructuralMember::name);
                Ok(format!(
                    "Building {label} at ({},{},{}) from {source}",
                    position.x(),
                    position.y(),
                    position.z()
                ))
            }
            Self::Backfill(choice, target) => execute_backfill(scene, choice, target, None),
        }
    }
}

fn execute_backfill(
    scene: &mut Scene,
    choice: MaterialStackChoice,
    target: VoxelCoord,
    mass: Option<Mass>,
) -> Result<String, String> {
    let reg = &scene.registries;
    let state = &mut scene.state;
    let stack = resolve_material_stack_choice(reg, state, choice).map_err(|e| e.to_string())?;
    let aim = aim_at_backfill_target(reg, state, target).map_err(|e| e.to_string())?;
    let receipt =
        backfill_terrain_from_stack(reg, state, &stack, aim, mass).map_err(|e| e.to_string())?;
    Ok(format!(
        "Backfilled {} g | {} g missing",
        super::geology_menu::grams(receipt.added),
        super::geology_menu::grams(receipt.remaining_deficit)
    ))
}

fn placement_blocker(outcome: &SecondaryActionOutcome) -> String {
    match outcome {
        SecondaryActionOutcome::StructuralPlacementRejected(error) => error.to_string(),
        _ => format!("{outcome:?}"),
    }
}

struct MemberBuildSite<'a> {
    scene: &'a Scene,
    player: VoxelCoord,
    candidates: std::collections::BTreeSet<VoxelCoord>,
    footprint: Option<PlayerOverheadCoverFootprint>,
}

impl MemberBuildSite<'_> {
    fn append_stack_rows(
        &self,
        stack: &MaterialStackProjection,
        source: &str,
        rows: &mut Vec<CraftRow>,
    ) {
        let reg = &self.scene.registries;
        let state = &self.scene.state;
        let commodity = stack.commodity();
        let Some(member) = BasicStructuralMember::from_commodity(commodity) else {
            return;
        };
        let kind = match member {
            BasicStructuralMember::Post => "framing",
            BasicStructuralMember::Panel => "panel",
            BasicStructuralMember::Roller => "roller",
            BasicStructuralMember::Conductor => "conductor",
            BasicStructuralMember::GearedJunction => "geared junction",
            BasicStructuralMember::Channel => "water channel",
            BasicStructuralMember::StoneColumn => "stone column",
            BasicStructuralMember::WallX
            | BasicStructuralMember::WallZ
            | BasicStructuralMember::SpanX
            | BasicStructuralMember::SpanZ
            | BasicStructuralMember::GateX
            | BasicStructuralMember::GateZ => {
                unreachable!("board stock defaults to panels")
            }
        };
        let icon = Icon::Material(commodity);
        let supply = |detail: String| CraftRow {
            label: format!("Supply {source} {kind} {detail}"),
            icon,
            action: None,
        };
        if state
            .inventory()
            .get_stockpile(stack.stockpile())
            .is_some_and(|record| record.supported_by().is_some())
        {
            rows.push(supply("mounted | withdraw before building".to_owned()));
            return;
        }
        let Ok(required) = member.required_mass(reg.materials()) else {
            return;
        };
        if stack.mass() < required {
            rows.push(CraftRow {
                label: format!(
                    "Supply {source} {kind}: need {} g | have {} g",
                    super::geology_menu::grams(required),
                    super::geology_menu::grams(stack.mass()),
                ),
                icon,
                action: None,
            });
            if member == BasicStructuralMember::Panel
                && BasicStructuralMember::GateX
                    .required_mass(reg.materials())
                    .is_ok_and(|mass| stack.mass() >= mass)
            {
                self.append_oriented_rows(stack, source, rows);
            }
            return;
        }
        let first = rows.len();
        for &position in &self.candidates {
            let result = validate_start_player_member_at(reg, state, stack, position);
            let status = match &result {
                Ok(_) => self.ready_label(member, position).to_owned(),
                Err(SecondaryActionOutcome::StructuralPlacementRejected(
                    PlayerGroundedStructuralConstructionError::Construction(
                        PlayerStructuralConstructionError::Work(error),
                    ),
                )) => error.to_string(),
                _ => continue,
            };
            let label = format!(
                "Build {kind} E{:+} Y{:+} S{:+} from {source} | {status}",
                position.x() - self.player.x(),
                position.y() - self.player.y(),
                position.z() - self.player.z(),
            );
            rows.push(CraftRow {
                label,
                icon,
                action: result
                    .ok()
                    .map(|_| Action::Member(MemberAction::Build(stack.choice(), position, None))),
            });
        }
        if rows.len() == first {
            rows.push(supply("| no admissible cell - check supports".to_owned()));
        }
        if member == BasicStructuralMember::Panel {
            self.append_oriented_rows(stack, source, rows);
        }
    }

    fn append_oriented_rows(
        &self,
        stack: &MaterialStackProjection,
        source: &str,
        rows: &mut Vec<CraftRow>,
    ) {
        let walls = self.candidates.iter().flat_map(|&position| {
            [
                BasicStructuralMember::WallX,
                BasicStructuralMember::WallZ,
                BasicStructuralMember::GateX,
                BasicStructuralMember::GateZ,
            ]
            .into_iter()
            .map(move |kind| (position, kind))
        });
        for (position, kind) in walls.chain(player_terrain_span_candidates(
            &self.scene.registries,
            &self.scene.state,
        )) {
            if validate_start_player_oriented_member_at(
                &self.scene.registries,
                &self.scene.state,
                stack,
                position,
                kind,
            )
            .is_ok()
            {
                rows.push(CraftRow {
                    label: format!(
                        "Build {} E{:+} Y{:+} S{:+} from {source} | ready",
                        kind.name(),
                        position.x() - self.player.x(),
                        position.y() - self.player.y(),
                        position.z() - self.player.z()
                    ),
                    icon: Icon::Material(stack.commodity()),
                    action: Some(Action::Member(MemberAction::Build(
                        stack.choice(),
                        position,
                        Some(kind),
                    ))),
                });
            }
        }
    }

    fn ready_label(&self, member: BasicStructuralMember, position: VoxelCoord) -> &'static str {
        if member == BasicStructuralMember::Conductor {
            return "ready | joins level face contacts";
        }
        if member == BasicStructuralMember::Channel {
            return "ready | straight level run to lower vessel";
        }
        if member == BasicStructuralMember::GearedJunction {
            return "ready | turns level shafts 1:1";
        }
        if member != BasicStructuralMember::Panel {
            return "ready";
        }
        if deep_hearth::world::player_panel_would_cover_spring(
            &self.scene.registries,
            &self.scene.state,
            position,
        ) {
            return "ready | blocks spring recharge";
        }
        match self.footprint.map(|body| body.panel_relation(position)) {
            Some(PlayerPanelCoverRelation::EntireFootprint) => "ready | roof here on completion",
            Some(PlayerPanelCoverRelation::Partial) => "ready | partial roof - center body",
            Some(PlayerPanelCoverRelation::BelowClearance) => "ready | below head clearance",
            Some(PlayerPanelCoverRelation::OutsideFootprint) => "ready | panel away from body",
            None => "ready",
        }
    }
}

fn append_build_rows(scene: &Scene, player: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let Ok(inventory) = project_player_inventory(reg, state) else {
        return;
    };
    let site = MemberBuildSite {
        scene,
        player,
        candidates: player_member_placement_candidates(reg, state),
        footprint: project_player_overhead_cover_footprint(reg, state),
    };
    let backfill_targets = available_player_backfill_targets(reg, state);
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        for (index, stack) in pile.stacks().iter().enumerate() {
            let source = if pile.stockpile() == inventory.carried().stockpile() {
                format!("P:{}", index + 1)
            } else {
                format!("#{}:{}", pile.stockpile().value(), index + 1)
            };
            site.append_stack_rows(stack, &source, rows);
            append_backfill_rows(scene, player, stack, &source, &backfill_targets, rows);
        }
    }
    rows.push(CraftRow {
        label: "Copper: level face contacts join bends/branches; timber gears turn shafts."
            .to_owned(),
        icon: Icon::Material(BasicStructuralMember::Conductor.commodity()),
        action: None,
    });
    rows.push(CraftRow {
        label: "Shelter: three stacked posts + roof panel; boards also form walls, timber gates and opposed terrain spans."
            .to_owned(),
        icon: Icon::Material(BasicStructuralMember::Post.commodity()),
        action: None,
    });
}

fn append_backfill_rows(
    scene: &Scene,
    player: VoxelCoord,
    stack: &MaterialStackProjection,
    source: &str,
    targets: &[(VoxelCoord, CommodityKey)],
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    for &(target, commodity) in targets {
        if commodity != stack.commodity() {
            continue;
        }
        let result = aim_at_backfill_target(reg, state, target)
            .and_then(|aim| project_terrain_backfill_from_stack(reg, state, stack, aim, None));
        let status = match &result {
            Ok(receipt) => format!(
                "{} g max | {} g missing after",
                super::geology_menu::grams(receipt.added),
                super::geology_menu::grams(receipt.remaining_deficit)
            ),
            Err(error) => error.to_string(),
        };
        rows.push(CraftRow {
            label: format!(
                "Backfill E{:+} Y{:+} S{:+} from {source} | {status}",
                target.x() - player.x(),
                target.y() - player.y(),
                target.z() - player.z(),
            ),
            icon: Icon::Material(commodity),
            action: result
                .ok()
                .map(|_| Action::Member(MemberAction::Backfill(stack.choice(), target))),
        });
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

fn append_control_rows(
    scene: &Scene,
    member: &deep_hearth::structural::StructuralElementRecord,
    icon: Icon,
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    let id = member.id();
    if member.has_timber_gate() {
        let open = member.timber_gate_open();
        rows.push(row(
            &format!(
                "{} timber gate #{}",
                if open { "Close" } else { "Open" },
                id.value()
            ),
            icon,
            MemberAction::TimberGate(id, !open),
            validate_timber_gate_change(reg, state, id, !open),
        ));
    }
    if member.has_channel_gate() {
        let closed = member.channel_gate_closed();
        rows.push(row(
            &format!(
                "{} channel #{} gate",
                if closed { "Open" } else { "Close" },
                id.value()
            ),
            icon,
            MemberAction::Gate(id, !closed),
            validate_channel_gate_change(reg, state, id, !closed),
        ));
    }
    if member.has_conductor_switch() {
        let open = member.conductor_switch_open();
        rows.push(row(
            &format!(
                "{} conductor #{} switch ({})",
                if open { "Close" } else { "Open" },
                id.value(),
                if open { "isolated" } else { "connected" }
            ),
            icon,
            MemberAction::Switch(id, !open),
            validate_conductor_switch_change(reg, state, id, !open),
        ));
    }
    if member.has_shaft_coupling() {
        let disengaged = member.shaft_coupling_disengaged();
        rows.push(row(
            &format!(
                "{} shaft #{} coupling ({})",
                if disengaged { "Engage" } else { "Disengage" },
                id.value(),
                if disengaged { "isolated" } else { "connected" }
            ),
            icon,
            MemberAction::ShaftCoupling(id, !disengaged),
            validate_shaft_coupling_change(reg, state, id, !disengaged),
        ));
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
        let shape = if let Some(kind) = member
            .wall_kind()
            .or_else(|| member.terrain_span_kind())
            .or_else(|| member.timber_gate_kind())
        {
            kind.name()
        } else if member.geometry().covers_horizontal_footprint() {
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
        append_control_rows(scene, member, icon, &mut rows);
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
            validate_start_player_structural_dismantling(reg, state, id, HAND_SET)
                .map_err(|e| crate::feedback::dismantling_blocker(&e)),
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
                    )
                    .map_err(|e| crate::feedback::dismantling_blocker(&e)),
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
        if let Some(label) = option.collapse_label() {
            rows.push(CraftRow {
                label,
                icon,
                action: Some(Action::Member(MemberAction::CollapseSupport(
                    option.clone(),
                ))),
            });
        }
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
