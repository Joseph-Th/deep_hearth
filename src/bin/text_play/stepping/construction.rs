//! Exact timber placement and shelter preview over production admission.

use std::fmt::Write as _;

use super::{Session, feedback, view};
use deep_hearth::content::{
    BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS,
    BASIC_TIMBER_DRIVE_COUPLING_CROSS_SECTION, BASIC_TIMBER_DRIVE_COUPLING_LENGTH,
    BASIC_TIMBER_POST_CROSS_SECTION, BASIC_TIMBER_POST_LENGTH, FORM_BOARD, FORM_HANDLE, FORM_LOG,
    MATERIAL_WOOD, STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
};
use deep_hearth::logistics::project_player_overhead_cover_footprint;
use deep_hearth::simulation::{
    SecondaryActionOutcome, ValidatedTimberPlacement, player_timber_placement_candidates,
    validate_start_player_timber_at,
};
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralConstructionError,
    StructuralElementId, StructuralLifecycle, available_player_local_structural_members,
    calculate_prismatic_material_mass_ceiling, player_structural_support_options,
    validate_cancel_player_structural_plan, validate_start_player_structural_construction,
    validate_start_player_structural_dismantling, validate_start_player_structural_dismantling_to,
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
            let result = validate_start_player_structural_dismantling(reg, state, id, HAND_SET);
            let _ = writeln!(
                out,
                "    dismantle-member {} | {}",
                id.value(),
                result.map_or_else(|error| error.to_string(), |_| "ready".to_owned())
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
                        result.map_or_else(|error| error.to_string(), |_| "ready".to_owned())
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
        }
        out
    }

    pub(in crate::text_play) fn support_action(&mut self, index: &str) -> Result<String, String> {
        let options = player_structural_support_options(&self.registries, &self.state);
        let selected = &options[crate::text_play::command::parse_index(index, options.len())? - 1];
        selected
            .execute(&self.registries, &mut self.state)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Completed: {selected}\n{}",
            self.structural_members()
        ))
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
                .map_err(|error| error.to_string())?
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
        let mass = |area, length| {
            calculate_prismatic_material_mass_ceiling(
                self.registries.materials(),
                MATERIAL_WOOD,
                area,
                length,
            )
            .map_err(|error| error.to_string())
        };
        let post = mass(BASIC_TIMBER_POST_CROSS_SECTION, BASIC_TIMBER_POST_LENGTH)?;
        let panel = mass(
            BASIC_TIMBER_COVER_PANEL_AREA,
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
        )?;
        let roller = mass(
            BASIC_TIMBER_DRIVE_COUPLING_CROSS_SECTION,
            BASIC_TIMBER_DRIVE_COUPLING_LENGTH,
        )?;
        let mut report = format!(
            "Construction planning (plan-at STACK X Y Z; build-at STACK X Y Z):\n\
             Shelter: use timber logs directly for a grounded post, then extend the post upward with logs. Each post or framing piece requires {} g of timber log.\n\
             Shape timber boards ('recipes find timber board') for grounded panels or supported roof panels over clear standing space beside a raised post. Each panel requires {} g of timber board.\n\
             Wood handles can form grounded mechanical rollers, requiring {} g per roller.\n\
             Carried and exact-local construction materials (container:stack for local supplies):\n",
            view::grams(post),
            view::grams(panel),
            view::grams(roller),
        );
        let mut found = false;
        let candidates = player_timber_placement_candidates(&self.registries, &self.state);
        for (choice, stack) in crate::text_play::storage::stacks(&inventory) {
            let commodity = stack.commodity();
            if commodity.material() != MATERIAL_WOOD {
                continue;
            }
            let (purpose, required) = match commodity.form() {
                FORM_LOG => ("timber log | posts and framing", post),
                FORM_BOARD => ("timber board | grounded and supported panels", panel),
                FORM_HANDLE => ("wood handle | grounded rollers", roller),
                _ => continue,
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
        }
        if !found {
            report.push_str("  (none; gather timber logs or craft boards/handles)\n");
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
        for &position in candidates {
            let status = match validate_start_player_timber_at(
                &self.registries,
                &self.state,
                stack,
                position,
            ) {
                Ok(_) => "ready".to_owned(),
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

    pub(in crate::text_play) fn build_at(
        &mut self,
        choice: &str,
        position: VoxelCoord,
        preview: bool,
    ) -> Result<String, String> {
        let stack = self.construction_stack(choice)?;
        let validated =
            validate_start_player_timber_at(&self.registries, &self.state, &stack, position)
                .map_err(|outcome| match outcome {
                    SecondaryActionOutcome::NoStructuralPlacementTarget => {
                        "destination is not a clear cell within pointing reach".to_owned()
                    }
                    SecondaryActionOutcome::MaterialNotContextual => {
                        "build-at requires a timber log, board or handle stack".to_owned()
                    }
                    _ => feedback::secondary(&self.registries, &outcome),
                })?;
        let coordinates = format!("({},{},{})", position.x(), position.y(), position.z());
        let roller = stack.commodity().form() == FORM_HANDLE;
        if preview {
            let (kind, mass, work) = match &validated {
                ValidatedTimberPlacement::Grounded(plan) => {
                    let kind = if stack.commodity().form() == FORM_BOARD {
                        "grounded timber panel"
                    } else {
                        "grounded timber post"
                    };
                    (kind, plan.required_mass(), plan.work())
                }
                ValidatedTimberPlacement::Supported(plan) => {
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
            if roller {
                return Ok(format!(
                    "Ready: grounded mechanical roller at {coordinates}. {cost}\nA contiguous straight run transmits stored work between opposed buffers; each roller loses 20% of transmitted energy.\n"
                ));
            }
            let mut report = format!(
                "Ready: {kind} at {coordinates}; current material, support and work admission passed. {cost}\n"
            );
            if stack.commodity().form() == FORM_BOARD
                && let Some(footprint) =
                    project_player_overhead_cover_footprint(&self.registries, &self.state)
            {
                if !footprint.intersects_column(position) {
                    report.push_str("Shelter preview: this panel is not over your current standing position; it will not provide overhead cover here.\n");
                } else if position.y() < footprint.minimum_y() {
                    let _ = writeln!(
                        report,
                        "Shelter preview: panel is below head clearance; overhead cover here requires a panel at height {} or higher. This placement may obstruct movement.",
                        footprint.minimum_y(),
                    );
                } else if !footprint.fits_single_column() {
                    report.push_str("Shelter preview: the player straddles multiple cells; one panel alone will not cover the complete standing footprint. Move toward the cell center or cover the other cells.\n");
                } else {
                    report.push_str("Shelter preview: this panel is above the entire current standing footprint and is positioned to provide overhead cover when completed. It does not block wind from the sides.\n");
                }
            }
            return Ok(report);
        }
        validated
            .commit(&mut self.state)
            .map_err(|error| error.to_string())?;
        let kind = if roller {
            "Mechanical roller"
        } else {
            "Structural"
        };
        Ok(format!(
            "{kind} construction started at {coordinates}.\n{}",
            view::status(&self.registries, &self.state)
        ))
    }
}
