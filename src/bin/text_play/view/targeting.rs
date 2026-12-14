//! Pointed inspection using the same tree, terrain and structure decisions as action admission.

use std::fmt::Write as _;

use deep_hearth::content::{FORM_BOARD, MATERIAL_WOOD};
use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
use deep_hearth::logistics::{PlayerActiveSelection, project_player_standing_space};
use deep_hearth::material::CommodityKey;
use deep_hearth::mining::MiningPhysicsError;
use deep_hearth::simulation::{
    SecondaryActionOutcome, project_pointed_structural_break_target,
    project_pointed_timber_cover_target, project_pointed_tree_break_target,
    validate_pointed_terrain_excavation,
};
use deep_hearth::spatial::{ViewDirection, VoxelCoord};
use deep_hearth::world::{
    BlockExcavationError, raycast_player_block, validate_start_player_tree_felling,
};
use deep_hearth::{AppState, Registries};

use super::{grams, pos, runway_label};
use crate::text_play::errors::tree_felling_blocker;

pub(super) fn pointed_report(
    registries: &Registries,
    state: &AppState,
    aim: ViewDirection,
    output: &mut String,
) {
    if let Some(root) = project_pointed_tree_break_target(registries, state, aim) {
        let _ = writeln!(output, "Break target: standing tree at {}.", pos(root));
        output.push_str(&tree_felling_preview(registries, state, root));
    } else {
        terrain_and_structure_preview(registries, state, aim, output);
    }
    if let Some(preview) =
        deep_hearth::world::project_pointed_terrain_backfill(registries, state, aim)
    {
        match preview {
            Ok(receipt) => {
                let _ = writeln!(
                    output,
                    "Backfill preview: {} g at {}; {} g missing afterward. Use 'use' with this aim.",
                    grams(receipt.added),
                    pos(receipt.target),
                    grams(receipt.remaining_deficit)
                );
            }
            Err(error) => {
                let _ = writeln!(output, "Backfill unavailable: {error}");
            }
        }
    }
    if state.logistics().active_selection()
        == Some(PlayerActiveSelection::material(CommodityKey::new(
            MATERIAL_WOOD,
            FORM_BOARD,
        )))
    {
        output.push_str(&timber_cover_preview(registries, state, aim));
    }
    if let Some(target) =
        deep_hearth::simulation::project_pointed_stone_column_target(registries, state, aim)
    {
        let member = deep_hearth::content::BasicStructuralMember::StoneColumn;
        if let Ok(mass) = member.required_mass(registries.materials()) {
            let _ = writeln!(
                output,
                "Stone column target: {} | requires {} g. Use 'plan-at' for readiness or 'use' with this aim; use 'build-fire' for a campfire.",
                pos(target),
                grams(mass)
            );
        }
    }
    if let Some(target) =
        deep_hearth::simulation::project_pointed_equipment_pickup_target(registries, state, aim)
    {
        use deep_hearth::logistics::PointedEquipmentPickupTarget;
        match target {
            PointedEquipmentPickupTarget::Unique {
                equipment,
                position,
            } => {
                let name = state
                    .equipment()
                    .get_equipment(equipment)
                    .and_then(|record| registries.equipment().get_equipment(record.definition()))
                    .map_or("equipment", |definition| definition.name());
                let _ = writeln!(
                    output,
                    "Pickup target: {name} #{} at {}.",
                    equipment.value(),
                    pos(position)
                );
            }
            PointedEquipmentPickupTarget::Ambiguous { count } => {
                let _ = writeln!(output, "Pickup target: {count} overlapping items.");
            }
        }
        match deep_hearth::logistics::validate_pointed_equipment_pickup(registries, state, aim) {
            Ok(_) => {
                let _ = writeln!(output, "Equipment pickup: ready. Use 'use' with this aim.");
            }
            Err(error) => {
                let _ = writeln!(output, "Equipment pickup unavailable: {error}.");
            }
        }
    }
    if let Some(PlayerActiveSelection::Equipment(equipment)) = state.logistics().active_selection()
    {
        match deep_hearth::logistics::validate_place_carried_equipment(
            registries, state, equipment, aim,
        ) {
            Ok(plan) => {
                let _ = writeln!(
                    output,
                    "Equipment placement: ready at {}. Use 'use' with this aim.",
                    pos(plan.destination())
                );
            }
            Err(error) => {
                let _ = writeln!(output, "Equipment placement unavailable: {error}.");
            }
        }
    }
}

