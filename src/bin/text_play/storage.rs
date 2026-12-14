//! Actor-local physical storage placement and stack moves over canonical inventory custody.

use std::fmt::Write as _;

use super::command::parse_index;
use super::quantity::parse_decimal_grams;
use super::view;
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{
    MaterialStackProjection, PlayerStoragePlacementError, StockpileId, StockpileStorageError,
    StorageDefinitionId, StorageEnclosureConstructionError, StorageEnclosureDismantlingError,
    project_material_stacks, validate_build_storage_enclosure, validate_place_player_storage,
    validate_place_player_storage_from, validate_start_storage_enclosure_dismantling,
};
use deep_hearth::logistics::{
    GroundMaterialTransferError, PlayerInventoryProjection, project_player_inventory,
    validate_drop_stack_to_ground, validate_pickup_stack_from_ground,
    validate_quick_move_player_stack, validate_transfer_cooled_gas, validate_transfer_local_stack,
};
use deep_hearth::{AppState, Registries};

fn transfer_blocker(registries: &Registries, error: impl std::error::Error + 'static) -> String {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(current) = cause {
        if let Some(GroundMaterialTransferError::MaterialTooHot {
            commodity,
            temperature,
            maximum,
        }) = current.downcast_ref::<GroundMaterialTransferError>()
        {
            return view::unsafe_handling_material(
                registries,
                *commodity,
                *temperature,
                *maximum,
                "hand pickup",
            );
        }
        cause = current.source();
    }
    error.to_string()
}

pub(super) fn stacks(
    inventory: &PlayerInventoryProjection,
) -> impl Iterator<Item = (String, &MaterialStackProjection)> {
    inventory
        .carried()
        .stacks()
        .iter()
        .enumerate()
        .map(|(i, s)| ((i + 1).to_string(), s))
        .chain(
            inventory
                .local_containers()
                .iter()
                .enumerate()
                .flat_map(|(i, c)| {
                    c.stacks()
                        .iter()
                        .enumerate()
                        .map(move |(j, s)| (format!("{}:{}", i + 1, j + 1), s))
                }),
        )
}

pub(super) fn stack<'a>(
    inventory: &'a PlayerInventoryProjection,
    choice: &str,
) -> Result<&'a MaterialStackProjection, String> {
    let (stacks, index) = if let Some((container, stack)) = choice.split_once(':') {
        let local = inventory.local_containers();
        (
            local[parse_index(container, local.len())? - 1].stacks(),
            stack,
        )
    } else {
        (inventory.carried().stacks(), choice)
    };
    Ok(&stacks[parse_index(index, stacks.len())? - 1])
}

pub(super) fn destination(
    inventory: &PlayerInventoryProjection,
    choice: &str,
) -> Result<StockpileId, String> {
    if choice == "pack" {
        return Ok(inventory.carried().stockpile());
    }
    let local = inventory.local_containers();
    Ok(local[parse_index(choice, local.len())? - 1].stockpile())
}

/// Drop one selected carried cohort, without changing the hotbar or advancing time.
pub(super) fn drop_loose(
    registries: &Registries,
    state: &mut AppState,
    choice: &str,
    amount: &str,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stacks = inventory.carried().stacks();
    let stack = &stacks[parse_index(choice, stacks.len())? - 1];
    let mass = if amount == "max" {
        stack.mass()
    } else {
        parse_decimal_grams(amount, "loose drop mass")?
    };
    let outcome = deep_hearth::surface::validate_drop_player_stack(registries, state, stack, mass)
        .map_err(|e| e.to_string())?
        .commit(state)
        .map_err(|e| e.to_string())?;
    let position = outcome.position();
    Ok(format!(
        "Dropped {} g {} at ({},{},{}). Automatic pickup delayed for 2 seconds; step away to leave it.\n",
        view::grams(outcome.dropped_mass()),
        registries
            .materials()
            .commodity_name(outcome.commodity())
            .unwrap_or("material"),
        position.x(),
        position.y(),
        position.z()
    ))
}

