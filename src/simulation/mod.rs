//! Canonical control-rate simulation stepping; ordered slow-tick settlement lives in `slow_tick`.

mod control;
mod direct_actions;
mod error;
mod fast_forward;
mod outcome;
mod planning;
mod player_death;
mod slow_tick;

pub use control::{PlayerDirectControlInput, PrimaryControlIntent, SecondaryControlIntent};
pub use direct_actions::{
    project_pointed_equipment_pickup_target, project_pointed_tree_break_target,
};
pub use error::TickError;
pub use outcome::{
    ActiveSelectionDropOutcome, ControlTickOutcome, PrimaryActionOutcome,
    QuickAccessSelectionOutcome, SecondaryActionOutcome, TickOutcome,
};

/// Authorize one terrain-only cut at the current aim, or return no plan if a
/// tree or structural target takes priority. No state changes during admission.
pub fn validate_pointed_terrain_excavation(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
) -> Result<
    Option<crate::world::ValidatedPlayerBlockExcavationStart>,
    crate::world::BlockExcavationError,
> {
    direct_actions::validate_pointed_terrain_excavation(registries, state, direction, None, None)
}

/// Admit the same held-tool terrain cut into an explicit local stockpile.
pub fn validate_pointed_terrain_excavation_to(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
    destination: crate::inventory::StockpileId,
) -> Result<
    Option<crate::world::ValidatedPlayerBlockExcavationStart>,
    crate::world::BlockExcavationError,
> {
    direct_actions::validate_pointed_terrain_excavation(
        registries,
        state,
        direction,
        Some(destination),
        None,
    )
}

/// Authorize a held-tool terrain cut no larger than a caller's outstanding
/// material requirement. The same ray, equipment, custody and work checks
/// apply, including the ordinary smaller-feasible-cut search.
pub fn validate_pointed_terrain_excavation_limited(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
    destination: Option<crate::inventory::StockpileId>,
    limit: crate::core::quantity::Mass,
) -> Result<
    Option<crate::world::ValidatedPlayerBlockExcavationStart>,
    crate::world::BlockExcavationError,
> {
    direct_actions::validate_pointed_terrain_excavation(
        registries,
        state,
        direction,
        destination,
        Some(limit),
    )
}

/// An exact-cell member placement admitted by the same owners as pointed use.
#[must_use]
pub enum ValidatedMemberPlacement {
    Grounded(crate::structural::ValidatedPlayerGroundedStructuralConstructionStart),
    Supported(crate::structural::ValidatedPlayerSupportedStructuralConstructionStart),
}

impl ValidatedMemberPlacement {
    pub fn commit(
        self,
        state: &mut crate::core::state::AppState,
    ) -> Result<
        crate::labor::StructuralConstructionWork,
        crate::structural::PlayerGroundedStructuralConstructionCommitError,
    > {
        match self {
            Self::Grounded(plan) => plan.commit(state),
            Self::Supported(plan) => plan.commit(state),
        }
    }
}

