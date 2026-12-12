//! Player-carried manual-craft discovery and admission. No inventory fixtures or private recipe rules.

use std::fmt::Write as _;
use std::num::NonZeroU64;

use super::view;
use deep_hearth::capability::{CapabilityId, CapabilityValue};
use deep_hearth::core::quantity::Mass;
use deep_hearth::crafting::{
    ManualCraftError, ManualCraftInputMode, ManualCraftInputPlanError, PlayerManualCraftError,
    StartManualCraftError, player_manual_craft_options, project_manual_craft_equipment,
    project_manual_craft_hand_work, validate_start_player_local_manual_craft_from_stack,
    validate_start_player_manual_craft, validate_start_player_manual_craft_from_stack,
    validate_start_player_manual_craft_from_stack_with_residue_destination,
    validate_start_player_manual_craft_with_residue_destination,
};
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::material::CommodityKey;
use deep_hearth::production::ProcessId;
use deep_hearth::registry::ProcessEquipmentRole;
use deep_hearth::survival::{FoodFreshness, assess_food_stack_freshness};
use deep_hearth::{AppState, Registries};

fn commodity(registries: &Registries, key: deep_hearth::material::CommodityKey) -> &str {
    registries
        .materials()
        .commodity_name(key)
        .unwrap_or("unidentified material")
}

#[derive(Clone, Copy)]
pub(super) enum CraftTool {
    Carried(usize),
    Local(usize),
}

impl CraftTool {
    pub(super) fn label(self) -> String {
        match self {
            Self::Carried(index) => format!("with {index}"),
            Self::Local(index) => format!("at {index}"),
        }
    }
}

/// Uses the same local equipment order as 'gear' and the carried order of 'inventory'.
pub(super) fn craft_tools(
    registries: &Registries,
    state: &AppState,
    carried: &[EquipmentId],
    capability: CapabilityId,
) -> Vec<(CraftTool, EquipmentId, String)> {
    carried
        .iter()
        .copied()
        .enumerate()
        .map(|(i, id)| (CraftTool::Carried(i + 1), id))
        .chain(
            super::equipment::local_stationary(state)
                .into_iter()
                .enumerate()
                .map(|(i, id)| (CraftTool::Local(i + 1), id)),
        )
        .filter_map(|(choice, id)| {
            let provider = resolve_available_equipment_provider(registries, state, id).ok()?;
            match provider.get_capability(capability) {
                Some(CapabilityValue::MassFlow(rate)) if rate.milligrams_per_second() > 0 => {
                    let record = state.equipment().get_equipment(id)?;
                    let definition = registries.equipment().get_equipment(record.definition())?;
                    Some((choice, id, definition.name().to_owned()))
                }
                _ => None,
            }
        })
        .collect()
}

fn capability_name(registries: &Registries, capability: CapabilityId) -> &str {
    registries
        .capabilities()
        .get_capability(capability)
        .map_or("required shaping ability", |definition| definition.name())
}

pub(super) fn tool_choices_label(choices: &[(CraftTool, EquipmentId, String)]) -> String {
    choices
        .iter()
        .map(|(choice, _, name)| format!("{} ({name})", choice.label()))
        .collect::<Vec<_>>()
        .join(", ")
}

fn describe_recipe_tools(
    registries: &Registries,
    state: &AppState,
    carried: &[EquipmentId],
    process: ProcessId,
    out: &mut String,
) -> Vec<(CraftTool, EquipmentId, String)> {
    let Some(profile) = registries
        .crafting()
        .get_manual(process)
        .and_then(|definition| definition.equipment_profile())
    else {
        return Vec::new();
    };
    let capability = profile.mass_flow_capability();
    let choices = craft_tools(registries, state, carried, capability);
    let required = profile.requires_equipment();
    let label = if choices.is_empty() {
        if required {
            "blocked: no suitable local or carried equipment".to_owned()
        } else {
            "no suitable local or carried equipment".to_owned()
        }
    } else {
        tool_choices_label(&choices)
    };
    let _ = writeln!(
        out,
        "    {}: {label}",
        capability_name(registries, capability)
    );
    if choices.is_empty() {
        describe_tool_acquisition(registries, process, required, out);
    }
    choices
}

fn describe_tool_acquisition(
    registries: &Registries,
    process: ProcessId,
    required: bool,
    out: &mut String,
) {
    let Some(topology) = registries.process_topology(process) else {
        return;
    };
    let choices = super::infrastructure::equipment_acquisition_choices(
        registries,
        topology.nominal_providers(),
    );
    if choices.is_empty() {
        if required {
            out.push_str("    No authored player construction route for the required tool.\n");
        }
    } else if required {
        let _ = writeln!(
            out,
            "    Compatible construction choices: {choices}. Inspect 'gear' for requirements or service of owned tools."
        );
    } else {
        let _ = writeln!(
            out,
            "    Optional construction choices: {choices}. Inspect 'gear' for requirements or service; by-hand work remains available if admitted."
        );
    }
}