/// Designate finite open ground storage for solid material, including hot kiln ware.
pub(super) fn ground(registries: &Registries, state: &mut AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    if let Some((index, _)) =
        inventory
            .local_containers()
            .iter()
            .enumerate()
            .find(|(_, container)| {
                Some(container.stockpile())
                    == deep_hearth::logistics::player_open_ground_stockpile(state)
            })
    {
        return Ok(format!(
            "Open ground stockpile already available as container {}. Inspect 'gather', 'storage', or 'thermal' for local material routes.\n",
            index + 1
        ));
    }
    let _ = deep_hearth::logistics::validate_allocate_player_ground_stockpile(
        registries,
        state,
        deep_hearth::logistics::PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
    )
    .map_err(|e| e.to_string())?
    .commit(state)
    .map_err(|e| e.to_string())?;
    Ok("Designated a 10000 g open ground stockpile. It holds solids, including hot fired ceramics, without an enclosure or preservation bonus. Use 'storage' for its local container index, or 'gather' for direct staging choices.\n".to_owned())
}

fn dismantling_blocker(error: StorageEnclosureDismantlingError) -> String {
    match error {
        StorageEnclosureDismantlingError::TargetContentsIncompatible {
            error: StockpileStorageError::PhaseNotAccepted {
                phase: deep_hearth::material::MaterialPhase::Liquid, ..
            },
            ..
        } => "Liquid contents cannot remain in open ground storage. Cast molten metal using 'thermal' before dismantling the vessel.".to_owned(),
        StorageEnclosureDismantlingError::TargetContentsIncompatible {
            error: StockpileStorageError::PhaseNotAccepted { phase: deep_hearth::material::MaterialPhase::Gas, .. }, ..
        } => "Captured exhaust cannot be vented or hand-transferred. A loaded sealed receiver cannot be dismantled.".to_owned(),
        StorageEnclosureDismantlingError::RecoveryCapacityExceeded {
            capacity, committed, requested, ..
        } => format!(
            "Recovery destination has {} g committed of {} g capacity and needs {} g for the enclosure. Free space or choose another container.",
            view::grams(committed), view::grams(capacity), view::grams(requested),
        ),
        StorageEnclosureDismantlingError::TargetHasReservedInbound { reserved, .. } => format!(
            "The enclosure has {} g of incoming material reserved. Finish the incoming work before dismantling.",
            view::grams(reserved),
        ),
        other => super::errors::work_start_error(other),
    }
}

pub(super) fn dismantle(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let local = inventory.local_containers();
    let target = local[parse_index(args[0], local.len())? - 1].stockpile();
    let recovery = match &args[1..] {
        [] => inventory.carried().stockpile(),
        ["to", target] => destination(&inventory, target)?,
        _ => return Err("usage: dismantle-store CONTAINER [to CONTAINER]".to_owned()),
    };
    let _ = validate_start_storage_enclosure_dismantling(registries, state, target, recovery)
        .map_err(dismantling_blocker)?
        .commit(state)
        .map_err(|e| e.to_string())?;
    Ok(
        "Started storage dismantling. Use 'wait finish' to recover the enclosure materials.\n"
            .to_owned(),
    )
}

fn local_storage_name<'a>(
    registries: &'a Registries,
    definition: Option<StorageDefinitionId>,
) -> &'a str {
    definition
        .and_then(|definition| registries.storage().get(definition))
        .map_or("open ground stockpile", |definition| definition.name())
}

pub(super) fn placement_blocker(
    registries: &Registries,
    error: PlayerStoragePlacementError,
) -> String {
    match error {
        PlayerStoragePlacementError::Construction(error) => construction_blocker(registries, error),
        other => other.to_string(),
    }
}

fn construction_blocker(
    registries: &Registries,
    error: StorageEnclosureConstructionError,
) -> String {
    match error {
        StorageEnclosureConstructionError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        StorageEnclosureConstructionError::ConstructionMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand construction",
        ),
        other => other.to_string(),
    }
}

fn preservation_label(multiplier_ppm: u32) -> String {
    if multiplier_ppm <= 1_000_000 {
        return String::new();
    }
    let whole = multiplier_ppm / 1_000_000;
    let fraction = multiplier_ppm % 1_000_000;
    let multiplier = if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{fraction:06}")
            .trim_end_matches('0')
            .to_owned()
    };
    format!(" | {multiplier}x remaining fresh-food lifetime")
}

