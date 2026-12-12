//! Exact-local powered fabrication using canonical lot, work and residue routing.

use std::borrow::Borrow;
use std::fmt::Write as _;

use deep_hearth::core::quantity::Mass;
use deep_hearth::crafting::{
    ManualCraftDefinition, PoweredCraftError, PoweredCraftRequest, PoweredCraftWorkProjection,
    StartPoweredCraftError, project_powered_craft_work, validate_start_powered_craft,
    validate_start_powered_craft_with_residue_destination,
};
use deep_hearth::energy::{EnergyStoreId, EnergySupplyError};
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::material::MaterialPhase;
use deep_hearth::production::{
    LocalOrderError, PoweredCraftOrderRequest, ProcessId, StartProcessError, ValidatedStartProcess,
    cancel_powered_craft_order, powered_craft_order_feed_limit, resume_powered_craft_order,
    start_powered_craft_order, validate_resume_powered_craft_order,
};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, errors, power, storage, view};

#[derive(Clone, Copy)]
pub(super) struct MachineOrder<S> {
    process: ProcessId,
    stack: S,
    station: EquipmentId,
    store: EnergyStoreId,
    mass: Mass,
    destination: StockpileId,
    waste: Option<StockpileId>,
    queued: Option<u8>,
}

impl<S: Borrow<MaterialStackProjection>> MachineOrder<S> {
    fn request(&self) -> PoweredCraftOrderRequest<'_> {
        PoweredCraftOrderRequest {
            process: self.process,
            stack: self.stack.borrow(),
            mass: self.mass,
            equipment: self.station,
            energy: self.store,
            destination: self.destination,
            waste: self.waste,
        }
    }

    fn validate(
        &self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<ValidatedStartProcess, String> {
        let request = PoweredCraftRequest::from_player_stack(
            state,
            self.process,
            self.stack.borrow(),
            self.mass,
            self.station,
            self.store,
        )
        .map_err(order_error)?;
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
        .map_err(order_error)
    }
}

fn order_error(error: StartPoweredCraftError) -> String {
    match error {
        StartPoweredCraftError::Resolution(PoweredCraftError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        )) => format!(
            "power store has {}; batch needs {}",
            power::joule_label(available),
            power::joule_label(requested)
        ),
        StartPoweredCraftError::Resolution(PoweredCraftError::EnergyCapacityExceeded {
            capacity,
            requested,
            ..
        }) => format!(
            "batch needs {}; store capacity is {}; choose fewer batches",
            power::joule_label(requested),
            power::joule_label(capacity)
        ),
        StartPoweredCraftError::Process(StartProcessError::CapacityExceeded {
            capacity,
            committed_after_consumption,
            requested_inbound,
            ..
        }) => format!(
            "output destination has {} g committed / {} g capacity; batch needs {} g inbound",
            view::grams(committed_after_consumption),
            view::grams(capacity),
            view::grams(requested_inbound)
        ),
        other => errors::work_start_error(other),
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
    order: &MachineOrder<&MaterialStackProjection>,
    command: &str,
    out: &mut String,
) -> Option<PoweredCraftWorkProjection> {
    let work = project_powered_craft_work(
        registries,
        state,
        order.process,
        order.mass,
        order.station,
        order.store,
    )
    .ok();
    match work {
        Some(work) => {
            let _ = write!(
                out,
                "     {command} | {} | {} | ",
                power::joule_label(work.required_energy()),
                activity::gathering_duration(work.duration().value())
            );
        }
        None => {
            let _ = write!(out, "     {command} | ");
        }
    }
    let admission = order.validate(registries, state);
    let ready = admission.is_ok();
    let _ = writeln!(
        out,
        "{}",
        admission.map_or_else(|e| e, |_| "ready".to_owned())
    );
    if ready { work } else { None }
}

/// A one-batch projection bounds larger candidates by exact selected stock and charge.
/// Test the larger candidate and progressively smaller alternatives through full admission;
/// this offers a useful ready batch, not a claim that it is the mathematical maximum.
fn larger_ready_order<'a>(
    registries: &Registries,
    state: &AppState,
    order: MachineOrder<&'a MaterialStackProjection>,
    one: PoweredCraftWorkProjection,
) -> Option<(u64, MachineOrder<&'a MaterialStackProjection>)> {
    let per_batch = order.mass.milligrams();
    let charge = state.energy().get_store(order.store)?.stored().nanojoules();
    let per_batch_energy = one.required_energy().nanojoules();
    let charge_batches = u64::try_from(charge.checked_div(per_batch_energy)?).unwrap_or(u64::MAX);
    let mut count = (order.stack.mass().milligrams() / per_batch).min(charge_batches);
    while count > 1 {
        let candidate = MachineOrder {
            mass: Mass::from_milligrams(per_batch * count),
            ..order
        };
        if candidate.validate(registries, state).is_ok() {
            return Some((count, candidate));
        }
        count /= 2;
    }
    None
}

