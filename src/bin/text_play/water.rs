//! Exact-local fluid inspection, jar handling, and measured pouring through fluid ownership.

use std::fmt::Write as _;

use deep_hearth::fluid::{
    FluidStoreRecord, WaterJarAction, validate_fill_fluid_between_local_stores,
    validate_transfer_fluid_between_local_stores, validate_water_jar_action,
};
use deep_hearth::{AppState, Registries};

use super::{command::parse_index, quantity::parse_decimal_ml, view};

fn name<'a>(state: &AppState, record: &'a FluidStoreRecord) -> &'static str {
    if state.logistics().carried_water_jar() == Some(record.id()) {
        "carried ceramic water jar"
    } else if record.is_water_jar() {
        "ground ceramic water jar"
    } else {
        "local fluid source"
    }
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> String {
    let mut output = String::from(
        "Water logistics (jar create; jar take N; jar drop; jar recover N; pour SOURCE DEST ML|fill):\n",
    );
    let readiness = validate_water_jar_action(registries, state, WaterJarAction::Create);
    let _ = writeln!(
        output,
        "  jar create: 1600 g fired ceramic crock body -> empty 1000 mL jar | {}",
        readiness.map_or_else(|error| error.to_string(), |_| "ready".to_owned())
    );
    let carried = state.logistics().carried_water_jar();
    if carried.is_some() {
        let _ = writeln!(
            output,
            "  jar drop | {}",
            validate_water_jar_action(registries, state, WaterJarAction::Drop)
                .map_or_else(|error| error.to_string(), |_| "ready".to_owned())
        );
    }
    for (index, record) in state.available_local_fluid_stores().enumerate() {
        let contents = record.contents().map_or_else(
            || "empty".to_owned(),
            |c| {
                format!(
                    "{} at {} C",
                    registries
                        .fluid()
                        .get_fluid(c.fluid())
                        .map_or("unknown fluid", |d| d.name()),
                    view::celsius(c.temperature())
                )
            },
        );
        let _ = writeln!(
            output,
            "  {}. {} | {} / {} mL | {contents}",
            index + 1,
            name(state, record),
            view::milliliters(record.stored_volume()),
            view::milliliters(record.capacity())
        );
        if record.is_water_jar() && carried != Some(record.id()) {
            for (verb, request) in [
                ("take", WaterJarAction::Pickup(record.id())),
                ("recover", WaterJarAction::Dismantle(record.id())),
            ] {
                let status = validate_water_jar_action(registries, state, request)
                    .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
                let _ = writeln!(output, "     jar {verb} {} | {status}", index + 1);
            }
        }
    }
    output.push_str("Use 'fill' to pour up to available source and receiving capacity; ordinary temperature and load constraints still apply. Pour indices use this water catalog; drink indices use the drink catalog. Refresh after moving or changing custody.\n");
    output
}

pub(super) fn jar(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let request = match args {
        ["create"] => WaterJarAction::Create,
        ["drop"] => WaterJarAction::Drop,
        [verb @ ("take" | "recover"), index] => {
            let local = state.available_local_fluid_stores().collect::<Vec<_>>();
            let id = local[parse_index(index, local.len())? - 1].id();
            if *verb == "take" {
                WaterJarAction::Pickup(id)
            } else {
                WaterJarAction::Dismantle(id)
            }
        }
        _ => return Err("usage: jar create|take N|drop|recover N".to_owned()),
    };
    let id = validate_water_jar_action(registries, state, request)
        .map_err(|e| e.to_string())?
        .commit(state)
        .map_err(|e| e.to_string())?;
    let result = match request {
        WaterJarAction::Create => "Created empty ceramic water jar on the ground",
        WaterJarAction::Pickup(_) => "Took ceramic water jar (2600 g full-load pack reservation)",
        WaterJarAction::Drop => "Placed ceramic water jar on the ground",
        WaterJarAction::Dismantle(_) => "Recovered 1600 g fired ceramic crock body",
    };
    Ok(format!(
        "{result} (store {}).\n{}",
        id.value(),
        catalog(registries, state)
    ))
}

pub(super) fn pour(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let local = state.available_local_fluid_stores().collect::<Vec<_>>();
    let source = local[parse_index(args[0], local.len())? - 1].id();
    let destination = local[parse_index(args[1], local.len())? - 1].id();
    let validated = if args[2] == "fill" {
        validate_fill_fluid_between_local_stores(registries, state, source, destination)
    } else {
        let volume = parse_decimal_ml(args[2], "pour volume")?;
        validate_transfer_fluid_between_local_stores(registries, state, source, destination, volume)
    }
    .map_err(|e| e.to_string())?;
    let volume = validated.volume();
    let _ = validated.commit(state).map_err(|e| e.to_string())?;
    Ok(format!(
        "Poured {} mL.\n{}",
        view::milliliters(volume),
        catalog(registries, state)
    ))
}
