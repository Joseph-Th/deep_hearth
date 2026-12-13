//! Bounded player-directed pack shuttles. No remote custody or pathfinding.

use super::{
    Session,
    command::{parse_index, parse_voxel},
    gathering::GatherBatchProgress,
    geology::{MiningOrder, resolve_mining_order},
    quantity::{parse_decimal_grams, parse_decimal_ml},
    stepping::{QuarryOrder, TimedStop, TimedWaitMode, TrekAttention, TrekTerrain},
    storage, view,
};
use deep_hearth::content::FLUID_WATER;
use deep_hearth::core::quantity::{Mass, Volume};
use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
use deep_hearth::fluid::{FluidStoreId, validate_transfer_fluid_between_local_stores};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId, project_material_stacks};
use deep_hearth::logistics::{
    HorizontalControlInput, PlayerControlInput, player_body_is_grounded, project_player_inventory,
    validate_drop_stack_to_ground, validate_pickup_stack_from_ground,
};
use deep_hearth::material::{CommodityKey, MaterialComposition};
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::spatial::{HorizontalVelocity, VerticalVelocity};
use deep_hearth::surface::{
    PlayerSurfaceGatheringOption, assess_affordable_player_gathering_mass,
    player_surface_gathering_options,
};
use std::fmt::Write as _;

const MAX_TRIPS: usize = 8;
const MAX_SOURCE_BATCHES_PER_LOAD: usize = 32;

fn transfer(
    session: &mut Session,
    stack: &MaterialStackProjection,
    to: StockpileId,
    mass: Mass,
) -> Result<(), String> {
    let pack = session
        .state
        .logistics()
        .player()
        .ok_or("no player admitted")?
        .carried_stockpile();
    let plan = if to == pack {
        validate_pickup_stack_from_ground(
            &session.registries,
            &session.state,
            stack.stockpile(),
            stack,
            mass,
        )
    } else {
        validate_drop_stack_to_ground(&session.registries, &session.state, to, stack, mass)
    };
    plan.map_err(|e| e.to_string())?
        .commit(&mut session.state)
        .map_err(|e| e.to_string())
}

fn load_stack(
    session: &Session,
    pack: StockpileId,
    commodity: CommodityKey,
    composition: Option<&MaterialComposition>,
    mass: Mass,
) -> Result<MaterialStackProjection, String> {
    let mut matching = project_material_stacks(&session.registries, &session.state, pack)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|stack| stack.commodity() == commodity);
    let stack = matching
        .next()
        .ok_or("loaded cohort is no longer in the pack")?;
    if matching.next().is_some()
        || stack.mass() != mass
        || composition.is_some_and(|expected| stack.composition() != expected)
    {
        return Err("loaded cohort changed or split; inspect the pack".to_owned());
    }
    Ok(stack)
}

fn reverse_route(path: &[PlayerControlInput]) -> Vec<PlayerControlInput> {
    path.iter()
        .rev()
        .map(|input| {
            let h = input.horizontal();
            PlayerControlInput::new(
                HorizontalControlInput::new(-h.x_ppm(), -h.z_ppm())
                    .expect("reversed cardinal movement"),
            )
        })
        .collect()
}

enum ShuttleSource {
    Stored(MaterialStackProjection),
    Gather(PlayerSurfaceGatheringOption),
    Mine { order: MiningOrder, exhausted: bool },
    Quarry { order: QuarryOrder, exhausted: bool },
}

impl ShuttleSource {
    fn commodity(&self) -> CommodityKey {
        match self {
            Self::Stored(stack) => stack.commodity(),
            Self::Gather(option) => option.commodity(),
            Self::Mine { order, .. } => order.haul_ore_hint(),
            Self::Quarry { order, .. } => order.commodity(),
        }
    }

    fn initial_mass(&self) -> Option<Mass> {
        match self {
            Self::Stored(stack) => Some(stack.mass()),
            Self::Gather(option) => Some(option.source_mass()),
            Self::Mine { .. } => None,
            Self::Quarry { order, .. } => Some(order.source_mass()),
        }
    }

