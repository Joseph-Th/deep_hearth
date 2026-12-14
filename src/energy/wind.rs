//! Ambient wind capture by material-built vertical-axis timber drives.
//!
//! Regional wind is an external energy input, not player labor or a store
//! transfer. Only one drive per exposed cell may capture it per tick. Receipts
//! record exact net mechanical ingress; idle ports are selected before other
//! phases and revalidated after passive transport.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use crate::content::EQUIPMENT_TIMBER_WIND_DRIVE;
use crate::core::quantity::{Energy, Power};
use crate::core::time::{SimulationTick, TickSpan};
use crate::equipment::{EquipmentId, equipment_occupancy};
use crate::maintenance::Condition;
use crate::spatial::VoxelCoord;
use crate::world::{WindCondition, has_open_sky, local_airflow_at};
use crate::{AppState, Registries};

use super::{
    ConversionFlow, EnergyCarrier, EnergyStoreId, LineTransmissionReceipt,
    integrate_power_or_saturate, validate_energy_sink_access,
};

/// Exact ambient energy entering finite mechanical storage on one slow tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindCapture {
    pub machine: EquipmentId,
    pub destination: EnergyStoreId,
    pub energy: Energy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindDriveStatus {
    pub machine: EquipmentId,
    pub flow: Option<WindCapture>,
    pub readiness: &'static str,
}

pub(crate) struct WindPorts {
    position: VoxelCoord,
    budget: Energy,
    destinations: Vec<EnergyStoreId>,
}

/// A small self-starting vertical-axis rotor: modeled net shaft rating is
/// 8 W in a breeze or 24 W in gusts, scaled by actual equipment condition.
/// Calm fronts do not provide energy. This coarse weather model does not
/// infer a continuous wind speed or promise future output.
fn rated_power(wind: WindCondition, condition: Condition) -> Power {
    let watts = match wind {
        WindCondition::Calm => 0,
        WindCondition::Breeze => 8,
        WindCondition::Gusting => 24,
    };
    Power::from_microwatts(watts * u64::from(condition.parts_per_million()))
}

fn position(registries: &Registries, state: &AppState, machine: EquipmentId) -> Option<VoxelCoord> {
    let record = state.equipment().get_equipment(machine)?;
    let position = state.logistics().stationary_equipment_position(machine)?;
    (record.definition() == EQUIPMENT_TIMBER_WIND_DRIVE
        && !record.clutch_disengaged()
        && record.supported_by().is_none()
        && record.condition() != Condition::FAILED
        && equipment_occupancy(state, machine).is_none()
        && !state.structures().has_materialized_member_at(position)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, position))
    .then_some(position)
}

fn budget_at(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    position: VoxelCoord,
    at: SimulationTick,
) -> Option<Energy> {
    let weather = local_airflow_at(registries, state, position, at)?;
    let condition = state.equipment().get_equipment(machine)?.condition();
    let power = rated_power(weather.wind(), condition);
    if power.is_zero() || !has_open_sky(registries, state, position) {
        return None;
    }
    Some(integrate_power_or_saturate(
        power,
        TickSpan::new(1),
        registries.core().physical_tick_duration(),
    ))
}

fn ports(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    at: SimulationTick,
) -> Option<WindPorts> {
    let position = position(registries, state, machine)?;
    let budget = budget_at(registries, state, machine, position, at)?;
    let destinations = state
        .logistics()
        .energy_stores_at(position)
        .filter(|id| {
            validate_energy_sink_access(registries, state, *id)
                .is_ok_and(|access| access.carrier() == EnergyCarrier::Mechanical)
        })
        .collect();
    Some(WindPorts {
        position,
        budget,
        destinations,
    })
}

pub(crate) fn idle_wind_ports(
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
) -> BTreeMap<EquipmentId, WindPorts> {
    state
        .equipment()
        .equipment()
        .filter(|record| record.definition() == EQUIPMENT_TIMBER_WIND_DRIVE)
        .filter_map(|record| Some((record.id(), ports(registries, state, record.id(), at)?)))
        .collect()
}

fn plan(
    registries: &Registries,
    state: &AppState,
    machine: EquipmentId,
    ports: &WindPorts,
    at: SimulationTick,
    used: &BTreeSet<EnergyStoreId>,
    passive: Option<&super::passive_dissipation::PassiveEnergyDissipationPlan>,
) -> Option<WindCapture> {
    let position = position(registries, state, machine)?;
    if position != ports.position {
        return None;
    }
    let budget = ports
        .budget
        .min(budget_at(registries, state, machine, position, at)?);
    ports
        .destinations
        .iter()
        .filter_map(|&destination| {
            if used.contains(&destination)
                || state.logistics().energy_store_position(destination) != Some(position)
            {
                return None;
            }
            let sink = validate_energy_sink_access(registries, state, destination).ok()?;
            if sink.carrier() != EnergyCarrier::Mechanical {
                return None;
            }
            let stored = state.energy().get_store(destination)?.stored();
            let remaining = stored.checked_sub(
                passive.map_or(Energy::ZERO, |loss| loss.dissipated_for_store(destination)),
            )?;
            let headroom = sink.capacity().checked_sub(remaining)?;
            let ingress = integrate_power_or_saturate(
                sink.max_input_power(),
                TickSpan::new(1),
                registries.core().physical_tick_duration(),
            );
            let energy = budget.min(headroom).min(ingress);
            (!energy.is_zero()).then_some(WindCapture {
                machine,
                destination,
                energy,
            })
        })
        .max_by_key(|flow| (flow.energy, Reverse(flow.destination)))
}

