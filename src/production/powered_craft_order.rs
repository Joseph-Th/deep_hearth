//! Bounded powered fabrication through canonical exact-batch admission.

use super::ProcessOutputStreamId;
use crate::core::{quantity::Mass, state::AppState};
use crate::crafting::{
    PoweredCraftRequest, validate_start_powered_craft,
    validate_start_powered_craft_with_residue_destination,
};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::registry::Registries;

use super::local_order::{MAX_ORDER_BATCHES, OrderProgress, bounded_count, local_stationary_route};
use super::single_feed_order::{
    PreparedBatch, SingleFeedOrder, prepare_feed, resume_feed, validate_loaded_single_feed_order,
};
use super::{
    LocalOrderError, ProcessId, ProductionJobId, ProductionValidationError, ValidatedStartProcess,
};

#[derive(Clone, Copy)]
pub struct PoweredCraftOrderRequest<'a> {
    pub process: ProcessId,
    pub stack: &'a MaterialStackProjection,
    pub mass: Mass,
    pub equipment: EquipmentId,
    pub energy: EnergyStoreId,
    pub destination: StockpileId,
    pub waste: Option<StockpileId>,
}

impl PoweredCraftOrderRequest<'_> {
    fn validate(
        self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<ValidatedStartProcess, LocalOrderError> {
        let request = PoweredCraftRequest::from_player_stack(
            state,
            self.process,
            self.stack,
            self.mass,
            self.equipment,
            self.energy,
        )
        .map_err(LocalOrderError::Craft)?;
        match self.waste {
            Some(waste) => validate_start_powered_craft_with_residue_destination(
                registries,
                state,
                request,
                self.destination,
                waste,
            ),
            None => validate_start_powered_craft(registries, state, request, self.destination),
        }
        .map_err(LocalOrderError::Craft)
    }
}

/// Feed-only bound for a stationary route; each batch still requires actual
/// recipe, equipment, capacity, and energy admission.
pub fn powered_craft_order_feed_limit(
    state: &AppState,
    request: PoweredCraftOrderRequest<'_>,
) -> u8 {
    if state
        .production()
        .powered_craft_order()
        .is_some_and(|order| !order.is_finished())
        || !local_stationary_route(
            state,
            [
                request.stack.stockpile(),
                request.destination,
                request.waste.unwrap_or(request.destination),
            ],
        )
    {
        return 0;
    }
    bounded_count(request.stack.mass(), request.mass)
}

pub fn start_powered_craft_order(
    registries: &Registries,
    state: &mut AppState,
    request: PoweredCraftOrderRequest<'_>,
    count: u8,
) -> Result<ProductionJobId, LocalOrderError> {
    use LocalOrderError as E;
    if !(1..=MAX_ORDER_BATCHES).contains(&count) {
        return Err(E::InvalidCount);
    }
    if state
        .production()
        .powered_craft_order()
        .is_some_and(|order| !order.is_finished())
    {
        return Err(E::AlreadyAssigned);
    }
    let mut order = SingleFeedOrder {
        process: request.process,
        source: request.stack.stockpile(),
        equipment: request.equipment,
        energy_store: request.energy,
        primary: request.destination,
        secondary: request.waste,
        batch_mass: request.mass,
        progress: OrderProgress::new(count),
        feed: None,
    };
    let feed = prepare_feed(&order, state, request.stack)?;
    let start = request.validate(registries, state)?;
    let id = PreparedBatch { start, feed }.commit(state, &mut order)?;
    state.production_state_mut().local_orders.powered_craft = Some(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
) -> Result<PreparedBatch, LocalOrderError> {
    let stack = resume_feed(registries, state, order)?;
    let feed = prepare_feed(order, state, &stack)?;
    let start = PoweredCraftOrderRequest {
        process: order.process,
        stack: &stack,
        mass: order.batch_mass,
        equipment: order.equipment,
        energy: order.energy_store,
        destination: order.primary,
        waste: order.secondary,
    }
    .validate(registries, state)?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_powered_craft_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), LocalOrderError> {
    let order = state
        .production()
        .powered_craft_order()
        .ok_or(LocalOrderError::NoOrder)?;
    prepare_resume(registries, state, order).map(|_| ())
}

pub fn resume_powered_craft_order(
    registries: &Registries,
    state: &mut AppState,
) -> Result<ProductionJobId, LocalOrderError> {
    let mut order = state
        .production()
        .powered_craft_order()
        .ok_or(LocalOrderError::NoOrder)?
        .clone();
    let id = prepare_resume(registries, state, &order)?.commit(state, &mut order)?;
    state.production_state_mut().local_orders.powered_craft = Some(order);
    Ok(id)
}

pub fn cancel_powered_craft_order(state: &mut AppState) -> bool {
    if state.production().powered_craft_order().is_none() {
        return false;
    }
    state.production_state_mut().local_orders.powered_craft = None;
    true
}

pub(super) fn validate_loaded_powered_craft_order(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidPoweredCraftOrder;
    let variant = registries
        .crafting()
        .get_powered(order.process)
        .ok_or_else(|| invalid.clone())?;
    let recipe = registries
        .crafting()
        .get_manual(variant.transform())
        .expect("authored transform");
    let unit = recipe.input_mass().milligrams();
    if unit == 0 || order.batch_mass.milligrams() % unit != 0 {
        return Err(invalid);
    }
    let residual = |output: &crate::crafting::ManualCraftOutput| {
        registries
            .materials()
            .is_residual_commodity(output.commodity())
    };
    let split = recipe.outputs().iter().any(residual)
        && recipe.outputs().iter().any(|output| !residual(output));
    if order.secondary.is_some() && !split {
        return Err(invalid);
    }
    // Combined craft resolution has no residue stream. A retained split
    // cannot be introduced or removed by editing the active order alone.
    if let Some(job) = order
        .active_job()
        .and_then(|id| state.production().get_job(id))
    {
        let routed_residue = job
            .output_streams()
            .iter()
            .any(|stream| stream.id() == ProcessOutputStreamId::RESIDUE);
        if routed_residue != order.secondary.is_some() {
            return Err(invalid);
        }
    }
    validate_loaded_single_feed_order(
        registries,
        state,
        order,
        split.then_some(ProcessOutputStreamId::RESIDUE),
        |key| key == recipe.input(),
        invalid,
    )
}
