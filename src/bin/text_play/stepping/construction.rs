//! Exact structural member placement and shelter preview over production admission.

use std::fmt::Write as _;

use super::{Session, feedback, view};
use deep_hearth::content::{BasicStructuralMember, STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER};
use deep_hearth::logistics::{PlayerPanelCoverRelation, project_player_overhead_cover_footprint};
use deep_hearth::simulation::{
    SecondaryActionOutcome, ValidatedMemberPlacement, player_member_placement_candidates,
    player_terrain_span_candidates, validate_start_player_member_at,
    validate_start_player_oriented_member_at,
};
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralConstructionError,
    StructuralElementId, StructuralLifecycle, available_player_local_structural_members,
    player_structural_support_options, validate_cancel_player_structural_plan,
    validate_start_player_structural_construction, validate_start_player_structural_dismantling,
    validate_start_player_structural_dismantling_to, validate_timber_gate_change,
};

const HAND_SET: deep_hearth::labor::StructuralConstructionMethodId =
    STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER;

impl Session {
    pub(in crate::text_play) fn structural_members(&self) -> String {
        let reg = &self.registries;
        let state = &self.state;
        let mut out = String::from(
            "Reachable structural members (finish-member ID | dismantle-member ID [to CONTAINER] | cancel-plan ID):\n",
        );
        let inventory = deep_hearth::logistics::project_player_inventory(reg, state).ok();
        let members = available_player_local_structural_members(reg, state);
        if members.is_empty() {
            out.push_str("  No member reachable for construction or dismantling. Approach an exposed member.\n");
        }
        for member in members {
            let id = member.id();
            let position = member.bounds().min();
            let material = reg
                .materials()
                .get_material(member.material())
                .map_or("material", |definition| definition.name());
            let _ = writeln!(
                out,
                "  #{} {material} {:?} at ({},{},{}) | {} g",
                id.value(),
                member.lifecycle(),
                position.x(),
                position.y(),
                position.z(),
                view::grams(member.embodied_mass())
            );
            if member.embodied_mass().is_zero() {
                let result = validate_cancel_player_structural_plan(reg, state, id);
                let _ = writeln!(
                    out,
                    "    cancel-plan {} | {}",
                    id.value(),
                    result.map_or_else(|error| error.to_string(), |_| "ready".to_owned())
                );
                continue;
            }
            if member.lifecycle() == StructuralLifecycle::Planned {
                let result =
                    validate_start_player_structural_construction(reg, state, HAND_SET, id, &[]);
                let _ = writeln!(
                    out,
                    "    finish-member {} | {}",
                    id.value(),
                    result.map_or_else(|error| error.to_string(), |_| "ready".to_owned())
                );
            }
            if member.has_timber_gate() {
                let open = member.timber_gate_open();
                let action = if open { "close" } else { "open" };
                let status = validate_timber_gate_change(reg, state, id, !open)
                    .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
                let _ = writeln!(
                    out,
                    "    Timber gate {} | gate {} {action} | {status}",
                    if open { "open" } else { "closed" },
                    id.value()
                );
            }
            let result = validate_start_player_structural_dismantling(reg, state, id, HAND_SET);
            let _ = writeln!(
                out,
                "    dismantle-member {} | {}",
                id.value(),
                result.map_or_else(
                    |error| feedback::dismantling_blocker(&error),
                    |_| "ready".to_owned()
                )
            );
            if let Some(inventory) = &inventory {
                for (index, pile) in inventory.local_containers().iter().enumerate() {
                    let result = validate_start_player_structural_dismantling_to(
                        reg,
                        state,
                        id,
                        HAND_SET,
                        Some(pile.stockpile()),
                    );
                    let _ = writeln!(
                        out,
                        "    dismantle-member {} to {} | {}",
                        id.value(),
                        index + 1,
                        result.map_or_else(
                            |error| feedback::dismantling_blocker(&error),
                            |_| "ready".to_owned()
                        )
                    );
                }
            }
        }
        out.push_str("Local structural attachments and member load paths (support N):\n");
        let options = player_structural_support_options(reg, state);
        if options.is_empty() {
            out.push_str("  No attachment or member-link choices. Approach two touching active members, or stand at a member with a stationary load.\n");
        }
        for (index, option) in options.iter().enumerate() {
            let _ = writeln!(out, "  support {} | {option}", index + 1);
            if let Some(label) = option.collapse_label() {
                let _ = writeln!(out, "  support {} collapse | {label}", index + 1);
            }
        }
        out
    }

