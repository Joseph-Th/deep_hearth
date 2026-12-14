//! Direct-control locomotion, interaction, and time-step commands.
//! These operations share the authoritative control-clock path.

use super::super::{
    activity,
    stepping::{TimedStop, TimedWaitMode, TrekAttention, TrekTerrain},
};
use super::{Direction, Session, parse_index};
use deep_hearth::core::time::DayPhase;
use deep_hearth::logistics::{PlayerControlInput, PlayerQuickAccessSlot};
use deep_hearth::simulation::{
    PlayerDirectControlInput, PrimaryControlIntent, SecondaryControlIntent,
};

const MAX_MOVEMENT_TICKS: u64 = 240;

/// Resolve public commodity names or an explicit food category once; the
/// trek itself observes only visible physical sites. Multiword names work.
fn parse_trek_search<'a>(
    registries: &deep_hearth::Registries,
    args: &'a [&'a str],
) -> Result<(&'a [&'a str], TrekAttention), String> {
    let Some(index) = args.iter().position(|arg| *arg == "find") else {
        return Ok((args, TrekAttention::Discoveries));
    };
    let name = args[index + 1..].join(" ").to_ascii_lowercase();
    if name.is_empty() {
        return Err("trek find requires a resource name".to_owned());
    }
    let commodities: std::collections::BTreeSet<_> =
        if let Some(category) = name.strip_prefix("food ") {
            use deep_hearth::survival::FoodCategory;
            let category = match category {
                "grain" => FoodCategory::Grain,
                "fruit" => FoodCategory::Fruit,
                "protein" => FoodCategory::Protein,
                _ => return Err("trek find food accepts grain, fruit, or protein".to_owned()),
            };
            registries
                .survival()
                .foods()
                .filter(|food| food.category() == category)
                .map(|food| food.commodity())
                .collect()
        } else {
            let materials = registries.materials();
            materials
                .commodities()
                .filter(|commodity| {
                    materials
                        .commodity_name(*commodity)
                        .is_some_and(|label| label.to_ascii_lowercase().contains(&name))
                })
                .collect()
        };
    if commodities.is_empty() {
        return Err(format!("no authored resource name matches '{name}'"));
    }
    Ok((&args[..index], TrekAttention::ResourceSearch(commodities)))
}

/// Parse the same explicit discovery and terrain suffixes for either a
/// straight trek or a route with turns. Hauling remains a steady route.
fn parse_trek_options<'a>(
    registries: &deep_hearth::Registries,
    args: &'a [&'a str],
) -> Result<(&'a [&'a str], TrekAttention, TrekTerrain), String> {
    let (mut args, mut attention) = parse_trek_search(registries, args)?;
    let mut terrain = TrekTerrain::Ordinary;
    while let Some((&last, rest)) = args.split_last() {
        match last {
            "steady" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::Steady;
            }
            "prospect" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::Prospecting;
            }
            "water" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::WaterSearch;
            }
            "basin" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::BasinSearch;
            }
            "spring" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::SpringSearch;
            }
            "quarry" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::QuarrySearch;
            }
            "forage" if attention == TrekAttention::Discoveries => {
                attention = TrekAttention::ForageSearch;
            }
            "rugged" if terrain == TrekTerrain::Ordinary => {
                terrain = TrekTerrain::Rugged;
            }
            _ => break,
        }
        args = rest;
    }
    Ok((args, attention, terrain))
}

fn parse_trek_path(args: &[&str]) -> Result<(Vec<PlayerControlInput>, TrekTerrain), String> {
    let (args, terrain) = if let Some(args) = args.strip_suffix(&["rugged"]) {
        (args, TrekTerrain::Rugged)
    } else {
        (args, TrekTerrain::Ordinary)
    };
    Ok((parse_cardinal_path(args)?, terrain))
}

