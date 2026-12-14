//! Exact-local fluid inspection, jar handling, and measured pouring through fluid ownership.

use std::fmt::Write as _;

use deep_hearth::content::{
    FORM_FIRED_CROCK, FORM_RAIN_BASIN_BODY, FORM_STONE_CROCK_BODY, FORM_TRAVEL_CROCK_BODY,
    MATERIAL_CLAY, MATERIAL_STONE,
};
use deep_hearth::fluid::{
    FluidStoreRecord, FluidTransferError, IncomingWaterFeed, PlayerFluidRoute,
    PlayerFluidTransferRoute, RAIN_BASIN_BODY_MASS, RAIN_BASIN_CAPACITY,
    STONE_WATER_BANK_BODY_MASS, STONE_WATER_BANK_CAPACITY, STONE_WATER_JAR_BODY_MASS,
    TRAVEL_WATER_JAR_BODY_MASS, TRAVEL_WATER_JAR_CAPACITY, WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY,
    WaterJarAction, WaterJarError, player_fluid_transfer_routes, player_gravity_channel_feeds,
    player_incoming_water_feeds, rain_collection_aperture_per_tick,
    validate_fill_fluid_between_local_stores, validate_transfer_fluid_between_local_stores,
    validate_water_jar_action,
};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::CommodityKey;
use deep_hearth::{AppState, Registries};

use super::{command::parse_index, quantity::parse_decimal_ml, storage, view};

pub(super) fn is_local_basin(
    registries: &Registries,
    state: &AppState,
    record: &FluidStoreRecord,
) -> bool {
    !record.is_water_jar()
        && deep_hearth::fluid::player_water_collection_status(registries, state, record.id())
            .is_some_and(|status| status.natural_basin)
}

pub(super) fn name(
    state: &AppState,
    record: &FluidStoreRecord,
    natural_basin: bool,
) -> &'static str {
    if record.is_rain_basin() {
        "stationary stone rain basin"
    } else if record.is_stone_water_bank() {
        "stationary stone water bank"
    } else if state.logistics().carried_water_jar() == Some(record.id()) {
        if record.is_travel_water_jar() {
            "carried stone travel jar"
        } else if record.is_stone_water_jar() {
            "carried stone water jar"
        } else {
            "carried ceramic water jar"
        }
    } else if record.is_water_jar() {
        if record.is_travel_water_jar() {
            "ground stone travel jar"
        } else if record.is_stone_water_jar() {
            "ground stone water jar"
        } else {
            "ground ceramic water jar"
        }
    } else if natural_basin {
        "natural spring basin"
    } else {
        "local fluid source"
    }
}

pub(super) fn append_jar_search_match(registries: &Registries, query: &str, out: &mut String) {
    if "ceramic water jar".contains(query) {
        let _ = writeln!(
            out,
            "Matching water vessel construction: ceramic water jar (jar create). Inspect 'water' for current readiness and rain collection."
        );
        super::infrastructure::append_requirement(
            registries,
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
            WATER_JAR_BODY_MASS,
            out,
        );
    }
    if "stone rain basin".contains(query) {
        out.push_str("Matching water vessel construction: stationary 4 L stone rain basin (jar create basin). Inspect 'water' for wide-mouth rain collection.\n");
        super::infrastructure::append_requirement(
            registries,
            CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY),
            RAIN_BASIN_BODY_MASS,
            out,
        );
    }
    if "stone water bank".contains(query) {
        let _ = writeln!(
            out,
            "Matching water vessel construction: stationary 10 L stone water bank (jar create bank). Use 'water' to inspect local assembly and collection."
        );
        super::infrastructure::append_requirement(
            registries,
            CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
            STONE_WATER_BANK_BODY_MASS,
            out,
        );
    }
    if "stone travel water jar".contains(query) {
        let _ = writeln!(
            out,
            "Matching water vessel construction: 500 mL stone travel jar (jar create travel). Inspect 'water' for readiness."
        );
        super::infrastructure::append_requirement(
            registries,
            CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY),
            TRAVEL_WATER_JAR_BODY_MASS,
            out,
        );
    }
    if "stone water jar".contains(query) {
        let _ = writeln!(
            out,
            "Matching water vessel construction: stone water jar (jar create stone). Inspect 'water' for readiness and rain collection."
        );
        super::infrastructure::append_requirement(
            registries,
            CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
            STONE_WATER_JAR_BODY_MASS,
            out,
        );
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
        WaterJarError::MissingTravelBody { available } => format!(
            "requires {} g carved stone travel crock body; {} g available. Use 'recipes find travel crock'.",
            view::grams(TRAVEL_WATER_JAR_BODY_MASS),
            view::grams(available)
        ),
        WaterJarError::MissingRainBasinBody { available } => format!(
            "requires {} g carved stone rain basin body; {} g available. Use 'recipes find rain basin'.",
            view::grams(RAIN_BASIN_BODY_MASS),
            view::grams(available)
        ),
        WaterJarError::MissingStoneBody { available } => format!(
            "requires {} g carved stone provisions crock body; {} g available. Use 'recipes find crock' to shape a body by hand.",
            view::grams(STONE_WATER_JAR_BODY_MASS),
            view::grams(available)
        ),
        WaterJarError::MissingBankBodies { available } => format!(
            "requires {} g carved stone provisions crock bodies; {} g available. Stage ten bodies using 'recipes find crock' and local storage.",
            view::grams(STONE_WATER_BANK_BODY_MASS),
            view::grams(available)
        ),
        WaterJarError::HotBody {
            temperature,
            maximum,
        } => format!(
            "Jar body at {} C is too hot; cool to {} C or lower. Use 'thermal' or 'cooling' to inspect cooling options.",
            view::celsius(temperature),
            view::celsius(maximum),
        ),
        WaterJarError::PlayerBusy => {
            "Finish the current task with 'wait finish' before starting another.".to_owned()
        }
        other => other.to_string(),
    }
}

