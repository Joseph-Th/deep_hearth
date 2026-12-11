//! Selected-material contextual secondary use and owner-specific action dispatch.

use crate::content::{FORM_BOARD, FORM_LOG, MATERIAL_WOOD};
use crate::core::state::AppState;
use crate::inventory::{
    MaterialStackChoice, MaterialStackProjection, resolve_material_stack_choice,
};
use crate::logistics::BufferedSecondaryTarget;
use crate::material::CommodityKey;
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::ViewDirection;
use crate::survival::{EatStackToTargetError, validate_eat_stack_to_full_control_rate};

use super::SecondaryActionOutcome;
use super::placement::{
    attempt_buffered_member_placement, attempt_selected_member_placement,
    attempt_selected_storage_placement, attempt_selected_timber_cover_placement,
    has_pointed_timber_target, project_pointed_stone_column_target,
};

mod combustion;
mod gathering;
mod material_choice;

use combustion::{
    attempt_buffered_combustion, attempt_selected_combustion, queue_or_attempt_selected_combustion,
};
pub(super) use gathering::{
    attempt_empty_hand_secondary_action, attempt_explicit_surface_gathering,
    attempt_selected_drinking, attempt_selected_surface_gathering,
};
pub(super) use material_choice::resolve_unique_carried_stack;

pub(super) fn attempt_selected_secondary_action(
    registries: &Registries,
    state: &mut AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
) -> SecondaryActionOutcome {
    if crate::world::is_backfill_material(commodity) {
        return match crate::world::backfill_selected_terrain(
            registries, state, commodity, direction,
        ) {
            Ok(outcome) => SecondaryActionOutcome::TerrainBackfilled(outcome),
            Err(error) => SecondaryActionOutcome::TerrainBackfillRejected(error),
        };
    }
    // Boards are cover material, fuel-rack material, and campfire fuel.
    // A physically pointed member selects cover construction first; a terrain face
    // instead selects storage. Without either target, try local combustion before
    // reporting the structural miss.
    if commodity == CommodityKey::new(MATERIAL_WOOD, FORM_BOARD) {
        let cover = attempt_selected_timber_cover_placement(registries, state, direction);
        if cover != SecondaryActionOutcome::NoStructuralPlacementTarget {
            return cover;
        }
        if let Some(storage) =
            attempt_selected_storage_placement(registries, state, commodity, direction)
            && storage != SecondaryActionOutcome::NoStoragePlacementTarget
        {
            return storage;
        }
        return attempt_selected_combustion(registries, state, commodity).unwrap_or(cover);
    }
    if let Some(outcome) =
        attempt_selected_storage_placement(registries, state, commodity, direction)
    {
        return outcome;
    }
    let timber = CommodityKey::new(MATERIAL_WOOD, FORM_LOG);
    if commodity == timber
        && has_pointed_timber_target(registries, state, direction)
        && let Some(outcome) =
            attempt_selected_member_placement(registries, state, commodity, direction)
    {
        // An impossible pointed post (including a side-face aim or an obstructed
        // site) cannot shadow a viable local fuel use. Valid construction and
        // its deferred admission keep priority over co-located combustion.
        if matches!(
            outcome,
            SecondaryActionOutcome::StructuralPlacementIntersectsPlayer { .. }
                | SecondaryActionOutcome::StructuralPlacementRequiresTopFace { .. }
                | SecondaryActionOutcome::StructuralPlacementLocationOccupied { .. }
                | SecondaryActionOutcome::StructuralPlacementOccupied { .. }
                | SecondaryActionOutcome::StructuralPlacementWorldUnavailable { .. }
                | SecondaryActionOutcome::StructuralPlacementCoordinateOverflow
        ) {
            // Retain the exact fuel target when this construction gesture
            // resolves to delayed refueling.
            if let Some(combustion) =
                queue_or_attempt_selected_combustion(registries, state, commodity, direction)
            {
                return combustion;
            }
        }
        return outcome;
    }
    // Loose stone can assemble a fire at the actor or become a column at
    // an independently pointed clear site. Do not spend stone on a fire
    // when a valid destination selects construction but lacks enough mass.
    if project_pointed_stone_column_target(registries, state, direction).is_some()
        && let Some(outcome) =
            attempt_selected_member_placement(registries, state, commodity, direction)
    {
        return outcome;
    }
    if let Some(outcome) = attempt_selected_combustion(registries, state, commodity) {
        return outcome;
    }
    if let Some(outcome) =
        attempt_selected_member_placement(registries, state, commodity, direction)
    {
        return outcome;
    }
    if registries.survival().get_food(commodity).is_none() {
        return SecondaryActionOutcome::MaterialNotContextual;
    }
    let stack = match resolve_unique_carried_stack(registries, state, commodity) {
        Ok(stack) => stack,
        Err(outcome) => return outcome,
    };
    eat_stack(registries, state, &stack)
}

/// Execute only the physical action selected when the gesture was queued.
pub(super) fn attempt_buffered_selected_action(
    registries: &Registries,
    state: &mut AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
    target: BufferedSecondaryTarget,
) -> SecondaryActionOutcome {
    match target {
        BufferedSecondaryTarget::GroundedMember { .. }
        | BufferedSecondaryTarget::SupportedTimber { .. } => {
            attempt_buffered_member_placement(registries, state, commodity, direction, target)
        }
        BufferedSecondaryTarget::CombustionStore { .. }
        | BufferedSecondaryTarget::CombustionAssembly { .. } => {
            attempt_buffered_combustion(registries, state, commodity, target)
        }
    }
}

/// Explicit stack choices use the same direct eating transaction as selected
/// food, but preserve the chosen physical cohort when the commodity is ambiguous.
pub(super) fn attempt_selected_eating(
    registries: &Registries,
    state: &mut AppState,
    choice: MaterialStackChoice,
) -> SecondaryActionOutcome {
    match validate_player_action(state) {
        Ok(_) => {}
        Err(PlayerActionValidationError::PlayerNotAdmitted) => {
            return SecondaryActionOutcome::PlayerNotAdmitted;
        }
        Err(PlayerActionValidationError::PlayerDead) => {
            return SecondaryActionOutcome::PlayerDead;
        }
    }
    let stack = match resolve_material_stack_choice(registries, state, choice) {
        Ok(stack) => stack,
        Err(error) => {
            return SecondaryActionOutcome::EatingRejected(EatStackToTargetError::Stack(error));
        }
    };
    if registries.survival().get_food(stack.commodity()).is_none() {
        return SecondaryActionOutcome::EatingRejected(EatStackToTargetError::NotEdible {
            commodity: stack.commodity(),
        });
    }
    eat_stack(registries, state, &stack)
}

fn eat_stack(
    registries: &Registries,
    state: &mut AppState,
    stack: &MaterialStackProjection,
) -> SecondaryActionOutcome {
    // Hotbar bindings survive depletion, but an actual meal starts on
    // the input frame with canonical custody and survival admission.
    match validate_eat_stack_to_full_control_rate(registries, state, stack) {
        Ok(Some(validated)) => {
            let outcome = validated.commit(state).unwrap_or_else(|error| {
                panic!(
                    "runtime invariant broken: synchronous selected-food use became stale: {error}"
                )
            });
            SecondaryActionOutcome::EatingStarted(outcome)
        }
        Ok(None) => SecondaryActionOutcome::AlreadySatisfied,
        Err(error) => SecondaryActionOutcome::EatingRejected(error),
    }
}

#[cfg(test)]
#[path = "secondary_tests.rs"]
mod tests;
