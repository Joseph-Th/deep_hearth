//! Recoverable improvised lever staged at a scavenger's work junction.
//!
//! A wooden handle with a stone, copper, or iron head remains ordinary
//! recoverable surface parcels. Each substitute brings its own real wear cost.

use crate::content::{
    FORM_CHIP, FORM_HANDLE, FORM_INGOT, FORM_SCRAP, MATERIAL_COPPER, MATERIAL_IRON, MATERIAL_STONE,
    MATERIAL_WOOD,
};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::material::FormId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceLifecycle, SurfaceResourceRecord,
};

use super::{
    FIRST_SCOUT_TICK, KoboldColony, SCOUT_CARRY_LIMIT, SCOUT_SAFE_SCAVENGE_TEMPERATURE,
    SCOUT_STEP_TICKS,
};

const MINIMUM_PART_MASS: Mass = Mass::from_milligrams(20_000);
pub(super) const LEVER_SPLIT_BATCH: Mass = Mass::from_milligrams(500_000);
/// The stone wedge loses recoverable chips each time it helps divide a bulk pile.
pub(super) const WEDGE_ABRASION_PER_SPLIT: Mass = Mass::from_milligrams(10_000);
const COPPER_ABRASION_PER_SPLIT: Mass = Mass::from_milligrams(5_000);
const IRON_ABRASION_PER_SPLIT: Mass = Mass::from_milligrams(2_000);
/// A ragged tooth needs more material to clamp to the handle than a solid shoe.
const MINIMUM_IRON_SCRAP_TOOTH: Mass = Mass::from_milligrams(40_000);
const IRON_SCRAP_ABRASION_PER_SPLIT: Mass = Mass::from_milligrams(4_000);

/// Persisted proof of physical fitting work for a particular pair of parcels.
/// A replacement ingot or handle never inherits the predecessor's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KoboldPryFitting {
    handle: SurfaceResourceId,
    head: SurfaceResourceId,
    started_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    completed_at: Option<SimulationTick>,
}

impl KoboldPryFitting {
    fn matches(self, handle: SurfaceResourceId, head: SurfaceResourceId) -> bool {
        self.handle == handle && self.head == head
    }
    pub(super) fn completed_for(self, tool: KoboldScrapLever) -> bool {
        self.completed_at.is_some() && self.matches(tool.handle(), tool.head())
    }
}

/// Alternative physical pry heads with distinct material loss per successful operation.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KoboldPryHeadKind {
    StoneWedge,
    CopperFulcrum,
    IronShoe,
    IronScrapTooth,
}

impl KoboldPryHeadKind {
    /// Higher ranks are strictly preferable for the same fitted lever.
    /// Scouting and local selection share this order instead of independently
    /// encoding potentially contradictory upgrade gates.
    const fn upgrade_rank(self) -> u8 {
        match self {
            Self::StoneWedge => 1,
            Self::CopperFulcrum => 2,
            Self::IronScrapTooth => 3,
            Self::IronShoe => 4,
        }
    }

    #[must_use]
    pub const fn abrasion_per_split(self) -> Mass {
        match self {
            Self::StoneWedge => WEDGE_ABRASION_PER_SPLIT,
            Self::CopperFulcrum => COPPER_ABRASION_PER_SPLIT,
            Self::IronShoe => IRON_ABRASION_PER_SPLIT,
            Self::IronScrapTooth => IRON_SCRAP_ABRASION_PER_SPLIT,
        }
    }

    #[must_use]
    pub const fn abrasion_form(self) -> FormId {
        match self {
            Self::StoneWedge => FORM_CHIP,
            Self::CopperFulcrum | Self::IronShoe | Self::IronScrapTooth => FORM_SCRAP,
        }
    }
}

/// A physical worksite arrangement rather than a virtual inventory item.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KoboldScrapLever {
    position: VoxelCoord,
    handle: SurfaceResourceId,
    head: SurfaceResourceId,
    kind: KoboldPryHeadKind,
}

impl KoboldScrapLever {
    #[must_use]
    pub const fn position(self) -> VoxelCoord {
        self.position
    }
    #[must_use]
    pub const fn handle(self) -> SurfaceResourceId {
        self.handle
    }
    #[must_use]
    pub const fn head(self) -> SurfaceResourceId {
        self.head
    }
    pub const fn kind(self) -> KoboldPryHeadKind {
        self.kind
    }
}