fn append_rain_basin_construction(registries: &Registries, state: &AppState, out: &mut String) {
    let status = |request| {
        validate_water_jar_action(registries, state, request).map_or_else(
            |error| jar_blocker(registries, error),
            |_| "ready".to_owned(),
        )
    };
    let _ = writeln!(
        out,
        "  jar create basin: {} g carved stone rain basin body -> {} mL stationary rain basin (wide mouth) | {}",
        view::grams(RAIN_BASIN_BODY_MASS),
        view::milliliters(RAIN_BASIN_CAPACITY),
        status(WaterJarAction::CreateRainBasin)
    );
    if let Ok(inventory) = project_player_inventory(registries, state) {
        let key = CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY);
        for (index, container) in inventory.local_containers().iter().enumerate() {
            let source = container.stockpile();
            if state
                .inventory()
                .get_stockpile(source)
                .is_some_and(|record| !record.get_mass(key).is_zero())
            {
                let _ = writeln!(
                    out,
                    "  jar create basin from {} | {}",
                    index + 1,
                    status(WaterJarAction::CreateRainBasinFrom(source))
                );
            }
        }
    }
}

fn append_bank_construction(registries: &Registries, state: &AppState, out: &mut String) {
    let status = |request| {
        validate_water_jar_action(registries, state, request).map_or_else(
            |error| jar_blocker(registries, error),
            |_| "ready".to_owned(),
        )
    };
    let _ = writeln!(
        out,
        "  jar create bank: {} g carved stone crock bodies -> {} mL stationary water bank | {}",
        view::grams(STONE_WATER_BANK_BODY_MASS),
        view::milliliters(STONE_WATER_BANK_CAPACITY),
        status(WaterJarAction::CreateBank)
    );
    if let Ok(inventory) = project_player_inventory(registries, state) {
        let key = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
        for (index, container) in inventory.local_containers().iter().enumerate() {
            let source = container.stockpile();
            if state
                .inventory()
                .get_stockpile(source)
                .is_some_and(|record| !record.get_mass(key).is_zero())
            {
                let _ = writeln!(
                    out,
                    "  jar create bank from {} | {}",
                    index + 1,
                    status(WaterJarAction::CreateBankFrom(source))
                );
            }
        }
    }
}

