//! Expose authored ceramic and metal thermal batches through exact-local production.

use std::fmt::Write as _;

use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinition, EnergyStoreDefinitionId, EnergyStoreId,
    EnergySupplyError, validate_assemble_energy_store, validate_combust_stack_fuel,
};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::production::ProcessId;
use deep_hearth::thermal::{
    CastingResolutionError, MeltingResolutionError, PlayerThermalBatchError,
    PlayerThermalBatchPreview, PlayerThermalRecipe, SensibleCoolingResolutionError,
    SensibleHeatingResolutionError, player_thermal_batch_choices, player_thermal_recipes,
    validate_start_player_thermal_batch_from_stack,
};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, fire, power, quantity, storage, view};

fn energy_label(carrier: EnergyCarrier, energy: Energy) -> String {
    if carrier == EnergyCarrier::Electrical {
        power::joule_label(energy)
    } else {
        fire::energy_label(energy)
    }
}

fn store_carrier(registries: &Registries, state: &AppState, id: EnergyStoreId) -> EnergyCarrier {
    let record = state.energy().get_store(id).expect("local energy store");
    registries
        .energy()
        .get_store(record.definition())
        .expect("authored store")
        .carrier()
}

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

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = inventory.carried().stockpile();
    let mut out = String::from(
        "Thermal workshop: use 'gear find NAME' for stations, 'build-heat' for thermal stores, and 'power' for electrical supply.\nUse 'ground' to designate an open solid stockpile. Fire clay ware with 'heat ... to CONTAINER'; exposed fired ware cools gradually in local ambient air. The finite cooling bed is faster. Wait until the ware is safe to handle before withdrawing it.\n",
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
    let power_stores = power::stores(registries, state);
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
            energy_label(definition.carrier(), store.stored()),
            energy_label(definition.carrier(), definition.capacity()),
            if definition.combustion_profile().is_some() {
                fire::burn_runway_label(registries, store.definition(), store.stored())
            } else if definition.carrier() == EnergyCarrier::Electrical {
                let index = power_stores
                    .iter()
                    .position(|power| power == id)
                    .expect("local electrical store also appears in power");
                format!("electrical supply (power {})", index + 1)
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
    for recipe in player_thermal_recipes(registries) {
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
        let destinations = recipe.destinations(state, &inventory);
        let mut stacks = storage::stacks(&inventory)
            .filter(|(_, stack)| recipe.matches(stack))
            .peekable();
        if stacks.peek().is_some() {
            describe_missing_infrastructure(registries, state, &recipe, &mut out);
            if destinations.is_empty() {
                out.push_str(
                    "     Needs a local liquid vessel (see 'storage all'; place-store 13).\n",
                );
            }
        }
        for (index, stack) in stacks {
            let _ = writeln!(
                out,
                "     Stack {index}: {} g | {} C",
                view::grams(stack.mass()),
                view::celsius(stack.temperature())
            );
            for destination in &destinations {
                describe_batch_choices(
                    registries,
                    state,
                    &recipe,
                    (stack, &index),
                    *destination,
                    &inventory,
                    &local_stores,
                    &mut out,
                );
            }
        }
    }
    Ok(out)
}

/// Authored topology describes possible infrastructure, not current admission.
fn describe_missing_infrastructure(
    registries: &Registries,
    state: &AppState,
    recipe: &PlayerThermalRecipe,
    out: &mut String,
) {
    let Some(topology) = registries.process_topology(recipe.process) else {
        return;
    };
    let providers = topology.nominal_providers();
    if !state.available_local_equipment().any(|record| {
        !state.logistics().is_equipment_carried(record.id())
            && providers.contains(&record.definition())
    }) {
        let choices = providers
            .iter()
            .filter_map(|id| registries.equipment().get_equipment(*id))
            .map(|definition| {
                if definition.assembly_profile().is_some() {
                    format!(
                        "{} (assemble {})",
                        definition.name(),
                        definition.id().value()
                    )
                } else {
                    definition.name().to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(out, "     Needs compatible local station: {choices}");
    }
    let stores = topology.compatible_energy_stores();
    if !state
        .available_local_energy_stores()
        .any(|record| stores.contains(&record.definition()))
    {
        let choices = stores
            .iter()
            .filter_map(|id| registries.energy().get_store(*id))
            .map(|definition| {
                if definition.assembly_profile().is_some() {
                    let command = if definition.carrier() == EnergyCarrier::Electrical {
                        "build-power"
                    } else {
                        "build-heat"
                    };
                    format!(
                        "{} ({command} {})",
                        definition.name(),
                        definition.id().value()
                    )
                } else {
                    definition.name().to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(out, "     Needs compatible local energy store: {choices}");
    }
}

fn batch_blocker(error: PlayerThermalBatchError, carrier: EnergyCarrier) -> String {
    match error {
        PlayerThermalBatchError::Firing(SensibleHeatingResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        ))
        | PlayerThermalBatchError::Melting(MeltingResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        )) => format!(
            "Energy store has {} available; batch requires {}.",
            energy_label(carrier, available),
            energy_label(carrier, requested)
        ),
        PlayerThermalBatchError::Firing(
            SensibleHeatingResolutionError::BatchMassExceedsEquipmentCapacity { selected, maximum },
        )
        | PlayerThermalBatchError::Cooling(
            SensibleCoolingResolutionError::BatchMassExceedsEquipmentCapacity { selected, maximum },
        )
        | PlayerThermalBatchError::Melting(
            MeltingResolutionError::BatchMassExceedsEquipmentCapacity { selected, maximum },
        )
        | PlayerThermalBatchError::Casting(
            CastingResolutionError::BatchMassExceedsEquipmentCapacity { selected, maximum },
        ) => format!(
            "selected batch {} g exceeds equipment capacity {} g; specify a smaller mass",
            view::grams(selected),
            view::grams(maximum)
        ),
        other => super::errors::work_start_error(other),
    }
}

fn preview_label(preview: PlayerThermalBatchPreview, carrier: EnergyCarrier) -> String {
    let mut label = format!(
        " | work {}",
        activity::gathering_duration(preview.duration.value())
    );
    if let Some(energy) = preview.consumed_energy {
        let _ = write!(label, " | draws {}", energy_label(carrier, energy));
    }
    if let Some(energy) = preview.released_energy {
        let _ = write!(label, " | releases {}", fire::energy_label(energy));
    }
    label
}

fn describe_batch_choices(
    registries: &Registries,
    state: &AppState,
    recipe: &PlayerThermalRecipe,
    source: (&MaterialStackProjection, &str),
    destination: StockpileId,
    inventory: &PlayerInventoryProjection,
    local_stores: &[EnergyStoreId],
    out: &mut String,
) {
    let (stack, stack_index) = source;
    let stations = equipment::local_stationary(state);
    let suffix = if destination == inventory.carried().stockpile() {
        String::new()
    } else {
        let index = inventory
            .local_containers()
            .iter()
            .position(|container| container.stockpile() == destination)
            .expect("local destination");
        format!(" to {}", index + 1)
    };
    let choices = player_thermal_batch_choices(registries, state, recipe, stack, destination);
    let cooling = match recipe.firing_ambient_cooling(registries, state, destination) {
        Some(true) => " | ambient cooling available",
        Some(false) => " | active cooling required",
        None => "",
    };
    for choice in choices {
        let k = stations
            .iter()
            .position(|station| *station == choice.equipment)
            .expect("local stationary equipment");
        let l = local_stores
            .iter()
            .position(|store| *store == choice.energy)
            .expect("local heat store");
        let mass = if choice.mass == stack.mass() {
            String::new()
        } else {
            format!(" {}", view::grams(choice.mass))
        };
        let carrier = store_carrier(registries, state, choice.energy);
        let status = match choice.admission {
            Ok(preview) => format!("ready{cooling}{}", preview_label(preview, carrier)),
            Err(error) => batch_blocker(error, carrier),
        };
        let _ = writeln!(
            out,
            "     heat {} {} {} {}{mass}{suffix} | {status}",
            recipe.process.value(),
            stack_index,
            k + 1,
            l + 1,
        );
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
        ["to", container] => storage::destination(inventory, container)?,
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
    let stack = storage::stack(&inventory, args[1])?;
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
    .map_err(|error| batch_blocker(error, store_carrier(registries, state, store)))?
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
    let mut report = format!(
        "Started {name} (job {}). Runs unattended; scheduled completion in {}. Use 'wait finish' or continue other work; local completion will be reported.\n",
        job.value(),
        activity::gathering_duration(duration)
    );
    if let Some(passive) = player_thermal_recipes(registries)
        .iter()
        .find(|recipe| recipe.process == process)
        .and_then(|recipe| recipe.firing_ambient_cooling(registries, state, destination))
    {
        report.push_str(if passive {
            "Output will cool on open ground; inspect 'cooling' before handling.\n"
        } else {
            "Output will not cool passively at this destination under current conditions; use the active cooling process before handling.\n"
        });
    }
    Ok(report)
}
