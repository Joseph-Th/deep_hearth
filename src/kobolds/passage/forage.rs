//! Paid gathering of an exact, finite natural food source on the den edge.

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::energy::assess_local_illumination;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, forage_food_to_adjacent_den,
    resource_reserved_for_player_gathering,
};

use super::super::{
    KoboldColony, KoboldTrailKind, SCOUT_DETERRENT_LIGHT_LEVEL, SCOUT_SAFE_SCAVENGE_TEMPERATURE,
    SCOUT_STEP_TICKS,
    feeding::scout_wants_food_opportunity,
    living_player_observer,
    scavenging::{best_local_forage, den_cache_space},
};
use super::{DenPassage, haul::step_clear};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DenForage {
    source: SurfaceResourceId,
    ordered_at: SimulationTick,
    source_revision: u64,
    before: Mass,
    harvested_before: Mass,
    mass: Mass,
    phase: ForagePhase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
enum ForagePhase {
    Waiting,
    AtPatch {
        departed_at: SimulationTick,
    },
    Finished {
        departed_at: SimulationTick,
        returned_at: SimulationTick,
        #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
        parcel: Option<SurfaceResourceId>,
    },
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenForageStatus {
    Waiting,
    AtPatch,
    Delivered,
    Withdrawn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenForageTerms {
    commodity: CommodityKey,
    mass: Mass,
    source: VoxelCoord,
    destination: VoxelCoord,
    status: DenForageStatus,
}

impl DenForageTerms {
    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        self.commodity
    }
    #[must_use]
    pub const fn mass(self) -> Mass {
        self.mass
    }
    #[must_use]
    pub const fn source(self) -> VoxelCoord {
        self.source
    }
    #[must_use]
    pub const fn destination(self) -> VoxelCoord {
        self.destination
    }
    #[must_use]
    pub const fn status(self) -> DenForageStatus {
        self.status
    }
}

impl DenForage {
    pub(super) fn terms(self, state: &AppState, colony: &KoboldColony) -> Option<DenForageTerms> {
        Some(DenForageTerms {
            commodity: state.surface().get(self.source)?.commodity(),
            mass: self.mass,
            source: colony.route[1],
            destination: colony.route[0],
            status: match self.phase {
                ForagePhase::Waiting => DenForageStatus::Waiting,
                ForagePhase::AtPatch { .. } => DenForageStatus::AtPatch,
                ForagePhase::Finished {
                    parcel: Some(_), ..
                } => DenForageStatus::Delivered,
                ForagePhase::Finished { parcel: None, .. } | ForagePhase::Withdrawn => {
                    DenForageStatus::Withdrawn
                }
            },
        })
    }
}

fn unlit_edge(
    registries: &Registries,
    state: &AppState,
    den: VoxelCoord,
    patch: VoxelCoord,
) -> bool {
    [den, patch].into_iter().all(|cell| {
        assess_local_illumination(registries, state, cell).level() < SCOUT_DETERRENT_LIGHT_LEVEL
    })
}

pub(super) fn plan_forage(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
) -> Result<DenForage, &'static str> {
    let [den, patch, _] = colony.route;
    let player = living_player_observer(state).ok_or("No living observer.")?;
    if !crate::world::player_can_see_from_eye(registries, state, player, patch) {
        return Err("The wild-food gathering cell must be visible.");
    }
    if !step_clear(registries, state, den, patch) || !unlit_edge(registries, state, den, patch) {
        return Err(
            "The scout refuses an occupied, blocked, unsupported or brightly lit gathering edge. Step aside.",
        );
    }
    if colony.next_forage_at.is_some_and(|due| state.tick() < due) {
        return Err("The scout is recovering from its last gathering trip.");
    }
    let capacity = colony.forage_batch().min(den_cache_space(state, den));
    let (mass, source) = best_local_forage(registries, state, patch, state.tick(), capacity)
        .ok_or("No fresh wild food or room for another den parcel.")?;
    let record = state
        .surface()
        .get(source)
        .expect("selected visible source");
    if record.temperature() > SCOUT_SAFE_SCAVENGE_TEMPERATURE {
        return Err("The selected food is too hot to gather safely.");
    }
    Ok(DenForage {
        source,
        ordered_at: state.tick(),
        source_revision: state.surface().revision(),
        before: record.remaining_mass(),
        harvested_before: record.perennial.map_or(Mass::ZERO, |plant| plant.harvested),
        mass,
        phase: ForagePhase::Waiting,
    })
}

fn source_intact(
    registries: &Registries,
    state: &AppState,
    forage: DenForage,
    patch: VoxelCoord,
    at: SimulationTick,
) -> bool {
    state.surface().get(forage.source).is_some_and(|source| {
        source.position() == patch
            && source.remaining_mass() >= forage.mass
            && source.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
            && scout_wants_food_opportunity(registries, source, at)
    })
}

/// Walk to the patch, then gather and bring the exact portion back on a second
/// slot. Existing surface custody owns the finite source debit and daughter lot.
pub(super) fn settle_forage(
    registries: &Registries,
    state: &mut AppState,
    agreement: DenPassage,
    at: SimulationTick,
) -> Option<(VoxelCoord, SurfaceResourceId, Mass)> {
    let mut forage = agreement.forage?;
    let colony = state.kobold_state().colony.as_ref()?;
    let [den, patch, _] = colony.route;
    let intact = source_intact(registries, state, forage, patch, at);
    let ready = !resource_reserved_for_player_gathering(state, forage.source)
        && den_cache_space(state, den) >= forage.mass;
    let mut receipt = None;
    match forage.phase {
        ForagePhase::Waiting => {
            if !intact {
                forage.phase = ForagePhase::Withdrawn;
            } else if ready
                && at
                    .checked_add_span(TickSpan::new(SCOUT_STEP_TICKS))
                    .is_some_and(|return_at| {
                        agreement
                            .work_deadline(colony)
                            .is_some_and(|end| return_at < end)
                    })
                && step_clear(registries, state, den, patch)
                && unlit_edge(registries, state, den, patch)
            {
                let colony = state.kobold_state_mut().colony.as_mut().unwrap();
                colony.apply_step(1, true, None, None);
                colony.record_track(den, patch, at, KoboldTrailKind::Walking);
                forage.phase = ForagePhase::AtPatch { departed_at: at };
            }
        }
        ForagePhase::AtPatch { departed_at } => {
            if step_clear(registries, state, patch, den) {
                let interval = colony.forage_interval();
                let collected = if intact && ready && unlit_edge(registries, state, den, patch) {
                    forage_food_to_adjacent_den(
                        registries,
                        state,
                        forage.source,
                        patch,
                        den,
                        at,
                        forage.mass,
                    )
                } else {
                    None
                };
                let colony = state.kobold_state_mut().colony.as_mut().unwrap();
                colony.apply_step(0, true, None, None);
                colony.record_track(
                    patch,
                    den,
                    at,
                    if collected.is_some() {
                        KoboldTrailKind::Foraging
                    } else {
                        KoboldTrailKind::Walking
                    },
                );
                if let Some((parcel, mass)) = collected {
                    assert_eq!(mass, forage.mass);
                    colony.next_forage_at = at.checked_add_span(TickSpan::new(interval));
                    receipt = Some((den, parcel, mass));
                }
                forage.phase = ForagePhase::Finished {
                    departed_at,
                    returned_at: at,
                    parcel: collected.map(|(id, _)| id),
                };
            }
        }
        ForagePhase::Finished { .. } | ForagePhase::Withdrawn => {}
    }
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .unwrap()
        .den_passage
        .as_mut()
        .unwrap()
        .forage = Some(forage);
    receipt
}

// Renewable crops may subsequently ripen or be transplanted. Bind their
// harvest ledger rather than mistaking the current fruit mass for history.
fn valid_source_baseline(
    source: &crate::surface::SurfaceResourceRecord,
    forage: DenForage,
) -> bool {
    source.perennial.map_or_else(
        || forage.harvested_before.is_zero() && source.remaining_mass() <= forage.before,
        |plant| plant.harvested >= forage.harvested_before && forage.before <= plant.original_fruit,
    )
}

fn source_debited(source: &crate::surface::SurfaceResourceRecord, forage: DenForage) -> bool {
    source.perennial.map_or_else(
        || {
            forage
                .before
                .checked_sub(forage.mass)
                .is_some_and(|after| source.remaining_mass() <= after)
        },
        |plant| {
            forage
                .harvested_before
                .checked_add(forage.mass)
                .is_some_and(|minimum| plant.harvested >= minimum)
        },
    )
}

pub(super) fn validate_forage(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
    agreement: DenPassage,
) -> Result<(), &'static str> {
    let invalid = "kobold forage agreement lacks a possible paid gathering trip";
    let forage = agreement.forage.ok_or(invalid)?;
    let source = state.surface().get(forage.source).ok_or(invalid)?;
    let [den, patch, _] = colony.route;
    if agreement.haul.is_some()
        || forage.mass.is_zero()
        || forage.mass > colony.forage_batch()
        || source.kind() != SurfaceResourceKind::Opportunity
        || forage.source_revision > state.surface().revision()
        || (!agreement.provisioned() && forage.source_revision == state.surface().revision())
        || source.shrub_position_at_revision(forage.source_revision) != patch
        || forage.ordered_at < agreement.accepted_at
        || forage.ordered_at > state.tick()
        || (!agreement.provisioned() && forage.ordered_at != agreement.accepted_at)
        || source.created_at() > forage.ordered_at
        || forage.before < forage.mass
        || source
            .initial_mass()
            .checked_add(source.annual_photosynthetic_input())
            .is_none_or(|maximum| maximum < forage.before)
        || (source.is_planted_annual()
            && source
                .perennial
                .is_some_and(|plant| plant.ripened_at > forage.ordered_at))
        || !valid_source_baseline(source, forage)
        || registries.survival().get_food(source.commodity()).is_none()
        || colony.scavenged_drop.is_some()
        || colony.detour.is_some()
    {
        return Err(invalid);
    }
    let track = |at: SimulationTick, from, to, kind| {
        at > forage.ordered_at
            && at <= state.tick()
            && super::haul::has_delivery_track(colony, at, from, to, kind)
    };
    let departed = |at| track(at, den, patch, KoboldTrailKind::Walking);
    let valid = match forage.phase {
        ForagePhase::Waiting | ForagePhase::Withdrawn => colony.scout_step == 0,
        ForagePhase::AtPatch { departed_at } => {
            colony.scout_step == 1 && colony.returning && departed(departed_at)
        }
        ForagePhase::Finished {
            departed_at,
            returned_at,
            parcel,
        } => {
            let returned =
                colony.scout_step == 0 && departed(departed_at) && returned_at > departed_at;
            if let Some(parcel) = parcel {
                returned
                    && track(returned_at, patch, den, KoboldTrailKind::Foraging)
                    && state.surface().get(parcel).is_some_and(|drop| {
                        drop.kind() == SurfaceResourceKind::Drop
                            && drop.position() == den
                            && drop.created_at() == returned_at
                            && drop.initial_mass() == forage.mass
                            && drop.commodity() == source.commodity()
                            && drop.material_provenance() == source.material_provenance()
                    })
                    && source_debited(source, forage)
                    && returned_at.checked_add_span(TickSpan::new(colony.forage_interval()))
                        == colony.next_forage_at
            } else {
                returned && track(returned_at, patch, den, KoboldTrailKind::Walking)
            }
        }
    };
    valid.then_some(()).ok_or(invalid)
}
