//! Renewable den cooperation paid only from a specific real food parcel.

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::{SimulationTick, TickSpan};
use crate::energy::assess_local_illumination;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{
    SurfaceResourceId, SurfaceResourceKind, resource_reserved_for_player_gathering,
};
use crate::survival::{FoodFreshness, assess_surface_food_freshness};

use super::super::{
    FIRST_SCOUT_TICK, KoboldColony, SCOUT_DETERRENT_LIGHT_LEVEL, SCOUT_DRINK_VOLUME,
    SCOUT_MEAL_INTERVAL_TICKS, SCOUT_MEAL_MASS, SCOUT_SAFE_SCAVENGE_TEMPERATURE, SCOUT_STEP_TICKS,
    feeding::consume_den_meal_from,
    hydration::{drink_on_scout_visit, usable_water_at},
    living_player_observer,
    patrol::opening_resident_can_depart,
};
use super::{
    DenPassage, DenPassageTerms, DenWorkReceipt, accept_den_agreement, plan_den_passage,
    visible_den,
};

/// The current consented future supply is separate from the last paid meal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SupplyAuthorization {
    source: SurfaceResourceId,
    authorized_at: SimulationTick,
    before: Mass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DenSupplyTerms {
    commodity: CommodityKey,
    mass: Mass,
    next_meal: SimulationTick,
}

impl DenSupplyTerms {
    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        self.commodity
    }
    #[must_use]
    pub const fn mass(self) -> Mass {
        self.mass
    }
    #[must_use]
    pub const fn next_meal(self) -> SimulationTick {
        self.next_meal
    }
}

fn plan_supply(
    registries: &Registries,
    state: &AppState,
) -> Result<(DenPassage, DenSupplyTerms), &'static str> {
    let colony = state
        .kobold_state()
        .colony
        .as_ref()
        .ok_or("No visible den residents.")?;
    if !visible_den(registries, state, colony) {
        return Err("Both den residents must be present and mutually visible.");
    }
    super::check_peaceful_offer(registries, state, colony)?;
    let mut agreement = colony
        .den_passage
        .filter(|agreement| agreement.provisioned())
        .ok_or("No active renewable provision agreement.")?;
    let current = agreement.supply.expect("renewable supply");
    let den = colony.route[0];
    let player = living_player_observer(state).ok_or("No living observer.")?;
    if !eligible_for_care(registries, state, colony)
        || !crate::world::player_can_see_from_eye(registries, state, player, den)
    {
        return Err("The supply and safe den footing must be visible.");
    }
    let mut candidates = state
        .surface()
        .available_resources_at(Some(den))
        .filter(|source| {
            source.id() != current.source
                && source.kind() == SurfaceResourceKind::Drop
                && source.automatic_pickup_delay_started_at().is_some()
                && payment_before(registries, state, source.id(), den, state.tick()).is_some()
        });
    let source = candidates
        .next()
        .ok_or("Leave a new fresh food parcel of at least 20 g at the den.")?;
    if candidates.next().is_some() {
        return Err("Several replacement parcels are present. Leave only the intended supply.");
    }
    agreement.supply = Some(SupplyAuthorization {
        source: source.id(),
        authorized_at: state.tick(),
        before: source.remaining_mass(),
    });
    Ok((
        agreement,
        DenSupplyTerms {
            commodity: source.commodity(),
            mass: source.remaining_mass(),
            next_meal: agreement.expires_at().ok_or("No remaining meal cycle.")?,
        },
    ))
}

/// Preview a specific replacement without granting access or consuming food.
pub fn assess_den_supply(
    registries: &Registries,
    state: &AppState,
) -> Result<DenSupplyTerms, &'static str> {
    plan_supply(registries, state).map(|(_, terms)| terms)
}

/// Replace future meal authorization, not the historical payment or duty.
pub fn authorize_den_supply(
    registries: &Registries,
    state: &mut AppState,
) -> Result<DenSupplyTerms, &'static str> {
    let (agreement, terms) = plan_supply(registries, state)?;
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .expect("planned colony")
        .den_passage = Some(agreement);
    Ok(terms)
}