fn append_enclosure_choices(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    target_index: usize,
    target: StockpileId,
    output: &mut String,
) {
    let sources = std::iter::once((String::new(), inventory.carried().stockpile())).chain(
        inventory
            .local_containers()
            .iter()
            .enumerate()
            .map(|(index, pile)| (format!(" from {}", index + 1), pile.stockpile())),
    );
    for (suffix, source) in sources {
        for definition in registries.storage().definitions() {
            if validate_build_storage_enclosure(registries, state, definition.id(), target, source)
                .is_ok()
            {
                let _ = writeln!(
                    output,
                    "     enclose {target_index} {}{suffix} | {} | ready (retains pile capacity){}",
                    definition.id().value(),
                    definition.name(),
                    preservation_label(definition.storage_profile().preservation_multiplier_ppm()),
                );
            }
        }
    }
}

fn append_dismantling_choices(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    target_index: usize,
    target: StockpileId,
    output: &mut String,
) {
    let destinations = std::iter::once((String::new(), inventory.carried().stockpile())).chain(
        inventory
            .local_containers()
            .iter()
            .enumerate()
            .filter(|(_, pile)| pile.stockpile() != target)
            .map(|(index, pile)| (format!(" to {}", index + 1), pile.stockpile())),
    );
    for (suffix, destination) in destinations {
        let readiness =
            validate_start_storage_enclosure_dismantling(registries, state, target, destination);
        let status = readiness.map_or_else(
            |error| format!("blocked: {}", dismantling_blocker(error)),
            |_| "ready".to_owned(),
        );
        let _ = writeln!(
            output,
            "     dismantle-store {target_index}{suffix} | {status}"
        );
    }
}

fn append_local_placement_choices(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    output: &mut String,
) -> usize {
    let mut ready_count = 0;
    for (index, pile) in inventory.local_containers().iter().enumerate() {
        let source = pile.stockpile();
        let record = state
            .inventory()
            .get_stockpile(source)
            .expect("local projection");
        for definition in registries.storage().definitions() {
            if !definition
                .assembly_profile()
                .inputs()
                .iter()
                .all(|input| record.get_mass(input.commodity()) >= input.mass())
            {
                continue;
            }
            let readiness =
                validate_place_player_storage_from(registries, state, definition.id(), source);
            ready_count += usize::from(readiness.is_ok());
            let status = readiness.map_or_else(
                |e| format!("blocked: {}", placement_blocker(registries, e)),
                |_| "ready".to_owned(),
            );
            let _ = writeln!(
                output,
                "  place-store {} from {} | {} | {} g capacity | {status}{}{}",
                definition.id().value(),
                index + 1,
                definition.name(),
                view::grams(definition.maximum_stockpile_capacity()),
                definition.contents_restriction_label(),
                preservation_label(definition.storage_profile().preservation_multiplier_ppm()),
            );
        }
    }
    ready_count
}

fn append_sealed_routes(
    registries: &Registries,
    state: &AppState,
    inventory: &PlayerInventoryProjection,
    output: &mut String,
) {
    use deep_hearth::material::MaterialPhase;
    for (choice, stack) in stacks(inventory).filter(|(_, stack)| {
        registries
            .materials()
            .get_form(stack.commodity().form())
            .is_some_and(|form| form.phase() == MaterialPhase::Gas)
    }) {
        for (index, target) in inventory.local_containers().iter().enumerate() {
            let id = target.stockpile();
            if id == stack.stockpile()
                || !state.inventory().get_stockpile(id).is_some_and(|record| {
                    record.storage_profile().can_store_phase(MaterialPhase::Gas)
                })
            {
                continue;
            }
            let mass = stack.mass().min(target.available());
            let status = if mass.is_zero() {
                "blocked: no unreserved capacity".to_owned()
            } else {
                validate_transfer_cooled_gas(registries, state, stack, id, mass)
                    .map_or_else(|error| format!("blocked: {error}"), |_| "ready".to_owned())
            };
            let _ = writeln!(
                output,
                "  seal-transfer {choice} max to {} | {} g | {status}",
                index + 1,
                view::grams(mass)
            );
        }
    }
}

