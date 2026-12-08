//! A voluntary, food-backed den stand-down. This is not recruitment or ownership.

use serde::{Deserialize, Serialize};

use crate::core::quantity::{AggregateMass, Mass};
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::logistics::PlayerActiveSelection;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, resource_reserved_for_player_gathering,
};
use crate::survival::{FoodFreshness, assess_surface_food_freshness};

use super::{
    FIRST_SCOUT_TICK, KoboldColony, KoboldRole, SCOUT_MEAL_INTERVAL_TICKS, SCOUT_MEAL_MASS,
    SCOUT_SAFE_SCAVENGE_TEMPERATURE, SCOUT_STEP_TICKS, living_player_observer,
    patrol::opening_resident_can_depart,
    visibility::{player_sees_opening_resident_at, scout_visible_from},
};

mod forage;
mod haul;
mod provision;
pub use forage::{DenForageStatus, DenForageTerms};
pub use haul::{DenHaulStatus, DenHaulTerms};
pub use provision::{
    DenDuty, DenSupplyTerms, assess_den_duty, assess_den_provision_offer, assess_den_supply,
    authorize_den_supply, offer_den_provision, request_den_duty,
};

const PASSAGE_TICKS: u64 = 100;

/// An explicit paid agreement with the two existing den residents, not a
/// reputation score. The source remains in surface history after depletion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DenPassage {
    accepted_at: SimulationTick,
    source: SurfaceResourceId,
    before: Mass,
    paid: Mass,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    supply: Option<provision::SupplyAuthorization>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    haul: Option<haul::DenHaul>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    forage: Option<forage::DenForage>,
}

impl DenPassage {
    fn provisioned(self) -> bool {
        self.supply.is_some()
    }
    fn work_deadline(self, colony: &KoboldColony) -> Option<SimulationTick> {
        Some(self.expires_at()?.min(colony.next_drink_at))
    }
    fn expires_at(self) -> Option<SimulationTick> {
        if self.provisioned() {
            provision::renewal_at(self.accepted_at)
        } else {
            self.accepted_at
                .checked_add_span(TickSpan::new(PASSAGE_TICKS))
        }
    }
}

/// Only the local, witnessed terms are exposed to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenPassageTerms {
    commodity: CommodityKey,
    paid: Mass,
    expires_at: SimulationTick,
    provisioned: bool,
    haul: Option<DenHaulTerms>,
    forage: Option<DenForageTerms>,
}

impl DenPassageTerms {
    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        self.commodity
    }
    #[must_use]
    pub const fn paid(self) -> Mass {
        self.paid
    }
    #[must_use]
    pub const fn expires_at(self) -> SimulationTick {
        self.expires_at
    }
    #[must_use]
    pub const fn provisioned(self) -> bool {
        self.provisioned
    }
    #[must_use]
    pub const fn haul(self) -> Option<DenHaulTerms> {
        self.haul
    }
    #[must_use]
    pub const fn forage(self) -> Option<DenForageTerms> {
        self.forage
    }
}

fn visible_den(registries: &Registries, state: &AppState, colony: &KoboldColony) -> bool {
    living_player_observer(state).is_some_and(|player| {
        let den = colony.route[0];
        player.y() == den.y()
            && player_sees_opening_resident_at(registries, state, player, den, state.tick())
            && scout_visible_from(registries, state, den, player)
            && colony.scout_step == 0
            && colony.watch_deployed_at.is_none()
    })
}

/// A local observer can read an existing agreement, never remote colony status.
pub fn available_den_passage(registries: &Registries, state: &AppState) -> Option<DenPassageTerms> {
    let colony = state.kobold_state().colony.as_ref()?;
    let agreement = colony.den_passage?;
    let expires_at = agreement.expires_at()?;
    let observer = living_player_observer(state)?;
    let scout = colony.scout_position();
    let local = if colony.scout_step == 0 {
        visible_den(registries, state, colony)
    } else {
        player_sees_opening_resident_at(registries, state, observer, scout, state.tick())
            && scout_visible_from(registries, state, scout, observer)
    };
    (state.tick() < expires_at && local).then_some(DenPassageTerms {
        commodity: state.surface().get(agreement.source)?.commodity(),
        paid: agreement.paid,
        expires_at,
        provisioned: agreement.provisioned(),
        haul: agreement.haul.and_then(|haul| haul.terms(state, colony)),
        forage: agreement
            .forage
            .and_then(|forage| forage.terms(state, colony)),
    })
}