fn hand_safe_portable_part(resource: &SurfaceResourceRecord) -> bool {
    resource.kind() == SurfaceResourceKind::Drop
        && resource.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
        && resource.remaining_mass() <= SCOUT_CARRY_LIMIT
}

fn is_handle(resource: &SurfaceResourceRecord) -> bool {
    hand_safe_portable_part(resource)
        && resource.commodity().material() == MATERIAL_WOOD
        && resource.commodity().form() == FORM_HANDLE
        && resource.remaining_mass() >= MINIMUM_PART_MASS
}

fn is_wedge(resource: &SurfaceResourceRecord) -> bool {
    hand_safe_portable_part(resource)
        && resource.commodity().material() == MATERIAL_STONE
        && resource.commodity().form() == FORM_CHIP
        && resource.remaining_mass() >= MINIMUM_PART_MASS
}

fn is_copper_fulcrum(resource: &SurfaceResourceRecord) -> bool {
    hand_safe_portable_part(resource)
        && resource.commodity().material() == MATERIAL_COPPER
        && resource.commodity().form() == FORM_INGOT
        && resource.remaining_mass() >= MINIMUM_PART_MASS
}

fn is_iron_shoe(resource: &SurfaceResourceRecord) -> bool {
    hand_safe_portable_part(resource)
        && resource.commodity().material() == MATERIAL_IRON
        && resource.commodity().form() == FORM_INGOT
        && resource.remaining_mass() >= MINIMUM_PART_MASS
}

/// This is a *head-sized* irregular fragment, not every tiny loose clapper.
/// It remains exposed, finite iron scrap even after an actual fitting.
fn is_iron_scrap_tooth(resource: &SurfaceResourceRecord) -> bool {
    hand_safe_portable_part(resource)
        && resource.commodity().material() == MATERIAL_IRON
        && resource.commodity().form() == FORM_SCRAP
        && resource.remaining_mass() >= MINIMUM_IRON_SCRAP_TOOTH
}

/// The relay's clapper has priority over any improvised pry handle.
fn pry_handle_is_free(state: &AppState, colony: &KoboldColony) -> bool {
    !super::junkworks::junction_has_relay_core(state, colony)
        && !super::junkworks::den_or_relay_needs_striker(state, colony.route[0])
}

fn selected_handle(state: &AppState, colony: &KoboldColony) -> Option<SurfaceResourceId> {
    if !pry_handle_is_free(state, colony) {
        return None;
    }
    state
        .surface()
        .available_resources_at(Some(colony.route[1]))
        .find(|resource| is_handle(resource))
        .map(|resource| resource.id())
}

fn selected_stone_fallback(state: &AppState, colony: &KoboldColony) -> Option<SurfaceResourceId> {
    state
        .surface()
        .available_resources_at(Some(colony.route[1]))
        .find(|resource| is_wedge(resource))
        .map(|resource| resource.id())
}

fn head_kind(resource: &SurfaceResourceRecord) -> Option<KoboldPryHeadKind> {
    if is_iron_shoe(resource) {
        Some(KoboldPryHeadKind::IronShoe)
    } else if is_iron_scrap_tooth(resource) {
        Some(KoboldPryHeadKind::IronScrapTooth)
    } else if is_copper_fulcrum(resource) {
        Some(KoboldPryHeadKind::CopperFulcrum)
    } else if is_wedge(resource) {
        Some(KoboldPryHeadKind::StoneWedge)
    } else {
        None
    }
}

fn selected_metal_head(
    state: &AppState,
    colony: &KoboldColony,
) -> Option<(SurfaceResourceId, KoboldPryHeadKind)> {
    // One indexed pass, with quality first and stable parcel identity as the
    // tie-breaker. The old chain searched the same worksite three times.
    state
        .surface()
        .available_resources_at(Some(colony.route[1]))
        .filter_map(|resource| {
            let kind = head_kind(resource)?;
            (kind != KoboldPryHeadKind::StoneWedge).then_some((resource.id(), kind))
        })
        .min_by_key(|(id, kind)| (std::cmp::Reverse(kind.upgrade_rank()), *id))
}

