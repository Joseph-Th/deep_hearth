//! Finite mechanical-to-electrical conversion at a material-built stationary dynamo.
//!
//! This is a lossy one-way conversion between colocated stores, not a new energy
//! source. Pre-tick availability and post-tick revalidation prohibit borrowing
//! work from completing jobs or using a port twice in passive transport.

use std::collections::{BTreeMap, BTreeSet};

use crate::content::EQUIPMENT_SHAFT_DYNAMO;
use crate::core::arithmetic::{checked_mul_div_ceil, scale_u128_fraction_floor};
use crate::core::quantity::{Energy, Power};
use crate::core::time::TickSpan;
use crate::equipment::{EquipmentId, equipment_occupancy};
use crate::maintenance::Condition;
use crate::spatial::VoxelCoord;
use crate::{AppState, Registries};

use super::{
    EnergyCarrier, EnergyStoreId, LineTransmissionReceipt, assess_energy_supply_access,
    integrate_power_or_saturate, validate_energy_sink_access,
};

const EFFICIENCY_PPM: u32 = 750_000;
const INPUT_POWER: Power = Power::from_microwatts(150_000_000);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamoFlow {
    pub dynamo: EquipmentId,
    pub source: EnergyStoreId,
    pub destination: EnergyStoreId,
    pub drawn: Energy,
    pub delivered: Energy,
}