    fn exhausted(&self) -> bool {
        matches!(
            self,
            Self::Mine {
                exhausted: true,
                ..
            } | Self::Quarry {
                exhausted: true,
                ..
            }
        )
    }

    fn load(
        &mut self,
        session: &mut Session,
        pack: StockpileId,
        limit: Mass,
        trip: usize,
        out: &mut String,
    ) -> Result<MaterialStackProjection, String> {
        let carried = match self {
            Self::Stored(stack) => {
                transfer(session, stack, pack, limit)?;
                load_stack(
                    session,
                    pack,
                    stack.commodity(),
                    Some(stack.composition()),
                    limit,
                )?
            }
            Self::Gather(original) => gather_load(session, pack, *original, limit, out)?,
            Self::Mine { order, exhausted } => {
                let (carried, short) = mining_load(session, pack, order, limit, out)?;
                *exhausted = short;
                carried
            }
            Self::Quarry { order, exhausted } => {
                let (mass, cleared) = order.load(
                    session,
                    pack,
                    limit,
                    MAX_SOURCE_BATCHES_PER_LOAD as u64,
                    out,
                )?;
                *exhausted = cleared;
                load_stack(
                    session,
                    pack,
                    order.commodity(),
                    Some(order.composition()),
                    mass,
                )?
            }
        };
        let _ = writeln!(
            out,
            "Loaded {} g for trip {trip}.",
            view::grams(carried.mass())
        );
        Ok(carried)
    }

    fn after_return(&mut self, session: &Session, mass: Mass) -> Result<(), String> {
        if let Self::Stored(stack) = self {
            *stack = stack
                .remainder_after_consumption(&session.registries, &session.state, mass)
                .map_err(|e| format!("source cohort changed: {e}"))?
                .ok_or("source exhausted")?;
        }
        Ok(())
    }
}

/// Fill one pack load with bounded, individually admitted gathering batches.
/// Keep the original source and reject unexpected changes to the loaded cohort.
fn gather_load(
    session: &mut Session,
    pack: StockpileId,
    original: PlayerSurfaceGatheringOption,
    limit: Mass,
    out: &mut String,
) -> Result<MaterialStackProjection, String> {
    let mut collected = Mass::ZERO;
    let mut loaded: Option<MaterialStackProjection> = None;
    for _ in 0..MAX_SOURCE_BATCHES_PER_LOAD {
        let remaining = limit.checked_sub(collected).expect("bounded gather load");
        if remaining.is_zero() {
            break;
        }
        let Some((mass, composition)) = gather_batch(session, original, remaining, out)? else {
            break;
        };
        if loaded
            .as_ref()
            .is_some_and(|stack| stack.composition() != &composition)
        {
            return Err("source composition changed during loading; inspect the pack".to_owned());
        }
        collected = collected.checked_add(mass).expect("bounded gather load");
        loaded = Some(load_stack(
            session,
            pack,
            original.commodity(),
            Some(&composition),
            collected,
        )?);
    }
    let carried = loaded.ok_or("original source has no affordable positive batch")?;
    if collected < limit {
        let _ = writeln!(
            out,
            "Loading ended at {} of {} g (source, capacity, exertion or batch bound).",
            view::grams(collected),
            view::grams(limit)
        );
    }
    Ok(carried)
}

fn gather_batch(
    session: &mut Session,
    original: PlayerSurfaceGatheringOption,
    limit: Mass,
    out: &mut String,
) -> Result<Option<(Mass, MaterialComposition)>, String> {
    let Some(option) = original
        .refresh(&session.registries, &session.state)
        .map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let requested = limit.min(option.maximum_mass_at(&session.state));
    if requested.is_zero() {
        return Ok(None);
    }
    let mass = assess_affordable_player_gathering_mass(
        &session.registries,
        &session.state,
        option,
        requested,
    )
    .map_err(|e| e.to_string())?;
    if mass.is_zero() {
        return Ok(None);
    }
    let composition = session
        .state
        .available_surface_resources()
        .find(|resource| resource.id() == option.resource())
        .ok_or("original gathering source unavailable")?
        .composition()
        .clone();
    match session.complete_gathering_batch(option, mass, out)? {
        GatherBatchProgress::Completed => Ok(Some((mass, composition))),
        GatherBatchProgress::Interrupted { .. } => {
            Err("gathering interrupted; inspect active work and pack before continuing".to_owned())
        }
        GatherBatchProgress::Rejected => Err("gathering admission rejected".to_owned()),
    }
}