fn tree_felling_preview(registries: &Registries, state: &AppState, root: VoxelCoord) -> String {
    match validate_start_player_tree_felling(registries, state, root) {
        Ok(plan) => {
            let work = plan.work();
            let duration = work
                .completes_at()
                .checked_duration_since(work.started_at())
                .map(|span| span.value());
            let due = u128::from(work.completes_at().value())
                * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK);
            let warmth = crate::text_play::activity::work_warmth_notice(registries, state, due);
            let wood = state
                .world()
                .tree_at(root)
                .expect("validated standing tree remains present")
                .wood_at(state.tick());
            format!(
                "Felling preview: ready | {} | {} g current standing timber; wood settles on the ground. Use 'break' with this aim, then 'wait finish'.{warmth}\n",
                runway_label(duration),
                grams(wood)
            )
        }
        Err(error) => format!("Felling unavailable: {}\n", tree_felling_blocker(&error)),
    }
}

fn terrain_and_structure_preview(
    registries: &Registries,
    state: &AppState,
    aim: ViewDirection,
    output: &mut String,
) {
    match raycast_player_block(registries, state, aim) {
        Ok(Some(target)) => {
            let block_name = registries
                .world()
                .block_for_state(target.state())
                .map_or("unknown block", |block| block.name());
            let _ = writeln!(
                output,
                "Pointed at {block_name} at {}, face {:?}",
                pos(target.voxel()),
                target.face()
            );
            if registries
                .world()
                .block_for_state(target.state())
                .is_some_and(|block| block.excavation().is_some())
            {
                output.push_str(&excavation_preview(registries, state, aim));
            }
        }
        Ok(None) => output.push_str("No targetable block within reach in that direction.\n"),
        Err(error) => {
            let _ = writeln!(output, "Pointing unavailable: {error}");
        }
    }
    output.push_str(&structural_break_preview(registries, state, aim));
}

fn excavation_preview(registries: &Registries, state: &AppState, aim: ViewDirection) -> String {
    match validate_pointed_terrain_excavation(registries, state, aim) {
        Ok(Some(plan)) => {
            let work = plan.work();
            let mass = work.excavated_mass();
            let remaining = work.source_mass_before();
            let cuts = remaining.milligrams().div_ceil(mass.milligrams());
            let duration = work
                .duration_control_ticks()
                .map(|ticks| ticks.div_ceil(CONTROL_TICKS_PER_SIMULATION_TICK));
            let destination = if work.output().carried_stockpile().is_some() {
                "pack"
            } else {
                "ground"
            };
            format!(
                "Excavation preview: {} g solid terrain remains; next cut {} g in {} to {destination}. At this cut size: {cuts} cuts; tool wear and reserves can change subsequent cuts. Use 'break DIRECTION repeat N [to CONTAINER]' for bounded repeated cuts or 'break DIRECTION mass GRAMS [to CONTAINER]' for an exact material target.\n",
                grams(remaining),
                grams(mass),
                runway_label(duration)
            )
        }
        Ok(None) => String::new(),
        Err(BlockExcavationError::NoActiveEquipment | BlockExcavationError::ActiveSelectionNotEquipment { .. }) => {
            "Excavation unavailable: select a carried excavation tool with 'equip N'. Inspect 'gear find pick' for assembly routes.\n".to_owned()
        }
        Err(BlockExcavationError::NoApplicableMethod { .. }) => {
            "Excavation unavailable: the selected equipment cannot excavate terrain. Inspect 'gear find pick' for assembly routes.\n".to_owned()
        }
        Err(error @ BlockExcavationError::Physics(MiningPhysicsError::DepositTooHard { .. })) => {
            format!("Excavation unavailable: {error}. Compare nominal hardness limits in 'gear find pick' before building or upgrading a tool.\n")
        }
        Err(error) => format!("Excavation unavailable: {error}\n"),
    }
}

fn structural_break_preview(
    registries: &Registries,
    state: &AppState,
    aim: ViewDirection,
) -> String {
    match project_pointed_structural_break_target(registries, state, aim) {
        Ok(Some(element)) => state
            .structures()
            .get_element(element)
            .map_or_else(String::new, |member| {
                let label = if let Some(kind) = member.wall_kind().or_else(|| member.terrain_span_kind()).or_else(|| member.timber_gate_kind()) {
                    kind.name()
                } else if member.geometry().covers_horizontal_footprint() {
                    "panel"
                } else {
                    "framing"
                };
                let mut report = format!(
                    "Break target: {label} at {} | {} g. 'break' selects this structure before terrain.\n",
                    pos(member.bounds().min()),
                    grams(member.embodied_mass()),
                );
                report.push_str(&utility_control_preview(registries, state, member));
                report
            }),
        Err(count) => format!("Break target: {count} overlapping structures; aim more precisely.\n"),
        Ok(None) => String::new(),
    }
}

