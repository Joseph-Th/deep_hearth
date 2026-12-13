//! Local campfire construction and finite fuel charging through the energy owner.

use std::fmt::Write as _;

use super::{quantity, storage, view};
use deep_hearth::content::ENERGY_STONE_RING_CAMPFIRE;
use deep_hearth::energy::{
    CombustionError, EnergyStoreAssemblyError, EnergyStoreDefinition, EnergyStoreId,
    ValidatedCombustion, validate_assemble_energy_store, validate_combust_stack_fuel,
    validate_combust_stack_fuel_fitting, validate_combust_stack_fuel_mass,
};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::{PlayerStockpileProjection, project_player_inventory};
use deep_hearth::{AppState, Registries};

pub fn energy_label(stored: deep_hearth::core::quantity::Energy) -> String {
    let nanojoules = stored.nanojoules();
    const NANOJOULES_PER_MEGAJOULE: u128 = 1_000_000_000_000_000;
    let fraction = format!("{:015}", nanojoules % NANOJOULES_PER_MEGAJOULE);
    let precision = fraction.trim_end_matches('0').len().max(3);
    format!(
        "{}.{} MJ",
        nanojoules / NANOJOULES_PER_MEGAJOULE,
        &fraction[..precision],
    )
}

pub(super) fn burn_runway_label(
    registries: &Registries,
    definition: deep_hearth::energy::EnergyStoreDefinitionId,
    stored: deep_hearth::core::quantity::Energy,
) -> String {
    match deep_hearth::energy::passive_dissipation_ticks_until_empty(registries, definition, stored)
    {
        Ok(Some(ticks)) if ticks.value() == 0 => "extinguished".to_owned(),
        Ok(Some(ticks)) => format!(
            "passive burn remaining ~{}",
            view::runway_label(Some(ticks.value()))
        ),
        _ => "burn duration not projected".to_owned(),
    }
}

fn campfires(state: &AppState, registries: &Registries) -> Vec<EnergyStoreId> {
    state
        .available_local_energy_stores()
        .filter(|store| {
            registries
                .energy()
                .get_store(store.definition())
                .is_some_and(|definition| {
                    definition.combustion_profile().is_some() && definition.is_local_warmth_source()
                })
        })
        .map(|store| store.id())
        .collect()
}

fn projected_burn_label(
    registries: &Registries,
    state: &AppState,
    id: EnergyStoreId,
    charge: &ValidatedCombustion,
) -> String {
    let Some(store) = state.energy().get_store(id) else {
        return "burn duration not projected".to_owned();
    };
    let Some(stored) = store.stored().checked_add(charge.released_energy()) else {
        return "burn duration not projected".to_owned();
    };
    burn_runway_label(registries, store.definition(), stored)
}

pub(super) fn assembly_blocker(registries: &Registries, error: EnergyStoreAssemblyError) -> String {
    match error {
        EnergyStoreAssemblyError::PlayerBusy => super::errors::BUSY_WORK_GUIDANCE.to_owned(),
        EnergyStoreAssemblyError::PreparedStrikeActive => {
            "Cancel the prepared strike with 'cancel' before assembling energy storage.".to_owned()
        }
        EnergyStoreAssemblyError::PlayerAirborne => {
            "Stand on fixed footing before assembling energy storage; use 'wait 10' to settle if moving.".to_owned()
        }
        EnergyStoreAssemblyError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EnergyStoreAssemblyError::AssemblyMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand assembly",
        ),
        other => other.to_string(),
    }
}

