//! Canonical conserved food and drink consumption transactions.

use crate::core::quantity::{Mass, Volume};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::fluid::FluidStoreId;
use crate::inventory::MaterialStackProjection;
use crate::registry::Registries;

mod absorption;
mod direct_use;
mod drinking;
mod eating;
mod freshness;

pub use direct_use::{
    DrinkStoreToTargetError, EatStackPortionsError, EatStackToTargetError, FoodStackPortion,
    validate_drink_store_to_full, validate_drink_store_to_hydration_target,
    validate_eat_stack_portions, validate_eat_stack_to_full,
    validate_eat_stack_to_metabolic_target,
};

pub use drinking::{
    AdjacentDrinkSource, DrinkCommitError, DrinkError, DrinkHydrationProjectionError, DrinkOutcome,
    LocalDrinkSource, MinimumDrinkHydrationProjection, ValidatedDrink,
    available_adjacent_drink_sources, available_local_drink_sources,
    project_minimum_drink_to_hydration_target, validate_drink,
};
pub use eating::{
    EatCommitError, EatError, EatOutcome, EatPortionOutcome, MealMetabolicProjectionError,
    MinimumMealMetabolicProjection, NutritionGain, ValidatedEat,
    project_minimum_meal_to_metabolic_target, validate_eat,
};
pub use freshness::{
    FoodFreshness, FoodFreshnessError, FoodFreshnessProjectionError, FoodStackFreshnessError,
    assess_food_freshness, assess_food_stack_freshness,
    project_food_freshness_after_storage_transition,
};
pub(crate) use freshness::{
    assess_surface_food_freshness, edible_surface_food_definition, freshness_from_history,
};

pub(crate) use absorption::{DirectConsumptionInstallment, direct_consumption_installment};
pub(crate) use direct_use::{
    assess_drink_store_to_full_admission, validate_drink_store_to_full_control_rate,
    validate_eat_stack_to_full_control_rate,
};

/// Preview the default input-frame meal without exposing a committable transaction.
/// The action must revalidate after any intervening control or simulation changes.
pub fn preview_eat_stack_portion(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
) -> Result<Option<Mass>, EatStackToTargetError> {
    validate_eat_stack_to_full_control_rate(registries, state, stack)
        .map(|plan| plan.map(|plan| plan.outcome().total_mass()))
}

/// Preview the default input-frame drink without withdrawing water.
/// The action must revalidate after any intervening control or simulation changes.
pub fn preview_drink_store_portion(
    registries: &Registries,
    state: &AppState,
    store: FluidStoreId,
) -> Result<Option<Volume>, DrinkStoreToTargetError> {
    validate_drink_store_to_full_control_rate(registries, state, store)
        .map(|plan| plan.map(|plan| plan.outcome().volume()))
}

/// Reserves the survival-owner revision span required by one direct-consumption action.
///
/// Admission advances survival once, then every authoritative uptake tick advances it once more.
/// Eating and drinking share this exact continuation contract so neither path can under-reserve
/// trusted-load headroom independently.
pub(crate) fn direct_consumption_survival_revisions(
    state: &AppState,
    duration: TickSpan,
) -> Option<(u64, u64)> {
    let required_revisions = duration.value().checked_add(1)?;
    if !state.survival().can_advance_revision_by(required_revisions) {
        return None;
    }
    let expected_revision = state.survival().revision();
    let next_revision = expected_revision.checked_add(1)?;
    Some((expected_revision, next_revision))
}

#[cfg(test)]
#[path = "consumption_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "direct_use_tests.rs"]
mod direct_use_tests;
