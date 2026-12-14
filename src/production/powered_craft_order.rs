//! Bounded powered fabrication through canonical exact-batch admission.

use super::ProcessOutputStreamId;
use crate::core::{quantity::Mass, state::AppState};
use crate::crafting::{PoweredCraftRequest, validate_start_powered_craft_internal};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::registry::Registries;

use super::local_order::{MAX_ORDER_BATCHES, OrderProgress, bounded_count, local_stationary_route};
use super::single_feed_order::{
    PreparedBatch, SingleFeedOrder, prepare_feed, resume_feed, validate_loaded_single_feed_order,
};
use super::{
    LocalOrderError, OrderAdmission, ProcessId, ProductionJobId, ProductionValidationError,
    ValidatedStartProcess,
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
        admission: OrderAdmission,
    ) -> Result<ValidatedStartProcess, LocalOrderError> {
        let request = PoweredCraftRequest::from_order_stack(
            state,
            self.process,
            self.stack,
            self.mass,
            self.equipment,
            self.energy,
            admission,
        )
        .map_err(LocalOrderError::Craft)?;
        validate_start_powered_craft_internal(
            registries,
            state,
            request,
            self.destination,
            self.waste,
            admission,
        )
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
        .local_orders
        .powered_craft
        .check_assign(state, request.equipment)
        .is_err()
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
    state
        .production()
        .local_orders
        .powered_craft
        .check_assign(state, request.equipment)?;
    let mut order = SingleFeedOrder {
        process: request.process,
        source: request.stack.stockpile(),
        equipment: request.equipment,
        energy_store: request.energy,
        primary: request.destination,
        secondary: request.waste,
        batch_mass: request.mass,
        progress: OrderProgress::new(
            count,
            ProductionJobId::new(state.production().next_job_id()),
        ),
        feed: None,
    };
    let feed = prepare_feed(&order, state, request.stack, OrderAdmission::Player)?;
    let start = request.validate(registries, state, OrderAdmission::Player)?;
    let id = PreparedBatch { start, feed }.commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .powered_craft
        .assign(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
    admission: OrderAdmission,
) -> Result<PreparedBatch, LocalOrderError> {
    let stack = resume_feed(registries, state, order, admission)?;
    let feed = prepare_feed(order, state, &stack, admission)?;
    let start = PoweredCraftOrderRequest {
        process: order.process,
        stack: &stack,
        mass: order.batch_mass,
        equipment: order.equipment,
        energy: order.energy_store,
        destination: order.primary,
        waste: order.secondary,
    }
    .validate(registries, state, admission)?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_powered_craft_order(
    registries: &Registries,
    state: &AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let order = state.production().powered_craft_order(order_id)?;
    prepare_resume(registries, state, order, OrderAdmission::Player).map(|_| ())
}

pub fn resume_powered_craft_order(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    resume(registries, state, order_id, false)
}

pub(super) fn resume_powered_craft_order_automatic(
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
    let mut order = state.production().powered_craft_order(order_id)?.clone();
    let admission = if automatic {
        OrderAdmission::automatic(registries, state, &order)
    } else {
        OrderAdmission::Player
    };
    let id = prepare_resume(registries, state, &order, admission)?.commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .powered_craft
        .replace(order);
    Ok(id)
}

pub fn cancel_powered_craft_order(
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    state
        .production_state_mut()
        .local_orders
        .powered_craft
        .remove(order_id)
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