/// Mining uses the original evidence-bound target and exact tool on every
/// trip. No reserve is read: only the completed output receipt funds cargo.
fn mining_load(
    session: &mut Session,
    pack: StockpileId,
    order: &MiningOrder,
    limit: Mass,
    out: &mut String,
) -> Result<(MaterialStackProjection, bool), String> {
    align_mining_load(session, out)?;
    let commodity = order.haul_ore_hint();
    let mut collected = Mass::ZERO;
    let mut loaded: Option<MaterialStackProjection> = None;
    let mut short = false;
    for _ in 0..MAX_SOURCE_BATCHES_PER_LOAD {
        let remaining = limit.checked_sub(collected).expect("bounded mining load");
        if remaining.is_zero() {
            break;
        }
        let requested = order.haul_batch_mass(remaining);
        let (actual_commodity, mass) = order.start_haul_batch(session, requested, out)?;
        if actual_commodity != commodity || mass.is_zero() || mass > requested {
            return Err("mining output differs from selected ore; inspect the pack".to_owned());
        }
        collected = collected.checked_add(mass).expect("bounded mining load");
        loaded = Some(load_stack(
            session,
            pack,
            commodity,
            loaded.as_ref().map(|stack| stack.composition()),
            collected,
        )?);
        if mass < requested {
            short = true;
            break;
        }
    }
    let carried = loaded.ok_or("mining produced no positive load")?;
    if collected < limit {
        let _ = writeln!(
            out,
            "Mining load ended at {} of {} g (short extraction or batch bound).",
            view::grams(collected),
            view::grams(limit)
        );
    }
    Ok((carried, short))
}

fn align_mining_load(session: &mut Session, out: &mut String) -> Result<(), String> {
    let remainder = session.state.control_tick().value() % CONTROL_TICKS_PER_SIMULATION_TICK;
    if remainder == 0 {
        return Ok(());
    }
    let position = session.player_position()?;
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        CONTROL_TICKS_PER_SIMULATION_TICK - remainder,
        false,
        TimedWaitMode::Work,
    )?;
    if report.stop != TimedStop::HorizonReached || session.player_position()? != position {
        out.push_str(&report.output);
        return Err("mining alignment interrupted; requested work was not started".to_owned());
    }
    out.push_str(&report.output[..report.summary_start]);
    let _ = writeln!(
        out,
        "Aligned mining to the next work boundary ({} control ticks).",
        CONTROL_TICKS_PER_SIMULATION_TICK - remainder
    );
    Ok(())
}

struct Shuttle {
    source: ShuttleSource,
    destination: StockpileId,
    pack: StockpileId,
    total: Mass,
    load: Mass,
    path: Vec<PlayerControlInput>,
    terrain: TrekTerrain,
}

impl Shuttle {
    fn deliver(
        &self,
        session: &mut Session,
        carried: &MaterialStackProjection,
        out: &mut String,
    ) -> Result<(), String> {
        let mass = carried.mass();
        let travel = session.trek_path_report(
            self.path.iter().copied(),
            TrekAttention::Steady,
            self.terrain,
        )?;
        out.push_str(&travel.output);
        if !travel.arrived {
            return Err(
                "outbound travel interrupted; undelivered cargo stays in the pack".to_owned(),
            );
        }
        let inventory = project_player_inventory(&session.registries, &session.state)
            .map_err(|e| e.to_string())?;
        if !inventory
            .local_containers()
            .iter()
            .any(|pile| pile.stockpile() == self.destination)
        {
            return Err(
                "destination stockpile is not at the route endpoint; cargo stays in the pack"
                    .to_owned(),
            );
        }
        // Refuse to substitute a merged or changed pack cohort after any inventory
        // mutation during movement. Time-only aging is reobserved by inventory.
        let carried = carried
            .refreshed(&session.registries, &session.state)
            .map_err(|e| format!("cargo changed during travel: {e}; inspect the pack"))?;
        transfer(session, &carried, self.destination, mass)
            .map_err(|e| format!("destination refused the load: {e}; cargo stays in the pack"))
    }

