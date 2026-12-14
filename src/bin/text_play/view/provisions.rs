//! Exact-local water and gathering catalogs, with survival-owned resource estimates.

use std::fmt::Write as _;

use deep_hearth::core::quantity::Volume;
use deep_hearth::surface::{
    PlayerSurfaceGatheringOption, SurfaceGatheringError,
    assess_player_surface_gathering_option_admission, available_player_world_drops,
};
use deep_hearth::survival::{
    LocalDrinkSource, available_local_drink_sources, preview_drink_store_portion,
    preview_eat_stack_portion,
};
use deep_hearth::world::assess_player_local_natural_spring;
use deep_hearth::{AppState, Registries};

use super::{celsius, freshness_label, grams, milliliters, name, runway_label};
use crate::text_play::{activity, errors, fire, gathering::DefaultGatheringBatch, storage};

/// Carried and exact-local food cohorts, retaining the inventory's original indices.
pub fn food_options(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = deep_hearth::logistics::project_player_inventory(registries, state)
        .map_err(|e| e.to_string())?;
    let mut output = String::from(
        "Food (eat STACK | C:STACK | exact carried NAME; eat STACK GRAMS, eat NAME GRAMS (carried), or meal STACK GRAMS [STACK GRAMS ...] at a work boundary; prefix exact portions with 'begin' to align):\n",
    );
    let direct = registries.survival().physiology().direct_consumption();
    let _ = writeln!(
        output,
        "  Meal total: {}-{} g; smaller portions only when exhausting the selected food.",
        grams(direct.minimum_meal_mass()),
        grams(direct.maximum_meal_mass())
    );
    if let Some(assessment) = deep_hearth::survival::assess_survival(registries, state) {
        use deep_hearth::survival::FoodCategory::{Fruit, Grain, Protein};
        let nutrition = assessment.nutrition();
        let (food, water) = assessment.reserve_percentages(registries);
        let _ = writeln!(
            output,
            "  Reserves: food {food}%, water {water}% | diet grain {}%, fruit {}%, protein {}%",
            nutrition.get(Grain) / 10_000,
            nutrition.get(Fruit) / 10_000,
            nutrition.get(Protein) / 10_000
        );
    }
    output.push_str("  Search for a dietary category with 'trek DIRECTION CELLS [rugged] find food grain|fruit|protein'; resource discoveries stop only for the selected category, with normal safety interruptions.\n");
    let mut count = 0;
    for (index, stack) in storage::stacks(&inventory) {
        let Some(food) = registries.survival().get_food(stack.commodity()) else {
            continue;
        };
        count += 1;
        let freshness =
            deep_hearth::survival::assess_food_stack_freshness(registries, state, stack)
                .map(freshness_label)
                .unwrap_or_else(|_| "freshness unavailable".to_owned());
        let portion = match preview_eat_stack_portion(registries, state, stack) {
            Ok(Some(mass)) => format!("eat {} g", grams(mass)),
            Ok(None) => "food and this dietary reserve satisfied".to_owned(),
            Err(error) => format!("unavailable: {}", errors::work_start_error(error)),
        };
        let _ = writeln!(
            output,
            "  {}. {} | {} g | {:?} | {} C | {freshness} | preview: {portion}",
            index,
            name(registries, stack.commodity()),
            grams(stack.mass()),
            food.category(),
            celsius(stack.temperature())
        );
    }
    if count == 0 {
        output.push_str("  No carried or local stored food. Gather edible materials first.\n");
        super::matching_surface_sight_report(
            registries,
            state,
            |commodity| registries.survival().get_food(commodity).is_some(),
            "Visible food-type resource",
            &mut output,
        );
        output.push_str("Stand at a visible food resource and inspect 'gather', or search with 'trek DIRECTION CELLS [rugged] forage'.\n");
        output.push_str(super::KNOWN_DESTINATION_GUIDANCE);
    }
    Ok(output)
}