/// Nearby candidate cells for the ordinary structural placement catalogs. These
/// are not admission results: each selected stack/cell still requires the
/// exact placement validator, including visibility, support and work checks.
pub fn player_member_placement_candidates(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
) -> std::collections::BTreeSet<crate::spatial::VoxelCoord> {
    use crate::spatial::CubeFace;
    use crate::structural::{StructuralLifecycle, available_player_local_structural_members};
    const SIDES: [CubeFace; 4] = [
        CubeFace::North,
        CubeFace::South,
        CubeFace::East,
        CubeFace::West,
    ];
    let mut candidates = std::collections::BTreeSet::new();
    let Some(player) = state.logistics().player().map(|player| player.position()) else {
        return candidates;
    };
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
    for member in available_player_local_structural_members(registries, state) {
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

/// Validate exact destination placement of an authored grounded or supported member.
/// All variants require a
/// reachable visible air cell and the ordinary material, support and work checks.
/// The stack must come from carried or exact-local unmounted custody.
pub fn validate_start_player_member_at(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    stack: &crate::inventory::MaterialStackProjection,
    position: crate::spatial::VoxelCoord,
) -> Result<ValidatedMemberPlacement, SecondaryActionOutcome> {
    direct_actions::validate_member_at(registries, state, stack, position)
}

/// Exact ordinary placement of a vertical wall or terrain-spanning deck
/// with explicit orientation. The ordinary construction owner admits work.
pub fn validate_start_player_oriented_member_at(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    stack: &crate::inventory::MaterialStackProjection,
    position: crate::spatial::VoxelCoord,
    kind: crate::content::BasicStructuralMember,
) -> Result<ValidatedMemberPlacement, SecondaryActionOutcome> {
    direct_actions::validate_oriented_member_at(registries, state, stack, position, kind)
}

/// Nearby geometric candidates for opposed terrain anchors. A candidate is
/// not a work or visibility admission; the selected stack and cell still
/// pass the ordinary exact placement validator.
pub fn player_terrain_span_candidates(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
) -> Vec<(
    crate::spatial::VoxelCoord,
    crate::content::BasicStructuralMember,
)> {
    use crate::content::BasicStructuralMember;
    use crate::world::{
        BlockStateId, first_missing_span_anchor, nearby_two_step_cells, player_eye_voxel,
    };
    let Some(player) = state.player_observation_position() else {
        return Vec::new();
    };
    let Some(eye) = player_eye_voxel(registries, state) else {
        return Vec::new();
    };
    nearby_two_step_cells(player)
        .chain(nearby_two_step_cells(eye))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|&cell| state.world().block_at(cell) == Some(BlockStateId::AIR))
        .flat_map(|cell| {
            [BasicStructuralMember::SpanX, BasicStructuralMember::SpanZ]
                .into_iter()
                .filter(move |&kind| first_missing_span_anchor(state, cell, kind, None).is_none())
                .map(move |kind| (cell, kind))
        })
        .collect()
}

/// Preview the physical destination of a pointed timber cover panel, without
/// committing work or materials. Uses the placement owner's target resolution.
pub fn project_pointed_timber_cover_target(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
) -> Result<Option<crate::spatial::VoxelCoord>, SecondaryActionOutcome> {
    direct_actions::project_pointed_timber_cover_target(registries, state, direction)
}

/// Preview the clear terrain top-face destination of selected stone. A target
/// selects column construction rather than local campfire assembly, but does
/// not imply material or work readiness.
pub fn project_pointed_stone_column_target(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
) -> Option<crate::spatial::VoxelCoord> {
    direct_actions::project_pointed_stone_column_target(registries, state, direction)
}

/// Preview the structural member selected by a pointed primary break, if any.
/// This uses the action owner's physical ray selection without starting work.
pub fn project_pointed_structural_break_target(
    registries: &crate::registry::Registries,
    state: &crate::core::state::AppState,
    direction: crate::spatial::ViewDirection,
) -> Result<Option<crate::structural::StructuralElementId>, usize> {
    direct_actions::project_pointed_structural_break_target(registries, state, direction)
}

use crate::core::state::{AppState, apply_control_clock_advance, debug_assert_runtime_invariants};
use crate::core::time::{ControlTick, SimulationTick};
use crate::labor::{PlayerWork, apply_player_work_tick, decide_player_work_control_tick};
use crate::logistics::{
    PlayerControlInput, apply_player_body_motion, decide_player_body_motion,
    player_body_uses_generated_world,
};
use crate::registry::Registries;
use crate::surface::{apply_automatic_surface_drop_pickup, decide_automatic_surface_drop_pickup};
use crate::survival::{
    SurvivalExertion, apply_survival_tick, control_exertion_between,
    decide_control_exertion_settlement,
};
use crate::world::{
    BlockExcavationTickError, apply_block_excavation_tick, decide_block_excavation_completion,
};

use direct_actions::{
    BufferedActionKind, attempt_direct_actions, attempt_direct_actions_after_quick_access,
    attempt_quick_access_selection,
};
use fast_forward::control_stepping_required;
use slow_tick::advance_simulation_tick;

/// Advances one canonical 20 Hz direct-control tick.
///
/// Each control tick advances the high-frequency clock and, when the admitted player's footprint
/// is backed by generated chunks, integrates authoritative body gravity/collision. Every 72nd
/// control tick also executes one complete slow-simulation quantum. Future horizontal movement,
/// direct block interaction, and combat phases belong on this surface rather than forcing slow
/// industrial/survival accounting to 20 Hz.
pub fn advance_control_tick(
    registries: &Registries,
    state: &mut AppState,
) -> Result<ControlTickOutcome, TickError> {
    advance_control_tick_with_direct_input(registries, state, PlayerDirectControlInput::NEUTRAL)
}

/// Advances one canonical 20 Hz direct-control tick with the sampled player input for this step.
pub fn advance_control_tick_with_input(
    registries: &Registries,
    state: &mut AppState,
    input: PlayerControlInput,
) -> Result<ControlTickOutcome, TickError> {
    advance_control_tick_with_direct_input(registries, state, PlayerDirectControlInput::new(input))
}

/// Advances one canonical 20 Hz control tick with locomotion and held primary-action intent.
pub fn advance_control_tick_with_direct_input(
    registries: &Registries,
    state: &mut AppState,
    input: PlayerDirectControlInput,
) -> Result<ControlTickOutcome, TickError> {
    let current = state.control_tick();
    let next_control = current
        .checked_next()
        .ok_or(TickError::ControlClockExhausted { current })?;
    // The slow boundary settles work and survival before accepting the final input.
    // Normally that subsequent body decision is infallible for validated gameplay
    // state. At exhaustion or a mutable work boundary, however, it can reject
    // after the slow owners have committed. Isolate only these exceptional steps
    // so an error cannot leave the caller with a partially advanced simulation.
    if next_control.is_simulation_boundary()
        && boundary_body_motion_needs_transaction(registries, state, input)
    {
        let mut staged = state.snapshot_for_control_transaction();
        let outcome = advance_control_tick_unstaged(registries, &mut staged, input, next_control)?;
        *state = staged;
        return Ok(outcome);
    }
    advance_control_tick_unstaged(registries, state, input, next_control)
}

fn boundary_body_motion_needs_transaction(
    registries: &Registries,
    state: &AppState,
    input: PlayerDirectControlInput,
) -> bool {
    if !player_body_uses_generated_world(state, registries.survival().physiology().locomotion()) {
        return false;
    }
    !state.can_spend_logistics_revisions(1)
        || (state.player_work().active().is_some()
            && input.movement() != PlayerControlInput::NEUTRAL)
        || decide_player_body_motion(registries, state, input.movement(), true).is_err()
}

/// Executes the already-admitted control step; the caller guards exceptional
/// boundary movement with a staging copy before this may commit slow owners.
fn advance_control_tick_unstaged(
    registries: &Registries,
    state: &mut AppState,
    input: PlayerDirectControlInput,
    next_control: ControlTick,
) -> Result<ControlTickOutcome, TickError> {
    let world_revision_before = state.world().revision();
    if next_control.simulation_tick() == state.tick() {
        let body_plan = decide_player_body_motion(registries, state, input.movement(), false)
            .map_err(TickError::PlayerBodyMotion)?;
        let control_excavation = match state.player_work().active() {
            Some(PlayerWork::BlockExcavation { work }) if work.completes_at() == next_control => {
                let elapsed_before = work
                    .elapsed_control_ticks_at_boundary(state.tick())
                    .unwrap_or_else(|| unreachable!("current excavation boundary must be valid"));
                let elapsed_after = work
                    .duration_control_ticks()
                    .unwrap_or_else(|| unreachable!("excavation completion cannot precede start"));
                let method = registries
                    .mining()
                    .get_method(work.method())
                    .unwrap_or_else(|| {
                        panic!("runtime invariant broken: excavation method disappeared")
                    });
                let tail_exertion =
                    control_exertion_between(method.exertion(), elapsed_before, elapsed_after)
                        .unwrap_or_else(|| panic!("excavation control-rate exertion overflowed"));
                let survival_plan =
                    decide_control_exertion_settlement(registries, state, tail_exertion).map_err(
                        |error| match error {
                            crate::survival::SurvivalTickError::RevisionExhausted => {
                                TickError::SurvivalRevisionExhausted
                            }
                            crate::survival::SurvivalTickError::EnergyCostOverflow => {
                                TickError::SurvivalEnergyCostOverflow
                            }
                            crate::survival::SurvivalTickError::HydrationCostOverflow => {
                                TickError::SurvivalHydrationCostOverflow
                            }
                        },
                    )?;
                let excavation_plan = decide_block_excavation_completion(
                    registries,
                    state,
                    state.inventory(),
                    next_control,
                    state.tick(),
                )
                .map_err(map_block_excavation_tick_error)?
                .unwrap_or_else(|| {
                    panic!("runtime invariant broken: due control-rate excavation produced no completion plan")
                });
                let player_work_plan = decide_player_work_control_tick(state, next_control)
                    .map_err(|_| TickError::PlayerWorkRevisionExhausted)?;
                Some((excavation_plan, survival_plan, player_work_plan))
            }
            _ => None,
        };
        let body_motion = apply_player_body_motion(state, body_plan);
        let block_excavation =
            if let Some((excavation_plan, survival_plan, player_work_plan)) = control_excavation {
                let outcome = apply_block_excavation_tick(registries, state, Some(excavation_plan));
                let _ = apply_survival_tick(state, survival_plan);
                let _ = apply_player_work_tick(state, player_work_plan);
                outcome
            } else {
                None
            };
        apply_control_clock_advance(state, next_control);
        let surface_drop_pickup = decide_automatic_surface_drop_pickup(registries, state)
            .map(|plan| apply_automatic_surface_drop_pickup(state, plan));
        let direct_actions = attempt_direct_actions(registries, state, input, None, None);
        debug_assert_runtime_invariants(registries, state, world_revision_before);
        return Ok(ControlTickOutcome::new(
            next_control,
            None,
            body_motion,
            surface_drop_pickup,
            block_excavation,
            direct_actions,
        ));
    }
    debug_assert!(next_control.is_simulation_boundary());
    let settlement_plan =
        decide_player_body_motion(registries, state, PlayerControlInput::NEUTRAL, true)
            .map_err(TickError::PlayerBodyMotion)?;
    let locomotion_exertion = settlement_plan
        .as_ref()
        .map_or(SurvivalExertion::REST, |plan| {
            plan.settled_locomotion_exertion()
        });
    let fall_vitality_loss_ppm = settlement_plan
        .as_ref()
        .map_or(0, |plan| plan.settled_fall_vitality_loss_ppm());
    // The slow tick may be fatal. Record buffered intent before the death transition clears it:
    // the outer control step still owes the actor an observable rejection.
    let buffered_action = BufferedActionKind::current(state);
    let simulation = advance_simulation_tick(
        registries,
        state,
        next_control.simulation_tick(),
        locomotion_exertion,
        fall_vitality_loss_ppm,
    )?;
    let player_dead = state
        .survival()
        .player()
        .is_some_and(|player| player.vitality() == crate::survival::Vitality::ZERO);
    // Buffered interactions are tied to the physical position at admission. Do not
    // suppress a new movement sample to keep a queued gesture artificially valid:
    // its owner rejects the stale context after the body actually moves.
    let body_plan = decide_player_body_motion(registries, state, input.movement(), true)
        .map_err(TickError::PlayerBodyMotion)?;
    let body_motion = apply_player_body_motion(state, body_plan);
    let surface_drop_pickup = decide_automatic_surface_drop_pickup(registries, state)
        .map(|plan| apply_automatic_surface_drop_pickup(state, plan));
    let quick_access = attempt_quick_access_selection(state, input.quick_access_slot());
    let (pending_primary, pending_secondary) = buffered_action.map_or((None, None), |action| {
        action.settle(registries, state, input, player_dead)
    });
    let direct_actions = attempt_direct_actions_after_quick_access(
        registries,
        state,
        input,
        quick_access,
        pending_primary,
        pending_secondary,
    );
    let block_excavation = simulation.block_excavation();
    debug_assert_runtime_invariants(registries, state, world_revision_before);
    debug_assert_eq!(state.control_tick(), next_control);
    Ok(ControlTickOutcome::new(
        next_control,
        Some(simulation),
        body_motion,
        surface_drop_pickup,
        block_excavation,
        direct_actions,
    ))
}

fn map_block_excavation_tick_error(error: BlockExcavationTickError) -> TickError {
    match error {
        BlockExcavationTickError::MaterialLotId => TickError::MaterialLotIdExhausted,
        BlockExcavationTickError::InventoryRevision => TickError::InventoryRevisionExhausted,
        BlockExcavationTickError::SurfaceResourceId => TickError::SurfaceResourceIdExhausted,
        BlockExcavationTickError::SurfaceRevision => TickError::SurfaceRevisionExhausted,
        BlockExcavationTickError::WorldRevision => TickError::WorldRevisionExhausted,
        BlockExcavationTickError::EquipmentRevision => TickError::EquipmentRevisionExhausted,
    }
}

/// Advances atomically to the next slow-simulation boundary when no control-rate consequence can
/// occur during the skipped neutral-control interval.
///
/// Headless/process-only states, players outside generated body truth, and a standing grounded
/// motionless generated-world player with settled locomotion may use this fast path. Buffered
/// input, unsettled fall injury, crouch/air/motion, control-rate excavation, movable temple
/// support, due construction or stored-matter loads on the player's support chain, and local
/// collectible drops still require exact 50 ms stepping and return
/// `TickError::ControlSteppingRequired`.
pub fn advance_tick(
    registries: &Registries,
    state: &mut AppState,
) -> Result<TickOutcome, TickError> {
    if control_stepping_required(registries, state) {
        return Err(TickError::ControlSteppingRequired {
            current: state.control_tick(),
        });
    }
    let current = state.tick();
    let next_tick = SimulationTick::new(current.value().checked_add(1).ok_or(
        TickError::ControlClockExhausted {
            current: state.control_tick(),
        },
    )?);
    if crate::core::time::ControlTick::from_simulation_tick(next_tick).is_none() {
        return Err(TickError::ControlClockExhausted {
            current: state.control_tick(),
        });
    }
    advance_simulation_tick(registries, state, next_tick, SurvivalExertion::REST, 0)
}

/// Advance neutral input by at most the supplied control-frame budget.
///
/// When the next slow boundary fits the budget, reuse the guarded slow-tick
/// path. Otherwise, or when any control-rate consequence could occur, execute
/// exactly one control frame. Never cross more than one slow boundary, so
/// callers can observe all events and stop at the first changed condition.
pub fn advance_neutral_control_span(
    registries: &Registries,
    state: &mut AppState,
    limit: std::num::NonZeroU64,
) -> Result<ControlTickOutcome, TickError> {
    let scale = crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    let remaining = scale - state.control_tick().value() % scale;
    if limit.get() > 1 && remaining <= limit.get() {
        match advance_tick(registries, state) {
            Ok(simulation) => {
                let block_excavation = simulation.block_excavation();
                return Ok(ControlTickOutcome::new(
                    state.control_tick(),
                    Some(simulation),
                    None,
                    None,
                    block_excavation,
                    outcome::DirectActionOutcomes::new(None, None, None, None),
                ));
            }
            Err(TickError::ControlSteppingRequired { .. }) => {}
            Err(error) => return Err(error),
        }
    }
    advance_control_tick(registries, state)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