/// A catalogue read never creates a stockpile or consumes construction material.
pub fn catalog(registries: &Registries, state: &AppState, all: bool) -> Result<String, String> {
    let projection =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let mut output =
        String::from("Buildable storage (place-store DEFINITION_ID [from CONTAINER]):\n");
    let mut ready_count = 0;
    for definition in registries.storage().definitions() {
        let readiness = validate_place_player_storage(registries, state, definition.id());
        if readiness.is_err() && !all {
            continue;
        }
        ready_count += usize::from(readiness.is_ok());
        let _ = writeln!(
            output,
            "  {}. {} | {} g capacity | {}{}{}",
            definition.id().value(),
            definition.name(),
            view::grams(definition.maximum_stockpile_capacity()),
            match readiness {
                Ok(_) => "ready".to_owned(),
                Err(error) => format!("blocked: {}", placement_blocker(registries, error)),
            },
            definition.contents_restriction_label(),
            preservation_label(definition.storage_profile().preservation_multiplier_ppm()),
        );
        if all {
            for input in definition.assembly_profile().inputs() {
                super::infrastructure::append_requirement(
                    registries,
                    input.commodity(),
                    input.mass(),
                    &mut output,
                );
            }
        }
    }
    ready_count += append_local_placement_choices(registries, state, &projection, &mut output);
    if ready_count == 0 && !all {
        output.push_str("  None currently placeable. Use 'storage all' to inspect blockers.\n");
    }
    if deep_hearth::logistics::player_open_ground_stockpile(state).is_none() {
        let ground = deep_hearth::logistics::validate_allocate_player_ground_stockpile(
            registries,
            state,
            deep_hearth::logistics::PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY,
        );
        let readiness = match ground {
            Ok(_) => "ready".to_owned(),
            Err(error) => format!("blocked: {error}"),
        };
        let _ = writeln!(
            output,
            "  ground: designate {} g open solid storage (no enclosure or preservation bonus) | {readiness}",
            view::grams(deep_hearth::logistics::PLAYER_OPEN_GROUND_STOCKPILE_CAPACITY),
        );
    }
    output.push_str(
        "Local containers (stash CONTAINER STACK|NAME [grams] / withdraw CONTAINER STACK|NAME [grams] / transfer FROM TO STACK|NAME [grams]):\nUse 'all NAME' instead of a single stack selection to move matching cohorts in display order, up to 32 moves; stops at a blocker or partial move. No quantity follows the name.\nEnclose an existing open pile with 'enclose TARGET DEFINITION_ID [from SOURCE]'; its current capacity is retained. Use 'storage all' for body requirements.\n",
    );
    output.push_str(
        "Food lifetime bonuses slow future spoilage while stored; existing food age is retained.\n",
    );
    if projection.local_containers().is_empty() {
        output.push_str("  (none)\n");
    }
    for (index, local) in projection.local_containers().iter().enumerate() {
        let _ = writeln!(
            output,
            "  {}. {} | {}{} | stockpile #{}{}",
            index + 1,
            local_storage_name(registries, local.storage_definition()),
            view::stockpile_capacity_label(local),
            local
                .storage_definition()
                .and_then(|id| registries.storage().get(id))
                .map_or("", |d| d.contents_restriction_label()),
            local.stockpile().value(),
            preservation_label(
                state
                    .inventory()
                    .get_stockpile(local.stockpile())
                    .expect("local projection")
                    .storage_profile()
                    .preservation_multiplier_ppm(),
            ),
        );
        for (stack_index, stack) in local.stacks().iter().enumerate() {
            let _ = writeln!(
                output,
                "     {}:{} | {}",
                index + 1,
                stack_index + 1,
                view::stack_description(registries, state, stack)?,
            );
        }
        if local.storage_definition().is_some() {
            append_dismantling_choices(
                registries,
                state,
                &projection,
                index + 1,
                local.stockpile(),
                &mut output,
            );
        } else {
            append_enclosure_choices(
                registries,
                state,
                &projection,
                index + 1,
                local.stockpile(),
                &mut output,
            );
        }
    }
    append_sealed_routes(registries, state, &projection, &mut output);
    Ok(output)
}

