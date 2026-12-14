//! Powered ore preparation routes over the owner's exact actor-visible choices.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    PlayerPoweredOreChargeNeed, PlayerPoweredOreOperation, PlayerPoweredOreOptionError,
    ScreeningBatchError, ScreeningResolutionError, player_local_powered_ore_catalog,
    player_local_powered_ore_options, resolve_representable_screening_mass,
    validate_start_player_powered_ore_option_routed,
};
use deep_hearth::production::{
    ProcessId, ProductionJobId, cancel_powered_ore_order, resume_powered_ore_order,
    split_powered_ore_order, start_powered_ore_order, validate_resume_powered_ore_order,
};
use deep_hearth::registry::{CommodityUse, ProcessExecutionFamily};
use deep_hearth::{AppState, Registries};

use super::{
    Session, activity,
    command::{parse_index, parse_repeat_count},
    equipment, infrastructure, power, quantity, storage, view,
};

fn custody(inventory: &PlayerInventoryProjection, id: StockpileId) -> String {
    if inventory.carried().stockpile() == id {
        return "carried".to_owned();
    }
    inventory
        .local_containers()
        .iter()
        .position(|container| container.stockpile() == id)
        .map_or_else(
            || "unknown local custody".to_owned(),
            |i| format!("container {}", i + 1),
        )
}

fn verb(operation: PlayerPoweredOreOperation) -> &'static str {
    match operation {
        PlayerPoweredOreOperation::Comminution => "crush",
        PlayerPoweredOreOperation::Separation => "separate",
        PlayerPoweredOreOperation::Screening => "screen",
    }
}

fn equipment_label(
    inventory: &PlayerInventoryProjection,
    stations: &[deep_hearth::equipment::EquipmentId],
    equipment: deep_hearth::equipment::EquipmentId,
) -> Result<String, String> {
    if let Some(i) = stations.iter().position(|id| *id == equipment) {
        Ok(format!("gear {}", i + 1))
    } else if let Some(i) = inventory
        .equipment()
        .iter()
        .position(|item| item.equipment() == equipment)
    {
        Ok(format!("carried equipment {}", i + 1))
    } else {
        Err("powered ore option has no visible equipment".to_owned())
    }
}

pub(super) fn command(
    session: &mut Session,
    args: &[&str],
    operation: PlayerPoweredOreOperation,
) -> Result<String, String> {
    match args {
        [] => catalog(&session.registries, &session.state, operation, None),
        ["find"] => Err("find requires a process or material name".to_owned()),
        ["find", terms @ ..] => catalog(
            &session.registries,
            &session.state,
            operation,
            Some(&terms.join(" ")),
        ),
        _ => {
            if !session.state.control_tick().is_simulation_boundary() {
                return Err(format!(
                    "Use 'wait boundary', then refresh '{}' before selecting a batch; or prefix the command with 'begin'.",
                    verb(operation)
                ));
            }
            let order = resolve_order(&session.registries, &session.state, args, operation)?;
            session.execute_powered_ore_order(order)
        }
    }
}

