//! Exact-local fluid inspection, jar handling, and measured pouring through fluid ownership.

use std::fmt::Write as _;

use deep_hearth::content::{FORM_FIRED_CROCK, MATERIAL_CLAY};
use deep_hearth::fluid::{
    FluidStoreRecord, WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY, WATER_JAR_RESERVED_MASS,
    WaterJarAction, WaterJarError, validate_fill_fluid_between_local_stores,
    validate_transfer_fluid_between_local_stores, validate_water_jar_action,
};
use deep_hearth::material::CommodityKey;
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

fn jar_body_name(registries: &Registries) -> &str {
    registries
        .materials()
        .commodity_name(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK))
        .unwrap_or("fired ceramic crock body")
}

fn jar_blocker(registries: &Registries, error: WaterJarError) -> String {
    match error {
        WaterJarError::MissingBody { available } => format!(
            "requires {} g cool {}; {} g available. Use 'recipes find clay crock' to shape greenware, then 'thermal' for firing and cooling.",
            view::grams(WATER_JAR_BODY_MASS),
            jar_body_name(registries),
            view::grams(available),
        ),
        WaterJarError::HotBody {
            temperature,
            maximum,
        } => format!(
            "{} at {} C is too hot; cool to {} C or lower. Use 'thermal' or 'cooling' to inspect cooling options.",
            jar_body_name(registries),
            view::celsius(temperature),
            view::celsius(maximum),
        ),
        WaterJarError::PlayerBusy => {
            "Finish the current task with 'wait finish' before starting another.".to_owned()
        }
        other => other.to_string(),
    }
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> String {
    let mut output = String::from(
        "Water logistics (jar create; jar take N; jar drop; jar recover N; pour SOURCE DEST ML|fill):\n",
    );
    let readiness = validate_water_jar_action(registries, state, WaterJarAction::Create);
    let _ = writeln!(
        output,
        "  jar create: {} g {} -> empty {} mL jar | {}",
        view::grams(WATER_JAR_BODY_MASS),
        jar_body_name(registries),
        view::milliliters(WATER_JAR_CAPACITY),
        readiness.map_or_else(
            |error| jar_blocker(registries, error),
            |_| "ready".to_owned()
        )
    );
    let carried = state.logistics().carried_water_jar();
    if carried.is_some() {
        let _ = writeln!(
            output,
            "  jar drop | {}",
            validate_water_jar_action(registries, state, WaterJarAction::Drop).map_or_else(
                |error| jar_blocker(registries, error),
                |_| "ready".to_owned()
            )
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
                let status = validate_water_jar_action(registries, state, request).map_or_else(
                    |error| jar_blocker(registries, error),
                    |_| "ready".to_owned(),
                );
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
        .map_err(|error| jar_blocker(registries, error))?
        .commit(state)
        .map_err(|e| e.to_string())?;
    let result = match request {
        WaterJarAction::Create => "Created empty ceramic water jar on the ground".to_owned(),
        WaterJarAction::Pickup(_) => format!(
            "Took ceramic water jar ({} g full-load pack reservation)",
            view::grams(WATER_JAR_RESERVED_MASS)
        ),
        WaterJarAction::Drop => "Placed ceramic water jar on the ground".to_owned(),
        WaterJarAction::Dismantle(_) => format!(
            "Recovered {} g {}",
            view::grams(WATER_JAR_BODY_MASS),
            jar_body_name(registries)
        ),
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
