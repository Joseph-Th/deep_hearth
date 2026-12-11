//! Canonical construction member placement using shared physical targeting.

use crate::content::{
    BasicStructuralMember, FORM_BOARD, FORM_LOG, MATERIAL_WOOD,
    STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
};
use crate::core::state::AppState;
use crate::logistics::BufferedSecondaryTarget;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::{CubeFace, ViewDirection, VoxelBounds};
use crate::structural::{
    GroundedStructuralElementPlan, MultiSupportedStructuralElementPlan, StructuralElementGeometry,
    ValidatedPlayerGroundedStructuralConstructionStart,
    validate_start_player_grounded_structural_construction_from_stack,
    validate_start_player_multi_supported_structural_construction_from_stack,
};

use super::super::contextual::queue_secondary_use;
use super::super::secondary::resolve_unique_carried_stack;
use super::{
    SupportedTimberTarget, resolve_direct_placement_target, resolve_supported_timber_target,
    single_voxel_bounds, structural_placement_error, validate_full_footprint_placement_position,
};
use crate::simulation::ValidatedMemberPlacement;
use crate::simulation::outcome::SecondaryActionOutcome;

fn queue_or_commit_supported_timber(
    registries: &Registries,
    state: &mut AppState,
    stack: &crate::inventory::MaterialStackProjection,
    direction: ViewDirection,
    target: SupportedTimberTarget,
) -> SecondaryActionOutcome {
    if !state.control_tick().is_simulation_boundary() {
        return queue_secondary_use(state, direction, target.buffered_target());
    }
    commit_supported_timber(registries, state, stack, target.bounds, target.supports)
}

fn validate_supported_timber(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: crate::spatial::VoxelBounds,
    supports: Vec<crate::structural::StructuralElementId>,
) -> Result<
    crate::structural::ValidatedPlayerSupportedStructuralConstructionStart,
    SecondaryActionOutcome,
> {
    let member = match BasicStructuralMember::from_commodity(stack.commodity()) {
        Some(member @ (BasicStructuralMember::Post | BasicStructuralMember::Panel)) => member,
        _ => return Err(SecondaryActionOutcome::MaterialNotContextual),
    };
    validate_supported_member(registries, state, stack, bounds, supports, member)
}

fn validate_supported_member(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: VoxelBounds,
    supports: Vec<crate::structural::StructuralElementId>,
    member: BasicStructuralMember,
) -> Result<
    crate::structural::ValidatedPlayerSupportedStructuralConstructionStart,
    SecondaryActionOutcome,
> {
    let (length, area) = member.dimensions();
    let geometry = StructuralElementGeometry::new(bounds, length, area)
        .unwrap_or_else(|error| panic!("built-in timber geometry is invalid: {error}"));
    let plan = MultiSupportedStructuralElementPlan::new(
        member.profile(),
        MATERIAL_WOOD,
        geometry,
        supports,
    );
    validate_start_player_multi_supported_structural_construction_from_stack(
        registries,
        state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        plan,
        stack,
    )
    .map_err(SecondaryActionOutcome::StructuralPlacementRejected)
}

fn commit_supported_timber(
    registries: &Registries,
    state: &mut AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: crate::spatial::VoxelBounds,
    supports: Vec<crate::structural::StructuralElementId>,
) -> SecondaryActionOutcome {
    match validate_supported_timber(registries, state, stack, bounds, supports) {
        Ok(validated) => SecondaryActionOutcome::StructuralConstructionStarted(
            validated.commit(state).unwrap_or_else(|error| {
                panic!(
                    "runtime invariant broken: synchronous timber placement became stale: {error}"
                )
            }),
        ),
        Err(error) => error,
    }
}

