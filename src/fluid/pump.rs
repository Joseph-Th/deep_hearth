//! Finite mechanical lift from a stationary lower water source into a higher jar.
//! The assembled pump includes a one-voxel riser and swiveling outlet; no
//! remote pipe contents, pressure solver, or free mechanical work are implied.

use std::collections::{BTreeMap, BTreeSet};

use crate::content::{EQUIPMENT_COPPER_LIFT_PUMP, FLUID_WATER};
use crate::core::quantity::{Energy, Volume};
use crate::core::time::TickSpan;
use crate::energy::{
    EnergyCarrier, EnergyConsumptionReservation, EnergyStoreId, LineTransmissionReceipt,
    apply_prechecked_energy_consumption_reservation, assess_energy_supply_access,
    integrate_power_or_saturate, validate_energy_consumption_reservation,
    validate_energy_supply_request,
};
use crate::equipment::{EquipmentId, equipment_occupancy};
use crate::maintenance::Condition;
use crate::spatial::VoxelCoord;
use crate::{AppState, Registries};

use super::catchment::exchange;
use super::channel_flow::{GravityChannelFeed, grounded_port};
use super::transfer::channel::{clear, step};
use super::{FluidContents, FluidStoreId};

const MAX_LIFT_UL: u64 = 10_000;
/// 0.1 J/mL includes the one-metre lift and the losses of the crude mechanism.
const ENERGY_PER_UL_NJ: u128 = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterLiftFlow {
    pub pump: EquipmentId,
    pub source: FluidStoreId,
    pub destination: FluidStoreId,
    pub drive: EnergyStoreId,
    pub volume: Volume,
    pub spent: Energy,
}

/// Local, non-reserving assessment of an installed pump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaterLiftStatus {
    pub pump: EquipmentId,
    pub flow: Option<WaterLiftFlow>,
    pub readiness: &'static str,
}

type PumpDrives = BTreeMap<EquipmentId, Vec<EnergyStoreId>>;

struct PumpSite {
    sources: Vec<FluidStoreId>,
    receivers: Vec<FluidStoreId>,
}

struct PumpPlan {
    flow: WaterLiftFlow,
    energy: EnergyConsumptionReservation,
    source_after: Option<FluidContents>,
    destination_after: FluidContents,
    condition: Condition,
}

fn pump_position(
    registries: &Registries,
    state: &AppState,
    pump: EquipmentId,
) -> Option<VoxelCoord> {
    let record = state.equipment().get_equipment(pump)?;
    let position = state.logistics().stationary_equipment_position(pump)?;
    let above = VoxelCoord::new(position.x(), position.y().checked_add(1)?, position.z());
    (record.definition() == EQUIPMENT_COPPER_LIFT_PUMP
        && record.supported_by().is_none()
        && record.condition() != Condition::FAILED
        && equipment_occupancy(state, pump).is_none()
        && clear(registries, state, position)
        && clear(registries, state, above)
        && !state.structures().has_materialized_member_at(position)
        && !state.structures().has_materialized_member_at(above)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, position))
    .then_some(position)
}

fn local_drives(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> Vec<EnergyStoreId> {
    state
        .logistics()
        .energy_stores_at(position)
        .filter(|&id| {
            assess_energy_supply_access(registries, state, id)
                .is_ok_and(|access| access.carrier() == EnergyCarrier::Mechanical)
        })
        .collect()
}

/// Capture pre-tick idle pumps and drive access. A completing production job
/// or manual generator may not release a store for a second use on that tick.
pub(crate) fn idle_pump_drives(registries: &Registries, state: &AppState) -> PumpDrives {
    state
        .equipment()
        .equipment()
        .filter_map(|record| {
            if record.definition() != EQUIPMENT_COPPER_LIFT_PUMP {
                return None;
            }
            let position = pump_position(registries, state, record.id())?;
            Some((record.id(), local_drives(registries, state, position)))
        })
        .collect()
}

fn pump_site(registries: &Registries, state: &AppState, position: VoxelCoord) -> Option<PumpSite> {
    let sources = state
        .logistics()
        .fluid_stores_at(position)
        .filter(|&id| {
            grounded_port(registries, state, id).is_some_and(|(record, _)| {
                (record.is_water_jar() || state.fluid().is_natural_spring(id))
                    && record
                        .contents()
                        .is_some_and(|contents| contents.fluid() == FLUID_WATER)
            })
        })
        .collect();
    let above = VoxelCoord::new(position.x(), position.y().checked_add(1)?, position.z());
    let mut receivers = Vec::new();
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let Some(outlet) = step(above, dx, dz) else {
            continue;
        };
        receivers.extend(state.logistics().fluid_stores_at(outlet).filter(|&id| {
            grounded_port(registries, state, id).is_some_and(|(record, _)| {
                record.is_water_jar()
                    && record
                        .contents()
                        .is_none_or(|contents| contents.fluid() == FLUID_WATER)
            })
        }));
    }
    receivers.sort_unstable();
    Some(PumpSite { sources, receivers })
}