fn catalog(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
    query: Option<&str>,
) -> Result<String, String> {
    let preview = player_local_powered_ore_catalog(registries, state, operation)
        .map_err(|e| e.to_string())?;
    let options = preview.options;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let mut out = format!(
        "Powered {} ({} OPTION [grams]{} [repeat COUNT | queue COUNT]):\n",
        match operation {
            PlayerPoweredOreOperation::Comminution => "comminution",
            PlayerPoweredOreOperation::Separation => "constituent separation",
            PlayerPoweredOreOperation::Screening => "particle-size screening",
        },
        verb(operation),
        match operation {
            PlayerPoweredOreOperation::Comminution => "",
            PlayerPoweredOreOperation::Separation => " [waste DEST]",
            PlayerPoweredOreOperation::Screening => " [coarse DEST]",
        }
    );
    match operation {
        PlayerPoweredOreOperation::Separation => out.push_str("Recovered material and physical residue share the selected destination by default. Use waste DEST (container number or pack) for the residue.\n"),
        PlayerPoweredOreOperation::Screening => out.push_str("Screening needs a ground feed with size classes on both sides of the screen aperture. Fine and coarse outputs retain separate size profiles; use coarse DEST (container number or pack) to route the coarse stream elsewhere. The maximum is rounded down only to an exactly representable partition; explicit amounts are validated without rounding.\n"),
        PlayerPoweredOreOperation::Comminution => {}
    }
    out.push_str("Use find NAME to filter process or feed names without changing option numbers. Split routes use the listed maximum as a conservative limit and revalidate both destinations.\n");
    out.push_str("Repeat 1-32 exact batches from the original feed and route; each needs stored energy and free output capacity. No automatic generation. Stops on interruptions, depletion or changed admission.\n");
    let query = query.map(str::to_lowercase);
    let mut matches = 0;
    for (index, option) in options.iter().enumerate() {
        let source = std::iter::once(inventory.carried())
            .chain(inventory.local_containers())
            .find(|record| record.stockpile() == option.source())
            .expect("visible source");
        let stack = source
            .stacks()
            .iter()
            .position(|stack| stack == option.feed_stack())
            .ok_or("powered ore option has no matching visible stack")?;
        let equipment_name = state
            .equipment()
            .get_equipment(option.equipment())
            .and_then(|record| registries.equipment().get_equipment(record.definition()))
            .map_or("equipment", |d| d.name());
        let tool = equipment_label(&inventory, &stations, option.equipment())?;
        let store = stores
            .iter()
            .position(|id| *id == option.energy_store())
            .ok_or("powered ore option has no visible power store")?;
        let process = registries
            .production()
            .get_process(option.process())
            .expect("authored process")
            .name();
        let feed = registries
            .materials()
            .commodity_name(option.feed())
            .unwrap_or("material");
        if query.as_ref().is_some_and(|q| {
            !process.to_lowercase().contains(q) && !feed.to_lowercase().contains(q)
        }) {
            continue;
        }
        matches += 1;
        let _ = writeln!(
            out,
            "  {}. {process} | {} stack {}: {feed}, {} g at {} C{} -> {}",
            index + 1,
            custody(&inventory, option.source()),
            stack + 1,
            view::grams(option.feed_stack().mass()),
            view::celsius(option.feed_stack().temperature()),
            view::particle_size_hint(option.feed_stack()),
            custody(&inventory, option.destination())
        );
        let _ = writeln!(
            out,
            "     {tool} ({equipment_name}), power store {} | max {} g in {} | {}{}",
            store + 1,
            view::grams(option.maximum_mass()),
            activity::gathering_duration(option.duration_for_maximum().value()),
            power::joule_label(option.required_energy_for_maximum()),
            if option.deferred_until_boundary() {
                " | wait boundary, then refresh choices"
            } else {
                " | ready"
            }
        );
    }
    if options.is_empty() {
        out.push_str("  No currently feasible local powered batch. Check ore feed, compatible assembled gear, charged power stores, and destination headroom. Use 'gear', 'power' and 'inventory'.\n");
        if stores.is_empty() {
            out.push_str("  No local mechanical or electrical power store; inspect 'power' for construction options.\n");
        }
        for (index, id) in stores.iter().enumerate() {
            let record = state.energy().get_store(*id).expect("visible store");
            let definition = registries
                .energy()
                .get_store(record.definition())
                .expect("authored store");
            let _ = writeln!(
                out,
                "  Power store {}: {} | {} / {}{}",
                index + 1,
                definition.name(),
                power::joule_label(record.stored()),
                power::joule_label(definition.capacity()),
                if record.stored().is_zero() {
                    " | empty; inspect 'power' for generation commands, then refresh"
                } else {
                    ""
                },
            );
        }
    } else if matches == 0 {
        out.push_str("  No matching feasible local powered batch.\n");
    }
    if matches == 0 {
        let matching = query
            .as_deref()
            .map(|query| matching_authored_processes(registries, query));
        describe_missing_powered_infrastructure(
            registries,
            state,
            operation,
            matching.as_ref(),
            &mut out,
        );
        if operation == PlayerPoweredOreOperation::Screening {
            describe_screen_feed(
                registries,
                &inventory,
                query.as_deref(),
                matching.as_ref(),
                &mut out,
            );
        }
    }
    append_charge_needs(
        registries,
        state,
        &inventory,
        &preview.charge_needs,
        query.as_deref(),
        &mut out,
    )?;
    Ok(out)
}

