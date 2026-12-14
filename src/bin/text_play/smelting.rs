//! Player-facing exact-local chemical workshop.
use super::{
    Session, activity,
    command::{parse_index, parse_repeat_count},
    equipment, power, storage, view,
};
use deep_hearth::content::{
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA, PROCESS_REDUCE_CASSITERITE, PROCESS_REDUCE_HEMATITE,
};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    ChemicalReactionKind, MissingReactionPrerequisite, PlayerReactionChoice, PlayerReactionRequest,
    chemical_reaction_energy, player_reaction_catalog, validate_start_player_reaction,
};
use deep_hearth::production::{
    ProcessId, ProductionJobId, cancel_reaction_order, resume_reaction_order, start_reaction_order,
};
use deep_hearth::{AppState, Registries};
use std::fmt::Write as _;

impl Session {
    pub(super) fn smelt(&mut self, args: &[&str]) -> Result<String, String> {
        match args {
            ["order"] => return Ok(order_status(&self.registries, &self.state)),
            ["resume", rest @ ..] => {
                let id = super::command::parse_order_id(rest)?;
                let job = resume_reaction_order(&self.registries, &mut self.state, id)
                    .map_err(|error| error.to_string())?;
                return Ok(format!(
                    "Resumed reaction order: started job {}.\n{}",
                    job.value(),
                    order_status(&self.registries, &self.state)
                ));
            }
            ["cancel", rest @ ..] => {
                let id = super::command::parse_order_id(rest)?;
                cancel_reaction_order(&mut self.state, id).map_err(|error| error.to_string())?;
                return Ok(
                    "Cancelled future reaction charges; any admitted job keeps its reservations.\n"
                        .to_owned(),
                );
            }
            _ => {}
        }
        let (process, operands) = reaction_operands(args);
        if operands.is_empty() {
            return catalog(&self.registries, &self.state, process);
        }
        let order = resolve_order(&self.registries, &self.state, args)?;
        self.execute_smelt_order(order)
    }

