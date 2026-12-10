//! Contextual use, gathering and storage placement admission at the direct-control boundary.

use crate::core::state::AppState;
use crate::logistics::{
    BufferedSecondaryTarget, PlayerActiveSelection, take_player_pending_secondary_use,
    validate_buffer_player_secondary_use,
};
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::ViewDirection;

use super::super::control::SecondaryControlIntent;
use super::super::outcome::SecondaryActionOutcome;
use super::buffered::{buffered_context_matches, continues_secondary};
use super::placement::attempt_storage_placement;
use super::secondary::{
    attempt_buffered_selected_action, attempt_empty_hand_secondary_action,
    attempt_explicit_surface_gathering, attempt_selected_drinking, attempt_selected_eating,
    attempt_selected_secondary_action, attempt_selected_surface_gathering,
};

mod utility;

pub(super) fn attempt_secondary_action(
    registries: &Registries,
    state: &mut AppState,
    intent: Option<SecondaryControlIntent>,
) -> Option<SecondaryActionOutcome> {
    let intent = intent?;
    if state.logistics().pending_secondary_use().is_some() {
        if matches!(
            intent,
            SecondaryControlIntent::UseActive { direction } | SecondaryControlIntent::RepeatActive { direction }
                if continues_secondary(state, direction)
        ) {
            return Some(SecondaryActionOutcome::QueuedUntilSimulationBoundary);
        }
        // A fresh contextual selection, aim or actor position replaces the earlier
        // queued use; otherwise the old gesture fires or fails on the slow boundary.
        let _ = take_player_pending_secondary_use(state);
    }
    let (direction, pressed) = match intent {
        SecondaryControlIntent::UseActive { direction } => (direction, true),
        SecondaryControlIntent::RepeatActive { direction } => (direction, false),
        SecondaryControlIntent::GatherSurface { resource, mass } => {
            return Some(attempt_explicit_surface_gathering(
                registries, state, resource, mass,
            ));
        }
        SecondaryControlIntent::GatherSurfaceOption { option, mass } => {
            return Some(attempt_selected_surface_gathering(
                registries, state, option, mass,
            ));
        }
        SecondaryControlIntent::EatStack { choice } => {
            return Some(attempt_selected_eating(registries, state, choice));
        }
        SecondaryControlIntent::DrinkSource { store } => {
            return Some(attempt_selected_drinking(registries, state, store));
        }
        SecondaryControlIntent::PlaceStorage {
            definition,
            direction,
        } => {
            return Some(match validate_player_action(state) {
                Ok(_) => attempt_storage_placement(registries, state, definition, direction),
                Err(PlayerActionValidationError::PlayerNotAdmitted) => {
                    SecondaryActionOutcome::PlayerNotAdmitted
                }
                Err(PlayerActionValidationError::PlayerDead) => SecondaryActionOutcome::PlayerDead,
            });
        }
    };
    attempt_secondary_action_now(registries, state, direction, pressed)
}

/// Reserve one resolved physical action, not a new contextual search at the due tick.
pub(super) fn queue_secondary_use(
    state: &mut AppState,
    direction: ViewDirection,
    target: BufferedSecondaryTarget,
) -> SecondaryActionOutcome {
    match validate_buffer_player_secondary_use(state, direction, target) {
        Ok(validated) => {
            validated.commit(state).unwrap_or_else(|error| {
                panic!(
                    "runtime invariant broken: synchronous contextual-use buffering became stale: {error}"
                )
            });
            SecondaryActionOutcome::QueuedUntilSimulationBoundary
        }
        Err(error) => SecondaryActionOutcome::BufferRejected(error),
    }
}

/// Secondary equipment pointing is available only in an empty hand and
/// after the existing pointed utility controls have been resolved.
pub fn project_pointed_equipment_pickup_target(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Option<crate::logistics::PointedEquipmentPickupTarget> {
    if state.logistics().active_selection().is_some()
        || utility::pointed_control(registries, state, direction).is_some()
    {
        return None;
    }
    crate::logistics::project_pointed_equipment_pickup_target(registries, state, direction)
}

fn attempt_secondary_action_now(
    registries: &Registries,
    state: &mut AppState,
    direction: ViewDirection,
    pressed: bool,
) -> Option<SecondaryActionOutcome> {
    match validate_player_action(state) {
        Ok(_) => {}
        Err(PlayerActionValidationError::PlayerNotAdmitted) => {
            return Some(SecondaryActionOutcome::PlayerNotAdmitted);
        }
        Err(PlayerActionValidationError::PlayerDead) => {
            return Some(SecondaryActionOutcome::PlayerDead);
        }
    }
    match state.logistics().active_selection() {
        None => {
            if let Some(target) = utility::pointed_control(registries, state, direction) {
                return pressed.then(|| target.execute(registries, state));
            }
            if crate::logistics::project_pointed_equipment_pickup_target(
                registries, state, direction,
            )
            .is_some()
            {
                return pressed.then(
                    || match crate::logistics::validate_pointed_equipment_pickup(
                        registries, state, direction,
                    )
                    .and_then(|plan| plan.commit(registries, state))
                    {
                        Ok(equipment) => SecondaryActionOutcome::EquipmentPickedUp { equipment },
                        Err(error) => SecondaryActionOutcome::EquipmentPickupRejected(error),
                    },
                );
            }
            Some(attempt_empty_hand_secondary_action(registries, state))
        }
        Some(PlayerActiveSelection::Equipment(equipment)) => pressed.then(|| {
            match crate::logistics::validate_place_carried_equipment(
                registries, state, equipment, direction,
            )
            .and_then(|plan| plan.commit(registries, state))
            {
                Ok(position) => SecondaryActionOutcome::EquipmentPlaced {
                    equipment,
                    position,
                },
                Err(error) => SecondaryActionOutcome::EquipmentPlacementRejected(error),
            }
        }),
        Some(PlayerActiveSelection::Material(commodity)) => Some(
            attempt_selected_secondary_action(registries, state, commodity, direction),
        ),
    }
}

pub(super) fn attempt_pending_secondary_action(
    registries: &Registries,
    state: &mut AppState,
) -> Option<SecondaryActionOutcome> {
    let pending = take_player_pending_secondary_use(state)?;
    if !buffered_context_matches(
        state,
        pending.position(),
        Some(PlayerActiveSelection::Material(pending.commodity())),
    ) {
        return Some(SecondaryActionOutcome::BufferedContextChanged);
    }
    let direction = pending.direction().unwrap_or_else(|| {
        panic!("runtime invariant broken: trusted buffered contextual use has invalid direction")
    });
    Some(attempt_buffered_selected_action(
        registries,
        state,
        pending.commodity(),
        direction,
        pending.target(),
    ))
}