pub(super) fn fuel_blocker(registries: &Registries, error: CombustionError) -> String {
    match error {
        CombustionError::InsufficientThermalCapacity {
            stored,
            released,
            capacity,
            ..
        } => format!(
            "fire has {} stored / {} capacity; this charge adds {}. Specify a smaller charge in grams or let it burn down before adding fuel",
            energy_label(stored),
            energy_label(capacity),
            energy_label(released),
        ),
        CombustionError::InsufficientFuel {
            available,
            required,
            ..
        } => format!(
            "selected fuel stack has {} g; one charge needs {} g",
            view::grams(available),
            view::grams(required),
        ),
        CombustionError::ChargeMassExceedsMaximum { requested, maximum } => format!(
            "requested {} g exceeds the maximum charge of {} g",
            view::grams(requested),
            view::grams(maximum)
        ),
        CombustionError::FractionalChargeTooSmall { available } if available.is_zero() => {
            "fuel charge must be greater than zero grams".to_owned()
        }
        CombustionError::UnsupportedFuel { fuel, .. } => format!(
            "selected {} is not accepted fuel for this store; use 'fire' to see eligible local and carried stacks for campfires, or 'thermal' for other stores",
            view::name(registries, fuel)
        ),
        CombustionError::NoCombustionProfile { .. } => {
            "selected store does not burn solid fuel; inspect 'thermal' for its role and select a fueled store".to_owned()
        }
        CombustionError::PlayerBusy => {
            "finish active work with 'wait finish' before tending fuel".to_owned()
        }
        CombustionError::ImpureFuel { fuel } => format!(
            "selected {} stack contains impurities; this fire needs pure fuel",
            registries
                .materials()
                .commodity_name(fuel)
                .unwrap_or("unidentified material"),
        ),
        CombustionError::FuelTooHot {
            fuel,
            temperature,
            maximum,
        } => view::unsafe_handling_material(registries, fuel, temperature, maximum, "hand fueling"),
        other => other.to_string(),
    }
}

/// Both fire and workshop discovery use the same exact-stack combustion admission.
pub(super) fn append_fuel_choices(
    registries: &Registries,
    state: &AppState,
    id: EnergyStoreId,
    definition: &EnergyStoreDefinition,
    source: (&PlayerStockpileProjection, Option<usize>),
    command_prefix: &str,
    output: &mut String,
) {
    let (carried, container) = source;
    for profile in definition.combustion_profiles() {
        let material = registries
            .materials()
            .commodity_name(profile.fuel())
            .unwrap_or("unidentified material");
        let _ = writeln!(
            output,
            "     Fuel: up to {} g {material} per charge",
            view::grams(profile.fuel_mass()),
        );
        let mut matching = false;
        for (index, stack) in carried
            .stacks()
            .iter()
            .enumerate()
            .filter(|(_, stack)| stack.commodity() == profile.fuel())
        {
            matching = true;
            let stack_index = match container {
                Some(c) => format!("{c}:{}", index + 1),
                None => (index + 1).to_string(),
            };
            let choice = match validate_combust_stack_fuel_fitting(
                registries,
                state,
                id,
                carried.stockpile(),
                stack,
            ) {
                Ok(charge) => {
                    let mut choice =
                        if charge.consumed_mass() < stack.mass().min(profile.fuel_mass()) {
                            format!(
                                "{command_prefix} {stack_index} {} (capacity-limited top-up, {})",
                                view::grams(charge.consumed_mass()),
                                energy_label(charge.released_energy()),
                            )
                        } else {
                            format!(
                                "{command_prefix} {stack_index} ({} g, {})",
                                view::grams(charge.consumed_mass()),
                                energy_label(charge.released_energy()),
                            )
                        };
                    if definition.is_local_warmth_source() {
                        let _ = write!(
                            choice,
                            " | after charge: {}",
                            projected_burn_label(registries, state, id, &charge)
                        );
                    }
                    choice
                }
                Err(error) => format!(
                    "stack {stack_index} blocked: {}",
                    fuel_blocker(registries, error),
                ),
            };
            let _ = writeln!(
                output,
                "       {choice} | {} C",
                view::celsius(stack.temperature())
            );
        }
        if !matching {
            if let Some(c) = container {
                let _ = writeln!(output, "       no matching stack in container {c}");
            } else {
                output.push_str("       no matching carried stack\n");
            }
        }
    }
}