fn describe_route(
    registries: &Registries,
    state: &AppState,
    order: MachineOrder<&MaterialStackProjection>,
    command: &str,
    suffix: &str,
    out: &mut String,
) {
    let Some(one) = describe_choice(
        registries,
        state,
        &order,
        &format!("{command}{suffix}"),
        out,
    ) else {
        return;
    };
    let limit = powered_craft_order_feed_limit(state, order.request());
    if limit > 1 {
        let _ = writeln!(
            out,
            "     {command}{suffix} queue {limit} | selected feed covers {limit} batches; first ready, successors revalidate"
        );
    }
    if let Some((count, larger)) = larger_ready_order(registries, state, order, one) {
        describe_choice(
            registries,
            state,
            &larger,
            &format!("{command} {count}{suffix}"),
            out,
        );
    }
}

fn describe_stack_routes(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    recipe: &ManualCraftDefinition,
    order: MachineOrder<&MaterialStackProjection>,
    command: &str,
    out: &mut String,
) {
    describe_route(registries, state, order, command, "", out);
    let is_residue = |output: &deep_hearth::crafting::ManualCraftOutput| {
        registries
            .materials()
            .is_residual_commodity(output.commodity())
    };
    let split = recipe.outputs().iter().any(is_residue)
        && recipe.outputs().iter().any(|output| !is_residue(output));
    for (i, container) in inventory.local_containers().iter().enumerate() {
        let destination = container.stockpile();
        if !state
            .inventory()
            .get_stockpile(destination)
            .is_some_and(|pile| pile.storage_profile().can_store_phase(MaterialPhase::Solid))
        {
            continue;
        }
        describe_route(
            registries,
            state,
            MachineOrder {
                destination,
                ..order
            },
            command,
            &format!(" to {}", i + 1),
            out,
        );
        if split {
            describe_route(
                registries,
                state,
                MachineOrder {
                    waste: Some(destination),
                    ..order
                },
                command,
                &format!(" waste {}", i + 1),
                out,
            );
        }
    }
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
    let query = query.map(str::to_ascii_lowercase);
    let mut out = String::from(
        "Powered workshop (machine PROCESS STACK|C:STACK STATION STORE [batches] [to CONTAINER] [waste CONTAINER] [queue COUNT]):\nStations use gear indices; stores use power indices; stack and container indices use inventory. Default output: pack. Ready larger batches are suggestions, not necessarily the maximum; each route is checked independently.\n",
    );
    if state.production().powered_craft_orders().next().is_some() {
        out.push_str(&order_status(registries, state));
    }
    let mut matched = false;
    for variant in registries.crafting().powered_definitions() {
        let process = variant.process();
        let recipe = transform(registries, process)?;
        let name = registries
            .production()
            .get_process(process)
            .expect("authored process")
            .name();
        let input = registries
            .materials()
            .commodity_name(recipe.input())
            .unwrap_or("material");
        if query.as_ref().is_some_and(|q| {
            !name.to_ascii_lowercase().contains(q)
                && !input.to_ascii_lowercase().contains(q)
                && !recipe.outputs().iter().any(|output| {
                    registries
                        .materials()
                        .commodity_name(output.commodity())
                        .is_some_and(|label| label.to_ascii_lowercase().contains(q))
                })
        }) {
            continue;
        }
        matched = true;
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
            super::infrastructure::describe_missing(registries, state, process, &mut out);
        }
        let stacks = storage::stacks(&inventory)
            .filter(|(_, stack)| stack.commodity() == recipe.input())
            .collect::<Vec<_>>();
        let largest = stacks
            .iter()
            .map(|(_, stack)| stack.mass())
            .max()
            .unwrap_or(Mass::ZERO);
        if largest < recipe.input_mass() {
            let _ = writeln!(
                out,
                "     Needs one selected stack of {} g {input}; largest carried or local stack: {} g",
                view::grams(recipe.input_mass()),
                view::grams(largest)
            );
            continue;
        }
        for (k, station, l, store) in pairs {
            for (index, stack) in stacks
                .iter()
                .filter(|(_, stack)| stack.mass() >= recipe.input_mass())
            {
                let order = MachineOrder {
                    process,
                    stack: *stack,
                    station,
                    store,
                    mass: recipe.input_mass(),
                    destination: inventory.carried().stockpile(),
                    waste: None,
                    queued: None,
                };
                let command = format!("machine {} {index} {k} {l}", process.value());
                describe_stack_routes(
                    registries, state, &inventory, recipe, order, &command, &mut out,
                );
            }
        }
    }
    if !matched {
        if let Some(query) = query {
            let _ = writeln!(
                out,
                "No powered recipes match '{query}'. Try 'recipes find NAME' for manual processes."
            );
        }
    }
    Ok(out)
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    resolve_machine(registries, state, args)?.start(registries, state)
}

