//! Exact-local powered fabrication using canonical lot, work and residue routing.

use std::fmt::Write as _;

use deep_hearth::core::quantity::Mass;
use deep_hearth::crafting::{
    ManualCraftDefinition, PoweredCraftRequest, project_powered_craft_work,
    validate_start_powered_craft, validate_start_powered_craft_with_residue_destination,
};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::production::{ProcessId, ValidatedStartProcess};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, errors, power, storage, view};

struct MachineOrder<'a> {
    process: ProcessId,
    stack: &'a MaterialStackProjection,
    station: EquipmentId,
    store: EnergyStoreId,
    mass: Mass,
    destination: StockpileId,
    waste: Option<StockpileId>,
}

impl MachineOrder<'_> {
    fn validate(
        &self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<ValidatedStartProcess, String> {
        let request = PoweredCraftRequest::from_player_stack(
            state,
            self.process,
            self.stack,
            self.mass,
            self.station,
            self.store,
        )
        .map_err(errors::work_start_error)?;
        match self.waste {
            Some(waste) => validate_start_powered_craft_with_residue_destination(
                registries,
                state,
                request,
                self.destination,
                waste,
            ),
            None => validate_start_powered_craft(registries, state, request, self.destination),
        }
        .map_err(errors::work_start_error)
    }
}

fn transform(
    registries: &Registries,
    process: ProcessId,
) -> Result<&ManualCraftDefinition, String> {
    let variant = registries
        .crafting()
        .get_powered(process)
        .ok_or("use a powered process ID from workshop")?;
    Ok(registries
        .crafting()
        .get_manual(variant.transform())
        .expect("authored transform"))
}

fn batch_mass(recipe: &ManualCraftDefinition, count: &str) -> Result<Mass, String> {
    let count = count
        .parse::<u64>()
        .ok()
        .filter(|n| *n != 0)
        .ok_or("batch count must be a positive whole number")?;
    recipe
        .input_mass()
        .milligrams()
        .checked_mul(count)
        .map(Mass::from_milligrams)
        .ok_or_else(|| "batch mass is too large".to_owned())
}

fn routes(
    inventory: &PlayerInventoryProjection,
    args: &[&str],
) -> Result<(StockpileId, Option<StockpileId>), String> {
    let mut destination = inventory.carried().stockpile();
    let mut waste = None;
    let mut explicit_destination = false;
    for pair in args.chunks(2) {
        match pair {
            ["to", target] if !explicit_destination => {
                destination = storage::destination(inventory, target)?;
                explicit_destination = true;
            }
            ["waste", target] if waste.is_none() => {
                waste = Some(storage::destination(inventory, target)?)
            }
            _ => {
                return Err(
                    "machine routing uses [to CONTAINER] [waste CONTAINER] (or pack)".to_owned(),
                );
            }
        }
    }
    if waste == Some(destination) {
        return Err(
            "product and residue destinations must differ; omit waste for combined output"
                .to_owned(),
        );
    }
    Ok((destination, waste))
}

fn describe_choice(
    registries: &Registries,
    state: &AppState,
    order: &MachineOrder<'_>,
    command: &str,
    out: &mut String,
) {
    match project_powered_craft_work(
        registries,
        state,
        order.process,
        order.mass,
        order.station,
        order.store,
    ) {
        Ok(work) => {
            let _ = write!(
                out,
                "     {command} | {} | {} | ",
                power::joule_label(work.required_energy()),
                activity::gathering_duration(work.duration().value())
            );
        }
        Err(_) => {
            let _ = write!(out, "     {command} | ");
        }
    }
    let _ = writeln!(
        out,
        "{}",
        order
            .validate(registries, state)
            .map_or_else(|e| e, |_| "ready".to_owned())
    );
}

fn compatible_pairs(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    stations: &[EquipmentId],
    stores: &[EnergyStoreId],
) -> Vec<(usize, EquipmentId, usize, EnergyStoreId)> {
    let topology = registries
        .process_topology(process)
        .expect("authored topology");
    let mut pairs = Vec::new();
    for (k, station) in stations.iter().copied().enumerate() {
        let record = state
            .equipment()
            .get_equipment(station)
            .expect("local station");
        if !topology.nominal_providers().contains(&record.definition()) {
            continue;
        }
        for (l, store) in stores.iter().copied().enumerate() {
            let record = state.energy().get_store(store).expect("local store");
            if topology
                .compatible_energy_stores()
                .contains(&record.definition())
            {
                pairs.push((k + 1, station, l + 1, store));
            }
        }
    }
    pairs
}