pub fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let source = inventory.carried().stockpile();
    let definition = registries
        .energy()
        .get_store(ENERGY_STONE_RING_CAMPFIRE)
        .ok_or("built-in campfire has no definition")?;
    let mut output = String::new();
    let placement =
        validate_assemble_energy_store(registries, state, ENERGY_STONE_RING_CAMPFIRE, source);
    let missing_material = match &placement {
        Err(EnergyStoreAssemblyError::InsufficientMaterial { commodity, .. }) => Some(*commodity),
        _ => None,
    };
    let mut ready = placement.is_ok();
    let _ = writeln!(
        output,
        "Campfire construction (build-fire): {}",
        match placement {
            Ok(_) => "ready".to_owned(),
            Err(error) => format!("blocked: {}", assembly_blocker(registries, error)),
        },
    );
    for (index, pile) in inventory.local_containers().iter().enumerate() {
        if validate_assemble_energy_store(
            registries,
            state,
            ENERGY_STONE_RING_CAMPFIRE,
            pile.stockpile(),
        )
        .is_ok()
        {
            ready = true;
            let _ = writeln!(output, "  build-fire from {} | ready", index + 1);
        }
    }
    for input in definition
        .assembly_profile()
        .ok_or("campfire has no physical assembly")?
        .inputs()
    {
        let material = registries
            .materials()
            .commodity_name(input.commodity())
            .unwrap_or("unidentified material");
        let _ = writeln!(
            output,
            "  Requires {} g {material}",
            view::grams(input.mass()),
        );
    }
    output.push_str("Local fires (feed-fire FIRE STACK|C:STACK [grams]):\n");
    let mut count = 0;
    for id in campfires(state, registries) {
        count += 1;
        let record = state
            .energy()
            .get_store(id)
            .ok_or("local fire disappeared")?;
        let definition = registries
            .energy()
            .get_store(record.definition())
            .ok_or("local fire has no authored definition")?;
        let _ = writeln!(
            output,
            "  {count}. {} | {} stored / {} capacity | {} | stable store ID {}",
            definition.name(),
            energy_label(record.stored()),
            energy_label(definition.capacity()),
            burn_runway_label(registries, record.definition(), record.stored()),
            id.value(),
        );
        append_fuel_choices(
            registries,
            state,
            id,
            definition,
            (inventory.carried(), None),
            &format!("feed-fire {count}"),
            &mut output,
        );
        for (index, pile) in inventory.local_containers().iter().enumerate() {
            append_fuel_choices(
                registries,
                state,
                id,
                definition,
                (pile, Some(index + 1)),
                &format!("feed-fire {count}"),
                &mut output,
            );
        }
    }
    if count > 0 {
        output.push_str("Use 'plan-feed-fire FIRE STACK|C:STACK [grams]' to preview a fuel charge without burning it. Forecasts assume no further fuel or energy transfers; they do not guarantee comfort.\n");
        output.push_str("Use 'recover-energy' to inspect recovery readiness and 'wait empty ID' to watch passive emptying; use stable store IDs, not fire row numbers.\n");
    }
    if count == 0 {
        output.push_str("  (none at your current location)\n");
        view::campfire_sight_report(registries, state, &mut output);
        if !ready && let Some(commodity) = missing_material {
            view::matching_surface_sight_report(
                registries,
                state,
                |candidate| candidate == commodity,
                "Visible campfire construction material",
                &mut output,
            );
            let material = view::name(registries, commodity);
            let _ = writeln!(
                output,
                "Stand at a visible {material} source and inspect 'gather', or search with 'trek DIRECTION CELLS [rugged] find {material}'."
            );
        }
        output.push_str("  Once built, the campfire accepts these fuel charges (actual admission depends on the stack and remaining capacity):\n");
        for profile in definition.combustion_profiles() {
            let material = view::name(registries, profile.fuel());
            let _ = writeln!(
                output,
                "     Fuel: up to {} g {material} per charge",
                view::grams(profile.fuel_mass()),
            );
        }
    }
    let missing_fuel = !storage::stacks(&inventory).any(|(_, stack)| {
        definition
            .combustion_profile_for(stack.commodity())
            .is_some()
    });
    if missing_fuel {
        view::campfire_fuel_sight_report(registries, state, definition, &mut output);
    }
    if count == 0 || missing_fuel {
        output.push_str(view::KNOWN_DESTINATION_GUIDANCE);
    }
    Ok(output)
}

