//! Durable bounded reaction intent. All physical batches use normal player admission.

use std::error::Error;
use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{
    MaterialStackProjection, MaterialStackProjectionError, RetainedMaterialStack, StockpileId,
};
use crate::ore_processing::{
    PlayerReactionError, PlayerReactionRequest, validate_start_player_reaction,
};
use crate::registry::Registries;

use super::{
    ProcessCompletion, ProcessId, ProcessOutputStreamId, ProductionJobId,
    ProductionValidationError, StartProcessCommitError, ValidatedStartProcess,
};

const MAX_REACTION_CHARGES: u8 = 32;

/// An order records intent and progress, never additional matter or energy
/// custody. Only its active production job owns resources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReactionOrder {
    process: ProcessId,
    source: StockpileId,
    equipment: EquipmentId,
    energy_store: EnergyStoreId,
    primary: StockpileId,
    residue: StockpileId,
    total: u8,
    completed: u8,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    active: Option<ProductionJobId>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    feed: Option<[RetainedMaterialStack; 2]>,
}

impl ReactionOrder {
    pub const fn process(&self) -> ProcessId {
        self.process
    }
    pub const fn total(&self) -> u8 {
        self.total
    }
    pub const fn completed(&self) -> u8 {
        self.completed
    }
    pub const fn active_job(&self) -> Option<ProductionJobId> {
        self.active
    }
    pub const fn is_finished(&self) -> bool {
        self.completed == self.total
    }
    pub const fn source(&self) -> StockpileId {
        self.source
    }

    fn request<'a>(
        &self,
        ore: &'a MaterialStackProjection,
        reductant: &'a MaterialStackProjection,
    ) -> PlayerReactionRequest<'a> {
        PlayerReactionRequest {
            process: self.process,
            ore,
            reductant,
            equipment: self.equipment,
            energy_store: self.energy_store,
            primary_destination: self.primary,
            residue_destination: self.residue,
        }
    }

    fn local_route(&self, state: &AppState) -> bool {
        local_stationary_route(state, [self.source, self.primary, self.residue])
    }

    fn unstarted(&self) -> u8 {
        self.total - self.completed - u8::from(self.active.is_some())
    }
}

impl super::ProductionState {
    /// The player's single assigned reaction order, including completed progress.
    pub fn reaction_order(&self) -> Option<&ReactionOrder> {
        self.reaction_order.as_ref()
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ReactionOrderError {
    InvalidCount,
    AlreadyAssigned,
    NoOrder,
    Running,
    Finished,
    LocalStationaryRouteRequired,
    PendingInteraction,
    InsufficientSelectedFeed,
    Stack(MaterialStackProjectionError),
    Reaction(PlayerReactionError),
    Commit(StartProcessCommitError),
}

impl Display for ReactionOrderError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCount => f.write_str("reaction order count must be 1-32"),
            Self::AlreadyAssigned => f.write_str("another reaction order is assigned; finish or cancel it"),
            Self::NoOrder => f.write_str("no reaction order is assigned"),
            Self::Running => f.write_str("the current charge is still active"),
            Self::Finished => f.write_str("the reaction order is complete"),
            Self::LocalStationaryRouteRequired => f.write_str("reaction orders require the original stationary source and both destinations at your location"),
            Self::PendingInteraction => f.write_str("finish the queued interaction before admitting another charge"),
            Self::InsufficientSelectedFeed => f.write_str("selected feed must cover the entire bounded order"),
            Self::Stack(error) => Display::fmt(error, f),
            Self::Reaction(error) => Display::fmt(error, f),
            Self::Commit(error) => Display::fmt(error, f),
        }
    }
}

impl Error for ReactionOrderError {}

fn local_stationary_route(state: &AppState, piles: [StockpileId; 3]) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    piles.into_iter().all(|pile| {
        state.logistics().stationary_stockpile_position(pile) == Some(player.position())
    })
}

