//! Durable powered ore preparation intent over canonical exact-batch admission.

use crate::core::{quantity::Mass, state::AppState};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, RetainedMaterialStack, StockpileId};
use crate::ore_processing::{
    ConstituentSeparationProcessDefinition, ExactPoweredOreRoute, PlayerPoweredOreOption,
    ScreeningProcessDefinition, validate_exact_powered_ore_batch,
    validate_start_player_powered_ore_option_routed,
};
use crate::registry::Registries;
use serde::{Deserialize, Serialize};

use super::local_order::{
    LocalProductionOrder, MAX_ORDER_BATCHES, OrderProgress, bounded_count,
    historical_route_is_valid, local_stationary_route, required_mass,
};
use super::{
    LocalOrderError, ProcessId, ProductionJobId, ProductionValidationError, ValidatedStartProcess,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoweredOreOrder {
    process: ProcessId,
    source: StockpileId,
    equipment: EquipmentId,
    energy_store: EnergyStoreId,
    primary: StockpileId,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    secondary: Option<StockpileId>,
    batch_mass: Mass,
    pub(super) progress: OrderProgress,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    feed: Option<RetainedMaterialStack>,
}

impl PoweredOreOrder {
    pub const fn process(&self) -> ProcessId {
        self.process
    }
    pub const fn source(&self) -> StockpileId {
        self.source
    }
    pub const fn batch_mass(&self) -> Mass {
        self.batch_mass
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

    fn local_route(&self, state: &AppState) -> bool {
        local_stationary_route(
            state,
            [
                self.source,
                self.primary,
                self.secondary.unwrap_or(self.primary),
            ],
        )
    }

    fn exact_route(&self) -> ExactPoweredOreRoute {
        ExactPoweredOreRoute {
            process: self.process,
            equipment: self.equipment,
            store: self.energy_store,
            destination: self.primary,
            secondary: self.secondary,
        }
    }
}

/// Feed-only bound; future batches still require fresh physical admission.
pub fn powered_ore_order_feed_limit(
    state: &AppState,
    option: &PlayerPoweredOreOption,
    mass: Mass,
    secondary: Option<StockpileId>,
) -> u8 {
    if state.production().has_pending_local_order()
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

struct PreparedBatch {
    start: ValidatedStartProcess,
    feed: Option<RetainedMaterialStack>,
}
impl PreparedBatch {
    fn commit(
        self,
        state: &mut AppState,
        order: &mut PoweredOreOrder,
    ) -> Result<ProductionJobId, LocalOrderError> {
        let id = self.start.commit(state).map_err(LocalOrderError::Commit)?;
        order.progress.active = Some(id);
        order.feed = self.feed;
        Ok(id)
    }
}

fn prepare_feed(
    order: &PoweredOreOrder,
    state: &AppState,
    stack: &MaterialStackProjection,
) -> Result<Option<RetainedMaterialStack>, LocalOrderError> {
    use LocalOrderError as E;
    if !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    if state.logistics().has_pending_direct_action() {
        return Err(E::PendingInteraction);
    }
    let count = order.progress.unstarted();
    if order.batch_mass.is_zero()
        || !required_mass(order.batch_mass, count).is_some_and(|need| stack.mass() >= need)
    {
        return Err(E::InsufficientSelectedFeed);
    }
    if count == 1 {
        return Ok(None);
    }
    stack
        .retained_remainder(order.batch_mass)
        .map_err(E::Stack)?
        .ok_or(E::InsufficientSelectedFeed)
        .map(Some)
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
    if state.production().has_pending_local_order() {
        return Err(E::AlreadyAssigned);
    }
    let mut order = PoweredOreOrder {
        process: option.process(),
        source: option.source(),
        equipment: option.equipment(),
        energy_store: option.energy_store(),
        primary: option.destination(),
        secondary,
        batch_mass: mass,
        progress: OrderProgress::new(count),
        feed: None,
    };
    let feed = prepare_feed(&order, state, option.feed_stack())?;
    let start =
        validate_start_player_powered_ore_option_routed(registries, state, option, mass, secondary)
            .map_err(E::Ore)?;
    let id = PreparedBatch { start, feed }.commit(state, &mut order)?;
    state.production_state_mut().local_order = Some(LocalProductionOrder::PoweredOre(order));
    Ok(id)
}

fn prepare_resume(
    registries: &Registries,
    state: &AppState,
    order: &PoweredOreOrder,
) -> Result<PreparedBatch, LocalOrderError> {
    use LocalOrderError as E;
    if order.is_finished() {
        return Err(E::Finished);
    }
    if order.active_job().is_some() {
        return Err(E::Running);
    }
    if !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    let stack = order
        .feed
        .as_ref()
        .expect("waiting order retains exact feed")
        .reobserve(registries, state)
        .map_err(E::Stack)?;
    let feed = prepare_feed(order, state, &stack)?;
    let start = validate_exact_powered_ore_batch(
        registries,
        state,
        &stack,
        order.batch_mass,
        order.exact_route(),
    )
    .map_err(E::Ore)?;
    Ok(PreparedBatch { start, feed })
}

pub fn validate_resume_powered_ore_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), LocalOrderError> {
    let order = state
        .production()
        .powered_ore_order()
        .ok_or(LocalOrderError::NoOrder)?;
    prepare_resume(registries, state, order).map(|_| ())
}

pub fn resume_powered_ore_order(
    registries: &Registries,
    state: &mut AppState,
) -> Result<ProductionJobId, LocalOrderError> {
    let mut order = state
        .production()
        .powered_ore_order()
        .ok_or(LocalOrderError::NoOrder)?
        .clone();
    let id = prepare_resume(registries, state, &order)?.commit(state, &mut order)?;
    state.production_state_mut().local_order = Some(LocalProductionOrder::PoweredOre(order));
    Ok(id)
}

/// Cancels intent only; already admitted physical work keeps its obligations.
pub fn cancel_powered_ore_order(state: &mut AppState) -> bool {
    if state.production().powered_ore_order().is_none() {
        return false;
    }
    state.production_state_mut().local_order = None;
    true
}

pub(super) fn validate_loaded_powered_ore_order(
    registries: &Registries,
    state: &AppState,
    order: &PoweredOreOrder,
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
    if !order.progress.valid()
        || order.batch_mass.is_zero()
        || (order.secondary.is_some() && secondary_stream.is_none())
        || !historical_route_is_valid(
            state,
            [
                order.source,
                order.primary,
                order.secondary.unwrap_or(order.primary),
            ],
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
            || job.consumed_mass() != order.batch_mass
            || job.output_streams().iter().any(|stream| {
                let destination = if Some(stream.id()) == secondary_stream {
                    order.secondary.unwrap_or(order.primary)
                } else {
                    order.primary
                };
                stream.destination() != destination
            })
        {
            return Err(invalid);
        }
    }
    let count = order.progress.unstarted();
    match (&order.feed, count) {
        (None, 0) => Ok(()),
        (Some(feed), 1..=MAX_ORDER_BATCHES)
            if feed.stockpile() == order.source
                && feed.commodity().form() == form
                && feed.valid_reference(registries, state)
                && feed
                    .mass()
                    .zip(required_mass(order.batch_mass, count))
                    .is_some_and(|(have, need)| have >= need) =>
        {
            Ok(())
        }
        _ => Err(invalid),
    }
}
