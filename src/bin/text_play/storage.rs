//! Actor-local physical storage placement and stack moves over canonical inventory custody.

use std::fmt::Write as _;

use super::command::parse_index;
use super::view;
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{
    MaterialStackProjection, PlayerStoragePlacementError, StockpileId, StorageDefinitionId,
    StorageEnclosureConstructionError, validate_place_player_storage,
    validate_start_storage_enclosure_dismantling,
};
use deep_hearth::logistics::{
    GroundMaterialTransferError, PlayerInventoryProjection, project_player_inventory,
    validate_drop_stack_to_ground, validate_pickup_stack_from_ground,
    validate_quick_move_player_stack,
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
            "Open ground stockpile already available as container {}. Use it as a thermal output destination.\n",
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
    Ok("Designated a 10000 g open ground stockpile. It holds solids, including hot fired ceramics, without an enclosure or preservation bonus. Use storage for its local container index.\n".to_owned())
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
        .map_err(super::errors::work_start_error)?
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
        PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::InsufficientMaterial {
                commodity,
                available,
                required,
                ..
            },
        ) => view::missing_construction_material(registries, commodity, available, required),
        PlayerStoragePlacementError::Construction(
            StorageEnclosureConstructionError::ConstructionMaterialTooHot {
                commodity,
                temperature,
                maximum,
            },
        ) => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand construction",
        ),
        other => other.to_string(),
    }
}

/// A catalogue read never creates a stockpile or consumes construction material.
pub fn catalog(registries: &Registries, state: &AppState, all: bool) -> Result<String, String> {
    let projection =
        project_player_inventory(registries, state).map_err(|error| error.to_string())?;
    let mut output = String::from("Buildable storage (place-store DEFINITION_ID):\n");
    let mut ready_count = 0;
    for definition in registries.storage().definitions() {
        let readiness = validate_place_player_storage(registries, state, definition.id());
        if readiness.is_err() && !all {
            continue;
        }
        ready_count += usize::from(readiness.is_ok());
        let _ = writeln!(
            output,
            "  {}. {} | {} g capacity | {}",
            definition.id().value(),
            definition.name(),
            view::grams(definition.maximum_stockpile_capacity()),
            match readiness {
                Ok(_) => "ready".to_owned(),
                Err(error) => format!("blocked: {}", placement_blocker(registries, error)),
            },
        );
        if all {
            for input in definition.assembly_profile().inputs() {
                let name = registries
                    .materials()
                    .commodity_name(input.commodity())
                    .unwrap_or("unidentified material");
                let _ = writeln!(
                    output,
                    "     Requires {} g {name}",
                    view::grams(input.mass()),
                );
            }
        }
    }
    if ready_count == 0 && !all {
        output.push_str("  None currently placeable. Use 'storage all' to inspect blockers.\n");
    }
    output.push_str(
        "Local containers (stash CONTAINER STACK [grams] / withdraw CONTAINER STACK [grams]):\n",
    );
    if projection.local_containers().is_empty() {
        output.push_str("  (none)\n");
    }
    for (index, local) in projection.local_containers().iter().enumerate() {
        let _ = writeln!(
            output,
            "  {}. {} | {}",
            index + 1,
            local_storage_name(registries, local.storage_definition()),
            view::stockpile_capacity_label(local),
        );
        if local.storage_definition().is_some() {
            let readiness = validate_start_storage_enclosure_dismantling(
                registries,
                state,
                local.stockpile(),
                projection.carried().stockpile(),
            );
            let _ = writeln!(
                output,
                "     dismantle-store {} | {}",
                index + 1,
                readiness.map_or_else(super::errors::work_start_error, |_| "ready".to_owned())
            );
        }
    }
    Ok(output)
}

pub fn place(registries: &Registries, state: &mut AppState, number: u32) -> Result<String, String> {
    if number == 0 {
        return Err("storage definition IDs start at 1".to_owned());
    }
    let definition = StorageDefinitionId::new(number);
    let name = registries
        .storage()
        .get(definition)
        .ok_or("unknown storage definition")?
        .name();
    let stockpile = validate_place_player_storage(registries, state, definition)
        .map_err(|error| placement_blocker(registries, error))?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Placed {name} at your current location (stockpile {}). Use 'storage' to list local containers.\n",
        stockpile.value(),
    ))
}

pub fn move_stack(
    registries: &Registries,
    state: &mut AppState,
    container_index: usize,
    stack_index: usize,
    take_from_container: bool,
    requested: Option<Mass>,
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
    let stack = source
        .get(
            stack_index
                .checked_sub(1)
                .ok_or("stack indices begin at 1")?,
        )
        .ok_or("no material stack at that index")?;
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