/// Explicit destination placement changes the selection gesture, not the
/// physical reach, occupancy, support or work admission requirements.
pub(in crate::simulation) fn validate_member_at(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    position: crate::spatial::VoxelCoord,
) -> Result<ValidatedMemberPlacement, SecondaryActionOutcome> {
    let bounds = exact_placement_bounds(registries, state, position)?;
    let member = BasicStructuralMember::from_commodity(stack.commodity())
        .ok_or(SecondaryActionOutcome::MaterialNotContextual)?;
    if member.requires_grounding() {
        return validate_grounded_member(registries, state, stack, bounds)
            .map(ValidatedMemberPlacement::Grounded);
    }
    let supports = super::local_active_face_supports(state, position, bounds);
    if member == BasicStructuralMember::Panel {
        validate_full_footprint_placement_position(state, position)
            .map_err(structural_placement_error)?;
    }
    if supports.is_empty() {
        return validate_grounded_member(registries, state, stack, bounds)
            .map(ValidatedMemberPlacement::Grounded);
    }
    validate_supported_timber(registries, state, stack, bounds, supports)
        .map(ValidatedMemberPlacement::Supported)
}

/// Walls use the ground or an active matching wall immediately below;
/// terrain spans require opposed natural faces; gates require grounded
/// footing. These explicit choices do not change board RMB.
pub(in crate::simulation) fn validate_oriented_member_at(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    position: crate::spatial::VoxelCoord,
    member: BasicStructuralMember,
) -> Result<ValidatedMemberPlacement, SecondaryActionOutcome> {
    if (!member.is_wall() && !member.is_gate() && member.terrain_span_faces().is_none())
        || stack.commodity() != member.commodity()
    {
        return Err(SecondaryActionOutcome::MaterialNotContextual);
    }
    let bounds = exact_placement_bounds(registries, state, position)?;
    validate_full_footprint_placement_position(state, position)
        .map_err(structural_placement_error)?;
    if member.requires_grounding() {
        return validate_grounded_member_kind(registries, state, stack, bounds, member)
            .map(ValidatedMemberPlacement::Grounded);
    }
    let support = CubeFace::Bottom.adjacent_voxel(position).and_then(|below| {
        state.structures().elements_covering(below).find(|record| {
            record.lifecycle() == crate::structural::StructuralLifecycle::Active
                && record.wall_kind() == Some(member)
        })
    });
    if let Some(support) = support {
        validate_supported_member(registries, state, stack, bounds, vec![support.id()], member)
            .map(ValidatedMemberPlacement::Supported)
    } else {
        validate_grounded_member_kind(registries, state, stack, bounds, member)
            .map(ValidatedMemberPlacement::Grounded)
    }
}

fn exact_placement_bounds(
    registries: &Registries,
    state: &AppState,
    position: crate::spatial::VoxelCoord,
) -> Result<VoxelBounds, SecondaryActionOutcome> {
    let direction = crate::world::aim_player_at_voxel(registries, state, position)
        .map_err(SecondaryActionOutcome::StructuralTargetRejected)?;
    let reached =
        crate::world::raycast_player_air_voxel(registries, state, direction, |voxel, _| {
            (voxel == position).then_some(())
        })
        .map_err(SecondaryActionOutcome::StructuralTargetRejected)?;
    if reached.is_none() {
        return Err(SecondaryActionOutcome::NoStructuralPlacementTarget);
    }
    super::validate_direct_placement_position(registries, state, position)
        .map_err(structural_placement_error)?;
    single_voxel_bounds(position)
        .ok_or(SecondaryActionOutcome::StructuralPlacementCoordinateOverflow)
}

pub(in crate::simulation::direct_actions) fn attempt_selected_timber_cover_placement(
    registries: &Registries,
    state: &mut AppState,
    direction: ViewDirection,
) -> SecondaryActionOutcome {
    let target = match resolve_supported_timber_target(registries, state, direction) {
        Ok(Some(target)) => target,
        Ok(None) => return SecondaryActionOutcome::NoStructuralPlacementTarget,
        Err(error) => return error,
    };
    if let Err(error) = validate_full_footprint_placement_position(state, target.bounds.min()) {
        return structural_placement_error(error);
    }
    let commodity = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let stack = match resolve_unique_carried_stack(registries, state, commodity) {
        Ok(stack) => stack,
        Err(outcome) => return outcome,
    };
    queue_or_commit_supported_timber(registries, state, &stack, direction, target)
}

