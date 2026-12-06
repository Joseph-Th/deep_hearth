//! Canonical hand ore-breaking and sorting over selected carried physical cohorts.

use std::error::Error;
use std::fmt::Write as _;

use super::{Session, activity, quantity, stepping, view};

use deep_hearth::core::quantity::Mass;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::{FormId, MaterialId};
use deep_hearth::ore_processing::{
    ManualOrePhysicsError, ManualOreProcessProfile, resolve_manual_comminution_from_stack,
    resolve_manual_constituent_separation_from_stack, validate_start_manual_comminution,
    validate_start_manual_constituent_separation,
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
    stacks: &[MaterialStackProjection],
    input_form: FormId,
    target: Option<MaterialId>,
) {
    for (index, stack) in stacks.iter().enumerate() {
        if stack.commodity().form() == input_form
            && target.is_none_or(|material| stack.composition().parts_per_million(material) > 0)
        {
            let _ = writeln!(
                output,
                "     Candidate stack {}: {} | {} g | {} C",
                index + 1,
                registries
                    .materials()
                    .commodity_name(stack.commodity())
                    .unwrap_or("unidentified material"),
                view::grams(stack.mass()),
                view::celsius(stack.temperature()),
            );
        }
    }
}

fn resolution_blocker(registries: &Registries, error: impl Error + 'static) -> String {
    let mut cause: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(current) = cause {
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
        cause = current.source();
    }
    error.to_string()
}

fn append_tools(
    output: &mut String,
    registries: &Registries,
    state: &AppState,
    carried: &[EquipmentId],
    profile: ManualOreProcessProfile,
) {
    if let Some(equipment) = profile.equipment_profile() {
        let choices = super::crafting::craft_tools(
            registries,
            state,
            carried,
            equipment.mass_flow_capability(),
        );
        let label = if choices.is_empty() {
            "no suitable local or carried equipment".to_owned()
        } else {
            super::crafting::tool_choices_label(&choices)
        };
        let _ = writeln!(output, "     Optional tools: {label}");
    }
}

pub fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let stacks = inventory.carried().stacks();
    let carried = inventory
        .equipment()
        .iter()
        .map(|item| item.equipment())
        .collect::<Vec<_>>();
    let mut output = String::from(
        "Hand ore processing (dress PROCESS STACK GRAMS [with TOOL | at STATION] [repeat COUNT]):\n",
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
            stacks,
            definition.input_form(),
            None,
        );
        append_tools(
            &mut output,
            registries,
            state,
            &carried,
            definition.operating_profile(),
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
            stacks,
            definition.input_form(),
            Some(definition.target_material()),
        );
        append_tools(
            &mut output,
            registries,
            state,
            &carried,
            definition.operating_profile(),
        );
    }
    output.push_str("Candidate stacks may still fail current composition, particle-size, temperature, capacity, or work admission. Outputs enter carried inventory.\n");
    Ok(output)
}

pub fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (process, stack, mass, equipment) = order(registries, state, args)?;
    start_batch(registries, state, process, &stack, mass, equipment).map(|(_, report)| report)
}

fn order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<
    (
        ProcessId,
        MaterialStackProjection,
        Mass,
        Option<EquipmentId>,
    ),
    String,
> {
    let (process, stack_index, grams, tool) = match args {
        [process, stack, grams] => (process, stack, grams, None),
        [process, stack, grams, kind @ ("with" | "at"), index] => {
            (process, stack, grams, Some((*kind, *index)))
        }
        _ => return Err("usage: dress PROCESS STACK GRAMS [with TOOL | at STATION]".to_owned()),
    };
    let process = process
        .parse::<u32>()
        .map_err(|_| "process must be a positive ID")?;
    if process == 0 {
        return Err("process IDs begin at 1".to_owned());
    }
    let process = ProcessId::new(process);
    let stack_index = stack_index
        .parse::<usize>()
        .map_err(|_| "stack must be a numbered carried material")?;
    let mass = quantity::parse_decimal_grams(grams, "processing quantity")?;
    if mass.is_zero() {
        return Err("processing quantity must be positive".to_owned());
    }
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let stack = inventory
        .carried()
        .stacks()
        .get(
            stack_index
                .checked_sub(1)
                .ok_or("stack indices begin at 1")?,
        )
        .ok_or("no carried material at that stack index")?;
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
    Ok((process, stack.clone(), mass, equipment))
}

fn start_batch(
    registries: &Registries,
    state: &mut AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: Option<EquipmentId>,
) -> Result<(ProductionJobId, String), String> {
    let source = stack.stockpile();
    let (job, duration, product) = if registries
        .ore_processing()
        .get_manual_comminution(process)
        .is_some()
    {
        let resolved = resolve_manual_comminution_from_stack(
            registries, state, process, stack, mass, equipment,
        )
        .map_err(|error| resolution_blocker(registries, error))?;
        let duration = resolved.duration().value();
        let validated =
            validate_start_manual_comminution(registries, state, &resolved, source, source)
                .map_err(super::errors::work_start_error)?;
        let job = validated.commit(state).map_err(|error| error.to_string())?;
        (job, duration, "crushed material")
    } else if registries
        .ore_processing()
        .get_manual_constituent_separation(process)
        .is_some()
    {
        let resolved = resolve_manual_constituent_separation_from_stack(
            registries, state, process, stack, mass, equipment,
        )
        .map_err(|error| resolution_blocker(registries, error))?;
        let duration = resolved.duration().value();
        let validated = validate_start_manual_constituent_separation(
            registries, state, &resolved, source, source, source,
        )
        .map_err(super::errors::work_start_error)?;
        let job = validated.commit(state).map_err(|error| error.to_string())?;
        (job, duration, "recovered constituent and residue")
    } else {
        return Err("process is not an authored direct-labor ore operation; see 'ore'".to_owned());
    };
    Ok((
        job,
        format!(
            "Started {} (job {}) on {} g from stack selection; {} in {} slow ticks. Use 'wait finish' to await completion.\n",
            process_name(registries, process),
            job.value(),
            view::grams(mass),
            product,
            duration,
        ),
    ))
}

impl Session {
    pub(super) fn dress_repeated(&mut self, args: &[&str], count: &str) -> Result<String, String> {
        let count = super::command::parse_repeat_count(count)?;
        let (process, mut stack, mass, equipment) = order(&self.registries, &self.state, args)?;
        let mut output = String::new();
        let mut completed = 0;
        for _ in 0..count {
            let (job, started) = match start_batch(
                &self.registries,
                &mut self.state,
                process,
                &stack,
                mass,
                equipment,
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
            if !received || interrupted {
                output.push_str("Dressing repeat interrupted by work or a condition change.\n");
                break;
            }
            if completed == count {
                break;
            }
            match stack.remainder_after_consumption(&self.registries, &self.state, mass) {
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
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }
}

#[cfg(test)]
#[path = "ore_tests.rs"]
mod tests;
