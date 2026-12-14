//! Canonical hand ore-breaking and sorting over selected accessible physical cohorts.

use std::error::Error;
use std::fmt::Write as _;

use super::{Session, activity, quantity, stepping, view};

use deep_hearth::core::quantity::Mass;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::maintenance::ActiveConditionDurationError;
use deep_hearth::material::{FormId, MaterialId};
use deep_hearth::ore_processing::{
    ConstituentSeparationBatchError, ManualOrePhysicsError, ManualOreProcessProfile,
    ValidatedManualComminutionStart, ValidatedManualConstituentSeparationStart,
    resolve_manual_comminution_from_stack, resolve_manual_constituent_separation_from_stack,
    validate_start_manual_comminution, validate_start_manual_constituent_separation,
};
use deep_hearth::production::{ProcessId, ProductionJobId};
use deep_hearth::{AppState, Registries};

fn process_name(registries: &Registries, process: ProcessId) -> &str {
    registries
        .production()
        .get_process(process)
        .map_or("unidentified process", |definition| definition.name())
}

fn append_candidate_stacks(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    process: ProcessId,
    profile: ManualOreProcessProfile,
    (input_form, target): (FormId, Option<MaterialId>),
) {
    let tools = available_tools(registries, state, inventory, profile);
    let comminution = registries.ore_processing().get_manual_comminution(process);
    for (index, stack) in super::storage::stacks(inventory) {
        if stack.commodity().form() != input_form
            || target.is_some_and(|material| stack.composition().parts_per_million(material) == 0)
            || comminution.is_some_and(|d| {
                !registries
                    .materials()
                    .has_commodity(deep_hearth::material::CommodityKey::new(
                        stack.commodity().material(),
                        d.output_form(),
                    ))
            })
        {
            continue;
        }
        let _ = writeln!(
            output,
            "     Candidate stack {}: {} | {} g | {} C",
            index,
            registries
                .materials()
                .commodity_name(stack.commodity())
                .unwrap_or("unidentified material"),
            view::grams(stack.mass()),
            view::celsius(stack.temperature()),
        );
        let mass = stack.mass().min(profile.max_batch_mass());
        let command = format!("dress {} {} {}", process.value(), index, view::grams(mass));
        let routes = std::iter::once((String::new(), None)).chain(
            tools
                .iter()
                .map(|(choice, id, _)| (format!(" {}", choice.label()), Some(*id))),
        );
        let mut hand_duration = None;
        for (suffix, equipment) in routes {
            let options = DressingOptions::in_place(stack.stockpile(), equipment);
            let full = prepare_batch(registries, state, process, stack, mass, options);
            let ready_duration = full
                .as_ref()
                .ok()
                .filter(|batch| batch.admission.is_ok())
                .map(|batch| batch.duration);
            let preview = match full {
                Ok(batch) => {
                    let ready = batch.admission.is_ok();
                    if equipment.is_none() && ready {
                        hand_duration = Some(batch.duration);
                    }
                    let status = batch
                        .admission
                        .map_or_else(|error| format!("blocked: {error}"), |_| "ready".to_owned());
                    let comparison = if equipment.is_some()
                        && ready
                        && hand_duration.is_some_and(|hand| batch.duration > hand)
                    {
                        " | slower than by hand; omit tool or inspect 'gear' for service"
                    } else {
                        ""
                    };
                    format!(
                        "{} | {status}{comparison}",
                        view::runway_label(Some(batch.duration))
                    )
                }
                Err(error) => format!("blocked: {error}"),
            };
            let _ = writeln!(output, "       {command}{suffix} | {preview}");
            append_alternative_destinations(
                output,
                registries,
                state,
                inventory,
                process,
                stack,
                mass,
                equipment,
                &format!("{command}{suffix}"),
                ready_duration,
            );
            if let Some((smaller, duration)) = smaller_ready_batch(
                registries,
                state,
                process,
                stack,
                mass,
                equipment,
                ready_duration,
            ) {
                let _ = writeln!(
                    output,
                    "       dress {} {} {}{suffix} | {} | ready (smaller batch)",
                    process.value(),
                    index,
                    view::grams(smaller),
                    view::runway_label(Some(duration)),
                );
            }
        }
    }
    if profile.equipment_profile().is_some() {
        append_optional_tool_choices(output, registries, process, &tools);
    }
}