fn selected_head(
    state: &AppState,
    colony: &KoboldColony,
) -> Option<(SurfaceResourceId, KoboldPryHeadKind)> {
    selected_metal_head(state, colony).or_else(|| {
        selected_stone_fallback(state, colony).map(|id| (id, KoboldPryHeadKind::StoneWedge))
    })
}

/// A partial or weaker worksite can justify seeking a visible metal upgrade.
/// Without a staged handle, the scout never leaves ordinary nearby salvage
/// merely because a component for a hypothetical tool exists farther away.
pub(super) fn junction_awaits_better_head(state: &AppState, colony: &KoboldColony) -> bool {
    selected_handle(state, colony).is_some()
        && !matches!(
            selected_head(state, colony),
            Some((_, KoboldPryHeadKind::IronShoe))
        )
}

/// Resolve the exact recorded pair, whether fitting is active or complete.
/// A moved, depleted, hot or otherwise unusable part invalidates only its own
/// pair; no other parcel inherits that fitting work.
fn local_metal_fitting_pair(
    state: &AppState,
    colony: &KoboldColony,
    fitting: KoboldPryFitting,
) -> Option<KoboldScrapLever> {
    if !pry_handle_is_free(state, colony) {
        return None;
    }
    metal_fitting_pair_at(state, fitting, colony.route[1])
}

fn metal_fitting_pair_at(
    state: &AppState,
    fitting: KoboldPryFitting,
    position: VoxelCoord,
) -> Option<KoboldScrapLever> {
    let handle = state.surface().get(fitting.handle)?;
    let head = state.surface().get(fitting.head)?;
    if handle.position() != position
        || head.position() != position
        || handle.lifecycle() != SurfaceResourceLifecycle::Available
        || head.lifecycle() != SurfaceResourceLifecycle::Available
        || !is_handle(handle)
    {
        return None;
    }
    let kind = head_kind(head).filter(|kind| *kind != KoboldPryHeadKind::StoneWedge)?;
    Some(KoboldScrapLever {
        position,
        handle: fitting.handle,
        head: fitting.head,
        kind,
    })
}

/// A mobile kit occupies the main outer patrol cell with its scout. The exact
/// completed fitting and most recent outward hauling step distinguish carriage
/// from ordinary loose scrap. No parallel equipment or save ledger is needed.
pub(super) fn carried_pry_tool(
    state: &AppState,
    colony: &KoboldColony,
) -> Option<KoboldScrapLever> {
    if colony.scout_step != 2
        || colony.returning
        || colony.detour.is_some()
        || colony.mobilized_at.is_none()
        || colony.scout_shoved_at.is_none()
        || colony.scavenged_drop.is_some()
    {
        return None;
    }
    let fitting = colony.pry_fitting?;
    let completed = fitting.completed_at?;
    let last = colony.tracks.last()?;
    if last.position() != colony.route[1]
        || last.toward() != colony.route[2]
        || last.observed_activity() != super::KoboldTrailKind::Hauling
        || last.left_at() <= completed
    {
        return None;
    }
    let tool = metal_fitting_pair_at(state, fitting, colony.route[2])?;
    portable_pry_mass(state, tool).then_some(tool)
}

pub(super) fn portable_pry_mass(state: &AppState, tool: KoboldScrapLever) -> bool {
    state
        .surface()
        .get(tool.handle())
        .and_then(|handle| {
            handle
                .remaining_mass()
                .checked_add(state.surface().get(tool.head())?.remaining_mass())
        })
        .is_some_and(|mass| mass <= SCOUT_CARRY_LIMIT)
}

pub(super) fn current_junction_scrap_lever(
    state: &AppState,
    colony: &KoboldColony,
) -> Option<KoboldScrapLever> {
    // A proposed upgrade remains unfitted until its scheduled work completes.
    if let Some(fitted) = colony
        .pry_fitting
        .filter(|work| work.completed_at.is_some())
        .and_then(|work| local_metal_fitting_pair(state, colony, work))
    {
        return Some(fitted);
    }
    let handle = selected_handle(state, colony)?;
    let head = selected_stone_fallback(state, colony)?;
    Some(KoboldScrapLever {
        position: colony.route[1],
        handle,
        head,
        kind: KoboldPryHeadKind::StoneWedge,
    })
}