    pub(super) fn execute_smelt_order(&mut self, mut order: SmeltOrder) -> Result<String, String> {
        if let Some(count) = order.queued {
            let job =
                start_reaction_order(&self.registries, &mut self.state, order.request(), count)
                    .map_err(|error| error.to_string())?;
            return Ok(format!(
                "Assigned reaction order: started job {}.\n{}",
                job.value(),
                order_status(&self.registries, &self.state)
            ));
        }
        let Some(count) = order.repetitions else {
            return order
                .start_batch(&self.registries, &mut self.state)
                .map(|(_, report)| report);
        };
        if self.state.player_work().active().is_some()
            || self.state.logistics().has_pending_direct_action()
        {
            return Err(
                "finish existing work or a queued interaction before repeating reaction charges"
                    .to_owned(),
            );
        }
        let mut output = String::new();
        let mut completed = 0;
        for _ in 0..count {
            let (job, report) = match order.start_batch(&self.registries, &mut self.state) {
                Ok(started) => started,
                Err(error) if completed == 0 => return Err(error),
                Err(error) => {
                    let _ = writeln!(output, "Smelt repeat stopped: {error}");
                    break;
                }
            };
            output.push_str(&report);
            let (received, interrupted) = self.await_unattended_batch(job, &mut output)?;
            completed += usize::from(received);
            if !received || interrupted {
                output.push_str(
                    "Smelt repeat interrupted; inspect local production before continuing.\n",
                );
                break;
            }
            if completed == count {
                break;
            }
            match order.refresh_remainder(&self.registries, &self.state) {
                Ok(true) => {}
                Ok(false) => {
                    output.push_str("Smelt repeat stopped: selected reactant stack exhausted.\n");
                    break;
                }
                Err(error) => {
                    let _ = writeln!(output, "Smelt repeat stopped: {error}");
                    break;
                }
            }
        }
        let _ = writeln!(output, "Smelt repeat: {completed} batches completed.");
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}

pub(super) fn order_status(registries: &Registries, state: &AppState) -> String {
    let mut orders = state.production().reaction_orders().peekable();
    if orders.peek().is_none() {
        return "No assigned reaction order.\n".to_owned();
    }
    let mut out = String::new();
    for order in orders {
        let name = registries
            .production()
            .get_process(order.process())
            .expect("validated order process")
            .name();
        let status = if order.is_finished() {
            if super::power::final_handoff_pending(state, order.id()) {
                "upstream complete; final handoff pending"
            } else {
                "complete"
            }
            .to_owned()
        } else if let Some(job) = order.active_job() {
            format!("job {} active", job.value())
        } else {
            format!(
                "awaiting resume; restore the original route, wait boundary, then 'smelt resume {}'",
                order.id().value()
            )
        };
        let _ = writeln!(
            out,
            "Reaction order: {name} | {}/{} charges completed | {status} | order #{} E{}.",
            order.completed(),
            order.total(),
            order.id().value(),
            order.equipment().value()
        );
    }
    out
}

fn reaction_operands<'a>(args: &'a [&'a str]) -> (ProcessId, &'a [&'a str]) {
    match args {
        ["iron", rest @ ..] => (PROCESS_REDUCE_HEMATITE, rest),
        ["tin", rest @ ..] => (PROCESS_REDUCE_CASSITERITE, rest),
        ["lead", rest @ ..] => (PROCESS_PRECIPITATE_LEAD_FROM_GALENA, rest),
        _ => (PROCESS_PRECIPITATE_LEAD_FROM_GALENA, args),
    }
}

fn catalog(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let definition = registries
        .ore_processing()
        .get_chemical_reaction(process)
        .ok_or("Reaction unavailable")?;
    let charge = definition.charge();
    let energy =
        chemical_reaction_energy(registries, process).ok_or("Reaction energy unavailable")?;
    let name = |key| {
        registries
            .materials()
            .commodity_name(key)
            .unwrap_or("unknown material")
    };
    let (title, reductant, guidance) = match definition.kind() {
        ChemicalReactionKind::LeadPrecipitation => (
            "Lead precipitation",
            "iron scrap, chips or reduced bloom",
            "Build a four-pot arc furnace (assemble 46), double-rack electrical buffer (build-power 18), refractory vessel (place-store 13), and designate ground for hot solid matte. Cast via 'thermal find lead'. See 'smelt iron' for a route from hematite and 'smelt tin' for tin oxide.",
        ),
        ChemicalReactionKind::HematiteReduction => (
            "Iron reduction",
            "crushed graphite",
            "Build a sealed oxide reduction furnace (assemble 65), quad-rack electrical buffer (build-power 19), and sealed refractory exhaust receiver (place-store 14). For receiver turnover build a cooled exhaust bank (place-store 19) and use 'thermal find exhaust'. Already-cooled exhaust can move between sealed enclosures using 'storage' and 'seal-transfer'. Designate open ground for hot solid iron bloom. Cool using 'wait cool CONTAINER' or 'thermal find bloom'; cooled bloom supplies 'smelt lead'. Use 'thermal find remelt iron' for the graphite refractory furnace and vessel, then 'thermal find cast iron ingot' for the graphite mold.",
        ),
        ChemicalReactionKind::TinReduction => (
            "Tin reduction",
            "crushed graphite",
            "Build a sealed oxide reduction furnace (assemble 65), quad-rack electrical buffer (build-power 19), refractory vessel (place-store 13), and sealed refractory exhaust receiver (place-store 14). The receiver must have enough remaining capacity; captured gas cannot be hand-transferred or vented. Build a cooled exhaust bank (place-store 19) and use 'thermal find exhaust' for sealed cooling into the bank, or 'seal-transfer' for already-cooled exhaust. Cast via 'thermal find tin'.",
        ),
    };
    let mut out = format!(
        "{title}: {} g pure {} + {} g pure {reductant} -> {} g {} + {} g {}. Requires {} electrical energy.\nUse 'smelt [lead|tin|iron] ORE REDUCTANT STATION POWER PRODUCT RESIDUE [repeat COUNT | queue COUNT]'. Both inputs must share one source (pack or local container). Station indices: 'gear'; power indices: 'power'; output indices: 'storage'.\n{guidance}\nLocal reactant stacks:\n",
        view::grams(charge.ore_mass),
        name(charge.ore),
        view::grams(charge.reductant_mass),
        view::grams(charge.primary_mass),
        name(charge.primary),
        view::grams(charge.residue_mass),
        name(charge.residue),
        power::joule_label(energy)
    );
    let mut found = false;
    for (index, stack) in storage::stacks(&inventory) {
        let commodity = stack.commodity();
        let required = if commodity == charge.ore {
            charge.ore_mass
        } else if charge.matches_reductant(commodity) {
            charge.reductant_mass
        } else {
            continue;
        };
        found = true;
        let purity = if stack.composition().parts_per_million(commodity.material()) == 1_000_000 {
            "pure"
        } else {
            "mixed; sort first"
        };
        let _ = writeln!(
            out,
            "  {index}: {} | {} g | {} C | {purity}",
            name(commodity),
            view::grams(stack.mass()),
            view::celsius(stack.temperature()),
        );
        if stack.mass() < required {
            let _ = writeln!(
                out,
                "     Needs {} g in this exact stack for one charge.",
                view::grams(required)
            );
        }
    }
    if !found {
        out.push_str("  No matching reactant stacks.\n");
    }
    append_reaction_choices(registries, state, &inventory, process, energy, &mut out);
    Ok(out)
}

fn append_reaction_choices(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    process: ProcessId,
    required_energy: deep_hearth::core::quantity::Energy,
    out: &mut String,
) {
    let catalog = player_reaction_catalog(registries, state, inventory, process);
    out.push_str(
        "Local charge routes (current admission; refresh indices after inventory changes):\n",
    );
    if catalog.choices.is_empty() {
        out.push_str("  No complete local charge route.\n");
        append_missing_prerequisites(registries, process, &catalog.missing, out);
        super::infrastructure::describe_missing_for_charge(
            registries,
            state,
            process,
            required_energy,
            out,
        );
        return;
    }
    let metal = match process {
        PROCESS_REDUCE_HEMATITE => "iron",
        PROCESS_REDUCE_CASSITERITE => "tin",
        _ => "lead",
    };
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    for choice in catalog.choices {
        append_choice(inventory, (&stations, &stores), metal, choice, out);
    }
}

fn append_missing_prerequisites(
    registries: &Registries,
    process: ProcessId,
    missing: &[MissingReactionPrerequisite],
    out: &mut String,
) {
    use MissingReactionPrerequisite::*;
    let charge = registries
        .ore_processing()
        .get_chemical_reaction(process)
        .expect("authored reaction")
        .charge();
    for requirement in missing {
        let (role, commodity) = match requirement {
            ChargePair => {
                out.push_str("     Needs both pure reactants in sufficient exact stacks in one local stockpile.\n");
                continue;
            }
            ProductDestination => ("product", charge.primary),
            ResidueDestination => ("residue", charge.residue),
            Station | EnergyCapacity => continue,
        };
        let name = registries
            .materials()
            .commodity_name(commodity)
            .expect("authored reaction output");
        let _ = writeln!(
            out,
            "     Needs local {role} destination rated for hot {name}; inspect 'storage'."
        );
    }
}

fn append_choice(
    inventory: &PlayerInventoryProjection,
    (stations, stores): (
        &[deep_hearth::equipment::EquipmentId],
        &[deep_hearth::energy::EnergyStoreId],
    ),
    metal: &str,
    choice: PlayerReactionChoice<'_>,
    out: &mut String,
) {
    let request = choice.request;
    let stack_index = |stack: &MaterialStackProjection| {
        storage::stacks(inventory)
            .find(|(_, entry)| *entry == stack)
            .expect("projected reaction stack")
            .0
    };
    let destination = |id| {
        inventory
            .local_containers()
            .iter()
            .position(|pile| pile.stockpile() == id)
            .expect("projected reaction destination")
            + 1
    };
    let station = stations
        .iter()
        .position(|id| *id == request.equipment)
        .expect("projected reaction station")
        + 1;
    let store = stores
        .iter()
        .position(|id| *id == request.energy_store)
        .expect("projected reaction energy store")
        + 1;
    let status = choice.admission.map_or_else(
        |error| format!("blocked: {}", super::errors::work_start_error(error)),
        |preview| {
            format!(
                "{} | ready",
                activity::gathering_duration(preview.duration.value())
            )
        },
    );
    let _ = writeln!(
        out,
        "  smelt {metal} {} {} {station} {store} {} {} | {status}",
        stack_index(request.ore),
        stack_index(request.reductant),
        destination(request.primary_destination),
        destination(request.residue_destination)
    );
}

pub(super) struct SmeltOrder {
    process: ProcessId,
    ore: MaterialStackProjection,
    reductant: MaterialStackProjection,
    equipment: EquipmentId,
    energy_store: EnergyStoreId,
    primary_destination: StockpileId,
    residue_destination: StockpileId,
    repetitions: Option<usize>,
    queued: Option<u8>,
}

pub(super) fn resolve_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<SmeltOrder, String> {
    let (process, args) = reaction_operands(args);
    let (args, repetitions, queued) = match args {
        [operands @ .., "repeat", count] => (operands, Some(parse_repeat_count(count)?), None),
        [operands @ .., "queue", count] => (
            operands,
            None,
            Some(u8::try_from(parse_repeat_count(count)?).expect("bounded repeat count")),
        ),
        _ => (args, None, None),
    };
    if args.len() != 6 {
        return Err(
            "Use 'smelt [lead|tin|iron] ORE REDUCTANT STATION POWER PRODUCT RESIDUE [repeat COUNT | queue COUNT]'".to_owned(),
        );
    }
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    Ok(SmeltOrder {
        process,
        ore: storage::stack(&inventory, args[0])?.clone(),
        reductant: storage::stack(&inventory, args[1])?.clone(),
        equipment: stations[parse_index(args[2], stations.len())? - 1],
        energy_store: stores[parse_index(args[3], stores.len())? - 1],
        primary_destination: storage::destination(&inventory, args[4])?,
        residue_destination: storage::destination(&inventory, args[5])?,
        repetitions,
        queued,
    })
}

impl SmeltOrder {
    pub(super) fn refresh(&mut self, registries: &Registries, state: &AppState) -> bool {
        let (Ok(ore), Ok(reductant)) = (
            self.ore.refreshed(registries, state),
            self.reductant.refreshed(registries, state),
        ) else {
            return false;
        };
        self.ore = ore;
        self.reductant = reductant;
        true
    }

    /// Keep the exact remaining cohorts; never reselect a row that now
    /// refers to another lot after either reactant is consumed.
    fn refresh_remainder(
        &mut self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<bool, String> {
        let Some((ore, reductant)) = self
            .request()
            .remaining_after_charge(registries, state)
            .map_err(|error| error.to_string())?
        else {
            return Ok(false);
        };
        self.ore = ore;
        self.reductant = reductant;
        Ok(true)
    }

    fn request(&self) -> PlayerReactionRequest<'_> {
        PlayerReactionRequest {
            process: self.process,
            ore: &self.ore,
            reductant: &self.reductant,
            equipment: self.equipment,
            energy_store: self.energy_store,
            primary_destination: self.primary_destination,
            residue_destination: self.residue_destination,
        }
    }

    fn start_batch(
        &self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(ProductionJobId, String), String> {
        let process = self.process;
        let (preview, validated) =
            validate_start_player_reaction(registries, state, self.request())
                .map_err(super::errors::work_start_error)?;
        let job = validated.commit(state).map_err(|e| e.to_string())?;
        let name = registries
            .production()
            .get_process(process)
            .expect("authored chemical reaction")
            .name();
        Ok((
            job,
            format!(
                "Started {name}: {} electrical energy, {}. Both output destinations reserved.\n",
                power::joule_label(preview.required_energy),
                activity::gathering_duration(preview.duration.value())
            ),
        ))
    }
}