pub(super) fn catalog(
    registries: &Registries,
    state: &AppState,
    query: Option<&str>,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let mut out = String::from(
        "Powered workshop (machine PROCESS STACK|C:STACK STATION STORE [batches] [to CONTAINER] [waste CONTAINER]):\nStations use gear indices; stores use power indices; stack and container indices use inventory. Default output: pack.\n",
    );
    for variant in registries.crafting().powered_definitions() {
        let process = variant.process();
        let recipe = transform(registries, process)?;
        let name = registries
            .production()
            .get_process(process)
            .expect("authored process")
            .name();
        if query.is_some_and(|q| !name.to_lowercase().contains(&q.to_lowercase())) {
            continue;
        }
        let input = registries
            .materials()
            .commodity_name(recipe.input())
            .unwrap_or("material");
        let _ = writeln!(
            out,
            "  {}. {name} | {} g {input} per batch",
            process.value(),
            view::grams(recipe.input_mass())
        );
        for output in recipe.outputs() {
            let output_name = registries
                .materials()
                .commodity_name(output.commodity())
                .unwrap_or("material");
            let _ = writeln!(
                out,
                "     Produces {} g {output_name}",
                view::grams(output.mass())
            );
        }
        let pairs = compatible_pairs(registries, state, process, &stations, &stores);
        if pairs.is_empty() {
            out.push_str("     Needs compatible local machinery and power store.\n");
        }
        for (k, station, l, store) in pairs {
            let mut feed = false;
            for (index, stack) in storage::stacks(&inventory)
                .filter(|(_, s)| s.commodity() == recipe.input() && s.mass() >= recipe.input_mass())
            {
                feed = true;
                let order = MachineOrder {
                    process,
                    stack,
                    station,
                    store,
                    mass: recipe.input_mass(),
                    destination: inventory.carried().stockpile(),
                    waste: None,
                };
                let command = format!("machine {} {index} {k} {l}", process.value());
                describe_choice(registries, state, &order, &command, &mut out);
            }
            if !feed {
                let _ = writeln!(
                    out,
                    "     Gear {k}, power {l}: needs one full selected input batch"
                );
            }
        }
    }
    Ok(out)
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let [process, stack, station, store, rest @ ..] = args else {
        return Err("usage: machine PROCESS STACK|C:STACK STATION STORE [batches] [to CONTAINER] [waste CONTAINER]".to_owned());
    };
    let process = ProcessId::new(
        process
            .parse::<u32>()
            .ok()
            .filter(|n| *n != 0)
            .ok_or("use a powered process ID from workshop")?,
    );
    let recipe = transform(registries, process)?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stack = storage::stack(&inventory, stack)?;
    let stations = equipment::local_stationary(state);
    let station = stations[parse_index(station, stations.len())? - 1];
    let stores = power::stores(registries, state);
    let store = stores[parse_index(store, stores.len())? - 1];
    let (mass, rest) = match rest.split_first() {
        Some((count, rest)) if !matches!(*count, "to" | "waste") => {
            (batch_mass(recipe, count)?, rest)
        }
        _ => (recipe.input_mass(), rest),
    };
    let (destination, waste) = routes(&inventory, rest)?;
    let order = MachineOrder {
        process,
        stack,
        station,
        store,
        mass,
        destination,
        waste,
    };
    let job = order
        .validate(registries, state)?
        .commit(state)
        .map_err(|e| e.to_string())?;
    let record = state
        .production()
        .get_job(job)
        .expect("started powered craft");
    let name = registries
        .production()
        .get_process(process)
        .expect("authored process")
        .name();
    Ok(format!(
        "Started {name} (job {}). Runs unattended; scheduled completion in {}. Use 'wait finish' or continue other work.\n",
        job.value(),
        activity::gathering_duration(record.completes_at().value() - state.tick().value())
    ))
}