/// Preview the same local, finite offer that acceptance will revalidate.
pub fn assess_den_passage_offer(
    registries: &Registries,
    state: &AppState,
) -> Result<DenPassageTerms, &'static str> {
    plan_den_passage(registries, state).map(|(_, terms)| terms)
}

/// Preview one optional paid hauling agreement without mutating the world.
pub fn assess_den_haul_offer(
    registries: &Registries,
    state: &AppState,
) -> Result<DenPassageTerms, &'static str> {
    plan_den_haul(registries, state).map(|(_, terms)| terms)
}

fn plan_den_haul(
    registries: &Registries,
    state: &AppState,
) -> Result<(DenPassage, DenPassageTerms), &'static str> {
    let (mut agreement, mut terms) = plan_den_passage(registries, state)?;
    let colony = state.kobold_state().colony.as_ref().expect("planned den");
    let haul = haul::plan_haul(registries, state, colony)?;
    terms.haul = haul.terms(state, colony);
    agreement.haul = Some(haul);
    Ok((agreement, terms))
}

/// Preview a paid gathering trip using the same admission and ration.
pub fn assess_den_forage_offer(
    registries: &Registries,
    state: &AppState,
) -> Result<DenPassageTerms, &'static str> {
    plan_den_forage(registries, state).map(|(_, terms)| terms)
}

fn plan_den_forage(
    registries: &Registries,
    state: &AppState,
) -> Result<(DenPassage, DenPassageTerms), &'static str> {
    let (mut agreement, mut terms) = plan_den_passage(registries, state)?;
    let colony = state.kobold_state().colony.as_ref().expect("planned den");
    let forage = forage::plan_forage(registries, state, colony)?;
    terms.forage = forage.terms(state, colony);
    agreement.forage = Some(forage);
    Ok((agreement, terms))
}

fn check_peaceful_offer(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
) -> Result<(), &'static str> {
    if state.logistics().active_selection().is_some()
        || state.combat().has_prepared_strike()
        || state.player_work().active().is_some()
        || state.logistics().has_pending_direct_action()
    {
        return Err("Offer with an empty hand and no active work or prepared attack.");
    }
    if colony.recently_shoved(KoboldRole::Scout, state.control_tick())
        || colony.recently_shoved(KoboldRole::Watchman, state.control_tick())
        || colony.is_staggered(KoboldRole::Scout)
        || colony.is_staggered(KoboldRole::Watchman)
        || colony.watch_alarm_pending
        || !opening_resident_can_depart(registries, state, colony.route[0])
    {
        return Err("The residents refuse while threatened or unable to stand safely.");
    }
    Ok(())
}

fn plan_den_passage(
    registries: &Registries,
    state: &AppState,
) -> Result<(DenPassage, DenPassageTerms), &'static str> {
    let colony = state
        .kobold_state()
        .colony
        .as_ref()
        .ok_or("No visible den residents.")?;
    if !visible_den(registries, state, colony) {
        return Err("Both den residents must be present and mutually visible.");
    }
    check_peaceful_offer(registries, state, colony)?;
    if colony.den_passage.is_some() {
        return Err("The den already agreed to a stand-down.");
    }
    let at = state.tick();
    let expires_at = at
        .checked_add_span(TickSpan::new(PASSAGE_TICKS))
        .ok_or("Not enough simulation time for this agreement.")?;

    if !colony.hungry {
        return Err("The scout does not need a meal right now and declines the offer.");
    }
    if colony.next_meal_at < expires_at || colony.next_drink_at < expires_at {
        return Err("The residents need to forage or drink before the proposed stand-down ends.");
    }
    let den = colony.route[0];
    let player = living_player_observer(state).expect("visible den requires a living observer");
    if !crate::world::player_can_see_from_eye(registries, state, player, den) {
        return Err("The offered food must be visible beside the den residents.");
    }
    let paid = SCOUT_MEAL_MASS
        .checked_sub(colony.partial_meal)
        .expect("trusted outstanding ration");
    let (source, before, commodity) = state.surface().available_resources_at(Some(den))
        .filter(|resource| {
            resource.kind() == SurfaceResourceKind::Drop
                && resource.automatic_pickup_delay_started_at().is_some()
                && resource.remaining_mass() >= paid
                && resource.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
                && !resource_reserved_for_player_gathering(state, resource.id())
                && matches!(assess_surface_food_freshness(registries, resource, at), Some(FoodFreshness::Fresh { .. }))
        })
        .map(|resource| (resource.id(), resource.remaining_mass(), resource.commodity()))
        .min_by_key(|&(source, mass, _)| (mass, source))
        .ok_or("Leave a fresh dropped food parcel at the den large enough to finish the scout's 20 g ration.")?;
    if !state.can_spend_surface_revisions(1)
        || state
            .kobold_state()
            .consumed_matter
            .get(&commodity.material())
            .copied()
            .unwrap_or(AggregateMass::ZERO)
            .checked_add(AggregateMass::from_mass(paid))
            .is_none()
    {
        return Err("The offered ration cannot enter the resident's food ledger.");
    }
    Ok((
        DenPassage {
            accepted_at: at,
            source,
            before,
            paid,
            supply: None,
            haul: None,
            forage: None,
        },
        DenPassageTerms {
            commodity,
            paid,
            expires_at,
            provisioned: false,
            haul: None,
            forage: None,
        },
    ))
}

