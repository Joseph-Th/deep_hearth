//! Durable bounded reaction intent. All physical batches use normal player admission.

use serde::{Deserialize, Serialize};

use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, RetainedMaterialStack, StockpileId};
use crate::ore_processing::{PlayerReactionError, PlayerReactionRequest, validate_order_reaction};
use crate::registry::Registries;

use super::{
    LocalOrderError, OrderAdmission, ProcessId, ProcessOutputStreamId, ProductionJobId,
    ProductionValidationError, ValidatedStartProcess,
    local_order::{
        MAX_ORDER_BATCHES, OrderProgress, bounded_count, historical_route_is_valid,
        local_stationary_route, required_mass,
    },
};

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
    pub(super) progress: OrderProgress,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    feed: Option<[RetainedMaterialStack; 2]>,
}

impl ReactionOrder {
    pub const fn id(&self) -> ProductionJobId {
        self.progress.id
    }
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

    pub const fn process(&self) -> ProcessId {
        self.process
    }
    pub const fn total(&self) -> u8 {
        self.progress.total
    }
    pub const fn completed(&self) -> u8 {
        self.progress.completed
    }
    pub const fn active_job(&self) -> Option<ProductionJobId> {
        self.progress.active
    }
    pub const fn is_finished(&self) -> bool {
        self.progress.is_finished()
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
        self.progress.unstarted()
    }
}

impl super::local_order::OrderRecord for ReactionOrder {
    fn progress(&self) -> &OrderProgress {
        &self.progress
    }
    fn progress_mut(&mut self) -> &mut OrderProgress {
        &mut self.progress
    }
    fn equipment(&self) -> EquipmentId {
        self.equipment
    }
    fn energy_store(&self) -> EnergyStoreId {
        self.energy_store
    }
    fn process(&self) -> ProcessId {
        self.process
    }
    fn local_route(&self, state: &AppState) -> bool {
        ReactionOrder::local_route(self, state)
    }
    fn stationary_piles(&self) -> [StockpileId; 3] {
        [self.source, self.primary, self.residue]
    }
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
        .local_orders
        .reaction
        .check_assign(state, request.equipment)
        .is_err()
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
    bounded_count(request.ore.mass(), charge.ore_mass).min(bounded_count(
        request.reductant.mass(),
        charge.reductant_mass,
    ))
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
    ) -> Result<ProductionJobId, LocalOrderError> {
        let id = self.start.commit(state).map_err(LocalOrderError::Commit)?;
        order.progress.active = Some(id);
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
    admission: OrderAdmission,
) -> Result<PreparedCharge, LocalOrderError> {
    use LocalOrderError as E;
    if !admission.is_stationary() && !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    if !admission.is_stationary() && state.logistics().has_pending_direct_action() {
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
        validate_order_reaction(registries, state, order.request(ore, reductant), admission)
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
) -> Result<ProductionJobId, LocalOrderError> {
    use LocalOrderError as E;
    if !(1..=MAX_ORDER_BATCHES).contains(&count) {
        return Err(E::InvalidCount);
    }
    state
        .production()
        .local_orders
        .reaction
        .check_assign(state, request.equipment)?;
    let mut order = ReactionOrder {
        process: request.process,
        source: request.ore.stockpile(),
        equipment: request.equipment,
        energy_store: request.energy_store,
        primary: request.primary_destination,
        residue: request.residue_destination,
        progress: OrderProgress::new(
            count,
            ProductionJobId::new(state.production().next_job_id()),
        ),
        feed: None,
    };
    let id = prepare_next(
        registries,
        state,
        &order,
        request.ore,
        request.reductant,
        OrderAdmission::Player,
    )?
    .commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .reaction
        .assign(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &ReactionOrder,
    admission: OrderAdmission,
) -> Result<PreparedCharge, LocalOrderError> {
    use LocalOrderError as E;
    super::production_handoff::recurring::check_upstream_gate(state, order.id())?;
    if order.is_finished() {
        return Err(E::Finished);
    }
    if order.active_job().is_some() {
        return Err(E::Running);
    }
    if !admission.is_stationary() && !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    let [ore, reductant] = order
        .feed
        .as_ref()
        .expect("waiting order retains exact feed");
    let ore = ore.reobserve(registries, state).map_err(E::Stack)?;
    let reductant = reductant.reobserve(registries, state).map_err(E::Stack)?;
    let next = prepare_next(registries, state, order, &ore, &reductant, admission)?;
    super::production_handoff::recurring::check_rearm(state, order.id(), next.start.planned_job())?;
    Ok(next)
}

/// Read-only current resumption blocker for both adapters. Rechecked on action.
pub fn validate_resume_reaction_order(
    registries: &Registries,
    state: &AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let order = state.production().reaction_order(order_id)?;
    prepare_resume(registries, state, order, OrderAdmission::Player).map(|_| ())
}

/// Reobserve only the originally authorized remaining feed. New or merged
/// cohorts require cancel and reassignment, not a name-based substitution.
pub fn resume_reaction_order(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    resume(registries, state, order_id, false)
}

pub(super) fn resume_reaction_order_automatic(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    resume(registries, state, order_id, true)
}

fn resume(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
    automatic: bool,
) -> Result<ProductionJobId, LocalOrderError> {
    let mut order = state.production().reaction_order(order_id)?.clone();
    let admission = if automatic {
        OrderAdmission::automatic(registries, state, &order)
    } else {
        OrderAdmission::Player
    };
    let id = prepare_resume(registries, state, &order, admission)?.commit(state, &mut order)?;
    let order_id = order.id();
    state
        .production_state_mut()
        .local_orders
        .reaction
        .replace(order);
    super::production_handoff::recurring::rearm(state, order_id, id);
    Ok(id)
}

/// Cancel only future intent. An admitted charge retains its existing
/// reservations and finishes or suspends through the production lifecycle.
pub fn cancel_reaction_order(
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let id = state.production().reaction_order(order_id)?.id();
    state
        .production_state_mut()
        .local_orders
        .reaction
        .remove(Some(id))?;
    super::production_handoff::recurring::detach(state, id);
    Ok(())
}

/// Validate the order's bounded intent separately from the active job's
/// already-validated physical contracts. Historical feed and route references
/// may be unavailable; admission always reobserves and revalidates them.
pub(super) fn validate_loaded_reaction_order(
    registries: &Registries,
    state: &AppState,
    order: &ReactionOrder,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidReactionOrder;
    let charge = registries
        .ore_processing()
        .get_chemical_reaction(order.process)
        .ok_or_else(|| invalid.clone())?
        .charge();
    if !order.progress.valid()
        || !historical_route_is_valid(
            state,
            [order.source, order.primary, order.residue],
            order.equipment,
            order.energy_store,
        )
    {
        return Err(invalid);
    }
    if let Some(id) = order.active_job() {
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
        (Some([ore, reductant]), 1..=MAX_ORDER_BATCHES)
            if ore.stockpile() == order.source
                && reductant.stockpile() == order.source
                && ore.commodity() == charge.ore
                && charge.matches_reductant(reductant.commodity())
                && ore.is_pure()
                && reductant.is_pure()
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