fn lift_batch(
    registries: &Registries,
    state: &AppState,
    pump: EquipmentId,
    source: FluidStoreId,
    destination: FluidStoreId,
    drive: EnergyStoreId,
) -> Option<PumpPlan> {
    let access = assess_energy_supply_access(registries, state, drive).ok()?;
    if access.carrier() != EnergyCarrier::Mechanical {
        return None;
    }
    let output_limit = integrate_power_or_saturate(
        access.max_output_power(),
        TickSpan::new(1),
        registries.core().physical_tick_duration(),
    );
    let maximum = access.available().min(output_limit).nanojoules() / ENERGY_PER_UL_NJ;
    let maximum = Volume::from_microliters(maximum.min(u128::from(MAX_LIFT_UL)) as u64);
    let mut source_after = state.fluid().get_store(source)?.contents();
    let receiver = state.fluid().get_store(destination)?;
    let mut destination_after = receiver.contents();
    let volume = exchange(
        &mut source_after,
        &mut destination_after,
        maximum,
        receiver.capacity(),
    );
    if volume.is_zero() {
        return None;
    }
    let spent = Energy::from_nanojoules(u128::from(volume.microliters()) * ENERGY_PER_UL_NJ);
    let supply = validate_energy_supply_request(access, spent).ok()?;
    let energy = validate_energy_consumption_reservation(state.energy(), supply).ok()?;
    let condition = state.equipment().get_equipment(pump)?.condition();
    Some(PumpPlan {
        flow: WaterLiftFlow {
            pump,
            source,
            destination,
            drive,
            volume,
            spent,
        },
        energy,
        source_after,
        destination_after: destination_after?,
        condition,
    })
}

#[derive(Default)]
struct UsedPorts {
    water: BTreeSet<FluidStoreId>,
    energy: BTreeSet<EnergyStoreId>,
}

impl UsedPorts {
    fn after_flows(gravity: &[GravityChannelFeed], lines: &[LineTransmissionReceipt]) -> Self {
        Self {
            water: gravity
                .iter()
                .flat_map(|feed| [feed.source, feed.destination])
                .collect(),
            energy: lines
                .iter()
                .flat_map(|line| [line.source(), line.destination()])
                .collect(),
        }
    }

    fn record(&mut self, flow: WaterLiftFlow) {
        self.water.extend([flow.source, flow.destination]);
        self.energy.insert(flow.drive);
    }
}

fn plan_pump(
    registries: &Registries,
    state: &AppState,
    pump: EquipmentId,
    drives: &[EnergyStoreId],
    used: &UsedPorts,
) -> Option<PumpPlan> {
    let position = pump_position(registries, state, pump)?;
    let site = pump_site(registries, state, position)?;
    for &drive in drives.iter().filter(|id| !used.energy.contains(id)) {
        if state.logistics().energy_store_position(drive) != Some(position) {
            continue;
        }
        for &source in site.sources.iter().filter(|id| !used.water.contains(id)) {
            for &destination in site.receivers.iter().filter(|id| !used.water.contains(id)) {
                if let Some(plan) = lift_batch(registries, state, pump, source, destination, drive)
                {
                    return Some(plan);
                }
            }
        }
    }
    None
}

fn status(registries: &Registries, state: &AppState, pump: EquipmentId) -> WaterLiftStatus {
    let mut status = WaterLiftStatus {
        pump,
        flow: None,
        readiness: "place sound pump on clear fixed ground",
    };
    let Some(position) = pump_position(registries, state, pump) else {
        return status;
    };
    let drives = local_drives(registries, state, position);
    status.readiness = "requires an idle colocated mechanical buffer";
    if drives.is_empty() {
        return status;
    }
    status.readiness = "requires water source here and clear adjacent jar one voxel higher";
    let Some(site) = pump_site(registries, state, position) else {
        return status;
    };
    if site.sources.is_empty() || site.receivers.is_empty() {
        return status;
    }
    status.flow =
        plan_pump(registries, state, pump, &drives, &UsedPorts::default()).map(|plan| plan.flow);
    status.readiness = if status.flow.is_some() {
        "possible next tick"
    } else {
        "empty drive, full receiver or no exact mix"
    };
    status
}

pub fn player_water_lift_status(registries: &Registries, state: &AppState) -> Vec<WaterLiftStatus> {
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
                .is_some_and(|record| record.definition() == EQUIPMENT_COPPER_LIFT_PUMP)
        })
        .map(|id| status(registries, state, id))
        .collect()
}

fn settle(state: &mut AppState, plan: PumpPlan) -> Option<WaterLiftFlow> {
    if !state.can_spend_energy_revisions(1) || !state.can_spend_equipment_revisions(1) {
        return None;
    }
    let fluid_revision = state.fluid().revision().checked_add(1)?;
    let equipment_revision = state.equipment().revision().checked_add(1)?;
    let after = Condition::new(plan.condition.parts_per_million().checked_sub(1)?).ok()?;
    let trace =
        apply_prechecked_energy_consumption_reservation(state.energy_state_mut(), plan.energy);
    assert_eq!(trace.energy(), plan.flow.spent);
    state.fluid_state_mut().apply_store_transfer(
        plan.flow.source,
        plan.source_after,
        plan.flow.destination,
        plan.destination_after,
        fluid_revision,
    );
    state.equipment_state_mut().apply_condition_change(
        plan.flow.pump,
        plan.condition,
        after,
        equipment_revision,
    );
    Some(plan.flow)
}

/// Optional post-gravity work; all three owner changes are prechecked before
/// spending energy. No port serves twice in the same passive transport phase.
pub(crate) fn apply_water_lift_pumps(
    registries: &Registries,
    state: &mut AppState,
    drives: PumpDrives,
    gravity: &[GravityChannelFeed],
    lines: &[LineTransmissionReceipt],
) -> Vec<WaterLiftFlow> {
    let mut used = UsedPorts::after_flows(gravity, lines);
    let mut receipts = Vec::new();
    for (pump, drives) in drives {
        if let Some(plan) = plan_pump(registries, state, pump, &drives, &used)
            && let Some(flow) = settle(state, plan)
        {
            used.record(flow);
            receipts.push(flow);
        }
    }
    receipts
}
