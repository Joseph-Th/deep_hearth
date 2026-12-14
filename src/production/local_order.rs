//! Independent player-assigned orders for the four physical production families.
//!
//! Progress tracks receipts, never owns or reserves matter. Each successor
//! starts through its process family's normal authorization.

use super::StartProcessCommitError;
use crate::inventory::MaterialStackProjectionError;
use crate::ore_processing::PlayerReactionError;
use std::error::Error;
use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::StockpileId;
use crate::registry::Registries;

use super::{
    ProcessCompletion, ProductionJobId, ProductionState, ProductionValidationError,
    reaction_order::ReactionOrder, single_feed_order::SingleFeedOrder,
};

pub(super) const MAX_ORDER_BATCHES: u8 = 32;

/// At most eight independently assigned stations per family. A new order
/// replaces only the completed order for that station. Other records remain
/// inspectable until explicitly cleared.
const MAX_FAMILY_ORDERS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct OrderSet<T>(Vec<T>);

pub(super) trait OrderRecord {
    fn progress(&self) -> &OrderProgress;
    fn progress_mut(&mut self) -> &mut OrderProgress;
    fn equipment(&self) -> EquipmentId;
    fn energy_store(&self) -> EnergyStoreId;
    fn process(&self) -> super::ProcessId;
    fn local_route(&self, state: &AppState) -> bool;
    fn stationary_piles(&self) -> [StockpileId; 3];
}