    pub(in crate::text_play) fn timber_gate_action(
        &mut self,
        args: &[&str],
    ) -> Result<String, String> {
        let id = args[0]
            .parse::<u32>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("gate ID must be a positive integer")?;
        let open = match args[1] {
            "open" => true,
            "close" => false,
            _ => return Err("usage: gate ID open|close".to_owned()),
        };
        validate_timber_gate_change(
            &self.registries,
            &self.state,
            StructuralElementId::new(id),
            open,
        )
        .map_err(|error| error.to_string())?
        .commit(&mut self.state)
        .map_err(|error| error.to_string())?;
        Ok(format!(
            "Timber gate #{id} {}.\n",
            if open { "opened" } else { "closed" }
        ))
    }

    pub(in crate::text_play) fn support_action(&mut self, args: &[&str]) -> Result<String, String> {
        let (index, collapse) = match args {
            [index] => (*index, false),
            [index, "collapse"] => (*index, true),
            _ => return Err("usage: support N [collapse]".to_owned()),
        };
        let options = player_structural_support_options(&self.registries, &self.state);
        let selected = &options[crate::text_play::command::parse_index(index, options.len())? - 1];
        let label = if collapse {
            let label = selected
                .collapse_label()
                .ok_or("This choice has no deliberate collapse warning")?;
            selected
                .execute_collapse(&self.registries, &mut self.state)
                .map_err(|error| error.to_string())?;
            label
        } else {
            selected
                .execute(&self.registries, &mut self.state)
                .map_err(|error| error.to_string())?;
            selected.to_string()
        };
        Ok(format!("Completed: {label}\n{}", self.structural_members()))
    }

    pub(in crate::text_play) fn structural_action(
        &mut self,
        verb: &str,
        id: StructuralElementId,
        destination: Option<&str>,
    ) -> Result<String, String> {
        let reg = &self.registries;
        let state = &mut self.state;
        if !available_player_local_structural_members(reg, state)
            .iter()
            .any(|member| member.id() == id)
        {
            return Err(
                "no reachable structural member with that ID; inspect 'structures'".to_owned(),
            );
        }
        let message = match verb {
            "finish-member" => {
                let _ =
                    validate_start_player_structural_construction(reg, state, HAND_SET, id, &[])
                        .map_err(|error| error.to_string())?
                        .commit(state)
                        .map_err(|error| error.to_string())?;
                "Resumed structural construction"
            }
            "dismantle-member" => {
                let target = destination
                    .map(|choice| {
                        let inventory =
                            deep_hearth::logistics::project_player_inventory(reg, state)
                                .map_err(|error| error.to_string())?;
                        crate::text_play::storage::destination(&inventory, choice)
                    })
                    .transpose()?;
                let _ = validate_start_player_structural_dismantling_to(
                    reg, state, id, HAND_SET, target,
                )
                .map_err(|error| feedback::dismantling_blocker(&error))?
                .commit(state)
                .map_err(|error| error.to_string())?;
                "Started structural dismantling"
            }
            "cancel-plan" => {
                let _ = validate_cancel_player_structural_plan(reg, state, id)
                    .map_err(|error| error.to_string())?
                    .commit(state)
                    .map_err(|error| error.to_string())?;
                "Cancelled empty structural plan"
            }
            _ => unreachable!("structural action is a parsed verb"),
        };
        Ok(format!(
            "{message} #{}.\n{}",
            id.value(),
            view::status(reg, state)
        ))
    }
}