fn append_alternative_destinations(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: Option<EquipmentId>,
    command: &str,
    ready_duration: Option<u64>,
) {
    if ready_duration.is_some() {
        return;
    }
    let destinations = std::iter::once(("pack".to_owned(), inventory.carried().stockpile())).chain(
        inventory
            .local_containers()
            .iter()
            .enumerate()
            .map(|(index, container)| ((index + 1).to_string(), container.stockpile())),
    );
    for (label, destination) in destinations {
        if destination == stack.stockpile() {
            continue;
        }
        let Ok(batch) = prepare_batch(
            registries,
            state,
            process,
            stack,
            mass,
            DressingOptions::in_place(destination, equipment),
        ) else {
            continue;
        };
        if batch.admission.is_ok() {
            let _ = writeln!(
                output,
                "       {command} to {label} | {} | ready",
                view::runway_label(Some(batch.duration))
            );
        }
    }
}

/// A smaller validated option lets a player limit the time committed to one
/// batch, or recover from a maximum-size admission failure. Do not imply
/// that the smaller batch is optimal or safe against future weather changes.
fn smaller_ready_batch(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: Option<EquipmentId>,
    ready_duration: Option<u64>,
) -> Option<(Mass, u64)> {
    let smaller = Mass::from_milligrams(mass.milligrams() / 2);
    if smaller.is_zero() {
        return None;
    }
    let batch = prepare_batch(
        registries,
        state,
        process,
        stack,
        smaller,
        DressingOptions::in_place(stack.stockpile(), equipment),
    )
    .ok()?;
    if batch.admission.is_err() || ready_duration.is_some_and(|full| batch.duration >= full) {
        return None;
    }
    Some((smaller, batch.duration))
}

fn append_optional_tool_choices(
    output: &mut String,
    registries: &Registries,
    process: ProcessId,
    tools: &[(super::crafting::CraftTool, EquipmentId, String)],
) {
    if tools.is_empty() {
        output.push_str("     Optional tools: no suitable local or carried equipment\n");
        append_optional_tool_acquisition(output, registries, process);
    } else {
        let label = super::crafting::tool_choices_label(tools);
        let _ = writeln!(output, "     Optional tools: {label}");
    }
}

fn append_optional_tool_acquisition(
    output: &mut String,
    registries: &Registries,
    process: ProcessId,
) {
    let Some(topology) = registries.process_topology(process) else {
        return;
    };
    let choices = super::infrastructure::equipment_acquisition_choices(
        registries,
        topology.nominal_providers(),
    );
    if !choices.is_empty() {
        let _ = writeln!(
            output,
            "     Optional construction choices: {choices}. Inspect 'gear' for requirements or service; by-hand work remains available if admitted."
        );
    }
}

fn resolution_blocker(registries: &Registries, error: impl Error + 'static) -> String {
    let mut cause: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(current) = cause {
        if let Some(wear) = current.downcast_ref::<ActiveConditionDurationError>() {
            return format!(
                "{} Omit the tool option to work by hand if supported.",
                super::errors::condition_duration_blocker(wear)
            );
        }
        if let Some(ManualOrePhysicsError::InputTooHot {
            commodity,
            temperature,
            maximum,
        }) = current.downcast_ref::<ManualOrePhysicsError>()
        {
            return view::unsafe_handling_material(
                registries,
                *commodity,
                *temperature,
                *maximum,
                "hand ore processing",
            );
        }
        if let Some(ConstituentSeparationBatchError::SortingInputHostMaterialMismatch {
            expected,
            found,
        }) = current.downcast_ref::<ConstituentSeparationBatchError>()
        {
            let name = |material| {
                registries
                    .materials()
                    .get_material(material)
                    .map_or("unidentified material", |definition| definition.name())
            };
            return format!(
                "This sorting method requires {} as the primary feed material; selected feed is {}. Containing the target as a constituent is not sufficient.",
                name(*expected),
                name(*found),
            );
        }
        cause = current.source();
    }
    error.to_string()
}