    fn run(mut self, session: &mut Session) -> Result<String, String> {
        let origin = session.player_position()?;
        let reverse = reverse_route(&self.path);
        let mut delivered = Mass::ZERO;
        let mut trips = 0;
        let mut out = String::new();
        let result = (|| -> Result<(), String> {
            while delivered < self.total && trips < MAX_TRIPS {
                let available = session
                    .state
                    .inventory()
                    .get_stockpile(self.pack)
                    .expect("admitted pack")
                    .available_capacity();
                let mass = self
                    .total
                    .checked_sub(delivered)
                    .expect("bounded delivery")
                    .min(self.load)
                    .min(available);
                if mass.is_zero() {
                    return Err("pack has no unreserved capacity".to_owned());
                }
                if !session
                    .state
                    .inventory()
                    .get_stockpile(self.pack)
                    .expect("admitted pack")
                    .get_mass(self.source.commodity())
                    .is_zero()
                {
                    return Err(
                        "pack already contains the selected commodity; separate it before hauling"
                            .to_owned(),
                    );
                }
                let carried = self
                    .source
                    .load(session, self.pack, mass, trips + 1, &mut out)?;
                let mass = carried.mass();
                self.deliver(session, &carried, &mut out)?;
                delivered = delivered.checked_add(mass).expect("bounded delivery");
                trips += 1;
                let _ = writeln!(
                    out,
                    "Delivered {} g to stockpile #{}.",
                    view::grams(mass),
                    self.destination.value()
                );
                if delivered == self.total || trips == MAX_TRIPS || self.source.exhausted() {
                    break;
                }
                let travel = session.trek_path_report(
                    reverse.iter().copied(),
                    TrekAttention::Steady,
                    self.terrain,
                )?;
                out.push_str(&travel.output);
                if !travel.arrived || session.player_position()? != origin {
                    return Err("return route interrupted or ended away from the source".to_owned());
                }
                self.source.after_return(session, mass)?;
            }
            Ok(())
        })();
        if let Err(reason) = result {
            if out.is_empty() {
                return Err(reason);
            }
            let _ = writeln!(out, "Haul stopped: {reason}.");
        } else if delivered < self.total && self.source.exhausted() {
            out.push_str("Haul stopped after a short extraction or source clearance; the delivered partial load remains at the destination.\n");
        } else if delivered < self.total {
            out.push_str(
                "Haul stopped at its eight-trip limit; inspect custody before another command.\n",
            );
        }
        let _ = writeln!(
            out,
            "Haul: {} of {} g delivered in {} completed trips.",
            view::grams(delivered),
            view::grams(self.total),
            trips
        );
        Ok(out)
    }
}

struct WaterShuttle {
    source: FluidStoreId,
    jar: FluidStoreId,
    destination: FluidStoreId,
    total: Volume,
    load: Volume,
    path: Vec<PlayerControlInput>,
    terrain: TrekTerrain,
}

fn local_volume(session: &Session, store: FluidStoreId) -> Result<Volume, String> {
    session
        .state
        .available_local_fluid_stores()
        .find(|record| record.id() == store)
        .map(|record| record.stored_volume())
        .ok_or_else(|| format!("fluid store #{} is not local", store.value()))
}