impl Session {
    pub(in crate::text_play) fn construction_stack(
        &self,
        choice: &str,
    ) -> Result<deep_hearth::inventory::MaterialStackProjection, String> {
        let inventory =
            deep_hearth::logistics::project_player_inventory(&self.registries, &self.state)
                .map_err(|error| error.to_string())?;
        crate::text_play::storage::stack(&inventory, choice).cloned()
    }

    pub(in crate::text_play) fn construction_catalog(&self) -> Result<String, String> {
        let inventory =
            deep_hearth::logistics::project_player_inventory(&self.registries, &self.state)
                .map_err(|error| error.to_string())?;
        let mass = |member: BasicStructuralMember| {
            member
                .required_mass(self.registries.materials())
                .map_err(|error| error.to_string())
        };
        let post = mass(BasicStructuralMember::Post)?;
        let panel = mass(BasicStructuralMember::Panel)?;
        let gate = mass(BasicStructuralMember::GateX)?;
        let roller = mass(BasicStructuralMember::Roller)?;
        let conductor = mass(BasicStructuralMember::Conductor)?;
        let junction = mass(BasicStructuralMember::GearedJunction)?;
        let channel = mass(BasicStructuralMember::Channel)?;
        let stone_column = mass(BasicStructuralMember::StoneColumn)?;
        let mut report = format!(
            "Construction planning (plan-at STACK X Y Z; build-at STACK X Y Z):\n\
             Shelter: on level ground beside you, build three stacked post pieces (at foot level and one and two metres above), then attach a panel beside the top, over your head. Each post or framing piece requires {} g of timber log. On uneven ground, adjust the post height to your standing footprint.\n\
             Shape timber boards ('recipes find timber board') for grounded panels or supported roof panels over clear standing space beside a raised post. Each panel requires {} g of timber board.\n\
             Vertical timber walls use the same board mass. Add wall-x (east-west) or wall-z (north-south) after the coordinates. Stack walls on a matching active section below or on terrain.\n\
             Terrain spans use the same boards between opposite natural terrain faces, span-x east-west or span-z north-south. Both anchors must remain solid; no floor beneath is required.\n\
             Timber gates require {} g of boards. Add gate-x or gate-z to build a grounded, hinged one-metre leaf; use gate ID open|close or an empty hand on its physical face.\n\
             Wood handles can form grounded mechanical rollers, requiring {} g per roller.\n\
             Copper conductor windings form grounded electrical lines, requiring {} g per cell. Inspect power to open or close their isolation contacts.\n\
             Timber flywheel stock forms grounded 1:1 geared shaft junctions, requiring {} g per junction.\n\
             Copper reinforcement plate stock forms gravity water channels, requiring {} g per cell.\n\
             Stone forms grounded compression columns for framing supports, requiring {} g per column.\n\
             Carried and exact-local construction materials (container:stack for local supplies):\n",
            view::grams(post),
            view::grams(panel),
            view::grams(gate),
            view::grams(roller),
            view::grams(conductor),
            view::grams(junction),
            view::grams(channel),
            view::grams(stone_column),
        );
        let mut found = false;
        let candidates = player_member_placement_candidates(&self.registries, &self.state);
        for (choice, stack) in crate::text_play::storage::stacks(&inventory) {
            let Some(member) = BasicStructuralMember::from_commodity(stack.commodity()) else {
                continue;
            };
            let (purpose, required) = match member {
                BasicStructuralMember::Post => ("timber log | posts and framing", post),
                BasicStructuralMember::Panel => {
                    ("timber board | grounded and supported panels", panel)
                }
                BasicStructuralMember::Roller => ("wood handle | grounded rollers", roller),
                BasicStructuralMember::Conductor => (
                    "copper conductor winding | grounded electrical lines",
                    conductor,
                ),
                BasicStructuralMember::GearedJunction => (
                    "timber flywheel | grounded geared shaft junctions",
                    junction,
                ),
                BasicStructuralMember::Channel => (
                    "copper reinforcement | grounded gravity water channels",
                    channel,
                ),
                BasicStructuralMember::StoneColumn => {
                    ("stone | grounded compression columns", stone_column)
                }
                BasicStructuralMember::WallX
                | BasicStructuralMember::WallZ
                | BasicStructuralMember::SpanX
                | BasicStructuralMember::SpanZ
                | BasicStructuralMember::GateX
                | BasicStructuralMember::GateZ => {
                    unreachable!("board stock defaults to panels")
                }
            };
            found = true;
            let _ = writeln!(
                report,
                "  {}. {purpose} | {} g | enough mass for {} whole pieces",
                choice,
                view::grams(stack.mass()),
                stack.mass().milligrams() / required.milligrams()
            );
            if stack.mass() >= required {
                self.append_build_choices(&choice, stack, &candidates, &mut report);
            }
            if member == BasicStructuralMember::Panel && stack.mass() >= gate {
                self.append_oriented_choices(&choice, stack, &candidates, &mut report);
            }
        }
        if !found {
            report.push_str("  (none; gather timber logs or stone, or craft boards, handles, timber flywheels, copper conductor windings or reinforcement plates)\n");
        }
        report.push_str("Use 'look' for your coordinates and nearby footing. Preview the exact clear, reachable destination with 'plan-at STACK X Y Z' before building; the preview checks material mass, support and work admission.\n");
        Ok(report)
    }