fn available_tools(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    profile: ManualOreProcessProfile,
) -> Vec<(super::crafting::CraftTool, EquipmentId, String)> {
    let Some(equipment) = profile.equipment_profile() else {
        return Vec::new();
    };
    let carried = inventory
        .equipment()
        .iter()
        .map(|item| item.equipment())
        .collect::<Vec<_>>();
    super::crafting::craft_tools(
        registries,
        state,
        &carried,
        equipment.mass_flow_capability(),
    )
}

pub fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let mut output = String::from(
        "Hand ore processing (dress PROCESS STACK|C:STACK GRAMS [with TOOL | at STATION] [to CONTAINER|pack] [waste CONTAINER|pack] [repeat COUNT | total GRAMS]):\nUse total GRAMS to work toward a mass in up to 32 batches from the selected stack, including a smaller final batch. Each batch takes ordinary labor and wear; interruptions stop the sequence.\n",
    );
    for definition in registries.ore_processing().manual_comminution_definitions() {
        let _ = writeln!(
            output,
            "  {}. {} | input {} | max {} g per batch",
            definition.process().value(),
            process_name(registries, definition.process()),
            registries
                .materials()
                .get_form(definition.input_form())
                .map_or("unidentified form", |form| form.name()),
            view::grams(definition.max_batch_mass()),
        );
        append_candidate_stacks(
            &mut output,
            registries,
            state,
            &inventory,
            definition.process(),
            definition.operating_profile(),
            (definition.input_form(), None),
        );
    }
    for definition in registries
        .ore_processing()
        .manual_constituent_separation_definitions()
    {
        let _ = writeln!(
            output,
            "  {}. {} | input {} | max {} g per batch | {}% target recovery",
            definition.process().value(),
            process_name(registries, definition.process()),
            registries
                .materials()
                .get_form(definition.input_form())
                .map_or("unidentified form", |form| form.name()),
            view::grams(definition.operating_profile().max_batch_mass()),
            definition.target_recovery_ppm() / 10_000,
        );
        append_candidate_stacks(
            &mut output,
            registries,
            state,
            &inventory,
            definition.process(),
            definition.operating_profile(),
            (definition.input_form(), Some(definition.target_material())),
        );
    }
    output.push_str("Previewed batches use the current selected stack, up to the process maximum. A ready smaller batch offers less work time or an alternative to a blocked maximum-size batch; it is not a safety forecast or a guaranteed maximum. Composition, particle-size, temperature, capacity and work admission are rechecked at execution. Outputs default to the selected source stockpile. Use 'to CONTAINER|pack' to route outputs elsewhere; sorting also accepts 'waste CONTAINER|pack' for a separate residue destination. Without 'waste', residue follows the product.\n");
    Ok(output)
}

#[derive(Clone, Copy)]
struct DressingOptions {
    equipment: Option<EquipmentId>,
    product: StockpileId,
    waste: StockpileId,
}

impl DressingOptions {
    fn in_place(destination: StockpileId, equipment: Option<EquipmentId>) -> Self {
        Self {
            equipment,
            product: destination,
            waste: destination,
        }
    }
}

pub(super) struct DressingOrder {
    process: ProcessId,
    stack: MaterialStackProjection,
    mass: Mass,
    options: DressingOptions,
    repetitions: Option<usize>,
    total: Option<Mass>,
}

impl DressingOrder {
    pub(super) fn refresh(&mut self, registries: &Registries, state: &AppState) -> bool {
        match self.stack.refreshed(registries, state) {
            Ok(stack) => {
                self.stack = stack;
                true
            }
            Err(_) => false,
        }
    }
}