fn transfer_water(
    session: &mut Session,
    source: FluidStoreId,
    destination: FluidStoreId,
    volume: Volume,
) -> Result<(), String> {
    let _ = validate_transfer_fluid_between_local_stores(
        &session.registries,
        &session.state,
        source,
        destination,
        volume,
    )
    .map_err(|e| e.to_string())?
    .commit(&mut session.state)
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl WaterShuttle {
    fn load(&self, session: &mut Session, remaining: Volume) -> Result<Volume, String> {
        if session.state.logistics().carried_water_jar() != Some(self.jar)
            || !local_volume(session, self.jar)?.is_zero()
        {
            return Err("the original carried jar must be empty before loading".to_owned());
        }
        let source = session
            .state
            .available_local_fluid_stores()
            .find(|record| record.id() == self.source)
            .ok_or("original water source is no longer local")?;
        if !source
            .contents()
            .is_some_and(|contents| contents.fluid() == FLUID_WATER)
        {
            return Err("original water source is empty or no longer contains water".to_owned());
        }
        let volume = remaining.min(self.load).min(source.stored_volume());
        transfer_water(session, self.source, self.jar, volume)?;
        Ok(volume)
    }

    fn deliver(
        &self,
        session: &mut Session,
        volume: Volume,
        out: &mut String,
    ) -> Result<(), String> {
        let travel = session.trek_path_report(
            self.path.iter().copied(),
            TrekAttention::Steady,
            self.terrain,
        )?;
        out.push_str(&travel.output);
        if !travel.arrived {
            return Err(
                "outbound travel interrupted; undelivered water stays in the jar".to_owned(),
            );
        }
        if session.state.logistics().carried_water_jar() != Some(self.jar)
            || local_volume(session, self.jar)? != volume
        {
            return Err("carried water changed during travel; inspect the jar".to_owned());
        }
        local_volume(session, self.destination)?;
        transfer_water(session, self.jar, self.destination, volume)
            .map_err(|e| format!("receiver refused the load: {e}; water stays in the jar"))
    }

    fn run(self, session: &mut Session) -> Result<String, String> {
        let origin = session.player_position()?;
        let reverse = reverse_route(&self.path);
        let mut delivered = Volume::ZERO;
        let mut trips = 0;
        let mut out = String::new();
        let result = (|| -> Result<(), String> {
            while delivered < self.total && trips < MAX_TRIPS {
                let remaining = self
                    .total
                    .checked_sub(delivered)
                    .expect("bounded water delivery");
                let volume = self.load(session, remaining)?;
                let _ = writeln!(
                    out,
                    "Loaded {} mL for trip {}.",
                    view::milliliters(volume),
                    trips + 1
                );
                self.deliver(session, volume, &mut out)?;
                delivered = delivered
                    .checked_add(volume)
                    .expect("bounded water delivery");
                trips += 1;
                let _ = writeln!(
                    out,
                    "Delivered {} mL to fluid store #{}.",
                    view::milliliters(volume),
                    self.destination.value()
                );
                if delivered == self.total || trips == MAX_TRIPS {
                    break;
                }
                let travel = session.trek_path_report(
                    reverse.iter().copied(),
                    TrekAttention::Steady,
                    self.terrain,
                )?;
                out.push_str(&travel.output);
                if !travel.arrived || session.player_position()? != origin {
                    return Err("return route interrupted or ended away from the source".to_owned());
                }
            }
            Ok(())
        })();
        if let Err(reason) = result {
            if out.is_empty() {
                return Err(reason);
            }
            let _ = writeln!(out, "Water haul stopped: {reason}.");
        } else if delivered < self.total {
            out.push_str("Water haul stopped at its eight-trip limit.\n");
        }
        let _ = writeln!(
            out,
            "Water haul: {} of {} mL delivered in {} completed trips.",
            view::milliliters(delivered),
            view::milliliters(self.total),
            trips
        );
        Ok(out)
    }
}

fn execute_water(
    session: &mut Session,
    args: &[&str],
    path: Vec<PlayerControlInput>,
    terrain: TrekTerrain,
) -> Result<String, String> {
    let [choice, total, load, "to", target] = args else {
        return Err(
            "usage: haul water N TOTAL_ML LOAD_ML to FLUID_ID via DIRECTION CELLS ... [rugged]"
                .to_owned(),
        );
    };
    validate_shuttle_start(session)?;
    let total = parse_decimal_ml(total, "total water haul")?;
    let load = parse_decimal_ml(load, "water load limit")?;
    if total.is_zero() || load.is_zero() {
        return Err("water haul volumes must be positive".to_owned());
    }
    let destination = target
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .map(FluidStoreId::new)
        .ok_or("destination requires a positive fluid store ID from water")?;
    let local = session
        .state
        .available_local_fluid_stores()
        .collect::<Vec<_>>();
    let source = local[parse_index(choice, local.len())? - 1].id();
    let jar = session
        .state
        .logistics()
        .carried_water_jar()
        .ok_or("water hauling requires a carried jar")?;
    let vessel = local
        .iter()
        .find(|record| record.id() == jar)
        .ok_or("carried jar is unavailable")?;
    if source == jar || destination == jar || source == destination {
        return Err(
            "water hauling requires distinct source, carried jar and stationary destination"
                .to_owned(),
        );
    }
    if !vessel.stored_volume().is_zero() {
        return Err("empty the carried jar before water hauling".to_owned());
    }
    WaterShuttle {
        source,
        jar,
        destination,
        total,
        load: load.min(vessel.capacity()),
        path,
        terrain,
    }
    .run(session)
}

pub(super) fn execute(
    session: &mut Session,
    args: &[&str],
    path: Vec<PlayerControlInput>,
    terrain: TrekTerrain,
) -> Result<String, String> {
    if let Some(args) = args.strip_prefix(&["water"]) {
        return execute_water(session, args, path, terrain);
    }
    let [source_args @ .., total, load, "to", target] = args else {
        return Err("usage: haul C:STACK|gather N|quarry at X Y Z|mine MATERIAL BATCH_GRAMS with TOOL [using METHOD] total TOTAL_GRAMS LOAD_GRAMS to STOCKPILE_ID via DIRECTION CELLS ... [rugged]".to_owned());
    };
    let total = parse_decimal_grams(total, "total haul mass")?;
    let load = parse_decimal_grams(load, "haul load limit")?;
    if total.is_zero() || load.is_zero() {
        return Err("haul masses must be positive".to_owned());
    }
    let destination = target
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .map(StockpileId::new)
        .ok_or("destination requires a positive stockpile ID from storage")?;
    let inventory =
        project_player_inventory(&session.registries, &session.state).map_err(|e| e.to_string())?;
    let pack = inventory.carried().stockpile();
    let source = match source_args {
        ["gather", choice] => {
            let options = player_surface_gathering_options(&session.registries, &session.state)
                .map_err(|e| e.to_string())?;
            let index = parse_index(choice, options.len())?;
            ShuttleSource::Gather(options[index - 1])
        }
        ["mine", order @ .., "total"] => {
            let order = resolve_mining_order(&session.registries, &session.state, order)?;
            order.validate_haul_source(pack)?;
            ShuttleSource::Mine { order, exhausted: false }
        }
        ["quarry", "at", x, y, z] => {
            let order = QuarryOrder::resolve(session, parse_voxel(x, y, z)?, pack, total.min(load))?;
            ShuttleSource::Quarry { order, exhausted: false }
        }
        [choice] if choice.contains(':') => ShuttleSource::Stored(storage::stack(&inventory, choice)?.clone()),
        _ => return Err("haul requires a local container stack C:STACK, gather N, quarry at X Y Z, or mine MATERIAL BATCH_GRAMS with TOOL [using METHOD] total".to_owned()),
    };
    if matches!(&source, ShuttleSource::Stored(stack) if stack.stockpile() == destination)
        || pack == destination
    {
        return Err("haul requires a different stationary destination".to_owned());
    }
    if source
        .initial_mass()
        .is_some_and(|available| total > available)
    {
        return Err("requested haul exceeds the selected source mass".to_owned());
    }
    validate_shuttle_start(session)?;
    Shuttle {
        source,
        destination,
        pack,
        total,
        load,
        path,
        terrain,
    }
    .run(session)
}

fn validate_shuttle_start(session: &Session) -> Result<(), String> {
    let body = session
        .state
        .logistics()
        .player()
        .ok_or("no player admitted")?
        .body();
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
        || body.horizontal_velocity() != HorizontalVelocity::ZERO
        || body.vertical_velocity() != VerticalVelocity::ZERO
        || !player_body_is_grounded(&session.registries, &session.state)
    {
        return Err(
            "finish work, lower prepared weapons and settle on fixed ground before hauling"
                .to_owned(),
        );
    }
    Ok(())
}
