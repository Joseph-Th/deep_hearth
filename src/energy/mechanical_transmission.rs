//! Material-built transmission routes between finite energy accumulators.
//!
//! Timber rollers form straight shafts, geared junctions allow turns, and copper
//! cells join on horizontal faces. Each route loses energy at every cell.
//! No free global bus or invisible persistent network exists.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::content::BasicStructuralMember;
use crate::core::quantity::{Energy, Power};
use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::{
    StructuralElementId, StructuralElementRecord, StructuralLifecycle, StructureState,
};

use super::passive_dissipation::PassiveEnergyDissipationPlan;
use super::{EnergyCarrier, EnergyStoreId};

/// Visible transfer and loss through one line on one physical tick.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineTransmissionReceipt {
    carrier: EnergyCarrier,
    coupling: StructuralElementId,
    segments: u32,
    source: EnergyStoreId,
    destination: EnergyStoreId,
    drawn: Energy,
    delivered: Energy,
}

impl LineTransmissionReceipt {
    #[must_use]
    pub const fn carrier(self) -> EnergyCarrier {
        self.carrier
    }
    #[must_use]
    pub const fn coupling(self) -> StructuralElementId {
        self.coupling
    }
    /// Number of material-built segments that transmitted this energy.
    #[must_use]
    pub const fn segments(self) -> u32 {
        self.segments
    }
    #[must_use]
    pub const fn source(self) -> EnergyStoreId {
        self.source
    }
    #[must_use]
    pub const fn destination(self) -> EnergyStoreId {
        self.destination
    }
    #[must_use]
    pub const fn drawn(self) -> Energy {
        self.drawn
    }
    #[must_use]
    pub const fn delivered(self) -> Energy {
        self.delivered
    }
    #[must_use]
    pub fn lost(self) -> Energy {
        self.drawn
            .checked_sub(self.delivered)
            .expect("line delivery cannot exceed intake")
    }
}

#[derive(Default)]
pub(crate) struct LineTransmissionPlan {
    transfers: Vec<LineTransmissionReceipt>,
}

impl LineTransmissionPlan {
    pub(crate) fn energy_revision_steps(&self) -> u64 {
        u64::from(!self.transfers.is_empty())
    }
}

mod physics;
#[cfg(test)]
use physics::compare_charge;

/// Each medium shares the exact finite transfer algorithm; its physical stock,
/// carrier, bounded power and per-cell efficiency remain distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineMedium {
    Timber,
    Copper,
}

impl LineMedium {
    const ALL: [Self; 2] = [Self::Timber, Self::Copper];

    const fn member(self) -> BasicStructuralMember {
        match self {
            Self::Timber => BasicStructuralMember::Roller,
            Self::Copper => BasicStructuralMember::Conductor,
        }
    }

    const fn carrier(self) -> EnergyCarrier {
        match self {
            Self::Timber => EnergyCarrier::Mechanical,
            Self::Copper => EnergyCarrier::Electrical,
        }
    }

    const fn efficiency_ppm(self) -> u32 {
        match self {
            Self::Timber => 800_000,
            Self::Copper => 950_000,
        }
    }

    const fn power(self) -> Power {
        match self {
            Self::Timber => Power::from_microwatts(50_000_000),
            Self::Copper => Power::from_microwatts(600_000_000),
        }
    }
}

#[derive(Clone, Copy)]
struct LineSpan {
    first: StructuralElementId,
    segments: u32,
}

/// The segments must remain complete, grounded, material-backed and sound.
fn is_usable_segment(
    member: &StructuralElementRecord,
    authored: BasicStructuralMember,
    dismantled_this_tick: Option<StructuralElementId>,
) -> bool {
    let (length, area) = authored.dimensions();
    member.profile() == authored.profile()
        && dismantled_this_tick != Some(member.id())
        && member.material() == authored.commodity().material()
        && member.is_grounded()
        && member.length() == length
        && member.cross_section() == area
        && member.bounds().voxel_count() == Some(1)
        && member.lifecycle() == StructuralLifecycle::Active
        && !member.is_cracked()
        && !member.conductor_switch_open()
        && !member.shaft_coupling_disengaged()
        && !member.embodied_material().is_empty()
        && (authored == BasicStructuralMember::Roller
            || member
                .embodied_material()
                .iter()
                .all(|trace| trace.profile().commodity() == authored.commodity()))
}

/// Narrow embodied structural members may legitimately overlap in one voxel.
/// Without an authored shaft axis or separate bearing positions, two rollers
/// in the same cell cannot establish one unambiguous continuous drive. Do not
/// silently select whichever ID happened to be inserted last.
fn unique_roller_cells(
    rollers: impl IntoIterator<Item = (VoxelCoord, StructuralElementId)>,
) -> BTreeMap<VoxelCoord, StructuralElementId> {
    let mut unique = BTreeMap::new();
    let mut disputed = BTreeSet::new();
    for (position, id) in rollers {
        if disputed.contains(&position) {
            continue;
        }
        match unique.entry(position) {
            Entry::Vacant(slot) => {
                slot.insert(id);
            }
            Entry::Occupied(slot) => {
                slot.remove();
                disputed.insert(position);
            }
        }
    }
    unique
}