pub(super) fn resolve_dressing_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<DressingOrder, String> {
    let (args, repetitions, total) = match args {
        [order @ .., "repeat", count] => (
            order,
            Some(super::command::parse_repeat_count(count)?),
            None,
        ),
        [order @ .., "total", grams] => {
            let total = quantity::parse_decimal_grams(grams, "total processing quantity")?;
            if total.is_zero() {
                return Err("total processing quantity must be positive".to_owned());
            }
            (order, Some(32), Some(total))
        }
        _ => (args, None, None),
    };
    let usage = "usage: dress PROCESS STACK|C:STACK GRAMS [with TOOL | at STATION] [to CONTAINER|pack] [waste CONTAINER|pack] [repeat COUNT | total GRAMS]";
    let [process, stack_index, grams, rest @ ..] = args else {
        return Err(usage.to_owned());
    };
    let (tool, rest) = match rest {
        [kind @ ("with" | "at"), index, rest @ ..] => (Some((*kind, *index)), rest),
        _ => (None, rest),
    };
    let (product, rest) = match rest {
        ["to", destination, rest @ ..] => (Some(*destination), rest),
        _ => (None, rest),
    };
    let waste = match rest {
        [] => None,
        ["waste", destination] => Some(*destination),
        _ => return Err(usage.to_owned()),
    };
    let process = process
        .parse::<u32>()
        .map_err(|_| "process must be a positive ID")?;
    if process == 0 {
        return Err("process IDs begin at 1".to_owned());
    }
    let process = ProcessId::new(process);
    let mass = quantity::parse_decimal_grams(grams, "processing quantity")?;
    if mass.is_zero() {
        return Err("processing quantity must be positive".to_owned());
    }
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let stack = super::storage::stack(&inventory, stack_index)?;
    let equipment = match tool {
        Some(("with", index)) => {
            let index = super::command::parse_index(index, inventory.equipment().len())?;
            Some(inventory.equipment()[index - 1].equipment())
        }
        Some((_, index)) => {
            let local = super::equipment::local_stationary(state);
            let index = super::command::parse_index(index, local.len())?;
            Some(local[index - 1])
        }
        None => None,
    };
    if waste.is_some()
        && registries
            .ore_processing()
            .get_manual_constituent_separation(process)
            .is_none()
    {
        return Err("A separate waste destination is only supported for hand sorting.".to_owned());
    }
    let product = product
        .map(|choice| super::storage::destination(&inventory, choice))
        .transpose()?
        .unwrap_or(stack.stockpile());
    let waste = waste
        .map(|choice| super::storage::destination(&inventory, choice))
        .transpose()?
        .unwrap_or(product);
    Ok(DressingOrder {
        process,
        stack: stack.clone(),
        mass,
        options: DressingOptions {
            equipment,
            product,
            waste,
        },
        repetitions,
        total,
    })
}

enum DressingAdmission {
    Comminution(ValidatedManualComminutionStart),
    Separation(ValidatedManualConstituentSeparationStart),
}

impl DressingAdmission {
    fn commit(self, state: &mut AppState) -> Result<ProductionJobId, String> {
        match self {
            Self::Comminution(plan) => plan.commit(state).map_err(|error| error.to_string()),
            Self::Separation(plan) => plan.commit(state).map_err(|error| error.to_string()),
        }
    }
}

struct PreparedDressing {
    duration: u64,
    product: &'static str,
    admission: Result<DressingAdmission, String>,
}

/// The preview and the actual work start share exactly the same read-only
/// resolution and admission path. No output amounts or hidden geology are
/// exposed before work, and only the explicit command commits the plan.
fn prepare_batch(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    options: DressingOptions,
) -> Result<PreparedDressing, String> {
    let source = stack.stockpile();
    let (admission, duration, product) = if registries
        .ore_processing()
        .get_manual_comminution(process)
        .is_some()
    {
        let resolved = resolve_manual_comminution_from_stack(
            registries,
            state,
            process,
            stack,
            mass,
            options.equipment,
        )
        .map_err(|error| resolution_blocker(registries, error))?;
        let duration = resolved.duration().value();
        let admission = validate_start_manual_comminution(
            registries,
            state,
            &resolved,
            source,
            options.product,
        )
        .map(DressingAdmission::Comminution)
        .map_err(super::errors::work_start_error);
        (admission, duration, "crushed material")
    } else if registries
        .ore_processing()
        .get_manual_constituent_separation(process)
        .is_some()
    {
        let resolved = resolve_manual_constituent_separation_from_stack(
            registries,
            state,
            process,
            stack,
            mass,
            options.equipment,
        )
        .map_err(|error| resolution_blocker(registries, error))?;
        let duration = resolved.duration().value();
        let admission = validate_start_manual_constituent_separation(
            registries,
            state,
            &resolved,
            source,
            options.product,
            options.waste,
        )
        .map(DressingAdmission::Separation)
        .map_err(super::errors::work_start_error);
        (admission, duration, "recovered constituent and residue")
    } else {
        return Err("process is not an authored direct-labor ore operation; see 'ore'".to_owned());
    };
    Ok(PreparedDressing {
        duration,
        product,
        admission,
    })
}