/// A player-selected route, never an automatic path through unseen terrain.
fn parse_cardinal_path(args: &[&str]) -> Result<Vec<PlayerControlInput>, String> {
    if args.is_empty() || args.len() % 2 != 0 {
        return Err(
            "usage: trek via DIRECTION CELLS [DIRECTION CELLS ...] [rugged] (32 cells total)"
                .to_owned(),
        );
    }
    let mut path = Vec::new();
    for leg in args.chunks_exact(2) {
        let movement = Direction::parse(leg[0])?.movement()?;
        let count = parse_count(Some(leg[1]), 1, 32)? as usize;
        if path.len() + count > 32 {
            return Err("trek via accepts at most 32 cells total".to_owned());
        }
        path.extend(std::iter::repeat_n(movement, count));
    }
    Ok(path)
}

impl Session {
    fn bounded_excavation_command(
        &mut self,
        aim: &[&str],
        options: &[&str],
        destination: Option<deep_hearth::inventory::StockpileId>,
    ) -> Result<String, String> {
        let (count, limit) = if options[0] == "mass" {
            let mass = super::super::quantity::parse_decimal_grams(options[1], "excavation mass")?;
            if mass.is_zero() {
                return Err("excavation mass must be positive".to_owned());
            }
            (32, Some(mass))
        } else {
            (parse_count(Some(options[1]), 1, 32)?, None)
        };
        self.repeat_excavation(self.parse_aim(aim)?, count, destination, limit)
    }

    fn trek_via(&mut self, args: &[&str]) -> Result<String, String> {
        let (args, attention, terrain) = parse_trek_options(&self.registries, args)?;
        let path = parse_cardinal_path(args)?;
        let attention = match attention {
            TrekAttention::Discoveries => TrekAttention::Steady,
            explicit => explicit,
        };
        self.trek_path(path.into_iter(), attention, terrain)
    }