fn append_bank_resize(
    registries: &Registries,
    state: &AppState,
    out: &mut String,
    index: usize,
    record: &FluidStoreRecord,
) {
    if !record.is_stone_water_jar() || state.logistics().carried_water_jar() == Some(record.id()) {
        return;
    }
    let status = |request| {
        validate_water_jar_action(registries, state, request).map_or_else(
            |error| jar_blocker(registries, error),
            |_| "ready".to_owned(),
        )
    };
    let _ = writeln!(
        out,
        "     jar extend {index} | add 1000 mL for 2400 g stone crock body | {}",
        status(WaterJarAction::Extend(record.id()))
    );
    if record.is_stone_water_bank() {
        let _ = writeln!(
            out,
            "     jar reduce {index} | remove 1000 mL capacity, recover 2400 g body | {}",
            status(WaterJarAction::Reduce(record.id()))
        );
    }
    if let Ok(inventory) = project_player_inventory(registries, state) {
        let key = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
        for (source_index, container) in inventory.local_containers().iter().enumerate() {
            if record.is_stone_water_bank() {
                let _ = writeln!(
                    out,
                    "     jar reduce {index} to {} | {}",
                    source_index + 1,
                    status(WaterJarAction::ReduceTo(record.id(), container.stockpile()))
                );
            }
            let source = container.stockpile();
            if state
                .inventory()
                .get_stockpile(source)
                .is_some_and(|pile| !pile.get_mass(key).is_zero())
            {
                let _ = writeln!(
                    out,
                    "     jar extend {index} from {} | {}",
                    source_index + 1,
                    status(WaterJarAction::ExtendFrom(record.id(), source))
                );
            }
        }
    }
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> String {
    let mut output = String::from(
        "Water logistics (jar create [stone|travel|bank|basin] [from CONTAINER] [take for portable jars]; jar extend N [from CONTAINER]; jar reduce N [to CONTAINER]; jar take N; jar drop; jar recover N [to CONTAINER]; jar collect N; jar stop-rain N; wait collect N ML|fill; water gate ID open|close; pour SOURCE DEST ML|fill; pour-down ROUTE ML|fill; scoop ROUTE ML|fill):\n",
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
    let inventory = project_player_inventory(registries, state).ok();
    let stone_body = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
    let _ = writeln!(
        output,
        "  jar create stone: {} g carved stone crock body -> empty {} mL jar | {}",
        view::grams(STONE_WATER_JAR_BODY_MASS),
        view::milliliters(WATER_JAR_CAPACITY),
        validate_water_jar_action(registries, state, WaterJarAction::CreateStone)
            .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned())
    );
    let containers = inventory.as_ref().map_or(&[][..], |p| p.local_containers());
    let travel_body = CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY);
    let _ = writeln!(
        output,
        "  jar create travel: {} g carved stone travel crock body -> empty {} mL jar | {}",
        view::grams(TRAVEL_WATER_JAR_BODY_MASS),
        view::milliliters(TRAVEL_WATER_JAR_CAPACITY),
        validate_water_jar_action(registries, state, WaterJarAction::CreateTravel)
            .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned())
    );
    append_rain_basin_construction(registries, state, &mut output);
    append_bank_construction(registries, state, &mut output);
    for (index, container) in containers.iter().enumerate() {
        let source = container.stockpile();
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(travel_body) >= TRAVEL_WATER_JAR_BODY_MASS)
        {
            let status = validate_water_jar_action(
                registries,
                state,
                WaterJarAction::CreateTravelFrom(source),
            )
            .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned());
            let _ = writeln!(output, "  jar create travel from {} | {status}", index + 1);
        }
        if state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(stone_body) >= STONE_WATER_JAR_BODY_MASS)
        {
            let status = validate_water_jar_action(
                registries,
                state,
                WaterJarAction::CreateStoneFrom(source),
            )
            .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned());
            let _ = writeln!(output, "  jar create stone from {} | {status}", index + 1);
        }
        let body = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
        if !state
            .inventory()
            .get_stockpile(source)
            .is_some_and(|record| record.get_mass(body) >= WATER_JAR_BODY_MASS)
        {
            continue;
        }
        let status =
            validate_water_jar_action(registries, state, WaterJarAction::CreateFrom(source))
                .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned());
        let _ = writeln!(output, "  jar create from {} | {status}", index + 1);
    }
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
        let collection =
            deep_hearth::fluid::player_water_collection_status(registries, state, record.id());
        let natural_basin = collection.is_some_and(|status| status.natural_basin);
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
            "  {}. {} | {} / {} mL | {contents} | fluid store #{}",
            index + 1,
            name(state, record, natural_basin),
            view::milliliters(record.stored_volume()),
            view::milliliters(record.capacity()),
            record.id().value(),
        );
        append_bank_resize(registries, state, &mut output, index + 1, record);
        if record.is_water_jar() {
            append_rain_status(registries, state, &mut output, index + 1, record);
            append_incoming_feeds(registries, state, &mut output, index + 1, record);
        } else if let Some(status) = collection.filter(|status| status.natural_basin) {
            append_incoming_feeds(registries, state, &mut output, index + 1, record);
            append_spring_status(&mut output, index + 1, status);
        }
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
            for (target, container) in containers.iter().enumerate() {
                let request = WaterJarAction::DismantleTo(record.id(), container.stockpile());
                let status = validate_water_jar_action(registries, state, request)
                    .map_or_else(|e| jar_blocker(registries, e), |_| "ready".to_owned());
                let _ = writeln!(
                    output,
                    "     jar recover {} to {} | {status}",
                    index + 1,
                    target + 1
                );
            }
        }
    }
    output.push_str("Build channels: 'recipes find gravity water channel'; assemble pumps: 'gear find water lift pump'.\n");
    append_channel_gates(registries, state, &mut output);
    append_channel_feeds(registries, state, &mut output);
    append_lift_pumps(registries, state, &mut output);
    append_downhill_routes(registries, state, &mut output);
    append_scoop_routes(registries, state, &mut output);
    output.push_str("Use 'fill' to pour up to available source and receiving capacity; ordinary temperature and load constraints still apply. Pour indices use this water catalog; drink indices use the drink catalog. Refresh after moving or changing custody.\n");
    output
}