pub fn place(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (number, source) = match args {
        [number] => (*number, "pack"),
        [number, "from", source] => (*number, *source),
        _ => return Err("usage: place-store DEFINITION_ID [from CONTAINER]".to_owned()),
    };
    let definition = number
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(StorageDefinitionId::new)
        .ok_or("storage definition ID must be a positive integer")?;
    let name = registries
        .storage()
        .get(definition)
        .ok_or("unknown storage definition")?
        .name();
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = destination(&inventory, source)?;
    let stockpile = validate_place_player_storage_from(registries, state, definition, source)
        .map_err(|error| placement_blocker(registries, error))?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Placed {name} at your current location (stockpile {}). Use 'storage' to list local containers.\n",
        stockpile.value(),
    ))
}

pub(super) fn sealed_transfer(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let [choice, amount, "to", target] = args else {
        return Err("usage: seal-transfer C:STACK GRAMS|max to CONTAINER".to_owned());
    };
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stack = stack(&inventory, choice)?;
    let target = destination(&inventory, target)?;
    let mass = if *amount == "max" {
        let capacity = inventory
            .local_containers()
            .iter()
            .find(|pile| pile.stockpile() == target)
            .ok_or("sealed transfer requires a local stationary destination")?
            .available();
        stack.mass().min(capacity)
    } else {
        parse_decimal_grams(amount, "sealed transfer mass")?
    };
    validate_transfer_cooled_gas(registries, state, stack, target, mass)
        .map_err(|error| error.to_string())?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Transferred {} g {} in sealed custody to stockpile #{}; temperature unchanged.\n",
        view::grams(mass),
        registries
            .materials()
            .commodity_name(stack.commodity())
            .unwrap_or("material"),
        target.value()
    ))
}

pub(super) fn enclose(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (target, definition, source) = match args {
        [target, definition] => (*target, *definition, "pack"),
        [target, definition, "from", source] => (*target, *definition, *source),
        _ => return Err("usage: enclose TARGET DEFINITION_ID [from SOURCE]".to_owned()),
    };
    let definition = definition
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(StorageDefinitionId::new)
        .ok_or("storage definition ID must be a positive integer")?;
    let name = registries
        .storage()
        .get(definition)
        .ok_or("unknown storage definition")?
        .name();
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let local = inventory.local_containers();
    let target = &local[parse_index(target, local.len())? - 1];
    let capacity = target.capacity();
    let source = destination(&inventory, source)?;
    let target = target.stockpile();
    validate_build_storage_enclosure(registries, state, definition, target, source)
        .map_err(|error| construction_blocker(registries, error))?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Enclosed stockpile {} as {name}; retained {} g capacity.\n",
        target.value(),
        view::grams(capacity),
    ))
}

/// Resolve the displayed name only within the chosen source inventory. An
/// ambiguous name never combines lots or guesses which physical cohort to move.
pub(super) fn named_stack_matches<'a>(
    registries: &Registries,
    stacks: &'a [MaterialStackProjection],
    name: &str,
) -> Vec<(usize, &'a MaterialStackProjection)> {
    stacks
        .iter()
        .enumerate()
        .filter(|(_, stack)| {
            registries
                .materials()
                .commodity_name(stack.commodity())
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(name))
        })
        .collect()
}

fn unique_transfer_stack<'a>(
    matches: &[(usize, &'a MaterialStackProjection)],
    name: &str,
) -> Result<&'a MaterialStackProjection, String> {
    match matches {
        [(_, stack)] => Ok(*stack),
        [] => Err(format!(
            "no stack named {name:?} in the source inventory; inspect inventory"
        )),
        _ => {
            let rows = matches
                .iter()
                .map(|(index, _)| index + 1)
                .collect::<Vec<_>>();
            Err(format!(
                "multiple stacks named {name:?} at source rows {rows:?}; use a numbered stack to select the intended cohort"
            ))
        }
    }
}