/// Upper bound from selected feed and assignment eligibility only. A nonzero
/// count is not authorization: the first and every later charge must still
/// pass ordinary reaction admission against current power, wear and capacity.
pub fn reaction_order_feed_limit(
    registries: &Registries,
    state: &AppState,
    request: PlayerReactionRequest<'_>,
) -> u8 {
    if state
        .production()
        .reaction_order()
        .is_some_and(|order| !order.is_finished())
        || request.ore.stockpile() != request.reductant.stockpile()
        || !local_stationary_route(
            state,
            [
                request.ore.stockpile(),
                request.primary_destination,
                request.residue_destination,
            ],
        )
    {
        return 0;
    }
    let Some(definition) = registries
        .ore_processing()
        .get_chemical_reaction(request.process)
    else {
        return 0;
    };
    let charge = definition.charge();
    let ore = request.ore.mass().milligrams() / charge.ore_mass.milligrams();
    let reductant = request.reductant.mass().milligrams() / charge.reductant_mass.milligrams();
    u8::try_from(ore.min(reductant).min(u64::from(MAX_REACTION_CHARGES)))
        .expect("bounded order count fits u8")
}

fn required_mass(per_charge: Mass, count: u8) -> Option<Mass> {
    per_charge
        .milligrams()
        .checked_mul(u64::from(count))
        .map(Mass::from_milligrams)
}

struct PreparedCharge {
    start: ValidatedStartProcess,
    feed: Option<[RetainedMaterialStack; 2]>,
}

impl PreparedCharge {
    fn commit(
        self,
        state: &mut AppState,
        order: &mut ReactionOrder,
    ) -> Result<ProductionJobId, ReactionOrderError> {
        let id = self
            .start
            .commit(state)
            .map_err(ReactionOrderError::Commit)?;
        order.active = Some(id);
        order.feed = self.feed;
        Ok(id)
    }
}

/// Decide one real charge and retain only its expected exact feed remainder.
fn prepare_next(
    registries: &Registries,
    state: &AppState,
    order: &ReactionOrder,
    ore: &MaterialStackProjection,
    reductant: &MaterialStackProjection,
) -> Result<PreparedCharge, ReactionOrderError> {
    use ReactionOrderError as E;
    if !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    if state.logistics().has_pending_direct_action() {
        return Err(E::PendingInteraction);
    }
    let charge = registries
        .ore_processing()
        .get_chemical_reaction(order.process)
        .ok_or(E::Reaction(PlayerReactionError::UnknownProcess))?
        .charge();
    let count = order.unstarted();
    if !required_mass(charge.ore_mass, count).is_some_and(|mass| ore.mass() >= mass)
        || !required_mass(charge.reductant_mass, count).is_some_and(|mass| reductant.mass() >= mass)
    {
        return Err(E::InsufficientSelectedFeed);
    }
    let (_, start) =
        validate_start_player_reaction(registries, state, order.request(ore, reductant))
            .map_err(E::Reaction)?;
    let feed = if count > 1 {
        let ore = ore
            .retained_remainder(charge.ore_mass)
            .map_err(E::Stack)?
            .ok_or(E::InsufficientSelectedFeed)?;
        let reductant = reductant
            .retained_remainder(charge.reductant_mass)
            .map_err(E::Stack)?
            .ok_or(E::InsufficientSelectedFeed)?;
        Some([ore, reductant])
    } else {
        None
    };
    Ok(PreparedCharge { start, feed })
}

/// Assign a bounded order, starting its first charge through the ordinary
/// validator. Failed admission does not install an order or spend resources.
pub fn start_reaction_order(
    registries: &Registries,
    state: &mut AppState,
    request: PlayerReactionRequest<'_>,
    count: u8,
) -> Result<ProductionJobId, ReactionOrderError> {
    use ReactionOrderError as E;
    if !(1..=MAX_REACTION_CHARGES).contains(&count) {
        return Err(E::InvalidCount);
    }
    if state
        .production()
        .reaction_order()
        .is_some_and(|order| !order.is_finished())
    {
        return Err(E::AlreadyAssigned);
    }
    let mut order = ReactionOrder {
        process: request.process,
        source: request.ore.stockpile(),
        equipment: request.equipment,
        energy_store: request.energy_store,
        primary: request.primary_destination,
        residue: request.residue_destination,
        total: count,
        completed: 0,
        active: None,
        feed: None,
    };
    let id = prepare_next(registries, state, &order, request.ore, request.reductant)?
        .commit(state, &mut order)?;
    state.production_state_mut().reaction_order = Some(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &ReactionOrder,
) -> Result<PreparedCharge, ReactionOrderError> {
    use ReactionOrderError as E;
    if order.is_finished() {
        return Err(E::Finished);
    }
    if order.active.is_some() {
        return Err(E::Running);
    }
    if !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    let [ore, reductant] = order
        .feed
        .as_ref()
        .expect("waiting order retains exact feed");
    let ore = ore.reobserve(registries, state).map_err(E::Stack)?;
    let reductant = reductant.reobserve(registries, state).map_err(E::Stack)?;
    prepare_next(registries, state, order, &ore, &reductant)
}

/// Read-only current resumption blocker for both adapters. Rechecked on action.
pub fn validate_resume_reaction_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), ReactionOrderError> {
    let order = state
        .production()
        .reaction_order()
        .ok_or(ReactionOrderError::NoOrder)?;
    prepare_resume(registries, state, order).map(|_| ())
}