fn append_spring_status(
    output: &mut String,
    index: usize,
    status: deep_hearth::fluid::PlayerWaterCollectionStatus,
) {
    use deep_hearth::fluid::SpringRecharge;
    let exposure = match status.natural_recharge {
        Some(SpringRecharge::OpenSky) => {
            "Open sky: weather can recharge the basin; no guaranteed inflow."
        }
        Some(SpringRecharge::CoveredWithSnow) => {
            "Covered basin: weather recharge blocked; retained snow may thaw."
        }
        _ => "Covered basin: weather recharge blocked; no retained snow.",
    };
    let _ = writeln!(output, "     {exposure}");
    if status.stored < status.capacity {
        if status.can_watch() {
            let _ = writeln!(
                output,
                "     wait collect {index} ML|fill | watch natural recharge or connected supply for at most an hour; no guaranteed inflow."
            );
        } else {
            output.push_str("     Collection watch unavailable: reopen the sky above the basin or connect a water supply.\n");
        }
    }
}

fn append_channel_gates(registries: &Registries, state: &AppState, output: &mut String) {
    use deep_hearth::structural::{
        available_player_local_structural_members, validate_channel_gate_change,
    };
    for member in available_player_local_structural_members(registries, state) {
        if !member.has_channel_gate() {
            continue;
        }
        let closed = member.channel_gate_closed();
        let status = validate_channel_gate_change(registries, state, member.id(), !closed)
            .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
        let _ = writeln!(
            output,
            "  Copper channel #{} gate {} | water gate {} {} | {status}",
            member.id().value(),
            if closed { "closed" } else { "open" },
            member.id().value(),
            if closed { "open" } else { "close" }
        );
    }
}

pub(super) fn gate(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    use deep_hearth::structural::{StructuralElementId, validate_channel_gate_change};
    let [id, position] = args else {
        return Err("usage: water gate ID open|close".to_owned());
    };
    let id = id
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("channel ID must be a positive integer")?;
    let closed = match *position {
        "open" => false,
        "close" => true,
        _ => return Err("usage: water gate ID open|close".to_owned()),
    };
    validate_channel_gate_change(registries, state, StructuralElementId::new(id), closed)
        .map_err(|e| e.to_string())?
        .commit(state)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Channel #{id} gate {}.\n{}",
        if closed { "closed" } else { "opened" },
        catalog(registries, state)
    ))
}

// Only the passive water-owner projection supplies these destination IDs.
fn receiver_kind(state: &AppState, id: deep_hearth::fluid::FluidStoreId) -> &'static str {
    if state
        .fluid()
        .get_store(id)
        .is_some_and(FluidStoreRecord::is_water_jar)
    {
        "ground jar"
    } else {
        "spring basin"
    }
}

fn append_lift_pumps(registries: &Registries, state: &AppState, output: &mut String) {
    for status in deep_hearth::fluid::player_water_lift_status(registries, state) {
        let _ = write!(
            output,
            "  Water lift pump #{} | {}",
            status.pump.value(),
            status.readiness
        );
        if let Some(flow) = status.flow {
            let _ = write!(
                output,
                " | #{} -> {} #{} via {} channel cells | {} mL/3.6 s | {} J from drive #{}",
                flow.source.value(),
                receiver_kind(state, flow.destination),
                flow.destination.value(),
                flow.channel_segments,
                view::milliliters(flow.volume),
                flow.spent.nanojoules() as f64 / 1e9,
                flow.drive.value()
            );
        }
        let _ = writeln!(output);
        super::power::append_clutch_control(registries, state, output, status.pump);
    }
}

fn append_channel_feeds(registries: &Registries, state: &AppState, output: &mut String) {
    for feed in player_gravity_channel_feeds(registries, state) {
        let Some(position) = state.logistics().fluid_store_position(feed.destination) else {
            continue;
        };
        let _ = writeln!(
            output,
            "  Automatic channel #{} -> {} #{} at ({},{},{}) | {} mL/3.6 s possible; close gate to stop",
            feed.source.value(),
            receiver_kind(state, feed.destination),
            feed.destination.value(),
            position.x(),
            position.y(),
            position.z(),
            view::milliliters(feed.volume)
        );
    }
}

fn append_rain_status(
    registries: &Registries,
    state: &AppState,
    output: &mut String,
    index: usize,
    record: &FluidStoreRecord,
) {
    let id = record.id();
    let enabled = state.fluid().collects_rain(id);
    let carried = state.logistics().carried_water_jar() == Some(id);
    let status = if !enabled {
        "disabled"
    } else if carried {
        "paused while carried"
    } else if state
        .logistics()
        .fluid_store_position(id)
        .is_some_and(|p| deep_hearth::world::has_open_sky(registries, state, p))
    {
        "enabled under open sky"
    } else {
        "paused under cover"
    };
    let _ = writeln!(output, "     rain collection: {status}");
    if status == "enabled under open sky" && record.stored_volume() < record.capacity() {
        append_rain_aperture(registries, state, record, output);
        let _ = writeln!(
            output,
            "     wait collect {index} ML|fill | watch for a target volume"
        );
    }
    if !carried {
        let (verb, request) = if enabled {
            ("stop-rain", WaterJarAction::StopRain(id))
        } else {
            ("collect", WaterJarAction::CollectRain(id))
        };
        let readiness = validate_water_jar_action(registries, state, request).map_or_else(
            |error| jar_blocker(registries, error),
            |_| "ready".to_owned(),
        );
        let _ = writeln!(output, "     jar {verb} {index} | {readiness}");
    }
}