/// Charge-limited feed candidates are unnumbered: they cannot be selected as
/// commands until the ordinary menu resolves the charged route.
fn append_charge_needs(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    needs: &[PlayerPoweredOreChargeNeed],
    query: Option<&str>,
    out: &mut String,
) -> Result<(), String> {
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let mut count = 0;
    for need in needs {
        let process = registries
            .production()
            .get_process(need.process)
            .expect("authored process")
            .name();
        let feed = registries
            .materials()
            .commodity_name(need.feed_stack.commodity())
            .unwrap_or("material");
        if query.is_some_and(|q| {
            !process.to_lowercase().contains(q) && !feed.to_lowercase().contains(q)
        }) {
            continue;
        }
        let stack = storage::stacks(inventory)
            .find(|(_, stack)| *stack == &need.feed_stack)
            .ok_or("charge candidate has no matching visible stack")?
            .0;
        let tool = equipment_label(inventory, &stations, need.equipment)?;
        let store = stores
            .iter()
            .position(|&id| id == need.store)
            .ok_or("charge candidate has no visible power store")?
            + 1;
        let _ = writeln!(
            out,
            "  Charge-limited: {process} | stack {stack}: {feed} | {tool}, power store {store} | {} g needs {} total, {} available",
            view::grams(need.mass),
            power::joule_label(need.required_energy),
            power::joule_label(need.available_energy),
        );
        count += 1;
    }
    if count != 0 {
        out.push_str("  Inspect 'power' for a compatible generator and use 'target JOULES' with the total charge above. Refresh the ore choices after charging; output custody and full admission remain to be checked. Charge-limited candidates are not numbered work choices.\n");
    }
    Ok(())
}

/// Explain observable feed shape even when equipment, charge or custody
/// prevents the owner from returning a feasible operation.
fn describe_screen_feed(
    registries: &Registries,
    inventory: &PlayerInventoryProjection,
    query: Option<&str>,
    matching: Option<&BTreeSet<ProcessId>>,
    out: &mut String,
) {
    for definition in registries.ore_processing().screening_definitions() {
        if matching.is_some_and(|processes| !processes.contains(&definition.process())) {
            continue;
        }
        let name = registries
            .production()
            .get_process(definition.process())
            .expect("authored process")
            .name();
        let _ = writeln!(
            out,
            "  {name}: {} µm aperture",
            definition.aperture().micrometers()
        );
        for (index, stack) in storage::stacks(inventory)
            .filter(|(_, stack)| stack.commodity().form() == definition.input_form())
        {
            let feed = registries
                .materials()
                .commodity_name(stack.commodity())
                .unwrap_or("material");
            if query.is_some_and(|q| {
                !name.to_lowercase().contains(q) && !feed.to_lowercase().contains(q)
            }) {
                continue;
            }
            let result = stack
                .particle_size_distribution()
                .ok_or(ScreeningBatchError::MissingParticleSize)
                .and_then(|distribution| {
                    resolve_representable_screening_mass(definition, distribution, stack.mass())
                });
            let status = match result {
                Ok(mass) if mass.is_zero() => {
                    "no positive exactly representable partition at this mass".to_owned()
                }
                Ok(_) => "size partition compatible; other admission checks still apply".to_owned(),
                Err(error) => error.to_string(),
            };
            let _ = writeln!(
                out,
                "     Stack {index}: {feed} | {} g{} | {status}",
                view::grams(stack.mass()),
                view::particle_size_hint(stack)
            );
        }
        for preparation in registries
            .ore_processing()
            .comminution_definitions()
            .filter(|process| process.output_form() == definition.input_form())
        {
            let distribution = preparation.output_particle_size_distribution();
            // One milligram per weight unit represents the authored output exactly.
            // This only tests the nominal particle partition, not runtime admission.
            if !resolve_representable_screening_mass(
                definition,
                distribution,
                Mass::from_milligrams(distribution.total_weight()),
            )
            .is_ok_and(|mass| !mass.is_zero())
            {
                continue;
            }
            let preparation_name = registries
                .production()
                .get_process(preparation.process())
                .expect("authored process")
                .name();
            let _ = writeln!(
                out,
                "     Possible feed preparation: 'crush find {preparation_name}' (authored output partitions at this aperture; check current admission)."
            );
        }
    }
}