fn start_batch(
    registries: &Registries,
    state: &mut AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    options: DressingOptions,
) -> Result<(ProductionJobId, String), String> {
    let batch = prepare_batch(registries, state, process, stack, mass, options)?;
    let job = batch.admission?.commit(state)?;
    Ok((
        job,
        format!(
            "Started {} (job {}) on {} g from stack selection; {} in {}.\n",
            process_name(registries, process),
            job.value(),
            view::grams(mass),
            batch.product,
            view::runway_label(Some(batch.duration)),
        ),
    ))
}

impl Session {
    pub(super) fn execute_dressing_order(
        &mut self,
        order: DressingOrder,
    ) -> Result<String, String> {
        let DressingOrder {
            process,
            mut stack,
            mass,
            options,
            repetitions,
            total,
        } = order;
        let Some(count) = repetitions else {
            let (_, mut report) = start_batch(
                &self.registries,
                &mut self.state,
                process,
                &stack,
                mass,
                options,
            )?;
            report.push_str("Use 'wait finish' to await completion.\n");
            report.push_str(&view::status(&self.registries, &self.state));
            return Ok(report);
        };
        let mut output = String::new();
        let mut completed = 0;
        let mut processed = Mass::ZERO;
        for _ in 0..count {
            let batch_mass = match total {
                Some(target) => mass
                    .min(target.checked_sub(processed).expect("bounded total"))
                    .min(stack.mass()),
                None => mass,
            };
            let (job, started) = match start_batch(
                &self.registries,
                &mut self.state,
                process,
                &stack,
                batch_mass,
                options,
            ) {
                Ok(started) => started,
                Err(error) if completed == 0 => return Err(error),
                Err(error) => {
                    let _ = writeln!(output, "Dressing repeat stopped: {error}");
                    break;
                }
            };
            output.push_str(&started);
            let wait = activity::remaining_work_control_ticks(&self.state)
                .ok_or("dressing started without a scheduled completion")?
                .min(activity::COMPLETION_WAIT_LIMIT);
            let (received, interrupted) =
                self.await_batch(stepping::BatchReceipt::Produced(job), wait, &mut output)?;
            completed += usize::from(received);
            if received && total.is_some() {
                processed = processed.checked_add(batch_mass).expect("bounded total");
            }
            if !received || interrupted {
                output.push_str("Dressing repeat interrupted by work or a condition change.\n");
                break;
            }
            if completed == count || total == Some(processed) {
                break;
            }
            match stack.remainder_after_consumption(&self.registries, &self.state, batch_mass) {
                Ok(Some(remainder)) => stack = remainder,
                Ok(None) => {
                    output.push_str("Dressing repeat stopped: selected stack exhausted.\n");
                    break;
                }
                Err(error) => {
                    let _ = writeln!(output, "Dressing repeat stopped: {error}");
                    break;
                }
            }
        }
        let _ = writeln!(output, "Dressing repeat: {completed} batches completed.");
        if let Some(target) = total {
            let _ = writeln!(
                output,
                "Dressing total: {} of {} g processed in {completed} batches.",
                view::grams(processed),
                view::grams(target)
            );
        }
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}

#[cfg(test)]
#[path = "ore_tests.rs"]
mod tests;