    fn append_build_choices(
        &self,
        choice: &str,
        stack: &deep_hearth::inventory::MaterialStackProjection,
        candidates: &std::collections::BTreeSet<VoxelCoord>,
        report: &mut String,
    ) {
        if self
            .state
            .inventory()
            .get_stockpile(stack.stockpile())
            .is_some_and(|pile| pile.supported_by().is_some())
        {
            report.push_str("     Mounted supply: withdraw before building.\n");
            return;
        }
        let mut listed = false;
        let footprint = if BasicStructuralMember::from_commodity(stack.commodity())
            == Some(BasicStructuralMember::Panel)
        {
            project_player_overhead_cover_footprint(&self.registries, &self.state)
        } else {
            None
        };
        for &position in candidates {
            let status = match validate_start_player_member_at(
                &self.registries,
                &self.state,
                stack,
                position,
            ) {
                Ok(_) => match footprint.map(|footprint| footprint.panel_relation(position)) {
                    Some(PlayerPanelCoverRelation::OutsideFootprint) => {
                        "ready | panel away from current standing position"
                    }
                    Some(PlayerPanelCoverRelation::BelowClearance) => {
                        "ready | panel below head clearance"
                    }
                    Some(PlayerPanelCoverRelation::Partial) => {
                        "ready | partial overhead cover (center or cover other cells)"
                    }
                    Some(PlayerPanelCoverRelation::EntireFootprint) => {
                        "ready | overhead cover at current standing position when completed"
                    }
                    None => "ready",
                }
                .to_owned(),
                Err(
                    outcome @ SecondaryActionOutcome::StructuralPlacementRejected(
                        PlayerGroundedStructuralConstructionError::Construction(
                            PlayerStructuralConstructionError::Work(_),
                        ),
                    ),
                ) => feedback::secondary(&self.registries, &outcome),
                _ => continue,
            };
            listed = true;
            let _ = writeln!(
                report,
                "     build-at {choice} {} {} {} | {status}",
                position.x(),
                position.y(),
                position.z()
            );
        }
        if !listed {
            report.push_str("     No nearby candidate currently admits this stack. Inspect an exact cell with 'plan-at'.\n");
        }
    }

    fn append_oriented_choices(
        &self,
        choice: &str,
        stack: &deep_hearth::inventory::MaterialStackProjection,
        candidates: &std::collections::BTreeSet<VoxelCoord>,
        report: &mut String,
    ) {
        let walls = candidates.iter().flat_map(|&position| {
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
            &self.registries,
            &self.state,
        )) {
            let suffix = match kind {
                BasicStructuralMember::WallX => "wall-x",
                BasicStructuralMember::WallZ => "wall-z",
                BasicStructuralMember::SpanX => "span-x",
                BasicStructuralMember::SpanZ => "span-z",
                BasicStructuralMember::GateX => "gate-x",
                BasicStructuralMember::GateZ => "gate-z",
                _ => unreachable!("oriented construction"),
            };
            if validate_start_player_oriented_member_at(
                &self.registries,
                &self.state,
                stack,
                position,
                kind,
            )
            .is_ok()
            {
                let _ = writeln!(
                    report,
                    "     build-at {choice} {} {} {} {suffix} | ready",
                    position.x(),
                    position.y(),
                    position.z()
                );
            }
        }
    }