impl DynamoFlow {
    #[must_use]
    pub fn lost(self) -> Energy {
        self.drawn
            .checked_sub(self.delivered)
            .expect("lossy conversion")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DynamoStatus {
    pub dynamo: EquipmentId,
    pub flow: Option<DynamoFlow>,
    pub readiness: &'static str,
}

#[derive(Default)]
pub(crate) struct DynamoPorts {
    sources: Vec<EnergyStoreId>,
    destinations: Vec<EnergyStoreId>,
}

fn position(registries: &Registries, state: &AppState, dynamo: EquipmentId) -> Option<VoxelCoord> {
    let record = state.equipment().get_equipment(dynamo)?;
    let position = state.logistics().stationary_equipment_position(dynamo)?;
    (record.definition() == EQUIPMENT_SHAFT_DYNAMO
        && record.supported_by().is_none()
        && record.condition() != Condition::FAILED
        && equipment_occupancy(state, dynamo).is_none()
        && state
            .world()
            .full_cell_collision_at(registries.world(), position)
            == Some(false)
        && !state.structures().has_materialized_member_at(position)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, position))
    .then_some(position)
}

fn ports(registries: &Registries, state: &AppState, position: VoxelCoord) -> DynamoPorts {
    let mut ports = DynamoPorts::default();
    for id in state.logistics().energy_stores_at(position) {
        if assess_energy_supply_access(registries, state, id)
            .is_ok_and(|access| access.carrier() == EnergyCarrier::Mechanical)
        {
            ports.sources.push(id);
        }
        if validate_energy_sink_access(registries, state, id)
            .is_ok_and(|access| access.carrier() == EnergyCarrier::Electrical)
        {
            ports.destinations.push(id);
        }
    }
    ports
}

pub(crate) fn idle_dynamo_ports(
    registries: &Registries,
    state: &AppState,
) -> BTreeMap<EquipmentId, DynamoPorts> {
    state
        .equipment()
        .equipment()
        .filter_map(|record| {
            if record.definition() != EQUIPMENT_SHAFT_DYNAMO {
                return None;
            }
            let position = position(registries, state, record.id())?;
            Some((record.id(), ports(registries, state, position)))
        })
        .collect()
}

fn bounded_conversion(maximum_draw: u128, headroom: u128) -> Option<(u128, u128)> {
    let delivered =
        scale_u128_fraction_floor(maximum_draw, EFFICIENCY_PPM, 1_000_000).min(headroom);
    if delivered == 0 {
        return None;
    }
    let drawn = checked_mul_div_ceil(delivered, 1_000_000, u128::from(EFFICIENCY_PPM))?;
    Some((drawn, delivered))
}

fn plan_pair(
    registries: &Registries,
    state: &AppState,
    dynamo: EquipmentId,
    source: EnergyStoreId,
    destination: EnergyStoreId,
) -> Option<DynamoFlow> {
    let supply = assess_energy_supply_access(registries, state, source).ok()?;
    let sink = validate_energy_sink_access(registries, state, destination).ok()?;
    if supply.carrier() != EnergyCarrier::Mechanical || sink.carrier() != EnergyCarrier::Electrical
    {
        return None;
    }
    let duration = registries.core().physical_tick_duration();
    let draw_limit = integrate_power_or_saturate(
        INPUT_POWER.min(supply.max_output_power()),
        TickSpan::new(1),
        duration,
    )
    .min(supply.available());
    let receive_limit =
        integrate_power_or_saturate(sink.max_input_power(), TickSpan::new(1), duration);
    let headroom = sink
        .capacity()
        .checked_sub(state.energy().get_store(destination)?.stored())?
        .min(receive_limit);
    let (drawn, delivered) = bounded_conversion(draw_limit.nanojoules(), headroom.nanojoules())?;
    Some(DynamoFlow {
        dynamo,
        source,
        destination,
        drawn: Energy::from_nanojoules(drawn),
        delivered: Energy::from_nanojoules(delivered),
    })
}

fn plan(
    registries: &Registries,
    state: &AppState,
    dynamo: EquipmentId,
    ports: &DynamoPorts,
    used: &BTreeSet<EnergyStoreId>,
) -> Option<DynamoFlow> {
    let position = position(registries, state, dynamo)?;
    let free_here = |id: &EnergyStoreId| {
        !used.contains(id) && state.logistics().energy_store_position(*id) == Some(position)
    };
    for &source in ports.sources.iter().filter(|id| free_here(id)) {
        for &destination in ports.destinations.iter().filter(|id| free_here(id)) {
            if let Some(flow) = plan_pair(registries, state, dynamo, source, destination) {
                return Some(flow);
            }
        }
    }
    None
}

fn status(registries: &Registries, state: &AppState, dynamo: EquipmentId) -> DynamoStatus {
    let mut result = DynamoStatus {
        dynamo,
        flow: None,
        readiness: "place sound dynamo on clear fixed ground",
    };
    let Some(position) = position(registries, state, dynamo) else {
        return result;
    };
    let ports = ports(registries, state, position);
    result.readiness = "requires idle colocated mechanical and electrical buffers";
    if ports.sources.is_empty() || ports.destinations.is_empty() {
        return result;
    }
    result.flow = plan(registries, state, dynamo, &ports, &BTreeSet::new());
    result.readiness = if result.flow.is_some() {
        "possible next tick"
    } else {
        "empty mechanical source or full electrical receiver"
    };
    result
}

/// Exact-local non-reserving projection; competing consumers may defer conversion.
pub fn player_dynamo_status(registries: &Registries, state: &AppState) -> Vec<DynamoStatus> {
    if crate::player::validate_player_action(state).is_err() {
        return Vec::new();
    }
    let Some(position) = state.player_observation_position() else {
        return Vec::new();
    };
    state
        .logistics()
        .equipment_at(position)
        .filter(|id| {
            state
                .equipment()
                .get_equipment(*id)
                .is_some_and(|record| record.definition() == EQUIPMENT_SHAFT_DYNAMO)
        })
        .map(|id| status(registries, state, id))
        .collect()
}

fn settle(state: &mut AppState, flow: DynamoFlow) -> Option<DynamoFlow> {
    if !state.can_spend_energy_revisions(1) || !state.can_spend_equipment_revisions(1) {
        return None;
    }
    let energy_revision = state.energy().revision().checked_add(1)?;
    let equipment_revision = state.equipment().revision().checked_add(1)?;
    let condition = state.equipment().get_equipment(flow.dynamo)?.condition();
    let after = Condition::new(condition.parts_per_million().checked_sub(1)?).ok()?;
    let energy = state.energy_state_mut();
    energy.transfer_line_energy(flow.source, flow.destination, flow.drawn, flow.delivered);
    energy.apply_revision(energy_revision);
    state.equipment_state_mut().apply_condition_change(
        flow.dynamo,
        condition,
        after,
        equipment_revision,
    );
    Some(flow)
}

/// Optional passive phase after transmission and water lifting. Stable IDs
/// arbitrate competition; disjoint unused ports are the only candidates.
pub(crate) fn apply_dynamo_conversion(
    registries: &Registries,
    state: &mut AppState,
    ports: BTreeMap<EquipmentId, DynamoPorts>,
    mechanical: &[LineTransmissionReceipt],
    electrical: &[LineTransmissionReceipt],
    pumps: &[crate::fluid::WaterLiftFlow],
) -> Vec<DynamoFlow> {
    let mut used: BTreeSet<_> = mechanical
        .iter()
        .chain(electrical)
        .flat_map(|flow| [flow.source(), flow.destination()])
        .chain(pumps.iter().map(|flow| flow.drive))
        .collect();
    let mut receipts = Vec::new();
    for (dynamo, ports) in ports {
        if let Some(flow) = plan(registries, state, dynamo, &ports, &used)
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
