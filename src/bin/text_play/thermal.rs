//! Expose authored ceramic and metal thermal batches through exact-local production.

use std::fmt::Write as _;

use deep_hearth::core::quantity::{Mass, Temperature};
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinition, EnergyStoreDefinitionId, EnergyStoreId,
    validate_assemble_energy_store, validate_combust_stack_fuel,
};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::material::{CommodityKey, MaterialPhase};
use deep_hearth::production::ProcessId;
use deep_hearth::thermal::{
    CastingResolutionError, MeltingResolutionError, PlayerThermalBatchError,
    SensibleCoolingResolutionError, SensibleHeatingResolutionError,
    validate_start_player_thermal_batch_from_stack,
};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, fire, quantity, view};

fn thermal_store(definition: &EnergyStoreDefinition) -> bool {
    definition.carrier() == EnergyCarrier::Thermal
        && (!definition.max_input_power().is_zero() || !definition.max_output_power().is_zero())
}

fn stores(registries: &Registries, state: &AppState) -> Vec<EnergyStoreId> {
    state
        .available_local_energy_stores()
        .filter(|record| {
            registries
                .energy()
                .get_store(record.definition())
                .is_some_and(|definition| {
                    thermal_store(definition) || definition.carrier() == EnergyCarrier::Electrical
                })
        })
        .map(|record| record.id())
        .collect()
}

struct ThermalRecipe {
    process: ProcessId,
    inputs: Vec<CommodityKey>,
    target: Temperature,
    require_hotter: bool,
}

fn thermal_recipes(registries: &Registries) -> Vec<ThermalRecipe> {
    let firing = registries
        .thermal()
        .sensible_heating_definitions()
        .filter_map(|definition| {
            let conversion = definition.firing_conversion()?;
            Some(ThermalRecipe {
                process: definition.process(),
                inputs: vec![conversion.input()],
                target: conversion.minimum_temperature(),
                require_hotter: false,
            })
        });
    let cooling = registries
        .thermal()
        .sensible_cooling_definitions()
        .map(|definition| ThermalRecipe {
            process: definition.process(),
            inputs: vec![definition.commodity()],
            target: definition.target_temperature(),
            require_hotter: true,
        });
    let melting = registries
        .thermal()
        .melting_definitions()
        .map(|definition| ThermalRecipe {
            process: definition.process(),
            inputs: definition
                .solid_forms()
                .iter()
                .map(|form| CommodityKey::new(definition.material(), *form))
                .collect(),
            target: registries
                .materials()
                .get_material(definition.material())
                .expect("authored melting material")
                .properties()
                .thermal()
                .melting_point()
                .expect("authored fusion temperature"),
            require_hotter: false,
        });
    let casting = registries
        .thermal()
        .casting_definitions()
        .map(|definition| ThermalRecipe {
            process: definition.process(),
            inputs: vec![CommodityKey::new(
                definition.material(),
                definition.liquid_form(),
            )],
            target: definition.output_temperature(),
            require_hotter: false,
        });
    firing
        .chain(cooling)
        .chain(melting)
        .chain(casting)
        .collect()
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = inventory.carried().stockpile();
    let mut out = String::from(
        "Thermal workshop: use 'gear find NAME' for stations, 'build-heat' for thermal stores, and 'power' for electrical supply.\n",
    );
    for definition in registries
        .energy()
        .definitions()
        .filter(|definition| thermal_store(definition) && definition.assembly_profile().is_some())
    {
        let id = definition.id();
        let readiness = validate_assemble_energy_store(registries, state, id, source);
        let _ = writeln!(
            out,
            "  build-heat {}: {} | {}",
            id.value(),
            definition.name(),
            readiness.map_or_else(
                |e| fire::assembly_blocker(registries, e),
                |_| "ready".to_owned()
            )
        );
        for input in definition
            .assembly_profile()
            .expect("ceramic store assembly")
            .inputs()
        {
            let _ = writeln!(
                out,
                "     Requires {} g {}",
                view::grams(input.mass()),
                registries
                    .materials()
                    .commodity_name(input.commodity())
                    .unwrap_or("unknown material")
            );
        }
    }
    let local_stores = stores(registries, state);
    out.push_str("Local heat stores (feed-heat STORE STACK):\n");
    for (i, id) in local_stores.iter().enumerate() {
        let store = state.energy().get_store(*id).expect("local energy store");
        let definition = registries
            .energy()
            .get_store(store.definition())
            .expect("authored store");
        let _ = writeln!(
            out,
            "  {}. {} | {} stored / {} capacity | {}",
            i + 1,
            definition.name(),
            fire::energy_label(store.stored()),
            fire::energy_label(definition.capacity()),
            if definition.combustion_profile().is_some() {
                fire::burn_runway_label(registries, store.definition(), store.stored())
            } else if definition.carrier() == EnergyCarrier::Electrical {
                "electrical supply".to_owned()
            } else if definition.max_output_power().is_zero() {
                "heat sink".to_owned()
            } else {
                "heat supply".to_owned()
            },
        );
        fire::append_fuel_choices(
            registries,
            state,
            *id,
            definition,
            inventory.carried(),
            &format!("feed-heat {}", i + 1),
            &mut out,
        );
    }
    if local_stores.is_empty() {
        out.push_str("  (none)\n");
    }
    out.push_str("Firing, cooling, melting and casting (heat PROCESS STACK|C:STACK STATION STORE [grams] [to CONTAINER]; stations use 'gear' indices, containers use 'storage' indices):\n");
    for recipe in thermal_recipes(registries) {
        let process = recipe.process;
        let name = registries
            .production()
            .get_process(process)
            .expect("authored thermal process")
            .name();
        let inputs = recipe
            .inputs
            .iter()
            .filter_map(|key| registries.materials().commodity_name(*key))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "  {}. {name} | {} C target | input: {inputs}",
            process.value(),
            view::celsius(recipe.target)
        );
        let destinations = thermal_destinations(registries, state, &inventory, process);
        for (index, stack) in thermal_stacks(&inventory).filter(|(_, stack)| {
            recipe.inputs.contains(&stack.commodity())
                && (!recipe.require_hotter || stack.temperature() > recipe.target)
        }) {
            let _ = writeln!(
                out,
                "     Stack {index}: {} g | {} C",
                view::grams(stack.mass()),
                view::celsius(stack.temperature())
            );
            if destinations.is_empty() {
                out.push_str(
                    "     Needs a local liquid vessel (see 'storage all'; place-store 13).\n",
                );
                continue;
            }
            for destination in &destinations {
                describe_batch_choices(
                    registries,
                    state,
                    process,
                    (stack, &index),
                    destination,
                    &local_stores,
                    &mut out,
                );
            }
        }
    }
    Ok(out)
}