/// Conditional bounds only: future weather and competing captures are unknown.
fn append_rain_aperture(
    registries: &Registries,
    state: &AppState,
    record: &FluidStoreRecord,
    output: &mut String,
) {
    use deep_hearth::world::{Precipitation, assess_player_weather};
    let remaining = record
        .capacity()
        .checked_sub(record.stored_volume())
        .unwrap();
    let rain = rain_collection_aperture_per_tick(record, Precipitation::Rain);
    let downpour = rain_collection_aperture_per_tick(record, Precipitation::Downpour);
    let fill_time = |rate: deep_hearth::core::quantity::Volume| {
        view::runway_label(Some(remaining.microliters().div_ceil(rate.microliters())))
    };
    let _ = writeln!(
        output,
        "     Aperture ceiling: {} mL/3.6 s in rain, {} mL/3.6 s in downpour. Filling this vessel needs at least about {} of continuous rain or {} of continuous downpour.",
        view::milliliters(rain),
        view::milliliters(downpour),
        fill_time(rain),
        fill_time(downpour),
    );
    if let Some(weather) = assess_player_weather(registries, state) {
        let current = rain_collection_aperture_per_tick(record, weather.precipitation());
        let _ = writeln!(
            output,
            "     Current weather: {} | up to {} mL/3.6 s. Changing weather, shared apertures and exact mixing may reduce capture; not a fill forecast.",
            weather.precipitation().name(),
            view::milliliters(current),
        );
    }
}

fn append_incoming_feeds(
    registries: &Registries,
    state: &AppState,
    output: &mut String,
    index: usize,
    record: &FluidStoreRecord,
) {
    let feeds = player_incoming_water_feeds(registries, state, record.id());
    for feed in &feeds {
        match feed {
            IncomingWaterFeed::Gravity(flow) => {
                let _ = writeln!(
                    output,
                    "     incoming channel from #{} | {} mL/3.6 s possible",
                    flow.source.value(),
                    view::milliliters(flow.volume)
                );
            }
            IncomingWaterFeed::Pump(flow) => {
                let _ = writeln!(
                    output,
                    "     incoming pump #{} from #{} | {} mL/3.6 s possible",
                    flow.pump.value(),
                    flow.source.value(),
                    view::milliliters(flow.volume)
                );
            }
        }
    }
    if !feeds.is_empty() {
        let _ = writeln!(
            output,
            "     wait collect {index} ML|fill | watch connected delivery"
        );
    }
}

/// Explicit target watch. Passive changes to the collecting water itself
/// are expected; real events, nearby threats and survival warnings still stop it.
pub(super) fn wait_collect(
    session: &mut super::Session,
    index: &str,
    target: &str,
) -> Result<String, String> {
    use super::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::simulation::PlayerDirectControlInput;
    let local = session
        .state
        .available_local_fluid_stores()
        .collect::<Vec<_>>();
    let record = local[parse_index(index, local.len())? - 1];
    let id = record.id();
    let target = if target == "fill" {
        record.capacity()
    } else {
        parse_decimal_ml(target, "collection target")?
    };
    let status =
        deep_hearth::fluid::player_water_collection_status(&session.registries, &session.state, id)
            .ok_or("select a local natural spring basin or ground water jar from 'water'")?;
    let label = if status.natural_basin {
        "Natural spring basin"
    } else if status.exposed_rain {
        "Rain collector"
    } else {
        "Receiving jar"
    };
    if target.is_zero() || target > record.capacity() {
        return Err(
            "collection target must be positive and within the selected store's capacity"
                .to_owned(),
        );
    }
    if record.stored_volume() >= target {
        return Ok(format!("{label} already meets the target.\n"));
    }
    if !status.can_watch() {
        if status.natural_basin {
            return Err("Covered spring has no retained snow or feasible connected supply; reopen its sky or connect water.".to_owned());
        }
        return Err(
            "jar needs enabled rain collection under open sky or a feasible connected water supply"
                .to_owned(),
        );
    }
    let mode = TimedWaitMode::WaterCollection(id, target);
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err("finish active or queued work before a water collection watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before a water collection watch".to_owned());
    }
    let starting_volume = record.stored_volume();
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        super::activity::COMPLETION_WAIT_LIMIT,
        false,
        mode,
    )?;
    let mut output = report.output;
    if let Some(record) = session.state.fluid().get_store(id) {
        let final_volume = record.stored_volume();
        let status = if final_volume >= target {
            "target reached"
        } else {
            "target not reached"
        };
        let _ = writeln!(
            output,
            "{label}: {} / {} mL ({status}). Started at {} mL.",
            view::milliliters(final_volume),
            view::milliliters(target),
            view::milliliters(starting_volume)
        );
        if final_volume < target {
            let explanation = if report.stop == TimedStop::HorizonReached {
                "Collection watch reached its one-hour limit."
            } else {
                "Collection watch interrupted before the target."
            };
            let _ = writeln!(
                output,
                "{explanation} Reassess water, fuel and survival before repeating."
            );
        }
    } else {
        output.push_str(
            "Collection watch interrupted: the selected water store is no longer available.\n",
        );
    }
    Ok(output)
}