/// A full commodity name takes precedence over interpreting its final word
/// as a quantity. Otherwise a known name prefix accepts an exact gram amount.
pub(super) fn resolve_stack_amount<'a>(
    registries: &Registries,
    stacks: &'a [MaterialStackProjection],
    args: &[&str],
    quantity_label: &str,
) -> Result<(&'a MaterialStackProjection, Option<Mass>), String> {
    let Some((&first, rest)) = args.split_first() else {
        return Err("select a stack number or exact displayed material name".to_owned());
    };
    if first.parse::<usize>().is_ok() || first.bytes().all(|byte| byte.is_ascii_digit()) {
        let stack = &stacks[parse_index(first, stacks.len())? - 1];
        let mass = match rest {
            [] => None,
            [grams] => Some(parse_decimal_grams(grams, quantity_label)?),
            _ => return Err("use STACK [grams] or NAME [grams]".to_owned()),
        };
        return Ok((stack, mass));
    }
    let name = args.join(" ");
    let matches = named_stack_matches(registries, stacks, &name);
    if matches.is_empty()
        && let Some((&grams, words)) = args.split_last()
        && !words.is_empty()
    {
        let prefix = words.join(" ");
        let partial = named_stack_matches(registries, stacks, &prefix);
        if !partial.is_empty() {
            return Ok((
                unique_transfer_stack(&partial, &prefix)?,
                Some(parse_decimal_grams(grams, quantity_label)?),
            ));
        }
    }
    Ok((unique_transfer_stack(&matches, &name)?, None))
}

// Explicit bulk transfers are a bounded sequence of ordinary quick moves,
// not an atomic transaction or a merged material selection. Reproject after
// each commit so later row changes cannot redirect the intended commodity.
fn move_named_cohorts(
    registries: &Registries,
    state: &mut AppState,
    source: StockpileId,
    destination: StockpileId,
    name: &str,
) -> Result<String, String> {
    const LIMIT: usize = 32;
    let mut total = Mass::ZERO;
    let mut count = 0;
    let mut report = String::new();
    let stop = loop {
        let stacks = project_material_stacks(registries, state, source)
            .map_err(|error| error.to_string())?;
        let matches = named_stack_matches(registries, &stacks, name);
        let Some((_, stack)) = matches.first() else {
            if count == 0 {
                return Err(format!(
                    "no stack named {name:?} in the source inventory; inspect inventory"
                ));
            }
            break "All matching material moved.".to_owned();
        };
        if count == LIMIT {
            break format!(
                "Stopped at the {LIMIT}-move limit; matching material remains. Repeat the command to continue."
            );
        }
        let moved = match validate_quick_move_player_stack(registries, state, stack, destination)
            .map_err(|error| transfer_blocker(registries, error))
            .and_then(|plan| plan.commit(state).map_err(|error| error.to_string()))
        {
            Ok(outcome) => outcome.mass(),
            Err(error) if count == 0 => return Err(error),
            Err(error) => break format!("Stopped: {error}. Matching material remains."),
        };
        count += 1;
        total = total
            .checked_add(moved)
            .expect("bounded by initial source mass");
        let _ = writeln!(
            report,
            "  Moved {} g at {} C.",
            view::grams(moved),
            view::celsius(stack.temperature())
        );
        if moved < stack.mass() {
            break "Stopped after a partial move (destination capacity or handling limit); matching material remains.".to_owned();
        }
    };
    Ok(format!(
        "Bulk transfer: {} g {name} in {count} moves.\n{report}{stop}\n",
        view::grams(total)
    ))
}

pub fn move_stack(
    registries: &Registries,
    state: &mut AppState,
    container_index: usize,
    selection: &[&str],
    take_from_container: bool,
) -> Result<String, String> {
    let projection =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let container = projection
        .local_containers()
        .get(
            container_index
                .checked_sub(1)
                .ok_or("container indices begin at 1")?,
        )
        .ok_or("no local container at that index")?;
    let (source, destination) = if take_from_container {
        (container.stacks(), projection.carried().stockpile())
    } else {
        (projection.carried().stacks(), container.stockpile())
    };
    if let ["all", name @ ..] = selection {
        return move_named_cohorts(
            registries,
            state,
            if take_from_container {
                container.stockpile()
            } else {
                projection.carried().stockpile()
            },
            destination,
            &name.join(" "),
        );
    }
    let (stack, requested) = resolve_stack_amount(registries, source, selection, "transfer mass")?;
    let commodity = registries
        .materials()
        .commodity_name(stack.commodity())
        .unwrap_or("unidentified material")
        .to_owned();
    let moved_mass = if let Some(mass) = requested {
        let transfer = if take_from_container {
            validate_pickup_stack_from_ground(registries, state, container.stockpile(), stack, mass)
        } else {
            validate_drop_stack_to_ground(registries, state, destination, stack, mass)
        }
        .map_err(|error| transfer_blocker(registries, error))?;
        transfer.commit(state).map_err(|error| error.to_string())?;
        mass
    } else {
        validate_quick_move_player_stack(registries, state, stack, destination)
            .map_err(|error| transfer_blocker(registries, error))?
            .commit(state)
            .map_err(|error| error.to_string())?
            .mass()
    };
    Ok(format!(
        "{} {} g {commodity} {} {}.\n",
        if take_from_container {
            "Withdrew"
        } else {
            "Stashed"
        },
        view::grams(moved_mass),
        if take_from_container { "from" } else { "in" },
        local_storage_name(registries, container.storage_definition()),
    ))
}

