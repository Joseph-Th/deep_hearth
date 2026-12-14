//! Actor-local assembly, pickup, recovery, and held-tool selection using canonical owners.

mod lifecycle;

pub(super) use lifecycle::{ServiceOrder, upgrade};

use std::fmt::Write as _;

use super::view;
use deep_hearth::capability::CapabilityValue;
use deep_hearth::equipment::{
    EquipmentAssemblyError, EquipmentDefinitionId, PlayerEquipmentAssemblyAvailability,
    player_equipment_assembly_options, validate_assemble_equipment, validate_disassemble_equipment,
    validate_player_disassemble_equipment,
};
use deep_hearth::logistics::{
    PlayerActiveSelection, project_player_inventory, validate_pickup_equipment,
    validate_set_active_selection,
};
use deep_hearth::{AppState, Registries};

pub(super) fn local_stationary(state: &AppState) -> Vec<deep_hearth::equipment::EquipmentId> {
    state
        .available_local_equipment()
        .filter(|record| !state.logistics().is_equipment_carried(record.id()))
        .map(|record| record.id())
        .collect()
}

fn tool_name<'a>(
    registries: &'a Registries,
    definition: deep_hearth::equipment::EquipmentDefinitionId,
) -> &'a str {
    registries
        .equipment()
        .get_equipment(definition)
        .map_or("unidentified equipment", |record| record.name())
}

/// Show authored limits, not permission to excavate a particular site.
fn append_nominal_mining_limits(
    registries: &Registries,
    id: EquipmentDefinitionId,
    output: &mut String,
) {
    let Some(definition) = registries.equipment().get_equipment(id) else {
        return;
    };
    let capabilities = definition.capabilities();
    for method in registries.mining().definitions() {
        if !method.supports_nominal_portable_provider(definition) {
            continue;
        }
        if let (
            Some(CapabilityValue::Pressure(hardness)),
            Some(CapabilityValue::Mass(batch)),
            Some(CapabilityValue::MassFlow(flow)),
        ) = (
            capabilities.get_capability(method.max_hardness_capability()),
            capabilities.get_capability(method.max_batch_mass_capability()),
            capabilities.get_capability(method.mass_flow_capability()),
        ) {
            let _ = writeln!(
                output,
                "     Nominal {}: hardness up to {} Pa | batch up to {} g | {} mg/s (site and condition still matter)",
                method.name(),
                hardness.pascals(),
                view::grams(batch),
                flow.milligrams_per_second(),
            );
        }
    }
}

/// Equipment is assembled rather than produced by a manual material recipe.
pub(super) fn append_assembly_search_matches(
    registries: &Registries,
    query: &str,
    output: &mut String,
) {
    let choices = registries
        .equipment()
        .definitions()
        .filter(|definition| {
            definition.assembly_profile().is_some()
                && definition.name().to_ascii_lowercase().contains(query)
        })
        .map(|definition| super::infrastructure::equipment_label(registries, definition))
        .collect::<Vec<_>>();
    if !choices.is_empty() {
        let _ = writeln!(
            output,
            "Matching equipment assembly: {}. Inspect 'gear find {query}' for requirements and current readiness.",
            choices.join(" / ")
        );
    }
}