/// Numbered exact-local drinking choices, never remote or unsafe water.
/// Choosing one still revalidates the actual finite source on the input tick.
pub fn drink_options(registries: &Registries, state: &AppState) -> String {
    let sources = available_local_drink_sources(registries, state).collect::<Vec<_>>();
    let mut output = drink_sources_report(registries, state, &sources).unwrap_or_else(|| {
        let mut output = String::from("No drinkable source at your current location.\n");
        super::water_sight_report(registries, state, &mut output);
        output.push_str("Stand at a visible source and inspect 'drink' again, or search with 'trek DIRECTION CELLS [rugged] water'.\n");
        output.push_str(super::KNOWN_DESTINATION_GUIDANCE);
        output.push_str("To find either wet or dry natural springs, use 'trek DIRECTION CELLS [rugged] spring' (or 'trek via DIRECTION CELLS ... rugged spring'). For dry basins only, use 'trek DIRECTION CELLS [rugged] basin'; recharge is not guaranteed.\nFor portable water and rain collection under open sky, inspect 'water' or 'jar' for stone or ceramic jar construction and local collection choices.\n");
        output
    });
    output.push_str(&natural_spring_report(registries, state));
    output
}

pub(super) fn drink_sources_report(
    registries: &Registries,
    state: &AppState,
    sources: &[LocalDrinkSource],
) -> Option<String> {
    if sources.is_empty() {
        return None;
    }
    let mut output = String::from(
        "Drink here (drink N; drink N ML at a work boundary, or begin drink N ML to align):\n",
    );
    let direct = registries.survival().physiology().direct_consumption();
    let _ = writeln!(
        output,
        "  Drink portion: {}-{} mL; a smaller sip must empty the selected finite source.",
        milliliters(direct.minimum_drink_volume()),
        milliliters(direct.maximum_drink_volume())
    );
    for (index, source) in sources.iter().enumerate() {
        let celsius = celsius(source.temperature());
        let portion = match preview_drink_store_portion(registries, state, source.store()) {
            Ok(Some(volume)) => format!("drink {} mL", milliliters(volume)),
            Ok(None) => "hydration satisfied".to_owned(),
            Err(error) => format!("unavailable: {}", errors::work_start_error(error)),
        };
        let record = state
            .fluid()
            .get_store(source.store())
            .expect("visible local drinking source");
        let source_name = crate::text_play::water::name(
            state,
            record,
            crate::text_play::water::is_local_basin(registries, state, record),
        );
        let _ = writeln!(
            output,
            "  {}. {} mL available | {} C | {source_name} | preview: {portion}",
            index + 1,
            milliliters(source.available_volume()),
            celsius,
        );
    }
    Some(output)
}

/// Only the co-located natural pool is assessed. This is a conditional
/// planning aid, not a promise of future rainfall or automatic absorption.
pub(super) fn natural_spring_report(registries: &Registries, state: &AppState) -> String {
    let Some(surface) = assess_player_local_natural_spring(state) else {
        return String::new();
    };
    let mut report = spring_supply_label(
        surface,
        registries.survival().physiology().hydration_loss_per_tick(),
    );
    if state.logistics().player().is_some_and(|player| {
        !deep_hearth::world::has_open_sky(registries, state, player.position())
    }) {
        report.push_str("Covered basin: weather-driven recharge is blocked. Retained snow can thaw; connected water can still enter. Inspect 'water'.\n");
    }
    if let Some(snow) =
        deep_hearth::world::assess_player_local_snowpack(state).filter(|snow| !snow.is_zero())
    {
        let _ = writeln!(
            report,
            "Frozen basin snow: {} mL water equivalent | not drinkable until thaw.",
            milliliters(snow)
        );
    }
    report
}

fn spring_supply_label(surface: Volume, resting_hydration_loss_per_tick: Volume) -> String {
    if surface.is_zero() {
        return "Dry natural spring basin here: no surface water to drink. Retained soil water may return on cool fronts, and exposed basins can catch limited rainfall. Do not count on immediate refilling; seek another source.\n".to_owned();
    }
    let rate = resting_hydration_loss_per_tick.microliters();
    if rate == 0 {
        return format!(
            "Natural spring here: {} mL of finite surface water.\n",
            milliliters(surface)
        );
    }
    format!(
        "Natural spring supply: {} mL, equivalent to {} of hydration loss at rest. This is finite water, not a daily yield; work uses more. Soil exchange and exposed rainfall can change the visible amount.\n",
        milliliters(surface),
        runway_label(Some(surface.microliters() / rate)),
    )
}