/// Nominal input relationships include absent feed, not only admitted local choices.
fn matching_authored_processes(registries: &Registries, query: &str) -> BTreeSet<ProcessId> {
    let mut processes = registries
        .production()
        .definitions()
        .filter(|process| process.name().to_lowercase().contains(query))
        .map(|process| process.id())
        .collect::<BTreeSet<_>>();
    for commodity in registries.materials().commodities().filter(|&commodity| {
        registries
            .materials()
            .commodity_name(commodity)
            .is_some_and(|name| name.to_lowercase().contains(query))
    }) {
        if let Some(entry) = registries.commodity_handbook_entry(commodity) {
            processes.extend(entry.uses().iter().filter_map(|usage| match usage {
                CommodityUse::OreProcessing { process } => Some(*process),
                _ => None,
            }));
        }
    }
    processes
}

/// Nominal topology for missing routes is useful before the player has the
/// feed, machinery, or charge needed to produce an admitted option.
fn describe_missing_powered_infrastructure(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
    matching: Option<&BTreeSet<ProcessId>>,
    out: &mut String,
) {
    let family = match operation {
        PlayerPoweredOreOperation::Comminution => ProcessExecutionFamily::Comminution,
        PlayerPoweredOreOperation::Separation => ProcessExecutionFamily::ConstituentSeparation,
        PlayerPoweredOreOperation::Screening => ProcessExecutionFamily::Screening,
    };
    let local_equipment = state
        .available_local_equipment()
        .map(|record| record.definition())
        .collect::<BTreeSet<_>>();
    let local_stores = state
        .available_local_energy_stores()
        .map(|record| record.definition())
        .collect::<BTreeSet<_>>();
    let mut missing_equipment = BTreeSet::new();
    let mut missing_stores = BTreeSet::new();
    for process in registries.production().definitions() {
        if matching.is_some_and(|processes| !processes.contains(&process.id())) {
            continue;
        }
        let Some(topology) = registries.process_topology(process.id()) else {
            continue;
        };
        if topology.execution_family() != family {
            continue;
        }
        let providers = topology.nominal_providers();
        if !providers.iter().any(|id| local_equipment.contains(id)) {
            missing_equipment.extend(providers.iter().copied().filter(|id| {
                registries
                    .equipment()
                    .get_equipment(*id)
                    .is_some_and(|definition| {
                        definition.assembly_profile().is_some()
                            || definition.upgrade_profile().is_some()
                    })
            }));
        }
        let stores = topology.compatible_energy_stores();
        if !stores.iter().any(|id| local_stores.contains(id)) {
            missing_stores.extend(stores.iter().copied().filter(|id| {
                registries
                    .energy()
                    .get_store(*id)
                    .is_some_and(|definition| definition.assembly_profile().is_some())
            }));
        }
    }
    if !missing_equipment.is_empty() {
        let labels = missing_equipment
            .iter()
            .filter_map(|id| registries.equipment().get_equipment(*id))
            .map(|definition| infrastructure::equipment_label(registries, definition))
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "  Missing local equipment for some authored routes: {labels}"
        );
    }
    if !missing_stores.is_empty() {
        let labels = missing_stores
            .iter()
            .filter_map(|id| registries.energy().get_store(*id))
            .map(infrastructure::store_label)
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "  Missing compatible local energy store for some authored routes: {labels}"
        );
    }
    if !missing_equipment.is_empty() || !missing_stores.is_empty() {
        out.push_str("  These are construction possibilities for this operation, not a promise of feed suitability or batch readiness.\n");
    }
}

