//! Local relocation of a living juvenile, without synthetic saplings or hidden biomass.
//!
//! The tree retains its generated seed origin and growth clock. Unlike a seed-sowing
//! mechanic this operation moves an entire existing, small sapling and all of its wood.

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::player::{PlayerActionGuard, PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::{CubeFace, VoxelCoord, WorldPoint};

use super::TreeSpecies;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaplingTransplantError {
    PlayerNotAdmitted,
    PlayerDead,
    PlayerBusy,
    PlayerMoving,
    PlayerAirborne,
    PreparedStrikeActive,
    SourceUnavailable { root: VoxelCoord },
    SourceSupportsFixedFooting { root: VoxelCoord },
    TooMature { root: VoxelCoord },
    SourceRemote { root: VoxelCoord },
    DestinationRemote { root: VoxelCoord },
    DestinationBlocked { root: VoxelCoord },
    WorldRevisionExhausted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaplingTransplantCommitError {
    TickChanged,
    WorldChanged,
    LogisticsChanged,
    PlayerMoved,
    SurvivalChanged,
    PlayerWorkChanged,
    CombatChanged,
    SurfaceChanged,
    StructuresChanged,
    PhysicalConditionsChanged,
}

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaplingTransplantOutcome {
    from: VoxelCoord,
    to: VoxelCoord,
    wood: Mass,
}

impl SaplingTransplantOutcome {
    #[must_use]
    pub const fn from(self) -> VoxelCoord {
        self.from
    }
    #[must_use]
    pub const fn to(self) -> VoxelCoord {
        self.to
    }
    #[must_use]
    pub const fn wood(self) -> Mass {
        self.wood
    }
}

#[must_use]
pub struct ValidatedSaplingTransplant {
    from: VoxelCoord,
    to: VoxelCoord,
    wood: Mass,
    expected_tick: SimulationTick,
    expected_world_revision: u64,
    next_world_revision: u64,
    expected_logistics_revision: u64,
    expected_player_work_revision: u64,
    expected_combat_revision: u64,
    expected_surface_revision: u64,
    expected_structure_revision: u64,
    expected_foot: WorldPoint,
    player_action: PlayerActionGuard,
}

impl ValidatedSaplingTransplant {
    /// Every actor, surface and obstruction fact is checked again before mutating the world.
    pub fn commit(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<SaplingTransplantOutcome, SaplingTransplantCommitError> {
        if state.tick() != self.expected_tick {
            return Err(SaplingTransplantCommitError::TickChanged);
        }
        if state.world().revision() != self.expected_world_revision {
            return Err(SaplingTransplantCommitError::WorldChanged);
        }
        if state.logistics().revision() != self.expected_logistics_revision {
            return Err(SaplingTransplantCommitError::LogisticsChanged);
        }
        if state.player_work().revision() != self.expected_player_work_revision {
            return Err(SaplingTransplantCommitError::PlayerWorkChanged);
        }
        if state.combat().revision() != self.expected_combat_revision {
            return Err(SaplingTransplantCommitError::CombatChanged);
        }
        if state.surface().revision() != self.expected_surface_revision {
            return Err(SaplingTransplantCommitError::SurfaceChanged);
        }
        if state.structures().revision() != self.expected_structure_revision {
            return Err(SaplingTransplantCommitError::StructuresChanged);
        }
        if state
            .logistics()
            .player()
            .map(|player| player.body().foot_position())
            != Some(self.expected_foot)
        {
            return Err(SaplingTransplantCommitError::PlayerMoved);
        }
        self.player_action
            .precheck(state)
            .map_err(|_| SaplingTransplantCommitError::SurvivalChanged)?;
        if validate_transplant_juvenile(registries, state, self.from, self.to).is_err() {
            return Err(SaplingTransplantCommitError::PhysicalConditionsChanged);
        }
        let state_tick = state.tick();
        state.world_state_mut().transplant_tree(
            registries.world(),
            self.from,
            self.to,
            self.expected_world_revision,
            self.next_world_revision,
            state_tick,
        );
        Ok(SaplingTransplantOutcome {
            from: self.from,
            to: self.to,
            wood: self.wood,
        })
    }
}

fn beside(player: VoxelCoord, target: VoxelCoord) -> bool {
    player.y().abs_diff(target.y()) <= 1
        && VoxelCoord::new(player.x(), target.y(), player.z()).is_face_adjacent_to(target)
}

/// A single move between distinct cardinal neighbors of the same actor.
/// Trusted history can prove the displacement bound, not the former actor position.
pub(super) fn is_local_sapling_step(from: VoxelCoord, to: VoxelCoord) -> bool {
    from.x()
        .abs_diff(to.x())
        .checked_add(from.z().abs_diff(to.z()))
        == Some(2)
        && from.y().abs_diff(to.y()) <= 2
}

pub(crate) fn destination_clear(
    registries: &Registries,
    state: &AppState,
    root: VoxelCoord,
) -> bool {
    if !state
        .world()
        .has_standing_clearance(registries.world(), root)
        || !state.world().has_rootable_soil_floor(root)
    {
        return false;
    }
    let Some(head_y) = root.y().checked_add(1) else {
        return false;
    };
    [root, VoxelCoord::new(root.x(), head_y, root.z())]
        .into_iter()
        .all(|voxel| {
            !state.structures().has_embodied_member_at(voxel)
                && !state.logistics().has_stationary_occupant_at(voxel)
                && state
                    .surface()
                    .available_resources_at(Some(voxel))
                    .next()
                    .is_none()
                && !state.surface().rooted_biomass_occupies_voxel(voxel)
                && !crate::logistics::player_body_occupies_voxel(registries, state, voxel)
                && !crate::kobolds::opening_kobold_occupies_voxel(state, voxel)
                && !crate::kobolds::temple_caste_occupies_voxel(registries, state, voxel)
        })
}

/// Transplant an existing juvenile (less than 10 kg dry wood) across the player's
/// immediate standing position. No seed or sapling mass can appear ex nihilo.
///
/// Travel and carried saplings are not modeled: both roots must be beside the standing player.
pub fn validate_transplant_juvenile(
    registries: &Registries,
    state: &AppState,
    from: VoxelCoord,
    to: VoxelCoord,
) -> Result<ValidatedSaplingTransplant, SaplingTransplantError> {
    let player_action = validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => SaplingTransplantError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => SaplingTransplantError::PlayerDead,
    })?;
    if state.player_work().active().is_some() {
        return Err(SaplingTransplantError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(SaplingTransplantError::PreparedStrikeActive);
    }
    if !crate::logistics::player_body_is_grounded(registries, state) {
        return Err(SaplingTransplantError::PlayerAirborne);
    }
    let player = state
        .logistics()
        .player()
        .expect("admitted player must have a logistics body");
    if player.body().horizontal_velocity() != crate::spatial::HorizontalVelocity::ZERO
        || player.body().vertical_velocity().nanometers_per_second() != 0
    {
        return Err(SaplingTransplantError::PlayerMoving);
    }
    // Reach must authorize observation before exposing existence or age
    // of world-owned woodland at the requested source coordinate.
    if !beside(player.position(), from) {
        return Err(SaplingTransplantError::SourceRemote { root: from });
    }
    if !beside(player.position(), to) {
        return Err(SaplingTransplantError::DestinationRemote { root: to });
    }
    let tree = state
        .world()
        .tree_at(from)
        .ok_or(SaplingTransplantError::SourceUnavailable { root: from })?;
    let wood = tree.wood_at(state.tick());
    if !tree.is_juvenile_at(state.tick()) {
        return Err(SaplingTransplantError::TooMature { root: from });
    }
    if super::tree_has_fixed_footing_claim(state, from) {
        return Err(SaplingTransplantError::SourceSupportsFixedFooting { root: from });
    }
    if !is_local_sapling_step(from, to) || !destination_clear(registries, state, to) {
        return Err(SaplingTransplantError::DestinationBlocked { root: to });
    }
    if !state.can_spend_world_revisions(1) {
        return Err(SaplingTransplantError::WorldRevisionExhausted);
    }
    let expected_world_revision = state.world().revision();
    Ok(ValidatedSaplingTransplant {
        from,
        to,
        wood,
        expected_tick: state.tick(),
        expected_world_revision,
        next_world_revision: expected_world_revision + 1,
        expected_logistics_revision: state.logistics().revision(),
        expected_player_work_revision: state.player_work().revision(),
        expected_combat_revision: state.combat().revision(),
        expected_surface_revision: state.surface().revision(),
        expected_structure_revision: state.structures().revision(),
        expected_foot: player.body().foot_position(),
        player_action,
    })
}

/// A current exact-local transplant choice, with the canonical admission blocker if any.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerSaplingTransplantOption {
    from: VoxelCoord,
    to: VoxelCoord,
    species: TreeSpecies,
    wood: Mass,
    blocker: Option<SaplingTransplantError>,
}

impl PlayerSaplingTransplantOption {
    pub const fn from(&self) -> VoxelCoord {
        self.from
    }
    pub const fn to(&self) -> VoxelCoord {
        self.to
    }
    pub const fn species(&self) -> TreeSpecies {
        self.species
    }
    pub const fn wood(&self) -> Mass {
        self.wood
    }
    pub const fn blocker(&self) -> Option<&SaplingTransplantError> {
        self.blocker.as_ref()
    }
}

/// Observes only cardinally adjacent juvenile roots and destinations within one metre of footing.
/// No remote tree records or unseen terrain are disclosed. Admission is rechecked at action time.
pub fn player_sapling_transplant_options(
    registries: &Registries,
    state: &AppState,
) -> Vec<PlayerSaplingTransplantOption> {
    let Some(position) = state.player_observation_position() else {
        return Vec::new();
    };
    let neighbors = [
        CubeFace::North,
        CubeFace::South,
        CubeFace::East,
        CubeFace::West,
    ]
    .into_iter()
    .filter_map(|face| face.adjacent_voxel(position))
    .flat_map(|site| {
        [0, -1, 1].into_iter().filter_map(move |dy| {
            site.y()
                .checked_add(dy)
                .map(|y| VoxelCoord::new(site.x(), y, site.z()))
        })
    })
    .collect::<Vec<_>>();
    // Retain level choices and their blockers; terraces must at least have
    // rooted standing space, as in the local shrub catalog.
    let destinations = neighbors
        .iter()
        .copied()
        .filter(|site| {
            site.y() == position.y()
                || (state.world().has_rootable_soil_floor(*site)
                    && state
                        .world()
                        .has_standing_clearance(registries.world(), *site))
        })
        .collect::<Vec<_>>();
    let mut options = Vec::new();
    for &from in &neighbors {
        let Some(tree) = state.world().tree_at(from) else {
            continue;
        };
        if !tree.is_juvenile_at(state.tick()) {
            continue;
        }
        for &to in &destinations {
            if !is_local_sapling_step(from, to) {
                continue;
            }
            options.push(PlayerSaplingTransplantOption {
                from,
                to,
                species: tree.species(),
                wood: tree.wood_at(state.tick()),
                blocker: validate_transplant_juvenile(registries, state, from, to).err(),
            });
        }
    }
    options
}

#[cfg(test)]
#[path = "transplant_footing_tests.rs"]
mod footing_tests;
