//! Bounded visual landmarks for physically placed campfires.

use crate::core::state::AppState;
use crate::energy::EnergyStoreDefinitionId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::survival::Vitality;

/// A visible campfire, not a remote fuel inventory or an interaction handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleCampfire {
    pub position: VoxelCoord,
    pub definition: EnergyStoreDefinitionId,
    pub burning: bool,
}

/// Discover campfires through the generated world's existing physical eye ray.
/// Sight does not extend either the warmth radius or exact-local fuel access.
#[must_use]
pub fn available_visible_campfires(
    registries: &Registries,
    state: &AppState,
) -> Vec<VisibleCampfire> {
    let Some(from) = state.player_observation_position() else {
        return Vec::new();
    };
    if state
        .survival()
        .player()
        .is_none_or(|player| player.vitality() == Vitality::ZERO)
        || !state.world().has_generated_terrain_at(from)
    {
        return Vec::new();
    }
    state
        .logistics()
        .energy_store_locations_near(from, super::LANDMARK_SIGHT_HORIZONTAL_RADIUS)
        .into_iter()
        .filter_map(|(id, position)| {
            if position == from || position.y().abs_diff(from.y()) > 6 {
                return None;
            }
            let store = state.energy().get_store(id)?;
            let definition = registries.energy().get_store(store.definition())?;
            if !definition.is_local_warmth_source()
                || definition.combustion_profile().is_none()
                || !super::targeting::player_can_see_distant_cell(registries, state, position)
            {
                return None;
            }
            Some(VisibleCampfire {
                position,
                definition: store.definition(),
                burning: !store.stored().is_zero(),
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "campfire_sight_tests.rs"]
mod tests;