fn craft_error(registries: &Registries, state: &AppState, error: PlayerManualCraftError) -> String {
    match &error {
        PlayerManualCraftError::InputPlan(ManualCraftInputPlanError::InsufficientInput {
            input,
            available,
            required,
        }) => format!(
            "{}. Inspect 'materials {}' for acquisition routes, or 'inventory' for local stored inputs.",
            view::missing_construction_material(registries, *input, *available, *required),
            commodity(registries, *input)
        ),
        PlayerManualCraftError::InputPlan(
            ManualCraftInputPlanError::AgeSensitiveInputRequiresExplicitSelection { input },
        ) => format!(
            "{} requires an explicit fresh input stack. Inspect inventory and use 'from STACK' or 'from C:STACK'.",
            commodity(registries, *input)
        ),
        PlayerManualCraftError::StackCommodityMismatch { expected, actual } => format!(
            "Recipe requires {}, but the selected stack contains {}.",
            commodity(registries, *expected),
            commodity(registries, *actual)
        ),
        PlayerManualCraftError::Start(StartManualCraftError::Resolution(
            ManualCraftError::MissingEquipmentCapability {
                equipment,
                capability,
            },
        )) => {
            let name = state
                .equipment()
                .get_equipment(*equipment)
                .and_then(|record| registries.equipment().get_equipment(record.definition()))
                .map_or("Selected equipment", |definition| definition.name());
            format!(
                "{name} lacks {}. Choose compatible equipment from 'recipes' or omit the tool if optional.",
                capability_name(registries, *capability)
            )
        }
        PlayerManualCraftError::Start(StartManualCraftError::Resolution(
            ManualCraftError::EquipmentNotSupported { process, .. },
        )) => format!(
            "{} is a hand-only recipe; omit the tool selection.",
            registries
                .production()
                .get_process(*process)
                .map_or("This", |p| p.name())
        ),
        _ => super::errors::work_start_error(error),
    }
}

fn append_recipe_work_times(
    out: &mut String,
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    choices: &[(CraftTool, EquipmentId, String)],
) {
    let loss = deep_hearth::energy::project_player_nearby_warmth_loss_horizon(registries, state);
    let estimate = |duration: Option<u64>| {
        let warning = if loss
            .zip(duration)
            .is_some_and(|(loss, duration)| loss.value() < duration)
        {
            " (nearby fire may expire before completion; fuel first)"
        } else {
            ""
        };
        format!("{}{warning}", view::runway_label(duration))
    };
    let mut estimates = Vec::new();
    if let Ok(hand) = project_manual_craft_hand_work(registries, process, NonZeroU64::MIN) {
        estimates.push(format!(
            "by hand: {}",
            estimate(Some(hand.duration().value()))
        ));
    }
    for (choice, id, _) in choices {
        let duration = state.equipment().get_equipment(*id).and_then(|record| {
            project_manual_craft_equipment(
                registries,
                process,
                NonZeroU64::MIN,
                record.definition(),
                record.condition(),
            )
            .ok()
            .map(|projection| projection.duration().value())
        });
        estimates.push(format!("{}: {}", choice.label(), estimate(duration)));
    }
    if !estimates.is_empty() {
        let _ = writeln!(
            out,
            "    Projected work per batch: {}",
            estimates.join("; ")
        );
    }
}

/// A whole-batch freshness candidate is not yet a work authorization.
fn fresh_food_rows(
    registries: &Registries,
    state: &AppState,
    stacks: &[MaterialStackProjection],
    input: CommodityKey,
    batch_mass: Mass,
) -> Vec<usize> {
    stacks
        .iter()
        .enumerate()
        .filter(|(_, stack)| {
            stack.commodity() == input
                && stack.mass() >= batch_mass
                && matches!(
                    assess_food_stack_freshness(registries, state, stack),
                    Ok(FoodFreshness::Fresh { .. })
                )
        })
        .map(|(index, _)| index + 1)
        .collect()
}