fn append_material_recipe_routes(
    registries: &Registries,
    commodity: deep_hearth::material::CommodityKey,
    name: &str,
    output: &mut String,
) {
    let producers = registries
        .crafting()
        .manual_producers(commodity)
        .filter_map(|recipe| {
            let process = registries.production().get_process(recipe.process())?;
            Some(format!("{} ({})", process.name(), recipe.process().value()))
        })
        .collect::<Vec<_>>();
    if !producers.is_empty() {
        let _ = writeln!(
            output,
            "       Manual recipe routes: {}. Inspect 'recipes find {name}' for inputs and admission guidance.",
            producers.join(" / ")
        );
    }
    let powered = registries
        .crafting()
        .manual_producers(commodity)
        .flat_map(|recipe| registries.crafting().powered_variants(recipe.process()))
        .filter_map(|variant| {
            let process = registries.production().get_process(variant.process())?;
            Some(format!(
                "{} ({})",
                process.name(),
                variant.process().value()
            ))
        })
        .collect::<Vec<_>>();
    if !powered.is_empty() {
        let _ = writeln!(
            output,
            "       Powered recipe routes: {}. Inspect 'workshop find {name}' for inputs and admission guidance.",
            powered.join(" / ")
        );
    }
    let thermal = deep_hearth::thermal::player_thermal_recipes(registries)
        .into_iter()
        .filter(|recipe| recipe.output == commodity && !recipe.inputs.contains(&commodity))
        .filter_map(|recipe| {
            let process = registries.production().get_process(recipe.process)?;
            Some(format!("{} ({})", process.name(), recipe.process.value()))
        })
        .collect::<Vec<_>>();
    if !thermal.is_empty() {
        let _ = writeln!(
            output,
            "       Thermal recipe routes: {}. Inspect 'thermal find {name}' for inputs and admission guidance.",
            thermal.join(" / ")
        );
    }
    if producers.is_empty() && powered.is_empty() && thermal.is_empty() {
        let _ = writeln!(
            output,
            "       Acquisition: inspect 'materials {name}' for authored sources."
        );
    }
}

fn assembly_catalog(
    registries: &Registries,
    state: &AppState,
    source: deep_hearth::inventory::StockpileId,
    source_label: &str,
    show_all: bool,
    query: Option<&str>,
    output: &mut String,
) -> Result<usize, String> {
    let options = player_equipment_assembly_options(registries, state, source)
        .map_err(|error| error.to_string())?;
    let mut count = 0;
    for option in &options {
        if !option.has_usable_materials() && !show_all {
            continue;
        }
        if let Some(query) = query
            && !option.name().to_ascii_lowercase().contains(query)
            && !option.inputs().iter().any(|input| {
                registries
                    .materials()
                    .commodity_name(input.commodity())
                    .is_some_and(|name| name.to_ascii_lowercase().contains(query))
            })
        {
            continue;
        }
        count += 1;
        let _ = write!(
            output,
            "  {}. {}{source_label} | {} g | ",
            option.definition().value(),
            option.name(),
            view::grams(option.embodied_mass())
        );
        match option.availability() {
            PlayerEquipmentAssemblyAvailability::Ready => output.push_str("ready"),
            PlayerEquipmentAssemblyAvailability::Blocked(error) => {
                let _ = write!(
                    output,
                    "blocked: {}",
                    assembly_blocker(registries, error.clone())
                );
            }
            PlayerEquipmentAssemblyAvailability::MissingMaterial {
                commodity,
                available,
                required,
            } => {
                let name = registries
                    .materials()
                    .commodity_name(*commodity)
                    .unwrap_or("unidentified material");
                let _ = write!(
                    output,
                    "needs {} g {} (have {} g)",
                    view::grams(*required),
                    name,
                    view::grams(*available)
                );
            }
            PlayerEquipmentAssemblyAvailability::MaterialTooHot {
                commodity,
                temperature,
                maximum,
            } => {
                let name = registries
                    .materials()
                    .commodity_name(*commodity)
                    .unwrap_or("unidentified material");
                let _ = write!(
                    output,
                    "{} too hot: {} C, maximum {} C",
                    name,
                    view::celsius(*temperature),
                    view::celsius(*maximum)
                );
            }
        }
        output.push('\n');
        if show_all {
            append_nominal_mining_limits(registries, option.definition(), output);
            for material in option.inputs() {
                let name = registries
                    .materials()
                    .commodity_name(material.commodity())
                    .unwrap_or("unidentified material");
                let _ = writeln!(
                    output,
                    "     Requires {} g {name}",
                    view::grams(material.mass())
                );
                if query.is_some() {
                    append_material_recipe_routes(registries, material.commodity(), name, output);
                }
            }
        }
    }

    Ok(count)
}