/// Offer the exact fresh ration previewed at the visible den. No agreement
/// is granted unless the ordinary feeding owner settles the payment.
pub fn offer_den_passage(
    registries: &Registries,
    state: &mut AppState,
) -> Result<DenPassageTerms, &'static str> {
    let (agreement, terms) = plan_den_passage(registries, state)?;
    accept_den_agreement(registries, state, agreement, terms)
}

/// Pay for one explicitly previewable parcel delivery and the same stand-down.
pub fn offer_den_haul(
    registries: &Registries,
    state: &mut AppState,
) -> Result<DenPassageTerms, &'static str> {
    let (agreement, terms) = plan_den_haul(registries, state)?;
    accept_den_agreement(registries, state, agreement, terms)
}

/// Pay for an exact visible natural food gathering trip.
pub fn offer_den_forage(
    registries: &Registries,
    state: &mut AppState,
) -> Result<DenPassageTerms, &'static str> {
    let (agreement, terms) = plan_den_forage(registries, state)?;
    accept_den_agreement(registries, state, agreement, terms)
}

fn accept_den_agreement(
    registries: &Registries,
    state: &mut AppState,
    agreement: DenPassage,
    terms: DenPassageTerms,
) -> Result<DenPassageTerms, &'static str> {
    let den = state
        .kobold_state()
        .colony
        .as_ref()
        .expect("planned den")
        .route[0];
    super::feeding::consume_den_meal_from(
        registries,
        state,
        den,
        agreement.accepted_at,
        agreement.paid,
        agreement.paid,
        Some(agreement.source),
    )
    .ok_or("The offered ration could not be consumed.")?;
    let colony = state
        .kobold_state_mut()
        .colony
        .as_mut()
        .expect("existing den");
    colony.hungry = false;
    colony.partial_meal = Mass::ZERO;
    colony.den_passage = Some(agreement);
    Ok(terms)
}

/// The player can end the agreement only while speaking to the actual den.
pub fn end_den_passage(registries: &Registries, state: &mut AppState) -> Result<(), &'static str> {
    if available_den_passage(registries, state).is_none() {
        return Err("No active agreement with visible den residents.");
    }
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .unwrap()
        .den_passage = None;
    Ok(())
}

fn brandishing_at_den(registries: &Registries, state: &AppState, colony: &KoboldColony) -> bool {
    let Some(PlayerActiveSelection::Equipment(weapon)) = state.logistics().active_selection()
    else {
        return false;
    };
    let armed = state
        .equipment()
        .get_equipment(weapon)
        .and_then(|record| registries.equipment().get_equipment(record.definition()))
        .is_some_and(|definition| definition.melee_profile().is_some());
    armed
        && living_player_observer(state).is_some_and(|player| {
            [colony.route[0], colony.scout_position()]
                .into_iter()
                .any(|resident| scout_visible_from(registries, state, resident, player))
        })
}