/// Finish valid work on its original pair before selecting another one.
/// A completed kit is replaced only for a strictly better head.
fn plan_pry_fitting(
    state: &AppState,
    colony: &KoboldColony,
    at: SimulationTick,
    can_work: bool,
) -> Option<KoboldPryFitting> {
    let current = colony
        .pry_fitting
        .and_then(|work| local_metal_fitting_pair(state, colony, work).map(|tool| (work, tool)));
    if !can_work {
        return current
            .map(|(work, _)| work)
            .filter(|work| work.completed_at.is_some());
    }
    let (handle, head) = if let Some((work, tool)) = current {
        if work.completed_at.is_none() {
            return Some(KoboldPryFitting {
                completed_at: Some(at),
                ..work
            });
        }
        match selected_metal_head(state, colony) {
            Some((head, kind)) if kind.upgrade_rank() > tool.kind().upgrade_rank() => {
                (tool.handle(), head)
            }
            _ => return Some(work),
        }
    } else {
        (
            selected_handle(state, colony)?,
            selected_metal_head(state, colony)?.0,
        )
    };
    Some(KoboldPryFitting {
        handle,
        head,
        started_at: at,
        completed_at: None,
    })
}

/// Two consecutive slow-clock work slots must be spent at the actual junction
/// to fit a solid metal head. Any interruption before completion forfeits the work.
/// Finished work is only valid for the exact original handle and head identities.
pub(super) fn apply_pry_fitting_tick(
    state: &mut AppState,
    at: SimulationTick,
    blocked: bool,
) -> bool {
    let Some(colony) = state.kobold_state().colony.as_ref() else {
        return false;
    };
    // A complete kit on the scout's outer patrol is not unfinished work.
    // Movement resolves return or abandonment before another fitting can start.
    if carried_pry_tool(state, colony).is_some() {
        return false;
    }
    let can_work =
        colony.scout_step == 1 && colony.scavenged_drop.is_none() && !colony.hungry && !blocked;
    let previous = colony.pry_fitting;
    let next = plan_pry_fitting(state, colony, at, can_work);
    let occupied_work_slot = can_work && next.is_some() && next != previous;
    let colony = state
        .kobold_state_mut()
        .colony
        .as_mut()
        .expect("fitting retains its resident colony");
    colony.pry_fitting = next;
    if occupied_work_slot {
        colony.next_step_at = at
            .checked_add_span(TickSpan::new(SCOUT_STEP_TICKS))
            .expect("bounded pry fitting clock cannot overflow");
    }
    occupied_work_slot
}

pub(super) fn validate_pry_fitting(
    state: &AppState,
    colony: &KoboldColony,
    now: SimulationTick,
) -> Result<(), &'static str> {
    let Some(work) = colony.pry_fitting else {
        return Ok(());
    };
    let started = work.started_at.value();
    let handle = state.surface().get(work.handle);
    let head = state.surface().get(work.head);
    // Depleted or player-carried records can be legitimate historical proof.
    // Their original physical identity and creation chronology still matter.
    if !handle.is_some_and(|record| {
        record.commodity().material() == MATERIAL_WOOD
            && record.commodity().form() == FORM_HANDLE
            && record.initial_mass() >= MINIMUM_PART_MASS
            && record.created_at() <= work.started_at
    }) || !head.is_some_and(|record| {
        let commodity = record.commodity();
        let valid_metal = (commodity.material() == MATERIAL_COPPER
            || commodity.material() == MATERIAL_IRON)
            && commodity.form() == FORM_INGOT
            && record.initial_mass() >= MINIMUM_PART_MASS;
        let valid_fragment = commodity.material() == MATERIAL_IRON
            && commodity.form() == FORM_SCRAP
            && record.initial_mass() >= MINIMUM_IRON_SCRAP_TOOTH;
        (valid_metal || valid_fragment) && record.created_at() <= work.started_at
    }) {
        return Err("kobold pry fitting refers to nonexistent or impossible parts");
    }
    if work.handle == work.head
        || started < FIRST_SCOUT_TICK
        || !(started - FIRST_SCOUT_TICK).is_multiple_of(SCOUT_STEP_TICKS)
        || work.started_at > now
    {
        return Err("kobold pry fitting has an impossible work start");
    }
    if let Some(done) = work.completed_at {
        if done.value() != started.saturating_add(SCOUT_STEP_TICKS) || done > now {
            return Err("kobold pry fitting lacks consecutive completion work");
        }
    } else if colony.scout_step != 1 || now.value() >= started.saturating_add(SCOUT_STEP_TICKS) {
        return Err("unfinished kobold pry fitting is not at its scheduled worksite");
    }
    Ok(())
}

