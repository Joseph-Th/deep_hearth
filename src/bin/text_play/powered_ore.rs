//! Powered ore preparation routes over the owner's exact actor-visible choices.

use std::fmt::Write as _;

use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    PlayerPoweredOreOperation, PlayerPoweredOreOptionError, ScreeningBatchError,
    ScreeningResolutionError, player_local_powered_ore_options,
    validate_start_player_powered_ore_option_routed,
};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, power, quantity, storage, view};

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

pub(super) fn command(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
    operation: PlayerPoweredOreOperation,
) -> Result<String, String> {
    match args {
        [] => catalog(registries, state, operation, None),
        ["find"] => Err("find requires a process or material name".to_owned()),
        ["find", terms @ ..] => catalog(registries, state, operation, Some(&terms.join(" "))),
        _ => start(registries, state, args, operation),
    }
}

fn catalog(
    registries: &Registries,
    state: &AppState,
    operation: PlayerPoweredOreOperation,
    query: Option<&str>,
) -> Result<String, String> {
    let options = player_local_powered_ore_options(registries, state, operation)
        .map_err(|e| e.to_string())?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let mut out = format!(
        "Powered {} ({} OPTION [grams]{}):\n",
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
        let tool = if let Some(i) = stations.iter().position(|id| *id == option.equipment()) {
            format!("gear {}", i + 1)
        } else if let Some(i) = inventory
            .equipment()
            .iter()
            .position(|item| item.equipment() == option.equipment())
        {
            format!("carried equipment {}", i + 1)
        } else {
            return Err("powered ore option has no visible equipment".to_owned());
        };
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
        out.push_str("  No matching feasible local powered batch. Clear or change the filter.\n");
    }
    Ok(out)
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

fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
    operation: PlayerPoweredOreOperation,
) -> Result<String, String> {
    // Do not advance time and silently choose a different menu row.
    if !state.control_tick().is_simulation_boundary() {
        return Err(format!(
            "Use 'wait boundary', then refresh '{}' before selecting a batch.",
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
    let routing = if let Some(secondary) = secondary {
        let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
        format!(
            " Primary output: {}; secondary output: {}.",
            custody(&inventory, option.destination()),
            custody(&inventory, secondary)
        )
    } else {
        String::new()
    };
    let job =
        validate_start_player_powered_ore_option_routed(registries, state, option, mass, secondary)
            .map_err(batch_blocker)?
            .commit(state)
            .map_err(|e| e.to_string())?;
    let record = state.production().get_job(job).expect("started batch");
    let process = registries
        .production()
        .get_process(record.process())
        .expect("authored process")
        .name();
    Ok(format!(
        "Started {process} (job {}) on {} g; scheduled completion in {}. Runs unattended.{routing} Use 'wait finish'.\n",
        job.value(),
        view::grams(mass),
        activity::gathering_duration(record.completes_at().value() - state.tick().value())
    ))
}

#[cfg(test)]
#[path = "powered_ore_tests.rs"]
mod tests;