/// Placement needs one physical material cohort, but an invalid pointed post
/// should not hide a co-located fuel transaction that can combine several lots.
/// Structural-face support takes priority over the terrain-face rejection.
fn resolve_member_stack_for_pointed_use(
    registries: &Registries,
    state: &AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
) -> Result<crate::inventory::MaterialStackProjection, SecondaryActionOutcome> {
    let selection = resolve_unique_carried_stack(registries, state, commodity);
    if matches!(
        &selection,
        Err(SecondaryActionOutcome::AmbiguousMaterialStacks { .. })
    ) && commodity == CommodityKey::new(MATERIAL_WOOD, FORM_LOG)
        && matches!(
            resolve_supported_timber_target(registries, state, direction),
            Ok(None)
        )
        && let Ok((face, _)) = resolve_direct_placement_target(registries, state, direction)
        && face != CubeFace::Top
    {
        return Err(SecondaryActionOutcome::StructuralPlacementRequiresTopFace { face });
    }
    selection
}

pub(in crate::simulation::direct_actions) fn attempt_selected_member_placement(
    registries: &Registries,
    state: &mut AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
) -> Option<SecondaryActionOutcome> {
    let member = BasicStructuralMember::from_commodity(commodity)?;
    if member == BasicStructuralMember::Panel {
        return None;
    }
    let stack = match resolve_member_stack_for_pointed_use(registries, state, commodity, direction)
    {
        Ok(stack) => stack,
        Err(outcome) => return Some(outcome),
    };
    if !member.requires_grounding() {
        match resolve_supported_timber_target(registries, state, direction) {
            Ok(Some(target)) => {
                return Some(queue_or_commit_supported_timber(
                    registries, state, &stack, direction, target,
                ));
            }
            Ok(None) => {}
            Err(error) => return Some(error),
        }
    }
    let bounds = match resolve_grounded_member_bounds(registries, state, direction) {
        Ok(bounds) => bounds,
        Err(error) => return Some(error),
    };
    if !state.control_tick().is_simulation_boundary() {
        return Some(queue_secondary_use(
            state,
            direction,
            BufferedSecondaryTarget::GroundedMember {
                destination: bounds.min(),
            },
        ));
    }
    Some(commit_grounded_member(registries, state, &stack, bounds))
}