fn thermal_stacks(
    inventory: &PlayerInventoryProjection,
) -> impl Iterator<Item = (String, &MaterialStackProjection)> {
    inventory
        .carried()
        .stacks()
        .iter()
        .enumerate()
        .map(|(j, stack)| ((j + 1).to_string(), stack))
        .chain(
            inventory
                .local_containers()
                .iter()
                .enumerate()
                .flat_map(|(i, container)| {
                    container
                        .stacks()
                        .iter()
                        .enumerate()
                        .map(move |(j, stack)| (format!("{}:{}", i + 1, j + 1), stack))
                }),
        )
}

struct ThermalDestination {
    stockpile: StockpileId,
    suffix: String,
}

fn thermal_destinations(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    process: ProcessId,
) -> Vec<ThermalDestination> {
    if registries.thermal().get_melting(process).is_none() {
        return vec![ThermalDestination {
            stockpile: inventory.carried().stockpile(),
            suffix: String::new(),
        }];
    }
    inventory
        .local_containers()
        .iter()
        .enumerate()
        .filter_map(|(index, container)| {
            let stockpile = container.stockpile();
            state
                .inventory()
                .get_stockpile(stockpile)?
                .storage_profile()
                .can_store_phase(MaterialPhase::Liquid)
                .then(|| ThermalDestination {
                    stockpile,
                    suffix: format!(" to {}", index + 1),
                })
        })
        .collect()
}