fn settle(state: &mut AppState, flow: WindCapture) -> Option<WindCapture> {
    if !state.can_spend_energy_revisions(1) || !state.can_spend_equipment_revisions(1) {
        return None;
    }
    let energy_revision = state.energy().revision().checked_add(1)?;
    let equipment_revision = state.equipment().revision().checked_add(1)?;
    let condition = state.equipment().get_equipment(flow.machine)?.condition();
    let after = Condition::new(condition.parts_per_million().checked_sub(1)?).ok()?;
    let energy = state.energy_state_mut();
    energy.add_stored_energy(flow.destination, flow.energy);
    energy.apply_revision(energy_revision);
    state.equipment_state_mut().apply_condition_change(
        flow.machine,
        condition,
        after,
        equipment_revision,
    );
    Some(flow)
}

/// Resolve stable site/port competition after ordinary passive consumers.
/// Neither a completing job nor a same-tick transfer grants a new idle port.
pub(crate) fn apply_wind_capture(
    registries: &Registries,
    state: &mut AppState,
    ports: BTreeMap<EquipmentId, WindPorts>,
    at: SimulationTick,
    mechanical: &[LineTransmissionReceipt],
    pumps: &[crate::fluid::WaterLiftFlow],
    conversions: &[ConversionFlow],
) -> Vec<WindCapture> {
    let mut used: BTreeSet<_> = mechanical
        .iter()
        .flat_map(|flow| [flow.source(), flow.destination()])
        .chain(pumps.iter().map(|flow| flow.drive))
        .chain(
            conversions
                .iter()
                .flat_map(|flow| [flow.source, flow.destination]),
        )
        .collect();
    let mut sites = BTreeSet::new();
    let mut receipts = Vec::new();
    for (machine, ports) in ports {
        if !sites.contains(&ports.position)
            && let Some(flow) = plan(registries, state, machine, &ports, at, &used, None)
            && let Some(flow) = settle(state, flow)
        {
            sites.insert(ports.position);
            used.insert(flow.destination);
            receipts.push(flow);
        }
    }
    receipts
}

fn status(registries: &Registries, state: &AppState, machine: EquipmentId) -> WindDriveStatus {
    let mut result = WindDriveStatus {
        machine,
        flow: None,
        readiness: "place sound drive on clear fixed ground",
    };
    if state
        .equipment()
        .get_equipment(machine)
        .is_some_and(|record| record.clutch_disengaged())
    {
        result.readiness = "clutch disengaged";
        return result;
    }
    if position(registries, state, machine).is_none() {
        return result;
    }
    result.readiness = "calm or blocked wind; requires open sky and upwind inlet";
    let Some(ports) = ports(registries, state, machine, state.tick()) else {
        return result;
    };
    result.readiness = "requires an idle colocated mechanical buffer with headroom";
    let passive = super::decide_passive_energy_dissipation(registries, state);
    result.flow = plan(
        registries,
        state,
        machine,
        &ports,
        state.tick(),
        &BTreeSet::new(),
        Some(&passive),
    );
    if result.flow.is_some() {
        result.readiness = "possible at current wind";
    }
    result
}

/// Conditional wind ingress for a local watch after the known line arbitration.
/// Pumps and carrier converters can also claim ports during settlement.
pub(super) fn project_local_wind_capture(
    registries: &Registries,
    state: &AppState,
    used: &BTreeSet<EnergyStoreId>,
    passive: &super::passive_dissipation::PassiveEnergyDissipationPlan,
) -> Option<WindCapture> {
    let local = state.player_observation_position()?;
    let at = state.tick();
    state
        .logistics()
        .equipment_at(local)
        .filter_map(|machine| {
            let ports = ports(registries, state, machine, at)?;
            plan(registries, state, machine, &ports, at, used, Some(passive))
        })
        .min_by_key(|flow| flow.machine)
}

/// Check the installed local route without guessing the next wind direction.
/// A roof, disabled rotor, or unavailable mechanical port blocks the route.
pub(super) fn has_local_wind_port(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
) -> bool {
    let Some(local) = state.player_observation_position() else {
        return false;
    };
    state.logistics().energy_store_position(store) == Some(local)
        && validate_energy_sink_access(registries, state, store)
            .is_ok_and(|access| access.carrier() == EnergyCarrier::Mechanical)
        && has_open_sky(registries, state, local)
        && state
            .logistics()
            .equipment_at(local)
            .any(|machine| position(registries, state, machine) == Some(local))
}

/// Local, read-only preview of current wind, not a future weather forecast.
pub fn player_wind_drive_status(registries: &Registries, state: &AppState) -> Vec<WindDriveStatus> {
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
                .is_some_and(|record| record.definition() == EQUIPMENT_TIMBER_WIND_DRIVE)
        })
        .map(|id| status(registries, state, id))
        .collect()
}

#[cfg(test)]
#[path = "wind_tests.rs"]
mod tests;
