//! One player-assigned local order slot shared by physical production families.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "order", deny_unknown_fields)]
pub(super) enum LocalProductionOrder {
    Reaction(ReactionOrder),
    PoweredOre(SingleFeedOrder),
    Thermal(SingleFeedOrder),
    PoweredCraft(SingleFeedOrder),
}

impl ProductionState {
    pub fn reaction_order(&self) -> Option<&ReactionOrder> {
        match self.local_order.as_ref()? {
            LocalProductionOrder::Reaction(order) => Some(order),
            _ => None,
        }
    }

    pub fn powered_ore_order(&self) -> Option<&SingleFeedOrder> {
        match self.local_order.as_ref()? {
            LocalProductionOrder::PoweredOre(order) => Some(order),
            _ => None,
        }
    }

    pub fn thermal_order(&self) -> Option<&SingleFeedOrder> {
        match self.local_order.as_ref()? {
            LocalProductionOrder::Thermal(order) => Some(order),
            _ => None,
        }
    }

    pub fn powered_craft_order(&self) -> Option<&SingleFeedOrder> {
        match self.local_order.as_ref()? {
            LocalProductionOrder::PoweredCraft(order) => Some(order),
            _ => None,
        }
    }

    /// Exactly one incomplete local order may be assigned at a time, even
    /// when different workstations or process families are available.
    pub fn has_pending_local_order(&self) -> bool {
        self.local_order
            .as_ref()
            .is_some_and(|order| !order.progress().is_finished())
    }
}

impl LocalProductionOrder {
    fn progress(&self) -> &OrderProgress {
        match self {
            Self::Reaction(order) => &order.progress,
            Self::PoweredOre(order) | Self::Thermal(order) | Self::PoweredCraft(order) => {
                &order.progress
            }
        }
    }

    fn progress_mut(&mut self) -> &mut OrderProgress {
        match self {
            Self::Reaction(order) => &mut order.progress,
            Self::PoweredOre(order) | Self::Thermal(order) | Self::PoweredCraft(order) => {
                &mut order.progress
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrderProgress {
    pub(super) total: u8,
    pub(super) completed: u8,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) active: Option<ProductionJobId>,
}

impl OrderProgress {
    pub(super) const fn new(total: u8) -> Self {
        Self {
            total,
            completed: 0,
            active: None,
        }
    }

    pub(super) const fn is_finished(self) -> bool {
        self.completed == self.total
    }

    pub(super) fn valid(self) -> bool {
        (1..=MAX_ORDER_BATCHES).contains(&self.total)
            && self.completed <= self.total
            && !(self.active.is_some() && self.is_finished())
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

/// Only a matching completion receipt triggers a fresh admission. A rejected
/// successor waits for explicit resume; unrelated completions never retry it.
pub(crate) fn continue_local_production_order(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
) {
    let Some(order) = state.production_state_mut().local_order.as_mut() else {
        return;
    };
    if !order.progress_mut().accept_completion(completions) {
        return;
    }
    match order {
        LocalProductionOrder::Reaction(_) => {
            let _ = super::resume_reaction_order(registries, state);
        }
        LocalProductionOrder::PoweredOre(_) => {
            let _ = super::resume_powered_ore_order(registries, state);
        }
        LocalProductionOrder::Thermal(_) => {
            let _ = super::resume_thermal_order(registries, state);
        }
        LocalProductionOrder::PoweredCraft(_) => {
            let _ = super::resume_powered_craft_order(registries, state);
        }
    }
}

pub(crate) fn validate_loaded_local_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), ProductionValidationError> {
    match &state.production().local_order {
        Some(LocalProductionOrder::Reaction(order)) => {
            super::reaction_order::validate_loaded_reaction_order(registries, state, order)
        }
        Some(LocalProductionOrder::PoweredOre(order)) => {
            super::powered_ore_order::validate_loaded_powered_ore_order(registries, state, order)
        }
        Some(LocalProductionOrder::Thermal(order)) => {
            super::thermal_order::validate_loaded_thermal_order(registries, state, order)
        }
        Some(LocalProductionOrder::PoweredCraft(order)) => {
            super::powered_craft_order::validate_loaded_powered_craft_order(
                registries, state, order,
            )
        }
        None => Ok(()),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LocalOrderError {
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
    Ore(crate::ore_processing::PlayerPoweredOreOptionError),
    Thermal(crate::thermal::PlayerThermalBatchError),
    Craft(crate::crafting::StartPoweredCraftError),
    Commit(StartProcessCommitError),
}

impl Display for LocalOrderError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCount => f.write_str("production order count must be 1-32"),
            Self::AlreadyAssigned => f.write_str("another local production order is assigned; finish or cancel it"),
            Self::NoOrder => f.write_str("no matching production order is assigned"),
            Self::Running => f.write_str("the current batch is still active"),
            Self::Finished => f.write_str("the production order is complete"),
            Self::LocalStationaryRouteRequired => f.write_str("production orders require the original stationary source and destinations at your location"),
            Self::PendingInteraction => f.write_str("finish the queued interaction before admitting another batch"),
            Self::InsufficientSelectedFeed => f.write_str("selected feed must cover the entire bounded order"),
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
