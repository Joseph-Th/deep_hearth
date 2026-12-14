//! Expose authored ceramic and metal thermal batches through exact-local production.

use std::fmt::Write as _;

use deep_hearth::capability::{CapabilityId, CapabilityValue};
use deep_hearth::core::quantity::{Energy, Mass, Temperature};
use deep_hearth::energy::{
    EnergyCarrier, EnergySinkError, EnergyStoreDefinition, EnergyStoreDefinitionId, EnergyStoreId,
    EnergySupplyError, passive_dissipation_ticks_until_empty, validate_assemble_energy_store,
};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::material::MaterialPhase;
use deep_hearth::production::{
    LocalOrderError, ProcessId, StartPlayerProcessError, StartProcessError, ThermalOrderRequest,
    cancel_thermal_order, resume_thermal_order, start_thermal_order, validate_resume_thermal_order,
};
use deep_hearth::thermal::{
    CastingResolutionError, MeltingResolutionError, PlayerThermalBatchError,
    PlayerThermalBatchPreview, PlayerThermalRecipe, PlayerThermalTarget, SensibleCoolingBatchError,
    SensibleCoolingResolutionError, SensibleHeatingResolutionError, player_thermal_batch_choices,
    player_thermal_recipes, validate_start_player_thermal_target_from_stack,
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

pub(super) fn stores(registries: &Registries, state: &AppState) -> Vec<EnergyStoreId> {
    let mut stores: Vec<_> = state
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
        .collect();
    // Preserve the existing workshop numbering; newly eligible campfires follow it.
    stores.sort_by_key(|id| {
        state
            .energy()
            .get_store(*id)
            .and_then(|s| registries.energy().get_store(s.definition()))
            .is_some_and(EnergyStoreDefinition::is_campfire)
    });
    stores
}

fn append_heat_build_catalog(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    out: &mut String,
) {
    let source = inventory.carried().stockpile();
    for definition in registries.energy().definitions().filter(|definition| {
        thermal_store(definition)
            && !definition.is_campfire()
            && definition.assembly_profile().is_some()
    }) {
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
        for (i, pile) in inventory.local_containers().iter().enumerate() {
            if validate_assemble_energy_store(registries, state, id, pile.stockpile()).is_ok() {
                let _ = writeln!(out, "     build-heat {} from {} | ready", id.value(), i + 1);
            }
        }
        for input in definition
            .assembly_profile()
            .expect("ceramic store assembly")
            .inputs()
        {
            super::infrastructure::append_requirement(
                registries,
                input.commodity(),
                input.mass(),
                out,
            );
        }
    }
}

fn describe_vessel_destination(
    registries: &Registries,
    state: &AppState,
    recipe: &PlayerThermalRecipe,
    destinations: &[StockpileId],
    out: &mut String,
) {
    let vessel = match recipe.output_phase {
        MaterialPhase::Liquid => "liquid vessel",
        MaterialPhase::Gas => "sealed gas vessel",
        MaterialPhase::Solid => return,
    };
    if destinations.iter().any(|id| {
        state
            .inventory()
            .get_stockpile(*id)
            .is_some_and(|pile| pile.storage_profile().maximum_temperature() >= recipe.target)
    }) {
        return;
    }
    let choices = registries
        .storage()
        .definitions()
        .filter(|definition| {
            let profile = definition.storage_profile();
            profile.can_store_phase(recipe.output_phase)
                && profile.maximum_temperature() >= recipe.target
        })
        .map(|definition| {
            format!(
                "{} (place-store {})",
                definition.name(),
                definition.id().value()
            )
        })
        .collect::<Vec<_>>()
        .join(" / ");
    let rating = view::celsius(recipe.target);
    if choices.is_empty() {
        let _ = writeln!(
            out,
            "     Needs a local {vessel} rated at least {rating} C: no authored player construction route."
        );
    } else {
        let _ = writeln!(
            out,
            "     Needs a local {vessel} rated at least {rating} C: {choices}."
        );
    }
}

fn nominal_batch_limit(
    definition: &deep_hearth::equipment::EquipmentDefinition,
    capability: CapabilityId,
) -> Option<Mass> {
    match definition.capabilities().get_capability(capability) {
        Some(CapabilityValue::Mass(mass)) => Some(mass),
        _ => None,
    }
}

/// Nominal capacity improvements of existing local stations. The gear catalog
/// remains responsible for actual upgrade admission.
fn describe_capacity_upgrades(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    out: &mut String,
) {
    let Some(topology) = registries.process_topology(process) else {
        return;
    };
    let thermal = registries.thermal();
    let Some(capability) = thermal
        .get_sensible_heating(process)
        .map(|d| d.max_batch_mass_capability())
        .or_else(|| {
            thermal
                .get_sensible_cooling(process)
                .map(|d| d.max_batch_mass_capability())
        })
        .or_else(|| {
            thermal
                .get_melting(process)
                .map(|d| d.max_batch_mass_capability())
        })
        .or_else(|| {
            thermal
                .get_casting(process)
                .map(|d| d.max_batch_mass_capability())
        })
    else {
        return;
    };
    let providers = topology.nominal_providers();
    for (index, id) in equipment::local_stationary(state).iter().enumerate() {
        let station = state.equipment().get_equipment(*id).expect("local station");
        if !providers.contains(&station.definition()) {
            continue;
        }
        let Some(current) = registries
            .equipment()
            .get_equipment(station.definition())
            .and_then(|definition| nominal_batch_limit(definition, capability))
        else {
            continue;
        };
        for target in providers
            .iter()
            .filter_map(|id| registries.equipment().get_equipment(*id))
        {
            if !target
                .upgrade_profile()
                .is_some_and(|profile| profile.from() == station.definition())
            {
                continue;
            }
            if let Some(larger) =
                nominal_batch_limit(target, capability).filter(|limit| *limit > current)
            {
                let _ = writeln!(
                    out,
                    "     Nominal batch upgrade: {} g -> {} g with {} (upgrade {} {}); inspect 'gear' for requirements and readiness.",
                    view::grams(current),
                    view::grams(larger),
                    target.name(),
                    index + 1,
                    target.id().value()
                );
            }
        }
    }
}

pub(super) fn catalog(
    registries: &Registries,
    state: &AppState,
    query: Option<&str>,
) -> Result<String, String> {
    let filter = query.map(str::to_ascii_lowercase);
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let mut out = String::from(
        "Thermal workshop: use 'smelt lead', 'smelt tin' or 'smelt iron' for balanced chemical charges. Use 'thermal find NAME' to inspect a specific process or input, 'gear find NAME' for stations, 'build-heat' for thermal stores, and 'power' for electrical supply.\nUse 'ground' to designate an open solid stockpile. Fire clay ware with 'heat ... to CONTAINER'; hot solid material on exposed open ground cools gradually toward local air or the nominal 20 C stock temperature, whichever is warmer. Finite-sink cooling is faster where supported. Wait until hot solids are safe to handle before withdrawing them.\n",
    );
    out.push_str("Open campfires and overnight hearths supply cooking only. Build them with 'build-fire' and inspect 'fire' for their controls.\n");
    append_heat_build_catalog(registries, state, &inventory, &mut out);
    let local_stores = stores(registries, state);
    let power_stores = power::stores(registries, state);
    out.push_str("Local heat stores (feed-heat STORE STACK|C:STACK [grams|fill]; fill repeats up to 32 fitting charges from the selected fuel):\n");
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
        if definition.is_campfire() {
            out.push_str("     250 W cooking-only port; use 'fire' for hearth upgrades.\n");
        } else if definition.carrier() == EnergyCarrier::Thermal {
            power::append_store_upgrade_catalog(
                registries,
                state,
                &inventory,
                (i + 1, *id),
                &mut out,
            );
        }
        fire::append_fuel_choices(
            registries,
            state,
            *id,
            definition,
            (inventory.carried(), None),
            &format!("feed-heat {}", i + 1),
            &mut out,
        );
        for (c, pile) in inventory.local_containers().iter().enumerate() {
            fire::append_fuel_choices(
                registries,
                state,
                *id,
                definition,
                (pile, Some(c + 1)),
                &format!("feed-heat {}", i + 1),
                &mut out,
            );
        }
    }
    if local_stores.is_empty() {
        out.push_str("  (none)\n");
    }
    out.push_str("Cooking, firing, cooling, melting and casting (heat PROCESS STACK|C:STACK|auto STATION STORE [at K] [grams] [to CONTAINER] [queue COUNT]; stations use 'gear' indices, containers use 'storage' indices):\nUse 'auto' instead of a stack number only when exactly one local or carried stack matches the recipe. Refresh numbered choices after fueling or other inventory changes.\n");
    let mut matching_recipes =
        append_generic_heating(registries, state, filter.as_deref(), &mut out);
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
        let product = registries
            .materials()
            .commodity_name(recipe.output)
            .unwrap_or("unidentified material");
        if filter.as_ref().is_some_and(|term| {
            !name.to_ascii_lowercase().contains(term)
                && !inputs.to_ascii_lowercase().contains(term)
                && !product.to_ascii_lowercase().contains(term)
        }) {
            continue;
        }
        matching_recipes += 1;
        let _ = writeln!(
            out,
            "  {}. {name} | {} C target | input: {inputs} | output: {product}",
            process.value(),
            view::celsius(recipe.target)
        );
        let destinations = recipe.destinations(state, &inventory);
        let mut stacks = storage::stacks(&inventory)
            .filter(|(_, stack)| recipe.matches(stack))
            .peekable();
        let has_feed = stacks.peek().is_some();
        if query.is_some() && !has_feed {
            out.push_str("     No matching carried or local input stack.\n");
        }
        if has_feed || query.is_some() {
            super::infrastructure::describe_missing(registries, state, process, &mut out);
            describe_capacity_upgrades(registries, state, process, &mut out);
            describe_vessel_destination(registries, state, &recipe, &destinations, &mut out);
        }
        for (index, stack) in stacks {
            let _ = writeln!(
                out,
                "     Stack {index}: {} | {} g | {} C",
                registries
                    .materials()
                    .commodity_name(stack.commodity())
                    .unwrap_or("unidentified material"),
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
    if matching_recipes == 0
        && let Some(query) = query
    {
        let _ = writeln!(out, "  No thermal recipes match '{query}'.");
    }
    Ok(out)
}

fn append_generic_heating(
    registries: &Registries,
    state: &AppState,
    filter: Option<&str>,
    out: &mut String,
) -> usize {
    let mut count = 0;
    for definition in registries
        .thermal()
        .sensible_heating_definitions()
        .filter(|d| d.heat_conversion().is_none())
    {
        let process = definition.process();
        let name = registries
            .production()
            .get_process(process)
            .expect("authored heating")
            .name();
        if filter.is_some_and(|term| {
            !name.to_ascii_lowercase().contains(term) && !"sensible heating".contains(term)
        }) {
            continue;
        }
        count += 1;
        let _ = writeln!(
            out,
            "  {}. {name} | explicit target K, unchanged commodity and phase",
            process.value()
        );
        let _ = writeln!(
            out,
            "     heat {} STACK|C:STACK STATION STORE at K [grams] [to CONTAINER]",
            process.value()
        );
        out.push_str("     Select a numbered stack, a temperature above the feed temperature, and a compatible destination. Inspect 'inventory', 'storage', 'gear' and 'thermal' for current indices.\n");
        super::infrastructure::describe_missing(registries, state, process, out);
    }
    count
}

fn supply_shortfall(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    available: Energy,
    requested: Energy,
) -> String {
    let record = state.energy().get_store(store).expect("local energy store");
    let definition = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store");
    let carrier = definition.carrier();
    let mut message = format!(
        "Energy store has {} available; batch requires {}.",
        energy_label(carrier, available),
        energy_label(carrier, requested)
    );
    if requested > definition.capacity() {
        message.push_str(
            " Demand exceeds this store's capacity; choose a smaller batch or a larger store.",
        );
    } else if carrier == EnergyCarrier::Electrical {
        if let Some(index) = power::stores(registries, state)
            .iter()
            .position(|id| *id == store)
        {
            let _ = write!(
                message,
                " For power store {}, target {} (total charge, not additional energy); inspect 'power' for a generator.",
                index + 1,
                power::joule_label(requested)
            );
        }
    } else if definition.combustion_profile().is_some()
        && let Some(index) = stores(registries, state).iter().position(|id| *id == store)
    {
        let _ = write!(
            message,
            " Fuel heat store {} with 'feed-heat {} STACK [grams]'; inspect 'thermal' for accepted fuels and current charge limits. Reassess after fueling.",
            index + 1,
            index + 1
        );
    }
    message
}

fn sink_shortfall(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    stored: Energy,
    requested: Energy,
    capacity: Energy,
) -> String {
    let mut message = format!(
        "Heat sink would contain {} before completion / {} capacity; batch releases {}.",
        fire::energy_label(stored),
        fire::energy_label(capacity),
        fire::energy_label(requested)
    );
    if requested > capacity {
        message.push_str(" Even an empty sink cannot accept this batch; choose a smaller batch or a larger sink.");
    } else if state.energy().get_store(store).is_some_and(|record| {
        matches!(
            passive_dissipation_ticks_until_empty(registries, record.definition(), record.stored()),
            Ok(Some(_))
        )
    }) {
        let _ = write!(
            message,
            " Let the sink dissipate heat or use 'wait empty {}' for a bounded watch; then reassess the batch.",
            store.value()
        );
    } else {
        message.push_str(" Choose another compatible sink or a smaller batch.");
    }
    message
}

fn batch_blocker(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    error: PlayerThermalBatchError,
) -> String {
    match error {
        PlayerThermalBatchError::Heating(
            SensibleHeatingResolutionError::WrongConversionInput { expected, actual },
        )
        | PlayerThermalBatchError::Cooling(SensibleCoolingResolutionError::Batch(
            SensibleCoolingBatchError::WrongCommodity { expected, actual },
        )) => format!(
            "This thermal recipe requires {}, but the selected stack is {}. Inspect 'thermal' for current stack indices, or use 'auto' when exactly one stack matches.",
            registries
                .materials()
                .commodity_name(expected)
                .unwrap_or("unidentified material"),
            registries
                .materials()
                .commodity_name(actual)
                .unwrap_or("unidentified material"),
        ),
        PlayerThermalBatchError::Heating(SensibleHeatingResolutionError::Energy(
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
        )) => supply_shortfall(registries, state, store, available, requested),
        PlayerThermalBatchError::Cooling(SensibleCoolingResolutionError::EnergySink(
            EnergySinkError::InsufficientCapacity {
                stored,
                requested,
                capacity,
                ..
            },
        ))
        | PlayerThermalBatchError::Casting(CastingResolutionError::EnergySink(
            EnergySinkError::InsufficientCapacity {
                stored,
                requested,
                capacity,
                ..
            },
        )) => sink_shortfall(registries, state, store, stored, requested, capacity),
        PlayerThermalBatchError::Start(StartPlayerProcessError::Process(
            StartProcessError::CapacityExceeded {
                capacity,
                committed_after_consumption,
                requested_inbound,
                ..
            },
        )) => format!(
            "Output destination has {} g committed / {} g capacity; batch needs {} g inbound. Free space or choose a smaller batch.",
            view::grams(committed_after_consumption),
            view::grams(capacity),
            view::grams(requested_inbound),
        ),
        PlayerThermalBatchError::Heating(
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
            "selected batch {} g exceeds equipment capacity {} g; specify a smaller mass or inspect 'thermal' and 'gear' for compatible station upgrades",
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
    let cooling = match recipe.conversion_ambient_cooling(registries, state, destination) {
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
            Err(error) => batch_blocker(registries, state, choice.energy, error),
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
    source: Option<&str>,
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
            thermal_store(definition)
                && !definition.is_campfire()
                && definition.assembly_profile().is_some()
        })
    {
        return Err("use a build-heat definition ID from thermal".to_owned());
    }
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let store = validate_assemble_energy_store(
        registries,
        state,
        definition,
        storage::destination(&inventory, source.unwrap_or("pack"))?,
    )
    .map_err(|e| fire::assembly_blocker(registries, e))?
    .commit(state)
    .map_err(|e| e.to_string())?;
    Ok(power::construction_receipt(
        registries
            .energy()
            .get_store(definition)
            .expect("authored store")
            .name(),
        store,
        &stores(registries, state),
        "thermal",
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
    let stack = storage::stack(&inventory, args[1])?;
    let charge = fire::validate_fuel_charge(registries, state, store, stack, args.get(2).copied())?;
    let report = format!(
        "Charged heat store with {} g fuel, releasing {}. Refresh 'thermal' before using numbered stack choices; fuel consumption may have changed them.\n",
        view::grams(charge.consumed_mass()),
        fire::energy_label(charge.released_energy())
    );
    charge.commit(state).map_err(|e| e.to_string())?;
    Ok(report)
}

pub(super) fn fuel_command(session: &mut super::Session, args: &[&str]) -> Result<String, String> {
    if matches!(args, [_, _, "fill"]) {
        fill(session, args)
    } else {
        fuel(&session.registries, &mut session.state, args)
    }
}

fn fill(session: &mut super::Session, args: &[&str]) -> Result<String, String> {
    let [store, fuel, "fill"] = args else {
        return Err("usage: feed-heat STORE STACK|C:STACK fill".to_owned());
    };
    let local = stores(&session.registries, &session.state);
    let id = local[parse_index(store, local.len())? - 1];
    let mut output = fire::fill_store(session, id, fuel, "Heat store", "heat store")?;
    output.push_str("Refresh 'thermal' before using numbered stack choices.\n");
    Ok(output)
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

/// Resolve the currently unique observable feed for a known recipe. Never
/// merge or select arbitrarily between separate physical cohorts or custodians.
fn thermal_stack<'a>(
    registries: &Registries,
    inventory: &'a PlayerInventoryProjection,
    process: ProcessId,
    choice: &str,
) -> Result<&'a MaterialStackProjection, String> {
    if choice != "auto" {
        return storage::stack(inventory, choice);
    }
    let recipe = player_thermal_recipes(registries)
        .into_iter()
        .find(|recipe| recipe.process == process)
        .ok_or("use a process ID from thermal")?;
    let matches = storage::stacks(inventory)
        .filter(|(_, stack)| recipe.matches(stack))
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [(_, stack)] => Ok(*stack),
        [] => Err(
            "no carried or local stack matches this thermal recipe; inspect 'thermal'".to_owned(),
        ),
        _ => {
            let indices = matches
                .iter()
                .map(|(index, _)| index.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            Err(format!(
                "multiple stacks match this thermal recipe ({indices}); inspect 'thermal' and select a numbered stack"
            ))
        }
    }
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    resolve_thermal_order(registries, state, args)?.start(registries, state)
}

pub(super) struct ThermalOrder {
    target: PlayerThermalTarget,
    stack: MaterialStackProjection,
    mass: Mass,
    station: deep_hearth::equipment::EquipmentId,
    store: EnergyStoreId,
    destination: StockpileId,
    queued: Option<u8>,
}

fn thermal_target<'a>(
    registries: &Registries,
    process: ProcessId,
    args: &'a [&'a str],
) -> Result<(PlayerThermalTarget, &'a [&'a str]), String> {
    let generic = registries
        .thermal()
        .get_sensible_heating(process)
        .is_some_and(|d| d.heat_conversion().is_none());
    if let ["at", value, rest @ ..] = args {
        if !generic {
            return Err("Only generic sensible heating accepts 'at K'; authored cooking, firing, cooling, melting and casting retain their defined temperatures".to_owned());
        }
        let millikelvin = quantity::parse_decimal_units(value, "target temperature", "kelvin", 3)?;
        let millikelvin = u32::try_from(millikelvin)
            .ok()
            .filter(|value| *value != 0)
            .ok_or("target temperature must be positive and representable")?;
        return Ok((
            PlayerThermalTarget::SensibleHeating {
                process,
                target: Temperature::from_millikelvin(millikelvin),
            },
            rest,
        ));
    }
    if generic {
        return Err(
            "Sensible heating requires 'at K' after STORE, before optional grams and destination"
                .to_owned(),
        );
    }
    Ok((PlayerThermalTarget::Authored(process), args))
}

pub(super) fn resolve_thermal_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<ThermalOrder, String> {
    let (args, queued) = match args {
        [operands @ .., "queue", count] => (
            operands,
            Some(u8::try_from(super::command::parse_repeat_count(count)?).expect("bounded count")),
        ),
        _ => (args, None),
    };
    if !(4..=9).contains(&args.len()) {
        return Err(
            "usage: heat PROCESS STACK|C:STACK|auto STATION STORE [at K] [grams] [to CONTAINER]"
                .to_owned(),
        );
    }
    let process = ProcessId::new(
        args[0]
            .parse::<u32>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("use a process ID from thermal")?,
    );
    let (target, route) = thermal_target(registries, process, &args[4..])?;
    if queued.is_some() && matches!(target, PlayerThermalTarget::SensibleHeating { .. }) {
        return Err(
            "Thermal orders require an authored cooking, firing, cooling, melting or casting process"
                .to_owned(),
        );
    }
    if matches!(target, PlayerThermalTarget::SensibleHeating { .. }) && args[1] == "auto" {
        return Err("Sensible heating requires a numbered stack, not auto".to_owned());
    }
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stack = thermal_stack(registries, &inventory, process, args[1])?;
    let stations = equipment::local_stationary(state);
    let station = stations[parse_index(args[2], stations.len())? - 1];
    let local = stores(registries, state);
    let store = local[parse_index(args[3], local.len())? - 1];
    let (mass, destination) = thermal_route(&inventory, stack, route)?;
    Ok(ThermalOrder {
        target,
        stack: stack.clone(),
        mass,
        station,
        store,
        destination,
        queued,
    })
}

impl ThermalOrder {
    pub(super) fn refresh(&mut self, registries: &Registries, state: &AppState) -> bool {
        match self.stack.refreshed(registries, state) {
            Ok(stack) => {
                self.stack = stack;
                true
            }
            Err(_) => false,
        }
    }

    pub(super) fn start(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<String, String> {
        let Self {
            target,
            stack,
            mass,
            station,
            store,
            destination,
            queued,
        } = self;
        let process = target.process();
        if let Some(count) = queued {
            let request = ThermalOrderRequest {
                process,
                stack: &stack,
                mass,
                equipment: station,
                energy: store,
                destination,
            };
            let job =
                start_thermal_order(registries, state, request, count).map_err(
                    |error| match error {
                        LocalOrderError::Thermal(error) => {
                            batch_blocker(registries, state, store, error)
                        }
                        other => other.to_string(),
                    },
                )?;
            return Ok(format!(
                "Queued {count} thermal batches; started job {}.\n{}",
                job.value(),
                order_status(registries, state)
            ));
        }
        let job = validate_start_player_thermal_target_from_stack(
            registries,
            state,
            target,
            &stack,
            mass,
            station,
            store,
            destination,
        )
        .map_err(|error| batch_blocker(registries, state, store, error))?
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
        if let PlayerThermalTarget::SensibleHeating { target, .. } = target {
            let _ = writeln!(
                report,
                "Selected target: {} C. Output retains its commodity and phase; inspect cooling and storage before handling.",
                view::celsius(target)
            );
        }
        if let Some(passive) = player_thermal_recipes(registries)
            .iter()
            .find(|recipe| recipe.process == process)
            .and_then(|recipe| recipe.conversion_ambient_cooling(registries, state, destination))
        {
            report.push_str(if passive {
                "Output will cool on open ground; inspect 'cooling' before handling.\n"
            } else {
                "Output will not cool passively at this destination under current conditions; use the active cooling process before handling.\n"
            });
        }
        Ok(report)
    }
}

pub(super) fn order_status(registries: &Registries, state: &AppState) -> String {
    let mut orders = state.production().thermal_orders().peekable();
    if orders.peek().is_none() {
        return "No thermal order.\n".to_owned();
    }
    let mut out = String::new();
    for order in orders {
        let name = registries
            .production()
            .get_process(order.process())
            .expect("authored process")
            .name();
        let status = if order.is_finished() {
            if super::power::final_handoff_pending(state, order.id()) {
                "upstream complete; final handoff pending"
            } else {
                "complete"
            }
            .to_owned()
        } else if let Some(job) = order.active_job() {
            format!("active job {}", job.value())
        } else if !state.control_tick().is_simulation_boundary() {
            "awaiting resume; wait boundary".to_owned()
        } else {
            match validate_resume_thermal_order(registries, state, Some(order.id())) {
                Ok(()) => "ready; thermal-order resume".to_owned(),
                Err(error) => format!("blocked: {error}"),
            }
        };
        out.push_str(&format!(
            "Thermal order: {name}, {} g per batch; {}/{} complete; {status} | order #{} E{}.\n",
            view::grams(order.batch_mass()),
            order.completed(),
            order.total(),
            order.id().value(),
            order.equipment().value()
        ));
    }
    out
}

pub(super) fn control(session: &mut super::Session, args: &[&str]) -> Result<String, String> {
    match args {
        [] => Ok(order_status(&session.registries, &session.state)),
        ["resume", rest @ ..] => {
            let id = super::command::parse_order_id(rest)?;
            let job = resume_thermal_order(&session.registries, &mut session.state, id)
                .map_err(|error| error.to_string())?;
            Ok(format!(
                "Resumed thermal order; started job {}.\n",
                job.value()
            ))
        }
        ["cancel", rest @ ..] => {
            let id = super::command::parse_order_id(rest)?;
            cancel_thermal_order(&mut session.state, id).map_err(|error| error.to_string())?;
            Ok("Cleared thermal order; admitted work retained.\n".to_owned())
        }
        _ => Err("usage: thermal-order [resume|cancel [ORDER_ID]]".to_owned()),
    }
}

#[path = "thermal_handoff.rs"]
mod handoff;
pub(super) use handoff::{handoff_control, handoff_status};

#[cfg(test)]
#[path = "thermal_feedback_tests.rs"]
mod feedback_tests;
