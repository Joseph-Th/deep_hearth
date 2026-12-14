//! Finite carrier conversion at material-built stationary shaft machines.
//!
//! This is a lossy one-way conversion between colocated stores, not a new energy
//! source. Pre-tick availability and post-tick revalidation prohibit borrowing
//! work from completing jobs or using a port twice in passive transport.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::content::{EQUIPMENT_SHAFT_DYNAMO, EQUIPMENT_SHAFT_MOTOR};
use crate::core::arithmetic::{checked_mul_div_ceil, scale_u128_fraction_floor};
use crate::core::quantity::{Energy, Power};
use crate::core::time::TickSpan;
use crate::equipment::{EquipmentDefinitionId, EquipmentId, equipment_occupancy};
use crate::maintenance::Condition;
use crate::spatial::VoxelCoord;
use crate::{AppState, Registries};

use super::passive_dissipation::PassiveEnergyDissipationPlan;
use super::{
    EnergyCarrier, EnergyStoreId, LineTransmissionReceipt, assess_energy_supply_access,
    integrate_power_or_saturate, validate_energy_sink_access,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConversionKind {
    Dynamo,
    Motor,
}

impl ConversionKind {
    fn from_definition(definition: EquipmentDefinitionId) -> Option<Self> {
        match definition {
            EQUIPMENT_SHAFT_DYNAMO => Some(Self::Dynamo),
            EQUIPMENT_SHAFT_MOTOR => Some(Self::Motor),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dynamo => "Dynamo",
            Self::Motor => "Motor",
        }
    }

    const fn source(self) -> EnergyCarrier {
        match self {
            Self::Dynamo => EnergyCarrier::Mechanical,
            Self::Motor => EnergyCarrier::Electrical,
        }
    }

    const fn destination(self) -> EnergyCarrier {
        match self {
            Self::Dynamo => EnergyCarrier::Electrical,
            Self::Motor => EnergyCarrier::Mechanical,
        }
    }

    const fn efficiency_ppm(self) -> u32 {
        match self {
            Self::Dynamo => 750_000,
            Self::Motor => 800_000,
        }
    }

    const fn input_power(self) -> Power {
        match self {
            Self::Dynamo => Power::from_microwatts(150_000_000),
            Self::Motor => Power::from_microwatts(200_000_000),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversionFlow {
    pub machine: EquipmentId,
    pub kind: ConversionKind,
    pub source: EnergyStoreId,
    pub destination: EnergyStoreId,
    pub drawn: Energy,
    pub delivered: Energy,
}

impl ConversionFlow {
    #[must_use]
    pub fn lost(self) -> Energy {
        self.drawn
            .checked_sub(self.delivered)
            .expect("lossy conversion")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConversionStatus {
    pub machine: EquipmentId,
    pub kind: ConversionKind,
    pub flow: Option<ConversionFlow>,
    pub readiness: &'static str,
}

pub(crate) struct ConversionPorts {
    kind: ConversionKind,
    sources: Vec<EnergyStoreId>,
    destinations: Vec<EnergyStoreId>,
}

fn position(registries: &Registries, state: &AppState, machine: EquipmentId) -> Option<VoxelCoord> {
    let record = state.equipment().get_equipment(machine)?;
    let position = state.logistics().stationary_equipment_position(machine)?;
    (ConversionKind::from_definition(record.definition()).is_some()
        && !record.clutch_disengaged()
        && record.supported_by().is_none()
        && record.condition() != Condition::FAILED
        && equipment_occupancy(state, machine).is_none()
        && state
            .world()
            .full_cell_collision_at(registries.world(), position)
            == Some(false)
        && !state.structures().has_materialized_member_at(position)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, position))
    .then_some(position)
}

/// An opposed stationary converter at the same site is an ambiguous hookup.
/// Refuse both engaged directions, including failed machines, so wear cannot
/// silently reverse the site's role. A deliberate clutch disconnect permits
/// the other direction without relocating either machine.
fn direction_conflict(state: &AppState, position: VoxelCoord, kind: ConversionKind) -> bool {
    state.logistics().equipment_at(position).any(|id| {
        state.logistics().stationary_equipment_position(id) == Some(position)
            && state
                .equipment()
                .get_equipment(id)
                .filter(|record| !record.clutch_disengaged())
                .and_then(|record| ConversionKind::from_definition(record.definition()))
                .is_some_and(|other| other != kind)
    })
}

fn ports(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
    kind: ConversionKind,
) -> ConversionPorts {
    let mut ports = ConversionPorts {
        kind,
        sources: Vec::new(),
        destinations: Vec::new(),
    };
    for id in state.logistics().energy_stores_at(position) {
        if assess_energy_supply_access(registries, state, id)
            .is_ok_and(|access| access.carrier() == kind.source())
        {
            ports.sources.push(id);
        }
        if validate_energy_sink_access(registries, state, id)
            .is_ok_and(|access| access.carrier() == kind.destination())
        {
            ports.destinations.push(id);
        }
    }
    ports
}

pub(crate) fn idle_conversion_ports(
    registries: &Registries,
    state: &AppState,
) -> BTreeMap<EquipmentId, ConversionPorts> {
    state
        .equipment()
        .equipment()
        .filter_map(|record| {
            let kind = ConversionKind::from_definition(record.definition())?;
            let position = position(registries, state, record.id())?;
            if direction_conflict(state, position, kind) {
                return None;
            }
            Some((record.id(), ports(registries, state, position, kind)))
        })
        .collect()
}

fn bounded_conversion(
    kind: ConversionKind,
    maximum_draw: u128,
    headroom: u128,
) -> Option<(u128, u128)> {
    let delivered =
        scale_u128_fraction_floor(maximum_draw, kind.efficiency_ppm(), 1_000_000).min(headroom);
    if delivered == 0 {
        return None;
    }
    let drawn = checked_mul_div_ceil(delivered, 1_000_000, u128::from(kind.efficiency_ppm()))?;
    Some((drawn, delivered))
}

fn plan_pair(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    kind: ConversionKind,
    source: EnergyStoreId,
    destination: EnergyStoreId,
    passive: Option<&PassiveEnergyDissipationPlan>,
) -> Option<ConversionFlow> {
    let supply = assess_energy_supply_access(registries, state, source).ok()?;
    let sink = validate_energy_sink_access(registries, state, destination).ok()?;
    if supply.carrier() != kind.source() || sink.carrier() != kind.destination() {
        return None;
    }
    let duration = registries.core().physical_tick_duration();
    let draw_limit = integrate_power_or_saturate(
        kind.input_power().min(supply.max_output_power()),
        TickSpan::new(1),
        duration,
    )
    .min(
        supply
            .available()
            .checked_sub(passive.map_or(Energy::ZERO, |p| p.dissipated_for_store(source)))?,
    );
    let receive_limit =
        integrate_power_or_saturate(sink.max_input_power(), TickSpan::new(1), duration);
    let headroom = sink
        .capacity()
        .checked_sub(
            state
                .energy()
                .get_store(destination)?
                .stored()
                .checked_sub(
                    passive.map_or(Energy::ZERO, |p| p.dissipated_for_store(destination)),
                )?,
        )?
        .min(receive_limit);
    let (drawn, delivered) =
        bounded_conversion(kind, draw_limit.nanojoules(), headroom.nanojoules())?;
    Some(ConversionFlow {
        machine,
        kind,
        source,
        destination,
        drawn: Energy::from_nanojoules(drawn),
        delivered: Energy::from_nanojoules(delivered),
    })
}

fn plan(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    ports: &ConversionPorts,
    used: &BTreeSet<EnergyStoreId>,
    passive: Option<&PassiveEnergyDissipationPlan>,
) -> Option<ConversionFlow> {
    let position = position(registries, state, machine)?;
    if direction_conflict(state, position, ports.kind) {
        return None;
    }
    let free_here = |id: &EnergyStoreId| {
        !used.contains(id) && state.logistics().energy_store_position(*id) == Some(position)
    };
    // A full small flywheel can regain a little headroom from passive loss
    // every tick. First-fit routing would refill that loss forever and starve
    // a larger empty bank. Prefer the greatest feasible whole-energy delivery.
    let mut best: Option<ConversionFlow> = None;
    let rank = |flow: ConversionFlow| {
        (
            flow.delivered,
            Reverse(flow.source),
            Reverse(flow.destination),
        )
    };
    for &source in ports.sources.iter().filter(|id| free_here(id)) {
        for &destination in ports.destinations.iter().filter(|id| free_here(id)) {
            if let Some(flow) = plan_pair(
                registries,
                state,
                machine,
                ports.kind,
                source,
                destination,
                passive,
            ) && best.is_none_or(|current| rank(flow) > rank(current))
            {
                best = Some(flow);
            }
        }
    }
    best
}

fn status(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    kind: ConversionKind,
) -> ConversionStatus {
    let mut result = ConversionStatus {
        machine,
        kind,
        flow: None,
        readiness: "place sound machine on clear fixed ground",
    };
    if state
        .equipment()
        .get_equipment(machine)
        .is_some_and(|record| record.clutch_disengaged())
    {
        result.readiness = "clutch disengaged";
        return result;
    }
    let Some(position) = position(registries, state, machine) else {
        return result;
    };
    if direction_conflict(state, position, kind) {
        result.readiness = "opposed motor and dynamo at this site; disengage one clutch";
        return result;
    }
    let ports = ports(registries, state, position, kind);
    result.readiness = "requires idle colocated mechanical and electrical buffers";
    if ports.sources.is_empty() || ports.destinations.is_empty() {
        return result;
    }
    result.flow = plan(registries, state, machine, &ports, &BTreeSet::new(), None);
    result.readiness = if result.flow.is_some() {
        "possible next tick"
    } else {
        "empty source or full receiver"
    };
    result
}

/// Exact-local non-reserving projection; competing consumers may defer conversion.
pub fn player_conversion_status(
    registries: &Registries,
    state: &AppState,
) -> Vec<ConversionStatus> {
    if crate::player::validate_player_action(state).is_err() {
        return Vec::new();
    }
    let Some(position) = state.player_observation_position() else {
        return Vec::new();
    };
    state
        .logistics()
        .equipment_at(position)
        .filter_map(|id| {
            let kind =
                ConversionKind::from_definition(state.equipment().get_equipment(id)?.definition())?;
            Some(status(registries, state, id, kind))
        })
        .collect()
}

fn settle(state: &mut AppState, flow: ConversionFlow) -> Option<ConversionFlow> {
    if !state.can_spend_energy_revisions(1) || !state.can_spend_equipment_revisions(1) {
        return None;
    }
    let energy_revision = state.energy().revision().checked_add(1)?;
    let equipment_revision = state.equipment().revision().checked_add(1)?;
    let condition = state.equipment().get_equipment(flow.machine)?.condition();
    let after = Condition::new(condition.parts_per_million().checked_sub(1)?).ok()?;
    let energy = state.energy_state_mut();
    energy.transfer_line_energy(flow.source, flow.destination, flow.drawn, flow.delivered);
    energy.apply_revision(energy_revision);
    state.equipment_state_mut().apply_condition_change(
        flow.machine,
        condition,
        after,
        equipment_revision,
    );
    Some(flow)
}

/// Conditional local preview after line arbitration and passive losses.
/// Water lifts and changes in occupancy can still preempt these ports.
pub(super) fn project_local_conversions(
    registries: &Registries,
    state: &AppState,
    used: &mut BTreeSet<EnergyStoreId>,
    passive: &PassiveEnergyDissipationPlan,
) -> Vec<ConversionFlow> {
    let Some(local) = state.player_observation_position() else {
        return Vec::new();
    };
    let mut machines: Vec<_> = state.logistics().equipment_at(local).collect();
    machines.sort_unstable();
    let mut flows = Vec::new();
    for machine in machines {
        let Some(kind) = state
            .equipment()
            .get_equipment(machine)
            .and_then(|r| ConversionKind::from_definition(r.definition()))
        else {
            continue;
        };
        let Some(flow) = plan(
            registries,
            state,
            machine,
            &ports(registries, state, local, kind),
            used,
            Some(passive),
        ) else {
            continue;
        };
        used.extend([flow.source, flow.destination]);
        flows.push(flow);
    }
    flows
}

/// Installed wind-backed paths are watchable even during a calm interval.
/// This is physical connectivity, not a forecast of future ingress.
pub(super) fn has_wind_backed_destination(
    registries: &Registries,
    state: &AppState,
    destination: EnergyStoreId,
) -> bool {
    let Some(local) = state.player_observation_position() else {
        return false;
    };
    if direction_conflict(state, local, ConversionKind::Dynamo) {
        return false;
    }
    state.logistics().equipment_at(local).any(|machine| {
        if position(registries, state, machine) != Some(local)
            || state
                .equipment()
                .get_equipment(machine)
                .is_none_or(|r| r.definition() != EQUIPMENT_SHAFT_DYNAMO)
        {
            return false;
        }
        let ports = ports(registries, state, local, ConversionKind::Dynamo);
        ports.destinations.contains(&destination)
            && ports
                .sources
                .iter()
                .any(|&source| super::wind::has_local_wind_port(registries, state, source))
    })
}

/// Optional passive phase after transmission and water lifting. Stable IDs
/// arbitrate competition; disjoint unused ports are the only candidates.
pub(crate) fn apply_carrier_conversion(
    registries: &Registries,
    state: &mut AppState,
    ports: BTreeMap<EquipmentId, ConversionPorts>,
    mechanical: &[LineTransmissionReceipt],
    electrical: &[LineTransmissionReceipt],
    pumps: &[crate::fluid::WaterLiftFlow],
) -> Vec<ConversionFlow> {
    let mut used: BTreeSet<_> = mechanical
        .iter()
        .chain(electrical)
        .flat_map(|flow| [flow.source(), flow.destination()])
        .chain(pumps.iter().map(|flow| flow.drive))
        .collect();
    let mut receipts = Vec::new();
    for (machine, ports) in ports {
        if let Some(flow) = plan(registries, state, machine, &ports, &used, None)
            && let Some(flow) = settle(state, flow)
        {
            used.extend([flow.source, flow.destination]);
            receipts.push(flow);
        }
    }
    receipts
}

#[cfg(test)]
#[path = "dynamo_tests.rs"]
mod tests;
