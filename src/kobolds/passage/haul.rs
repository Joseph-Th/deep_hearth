//! One voluntary, prepaid hauling task on a real den-to-junction edge.

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::energy::assess_local_illumination;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, SurfaceResourceLifecycle, SurfaceResourceRecord,
    relocate_scavenged_drop_step, resource_reserved_for_player_gathering,
};

use super::super::{
    KoboldColony, KoboldTrailKind, SCOUT_CARRY_LIMIT, SCOUT_DETERRENT_LIGHT_LEVEL,
    SCOUT_SAFE_SCAVENGE_TEMPERATURE, SCOUT_STEP_TICKS, living_player_observer,
    patrol::scout_can_traverse_edge,
};
use super::DenPassage;

/// A delivery is a single conserved parcel transfer, not autonomous inventory access.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DenHaul {
    parcel: SurfaceResourceId,
    ordered_at: SimulationTick,
    mass: Mass,
    phase: HaulPhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum HaulPhase {
    Waiting,
    Delivered {
        at: SimulationTick,
    },
    Returned {
        delivered_at: SimulationTick,
        returned_at: SimulationTick,
    },
    Withdrawn,
}

/// The locally reported progress of the agreed work, not a loyalty meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenHaulStatus {
    Waiting,
    Delivered,
    Returned,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenHaulTerms {
    commodity: CommodityKey,
    mass: Mass,
    destination: VoxelCoord,
    status: DenHaulStatus,
}

impl DenHaulTerms {
    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        self.commodity
    }
    #[must_use]
    pub const fn mass(self) -> Mass {
        self.mass
    }
    #[must_use]
    pub const fn destination(self) -> VoxelCoord {
        self.destination
    }
    #[must_use]
    pub const fn status(self) -> DenHaulStatus {
        self.status
    }
}

impl DenHaul {
    pub(super) fn terms(self, state: &AppState, colony: &KoboldColony) -> Option<DenHaulTerms> {
        Some(DenHaulTerms {
            commodity: state.surface().get(self.parcel)?.commodity(),
            mass: self.mass,
            destination: colony.route[1],
            status: match self.phase {
                HaulPhase::Waiting => DenHaulStatus::Waiting,
                HaulPhase::Delivered { .. } => DenHaulStatus::Delivered,
                HaulPhase::Returned { .. } => DenHaulStatus::Returned,
                HaulPhase::Withdrawn => DenHaulStatus::Withdrawn,
            },
        })
    }
}

fn portable_contract_parcel(registries: &Registries, record: &SurfaceResourceRecord) -> bool {
    record.kind() == SurfaceResourceKind::Drop
        && record.automatic_pickup_delay_started_at().is_some()
        && record.lifecycle() == SurfaceResourceLifecycle::Available
        && !record.remaining_mass().is_zero()
        && record.remaining_mass() <= SCOUT_CARRY_LIMIT
        && record.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
        && registries.survival().get_food(record.commodity()).is_none()
}

/// Only a single explicit portable nonfood drop is admitted. If several are
/// present, refuse rather than choose a different parcel than the player expects.
pub(super) fn plan_haul(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
) -> Result<DenHaul, &'static str> {
    let [den, junction, _] = colony.route;
    let player = living_player_observer(state).ok_or("No living player to negotiate with.")?;
    if !crate::world::player_can_see_from_eye(registries, state, player, junction) {
        return Err("The junction delivery cell must be visible.");
    }
    if !scout_can_traverse_edge(registries, state, den, junction, Some(player))
        || assess_local_illumination(registries, state, den).level() >= SCOUT_DETERRENT_LIGHT_LEVEL
        || assess_local_illumination(registries, state, junction).level()
            >= SCOUT_DETERRENT_LIGHT_LEVEL
    {
        return Err(
            "The scout refuses an occupied, blocked, unsupported or brightly lit delivery edge. Step aside.",
        );
    }
    let mut candidates = state
        .surface()
        .available_resources_at(Some(den))
        .filter(|record| {
            portable_contract_parcel(registries, record)
                && !resource_reserved_for_player_gathering(state, record.id())
        });
    let record = candidates
        .next()
        .ok_or("Leave one cool nonfood loose drop of at most 1 kg at the den.")?;
    if candidates.next().is_some() {
        return Err("Several portable parcels are present. Leave just the one to be delivered.");
    }
    Ok(DenHaul {
        parcel: record.id(),
        ordered_at: state.tick(),
        mass: record.remaining_mass(),
        phase: HaulPhase::Waiting,
    })
}

pub(super) type HaulDelivery = (VoxelCoord, SurfaceResourceId, Mass);

pub(super) fn step_clear(
    registries: &Registries,
    state: &AppState,
    from: VoxelCoord,
    to: VoxelCoord,
) -> bool {
    state.logistics().has_traversal_edge(from, to)
        && scout_can_traverse_edge(
            registries,
            state,
            from,
            to,
            state.logistics().player().map(|p| p.position()),
        )
}