pub fn build(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let source = match args {
        [] => "pack",
        ["from", source] => *source,
        _ => return Err("usage: build-fire [from CONTAINER]".to_owned()),
    };
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = storage::destination(&inventory, source)?;
    let id = validate_assemble_energy_store(registries, state, ENERGY_STONE_RING_CAMPFIRE, source)
        .map_err(|error| {
            let missing_material =
                matches!(error, EnergyStoreAssemblyError::InsufficientMaterial { .. });
            let mut message = assembly_blocker(registries, error);
            if missing_material {
                message.push_str(
                    ". Inspect 'fire' for local construction choices and visible material sources.",
                );
            }
            message
        })?
        .commit(state)
        .map_err(|error| error.to_string())?;
    let local_number = campfires(state, registries)
        .iter()
        .position(|&fire| fire == id)
        .map(|index| format!(" (local fire {})", index + 1))
        .unwrap_or_default();
    Ok(format!(
        "Built a stone-ring campfire{local_number}. Stable store ID {} for 'recover-energy' or 'wait empty'; use the listed 'feed-fire' choices below to charge it.\n",
        id.value()
    ))
}

pub fn fuel(
    registries: &Registries,
    state: &mut AppState,
    fire_index: usize,
    stack_index: &str,
    grams: Option<&str>,
    preview: bool,
) -> Result<String, String> {
    let store = *campfires(state, registries)
        .get(fire_index.checked_sub(1).ok_or("fire indices start at 1")?)
        .ok_or("no local campfire at that index; use 'fire' for current local fire numbers")?;
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let stack = storage::stack(&inventory, stack_index)?;
    let commodity = stack.commodity();
    let material = registries
        .materials()
        .commodity_name(commodity)
        .unwrap_or("unidentified material")
        .to_owned();
    let charge = validate_fuel_charge(registries, state, store, stack, grams)?;
    let mass = view::grams(charge.consumed_mass());
    if preview {
        return Ok(format!(
            "Would burn {mass} g {material}, releasing {} | after charge: {}. No fuel consumed. Forecast assumes no further fuel or energy transfers; comfort is not guaranteed.\n",
            energy_label(charge.released_energy()),
            projected_burn_label(registries, state, store, &charge),
        ));
    }
    charge.commit(state).map_err(|error| error.to_string())?;
    let energy = state
        .energy()
        .get_store(store)
        .ok_or("campfire disappeared after fueling")?
        .stored();
    let report = format!(
        "Burned {mass} g {material} in the campfire; thermal store now has {}.\n",
        energy_label(energy),
    );
    Ok(report + &catalog(registries, state)?)
}

pub(super) fn validate_fuel_charge(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    stack: &MaterialStackProjection,
    grams: Option<&str>,
) -> Result<ValidatedCombustion, String> {
    let charge = match grams {
        Some(grams) => validate_combust_stack_fuel_mass(
            registries,
            state,
            store,
            stack.stockpile(),
            stack,
            quantity::parse_decimal_grams(grams, "fuel charge")?,
        ),
        None => validate_combust_stack_fuel(registries, state, store, stack.stockpile(), stack),
    };
    charge.map_err(|error| fuel_blocker(registries, error))
}

#[cfg(test)]
#[path = "fire_tests.rs"]
mod tests;