/// Before ordinary patrol work, honor the finite stand-down on every scout
/// slot. The meal and water schedules remain untouched. Brandishing a melee
/// weapon in direct sight or actual contact voids the agreement.
pub(super) enum DenWorkReceipt {
    Haul(VoxelCoord, SurfaceResourceId, Mass),
    Forage(VoxelCoord, SurfaceResourceId, Mass),
    Provision {
        position: VoxelCoord,
        food: Option<(SurfaceResourceId, Mass)>,
        water: Option<(crate::fluid::FluidStoreId, crate::core::quantity::Volume)>,
    },
}

pub(super) fn apply_den_passage_tick(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) -> Option<Option<DenWorkReceipt>> {
    let colony = state.kobold_state().colony.as_ref()?;
    let agreement = colony.den_passage?;
    let end = (!agreement.provisioned()
        && agreement.expires_at().is_none_or(|expires| at >= expires))
        || brandishing_at_den(registries, state, colony);
    let colony = state.kobold_state_mut().colony.as_mut().unwrap();
    if end {
        colony.den_passage = None;
        return None;
    }
    if at < colony.next_step_at {
        return Some(None);
    }
    let care = if agreement.provisioned() {
        match provision::maintain(registries, state, agreement, at) {
            Ok(receipt) => receipt,
            Err(()) => {
                state
                    .kobold_state_mut()
                    .colony
                    .as_mut()
                    .unwrap()
                    .den_passage = None;
                return None;
            }
        }
    } else {
        None
    };
    let colony = state.kobold_state_mut().colony.as_mut().unwrap();
    colony.recover_balance();
    colony.next_step_at = at
        .checked_add_span(TickSpan::new(SCOUT_STEP_TICKS))
        .expect("bounded stand-down cadence");
    if care.is_some() {
        return Some(care);
    }
    if agreement.forage.is_some() {
        Some(
            forage::settle_forage(registries, state, agreement, at)
                .map(|(position, parcel, mass)| DenWorkReceipt::Forage(position, parcel, mass)),
        )
    } else {
        Some(
            haul::settle_haul(registries, state, agreement, at)
                .map(|(position, parcel, mass)| DenWorkReceipt::Haul(position, parcel, mass)),
        )
    }
}

/// Active agreements must be funded by a real historical drop and food debit,
/// fit the existing meal clock, and keep both existing residents at home.
pub(super) fn validate_den_passage(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
) -> Result<(), &'static str> {
    let Some(agreement) = colony.den_passage else {
        return Ok(());
    };
    let invalid = "kobold den passage lacks a possible paid local agreement";
    let expires = agreement.expires_at().ok_or(invalid)?;
    let source = state.surface().get(agreement.source).ok_or(invalid)?;
    let consumed = state
        .kobold_state()
        .consumed_matter
        .get(&source.commodity().material())
        .copied()
        .unwrap_or(AggregateMass::ZERO);
    if agreement.accepted_at.value() < FIRST_SCOUT_TICK + SCOUT_MEAL_INTERVAL_TICKS
        || agreement.accepted_at > state.tick()
        || expires <= state.tick()
        || colony.watch_deployed_at.is_some()
        || colony.hungry
        || !colony.partial_meal.is_zero()
        || colony.next_meal_at < expires
        || (!agreement.provisioned() && colony.next_drink_at < expires)
        || (agreement.provisioned()
            && (colony.next_meal_at != expires
                || source.position() != colony.route[0]
                || colony.next_drink_at <= state.tick()))
        || agreement.paid.is_zero()
        || agreement.paid > SCOUT_MEAL_MASS
        || agreement.before > source.initial_mass()
        || agreement
            .before
            .checked_sub(agreement.paid)
            .is_none_or(|after| source.remaining_mass() > after)
        || source.created_at() > agreement.accepted_at
        || source.kind() != SurfaceResourceKind::Drop
        || source.automatic_pickup_delay_started_at().is_none()
        || registries.survival().get_food(source.commodity()).is_none()
        || consumed < AggregateMass::from_mass(agreement.paid)
    {
        return Err(invalid);
    }
    provision::validate_supply(registries, state, colony, agreement)?;
    if agreement.forage.is_some() {
        forage::validate_forage(registries, state, colony, agreement)
    } else {
        haul::validate_haul(registries, state, colony, agreement)
    }
}