fn explicit_food_input_label(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    input: CommodityKey,
    batch_mass: Mass,
) -> (bool, String) {
    let carried = fresh_food_rows(
        registries,
        state,
        inventory.carried().stacks(),
        input,
        batch_mass,
    );
    let mut ready = !carried.is_empty();
    let mut label = if ready {
        format!(
            "fresh carried candidates: {}",
            carried
                .iter()
                .map(|index| format!("from {index}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
    } else {
        "no fresh carried stack with a full batch".to_owned()
    };
    for (index, container) in inventory.local_containers().iter().enumerate() {
        for stack in fresh_food_rows(registries, state, container.stacks(), input, batch_mass) {
            ready = true;
            let _ = write!(
                label,
                "; stored candidate: from {}:{} ({} g batch; output stays there)",
                index + 1,
                stack,
                view::grams(batch_mass)
            );
        }
    }
    (ready, label)
}

/// Present carried-input eligibility, accessible equipment and projected schedules;
/// exact work admission still owns authorization.
fn describe_local_durable_inputs(
    inventory: &PlayerInventoryProjection,
    mode: ManualCraftInputMode,
    definition: &deep_hearth::crafting::ManualCraftDefinition,
    available: &mut String,
) -> bool {
    let mut eligible = false;
    if matches!(mode, ManualCraftInputMode::Automatic(_)) {
        for (index, stack) in
            super::storage::stacks(inventory).filter(|(index, _)| index.contains(':'))
        {
            if stack.commodity() != definition.input()
                || stack.mass() < definition.input_mass()
                || stack.temperature() > deep_hearth::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE
            {
                continue;
            }
            eligible = true;
            let _ = write!(
                available,
                "; from {index}: up to {} batches in place",
                stack.mass().milligrams() / definition.input_mass().milligrams()
            );
        }
    }
    eligible
}

fn describe_recipe_products(
    registries: &Registries,
    definition: &deep_hearth::crafting::ManualCraftDefinition,
    show_input_sources: bool,
    out: &mut String,
) {
    let mut products = String::new();
    for (i, product) in definition.outputs().iter().enumerate() {
        if i > 0 {
            products.push_str(", ");
        }
        let _ = write!(
            products,
            "{} g {}",
            view::grams(product.mass()),
            commodity(registries, product.commodity())
        );
    }
    let _ = writeln!(out, "    Produces: {products}");
    if show_input_sources {
        let _ = writeln!(
            out,
            "    Input sources: 'materials {}'",
            commodity(registries, definition.input())
        );
    }
}

pub fn catalog(
    registries: &Registries,
    state: &AppState,
    show_all: bool,
    query: Option<&str>,
) -> Result<String, String> {
    let query = query.map(str::to_ascii_lowercase);
    let options = player_manual_craft_options(registries, state).map_err(|e| e.to_string())?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let carried = inventory
        .equipment()
        .iter()
        .map(|item| item.equipment())
        .collect::<Vec<_>>();
    let mut out = String::new();
    for option in options {
        let definition = registries
            .crafting()
            .get_manual(option.process())
            .ok_or("recipe catalog contains an unknown manual process")?;
        let (mut eligible, mut available) = match option.input_mode() {
            ManualCraftInputMode::Automatic(input) => (
                input.maximum_batches() > 0,
                format!(
                    "materials for {} {}",
                    input.maximum_batches(),
                    if input.maximum_batches() == 1 {
                        "batch"
                    } else {
                        "batches"
                    }
                ),
            ),
            ManualCraftInputMode::ExplicitStackChoice { input, batch_mass } => {
                explicit_food_input_label(registries, state, &inventory, input, batch_mass)
            }
        };
        eligible |= describe_local_durable_inputs(
            &inventory,
            option.input_mode(),
            definition,
            &mut available,
        );
        if !eligible && !show_all {
            continue;
        }
        let process = registries
            .production()
            .get_process(option.process())
            .ok_or("recipe has no registered process description")?;
        if let Some(query) = &query
            && !process.name().to_ascii_lowercase().contains(query)
            && !commodity(registries, definition.input())
                .to_ascii_lowercase()
                .contains(query)
            && !definition.outputs().iter().any(|output| {
                commodity(registries, output.commodity())
                    .to_ascii_lowercase()
                    .contains(query)
            })
            && !definition.equipment_profile().is_some_and(|profile| {
                capability_name(registries, profile.mass_flow_capability())
                    .to_ascii_lowercase()
                    .contains(query)
            })
        {
            continue;
        }
        let tool = match option.equipment_role() {
            ProcessEquipmentRole::None => "by hand",
            ProcessEquipmentRole::Optional => "tool optional",
            ProcessEquipmentRole::Required => "tool required",
        };
        let _ = writeln!(
            out,
            "{}. {} | {} g {} | {} | {}",
            option.process().value(),
            process.name(),
            view::grams(definition.input_mass()),
            commodity(registries, definition.input()),
            available,
            tool,
        );
        describe_recipe_products(
            registries,
            definition,
            query.is_some() && !eligible,
            &mut out,
        );
        let choices =
            describe_recipe_tools(registries, state, &carried, option.process(), &mut out);
        append_recipe_work_times(&mut out, registries, state, option.process(), &choices);
    }
    if out.is_empty() {
        if let Some(query) = &query {
            let _ = writeln!(out, "No manual recipes match '{query}'.");
        } else {
            out.push_str("No recipes have enough carried or local stored input. Use 'recipes find NAME' or 'recipes all' for the authored recipe book.\n");
        }
    } else {
        out.push_str(
            "Material counts and one-batch time projections do not guarantee admission. Use 'craft PROCESS_ID [batches] [from STACK|C:STACK] [with TOOL | at STATION] [waste CONTAINER]' to attempt a recipe. A selected local stack receives the useful output in place.\n",
        );
        if !show_all && query.is_none() {
            out.push_str("Recipes without sufficient input are hidden. Use 'recipes find NAME' or 'recipes all' for the authored recipe book.\n");
        }
    }
    if let Some(query) = &query {
        super::equipment::append_assembly_search_matches(registries, query, &mut out);
        super::infrastructure::append_build_search_matches(registries, query, &mut out);
        super::handbook::append_processing_search_matches(registries, query, &mut out);
    }
    Ok(out)
}

struct CraftOrder {
    process: ProcessId,
    batches: NonZeroU64,
    stack_index: Option<usize>,
    local_stack: Option<String>,
    tool_choice: Option<CraftTool>,
    waste_index: Option<usize>,
}

fn parse_order(args: &[&str]) -> Result<CraftOrder, String> {
    let Some(first) = args.first() else {
        return Err("craft requires a process ID from recipes".to_owned());
    };
    let id: u32 = first
        .parse()
        .map_err(|_| "craft requires a positive process ID")?;
    if id == 0 {
        return Err("craft requires a positive process ID".to_owned());
    }
    let process = ProcessId::new(id);
    let mut next = 1;
    let batches = if args
        .get(next)
        .is_some_and(|s| s.chars().all(|c| c.is_ascii_digit()))
    {
        let number = args[next]
            .parse::<u64>()
            .map_err(|_| "batch count is too large")?;
        next += 1;
        NonZeroU64::new(number).ok_or("batch count must be positive")?
    } else {
        NonZeroU64::new(1).unwrap_or_else(|| unreachable!("one is nonzero"))
    };
    let mut stack_index = None;
    let mut local_stack = None;
    let mut tool_choice = None;
    let mut waste_index = None;
    while next < args.len() {
        let key = args[next];
        let value = args
            .get(next + 1)
            .ok_or_else(|| format!("{key} requires an inventory index"))?;
        if key == "from" && value.contains(':') {
            if stack_index.is_some() || local_stack.replace((*value).to_owned()).is_some() {
                return Err("repeated craft source".to_owned());
            }
            next += 2;
            continue;
        }
        let index = value
            .parse::<usize>()
            .map_err(|_| format!("{key} requires a positive inventory index"))?;
        if index == 0 {
            return Err("inventory indices begin at 1".to_owned());
        }
        match key {
            "from" if local_stack.is_none() && stack_index.replace(index).is_none() => {}
            "with" if tool_choice.replace(CraftTool::Carried(index)).is_none() => {}
            "at" if tool_choice.replace(CraftTool::Local(index)).is_none() => {}
            "waste" if waste_index.replace(index).is_none() => {}
            _ => return Err(format!("unknown or repeated craft option: {key}")),
        }
        next += 2;
    }
    Ok(CraftOrder {
        process,
        batches,
        stack_index,
        local_stack,
        tool_choice,
        waste_index,
    })
}

pub fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    resolve_craft_order(registries, state, args)?.start(registries, state)
}

enum CraftFeed {
    Automatic,
    Carried(MaterialStackProjection),
    Local(MaterialStackProjection),
}

pub(super) struct ResolvedCraftOrder {
    process: ProcessId,
    batches: NonZeroU64,
    feed: CraftFeed,
    equipment: Option<EquipmentId>,
    waste: Option<deep_hearth::inventory::StockpileId>,
}

pub(super) fn resolve_craft_order(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<ResolvedCraftOrder, String> {
    let CraftOrder {
        process,
        batches,
        stack_index,
        local_stack,
        tool_choice,
        waste_index,
    } = parse_order(args)?;
    let id = process.value();
    let options = player_manual_craft_options(registries, state).map_err(|e| e.to_string())?;
    let option = options
        .into_iter()
        .find(|entry| entry.process() == process)
        .ok_or(format!(
            "process {id} is not in the player's manual recipe catalog"
        ))?;
    let projection = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let carried = projection
        .equipment()
        .iter()
        .map(|item| item.equipment())
        .collect::<Vec<_>>();
    let definition = registries
        .crafting()
        .get_manual(process)
        .ok_or("recipe has no manual definition")?;
    let profile = definition.equipment_profile();
    let equipment = match tool_choice {
        Some(CraftTool::Carried(index)) => Some(
            projection
                .equipment()
                .get(index - 1)
                .ok_or(format!("carried equipment index {index} does not exist"))?
                .equipment(),
        ),
        Some(CraftTool::Local(index)) => Some(
            *super::equipment::local_stationary(state)
                .get(index - 1)
                .ok_or(format!("local gear index {index} does not exist"))?,
        ),
        None if option.equipment_role() == ProcessEquipmentRole::Required => {
            let capability = profile
                .expect("required equipment has a profile")
                .mass_flow_capability();
            let choices = craft_tools(registries, state, &carried, capability);
            match choices.as_slice() {
                [(_, id, _)] => Some(*id),
                [] => {
                    return Err(format!(
                        "This recipe needs {}. No suitable equipment is available here or carried.",
                        capability_name(registries, capability)
                    ));
                }
                _ => {
                    return Err(format!(
                        "Choose equipment: {}",
                        tool_choices_label(&choices)
                    ));
                }
            }
        }
        None => None,
    };
    let waste = waste_index
        .map(|index| {
            projection
                .local_containers()
                .get(index - 1)
                .map(|container| container.stockpile())
                .ok_or_else(|| format!("local container index {index} does not exist"))
        })
        .transpose()?;
    let feed = if let Some(index) = local_stack {
        CraftFeed::Local(super::storage::stack(&projection, &index)?.clone())
    } else {
        match (option.input_mode(), stack_index) {
            (ManualCraftInputMode::Automatic(_), None) => CraftFeed::Automatic,
            (ManualCraftInputMode::ExplicitStackChoice { .. }, Some(index)) => CraftFeed::Carried(
                projection
                    .carried()
                    .stacks()
                    .get(index - 1)
                    .ok_or(format!("carried stack index {index} does not exist"))?
                    .clone(),
            ),
            (ManualCraftInputMode::ExplicitStackChoice { .. }, None) => {
                return Err(
                    "this recipe requires a freshness-specific stack; use 'from STACK' or 'from C:STACK'"
                        .to_owned(),
                );
            }
            (ManualCraftInputMode::Automatic(_), Some(_)) => {
                return Err(
                    "this recipe chooses its input lots automatically; omit 'from STACK'"
                        .to_owned(),
                );
            }
        }
    };
    Ok(ResolvedCraftOrder {
        process,
        batches,
        feed,
        equipment,
        waste,
    })
}

impl ResolvedCraftOrder {
    pub(super) fn refresh(&mut self, registries: &Registries, state: &AppState) -> bool {
        let stack = match &mut self.feed {
            CraftFeed::Automatic => return true,
            CraftFeed::Carried(stack) | CraftFeed::Local(stack) => stack,
        };
        match stack.refreshed(registries, state) {
            Ok(current) => {
                *stack = current;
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
            process,
            batches,
            feed,
            equipment,
            waste,
        } = self;
        let candidate = match feed {
            CraftFeed::Local(stack) => validate_start_player_local_manual_craft_from_stack(
                registries, state, process, batches, &stack, equipment, waste,
            ),
            CraftFeed::Automatic => match waste {
                Some(destination) => validate_start_player_manual_craft_with_residue_destination(
                    registries,
                    state,
                    process,
                    batches,
                    equipment,
                    destination,
                ),
                None => validate_start_player_manual_craft(
                    registries, state, process, batches, equipment,
                ),
            },
            CraftFeed::Carried(stack) => match waste {
                Some(destination) => {
                    validate_start_player_manual_craft_from_stack_with_residue_destination(
                        registries,
                        state,
                        process,
                        batches,
                        &stack,
                        equipment,
                        destination,
                    )
                }
                None => validate_start_player_manual_craft_from_stack(
                    registries, state, process, batches, &stack, equipment,
                ),
            },
        }
        .map_err(|error| craft_error(registries, state, error))?;
        let job = candidate.commit(state).map_err(|e| e.to_string())?;
        let process_name = registries
            .production()
            .get_process(process)
            .map_or("manual recipe", |p| p.name());
        Ok(format!("Started {process_name} (job {}).\n", job.value()))
    }
}