pub fn catalog(
    registries: &Registries,
    state: &AppState,
    show_all: bool,
    query: Option<&str>,
) -> Result<String, String> {
    let query = query.map(str::to_ascii_lowercase);
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let mut output = String::from("Assembly (assemble DEFINITION_ID [from CONTAINER]):\n");
    let mut count = assembly_catalog(
        registries,
        state,
        inventory.carried().stockpile(),
        "",
        show_all,
        query.as_deref(),
        &mut output,
    )?;
    for (i, pile) in inventory.local_containers().iter().enumerate() {
        if pile.stacks().is_empty() {
            continue;
        }
        count += assembly_catalog(
            registries,
            state,
            pile.stockpile(),
            &format!(" from {}", i + 1),
            query.is_some(),
            query.as_deref(),
            &mut output,
        )?;
    }
    if count == 0 {
        if let Some(query) = query {
            let _ = writeln!(
                output,
                "  No assembly definitions match '{query}'. For crafted materials, inspect 'recipes find {query}'."
            );
        } else {
            output.push_str("  None available from carried or local stored materials. Use 'gear find NAME' or 'gear all' to inspect requirements.\n");
        }
    } else if !show_all && query.is_none() {
        output.push_str("  Assemblies without sufficient usable materials are hidden. Use 'gear find NAME' or 'gear all' to inspect requirements.\n");
    }
    output.push_str("Local stationary gear (take N, recover N [to CONTAINER]):\n");
    let local = local_stationary(state);
    if local.is_empty() {
        output.push_str("  (none)\n");
    }
    for (index, equipment) in local.iter().enumerate() {
        let record = state
            .equipment()
            .get_equipment(*equipment)
            .ok_or("local equipment projection contains missing record")?;
        let _ = writeln!(
            output,
            "  {}. {} | {} g | condition {}%",
            index + 1,
            tool_name(registries, record.definition()),
            view::grams(record.embodied_mass()),
            record.condition().parts_per_million() / 10_000,
        );
        match validate_pickup_equipment(registries, state, *equipment) {
            Ok(_) => {
                let _ = writeln!(output, "     take {}: ready", index + 1);
            }
            Err(error) => {
                let _ = writeln!(output, "     take {}: blocked: {error}", index + 1);
            }
        }
        for (i, pile) in inventory.local_containers().iter().enumerate() {
            if validate_disassemble_equipment(registries, state, *equipment, pile.stockpile())
                .is_ok()
            {
                let _ = writeln!(output, "     recover {} to {}: ready", index + 1, i + 1);
            }
        }
        match validate_player_disassemble_equipment(registries, state, *equipment) {
            Ok(_) => {
                let _ = writeln!(output, "     recover {}: ready", index + 1);
            }
            Err(error) => {
                let _ = writeln!(output, "     recover {}: blocked: {error}", index + 1);
            }
        }
    }
    lifecycle::catalog(registries, state, &local, &mut output)?;
    Ok(output)
}

