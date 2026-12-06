//! Bounded, unobstructed structural observation for explicit player recovery.

use crate::{AppState, Registries};

use super::{StructuralElementRecord, bounds_are_within_player_reach};

/// Observe only single-cell members that the living player can physically reach.
/// The horizontal index bounds the candidate search; the existing construction
/// reach check excludes obstructed cells, body overlap and distant members.
pub fn available_player_local_structural_members<'a>(
    registries: &Registries,
    state: &'a AppState,
) -> Vec<&'a StructuralElementRecord> {
    let Some(position) = state.player_observation_position() else {
        return Vec::new();
    };
    let reach = registries
        .survival()
        .physiology()
        .locomotion()
        .interaction_reach()
        .micrometers()
        .div_ceil(1_000_000);
    // A cell's nearest face and the player's position can both be fractional.
    let radius = i64::try_from(reach).unwrap_or(i64::MAX).saturating_add(1);
    state
        .structures()
        .elements_intersecting_horizontal_columns(
            position.x().saturating_sub(radius),
            position.x().saturating_add(radius),
            position.z().saturating_sub(radius),
            position.z().saturating_add(radius),
        )
        .filter(|member| bounds_are_within_player_reach(registries, state, member.bounds()))
        .collect()
}
