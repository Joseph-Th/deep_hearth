//! An informed scout can defend its real fitted worksite tool at arm's reach.
//! After actual player contact, an informed scout may carry the same fitted
//! parts over one main patrol edge, sacrificing that trip's cargo opportunity.

use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::energy::assess_local_illumination;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{SurfaceResourceId, abrade_scavenged_tool_head, relocate_scavenged_drop_pair};
use crate::survival::{Vitality, apply_kobold_worksite_contact_injury};

use super::patrol::opening_resident_can_depart;
use super::scrap_tools::{
    KoboldPryHeadKind, KoboldScrapLever, carried_pry_tool, current_junction_scrap_lever,
    portable_pry_mass,
};
use super::{
    KoboldColony, KoboldRole, SCOUT_DETERRENT_LIGHT_LEVEL, SCOUT_SAFE_SCAVENGE_TEMPERATURE,
};

/// One observable, ready-to-grip local weapon. The read-only sighting and
/// actual contact share this gate, so no warning appears for an unfitted,
/// stolen, hot, exhausted, frightened or unreported tool. On generated terrain
/// the scout also needs the same physical footing as its other work slots.
pub(super) fn ready_worksite_tool(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
    at: SimulationTick,
) -> Option<KoboldScrapLever> {
    if colony.mobilized_at.is_none()
        || colony.returning
        || colony.scavenged_drop.is_some()
        || colony.is_staggered(KoboldRole::Scout)
        || colony.recently_shoved(KoboldRole::Scout, state.control_tick())
        || colony.wary_until.is_some_and(|due| due > at)
        || !opening_resident_can_depart(registries, state, colony.scout_position())
    {
        return None;
    }
    let tool = if colony.scout_step == 1 {
        current_junction_scrap_lever(state, colony)?
    } else {
        carried_pry_tool(state, colony)?
    };
    if tool.kind() == KoboldPryHeadKind::StoneWedge || !colony.pry_fitting?.completed_for(tool) {
        return None;
    }
    let head = state.surface().get(tool.head())?;
    (head.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
        && head.remaining_mass() > tool.kind().abrasion_per_split())
    .then_some(tool)
}

pub(super) fn scout_defends_visible_worksite(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
) -> bool {
    ready_worksite_tool(registries, state, colony, state.tick()).is_some()
        && assess_local_illumination(registries, state, colony.scout_position()).level()
            < SCOUT_DETERRENT_LIGHT_LEVEL
}

/// A single planned physical edge may carry a fitted implement instead of cargo.
pub(super) struct PortablePryEdge {
    pub(super) to: VoxelCoord,
    pub(super) at: SimulationTick,
    pub(super) physically_clear: bool,
    pub(super) frightened: bool,
    pub(super) allow_departure: bool,
}

#[must_use]
pub(super) struct PortablePryOutcome {
    pub(super) can_move: bool,
    pub(super) moved: bool,
    pub(super) abandoned_head: Option<SurfaceResourceId>,
}

/// Both parts move atomically, or the scout stays with the implement on return.
/// Immediate fear leaves the same parts exposed even if the retreat is blocked.
pub(super) fn settle_portable_pry_edge(
    registries: &Registries,
    state: &mut AppState,
    edge: PortablePryEdge,
) -> Option<PortablePryOutcome> {
    let colony = state.kobold_state().colony.as_ref()?;
    let from = colony.scout_position();
    if let Some(tool) = carried_pry_tool(state, colony) {
        if edge.frightened {
            state.kobold_state_mut().colony.as_mut()?.pry_fitting = None;
            return Some(PortablePryOutcome {
                can_move: edge.physically_clear,
                moved: false,
                abandoned_head: Some(tool.head()),
            });
        }
        let moved = edge.physically_clear
            && edge.to == colony.route[1]
            && relocate_scavenged_drop_pair(
                registries,
                state,
                [tool.handle(), tool.head()],
                from,
                edge.to,
            );
        return Some(PortablePryOutcome {
            can_move: moved,
            moved,
            abandoned_head: None,
        });
    }

    if !edge.allow_departure
        || !edge.physically_clear
        || edge.frightened
        || colony.scout_step != 1
        || edge.to != colony.route[2]
        || colony.scout_shoved_at.is_none()
        || colony.hungry
    {
        return None;
    }
    let tool = ready_worksite_tool(registries, state, colony, edge.at)?;
    (portable_pry_mass(state, tool)
        && relocate_scavenged_drop_pair(
            registries,
            state,
            [tool.handle(), tool.head()],
            from,
            edge.to,
        ))
    .then_some(PortablePryOutcome {
        can_move: true,
        moved: true,
        abandoned_head: None,
    })
}

/// Visible, physically bounded blow from a fitted tool. The head loses real mass
/// even when the player's body takes no matter-bearing injury output.
pub(super) fn attempt_worksite_counterstroke(
    registries: &Registries,
    state: &mut AppState,
    next_tick: SimulationTick,
) -> Option<(SurfaceResourceId, u32)> {
    let colony = state.kobold_state().colony.as_ref()?;
    let player = state.logistics().player()?.position();
    let resident = colony.scout_position();
    // The opening's authored traversal edge supplies adjacency authority before
    // terrain exists. In generated land the actual neighboring air cells and
    // unobstructed sight are sufficient: a player can walk alongside this
    // resident without following the scout's patrol graph.
    let contact_accessible = state.logistics().has_traversal_edge(resident, player)
        || (state.world().has_generated_terrain_at(resident)
            && state.world().has_generated_terrain_at(player));
    if !resident.is_face_adjacent_to(player)
        || !contact_accessible
        || !super::visibility::scout_visible_from(registries, state, resident, player)
        || assess_local_illumination(registries, state, resident).level()
            >= SCOUT_DETERRENT_LIGHT_LEVEL
    {
        return None;
    }
    let tool = ready_worksite_tool(registries, state, colony, next_tick)?;
    let injury_ppm = match tool.kind() {
        KoboldPryHeadKind::StoneWedge => return None,
        KoboldPryHeadKind::CopperFulcrum => 8_000,
        KoboldPryHeadKind::IronScrapTooth => 10_000,
        KoboldPryHeadKind::IronShoe => 12_000,
    };
    if state.survival().player()?.vitality() == Vitality::ZERO
        || state.survival().player()?.vitality().parts_per_million() <= 1
        || !state.survival().can_advance_revision_by(1)
    {
        return None;
    }
    if !abrade_scavenged_tool_head(
        registries,
        state,
        tool.head(),
        resident,
        next_tick,
        tool.kind().abrasion_per_split(),
        tool.kind().abrasion_form(),
    ) {
        return None;
    }
    let suffered = apply_kobold_worksite_contact_injury(state, injury_ppm)
        .expect("prechecked living player and survival revision accept finite contact");
    Some((tool.head(), suffered))
}

#[cfg(test)]
#[path = "defense_tests.rs"]
mod tests;