fn downhill_routes(registries: &Registries, state: &AppState) -> Vec<PlayerFluidRoute> {
    player_fluid_transfer_routes(registries, state)
        .unwrap_or_default()
        .into_iter()
        .filter(|route| {
            matches!(
                route.route(),
                PlayerFluidTransferRoute::OneVoxelDown
                    | PlayerFluidTransferRoute::AdjacentTerraceDown
                    | PlayerFluidTransferRoute::ChannelDown
            )
        })
        .collect()
}

fn append_downhill_routes(registries: &Registries, state: &AppState, output: &mut String) {
    for (index, route) in downhill_routes(registries, state).into_iter().enumerate() {
        let Some(source) = state.fluid().get_store(route.source()) else {
            continue;
        };
        let Some(dest) = state.fluid().get_store(route.destination()) else {
            continue;
        };
        let Some(pos) = state.logistics().fluid_store_position(route.destination()) else {
            continue;
        };
        let kind = if dest.is_rain_basin() {
            "stationary stone rain basin"
        } else if dest.is_stone_water_bank() {
            "stationary stone water bank"
        } else if dest.is_travel_water_jar() {
            "ground stone travel jar"
        } else if dest.is_stone_water_jar() {
            "ground stone water jar"
        } else if dest.is_water_jar() {
            "ground ceramic water jar"
        } else {
            "fluid source"
        };
        let status = route.validate(registries, state, None).map_or_else(
            |error| error.to_string(),
            |plan| format!("{} mL ready", view::milliliters(plan.volume())),
        );
        let via = if route.route() == PlayerFluidTransferRoute::ChannelDown {
            " via copper channel"
        } else {
            ""
        };
        let _ = writeln!(
            output,
            "  Down {}. {} -> lower {} at ({},{},{}){via} | {} / {} mL | {status}",
            index + 1,
            name(state, source, is_local_basin(registries, state, source)),
            kind,
            pos.x(),
            pos.y(),
            pos.z(),
            view::milliliters(dest.stored_volume()),
            view::milliliters(dest.capacity()),
        );
    }
}

fn scoop_routes(registries: &Registries, state: &AppState) -> Vec<PlayerFluidRoute> {
    player_fluid_transfer_routes(registries, state)
        .unwrap_or_default()
        .into_iter()
        .filter(|route| route.route() == PlayerFluidTransferRoute::AdjacentTerraceScoop)
        .collect()
}

fn append_scoop_routes(registries: &Registries, state: &AppState, output: &mut String) {
    for (index, route) in scoop_routes(registries, state).into_iter().enumerate() {
        let Some(source) = state.fluid().get_store(route.source()) else {
            continue;
        };
        let Some(pos) = state.logistics().fluid_store_position(source.id()) else {
            continue;
        };
        let status = route.validate(registries, state, None).map_or_else(
            |error| error.to_string(),
            |plan| format!("{} mL ready", view::milliliters(plan.volume())),
        );
        let _ = writeln!(
            output,
            "  Scoop {}. lower natural spring at ({},{},{}) -> {} | {} mL available | {status}",
            index + 1,
            pos.x(),
            pos.y(),
            pos.z(),
            state
                .fluid()
                .get_store(route.destination())
                .map_or("carried water jar", |jar| name(state, jar, false)),
            view::milliliters(source.stored_volume()),
        );
    }
}

pub(super) fn terrace_transfer(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
    scoop: bool,
) -> Result<String, String> {
    let routes = if scoop {
        scoop_routes(registries, state)
    } else {
        downhill_routes(registries, state)
    };
    let route = routes[parse_index(args[0], routes.len())? - 1];
    let requested = if args[1] == "fill" {
        None
    } else {
        Some(parse_decimal_ml(args[1], "pour volume")?)
    };
    let plan = route
        .validate(registries, state, requested)
        .map_err(|e| e.to_string())?;
    let volume = plan.volume();
    let _ = plan.commit(state).map_err(|e| e.to_string())?;
    Ok(format!(
        "{} {} mL {}.\n{}",
        if scoop { "Scooped" } else { "Poured" },
        view::milliliters(volume),
        if scoop {
            "from lower spring"
        } else {
            "downhill"
        },
        catalog(registries, state)
    ))
}