impl<T: OrderRecord> OrderSet<T> {
    const fn new() -> Self {
        Self(Vec::new())
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = &T> {
        self.0.iter()
    }

    pub(super) fn select(&self, id: Option<ProductionJobId>) -> Result<&T, LocalOrderError> {
        match id {
            Some(id) => self
                .0
                .iter()
                .find(|order| order.progress().id == id)
                .ok_or(LocalOrderError::NoOrder),
            None => match self.0.as_slice() {
                [] => Err(LocalOrderError::NoOrder),
                [order] => Ok(order),
                _ => Err(LocalOrderError::AmbiguousOrder),
            },
        }
    }

    pub(super) fn check_assign(
        &self,
        state: &AppState,
        equipment: EquipmentId,
    ) -> Result<(), LocalOrderError> {
        let previous = self.0.iter().find(|order| order.equipment() == equipment);
        if previous.is_some_and(|order| !order.progress().is_finished()) {
            return Err(LocalOrderError::AlreadyAssigned);
        }
        if previous.is_some_and(|order| {
            state
                .production()
                .recurring_handoff(order.progress().id)
                .is_some()
        }) {
            return Err(LocalOrderError::DownstreamHandoffPending);
        }
        if previous.is_none() && self.0.len() >= MAX_FAMILY_ORDERS {
            return Err(LocalOrderError::OrderLimit);
        }
        Ok(())
    }

    pub(super) fn assign(&mut self, order: T) {
        self.0
            .retain(|previous| previous.equipment() != order.equipment());
        self.0.push(order);
    }

    pub(super) fn replace(&mut self, order: T) {
        let entry = self
            .0
            .iter_mut()
            .find(|previous| previous.progress().id == order.progress().id)
            .expect("validated retained order");
        *entry = order;
    }

    pub(super) fn remove(&mut self, id: Option<ProductionJobId>) -> Result<(), LocalOrderError> {
        let id = self.select(id)?.progress().id;
        self.0.retain(|order| order.progress().id != id);
        Ok(())
    }

    fn settle(
        &mut self,
        completions: &[ProcessCompletion],
        ready: &mut Vec<(ProductionJobId, ProductionJobId, ResumeOrder)>,
        resume: ResumeOrder,
    ) {
        for order in &mut self.0 {
            let progress = order.progress_mut();
            let active = progress.active;
            if progress.accept_completion(completions) {
                ready.push((active.expect("matching receipt"), progress.id, resume));
            }
        }
    }

    fn charge_settings<'a>(
        &'a self,
        state: &'a AppState,
    ) -> impl Iterator<Item = ChargeResumeSetting> + 'a {
        self.0
            .iter()
            .filter(move |order| !order.progress().is_finished() && order.local_route(state))
            .map(|order| ChargeResumeSetting {
                id: order.progress().id,
                store: order.energy_store(),
                process: order.process(),
                enabled: order.progress().resume_on_charge,
            })
    }

    fn set_charge_resume(&mut self, id: ProductionJobId, enabled: bool) -> bool {
        if let Some(order) = self.0.iter_mut().find(|order| order.progress().id == id) {
            order.progress_mut().resume_on_charge = enabled;
            true
        } else {
            false
        }
    }

    fn energy_successors(
        &self,
        registries: &Registries,
        charged: &[EnergyStoreId],
        dissipated: &[EnergyStoreId],
        ready: &mut Vec<(ProductionJobId, ProductionJobId, ResumeOrder)>,
        resume: ResumeOrder,
    ) {
        for order in &self.0 {
            let progress = order.progress();
            if progress.resume_on_charge
                && progress.active.is_none()
                && !progress.is_finished()
                && energy_retry_matches(
                    registries,
                    order.process(),
                    order.energy_store(),
                    charged,
                    dissipated,
                )
            {
                ready.push((progress.id, progress.id, resume));
            }
        }
    }

    fn validate_identities(
        &self,
        next_job_id: u64,
        seen: &mut std::collections::BTreeSet<ProductionJobId>,
        active: &mut std::collections::BTreeSet<ProductionJobId>,
    ) -> Result<(), ProductionValidationError> {
        let invalid = ProductionValidationError::InvalidLocalOrderIdentity;
        if self.0.len() > MAX_FAMILY_ORDERS
            || self
                .0
                .windows(2)
                .any(|pair| pair[0].progress().id >= pair[1].progress().id)
        {
            return Err(invalid);
        }
        let mut stations = std::collections::BTreeSet::new();
        for order in &self.0 {
            let progress = order.progress();
            if !stations.insert(order.equipment())
                || progress.id.value() == 0
                || progress.id.value() >= next_job_id
                || !seen.insert(progress.id)
                || (progress.completed == 0 && progress.active != Some(progress.id))
                || (progress.completed > 0 && progress.active.is_some_and(|job| job <= progress.id))
            {
                return Err(invalid);
            }
            if let Some(job) = progress.active {
                if !active.insert(job) {
                    return Err(ProductionValidationError::DuplicateLocalOrderJob { job });
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalProductionOrders {
    pub(super) reaction: OrderSet<ReactionOrder>,
    pub(super) powered_ore: OrderSet<SingleFeedOrder>,
    pub(super) thermal: OrderSet<SingleFeedOrder>,
    pub(super) powered_craft: OrderSet<SingleFeedOrder>,
    pub(super) handoffs: Vec<super::production_handoff::ProductionHandoff>,
}

impl LocalProductionOrders {
    pub(super) const fn new() -> Self {
        Self {
            reaction: OrderSet::new(),
            powered_ore: OrderSet::new(),
            thermal: OrderSet::new(),
            powered_craft: OrderSet::new(),
            handoffs: Vec::new(),
        }
    }
}

impl ProductionState {
    pub fn reaction_orders(&self) -> impl Iterator<Item = &ReactionOrder> {
        self.local_orders.reaction.iter()
    }

    pub fn reaction_order(
        &self,
        id: Option<ProductionJobId>,
    ) -> Result<&ReactionOrder, LocalOrderError> {
        self.local_orders.reaction.select(id)
    }

    pub fn powered_ore_orders(&self) -> impl Iterator<Item = &SingleFeedOrder> {
        self.local_orders.powered_ore.iter()
    }

    pub fn powered_ore_order(
        &self,
        id: Option<ProductionJobId>,
    ) -> Result<&SingleFeedOrder, LocalOrderError> {
        self.local_orders.powered_ore.select(id)
    }

    pub fn thermal_orders(&self) -> impl Iterator<Item = &SingleFeedOrder> {
        self.local_orders.thermal.iter()
    }

    pub fn thermal_order(
        &self,
        id: Option<ProductionJobId>,
    ) -> Result<&SingleFeedOrder, LocalOrderError> {
        self.local_orders.thermal.select(id)
    }

    pub fn powered_craft_orders(&self) -> impl Iterator<Item = &SingleFeedOrder> {
        self.local_orders.powered_craft.iter()
    }

    pub fn powered_craft_order(
        &self,
        id: Option<ProductionJobId>,
    ) -> Result<&SingleFeedOrder, LocalOrderError> {
        self.local_orders.powered_craft.select(id)
    }
}

/// Explicit local authorization to retry a retained order after real energy
/// arrives in its original store. No further fuel or work is reserved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChargeResumeSetting {
    pub id: ProductionJobId,
    pub store: EnergyStoreId,
    pub process: super::ProcessId,
    pub enabled: bool,
}

/// Only currently local unfinished orders are offered for changing authorization.
pub fn local_charge_resume_settings(state: &AppState) -> Vec<ChargeResumeSetting> {
    let orders = &state.production().local_orders;
    let mut settings: Vec<_> = orders
        .reaction
        .charge_settings(state)
        .chain(orders.powered_ore.charge_settings(state))
        .chain(orders.thermal.charge_settings(state))
        .chain(orders.powered_craft.charge_settings(state))
        .collect();
    settings.sort_unstable_by_key(|setting| setting.id);
    settings
}

/// Change only future retry intent, not any admitted batch or its reservations.
pub fn set_order_charge_resume(
    state: &mut AppState,
    id: ProductionJobId,
    enabled: bool,
) -> Result<(), LocalOrderError> {
    if crate::player::validate_player_action(state).is_err()
        || !local_charge_resume_settings(state)
            .iter()
            .any(|setting| setting.id == id)
    {
        return Err(LocalOrderError::NoLocalUnfinishedOrder);
    }
    let orders = &mut state.production_state_mut().local_orders;
    let found = orders.reaction.set_charge_resume(id, enabled)
        || orders.powered_ore.set_charge_resume(id, enabled)
        || orders.thermal.set_charge_resume(id, enabled)
        || orders.powered_craft.set_charge_resume(id, enabled);
    debug_assert!(found);
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrderProgress {
    pub(super) id: ProductionJobId,
    pub(super) total: u8,
    pub(super) completed: u8,
    pub(super) resume_on_charge: bool,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) active: Option<ProductionJobId>,
}

impl OrderProgress {
    pub(super) const fn new(total: u8, id: ProductionJobId) -> Self {
        Self {
            id,
            total,
            completed: 0,
            resume_on_charge: false,
            active: None,
        }
    }

    pub(super) const fn is_finished(self) -> bool {
        self.completed == self.total
    }

    pub(super) fn valid(self) -> bool {
        (1..=MAX_ORDER_BATCHES).contains(&self.total)
            && self.completed <= self.total
            && !(self.is_finished() && self.resume_on_charge)
            && !(self.active.is_some() && self.is_finished())
            && (self.active.is_some() || self.completed > 0)
    }

    pub(super) fn unstarted(self) -> u8 {
        self.total - self.completed - u8::from(self.active.is_some())
    }

    fn accept_completion(&mut self, completions: &[ProcessCompletion]) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        if !completions.iter().any(|receipt| receipt.job() == active) {
            return false;
        }
        self.active = None;
        self.completed += 1;
        if self.is_finished() {
            self.resume_on_charge = false;
        }
        !self.is_finished()
    }
}

pub(super) fn local_stationary_route<const N: usize>(
    state: &AppState,
    piles: [StockpileId; N],
) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    piles.into_iter().all(|pile| {
        state.logistics().stationary_stockpile_position(pile) == Some(player.position())
    })
}

/// Historical route references can legitimately refer to dismantled assets,
/// but never to an identity not yet allocated by its physical owner.
pub(super) fn historical_route_is_valid<const N: usize>(
    state: &AppState,
    piles: [StockpileId; N],
    equipment: EquipmentId,
    energy: EnergyStoreId,
) -> bool {
    piles
        .into_iter()
        .all(|id| id.value() != 0 && id.value() < state.inventory().next_stockpile_id())
        && equipment.value() != 0
        && equipment.value() < state.equipment().next_equipment_id()
        && energy.value() != 0
        && energy.value() < state.energy().next_store_id()
}

pub(super) fn required_mass(per_batch: Mass, count: u8) -> Option<Mass> {
    per_batch
        .milligrams()
        .checked_mul(u64::from(count))
        .map(Mass::from_milligrams)
}

pub(super) fn bounded_count(available: Mass, per_batch: Mass) -> u8 {
    if per_batch.is_zero() {
        return 0;
    }
    u8::try_from(
        (available.milligrams() / per_batch.milligrams()).min(u64::from(MAX_ORDER_BATCHES)),
    )
    .expect("bounded count fits u8")
}

type ResumeOrder = fn(
    &Registries,
    &mut AppState,
    Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError>;

/// A consuming process may retry on actual ingress; a releasing process
/// may retry on actual passive loss in its chosen receiver. Never treat
/// heat dissipated by a supply store as newly available work.
pub(super) fn energy_retry_matches(
    registries: &Registries,
    process: super::ProcessId,
    store: EnergyStoreId,
    charged: &[EnergyStoreId],
    dissipated: &[EnergyStoreId],
) -> bool {
    use crate::registry::ProcessEnergyRole;
    match registries
        .process_topology(process)
        .map(|topology| topology.energy_role())
    {
        Some(ProcessEnergyRole::Supply(_)) => charged.contains(&store),
        Some(ProcessEnergyRole::Sink(_)) => dissipated.contains(&store),
        _ => false,
    }
}

/// Settle all matching receipts before attempting any successor. Job-ID order
/// gives deterministic contention; every admission sees earlier reservations.
pub(crate) fn continue_local_production_order(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
    charged: &[EnergyStoreId],
    dissipated: &[EnergyStoreId],
) {
    if completions.is_empty() && charged.is_empty() && dissipated.is_empty() {
        return;
    }
    let orders = &mut state.production_state_mut().local_orders;
    let mut ready = Vec::new();
    // Capture previously waiting orders before settling new completions.
    // A newly completed order already receives its normal successor attempt.
    if !charged.is_empty() || !dissipated.is_empty() {
        orders.reaction.energy_successors(
            registries,
            charged,
            dissipated,
            &mut ready,
            super::reaction_order::resume_reaction_order_automatic,
        );
        orders.powered_ore.energy_successors(
            registries,
            charged,
            dissipated,
            &mut ready,
            super::powered_ore_order::resume_powered_ore_order_automatic,
        );
        orders.thermal.energy_successors(
            registries,
            charged,
            dissipated,
            &mut ready,
            super::thermal_order::resume_thermal_order_automatic,
        );
        orders.powered_craft.energy_successors(
            registries,
            charged,
            dissipated,
            &mut ready,
            super::powered_craft_order::resume_powered_craft_order_automatic,
        );
    }
    orders.reaction.settle(
        completions,
        &mut ready,
        super::reaction_order::resume_reaction_order_automatic,
    );
    orders.powered_ore.settle(
        completions,
        &mut ready,
        super::powered_ore_order::resume_powered_ore_order_automatic,
    );
    orders.thermal.settle(
        completions,
        &mut ready,
        super::thermal_order::resume_thermal_order_automatic,
    );
    orders.powered_craft.settle(
        completions,
        &mut ready,
        super::powered_craft_order::resume_powered_craft_order_automatic,
    );
    // Handoffs observe landed parcels before ordinary repeating successors
    // can alter custody. They receive first admission opportunity.
    for (child, order) in super::production_handoff::continue_handoffs(
        registries,
        state,
        completions,
        charged,
        dissipated,
    ) {
        if !ready.iter().any(|(_, id, _)| *id == order) {
            ready.push((
                child,
                order,
                super::production_handoff::recurring::resume_upstream,
            ));
        }
    }
    ready.sort_unstable_by_key(|(job, _, _)| *job);
    for (_, id, resume) in ready {
        let _ = resume(registries, state, Some(id));
    }
}

pub(crate) fn validate_loaded_local_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), ProductionValidationError> {
    let orders = &state.production().local_orders;
    let mut seen = std::collections::BTreeSet::new();
    let mut active = std::collections::BTreeSet::new();
    let cursor = state.production().next_job_id();
    orders
        .reaction
        .validate_identities(cursor, &mut seen, &mut active)?;
    for order in orders.reaction.iter() {
        super::reaction_order::validate_loaded_reaction_order(registries, state, order)?;
    }
    orders
        .powered_ore
        .validate_identities(cursor, &mut seen, &mut active)?;
    for order in orders.powered_ore.iter() {
        super::powered_ore_order::validate_loaded_powered_ore_order(registries, state, order)?;
    }
    orders
        .thermal
        .validate_identities(cursor, &mut seen, &mut active)?;
    for order in orders.thermal.iter() {
        super::thermal_order::validate_loaded_thermal_order(registries, state, order)?;
    }
    orders
        .powered_craft
        .validate_identities(cursor, &mut seen, &mut active)?;
    for order in orders.powered_craft.iter() {
        super::powered_craft_order::validate_loaded_powered_craft_order(registries, state, order)?;
    }
    super::production_handoff::validate_loaded_handoffs(registries, state, &mut active)
}

#[derive(Debug, PartialEq, Eq)]
pub enum LocalOrderError {
    InvalidCount,
    InvalidSplit,
    SplitHandoff,
    AlreadyAssigned,
    AmbiguousOrder,
    OrderLimit,
    NoOrder,
    NoLocalUnfinishedOrder,
    Running,
    Finished,
    LocalStationaryRouteRequired,
    PendingInteraction,
    InsufficientSelectedFeed,
    DownstreamHandoffPending,
    HandoffOutputChanged,
    Stack(MaterialStackProjectionError),
    Reaction(PlayerReactionError),
    Ore(crate::ore_processing::PlayerPoweredOreOptionError),
    Thermal(crate::thermal::PlayerThermalBatchError),
    Craft(crate::crafting::StartPoweredCraftError),
    Commit(StartProcessCommitError),
}

impl Display for LocalOrderError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCount => f.write_str("production order count must be 1-32"),
            Self::InvalidSplit => f.write_str("split requires equal positive whole-milligram batches and at most 32 total batches"),
            Self::SplitHandoff => f.write_str("clear the recurring handoff before changing its parcel size"),
            Self::AlreadyAssigned => f.write_str("this station has an unfinished order of this family; finish or cancel it"),
            Self::AmbiguousOrder => f.write_str("multiple orders match; specify the displayed order ID"),
            Self::OrderLimit => f.write_str("eight orders of this family retained; clear one before assigning another"),
            Self::NoOrder => f.write_str("no matching production order is assigned"),
            Self::NoLocalUnfinishedOrder => f.write_str("no matching unfinished order with its stationary route here"),
            Self::Running => f.write_str("the current batch is still active"),
            Self::Finished => f.write_str("the production order is complete"),
            Self::LocalStationaryRouteRequired => f.write_str("production orders require the original stationary source and destinations at your location"),
            Self::PendingInteraction => f.write_str("finish the queued interaction before admitting another batch"),
            Self::InsufficientSelectedFeed => f.write_str("selected feed must cover the entire bounded order"),
            Self::DownstreamHandoffPending => f.write_str("downstream handoff must complete before the next upstream batch"),
            Self::HandoffOutputChanged => f.write_str("upstream output no longer matches the retained handoff parcel"),
            Self::Stack(error) => Display::fmt(error, f),
            Self::Reaction(error) => Display::fmt(error, f),
            Self::Ore(error) => Display::fmt(error, f),
            Self::Thermal(error) => Display::fmt(error, f),
            Self::Craft(error) => Display::fmt(error, f),
            Self::Commit(error) => Display::fmt(error, f),
        }
    }
}