    fn drag_tray_path(
        &mut self,
        id: deep_hearth::inventory::StockpileId,
        path: Vec<PlayerControlInput>,
    ) -> Result<String, String> {
        use deep_hearth::logistics::{assess_drag_tray_step, pull_drag_tray};
        use deep_hearth::spatial::VoxelCoord;
        use std::fmt::Write as _;
        let total = path.len();
        let mut out = String::new();
        let mut completed = 0;
        for movement in path {
            let from = self.player_position()?;
            let horizontal = movement.horizontal();
            let to = VoxelCoord::new(
                from.x()
                    .checked_add(i64::from(horizontal.x_ppm().signum()))
                    .ok_or("route overflow")?,
                from.y(),
                from.z()
                    .checked_add(i64::from(horizontal.z_ppm().signum()))
                    .ok_or("route overflow")?,
            );
            if let Err(error) = assess_drag_tray_step(&self.registries, &self.state, id, to) {
                if completed == 0 {
                    return Err(error.to_string());
                }
                let _ = writeln!(out, "Drag stopped: {error}.");
                break;
            }
            let report = self.trek_path_report(
                std::iter::once(movement),
                TrekAttention::Steady,
                TrekTerrain::Ordinary,
            )?;
            out.push_str(&report.output);
            if !report.arrived || self.player_position()? != to {
                out.push_str("Drag stopped before pulling: player travel interrupted. Tray remains at its last cell.
");
                break;
            }
            match pull_drag_tray(&self.registries, &mut self.state, id) {
                Ok(receipt) => {
                    completed += 1;
                    let _ = writeln!(
                        out,
                        "Pulled tray #{} with {} g cargo.",
                        id.value(),
                        super::super::view::grams(receipt.cargo)
                    );
                }
                Err(error) => {
                    let _ = writeln!(out, "Drag stopped: {error}. Tray remains at its last cell.");
                    break;
                }
            }
        }
        let _ = writeln!(out, "Drag: {completed} of {total} level cells completed.");
        Ok(out)
    }

    /// Only recognized valid-shape verbs are executed here; other command shapes
    /// retain the main dispatcher's unchanged error and do not advance the clock.
    pub(super) fn control_command(
        &mut self,
        verb: &str,
        args: &[&str],
    ) -> Result<Option<String>, String> {
        let output = match verb {
            "n" | "s" | "e" | "w" if args.len() <= 1 => {
                let direction = Direction::parse(verb)?;
                let count = parse_count(args.first().copied(), 20, MAX_MOVEMENT_TICKS)?;
                self.advance_many(
                    PlayerDirectControlInput::new(direction.movement()?),
                    count,
                    true,
                )?
            }
            "route" => {
                let [x, y, z] = args else {
                    return Err("usage: route X Y Z".to_owned());
                };
                self.route_preview(super::parse_voxel(x, y, z)?)?
            }
            "trek" if let Some(args) = args.strip_prefix(&["via"]) => self.trek_via(args)?,
            "trek" if matches!(args.first().copied(), Some("toward" | "beside")) => {
                let [mode, x, y, z, rest @ ..] = args else {
                    return Err("usage: trek toward|beside X Y Z [cells]".to_owned());
                };
                if rest.len() > 1 {
                    return Err("usage: trek toward|beside X Y Z [cells]".to_owned());
                }
                self.trek_toward(
                    super::parse_voxel(x, y, z)?,
                    parse_count(rest.first().copied(), 32, 32)? as usize,
                    *mode == "beside",
                )?
            }
            "drag" => {
                let [id, "via", path @ ..] = args else {
                    return Err(
                        "usage: drag STOCKPILE_ID via DIRECTION CELLS ... (level ground only)"
                            .to_owned(),
                    );
                };
                let id = super::super::storage::drag_tray_id(id)?;
                let path = parse_cardinal_path(path)?;
                self.drag_tray_path(id, path)?
            }
            "haul" => {
                let via = args
                    .iter()
                    .position(|arg| *arg == "via")
                    .ok_or("haul requires an explicit route after via")?;
                let (path, terrain) = parse_trek_path(&args[via + 1..])?;
                super::super::haul::execute(self, &args[..via], path, terrain)?
            }
            "trek" => {
                let (args, attention, terrain) = parse_trek_options(&self.registries, args)?;
                if !(1..=2).contains(&args.len()) {
                    return Err(
                        "usage: trek DIRECTION [cells] [rugged] [steady|prospect|water|basin|spring|quarry|forage|find NAME]"
                            .to_owned(),
                    );
                }
                let direction = Direction::parse(args[0])?;
                let cells = parse_count(args.get(1).copied(), 8, 32)?;
                self.trek(direction.movement()?, cells, attention, terrain)?
            }
            "descend" if args.len() == 1 => self.trek(
                Direction::parse(args[0])?.movement()?,
                1,
                TrekAttention::Steady,
                TrekTerrain::Descent,
            )?,
            "climb" if args.len() == 1 => self.trek(
                Direction::parse(args[0])?.movement()?.with_climb(true),
                1,
                TrekAttention::Steady,
                TrekTerrain::Ordinary,
            )?,
            "sprint" | "sneak" if (1..=2).contains(&args.len()) => {
                let direction = Direction::parse(args[0])?;
                let count = parse_count(args.get(1).copied(), 20, MAX_MOVEMENT_TICKS)?;
                let move_input = direction.movement()?;
                let move_input = if verb == "sprint" {
                    move_input.with_sprint(true)
                } else {
                    move_input.with_crouch(true)
                };
                self.advance_many(PlayerDirectControlInput::new(move_input), count, true)?
            }
            "crouch" if args.len() <= 1 => {
                let count = parse_count(args.first().copied(), 1, MAX_MOVEMENT_TICKS)?;
                self.advance_many(
                    PlayerDirectControlInput::new(PlayerControlInput::NEUTRAL.with_crouch(true)),
                    count,
                    false,
                )?
            }
            "jump" if args.is_empty() => self.advance_many(
                PlayerDirectControlInput::new(PlayerControlInput::NEUTRAL.with_jump(true)),
                1,
                false,
            )?,
            "jump" if (1..=2).contains(&args.len()) => {
                let direction = Direction::parse(args[0])?;
                let count = parse_count(args.get(1).copied(), 20, MAX_MOVEMENT_TICKS)?;
                self.advance_many(
                    PlayerDirectControlInput::new(direction.movement()?.with_jump(true)),
                    count,
                    true,
                )?
            }
            "wait" if args == ["boundary"] => {
                let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
                let remainder = self.state.control_tick().value() % scale;
                if remainder == 0 {
                    "Already on a simulation boundary; scheduled work can start now.\n".to_owned()
                } else {
                    self.advance_many_with_report(
                        PlayerDirectControlInput::NEUTRAL,
                        scale - remainder,
                        false,
                        TimedWaitMode::Work,
                    )?
                    .output
                }
            }
            "wait" if let ["until", phase] = args => {
                let target = match *phase {
                    "morning" => DayPhase::Morning,
                    "afternoon" => DayPhase::Afternoon,
                    "evening" => DayPhase::Evening,
                    "night" => DayPhase::Night,
                    _ => {
                        return Err(
                            "wait until accepts morning, afternoon, evening, or night".to_owned()
                        );
                    }
                };
                self.advance_until_phase(target)?
            }
            "center" if args.is_empty() => self.center_in_cell()?,
            "wait" if args == ["sleep"] => self.wait_sleep_deadline()?,
            "wait" if args == ["work"] || args == ["finish"] => {
                self.wait_scheduled_work(args == ["finish"])?
            }
            "wait" if args.len() <= 1 => {
                let count = parse_count(args.first().copied(), 72, activity::SHORT_WAIT_LIMIT)?;
                self.advance_many(PlayerDirectControlInput::NEUTRAL, count, false)?
            }
            "use" => {
                let aim = self.parse_aim(args)?;
                self.advance_one(
                    PlayerDirectControlInput::NEUTRAL
                        .with_secondary(SecondaryControlIntent::use_active(aim)),
                )?
            }
            "break"
                if args.len() >= 4
                    && matches!(args[args.len() - 4], "repeat" | "mass")
                    && args[args.len() - 2] == "to" =>
            {
                let (aim, options) = args.split_at(args.len() - 4);
                let inventory =
                    deep_hearth::logistics::project_player_inventory(&self.registries, &self.state)
                        .map_err(|error| error.to_string())?;
                let destination = super::storage::destination(&inventory, options[3])?;
                self.bounded_excavation_command(aim, &options[..2], Some(destination))?
            }
            "break" if args.len() >= 2 && matches!(args[args.len() - 2], "repeat" | "mass") => {
                let (aim, options) = args.split_at(args.len() - 2);
                self.bounded_excavation_command(aim, options, None)?
            }
            "break" | "shove" | "strike" | "prepare" | "release" => {
                let aim = self.parse_aim(args)?;
                let primary = match verb {
                    "break" => PrimaryControlIntent::break_target(aim),
                    "shove" => PrimaryControlIntent::shove(aim),
                    "strike" => PrimaryControlIntent::strike(aim),
                    "prepare" => PrimaryControlIntent::prepare_strike(aim),
                    _ => PrimaryControlIntent::release_strike(aim),
                };
                self.advance_one(PlayerDirectControlInput::NEUTRAL.with_primary(primary))?
            }
            "cancel" if args.is_empty() => self.advance_one(
                PlayerDirectControlInput::NEUTRAL
                    .with_primary(PrimaryControlIntent::cancel_strike()),
            )?,
            "drop" if args.is_empty() => {
                self.advance_one(PlayerDirectControlInput::NEUTRAL.with_drop_active_selection())?
            }
            "slot" if args.len() == 1 => {
                let number = parse_index(args[0], 9)?;
                let slot = PlayerQuickAccessSlot::new((number - 1) as u8)
                    .ok_or("slot is outside the quick-access bar")?;
                self.advance_one(PlayerDirectControlInput::NEUTRAL.with_quick_access_slot(slot))?
            }
            _ => return Ok(None),
        };
        Ok(Some(output))
    }

    /// Personal work and buffered admission take priority. Otherwise watch the
    /// next observed production deadline, retaining weather and safety attention.
    fn wait_scheduled_work(&mut self, finish: bool) -> Result<String, String> {
        if self.state.player_work().active().is_none()
            && self.state.logistics().has_pending_direct_action()
        {
            return self.wait_queued_action(finish);
        }
        let (remaining, mode) = if self.state.player_work().active().is_some() {
            (
                activity::remaining_work_control_ticks(&self.state),
                TimedWaitMode::Work,
            )
        } else {
            (
                activity::remaining_local_production_control_ticks(&self.state),
                TimedWaitMode::Production,
            )
        };
        let remaining = remaining.ok_or(
            "no active or local production work with a scheduled completion; use wait [ticks]",
        )?;
        let limit = if finish {
            activity::COMPLETION_WAIT_LIMIT
        } else {
            activity::SHORT_WAIT_LIMIT
        };
        self.wait_work_deadline(remaining, mode, limit)
    }

    fn wait_sleep_deadline(&mut self) -> Result<String, String> {
        if !matches!(
            self.state.player_work().active(),
            Some(deep_hearth::labor::PlayerWork::Sleeping { .. })
        ) {
            return Err("no scheduled sleep; use 'sleep MINUTES' first".to_owned());
        }
        let remaining = activity::remaining_work_control_ticks(&self.state)
            .ok_or("sleep has no scheduled completion")?;
        self.wait_work_deadline(remaining, TimedWaitMode::Work, remaining)
    }

    fn wait_work_deadline(
        &mut self,
        remaining: u64,
        mode: TimedWaitMode,
        limit: u64,
    ) -> Result<String, String> {
        let count = remaining.min(limit);
        let mut report =
            self.advance_many_with_report(PlayerDirectControlInput::NEUTRAL, count, false, mode)?;
        if count < remaining && report.stop == TimedStop::HorizonReached {
            report.output.push_str(if limit == activity::COMPLETION_WAIT_LIMIT {
                "Completion wait reached its one-hour limit before the scheduled deadline. Repeat 'wait finish' to continue.\n"
            } else {
                "Short work wait reached its six-minute limit before the scheduled deadline. Use 'wait finish' to continue.\n"
            });
        }
        if report.stop == TimedStop::Interrupted
            && (activity::remaining_work_control_ticks(&self.state).is_some()
                || activity::remaining_local_production_control_ticks(&self.state).is_some())
        {
            if matches!(
                self.state.player_work().active(),
                Some(deep_hearth::labor::PlayerWork::Sleeping { .. })
            ) {
                report.output.push_str("Sleep is still scheduled. Use 'wake' to tend fuel, eat, drink or move, or reassess before using 'wait finish' again.\n");
            } else {
                report.output.push_str("Scheduled work is still running. Reassess the interruption before using 'wait finish' again.\n");
            }
        }
        Ok(report.output)
    }

    /// Resolve buffered physical input at its real admission boundary. A work
    /// wait stops there; a finish wait continues through the scheduled job,
    /// unless admission failed or a distinct interruption occurred, including
    /// on the admission frame itself.
    fn wait_queued_action(&mut self, finish: bool) -> Result<String, String> {
        let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
        let remaining = scale - self.state.control_tick().value() % scale;
        let admission = self.advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            remaining,
            false,
            TimedWaitMode::QueuedAdmission,
        )?;
        let mut output = admission.output;
        if admission.stop == TimedStop::WorkAdmitted
            && let Some(work_ticks) = activity::remaining_work_control_ticks(&self.state)
        {
            if finish {
                output.push_str(&self.wait_work_deadline(
                    work_ticks,
                    TimedWaitMode::Work,
                    activity::COMPLETION_WAIT_LIMIT,
                )?);
            } else {
                output.push_str("Work admitted; use 'wait finish' to continue to completion.\n");
            }
        }
        Ok(output)
    }
}

fn parse_count(text: Option<&str>, default: u64, max: u64) -> Result<u64, String> {
    let count = match text {
        Some(text) => text
            .parse()
            .map_err(|_| "tick count must be a whole number")?,
        None => default,
    };
    if count == 0 || count > max {
        return Err(format!("tick count must be between 1 and {max}"));
    }
    Ok(count)
}