/// Execute at most one physical step on the existing five-tick resident clock.
/// The watched parcel remains loose and recoverable, never reserved against pickup.
pub(super) fn settle_haul(
    registries: &Registries,
    state: &mut AppState,
    agreement: DenPassage,
    at: SimulationTick,
) -> Option<HaulDelivery> {
    let mut haul = agreement.haul?;
    let colony = state.kobold_state().colony.as_ref()?;
    let [den, junction, _] = colony.route;
    let mut delivery = None;
    match haul.phase {
        HaulPhase::Waiting => {
            let intact = state.surface().get(haul.parcel).is_some_and(|record| {
                portable_contract_parcel(registries, record)
                    && record.position() == den
                    && record.remaining_mass() == haul.mass
            });
            if !intact {
                haul.phase = HaulPhase::Withdrawn;
            } else if at
                .checked_add_span(TickSpan::new(SCOUT_STEP_TICKS))
                .is_some_and(|return_at| {
                    agreement
                        .work_deadline(colony)
                        .is_some_and(|end| return_at < end)
                })
                && step_clear(registries, state, den, junction)
                && [den, junction].into_iter().all(|cell| {
                    assess_local_illumination(registries, state, cell).level()
                        < SCOUT_DETERRENT_LIGHT_LEVEL
                })
                && relocate_scavenged_drop_step(registries, state, haul.parcel, den, junction)
            {
                let colony = state.kobold_state_mut().colony.as_mut().unwrap();
                // The parcel was delivered, not taken into den-bound raid custody.
                colony.apply_step(1, true, None, None);
                colony.record_track(den, junction, at, KoboldTrailKind::Hauling);
                haul.phase = HaulPhase::Delivered { at };
                delivery = Some((junction, haul.parcel, haul.mass));
            }
        }
        HaulPhase::Delivered { at: delivered_at } => {
            if step_clear(registries, state, junction, den) {
                let colony = state.kobold_state_mut().colony.as_mut().unwrap();
                colony.apply_step(0, true, None, None);
                colony.record_track(junction, den, at, KoboldTrailKind::Walking);
                haul.phase = HaulPhase::Returned {
                    delivered_at,
                    returned_at: at,
                };
            }
        }
        HaulPhase::Returned { .. } | HaulPhase::Withdrawn => {}
    }
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .unwrap()
        .den_passage
        .as_mut()
        .unwrap()
        .haul = Some(haul);
    delivery
}

pub(super) fn has_delivery_track(
    colony: &KoboldColony,
    at: SimulationTick,
    from: VoxelCoord,
    to: VoxelCoord,
    kind: KoboldTrailKind,
) -> bool {
    colony.tracks.iter().any(|track| {
        track.left_at() == at
            && track.position() == from
            && track.toward() == to
            && track.observed_activity() == kind
    })
}

/// Validate the original material identity, exact mass, cursor and actual
/// departure history. A depleted parcel after player pickup remains legitimate.
pub(super) fn validate_haul(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
    agreement: DenPassage,
) -> Result<(), &'static str> {
    let invalid = "kobold haul lacks a paid, possible physical delivery";
    let Some(haul) = agreement.haul else {
        return (colony.scout_step == 0).then_some(()).ok_or(invalid);
    };
    let record = state.surface().get(haul.parcel).ok_or(invalid)?;
    let [den, junction, _] = colony.route;
    if haul.parcel == agreement.source
        || haul.mass.is_zero()
        || haul.mass > SCOUT_CARRY_LIMIT
        || record.initial_mass() < haul.mass
        || record.remaining_mass() > haul.mass
        || record.kind() != SurfaceResourceKind::Drop
        || record.automatic_pickup_delay_started_at().is_none()
        || haul.ordered_at < agreement.accepted_at
        || haul.ordered_at > state.tick()
        || (!agreement.provisioned() && haul.ordered_at != agreement.accepted_at)
        || record.created_at() > haul.ordered_at
        || registries.survival().get_food(record.commodity()).is_some()
        || colony.scavenged_drop.is_some()
        || colony.detour.is_some()
    {
        return Err(invalid);
    }
    let delivered = |at: SimulationTick| {
        at > haul.ordered_at
            && at <= state.tick()
            && record.position() == junction
            && has_delivery_track(colony, at, den, junction, KoboldTrailKind::Hauling)
    };
    let valid = match haul.phase {
        HaulPhase::Waiting | HaulPhase::Withdrawn => {
            colony.scout_step == 0 && record.position() == den
        }
        HaulPhase::Delivered { at } => colony.scout_step == 1 && colony.returning && delivered(at),
        HaulPhase::Returned {
            delivered_at,
            returned_at,
        } => {
            colony.scout_step == 0
                && delivered(delivered_at)
                && returned_at > delivered_at
                && returned_at <= state.tick()
                && has_delivery_track(colony, returned_at, junction, den, KoboldTrailKind::Walking)
        }
    };
    valid.then_some(()).ok_or(invalid)
}