impl Error for LocalOrderError {}

impl LocalOrderError {
    /// A physical batch-size limit cannot be resolved by additional charge.
    pub fn batch_capacity_exceeded(&self) -> bool {
        use crate::ore_processing::{
            ComminutionResolutionError, ConstituentSeparationResolutionError,
            PlayerPoweredOreOptionError as Ore, ScreeningResolutionError,
        };
        use crate::thermal::{
            CastingResolutionError, MeltingResolutionError, PlayerThermalBatchError as Thermal,
            SensibleCoolingResolutionError, SensibleHeatingResolutionError,
        };
        matches!(
            self,
            Self::Ore(
                Ore::Comminution(ComminutionResolutionError::BatchMassExceeded { .. })
                    | Ore::Separation(
                        ConstituentSeparationResolutionError::BatchMassExceeded { .. }
                    )
                    | Ore::Screening(ScreeningResolutionError::BatchMassExceeded { .. })
                    | Ore::AboveCurrentMaximum { .. }
            ) | Self::Thermal(
                Thermal::Heating(
                    SensibleHeatingResolutionError::BatchMassExceedsEquipmentCapacity { .. }
                ) | Thermal::Cooling(
                    SensibleCoolingResolutionError::BatchMassExceedsEquipmentCapacity { .. }
                ) | Thermal::Melting(
                    MeltingResolutionError::BatchMassExceedsEquipmentCapacity { .. }
                ) | Thermal::Casting(
                    CastingResolutionError::BatchMassExceedsEquipmentCapacity { .. }
                )
            )
        )
    }
}