pub(super) fn resolve_machine(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<MachineOrder<MaterialStackProjection>, String> {
    let (args, queued) = match args {
        [operands @ .., "queue", count] => (
            operands,
            Some(u8::try_from(super::command::parse_repeat_count(count)?).expect("bounded count")),
        ),
        _ => (args, None),
    };
    let [process, stack, station, store, rest @ ..] = args else {
        return Err("usage: machine PROCESS STACK|C:STACK STATION STORE [batches] [to CONTAINER] [waste CONTAINER] [queue COUNT]".to_owned());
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
    Ok(MachineOrder {
        process,
        stack: stack.clone(),
        station,
        store,
        mass,
        destination,
        waste,
        queued,
    })
}

pub(super) fn order_status(registries: &Registries, state: &AppState) -> String {
    let mut orders = state.production().powered_craft_orders().peekable();
    if orders.peek().is_none() {
        return "No machine order.\n".to_owned();
    }
    let mut out = String::new();
    for order in orders {
        let name = registries
            .production()
            .get_process(order.process())
            .expect("authored process")
            .name();
        let status = if order.is_finished() {
            "complete".to_owned()
        } else if let Some(job) = order.active_job() {
            format!("active job {}", job.value())
        } else if !state.control_tick().is_simulation_boundary() {
            "awaiting resume; wait boundary".to_owned()
        } else {
            match validate_resume_powered_craft_order(registries, state, Some(order.id())) {
                Ok(()) => "ready; machine-order resume".to_owned(),
                Err(LocalOrderError::Craft(error)) => format!("blocked: {}", order_error(error)),
                Err(error) => format!("blocked: {error}"),
            }
        };
        out.push_str(&format!(
            "Machine order: {name}, {} g per batch; {}/{} complete; {status} | order #{} E{}.\n",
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
            let job = resume_powered_craft_order(&session.registries, &mut session.state, id)
                .map_err(|error| match error {
                    LocalOrderError::Craft(error) => order_error(error),
                    other => other.to_string(),
                })?;
            Ok(format!(
                "Resumed machine order; started job {}.\n",
                job.value()
            ))
        }
        ["cancel", rest @ ..] => {
            let id = super::command::parse_order_id(rest)?;
            cancel_powered_craft_order(&mut session.state, id)
                .map_err(|error| error.to_string())?;
            Ok("Cleared machine order; admitted work retained.\n".to_owned())
        }
        _ => Err("usage: machine-order [resume|cancel [ORDER_ID]]".to_owned()),
    }
}

impl MachineOrder<MaterialStackProjection> {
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
        if let Some(count) = self.queued {
            let request = self.request();
            let job =
                start_powered_craft_order(registries, state, request, count).map_err(|error| {
                    match error {
                        LocalOrderError::Craft(error) => order_error(error),
                        other => other.to_string(),
                    }
                })?;
            return Ok(format!(
                "Queued {count} fabrication batches; started job {}.\n{}",
                job.value(),
                order_status(registries, state)
            ));
        }
        let job = self
            .validate(registries, state)?
            .commit(state)
            .map_err(|e| e.to_string())?;
        let record = state
            .production()
            .get_job(job)
            .expect("started powered craft");
        let name = registries
            .production()
            .get_process(self.process)
            .expect("authored process")
            .name();
        Ok(format!(
            "Started {name} (job {}). Runs unattended; scheduled completion in {}. Use 'wait finish' or continue other work.\n",
            job.value(),
            activity::gathering_duration(record.completes_at().value() - state.tick().value())
        ))
    }
}
