//! Bounded authored thermal work through the canonical single-batch validator.

use crate::core::{quantity::Mass, state::AppState};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::registry::Registries;
use crate::thermal::{player_thermal_recipes, validate_start_player_thermal_batch_from_stack};

use super::local_order::{MAX_ORDER_BATCHES, OrderProgress, bounded_count, local_stationary_route};
use super::single_feed_order::{
    PreparedBatch, SingleFeedOrder, prepare_feed, resume_feed, validate_loaded_single_feed_order,
};
use super::{
    LocalOrderError, ProcessId, ProductionJobId, ProductionValidationError, ValidatedStartProcess,
};

#[derive(Clone, Copy)]
pub struct ThermalOrderRequest<'a> {
    pub process: ProcessId,
    pub stack: &'a MaterialStackProjection,
    pub mass: Mass,
    pub equipment: EquipmentId,
    pub energy: EnergyStoreId,
    pub destination: StockpileId,
}

impl ThermalOrderRequest<'_> {
    fn validate(
        self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<ValidatedStartProcess, LocalOrderError> {
        validate_start_player_thermal_batch_from_stack(
            registries,
            state,
            self.process,
            self.stack,
            self.mass,
            self.equipment,
            self.energy,
            self.destination,
        )
        .map_err(LocalOrderError::Thermal)
    }
}

/// Feed-only bound for a stationary route; each batch still requires actual
/// thermal, equipment, capacity, and energy admission.
pub fn thermal_order_feed_limit(state: &AppState, request: ThermalOrderRequest<'_>) -> u8 {
    if state
        .production()
        .local_orders
        .thermal
        .check_assign(request.equipment)
        .is_err()
        || !local_stationary_route(state, [request.stack.stockpile(), request.destination])
    {
        return 0;
    }
    bounded_count(request.stack.mass(), request.mass)
}

pub fn start_thermal_order(
    registries: &Registries,
    state: &mut AppState,
    request: ThermalOrderRequest<'_>,
    count: u8,
) -> Result<ProductionJobId, LocalOrderError> {
    use LocalOrderError as E;
    if !(1..=MAX_ORDER_BATCHES).contains(&count) {
        return Err(E::InvalidCount);
    }
    state
        .production()
        .local_orders
        .thermal
        .check_assign(request.equipment)?;
    let mut order = SingleFeedOrder {
        process: request.process,
        source: request.stack.stockpile(),
        equipment: request.equipment,
        energy_store: request.energy,
        primary: request.destination,
        secondary: None,
        batch_mass: request.mass,
        progress: OrderProgress::new(
            count,
            ProductionJobId::new(state.production().next_job_id()),
        ),
        feed: None,
    };
    let feed = prepare_feed(&order, state, request.stack)?;
    let start = request.validate(registries, state)?;
    let id = PreparedBatch { start, feed }.commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .thermal
        .assign(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
) -> Result<PreparedBatch, LocalOrderError> {
    let stack = resume_feed(registries, state, order)?;
    let feed = prepare_feed(order, state, &stack)?;
    let start = ThermalOrderRequest {
        process: order.process,
        stack: &stack,
        mass: order.batch_mass,
        equipment: order.equipment,
        energy: order.energy_store,
        destination: order.primary,
    }
    .validate(registries, state)?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_thermal_order(
    registries: &Registries,
    state: &AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let order = state.production().thermal_order(order_id)?;
    prepare_resume(registries, state, order).map(|_| ())
}

pub fn resume_thermal_order(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    let mut order = state.production().thermal_order(order_id)?.clone();
    let id = prepare_resume(registries, state, &order)?.commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .thermal
        .replace(order);
    Ok(id)
}

pub fn cancel_thermal_order(
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    state
        .production_state_mut()
        .local_orders
        .thermal
        .remove(order_id)
}

pub(super) fn validate_loaded_thermal_order(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidThermalOrder;
    let recipe = player_thermal_recipes(registries)
        .into_iter()
        .find(|recipe| recipe.process == order.process)
        .ok_or_else(|| invalid.clone())?;
    validate_loaded_single_feed_order(
        registries,
        state,
        order,
        None,
        |key| recipe.inputs.contains(&key),
        invalid,
    )
}