    pub(in crate::text_play) fn build_at(
        &mut self,
        choice: &str,
        position: VoxelCoord,
        preview: bool,
        oriented: Option<BasicStructuralMember>,
    ) -> Result<String, String> {
        let stack = self.construction_stack(choice)?;
        let placement = if let Some(kind) = oriented {
            validate_start_player_oriented_member_at(
                &self.registries,
                &self.state,
                &stack,
                position,
                kind,
            )
        } else {
            validate_start_player_member_at(&self.registries, &self.state, &stack, position)
        };
        let validated = placement.map_err(|outcome| match outcome {
            SecondaryActionOutcome::NoStructuralPlacementTarget => {
                "destination is not a clear cell within pointing reach".to_owned()
            }
            SecondaryActionOutcome::MaterialNotContextual => {
                "build-at requires stone, timber log, board, handle, flywheel, copper winding or reinforcement stock"
                    .to_owned()
            }
            _ => feedback::secondary(&self.registries, &outcome),
        })?;
        let coordinates = format!("({},{},{})", position.x(), position.y(), position.z());
        let member = oriented.or_else(|| BasicStructuralMember::from_commodity(stack.commodity()));
        if preview {
            let (kind, mass, work) = match &validated {
                ValidatedMemberPlacement::Grounded(plan) => {
                    let kind = match member {
                        Some(BasicStructuralMember::Panel) => "grounded timber panel",
                        Some(BasicStructuralMember::StoneColumn) => {
                            "grounded stone compression column"
                        }
                        _ => "grounded timber post",
                    };
                    (kind, plan.required_mass(), plan.work())
                }
                ValidatedMemberPlacement::Supported(plan) => {
                    ("supported timber", plan.required_mass(), plan.work())
                }
            };
            let duration = view::runway_label(Some(
                work.completes_at().value() - work.started_at().value(),
            ));
            let cost = format!(
                "Requires {} g from stack {choice}; scheduled work {duration}.",
                view::grams(mass)
            );
            if let Some(kind) = oriented {
                let guidance = if kind.is_gate() {
                    "A grounded 990 mm wide, 1 m tall hinged leaf; turns 90 degrees inside the cell. Clear the cell before operation."
                } else if kind.is_wall() {
                    "A 1 m x 1 m x 10 mm vertical section; not overhead cover."
                } else {
                    "A horizontal one-cell panel supported by two opposite natural terrain faces; both anchors must remain solid. Authored load ceiling: 1500 N."
                };
                return Ok(format!(
                    "Ready: {} at {coordinates}. {cost}\n{guidance}\n",
                    kind.name()
                ));
            }
            if let Some((name, guidance)) = utility_member_preview(member) {
                return Ok(format!(
                    "Ready: {name} at {coordinates}. {cost}\n{guidance}\n"
                ));
            }
            let mut report = format!(
                "Ready: {kind} at {coordinates}; current material, support and work admission passed. {cost}\n"
            );
            if member == Some(BasicStructuralMember::Panel)
                && let Some(footprint) =
                    project_player_overhead_cover_footprint(&self.registries, &self.state)
            {
                match footprint.panel_relation(position) {
                    PlayerPanelCoverRelation::OutsideFootprint => report.push_str("Shelter preview: this panel is not over your current standing position; it will not provide overhead cover here.\n"),
                    PlayerPanelCoverRelation::BelowClearance => {
                        let _ = writeln!(
                            report,
                            "Shelter preview: panel is below head clearance; overhead cover here requires a panel at height {} or higher. This placement may obstruct movement.",
                            footprint.minimum_y(),
                        );
                    }
                    PlayerPanelCoverRelation::Partial => report.push_str("Shelter preview: the player straddles multiple cells; one panel alone will not cover the complete standing footprint. Move toward the cell center or cover the other cells.\n"),
                    PlayerPanelCoverRelation::EntireFootprint => report.push_str("Shelter preview: this panel is above the entire current standing footprint and is positioned to provide overhead cover when completed. It does not block wind from the sides.\n"),
                }
            }
            append_spring_cover_warning(
                &mut report,
                member,
                &self.registries,
                &self.state,
                position,
            );
            return Ok(report);
        }
        validated
            .commit(&mut self.state)
            .map_err(|error| error.to_string())?;
        let kind = match member {
            Some(BasicStructuralMember::Channel) => "Gravity water channel",
            Some(BasicStructuralMember::GearedJunction) => "Geared shaft junction",
            Some(BasicStructuralMember::Conductor) => "Electrical conductor",
            Some(BasicStructuralMember::Roller) => "Mechanical roller",
            Some(BasicStructuralMember::StoneColumn) => "Stone column",
            Some(BasicStructuralMember::WallX) => "East-west timber wall",
            Some(BasicStructuralMember::WallZ) => "North-south timber wall",
            Some(BasicStructuralMember::SpanX) => "East-west terrain span",
            Some(BasicStructuralMember::SpanZ) => "North-south terrain span",
            Some(BasicStructuralMember::GateX) => "East-west timber gate",
            Some(BasicStructuralMember::GateZ) => "North-south timber gate",
            _ => "Structural",
        };
        Ok(format!(
            "{kind} construction started at {coordinates}.\n{}",
            view::status(&self.registries, &self.state)
        ))
    }
}