fn utility_control_preview(
    registries: &Registries,
    state: &AppState,
    member: &deep_hearth::structural::StructuralElementRecord,
) -> String {
    use deep_hearth::structural::{
        validate_channel_gate_change, validate_conductor_switch_change,
        validate_shaft_coupling_change, validate_timber_gate_change,
    };
    let (label, status, plan) = if member.has_conductor_switch() {
        let open = member.conductor_switch_open();
        (
            "Conductor switch",
            if open {
                "open (isolated)"
            } else {
                "closed (connected)"
            },
            validate_conductor_switch_change(registries, state, member.id(), !open),
        )
    } else if member.has_channel_gate() {
        let closed = member.channel_gate_closed();
        (
            "Channel gate",
            if closed { "closed" } else { "open" },
            validate_channel_gate_change(registries, state, member.id(), !closed),
        )
    } else if member.has_timber_gate() {
        let open = member.timber_gate_open();
        (
            "Timber gate",
            if open { "open" } else { "closed" },
            validate_timber_gate_change(registries, state, member.id(), !open),
        )
    } else if member.has_shaft_coupling() {
        let disengaged = member.shaft_coupling_disengaged();
        (
            "Shaft coupling",
            if disengaged { "disengaged" } else { "engaged" },
            validate_shaft_coupling_change(registries, state, member.id(), !disengaged),
        )
    } else {
        return String::new();
    };
    let readiness = plan.map_or_else(|error| error.to_string(), |_| "ready".to_owned());
    format!(
        "{label} #{} | {status} | {readiness}. Select an empty slot and 'use' with this aim.\n",
        member.id().value()
    )
}

/// Show the production target before the player spends timber boards. A
/// standing-space hint is deliberately not a general pathfinding guarantee.
fn timber_cover_preview(registries: &Registries, state: &AppState, aim: ViewDirection) -> String {
    let target = match project_pointed_timber_cover_target(registries, state, aim) {
        Ok(Some(position)) => position,
        Ok(None) => {
            return "Cover preview: no load-bearing member at this aim. Raise framing above standing height, then aim toward open space beside it. Use 'plan-at' for grounded timber panels.\n".to_owned();
        }
        Err(SecondaryActionOutcome::StructuralPlacementIntersectsPlayer { position }) => {
            return format!(
                "Cover preview: a panel at {} would intersect your body. Move outside that destination and aim at an exposed face of the raised post.\n",
                pos(position),
            );
        }
        Err(
            SecondaryActionOutcome::StructuralPlacementOccupied { position, .. }
            | SecondaryActionOutcome::StructuralPlacementLocationOccupied { position },
        ) => {
            return format!(
                "Cover preview: {} is already occupied. Aim at a free cell beside the raised support, above clear walking space.\n",
                pos(position),
            );
        }
        Err(SecondaryActionOutcome::StructuralPlacementWorldUnavailable { position }) => {
            return format!(
                "Cover preview: terrain at {} is not yet available. Approach the site to load it before building.\n",
                pos(position),
            );
        }
        Err(_) => {
            return "Cover preview: placement unavailable at this aim; try an exposed side of the raised support.\n".to_owned();
        }
    };
    let mut output = format!("Cover preview: panel would occupy {}. ", pos(target));
    let Some(standing_y) = target.y().checked_sub(2) else {
        output.push_str("No standing-height space can be projected below it.\n");
        return output;
    };
    let beneath = VoxelCoord::new(target.x(), standing_y, target.z());
    if !project_player_standing_space(registries, state, beneath) {
        let _ = writeln!(
            output,
            "No clear, grounded standing-height space at {} underneath it. A support post or terrain may occupy the standing column; aim at a free cell beside raised framing to make shelter.",
            pos(beneath),
        );
    } else {
        let _ = writeln!(
            output,
            "Potential standing space at {} below the panel; verify a walkable approach before building.",
            pos(beneath),
        );
    }
    output
}