pub(super) fn validate_supply(
    registries: &Registries,
    state: &AppState,
    colony: &KoboldColony,
    agreement: DenPassage,
) -> Result<(), &'static str> {
    let Some(supply) = agreement.supply else {
        return Ok(());
    };
    let invalid = "kobold provision lacks a possible authorized supply";
    let record = state.surface().get(supply.source).ok_or(invalid)?;
    if supply.authorized_at < SimulationTick::new(FIRST_SCOUT_TICK + SCOUT_MEAL_INTERVAL_TICKS)
        || supply.authorized_at > state.tick()
        || (supply.source != agreement.source && supply.authorized_at < agreement.accepted_at)
        || record.created_at() > supply.authorized_at
        || record.position() != colony.route[0]
        || record.kind() != SurfaceResourceKind::Drop
        || record.automatic_pickup_delay_started_at().is_none()
        || registries.survival().get_food(record.commodity()).is_none()
        || supply.before < SCOUT_MEAL_MASS
        || supply.before > record.initial_mass()
        || record.remaining_mass() > supply.before
    {
        return Err(invalid);
    }
    Ok(())
}

/// A cycle ends at the actual existing scout meal deadline, not a new clock.
pub(super) fn renewal_at(accepted: SimulationTick) -> Option<SimulationTick> {
    let elapsed = accepted.value().checked_sub(FIRST_SCOUT_TICK)?;
    let next = (elapsed / SCOUT_MEAL_INTERVAL_TICKS)
        .checked_add(1)?
        .checked_mul(SCOUT_MEAL_INTERVAL_TICKS)?
        .checked_add(FIRST_SCOUT_TICK)?;
    Some(SimulationTick::new(next))
}

fn plan(
    registries: &Registries,
    state: &AppState,
) -> Result<(DenPassage, DenPassageTerms), &'static str> {
    let (mut agreement, mut terms) = plan_den_passage(registries, state)?;
    let colony = state.kobold_state().colony.as_ref().expect("planned den");
    if !eligible_for_care(registries, state, colony) {
        return Err("The den must have safe footing and no bright deterrent light.");
    }
    if agreement
        .before
        .checked_sub(agreement.paid)
        .is_none_or(|left| left < SCOUT_MEAL_MASS)
    {
        return Err("Leave enough in the chosen food parcel for at least one later 20 g meal.");
    }
    agreement.supply = Some(SupplyAuthorization {
        source: agreement.source,
        authorized_at: agreement.accepted_at,
        before: agreement.before,
    });
    terms.provisioned = true;
    terms.expires_at = agreement
        .expires_at()
        .ok_or("Cannot schedule the next meal.")?;
    Ok((agreement, terms))
}

pub fn assess_den_provision_offer(
    registries: &Registries,
    state: &AppState,
) -> Result<DenPassageTerms, &'static str> {
    plan(registries, state).map(|(_, terms)| terms)
}

pub fn offer_den_provision(
    registries: &Registries,
    state: &mut AppState,
) -> Result<DenPassageTerms, &'static str> {
    let (agreement, terms) = plan(registries, state)?;
    accept_den_agreement(registries, state, agreement, terms)
}

/// A task is an explicit local request, not an order to an owned actor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenDuty {
    Haul,
    Forage,
}

fn plan_duty(
    registries: &Registries,
    state: &AppState,
    duty: DenDuty,
) -> Result<(DenPassage, DenPassageTerms), &'static str> {
    let colony = state
        .kobold_state()
        .colony
        .as_ref()
        .ok_or("No visible den residents.")?;
    if !visible_den(registries, state, colony) {
        return Err("Both den residents must be present and mutually visible.");
    }
    super::check_peaceful_offer(registries, state, colony)?;
    let mut agreement = colony
        .den_passage
        .filter(|agreement| agreement.provisioned())
        .ok_or("No active renewable provision agreement.")?;
    if agreement.haul.is_some() || agreement.forage.is_some() {
        return Err("This meal cycle already paid for a task. Wait for the next real meal.");
    }
    let deadline = agreement
        .work_deadline(colony)
        .ok_or("No remaining meal cycle.")?;
    if colony
        .next_step_at
        .checked_add_span(TickSpan::new(SCOUT_STEP_TICKS))
        .is_none_or(|return_at| return_at >= deadline)
    {
        return Err("The scout needs to eat or drink before another task can finish.");
    }
    let mut terms =
        super::available_den_passage(registries, state).ok_or("No visible agreement.")?;
    match duty {
        DenDuty::Haul => {
            let haul = super::haul::plan_haul(registries, state, colony)?;
            terms.haul = haul.terms(state, colony);
            agreement.haul = Some(haul);
        }
        DenDuty::Forage => {
            let forage = super::forage::plan_forage(registries, state, colony)?;
            terms.forage = forage.terms(state, colony);
            agreement.forage = Some(forage);
        }
    }
    Ok((agreement, terms))
}

