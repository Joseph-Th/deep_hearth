//! Retained single-feed order state shared by ore, thermal and fabrication.

use super::local_order::{
    MAX_ORDER_BATCHES, OrderProgress, historical_route_is_valid, local_stationary_route,
    required_mass,
};
use super::{
    LocalOrderError, OrderAdmission, ProcessId, ProcessOutputStreamId, ProductionJobId,
    ProductionValidationError, ValidatedStartProcess,
};
use crate::core::{quantity::Mass, state::AppState};
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, RetainedMaterialStack, StockpileId};
use crate::material::CommodityKey;
use crate::registry::Registries;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SingleFeedOrder {
    pub(super) process: ProcessId,
    pub(super) source: StockpileId,
    pub(super) equipment: EquipmentId,
    pub(super) energy_store: EnergyStoreId,
    pub(super) primary: StockpileId,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) secondary: Option<StockpileId>,
    pub(super) batch_mass: Mass,
    pub(super) progress: OrderProgress,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) feed: Option<RetainedMaterialStack>,
}

impl SingleFeedOrder {
    pub const fn id(&self) -> ProductionJobId {
        self.progress.id
    }
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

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

    pub(super) fn local_route(&self, state: &AppState) -> bool {
        local_stationary_route(
            state,
            [
                self.source,
                self.primary,
                self.secondary.unwrap_or(self.primary),
            ],
        )
    }
}

impl super::local_order::OrderRecord for SingleFeedOrder {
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
        SingleFeedOrder::local_route(self, state)
    }
    fn stationary_piles(&self) -> [StockpileId; 3] {
        [
            self.source,
            self.primary,
            self.secondary.unwrap_or(self.primary),
        ]
    }
}

pub(super) struct PreparedBatch {
    pub(super) start: ValidatedStartProcess,
    pub(super) feed: Option<RetainedMaterialStack>,
}
impl PreparedBatch {
    pub(super) fn commit(
        self,
        state: &mut AppState,
        order: &mut SingleFeedOrder,
    ) -> Result<ProductionJobId, LocalOrderError> {
        let id = self.start.commit(state).map_err(LocalOrderError::Commit)?;
        order.progress.active = Some(id);
        order.feed = self.feed;
        Ok(id)
    }
}

pub(super) fn prepare_feed(
    order: &SingleFeedOrder,
    state: &AppState,
    stack: &MaterialStackProjection,
    admission: OrderAdmission,
) -> Result<Option<RetainedMaterialStack>, LocalOrderError> {
    use LocalOrderError as E;
    if !admission.is_stationary() && !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    if !admission.is_stationary() && state.logistics().has_pending_direct_action() {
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

pub(super) fn resume_feed(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
    admission: OrderAdmission,
) -> Result<MaterialStackProjection, LocalOrderError> {
    use LocalOrderError as E;
    if order.is_finished() {
        return Err(E::Finished);
    }
    if order.active_job().is_some() {
        return Err(E::Running);
    }
    if !admission.is_stationary() && !order.local_route(state) {
        return Err(E::LocalStationaryRouteRequired);
    }
    order
        .feed
        .as_ref()
        .expect("waiting order retains exact feed")
        .reobserve(registries, state)
        .map_err(E::Stack)
}

pub(super) fn validate_loaded_single_feed_order(
    registries: &Registries,
    state: &AppState,
    order: &SingleFeedOrder,
    secondary_stream: Option<ProcessOutputStreamId>,
    valid_feed: impl Fn(CommodityKey) -> bool,
    invalid: ProductionValidationError,
) -> Result<(), ProductionValidationError> {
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
            || job
                .consumed_energy()
                .map(|trace| trace.source())
                .or_else(|| job.released_energy().map(|trace| trace.destination()))
                != Some(order.energy_store)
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
                && valid_feed(feed.commodity())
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
