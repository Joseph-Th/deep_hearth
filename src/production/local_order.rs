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

/// Independent, bounded family slots. Only admitted jobs own resources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalProductionOrders {
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) reaction: Option<ReactionOrder>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) powered_ore: Option<SingleFeedOrder>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) thermal: Option<SingleFeedOrder>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) powered_craft: Option<SingleFeedOrder>,
}

impl LocalProductionOrders {
    pub(super) const fn new() -> Self {
        Self {
            reaction: None,
            powered_ore: None,
            thermal: None,
            powered_craft: None,
        }
    }
}

impl ProductionState {
    pub fn reaction_order(&self) -> Option<&ReactionOrder> {
        self.local_orders.reaction.as_ref()
    }

    pub fn powered_ore_order(&self) -> Option<&SingleFeedOrder> {
        self.local_orders.powered_ore.as_ref()
    }

    pub fn thermal_order(&self) -> Option<&SingleFeedOrder> {
        self.local_orders.thermal.as_ref()
    }

    pub fn powered_craft_order(&self) -> Option<&SingleFeedOrder> {
        self.local_orders.powered_craft.as_ref()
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

/// Only matching receipts advance their orders. All receipts settle before
/// any successor is attempted. Contending successors are tried in completed
/// job-ID order; each sees the reservations made by earlier admissions.
/// A blocked successor waits for explicit resume.
pub(crate) fn continue_local_production_order(
    registries: &Registries,
    state: &mut AppState,
    completions: &[ProcessCompletion],
) {
    if completions.is_empty() {
        return;
    }
    type Resume = fn(&Registries, &mut AppState) -> Result<ProductionJobId, LocalOrderError>;
    let orders = &mut state.production_state_mut().local_orders;
    let families: [(Option<&mut OrderProgress>, Resume); 4] = [
        (
            orders.reaction.as_mut().map(|order| &mut order.progress),
            super::resume_reaction_order,
        ),
        (
            orders.powered_ore.as_mut().map(|order| &mut order.progress),
            super::resume_powered_ore_order,
        ),
        (
            orders.thermal.as_mut().map(|order| &mut order.progress),
            super::resume_thermal_order,
        ),
        (
            orders
                .powered_craft
                .as_mut()
                .map(|order| &mut order.progress),
            super::resume_powered_craft_order,
        ),
    ];
    let mut ready = Vec::new();
    for (progress, resume) in families {
        if let Some(progress) = progress {
            let active = progress.active;
            if progress.accept_completion(completions) {
                ready.push((active.expect("matching receipt"), resume));
            }
        }
    }
    ready.sort_unstable_by_key(|(job, _)| *job);
    for (_, resume) in ready {
        let _ = resume(registries, state);
    }
}

pub(crate) fn validate_loaded_local_order(
    registries: &Registries,
    state: &AppState,
) -> Result<(), ProductionValidationError> {
    let orders = &state.production().local_orders;
    if let Some(order) = &orders.reaction {
        super::reaction_order::validate_loaded_reaction_order(registries, state, order)?;
    }
    if let Some(order) = &orders.powered_ore {
        super::powered_ore_order::validate_loaded_powered_ore_order(registries, state, order)?;
    }
    if let Some(order) = &orders.thermal {
        super::thermal_order::validate_loaded_thermal_order(registries, state, order)?;
    }
    if let Some(order) = &orders.powered_craft {
        super::powered_craft_order::validate_loaded_powered_craft_order(registries, state, order)?;
    }
    let mut active = std::collections::BTreeSet::new();
    for job in [
        orders
            .reaction
            .as_ref()
            .and_then(|order| order.active_job()),
        orders
            .powered_ore
            .as_ref()
            .and_then(|order| order.active_job()),
        orders.thermal.as_ref().and_then(|order| order.active_job()),
        orders
            .powered_craft
            .as_ref()
            .and_then(|order| order.active_job()),
    ]
    .into_iter()
    .flatten()
    {
        if !active.insert(job) {
            return Err(ProductionValidationError::DuplicateLocalOrderJob { job });
        }
    }
    Ok(())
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
            Self::AlreadyAssigned => f.write_str("an order of this production family is assigned; finish or cancel it"),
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