/// Checked horizontal step for a straight shaft or copper face contact.
fn shaft_neighbor(position: VoxelCoord, dx: i64, dz: i64, forward: bool) -> Option<VoxelCoord> {
    let (x, z) = if forward {
        (position.x().checked_add(dx)?, position.z().checked_add(dz)?)
    } else {
        (position.x().checked_sub(dx)?, position.z().checked_sub(dz)?)
    };
    Some(VoxelCoord::new(x, position.y(), z))
}

/// Returns exactly one maximal straight roller run and the external endpoint
/// voxels. Interior starts are excluded, so each segment is scanned at most
/// twice across horizontal axes and topology cost scales with built matter.
fn discover_shaft_run(
    rollers: &BTreeMap<VoxelCoord, StructuralElementId>,
    first: VoxelCoord,
    dx: i64,
    dz: i64,
) -> Option<(Vec<StructuralElementId>, VoxelCoord, VoxelCoord)> {
    let low = shaft_neighbor(first, dx, dz, false)?;
    if rollers.contains_key(&low) {
        return None;
    }
    let mut path = vec![*rollers.get(&first)?];
    let mut current = first;
    loop {
        let next = shaft_neighbor(current, dx, dz, true)?;
        match rollers.get(&next) {
            Some(id) => {
                path.push(*id);
                current = next;
            }
            None => return Some((path, low, next)),
        }
    }
}

mod planner;
pub(crate) use planner::decide_line_transmission;

/// Current local receiver charge and conditional net gain from passive routes.
/// Manual generation and production are not passive ingress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassiveChargeStatus {
    pub stored: Energy,
    pub capacity: Energy,
    pub net_gain: Energy,
    /// An installed exposed wind route can charge intermittently, including
    /// through a colocated shaft dynamo. This does not predict future wind.
    pub wind_backed: bool,
}

impl PassiveChargeStatus {
    pub fn can_watch(self) -> bool {
        self.stored < self.capacity && (!self.net_gain.is_zero() || self.wind_backed)
    }
}

/// Reuse the real pre-tick loss and line arbitration planner. Unknown,
/// remote and thermal stores are not observable through this watch.
pub fn player_passive_charge_status(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
) -> Option<PassiveChargeStatus> {
    let record = state
        .available_local_energy_stores()
        .find(|r| r.id() == store)?;
    let definition = registries.energy().get_store(record.definition())?;
    if definition.carrier() == EnergyCarrier::Thermal {
        return None;
    }
    let passive = super::decide_passive_energy_dissipation(registries, state);
    let plan = decide_line_transmission(registries, state, state.structures(), &passive, None);
    let mut used: BTreeSet<_> = plan
        .transfers
        .iter()
        .flat_map(|flow| [flow.source(), flow.destination()])
        .collect();
    let conversions =
        super::dynamo::project_local_conversions(registries, state, &mut used, &passive);
    let delivered = plan
        .transfers
        .iter()
        .find(|flow| flow.destination() == store)
        .map(|flow| flow.delivered())
        .or_else(|| {
            conversions
                .iter()
                .find(|flow| flow.destination == store)
                .map(|flow| flow.delivered)
        })
        .or_else(|| {
            super::wind::project_local_wind_capture(registries, state, &used, &passive)
                .filter(|flow| flow.destination == store)
                .map(|flow| flow.energy)
        })
        .unwrap_or(Energy::ZERO);
    // Arbitration allows at most one transfer involving this endpoint.
    let net_gain = delivered
        .checked_sub(passive.dissipated_for_store(store))
        .unwrap_or(Energy::ZERO);
    Some(PassiveChargeStatus {
        stored: record.stored(),
        capacity: definition.capacity(),
        net_gain,
        wind_backed: super::wind::has_local_wind_port(registries, state, store)
            || super::dynamo::has_wind_backed_destination(registries, state, store),
    })
}

/// Conditional one-tick transfers touching an accessible local energy store.
/// Uses the same passive loss and conflict arbitration as execution; assumes
/// no intervening work completion, structural change or occupancy change.
/// This is an observation, not a reservation or guarantee of future flow.
#[must_use]
pub fn player_local_line_transmissions(
    registries: &Registries,
    state: &AppState,
) -> Vec<LineTransmissionReceipt> {
    let local: BTreeSet<_> = state
        .available_local_energy_stores()
        .filter(|record| {
            registries
                .energy()
                .get_store(record.definition())
                .is_some_and(|definition| definition.carrier() != EnergyCarrier::Thermal)
        })
        .map(|record| record.id())
        .collect();
    if local.is_empty() {
        return Vec::new();
    }
    let passive = super::decide_passive_energy_dissipation(registries, state);
    decide_line_transmission(registries, state, state.structures(), &passive, None)
        .transfers
        .into_iter()
        .filter(|flow| local.contains(&flow.source()) || local.contains(&flow.destination()))
        .collect()
}

pub(crate) fn apply_line_transmission(
    state: &mut AppState,
    plan: LineTransmissionPlan,
) -> Vec<LineTransmissionReceipt> {
    if plan.transfers.is_empty() {
        return Vec::new();
    }
    let next_revision = state
        .energy()
        .revision()
        .checked_add(1)
        .expect("prevalidated transmission energy revision exhausted");
    let energy = state.energy_state_mut();
    for transfer in &plan.transfers {
        energy.transfer_line_energy(
            transfer.source,
            transfer.destination,
            transfer.drawn,
            transfer.delivered,
        );
    }
    energy.apply_revision(next_revision);
    plan.transfers
}

#[cfg(test)]
#[path = "mechanical_transmission_tests.rs"]
mod tests;
