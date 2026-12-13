//! Player-facing carried inventory, quick-access labels, and co-located storage readouts.

use std::fmt::Write as _;

use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::{
    PlayerActiveSelection, PlayerStockpileProjection, project_player_inventory,
    project_player_jump_rise_bound,
};
use deep_hearth::survival::assess_food_stack_freshness;
use deep_hearth::{AppState, Registries};

use super::{celsius, freshness_label, grams, name, stockpile_capacity_label};

/// Reveal a mixed-cohort distinction without pretending the player knows an exact assay.
fn composition_hint(stack: &MaterialStackProjection) -> &'static str {
    if stack.composition().pure_material().is_some() {
        ""
    } else {
        " | mixed material"
    }
}

/// Every displayed food cohort has its own persisted storage age. Use the
/// survival owner's current projection, not a commodity-wide shelf-life guess.
fn food_freshness_hint(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
) -> Result<String, String> {
    if registries.survival().get_food(stack.commodity()).is_none() {
        return Ok(String::new());
    }
    let freshness = assess_food_stack_freshness(registries, state, stack)
        .map_err(|error| format!("cannot assess food stack freshness: {error:?}"))?;
    Ok(format!(" | {}", freshness_label(freshness)))
}

/// A shared description for inventory, storage and process feed projections.
pub(in crate::text_play) fn stack_description(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
) -> Result<String, String> {
    Ok(format!(
        "{} | {} g | {} C{}{}{}",
        name(registries, stack.commodity()),
        grams(stack.mass()),
        celsius(stack.temperature()),
        super::particle_size_hint(stack),
        composition_hint(stack),
        food_freshness_hint(registries, state, stack)?,
    ))
}

/// Resolve both the hand label and whether its selected material is carried.
/// The status readout uses the same physical inventory projection for its food hint.
pub(super) fn hand_status(
    registries: &Registries,
    state: &AppState,
    selected: Option<PlayerActiveSelection>,
) -> (String, bool) {
    let projection = matches!(selected, Some(PlayerActiveSelection::Material(_)))
        .then(|| project_player_inventory(registries, state).ok())
        .flatten();
    hand_status_with_carried(
        registries,
        state,
        selected,
        projection.as_ref().map(|inventory| inventory.carried()),
    )
}

/// Reuse the exact carried projection when it is already available, avoiding
/// one complete inventory and local-container projection per hotbar slot.
pub(super) fn hand_status_with_carried(
    registries: &Registries,
    state: &AppState,
    selected: Option<PlayerActiveSelection>,
    carried: Option<&PlayerStockpileProjection>,
) -> (String, bool) {
    match selected {
        None => ("empty".to_owned(), false),
        Some(PlayerActiveSelection::Material(material)) => {
            let present = carried.is_some_and(|stockpile| {
                stockpile
                    .stacks()
                    .iter()
                    .any(|stack| stack.commodity() == material)
            });
            let label = if present {
                name(registries, material).to_owned()
            } else {
                format!("{} (none carried)", name(registries, material))
            };
            (label, present)
        }
        Some(PlayerActiveSelection::Equipment(equipment)) => (
            state
                .equipment()
                .get_equipment(equipment)
                .and_then(|record| registries.equipment().get_equipment(record.definition()))
                .map_or_else(
                    || format!("equipment #{}", equipment.value()),
                    |definition| definition.name().to_owned(),
                ),
            false,
        ),
    }
}

pub fn hand_label(
    registries: &Registries,
    state: &AppState,
    selected: Option<PlayerActiveSelection>,
) -> String {
    hand_status(registries, state, selected).0
}

pub fn inventory(registries: &Registries, state: &AppState) -> Result<String, String> {
    let projection =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let mut output = String::new();
    let carried = projection.carried();
    let _ = writeln!(
        output,
        "Carried matter: {}",
        stockpile_capacity_label(carried),
    );
    let load = projection.carrying();
    let _ = writeln!(
        output,
        "Total carried load: {} g / {} g (equipment {} g)",
        grams(load.stored()),
        grams(load.capacity()),
        grams(load.equipment())
    );
    if let Some(jar) = state
        .logistics()
        .carried_water_jar()
        .and_then(|id| state.fluid().get_store(id))
    {
        let _ = writeln!(
            output,
            "Carried {} water jar: {} / {} mL | {} g actual load | {} g pack capacity reserved",
            if jar.is_travel_water_jar() {
                "stone travel"
            } else if jar.is_stone_water_jar() {
                "stone"
            } else {
                "ceramic"
            },
            super::milliliters(jar.stored_volume()),
            super::milliliters(jar.capacity()),
            grams(load.water_jar()),
            grams(jar.jar_reserved_mass().expect("valid water jar"))
        );
    }
    if let Some(height) = project_player_jump_rise_bound(registries, state) {
        let _ = writeln!(
            output,
            "Unobstructed jump rise bound: {} mm",
            height.micrometers() / 1_000
        );
    }
    if carried.stacks().is_empty() {
        output.push_str("  (empty)\n");
    }
    for (index, stack) in carried.stacks().iter().enumerate() {
        let _ = writeln!(
            output,
            "  {}. {}",
            index + 1,
            stack_description(registries, state, stack)?,
        );
    }
    for (index, equipment) in projection.equipment().iter().enumerate() {
        let _ = writeln!(
            output,
            "Carried equipment {}: {} | {} g | condition {}%",
            index + 1,
            registries
                .equipment()
                .get_equipment(equipment.definition())
                .map_or("unidentified equipment", |definition| definition.name()),
            grams(equipment.mass()),
            equipment.condition().parts_per_million() / 10_000,
        );
    }
    let _ = writeln!(
        output,
        "Active quick slot: {}",
        projection.active_quick_access_slot().index() + 1,
    );
    for (index, selection) in projection.quick_access_slots().iter().enumerate() {
        let _ = writeln!(
            output,
            "  slot {}: {}",
            index + 1,
            hand_status_with_carried(registries, state, *selection, Some(carried)).0
        );
    }
    for (index, local) in projection.local_containers().iter().enumerate() {
        let storage_name = local
            .storage_definition()
            .and_then(|definition| registries.storage().get(definition))
            .map_or("open ground stockpile", |definition| definition.name());
        let _ = writeln!(
            output,
            "Local storage {}: {} | {}",
            index + 1,
            storage_name,
            stockpile_capacity_label(local),
        );
        for (stack_index, stack) in local.stacks().iter().enumerate() {
            let _ = writeln!(
                output,
                "    {}. {}",
                stack_index + 1,
                stack_description(registries, state, stack)?,
            );
        }
    }
    Ok(output)
}