fn append_spring_cover_warning(
    report: &mut String,
    member: Option<BasicStructuralMember>,
    registries: &deep_hearth::Registries,
    state: &deep_hearth::AppState,
    position: VoxelCoord,
) {
    if member == Some(BasicStructuralMember::Panel)
        && deep_hearth::world::player_panel_would_cover_spring(registries, state, position)
    {
        report.push_str("Water warning: this panel will block weather-driven spring recharge. Build shelter beside the basin to keep its sky open.\n");
    }
}

/// Definition-level topology guidance, not permission to transfer resources.
fn utility_member_preview(
    member: Option<BasicStructuralMember>,
) -> Option<(&'static str, &'static str)> {
    match member? {
        BasicStructuralMember::Channel => Some((
            "grounded copper gravity water channel",
            "Build a straight level run of 1-8 cells, ending at a clear lip one voxel above a receiving vessel. Stationary springs or ground jars feed a lower ground jar or natural basin automatically at up to 10 mL per 3.6 seconds. Each channel has an integral gate; inspect water to close or open it. A carried jar can still pour manually.",
        )),
        BasicStructuralMember::GearedJunction => Some((
            "grounded geared shaft junction",
            "A 1:1 junction lets level timber shafts turn or branch. One route per cell per tick, 50 W draw cap and 20% loss per segment.",
        )),
        BasicStructuralMember::Conductor => Some((
            "grounded electrical conductor",
            "Same-height face contacts connect electrical buffers through bends and branches, drawing at most 600 W before losses of 5% per cell. Idle endpoints equalize by capacity-normalized charge; shared conductors serve one route per tick.",
        )),
        BasicStructuralMember::Roller => Some((
            "grounded mechanical roller",
            "A contiguous straight run transmits stored work between opposed buffers; each roller loses 20% of transmitted energy.",
        )),
        BasicStructuralMember::Post
        | BasicStructuralMember::Panel
        | BasicStructuralMember::StoneColumn
        | BasicStructuralMember::WallX
        | BasicStructuralMember::WallZ
        | BasicStructuralMember::SpanX
        | BasicStructuralMember::SpanZ
        | BasicStructuralMember::GateX
        | BasicStructuralMember::GateZ => None,
    }
}