pub(super) fn transfer_local(
    registries: &Registries,
    state: &mut AppState,
    from: usize,
    to: usize,
    selection: &[&str],
) -> Result<String, String> {
    let inventory =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let local = inventory.local_containers();
    let source = local
        .get(from.checked_sub(1).ok_or("container indices begin at 1")?)
        .ok_or("no local source container at that index")?;
    let target = local
        .get(to.checked_sub(1).ok_or("container indices begin at 1")?)
        .ok_or("no local destination container at that index")?;
    if from == to {
        return Err("source and destination must be distinct containers".to_owned());
    }
    if let ["all", name @ ..] = selection {
        return move_named_cohorts(
            registries,
            state,
            source.stockpile(),
            target.stockpile(),
            &name.join(" "),
        );
    }
    let (stack, requested) =
        resolve_stack_amount(registries, source.stacks(), selection, "transfer mass")?;
    let name = registries
        .materials()
        .commodity_name(stack.commodity())
        .unwrap_or("material");
    let moved = if let Some(mass) = requested {
        validate_transfer_local_stack(registries, state, stack, target.stockpile(), mass)
            .map_err(|error| transfer_blocker(registries, error))?
            .commit(state)
            .map_err(|error| error.to_string())?;
        mass
    } else {
        validate_quick_move_player_stack(registries, state, stack, target.stockpile())
            .map_err(|error| transfer_blocker(registries, error))?
            .commit(state)
            .map_err(|error| error.to_string())?
            .mass()
    };
    Ok(format!(
        "Transferred {} g {name} from container {from} to {to}.\n",
        view::grams(moved)
    ))
}

pub(super) fn drag_tray_id(text: &str) -> Result<StockpileId, String> {
    text.parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(StockpileId::new)
        .ok_or_else(|| "select a positive stable stockpile ID from tray or storage".to_owned())
}

pub(super) fn drag_tray(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    use deep_hearth::logistics::{assess_drag_tray_pull, nearby_drag_trays, pull_drag_tray};
    match args {
        [] => {
            let mut out = String::from("Timber drag trays: 60 kg cargo; clear level ground only. Walk one cell, then pull the tray toward you, or use drag ID via DIRECTION CELLS. Empty hand required.
");
            let inv = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            for pile in inv.local_containers() {
                if pile.storage_definition() == Some(deep_hearth::content::STORAGE_TIMBER_DRAG_TRAY)
                {
                    let _ = writeln!(
                        out,
                        "Local tray #{}; drag {} via DIRECTION CELLS",
                        pile.stockpile().value(),
                        pile.stockpile().value()
                    );
                }
            }
            for id in nearby_drag_trays(state) {
                let status = assess_drag_tray_pull(registries, state, id).map_or_else(
                    |e| e.to_string(),
                    |plan| format!("{} g cargo; ready", view::grams(plan.cargo)),
                );
                let _ = writeln!(out, "tray pull {} | {status}", id.value());
            }
            Ok(out)
        }
        ["pull", id] => {
            let plan =
                pull_drag_tray(registries, state, drag_tray_id(id)?).map_err(|e| e.to_string())?;
            Ok(format!(
                "Pulled tray #{} with {} g cargo into {}.
",
                plan.stockpile.value(),
                view::grams(plan.cargo),
                view::pos(plan.to)
            ))
        }
        _ => Err("usage: tray [pull STOCKPILE_ID]".to_owned()),
    }
}
