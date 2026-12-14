//! Bounded authored thermal work through the canonical single-batch validator.

use crate::core::{quantity::Mass, state::AppState};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::registry::Registries;
use crate::thermal::{PlayerThermalTarget, player_thermal_recipes, validate_order_thermal_batch};

use super::local_order::{MAX_ORDER_BATCHES, OrderProgress, bounded_count, local_stationary_route};
use super::single_feed_order::{
    PreparedBatch, SingleFeedOrder, prepare_feed, resume_feed, validate_loaded_single_feed_order,
};
use super::{
    LocalOrderError, OrderAdmission, ProcessId, ProductionJobId, ProductionValidationError,
    ValidatedStartProcess,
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
        admission: OrderAdmission,
    ) -> Result<ValidatedStartProcess, LocalOrderError> {
        validate_order_thermal_batch(
            registries,
            state,
            PlayerThermalTarget::Authored(self.process),
            self.stack,
            self.mass,
            self.equipment,
            self.energy,
            self.destination,
            admission,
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
        .check_assign(state, request.equipment)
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
        .check_assign(state, request.equipment)?;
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
    let feed = prepare_feed(&order, state, request.stack, OrderAdmission::Player)?;
    let start = request.validate(registries, state, OrderAdmission::Player)?;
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
    admission: OrderAdmission,
) -> Result<PreparedBatch, LocalOrderError> {
    super::production_handoff::recurring::check_upstream_gate(state, order.id())?;
    let stack = resume_feed(registries, state, order, admission)?;
    let feed = prepare_feed(order, state, &stack, admission)?;
    let start = ThermalOrderRequest {
        process: order.process,
        stack: &stack,
        mass: order.batch_mass,
        equipment: order.equipment,
        energy: order.energy_store,
        destination: order.primary,
    }
    .validate(registries, state, admission)?;
    super::production_handoff::recurring::check_rearm(state, order.id(), start.planned_job())?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_thermal_order(
    registries: &Registries,
    state: &AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let order = state.production().thermal_order(order_id)?;
    prepare_resume(registries, state, order, OrderAdmission::Player).map(|_| ())
}

pub fn resume_thermal_order(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    resume(registries, state, order_id, false)
}

pub(super) fn resume_thermal_order_automatic(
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
    let mut order = state.production().thermal_order(order_id)?.clone();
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
        .thermal
        .replace(order);
    super::production_handoff::recurring::rearm(state, order_id, id);
    Ok(id)
}

pub fn cancel_thermal_order(
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let id = state.production().thermal_order(order_id)?.id();
    state
        .production_state_mut()
        .local_orders
        .thermal
        .remove(Some(id))?;
    super::production_handoff::recurring::detach(state, id);
    Ok(())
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