fn assembly_blocker(registries: &Registries, error: EquipmentAssemblyError) -> String {
    match error {
        EquipmentAssemblyError::PlayerBusy => super::errors::BUSY_WORK_GUIDANCE.to_owned(),
        EquipmentAssemblyError::PreparedStrikeActive => {
            "Cancel the prepared strike with 'cancel' before assembling equipment.".to_owned()
        }
        EquipmentAssemblyError::PlayerAirborne => {
            "Stand on fixed footing before assembling equipment; use 'wait 10' to settle if moving."
                .to_owned()
        }
        EquipmentAssemblyError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EquipmentAssemblyError::AssemblyMaterialTooHot {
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

pub fn assemble(
    registries: &Registries,
    state: &mut AppState,
    index: usize,
    source: Option<&str>,
    equip_now: bool,
) -> Result<String, String> {
    let definition = u32::try_from(index)
        .ok()
        .filter(|id| *id != 0)
        .map(EquipmentDefinitionId::new)
        .ok_or("equipment definition is not in the assembly catalog")?;
    let name = tool_name(registries, definition);
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = super::storage::destination(&inventory, source.unwrap_or("pack"))?;
    let id = validate_assemble_equipment(registries, state, definition, source)
        .map_err(|error| assembly_blocker(registries, error))?
        .commit(state)
        .map_err(|error| error.to_string())?;
    if equip_now {
        return Ok(pick_up_assembled_tool(registries, state, id, name));
    }
    let mut receipt = format!("Assembled {name} at your current location, not in your pack.\n");
    if let Some(index) = local_stationary(state).iter().position(|item| *item == id) {
        let number = index + 1;
        match validate_pickup_equipment(registries, state, id) {
            Ok(_) => {
                let _ = writeln!(
                    receipt,
                    "Local gear {number}: use 'take {number}' to carry it before leaving."
                );
            }
            Err(error) => {
                let _ = writeln!(receipt, "Local gear {number}: take blocked: {error}");
            }
        }
    }
    receipt.push_str("Inspect 'gear' for current local indices, use and recovery availability.\n");
    Ok(receipt)
}

// Assembly has already committed. Report any subsequent custody or selection
// blocker as a partial success rather than inviting a duplicate assembly.
fn pick_up_assembled_tool(
    registries: &Registries,
    state: &mut AppState,
    id: deep_hearth::equipment::EquipmentId,
    name: &str,
) -> String {
    if let Err(error) = pickup_id(registries, state, id) {
        return format!(
            "Assembled {name} at your current location, not in your pack. Pickup blocked: {error}. Inspect 'gear' before trying again.\n"
        );
    }
    match hold_id(registries, state, id) {
        Ok(()) => format!("Assembled and picked up {name}. Holding {name}.\n"),
        Err(error) => format!(
            "Assembled and picked up {name}. Holding blocked: {error}. Inspect 'inventory' before trying again.\n"
        ),
    }
}

fn pickup_id(
    registries: &Registries,
    state: &mut AppState,
    id: deep_hearth::equipment::EquipmentId,
) -> Result<(), String> {
    validate_pickup_equipment(registries, state, id)
        .map_err(|error| error.to_string())?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn hold_id(
    registries: &Registries,
    state: &mut AppState,
    id: deep_hearth::equipment::EquipmentId,
) -> Result<(), String> {
    validate_set_active_selection(
        registries,
        state,
        Some(PlayerActiveSelection::equipment(id)),
    )
    .map_err(|error| error.to_string())?
    .commit(state)
    .map_err(|error| error.to_string())?;
    Ok(())
}

pub fn take(registries: &Registries, state: &mut AppState, index: usize) -> Result<String, String> {
    let id = *local_stationary(state)
        .get(index.checked_sub(1).ok_or("indices begin at 1")?)
        .ok_or("no stationary equipment at that local index")?;
    let definition = state
        .equipment()
        .get_equipment(id)
        .ok_or("equipment disappeared")?
        .definition();
    pickup_id(registries, state, id)?;
    let name = tool_name(registries, definition);
    let carried_index = project_player_inventory(registries, state)
        .ok()
        .and_then(|inventory| {
            inventory
                .equipment()
                .iter()
                .position(|item| item.equipment() == id)
        });
    Ok(match carried_index {
        Some(index) => format!(
            "Picked up {name}. Use 'equip {}' to hold it (refresh 'inventory' if your carried gear changes).\n",
            index + 1
        ),
        None => format!("Picked up {name}. Inspect 'inventory' and use 'equip N' to hold it.\n"),
    })
}

pub fn equip(
    registries: &Registries,
    state: &mut AppState,
    index: usize,
) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let item = inventory
        .equipment()
        .get(index.checked_sub(1).ok_or("indices begin at 1")?)
        .ok_or("no carried equipment at that index")?;
    let id = item.equipment();
    let name = tool_name(registries, item.definition()).to_owned();
    hold_id(registries, state, id)?;
    Ok(format!("Holding {name}.\n"))
}

pub fn recover(
    registries: &Registries,
    state: &mut AppState,
    index: usize,
    destination: Option<&str>,
) -> Result<String, String> {
    let id = *local_stationary(state)
        .get(index.checked_sub(1).ok_or("indices begin at 1")?)
        .ok_or("no stationary equipment at that local index")?;
    let definition = state
        .equipment()
        .get_equipment(id)
        .ok_or("equipment disappeared")?
        .definition();
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let target = super::storage::destination(&inventory, destination.unwrap_or("pack"))?;
    let result = validate_disassemble_equipment(registries, state, id, target)
        .map_err(|error| error.to_string())?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Recovered {} into {} ({} surviving lots).\n",
        tool_name(registries, definition),
        if target == inventory.carried().stockpile() {
            "carried materials"
        } else {
            "selected local storage"
        },
        result.recovered_lots().len()
    ))
}