pub(super) fn jar(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (args, take_now) = match args.split_last() {
        Some((&"take", prefix)) if prefix.first() == Some(&"create") => (prefix, true),
        _ => (args, false),
    };
    let request = match args {
        ["create"] => WaterJarAction::Create,
        ["create", "stone"] => WaterJarAction::CreateStone,
        ["create", "travel"] => WaterJarAction::CreateTravel,
        ["create", "bank"] => WaterJarAction::CreateBank,
        ["create", "basin"] => WaterJarAction::CreateRainBasin,
        ["create", "basin", "from", source] => {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::CreateRainBasinFrom(storage::destination(&inventory, source)?)
        }
        ["create", "bank", "from", source] => {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::CreateBankFrom(storage::destination(&inventory, source)?)
        }
        ["create", "travel", "from", source] => {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::CreateTravelFrom(storage::destination(&inventory, source)?)
        }
        ["create", "stone", "from", source] => {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::CreateStoneFrom(storage::destination(&inventory, source)?)
        }
        ["create", "from", source] => {
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::CreateFrom(storage::destination(&inventory, source)?)
        }
        ["extend", index, "from", source] => {
            let local = state.available_local_fluid_stores().collect::<Vec<_>>();
            let id = local[parse_index(index, local.len())? - 1].id();
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            WaterJarAction::ExtendFrom(id, storage::destination(&inventory, source)?)
        }
        [verb @ ("recover" | "reduce"), index, "to", target] => {
            let local = state.available_local_fluid_stores().collect::<Vec<_>>();
            let id = local[parse_index(index, local.len())? - 1].id();
            let inventory =
                project_player_inventory(registries, state).map_err(|e| e.to_string())?;
            let destination = storage::destination(&inventory, target)?;
            if *verb == "reduce" {
                WaterJarAction::ReduceTo(id, destination)
            } else {
                WaterJarAction::DismantleTo(id, destination)
            }
        }
        ["drop"] => WaterJarAction::Drop,
        [
            verb @ ("take" | "recover" | "extend" | "reduce" | "collect" | "stop-rain"),
            index,
        ] => {
            let local = state.available_local_fluid_stores().collect::<Vec<_>>();
            let id = local[parse_index(index, local.len())? - 1].id();
            match *verb {
                "take" => WaterJarAction::Pickup(id),
                "recover" => WaterJarAction::Dismantle(id),
                "extend" => WaterJarAction::Extend(id),
                "reduce" => WaterJarAction::Reduce(id),
                "collect" => WaterJarAction::CollectRain(id),
                _ => WaterJarAction::StopRain(id),
            }
        }
        _ => {
            return Err(
                "usage: jar create [stone|travel|bank|basin] [from CONTAINER] [take for portable jars]|extend N [from CONTAINER]|reduce N [to CONTAINER]|take N|drop|recover N [to CONTAINER]|collect N|stop-rain N"
                    .to_owned(),
            );
        }
    };
    if take_now
        && !matches!(
            request,
            WaterJarAction::Create
                | WaterJarAction::CreateFrom(_)
                | WaterJarAction::CreateStone
                | WaterJarAction::CreateStoneFrom(_)
                | WaterJarAction::CreateTravel
                | WaterJarAction::CreateTravelFrom(_)
        )
    {
        return Err("Only portable jars support 'create ... take'.".to_owned());
    }
    let selected = match request {
        WaterJarAction::Dismantle(id) | WaterJarAction::DismantleTo(id, _) => {
            state.fluid().get_store(id)
        }
        _ => None,
    };
    let recovered_basin = selected.is_some_and(FluidStoreRecord::is_rain_basin);
    let recovered_travel = selected.is_some_and(FluidStoreRecord::is_travel_water_jar);
    let recovered_stone = selected.is_some_and(FluidStoreRecord::is_stone_water_jar);
    let recovered_mass = selected.and_then(FluidStoreRecord::jar_body_mass);
    let id = validate_water_jar_action(registries, state, request)
        .map_err(|error| jar_blocker(registries, error))?
        .commit(state)
        .map_err(|e| e.to_string())?;
    let result = match request {
        WaterJarAction::Create | WaterJarAction::CreateFrom(_) => {
            "Created empty ceramic water jar on the ground".to_owned()
        }
        WaterJarAction::CreateStone | WaterJarAction::CreateStoneFrom(_) => {
            "Created empty stone water jar on the ground".to_owned()
        }
        WaterJarAction::CreateTravel | WaterJarAction::CreateTravelFrom(_) => {
            "Created empty stone travel water jar on the ground".to_owned()
        }
        WaterJarAction::CreateRainBasin | WaterJarAction::CreateRainBasinFrom(_) => {
            "Created empty stationary 4 L stone rain basin".to_owned()
        }
        WaterJarAction::CreateBank | WaterJarAction::CreateBankFrom(_) => {
            "Created empty stationary 10 L stone water bank".to_owned()
        }
        WaterJarAction::Extend(_) | WaterJarAction::ExtendFrom(_, _) => format!(
            "Extended stationary stone water bank to {} mL capacity",
            view::milliliters(
                state
                    .fluid()
                    .get_store(id)
                    .expect("extended vessel")
                    .capacity()
            ),
        ),
        WaterJarAction::Reduce(_) | WaterJarAction::ReduceTo(_, _) => format!(
            "Reduced stone vessel to {} mL capacity; recovered 2400 g carved stone provisions crock body",
            view::milliliters(
                state
                    .fluid()
                    .get_store(id)
                    .expect("reduced vessel")
                    .capacity()
            ),
        ),
        WaterJarAction::Pickup(_) => format!(
            "Took {} water jar ({} g full-load pack reservation)",
            if state.fluid().get_store(id).unwrap().is_travel_water_jar() {
                "stone travel"
            } else if state.fluid().get_store(id).unwrap().is_stone_water_jar() {
                "stone"
            } else {
                "ceramic"
            },
            view::grams(
                state
                    .fluid()
                    .get_store(id)
                    .unwrap()
                    .jar_reserved_mass()
                    .unwrap()
            )
        ),
        WaterJarAction::Drop => format!(
            "Placed {} water jar on the ground",
            if state.fluid().get_store(id).unwrap().is_travel_water_jar() {
                "stone travel"
            } else if state.fluid().get_store(id).unwrap().is_stone_water_jar() {
                "stone"
            } else {
                "ceramic"
            }
        ),
        WaterJarAction::CollectRain(_) => {
            "Enabled rain collection; leave the jar under open sky".to_owned()
        }
        WaterJarAction::StopRain(_) => "Stopped rain collection".to_owned(),
        WaterJarAction::Dismantle(_) | WaterJarAction::DismantleTo(_, _) => format!(
            "Recovered {} g {}",
            view::grams(recovered_mass.expect("validated vessel body")),
            if recovered_basin {
                "carved stone rain basin body"
            } else if recovered_travel {
                "carved stone travel crock body"
            } else if recovered_stone {
                "carved stone provisions crock body"
            } else {
                jar_body_name(registries)
            }
        ),
    };
    let result = if take_now {
        match validate_water_jar_action(registries, state, WaterJarAction::Pickup(id))
            .map_err(|error| jar_blocker(registries, error))
            .and_then(|plan| plan.commit(state).map_err(|error| error.to_string()))
        {
            Ok(_) => format!("{result}; picked up the newly created jar"),
            Err(error) => format!(
                "{result}; pickup blocked: {error}. The jar remains on the ground; inspect 'water' before retrying"
            ),
        }
    } else {
        result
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
    .map_err(|e| local_pour_blocker(registries, state, &local, args, e))?;
    let volume = validated.volume();
    let _ = validated.commit(state).map_err(|e| e.to_string())?;
    Ok(format!(
        "Poured {} mL.\n{}",
        view::milliliters(volume),
        catalog(registries, state)
    ))
}

fn local_pour_blocker(
    registries: &Registries,
    state: &AppState,
    local: &[&FluidStoreRecord],
    args: &[&str],
    error: FluidTransferError,
) -> String {
    let mut message = error.to_string();
    let FluidTransferError::UnrepresentableEquilibriumTemperature {
        combined_volume, ..
    } = error
    else {
        return message;
    };
    let from = parse_index(args[0], local.len()).expect("resolved source");
    let to = parse_index(args[1], local.len()).expect("resolved destination");
    let source = local[from - 1];
    let destination = local[to - 1];
    let requested = combined_volume
        .checked_sub(destination.stored_volume())
        .expect("validated combined volume");
    if let Some(volume) = deep_hearth::fluid::suggest_exact_local_pour(
        registries,
        state,
        source.id(),
        destination.id(),
        requested,
    ) {
        let _ = write!(
            message,
            ". Exact alternative: 'pour {from} {to} {}' (smaller quantity; no heat rounding)",
            view::milliliters(volume)
        );
    } else {
        message.push_str(". No admitted exact alternative found within one litre of the requested amount. Empty the receiving vessel through ordinary use, or inspect water again after temperatures change");
        if let Some(volume) = deep_hearth::fluid::suggest_exact_local_pour(
            registries,
            state,
            destination.id(),
            source.id(),
            destination.stored_volume(),
        ) {
            let _ = write!(
                message,
                "; reverse transfer is possible: 'pour {to} {from} {}' (moves water in the opposite direction)",
                view::milliliters(volume)
            );
        }
    }
    message
}