/// Reobserve only the originally authorized remaining feed. New or merged
/// cohorts require cancel and reassignment, not a name-based substitution.
pub fn resume_reaction_order(
    registries: &Registries,
    state: &mut AppState,
) -> Result<ProductionJobId, ReactionOrderError> {
    let mut order = state
        .production()
        .reaction_order()
        .ok_or(ReactionOrderError::NoOrder)?
        .clone();
    let id = prepare_resume(registries, state, &order)?.commit(state, &mut order)?;
    state.production_state_mut().reaction_order = Some(order);
    Ok(id)
}

/// Cancel only future intent. An admitted charge retains its existing
/// reservations and finishes or suspends through the production lifecycle.
pub fn cancel_reaction_order(state: &mut AppState) -> bool {
    state.production_state_mut().reaction_order.take().is_some()
}

/// A completion receipt, not elapsed time or disappearance of a job, advances
/// the order. Make one optional next admission; a rejection waits for explicit
/// resume. No tick retries, replacement feed, remote labor, or free energy.
pub(crate) fn continue_reaction_order(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
) {
    let Some(order) = state.production_state_mut().reaction_order.as_mut() else {
        return;
    };
    let Some(active) = order.active else {
        return;
    };
    if !completions.iter().any(|receipt| receipt.job() == active) {
        return;
    }
    order.active = None;
    order.completed += 1;
    if !order.is_finished() {
        let _ = resume_reaction_order(registries, state);
    }
}

/// Validate the order's bounded intent separately from the active job's
/// already-validated physical contracts. Historical feed and route references
/// may be unavailable; admission always reobserves and revalidates them.
pub(crate) fn validate_loaded_reaction_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), ProductionValidationError> {
    let Some(order) = state.production().reaction_order() else {
        return Ok(());
    };
    let invalid = ProductionValidationError::InvalidReactionOrder;
    let charge = registries
        .ore_processing()
        .get_chemical_reaction(order.process)
        .ok_or_else(|| invalid.clone())?
        .charge();
    if !(1..=MAX_REACTION_CHARGES).contains(&order.total)
        || order.completed > order.total
        || (order.active.is_some() && order.is_finished())
        || [order.source, order.primary, order.residue]
            .iter()
            .any(|id| id.value() == 0)
        || order.energy_store.value() == 0
        || order.equipment.value() == 0
    {
        return Err(invalid);
    }
    if let Some(id) = order.active {
        let job = state
            .production()
            .get_job(id)
            .ok_or_else(|| invalid.clone())?;
        if job.process() != order.process
            || job.source() != order.source
            || job.equipment_provider().map(|trace| trace.equipment()) != Some(order.equipment)
            || job.consumed_energy().map(|trace| trace.source()) != Some(order.energy_store)
            || job
                .get_output_stream(ProcessOutputStreamId::PRIMARY)
                .map(|stream| stream.destination())
                != Some(order.primary)
            || job
                .get_output_stream(ProcessOutputStreamId::RESIDUE)
                .map(|stream| stream.destination())
                != Some(order.residue)
        {
            return Err(invalid);
        }
    }
    let count = order.unstarted();
    match (&order.feed, count) {
        (None, 0) => Ok(()),
        (Some([ore, reductant]), 1..=MAX_REACTION_CHARGES)
            if ore.stockpile() == order.source
                && reductant.stockpile() == order.source
                && ore.commodity() == charge.ore
                && charge.matches_reductant(reductant.commodity())
                && ore.valid_reference(registries, state)
                && reductant.valid_reference(registries, state)
                && ore
                    .mass()
                    .zip(required_mass(charge.ore_mass, count))
                    .is_some_and(|(have, need)| have >= need)
                && reductant
                    .mass()
                    .zip(required_mass(charge.reductant_mass, count))
                    .is_some_and(|(have, need)| have >= need) =>
        {
            Ok(())
        }
        _ => Err(invalid),
    }
}