fn resolve_grounded_member_bounds(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Result<VoxelBounds, SecondaryActionOutcome> {
    let (face, position) = resolve_direct_placement_target(registries, state, direction)
        .map_err(structural_placement_error)?;
    if face != CubeFace::Top {
        return Err(SecondaryActionOutcome::StructuralPlacementRequiresTopFace { face });
    }
    single_voxel_bounds(position)
        .ok_or(SecondaryActionOutcome::StructuralPlacementCoordinateOverflow)
}

/// The clear terrain top-face gesture selects a column rather than a campfire.
/// This is target resolution only: material, work, and support admission remain
/// with the canonical member validator at the actual execution boundary.
pub(in crate::simulation) fn project_pointed_stone_column_target(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Option<crate::spatial::VoxelCoord> {
    let stone = BasicStructuralMember::StoneColumn.commodity();
    if state.logistics().active_selection()
        != Some(crate::logistics::PlayerActiveSelection::material(stone))
    {
        return None;
    }
    resolve_grounded_member_bounds(registries, state, direction)
        .ok()
        .map(|bounds| bounds.min())
}

fn validate_grounded_member(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: VoxelBounds,
) -> Result<ValidatedPlayerGroundedStructuralConstructionStart, SecondaryActionOutcome> {
    let member = BasicStructuralMember::from_commodity(stack.commodity())
        .ok_or(SecondaryActionOutcome::MaterialNotContextual)?;
    validate_grounded_member_kind(registries, state, stack, bounds, member)
}

fn validate_grounded_member_kind(
    registries: &Registries,
    state: &AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: VoxelBounds,
    member: BasicStructuralMember,
) -> Result<ValidatedPlayerGroundedStructuralConstructionStart, SecondaryActionOutcome> {
    let (length, area) = member.dimensions();
    let geometry = StructuralElementGeometry::new(bounds, length, area)
        .unwrap_or_else(|error| panic!("built-in grounded member geometry is invalid: {error}"));
    let plan = GroundedStructuralElementPlan::new(
        member.profile(),
        member.commodity().material(),
        geometry,
    );
    validate_start_player_grounded_structural_construction_from_stack(
        registries,
        state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        plan,
        stack,
    )
    .map_err(SecondaryActionOutcome::StructuralPlacementRejected)
}

fn commit_grounded_member(
    registries: &Registries,
    state: &mut AppState,
    stack: &crate::inventory::MaterialStackProjection,
    bounds: VoxelBounds,
) -> SecondaryActionOutcome {
    match validate_grounded_member(registries, state, stack, bounds) {
        Ok(validated) => {
            let work = validated.commit(state).unwrap_or_else(|error| {
                panic!(
                    "runtime invariant broken: synchronous timber placement became stale: {error}"
                )
            });
            SecondaryActionOutcome::StructuralConstructionStarted(work)
        }
        Err(error) => error,
    }
}

/// Revalidate the original physical destination without allowing contextual
/// fallback to another member, terrain placement, storage, or combustion.
pub(in crate::simulation::direct_actions) fn attempt_buffered_member_placement(
    registries: &Registries,
    state: &mut AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
    expected: BufferedSecondaryTarget,
) -> SecondaryActionOutcome {
    let is_board = commodity == CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let is_log = commodity == CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    let grounded_only = BasicStructuralMember::from_commodity(commodity)
        .is_some_and(BasicStructuralMember::requires_grounding);
    match expected {
        BufferedSecondaryTarget::SupportedTimber { .. } if is_board || is_log => {
            let Ok(Some(target)) = resolve_supported_timber_target(registries, state, direction)
            else {
                return SecondaryActionOutcome::BufferedContextChanged;
            };
            if target.buffered_target() != expected {
                return SecondaryActionOutcome::BufferedContextChanged;
            }
            if is_board
                && let Err(error) =
                    validate_full_footprint_placement_position(state, target.bounds.min())
            {
                return structural_placement_error(error);
            }
            let stack = match resolve_unique_carried_stack(registries, state, commodity) {
                Ok(stack) => stack,
                Err(outcome) => return outcome,
            };
            commit_supported_timber(registries, state, &stack, target.bounds, target.supports)
        }
        BufferedSecondaryTarget::GroundedMember { destination } if is_log || grounded_only => {
            if is_log
                && !matches!(
                    resolve_supported_timber_target(registries, state, direction),
                    Ok(None)
                )
            {
                return SecondaryActionOutcome::BufferedContextChanged;
            }
            let Ok(bounds) = resolve_grounded_member_bounds(registries, state, direction) else {
                return SecondaryActionOutcome::BufferedContextChanged;
            };
            if bounds.min() != destination {
                return SecondaryActionOutcome::BufferedContextChanged;
            }
            let stack = match resolve_unique_carried_stack(registries, state, commodity) {
                Ok(stack) => stack,
                Err(outcome) => return outcome,
            };
            commit_grounded_member(registries, state, &stack, bounds)
        }
        BufferedSecondaryTarget::GroundedMember { .. }
        | BufferedSecondaryTarget::SupportedTimber { .. }
        | BufferedSecondaryTarget::CombustionStore { .. }
        | BufferedSecondaryTarget::CombustionAssembly { .. } => {
            SecondaryActionOutcome::BufferedContextChanged
        }
    }
}
