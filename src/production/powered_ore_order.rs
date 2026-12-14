//! Durable powered ore preparation intent over canonical exact-batch admission.

use crate::core::{quantity::Mass, state::AppState};
use crate::inventory::StockpileId;
use crate::ore_processing::{
    ConstituentSeparationProcessDefinition, ExactPoweredOreRoute, PlayerPoweredOreOption,
    ScreeningProcessDefinition, resolve_representable_screening_mass,
    validate_exact_order_ore_batch, validate_start_player_powered_ore_option_routed,
};
use crate::registry::Registries;

use super::local_order::{MAX_ORDER_BATCHES, OrderProgress, bounded_count, local_stationary_route};
use super::single_feed_order::{
    PreparedBatch, SingleFeedOrder, prepare_feed, resume_feed, validate_loaded_single_feed_order,
};
use super::{LocalOrderError, OrderAdmission, ProductionJobId, ProductionValidationError};

/// Feed-only bound; future batches still require fresh physical admission.
pub fn powered_ore_order_feed_limit(
    state: &AppState,
    option: &PlayerPoweredOreOption,
    mass: Mass,
    secondary: Option<StockpileId>,
) -> u8 {
    if state
        .production()
        .local_orders
        .powered_ore
        .check_assign(state, option.equipment())
        .is_err()
        || mass > option.maximum_mass()
        || !local_stationary_route(
            state,
            [
                option.source(),
                option.destination(),
                secondary.unwrap_or(option.destination()),
            ],
        )
    {
        return 0;
    }
    bounded_count(option.feed_stack().mass(), mass)
}