fn batch_blocker(error: PlayerPoweredOreOptionError) -> String {
    match error {
        PlayerPoweredOreOptionError::Screening(ScreeningResolutionError::Batch(
            ScreeningBatchError::UnrepresentableClassMass {
                mass,
                undersize_weight,
                total_weight,
            },
        )) => format!(
            "{} g cannot be split exactly at milligram precision (fine fraction {undersize_weight}/{total_weight}); choose a representable amount or omit grams to use the listed maximum",
            view::grams(mass)
        ),
        PlayerPoweredOreOptionError::AboveCurrentMaximum { requested, maximum } => format!(
            "requested {} g exceeds the current batch maximum of {} g",
            view::grams(requested),
            view::grams(maximum)
        ),
        PlayerPoweredOreOptionError::ZeroMass => "powered batch mass must be positive".to_owned(),
        PlayerPoweredOreOptionError::SecondaryOutputNotAvailable => {
            "this process has no secondary output stream".to_owned()
        }
        PlayerPoweredOreOptionError::Screening(error) => error.to_string(),
        PlayerPoweredOreOptionError::Comminution(error) => error.to_string(),
        PlayerPoweredOreOptionError::Separation(error) => error.to_string(),
        PlayerPoweredOreOptionError::Start(error) => error.to_string(),
        PlayerPoweredOreOptionError::Stack(error) => error.to_string(),
    }
}

pub(super) struct PoweredOreOrder {
    operation: PlayerPoweredOreOperation,
    option: deep_hearth::ore_processing::PlayerPoweredOreOption,
    mass: Mass,
    secondary: Option<StockpileId>,
    repetitions: Option<usize>,
    queued: Option<u8>,
}

pub(super) fn resolve_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
    operation: PlayerPoweredOreOperation,
) -> Result<PoweredOreOrder, String> {
    let (args, repetitions, queued) = match args {
        [operands @ .., "repeat", count] => (operands, Some(parse_repeat_count(count)?), None),
        [operands @ .., "queue", count] => (
            operands,
            None,
            Some(u8::try_from(parse_repeat_count(count)?).expect("bounded count")),
        ),
        _ => (args, None, None),
    };
    if args.is_empty() || args[0] == "find" {
        return Err(format!(
            "begin {} requires a numbered batch option",
            verb(operation)
        ));
    }
    let options = player_local_powered_ore_options(registries, state, operation)
        .map_err(|e| e.to_string())?;
    let option = &options[parse_index(args[0], options.len())? - 1];
    let (mass, rest) = match args[1..].split_first() {
        Some((amount, rest)) if !matches!(*amount, "waste" | "coarse") => (
            quantity::parse_decimal_grams(amount, "powered batch mass")?,
            rest,
        ),
        _ => (option.maximum_mass(), &args[1..]),
    };
    let secondary = match (operation, rest) {
        (_, []) => None,
        (PlayerPoweredOreOperation::Separation, ["waste", destination])
        | (PlayerPoweredOreOperation::Screening, ["coarse", destination]) => {
            let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            let destination = storage::destination(&inventory, destination)?;
            if destination == option.destination() {
                return Err("secondary destination must differ; omit routing to combine outputs".to_owned());
            }
            Some(destination)
        }
        _ => return Err("use separate OPTION [grams] [waste DEST] or screen OPTION [grams] [coarse DEST]; crush has one output".to_owned()),
    };
    Ok(PoweredOreOrder {
        operation,
        option: option.clone(),
        mass,
        secondary,
        repetitions,
        queued,
    })
}