pub fn assess_den_duty(
    registries: &Registries,
    state: &AppState,
    duty: DenDuty,
) -> Result<DenPassageTerms, &'static str> {
    plan_duty(registries, state, duty).map(|(_, terms)| terms)
}

pub fn request_den_duty(
    registries: &Registries,
    state: &mut AppState,
    duty: DenDuty,
) -> Result<DenPassageTerms, &'static str> {
    let (agreement, terms) = plan_duty(registries, state, duty)?;
    state
        .kobold_state_mut()
        .colony
        .as_mut()
        .expect("planned colony")
        .den_passage = Some(agreement);
    Ok(terms)
}

fn eligible_for_care(registries: &Registries, state: &AppState, colony: &KoboldColony) -> bool {
    colony.scout_step == 0
        && colony.watch_deployed_at.is_none()
        && living_player_observer(state).is_some()
        && opening_resident_can_depart(registries, state, colony.route[0])
        && assess_local_illumination(registries, state, colony.route[0]).level()
            < SCOUT_DETERRENT_LIGHT_LEVEL
}

fn payment_before(
    registries: &Registries,
    state: &AppState,
    source: SurfaceResourceId,
    den: VoxelCoord,
    at: SimulationTick,
) -> Option<Mass> {
    let source = state.surface().get(source)?;
    (source.position() == den
        && source.remaining_mass() >= SCOUT_MEAL_MASS
        && source.temperature() <= SCOUT_SAFE_SCAVENGE_TEMPERATURE
        && !resource_reserved_for_player_gathering(state, source.id())
        && matches!(
            assess_surface_food_freshness(registries, source, at),
            Some(FoodFreshness::Fresh { .. })
        ))
    .then_some(source.remaining_mass())
}

/// Advance actual care before optional labor. Failed supply ends cooperation
/// and returns control to the normal resident needs and patrol owner.
pub(super) fn maintain(
    registries: &Registries,
    state: &mut AppState,
    agreement: DenPassage,
    at: SimulationTick,
) -> Result<Option<DenWorkReceipt>, ()> {
    let colony = state.kobold_state().colony.as_ref().ok_or(())?;
    let meal_due = at >= colony.next_meal_at;
    let drink_due = at >= colony.next_drink_at;
    if !meal_due && !drink_due {
        return Ok(None);
    }
    if !eligible_for_care(registries, state, colony) {
        return Err(());
    }
    let den = colony.route[0];
    let supply = agreement.supply.ok_or(())?;
    let before = if meal_due {
        Some(payment_before(registries, state, supply.source, den, at).ok_or(())?)
    } else {
        None
    };
    let needed = SCOUT_DRINK_VOLUME
        .checked_sub(colony.partial_drink)
        .ok_or(())?;
    let water = if drink_due {
        if usable_water_at(registries, state, den).is_none_or(|(_, available)| available < needed) {
            return Err(());
        }
        Some(drink_on_scout_visit(registries, state, den, at).ok_or(())?)
    } else {
        None
    };
    let food = if let Some(before) = before {
        let next_meal = at
            .checked_add_span(TickSpan::new(SCOUT_MEAL_INTERVAL_TICKS))
            .ok_or(())?;
        let result = consume_den_meal_from(
            registries,
            state,
            den,
            at,
            SCOUT_MEAL_MASS,
            SCOUT_MEAL_MASS,
            Some(supply.source),
        )
        .ok_or(())?;
        let colony = state.kobold_state_mut().colony.as_mut().unwrap();
        colony.next_meal_at = next_meal;
        colony.hungry = false;
        colony.partial_meal = Mass::ZERO;
        colony.den_passage = Some(DenPassage {
            accepted_at: at,
            source: supply.source,
            before,
            paid: SCOUT_MEAL_MASS,
            haul: None,
            forage: None,
            ..agreement
        });
        Some(result)
    } else {
        None
    };
    Ok(Some(DenWorkReceipt::Provision {
        position: den,
        food,
        water,
    }))
}