pub fn start_powered_ore_order(
    registries: &Registries,
    state: &mut AppState,
    option: &PlayerPoweredOreOption,
    mass: Mass,
    secondary: Option<StockpileId>,
    count: u8,
) -> Result<ProductionJobId, LocalOrderError> {
    use LocalOrderError as E;
    if !(1..=MAX_ORDER_BATCHES).contains(&count) {
        return Err(E::InvalidCount);
    }
    state
        .production()
        .local_orders
        .powered_ore
        .check_assign(state, option.equipment())?;
    let mut order = SingleFeedOrder {
        process: option.process(),
        source: option.source(),
        equipment: option.equipment(),
        energy_store: option.energy_store(),
        primary: option.destination(),
        secondary,
        batch_mass: mass,
        progress: OrderProgress::new(
            count,
            ProductionJobId::new(state.production().next_job_id()),
        ),
        feed: None,
    };
    let feed = prepare_feed(&order, state, option.feed_stack(), OrderAdmission::Player)?;
    let start =
        validate_start_player_powered_ore_option_routed(registries, state, option, mass, secondary)
            .map_err(E::Ore)?;
    let id = PreparedBatch { start, feed }.commit(state, &mut order)?;
    state
        .production_state_mut()
        .local_orders
        .powered_ore
        .assign(order);
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
    admission: OrderAdmission,
) -> Result<PreparedBatch, LocalOrderError> {
    use LocalOrderError as E;
    super::production_handoff::recurring::check_upstream_gate(state, order.id())?;
    let stack = resume_feed(registries, state, order, admission)?;
    let feed = prepare_feed(order, state, &stack, admission)?;
    let start = validate_exact_order_ore_batch(
        registries,
        state,
        &stack,
        order.batch_mass,
        ExactPoweredOreRoute {
            process: order.process,
            equipment: order.equipment,
            store: order.energy_store,
            destination: order.primary,
            secondary: order.secondary,
        },
        admission,
    )
    .map_err(E::Ore)?;
    super::production_handoff::recurring::check_rearm(state, order.id(), start.planned_job())?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_powered_ore_order(
    registries: &Registries,
    state: &AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let order = state.production().powered_ore_order(order_id)?;
    prepare_resume(registries, state, order, OrderAdmission::Player).map(|_| ())
}

pub fn resume_powered_ore_order(
    registries: &Registries,
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    resume(registries, state, order_id, false)
}

pub(super) fn resume_powered_ore_order_automatic(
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
    let mut order = state.production().powered_ore_order(order_id)?.clone();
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
        .powered_ore
        .replace(order);
    super::production_handoff::recurring::rearm(state, order_id, id);
    Ok(id)
}

/// Repartition only unstarted work. No new feed, energy or job is admitted.
pub fn split_powered_ore_order(
    registries: &Registries,
    state: &mut AppState,
    id: ProductionJobId,
    factor: u8,
) -> Result<(), LocalOrderError> {
    use LocalOrderError as E;
    let mut order = state.production().powered_ore_order(Some(id))?.clone();
    let stack = resume_feed(registries, state, &order, OrderAdmission::Player)?;
    let site = state
        .logistics()
        .player()
        .ok_or(E::NoLocalUnfinishedOrder)?
        .position();
    if crate::player::validate_player_action(state).is_err()
        || state
            .logistics()
            .stationary_equipment_position(order.equipment)
            != Some(site)
        || state.logistics().energy_store_position(order.energy_store) != Some(site)
    {
        return Err(E::NoLocalUnfinishedOrder);
    }
    if state
        .production()
        .production_handoffs()
        .any(|handoff| handoff.recurring_order() == Some(id))
    {
        return Err(E::SplitHandoff);
    }
    let mass = order.batch_mass.milligrams();
    if factor < 2 || mass % u64::from(factor) != 0 {
        return Err(E::InvalidSplit);
    }
    let count = order
        .progress
        .unstarted()
        .checked_mul(factor)
        .ok_or(E::InvalidSplit)?;
    let total = order
        .completed()
        .checked_add(count)
        .filter(|&n| n <= MAX_ORDER_BATCHES)
        .ok_or(E::InvalidSplit)?;
    order.batch_mass = Mass::from_milligrams(mass / u64::from(factor));
    if let Some(definition) = registries.ore_processing().get_screening(order.process) {
        let distribution = stack.particle_size_distribution().ok_or(E::InvalidSplit)?;
        if resolve_representable_screening_mass(definition, distribution, order.batch_mass)
            != Ok(order.batch_mass)
        {
            return Err(E::InvalidSplit);
        }
    }
    order.progress.total = total;
    // Check the retained feed and route without consuming or replacing it.
    prepare_feed(&order, state, &stack, OrderAdmission::Player)?;
    state
        .production_state_mut()
        .local_orders
        .powered_ore
        .replace(order);
    Ok(())
}

/// Cancels intent only; already admitted physical work keeps its obligations.
pub fn cancel_powered_ore_order(
    state: &mut AppState,
    order_id: Option<ProductionJobId>,
) -> Result<(), LocalOrderError> {
    let id = state.production().powered_ore_order(order_id)?.id();
    state
        .production_state_mut()
        .local_orders
        .powered_ore
        .remove(Some(id))?;
    super::production_handoff::recurring::detach(state, id);
    Ok(())
}

pub(super) fn validate_loaded_powered_ore_order(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
) -> Result<(), ProductionValidationError> {
    let invalid = ProductionValidationError::InvalidPoweredOreOrder;
    let ore = registries.ore_processing();
    let (form, secondary_stream) = if let Some(def) = ore.get_comminution(order.process) {
        (def.input_form(), None)
    } else if let Some(def) = ore.get_constituent_separation(order.process) {
        (
            def.input_form(),
            Some(ConstituentSeparationProcessDefinition::RESIDUE_STREAM),
        )
    } else if let Some(def) = ore.get_screening(order.process) {
        (
            def.input_form(),
            Some(ScreeningProcessDefinition::OVERSIZE_STREAM),
        )
    } else {
        return Err(invalid);
    };
    validate_loaded_single_feed_order(
        registries,
        state,
        order,
        secondary_stream,
        |key| key.form() == form,
        invalid,
    )
}