impl PoweredOreOrder {
    pub(super) fn refresh(
        &mut self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<bool, String> {
        let Ok(stack) = self.option.feed_stack().refreshed(registries, state) else {
            return Ok(false);
        };
        self.refresh_feed(registries, state, &stack)
    }

    fn refresh_feed(
        &mut self,
        registries: &Registries,
        state: &AppState,
        stack: &deep_hearth::inventory::MaterialStackProjection,
    ) -> Result<bool, String> {
        let options = player_local_powered_ore_options(registries, state, self.operation)
            .map_err(|e| e.to_string())?;
        let Some(current) = options.into_iter().find(|option| {
            option.feed_stack() == stack
                && option.process() == self.option.process()
                && option.equipment() == self.option.equipment()
                && option.energy_store() == self.option.energy_store()
                && option.destination() == self.option.destination()
        }) else {
            return Ok(false);
        };
        self.option = current;
        Ok(true)
    }

    fn start_batch(
        &self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(ProductionJobId, String), String> {
        let (option, mass, secondary) = (&self.option, self.mass, self.secondary);
        let routing = if let Some(secondary) = secondary {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            format!(
                " Primary output: {}; secondary output: {}.",
                custody(&inventory, option.destination()),
                custody(&inventory, secondary)
            )
        } else {
            String::new()
        };
        let job = validate_start_player_powered_ore_option_routed(
            registries, state, option, mass, secondary,
        )
        .map_err(batch_blocker)?
        .commit(state)
        .map_err(|e| e.to_string())?;
        let record = state.production().get_job(job).expect("started batch");
        let process = registries
            .production()
            .get_process(record.process())
            .expect("authored process")
            .name();
        Ok((
            job,
            format!(
                "Started {process} (job {}) on {} g; scheduled completion in {}. Runs unattended.{routing} Use 'wait finish'.\n",
                job.value(),
                view::grams(mass),
                activity::gathering_duration(record.completes_at().value() - state.tick().value())
            ),
        ))
    }
}

impl Session {
    pub(super) fn execute_powered_ore_order(
        &mut self,
        mut order: PoweredOreOrder,
    ) -> Result<String, String> {
        if let Some(count) = order.queued {
            let job = start_powered_ore_order(
                &self.registries,
                &mut self.state,
                &order.option,
                order.mass,
                order.secondary,
                count,
            )
            .map_err(order_blocker)?;
            return Ok(format!(
                "Queued {count} powered ore batches; started job {}.\n{}",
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
                "finish existing work or a queued interaction before repeating powered batches"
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
                    let _ = writeln!(output, "Powered repeat stopped: {error}");
                    break;
                }
            };
            output.push_str(&report);
            let (received, interrupted) = self.await_unattended_batch(job, &mut output)?;
            completed += usize::from(received);
            if !received || interrupted {
                output.push_str(
                    "Powered repeat interrupted; inspect local production before continuing.\n",
                );
                break;
            }
            if completed == count {
                break;
            }
            let remainder = match order.option.feed_stack().remainder_after_consumption(
                &self.registries,
                &self.state,
                order.mass,
            ) {
                Ok(Some(remainder)) => remainder,
                Ok(None) => {
                    output.push_str("Powered repeat stopped: selected stack exhausted.\n");
                    break;
                }
                Err(error) => {
                    let _ = writeln!(output, "Powered repeat stopped: {error}");
                    break;
                }
            };
            if !order.refresh_feed(&self.registries, &self.state, &remainder)? {
                output.push_str("Powered repeat stopped: original route no longer feasible; inspect ore choices and power.\n");
                break;
            }
        }
        let _ = writeln!(output, "Powered repeat: {completed} batches completed.");
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}

fn order_blocker(error: deep_hearth::production::LocalOrderError) -> String {
    match error {
        deep_hearth::production::LocalOrderError::Ore(error) => batch_blocker(error),
        other => other.to_string(),
    }
}

pub(super) fn order_needs_smaller_batch(
    registries: &Registries,
    state: &AppState,
    id: ProductionJobId,
) -> bool {
    use deep_hearth::ore_processing::{
        ComminutionResolutionError, ConstituentSeparationResolutionError,
    };
    use deep_hearth::production::LocalOrderError;
    matches!(
        validate_resume_powered_ore_order(registries, state, Some(id)),
        Err(LocalOrderError::Ore(
            PlayerPoweredOreOptionError::Comminution(
                ComminutionResolutionError::BatchMassExceeded { .. }
            ) | PlayerPoweredOreOptionError::Separation(
                ConstituentSeparationResolutionError::BatchMassExceeded { .. }
            ) | PlayerPoweredOreOptionError::Screening(
                ScreeningResolutionError::BatchMassExceeded { .. }
            ) | PlayerPoweredOreOptionError::AboveCurrentMaximum { .. }
        ))
    )
}

pub(super) fn order_status(registries: &Registries, state: &AppState) -> String {
    let mut orders = state.production().powered_ore_orders().peekable();
    if orders.peek().is_none() {
        return "No powered ore order.\n".to_owned();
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
            match validate_resume_powered_ore_order(registries, state, Some(order.id())) {
                Ok(()) => "ready; ore-order resume".to_owned(),
                Err(error) => {
                    let hint = if order_needs_smaller_batch(registries, state, order.id()) {
                        format!(
                            "; service equipment or ore-order split {} 2",
                            order.id().value()
                        )
                    } else {
                        String::new()
                    };
                    format!("blocked: {}{hint}", order_blocker(error))
                }
            }
        };
        out.push_str(&format!(
        "Powered ore order: {name}, {} g per remaining batch; {}/{} complete; {status} | order #{} E{}.\n",
        view::grams(order.batch_mass()),
        order.completed(),
        order.total(), order.id().value(), order.equipment().value()
    ));
    }
    out
}

pub(super) fn control(session: &mut super::Session, args: &[&str]) -> Result<String, String> {
    match args {
        [] => Ok(order_status(&session.registries, &session.state)),
        ["resume", rest @ ..] => {
            let id = super::command::parse_order_id(rest)?;
            let job = resume_powered_ore_order(&session.registries, &mut session.state, id)
                .map_err(order_blocker)?;
            Ok(format!("Resumed ore order; started job {}.\n", job.value()))
        }
        ["cancel", rest @ ..] => {
            let id = super::command::parse_order_id(rest)?;
            cancel_powered_ore_order(&mut session.state, id).map_err(|error| error.to_string())?;
            Ok("Cleared ore order; admitted work retained.\n".to_owned())
        }
        ["split", id, factor] => {
            let id = super::command::parse_order_id(&[id])?.expect("one order ID");
            let factor = factor
                .parse::<u8>()
                .map_err(|_| "split factor must be an integer 2-32".to_owned())?;
            split_powered_ore_order(&session.registries, &mut session.state, id, factor)
                .map_err(order_blocker)?;
            Ok(format!(
                "Split remaining batches without changing assigned feed. Resume or wait for charge.\n{}",
                order_status(&session.registries, &session.state)
            ))
        }
        _ => Err("usage: ore-order [resume|cancel [ORDER_ID] | split ORDER_ID FACTOR]".to_owned()),
    }
}

#[cfg(test)]
#[path = "powered_ore_tests.rs"]
mod tests;