/// Exact-local custody remains inspectable even when darkness conceals the sightline.
pub(super) fn loose_drop_report(
    registries: &Registries,
    state: &AppState,
    output: &mut String,
) -> bool {
    let mut found = false;
    for drop in available_player_world_drops(registries, state) {
        if !found {
            output.push_str("Loose drops at your position:\n");
            found = true;
        }
        let pickup = if drop.requires_deliberate_pickup() {
            "load with gather"
        } else if drop.automatic_pickup_preflight_ready() {
            "automatic pickup currently eligible"
        } else if !drop.automatic_pickup_ready() {
            "self-pickup delay active"
        } else {
            "automatic pickup currently blocked"
        };
        let _ = writeln!(
            output,
            "  {} (loose drop) here at {} | {} g | {} C | {pickup}",
            name(registries, drop.commodity()),
            super::pos(drop.position()),
            grams(drop.mass()),
            celsius(drop.temperature()),
        );
    }
    found
}

pub fn gather_options(
    registries: &Registries,
    state: &AppState,
    options: &[PlayerSurfaceGatheringOption],
) -> String {
    let mut output = String::new();
    if options.is_empty() {
        output.push_str("No gatherable source at your current location.\n");
        super::surface_sight_report(registries, state, &mut output);
        output.push_str("Stand at a visible resource and inspect 'gather' again, or search with 'trek DIRECTION CELLS [rugged] forage' or 'trek DIRECTION CELLS [rugged] find NAME'.\n");
        output.push_str(super::KNOWN_DESTINATION_GUIDANCE);
        return output;
    }
    output.push_str("Gather here (gather N, optional grams to 0.001 g or max; 'work gather N [grams|max]' starts and waits for one batch; 'gather N total GRAMS' collects a target across up to 32 batches):\n");
    for (index, option) in options.iter().copied().enumerate() {
        let batch = DefaultGatheringBatch::assess(registries, state, option);
        let mass = batch.request_mass();
        let duration = option
            .duration_for_mass(mass)
            .map(|span| activity::gathering_duration(span.value()))
            .unwrap_or_else(|| "unavailable".to_owned());
        let _ = writeln!(
            output,
            "  {}. {} | available {} g | batch limit {} g | default {} g | work {} for default{}",
            index + 1,
            name(registries, option.commodity()),
            grams(option.source_mass()),
            grams(option.maximum_mass_at(state)),
            grams(mass),
            duration,
            if option.hand_handling_blocker().is_some() {
                " | too hot for bare hands"
            } else if mass.is_zero() {
                " | no carrying space"
            } else {
                ""
            }
        );
        if let Ok(Some(food)) = option.food_value(registries, state) {
            let freshness = freshness_label(food.current_freshness());
            let _ = writeln!(
                output,
                "     Food: {:?}, {freshness}; {} gross dietary energy per {} g",
                food.category(),
                fire::energy_label(food.dietary_energy()),
                grams(food.batch_mass()),
            );
        }
        if mass < batch.suggested {
            let _ = writeln!(
                output,
                "     Default reduced from {} g to fit current work reserves (revalidated on use).",
                grams(batch.suggested)
            );
        } else if !mass.is_zero() {
            let (admission, no_affordable_portion) = match batch.affordable {
                Ok(affordable) if affordable.is_zero() => (
                    assess_player_surface_gathering_option_admission(
                        registries, state, option, mass,
                    ),
                    true,
                ),
                Ok(_) => (Ok(()), false),
                Err(error) => (Err(error), false),
            };
            if let Err(SurfaceGatheringError::PlayerWork(error)) = admission {
                let _ = writeln!(
                    output,
                    "     Default batch currently blocked: {}",
                    errors::work_blocker(&error),
                );
                if no_affordable_portion {
                    output.push_str(
                        "     No positive portion is affordable with current reserves.\n",
                    );
                }
            }
        }
    }
    if deep_hearth::logistics::assess_player_carrying(state).is_some_and(|load| {
        options
            .iter()
            .any(|option| option.source_mass() > load.capacity())
    }) {
        output.push_str("Bulk source: record a destination stockpile ID from 'storage', empty this commodity from your pack, then use 'haul gather N TOTAL_GRAMS LOAD_GRAMS to STOCKPILE_ID via DIRECTION CELLS ... [rugged]' for repeated physical gathering and delivery trips.\n");
    }
    if options
        .iter()
        .any(|option| option.maximum_mass_at(state).is_zero())
    {
        let _ = writeln!(
            output,
            "{}",
            crate::text_play::gathering::GATHER_STORAGE_GUIDANCE
        );
    }
    output
}

#[cfg(test)]
#[path = "provisions_tests.rs"]
mod tests;
