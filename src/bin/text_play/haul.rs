//! Bounded player-directed pack shuttles. No remote custody or pathfinding.

use super::{
    Session,
    command::parse_index,
    gathering::GatherBatchProgress,
    quantity::parse_decimal_grams,
    stepping::{TrekAttention, TrekTerrain},
    storage, view,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId, project_material_stacks};
use deep_hearth::logistics::{
    HorizontalControlInput, PlayerControlInput, player_body_is_grounded, project_player_inventory,
    validate_drop_stack_to_ground, validate_pickup_stack_from_ground,
};
use deep_hearth::material::{CommodityKey, MaterialComposition};
use deep_hearth::spatial::{HorizontalVelocity, VerticalVelocity};
use deep_hearth::surface::{
    PlayerSurfaceGatheringOption, assess_affordable_player_gathering_mass,
    player_surface_gathering_options,
};
use std::fmt::Write as _;

const MAX_TRIPS: usize = 8;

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
    composition: &MaterialComposition,
    mass: Mass,
) -> Result<MaterialStackProjection, String> {
    let mut matching = project_material_stacks(&session.registries, &session.state, pack)
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|stack| stack.commodity() == commodity);
    let stack = matching
        .next()
        .ok_or("loaded cohort is no longer in the pack")?;
    if matching.next().is_some() || stack.mass() != mass || stack.composition() != composition {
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
}

impl ShuttleSource {
    fn commodity(&self) -> CommodityKey {
        match self {
            Self::Stored(stack) => stack.commodity(),
            Self::Gather(option) => option.commodity(),
        }
    }

    fn initial_mass(&self) -> Mass {
        match self {
            Self::Stored(stack) => stack.mass(),
            Self::Gather(option) => option.source_mass(),
        }
    }

    fn load(
        &self,
        session: &mut Session,
        pack: StockpileId,
        limit: Mass,
        trip: usize,
        out: &mut String,
    ) -> Result<MaterialStackProjection, String> {
        let (mass, composition) = match self {
            Self::Stored(stack) => {
                transfer(session, stack, pack, limit)?;
                (limit, stack.composition().clone())
            }
            Self::Gather(original) => gather_load(session, *original, limit, out)?,
        };
        let _ = writeln!(out, "Loaded {} g for trip {trip}.", view::grams(mass));
        load_stack(session, pack, self.commodity(), &composition, mass)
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

fn gather_load(
    session: &mut Session,
    original: PlayerSurfaceGatheringOption,
    limit: Mass,
    out: &mut String,
) -> Result<(Mass, MaterialComposition), String> {
    let option = original
        .refresh(&session.registries, &session.state)
        .map_err(|e| e.to_string())?
        .ok_or("original gathering source unavailable")?;
    let requested = limit.min(option.maximum_mass_at(&session.state));
    let mass = assess_affordable_player_gathering_mass(
        &session.registries,
        &session.state,
        option,
        requested,
    )
    .map_err(|e| e.to_string())?;
    if mass.is_zero() {
        return Err("original source has no affordable positive batch".to_owned());
    }
    let composition = session
        .state
        .available_surface_resources()
        .find(|resource| resource.id() == option.resource())
        .ok_or("original gathering source unavailable")?
        .composition()
        .clone();
    match session.complete_gathering_batch(option, mass, out)? {
        GatherBatchProgress::Completed => Ok((mass, composition)),
        GatherBatchProgress::Interrupted { .. } => {
            Err("gathering interrupted; inspect active work and pack before continuing".to_owned())
        }
        GatherBatchProgress::Rejected => Err("gathering admission rejected".to_owned()),
    }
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
        let (travel, arrived) = session.trek_path_report(
            self.path.iter().copied(),
            TrekAttention::Steady,
            self.terrain,
        )?;
        out.push_str(&travel);
        if !arrived {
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
                if delivered == self.total || trips == MAX_TRIPS {
                    break;
                }
                let (travel, arrived) = session.trek_path_report(
                    reverse.iter().copied(),
                    TrekAttention::Steady,
                    self.terrain,
                )?;
                out.push_str(&travel);
                if !arrived || session.player_position()? != origin {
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

pub(super) fn execute(
    session: &mut Session,
    args: &[&str],
    path: Vec<PlayerControlInput>,
    terrain: TrekTerrain,
) -> Result<String, String> {
    let (gather, args) = match args.strip_prefix(&["gather"]) {
        Some(rest) => (true, rest),
        None => (false, args),
    };
    let [choice, total, load, "to", target] = args else {
        return Err("usage: haul C:STACK|gather N TOTAL_GRAMS LOAD_GRAMS to STOCKPILE_ID via DIRECTION CELLS ... [rugged]".to_owned());
    };
    if !gather && !choice.contains(':') {
        return Err("haul requires a local container stack C:STACK or gather N".to_owned());
    }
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
    let source = if gather {
        let options = player_surface_gathering_options(&session.registries, &session.state)
            .map_err(|e| e.to_string())?;
        let index = parse_index(choice, options.len())?;
        ShuttleSource::Gather(options[index - 1])
    } else {
        ShuttleSource::Stored(storage::stack(&inventory, choice)?.clone())
    };
    let pack = inventory.carried().stockpile();
    if matches!(&source, ShuttleSource::Stored(stack) if stack.stockpile() == destination)
        || pack == destination
    {
        return Err("haul requires a different stationary destination".to_owned());
    }
    if total > source.initial_mass() {
        return Err("requested haul exceeds the selected source mass".to_owned());
    }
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