/// Only locally observable, unfinished work by an actual resident scout.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KoboldPryWorkSighting {
    position: VoxelCoord,
    handle: SurfaceResourceId,
    head: SurfaceResourceId,
    started_at: SimulationTick,
}

impl KoboldPryWorkSighting {
    #[must_use]
    pub const fn position(self) -> VoxelCoord {
        self.position
    }
    #[must_use]
    pub const fn handle(self) -> SurfaceResourceId {
        self.handle
    }
    #[must_use]
    pub const fn head(self) -> SurfaceResourceId {
        self.head
    }
    #[must_use]
    pub const fn started_at(self) -> SimulationTick {
        self.started_at
    }
}

/// Does not expose a remote work order, a concealed scout or stale abandoned work.
#[must_use]
pub fn available_nearby_kobold_pry_work(
    registries: &Registries,
    state: &AppState,
) -> Option<KoboldPryWorkSighting> {
    let colony = state.kobold_state().colony.as_ref()?;
    let work = colony
        .pry_fitting
        .filter(|work| work.completed_at.is_none())?;
    if colony.scout_position() != colony.route[1]
        || local_metal_fitting_pair(state, colony, work).is_none()
    {
        return None;
    }
    let player = super::living_player_observer(state)?;
    crate::world::player_can_see_from_eye(registries, state, player, colony.route[1]).then_some(
        KoboldPryWorkSighting {
            position: colony.route[1],
            handle: work.handle,
            head: work.head,
            started_at: work.started_at,
        },
    )
}

/// The scout leaves both pieces of its recorded active or completed pair,
/// its next selected upgrade, and one stone fallback at the actual worksite. Other
/// pieces remain ordinary salvage; staged parts can still be taken by the player.
pub(super) fn is_staged_scrap_tool_part(
    state: &AppState,
    resource: &SurfaceResourceRecord,
) -> bool {
    let Some(colony) = state.kobold_state().colony.as_ref() else {
        return false;
    };
    if resource.position() != colony.route[1] {
        return false;
    }
    let Some(handle) = selected_handle(state, colony) else {
        return false;
    };
    let selected = selected_head(state, colony);
    resource.id() == handle
        || selected.is_some_and(|(head, _)| head == resource.id())
        || colony
            .pry_fitting
            .and_then(|work| local_metal_fitting_pair(state, colony, work))
            .is_some_and(|tool| tool.handle() == resource.id() || tool.head() == resource.id())
        || (selected.is_some_and(|(_, kind)| kind != KoboldPryHeadKind::StoneWedge)
            && selected_stone_fallback(state, colony) == Some(resource.id()))
}

/// A scout can favor missing tool parts only at its real outer patrol cell.
pub(super) fn is_needed_outer_tool_part(
    state: &AppState,
    position: VoxelCoord,
    resource: &SurfaceResourceRecord,
) -> bool {
    let Some(colony) = state.kobold_state().colony.as_ref() else {
        return false;
    };
    if position != colony.route[2]
        || super::junkworks::junction_has_relay_core(state, colony)
        || super::junkworks::den_or_relay_needs_striker(state, colony.route[0])
    {
        return false;
    }
    if selected_handle(state, colony).is_none() {
        return is_handle(resource);
    }
    let current_rank = selected_head(state, colony).map_or(0, |(_, kind)| kind.upgrade_rank());
    head_kind(resource).is_some_and(|kind| kind.upgrade_rank() > current_rank)
}

/// No remote disclosure: an observer must see the actual junction.
#[must_use]
pub fn available_nearby_kobold_scrap_lever(
    registries: &Registries,
    state: &AppState,
) -> Option<KoboldScrapLever> {
    let colony = state.kobold_state().colony.as_ref()?;
    let player = super::living_player_observer(state)?;
    crate::world::player_can_see_from_eye(registries, state, player, colony.route[1])
        .then(|| current_junction_scrap_lever(state, colony))
        .flatten()
}

#[cfg(test)]
#[path = "scrap_tools_tests.rs"]
mod tests;