fn batch_limit(error: &PlayerThermalBatchError) -> Option<Mass> {
    match error {
        PlayerThermalBatchError::Firing(
            SensibleHeatingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Cooling(
            SensibleCoolingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Melting(
            MeltingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Casting(
            CastingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        ) => Some(*maximum),
        _ => None,
    }
}

fn describe_batch_choices(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    source: (&MaterialStackProjection, &str),
    destination: &ThermalDestination,
    local_stores: &[EnergyStoreId],
    out: &mut String,
) {
    let (stack, stack_index) = source;
    let topology = registries
        .process_topology(process)
        .expect("authored thermal topology");
    let stations = equipment::local_stationary(state);
    let mut found = false;
    for (k, station) in stations.iter().enumerate() {
        let record = state
            .equipment()
            .get_equipment(*station)
            .expect("local station");
        if !topology.nominal_providers().contains(&record.definition()) {
            continue;
        }
        for (l, energy) in local_stores.iter().enumerate() {
            let store = state
                .energy()
                .get_store(*energy)
                .expect("local energy store");
            if !topology
                .compatible_energy_stores()
                .contains(&store.definition())
            {
                continue;
            }
            found = true;
            let candidate = validate_start_player_thermal_batch_from_stack(
                registries,
                state,
                process,
                stack,
                stack.mass(),
                *station,
                *energy,
                destination.stockpile,
            );
            let limit = candidate.as_ref().err().and_then(batch_limit);
            let _ = writeln!(
                out,
                "     heat {} {} {} {}{} | {}",
                process.value(),
                stack_index,
                k + 1,
                l + 1,
                destination.suffix,
                candidate.map_or_else(super::errors::work_start_error, |_| "ready".to_owned())
            );
            if let Some(mass) = limit.filter(|mass| !mass.is_zero() && *mass < stack.mass()) {
                let partial = validate_start_player_thermal_batch_from_stack(
                    registries,
                    state,
                    process,
                    stack,
                    mass,
                    *station,
                    *energy,
                    destination.stockpile,
                );
                let _ = writeln!(
                    out,
                    "     heat {} {} {} {} {}{} | {}",
                    process.value(),
                    stack_index,
                    k + 1,
                    l + 1,
                    view::grams(mass),
                    destination.suffix,
                    partial.map_or_else(super::errors::work_start_error, |_| "ready".to_owned())
                );
            }
        }
    }
    if !found {
        out.push_str("     Needs compatible local gear and heat store.\n");
    }
}

pub(super) fn build(
    registries: &Registries,
    state: &mut AppState,
    id: &str,
) -> Result<String, String> {
    let id = id
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("use a build-heat definition ID from thermal")?;
    let definition = EnergyStoreDefinitionId::new(id);
    if !registries
        .energy()
        .get_store(definition)
        .is_some_and(|definition| {
            thermal_store(definition) && definition.assembly_profile().is_some()
        })
    {
        return Err("use a build-heat definition ID from thermal".to_owned());
    }
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let store = validate_assemble_energy_store(
        registries,
        state,
        definition,
        inventory.carried().stockpile(),
    )
    .map_err(|e| fire::assembly_blocker(registries, e))?
    .commit(state)
    .map_err(|e| e.to_string())?;
    Ok(format!(
        "Built {} (store {}).\n",
        registries
            .energy()
            .get_store(definition)
            .expect("authored store")
            .name(),
        store.value()
    ))
}

pub(super) fn fuel(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let local = stores(registries, state);
    let store = local[parse_index(args[0], local.len())? - 1];
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stacks = inventory.carried().stacks();
    let stack = &stacks[parse_index(args[1], stacks.len())? - 1];
    let charge = validate_combust_stack_fuel(
        registries,
        state,
        store,
        inventory.carried().stockpile(),
        stack,
    )
    .map_err(|e| fire::fuel_blocker(registries, e))?;
    let report = format!(
        "Charged heat store with {} g fuel, releasing {}.\n",
        view::grams(charge.consumed_mass()),
        fire::energy_label(charge.released_energy())
    );
    charge.commit(state).map_err(|e| e.to_string())?;
    Ok(report)
}

fn thermal_route(
    inventory: &PlayerInventoryProjection,
    stack: &MaterialStackProjection,
    args: &[&str],
) -> Result<(Mass, StockpileId), String> {
    let (mass, rest) = match args.split_first() {
        Some((value, rest)) if *value != "to" => (
            quantity::parse_decimal_grams(value, "thermal batch mass")?,
            rest,
        ),
        _ => (stack.mass(), args),
    };
    let destination = match rest {
        [] => inventory.carried().stockpile(),
        ["to", container] => {
            let local = inventory.local_containers();
            local[parse_index(container, local.len())? - 1].stockpile()
        }
        _ => return Err("thermal routing uses [grams] [to CONTAINER]".to_owned()),
    };
    Ok((mass, destination))
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let process = ProcessId::new(
        args[0]
            .parse::<u32>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("use a process ID from thermal")?,
    );
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stacks = if let Some((container, stack)) = args[1].split_once(':') {
        let local = inventory.local_containers();
        let stacks = local[parse_index(container, local.len())? - 1].stacks();
        (stacks, stack)
    } else {
        (inventory.carried().stacks(), args[1])
    };
    let stack = &stacks.0[parse_index(stacks.1, stacks.0.len())? - 1];
    let stations = equipment::local_stationary(state);
    let station = stations[parse_index(args[2], stations.len())? - 1];
    let local = stores(registries, state);
    let store = local[parse_index(args[3], local.len())? - 1];
    let (mass, destination) = thermal_route(&inventory, stack, &args[4..])?;
    let job = validate_start_player_thermal_batch_from_stack(
        registries,
        state,
        process,
        stack,
        mass,
        station,
        store,
        destination,
    )
    .map_err(super::errors::work_start_error)?
    .commit(state)
    .map_err(|e| e.to_string())?;
    let record = state
        .production()
        .get_job(job)
        .expect("started thermal batch");
    let duration = record.completes_at().value() - state.tick().value();
    let name = registries
        .production()
        .get_process(process)
        .expect("authored process")
        .name();
    Ok(format!(
        "Started {name} (job {}). Runs unattended; scheduled completion in {}. Use 'wait finish' or continue other work; local completion will be reported.\n",
        job.value(),
        activity::gathering_duration(duration)
    ))
}
