//! Text-play command parsing and dispatch; session setup and stepping remain in the parent.

use super::{
    Session, consumption::ExactIntakeOrder, cooling, crafting, equipment, fire,
    gathering::GatheringOrder, geology, handbook, ore, power, powered_ore, smelting, storage,
    thermal, view, water, woodland, workshop,
};
use deep_hearth::logistics::{HorizontalControlInput, PlayerControlInput};
use deep_hearth::ore_processing::PlayerPoweredOreOperation;
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::spatial::{CubeFace, ViewDirection, VoxelCoord};
use deep_hearth::world::{aim_player_at_voxel, aim_player_at_voxel_end};

mod control;

pub(super) fn parse_order_id(
    args: &[&str],
) -> Result<Option<deep_hearth::production::ProductionJobId>, String> {
    match args {
        [] => Ok(None),
        [id] => id
            .parse::<u64>()
            .ok()
            .filter(|id| *id > 0)
            .map(deep_hearth::production::ProductionJobId::new)
            .map(Some)
            .ok_or_else(|| "order ID must be a positive integer".to_owned()),
        _ => Err("specify at most one order ID".to_owned()),
    }
}

#[derive(Clone, Copy)]
enum Direction {
    North,
    South,
    East,
    West,
    Up,
    Down,
    NorthDown,
    SouthDown,
    EastDown,
    WestDown,
    NorthShallow,
    SouthShallow,
    EastShallow,
    WestShallow,
    NorthUp,
    SouthUp,
    EastUp,
    WestUp,
}

impl Direction {
    fn parse(text: &str) -> Result<Self, String> {
        match text {
            "n" | "north" => Ok(Self::North),
            "s" | "south" => Ok(Self::South),
            "e" | "east" => Ok(Self::East),
            "w" | "west" => Ok(Self::West),
            "up" => Ok(Self::Up),
            "down" => Ok(Self::Down),
            "n-down" => Ok(Self::NorthDown),
            "s-down" => Ok(Self::SouthDown),
            "e-down" => Ok(Self::EastDown),
            "w-down" => Ok(Self::WestDown),
            "n-shallow" => Ok(Self::NorthShallow),
            "s-shallow" => Ok(Self::SouthShallow),
            "e-shallow" => Ok(Self::EastShallow),
            "w-shallow" => Ok(Self::WestShallow),
            "n-up" => Ok(Self::NorthUp),
            "s-up" => Ok(Self::SouthUp),
            "e-up" => Ok(Self::EastUp),
            "w-up" => Ok(Self::WestUp),
            _ => Err(format!(
                "unknown direction {text}; use n, s, e, w, up, down, cardinal-down, cardinal-shallow, or cardinal-up"
            )),
        }
    }

    fn aim(self) -> ViewDirection {
        let (x, y, z) = match self {
            Self::North => (0, 0, -1_000_000),
            Self::South => (0, 0, 1_000_000),
            Self::East => (1_000_000, 0, 0),
            Self::West => (-1_000_000, 0, 0),
            Self::Up => (0, 1_000_000, 0),
            Self::Down => (0, -1_000_000, 0),
            Self::NorthDown => (0, -800_000, -600_000),
            Self::SouthDown => (0, -800_000, 600_000),
            Self::EastDown => (600_000, -800_000, 0),
            Self::WestDown => (-600_000, -800_000, 0),
            Self::NorthShallow => (0, -500_000, -866_025),
            Self::SouthShallow => (0, -500_000, 866_025),
            Self::EastShallow => (866_025, -500_000, 0),
            Self::WestShallow => (-866_025, -500_000, 0),
            Self::NorthUp => (0, 500_000, -866_025),
            Self::SouthUp => (0, 500_000, 866_025),
            Self::EastUp => (866_025, 500_000, 0),
            Self::WestUp => (-866_025, 500_000, 0),
        };
        ViewDirection::new(x, y, z)
            .unwrap_or_else(|error| panic!("axis direction must be normalized: {error}"))
    }

    fn movement(self) -> Result<PlayerControlInput, String> {
        let (x, z) = match self {
            Self::North => (0, -1_000_000),
            Self::South => (0, 1_000_000),
            Self::East => (1_000_000, 0),
            Self::West => (-1_000_000, 0),
            Self::Up
            | Self::Down
            | Self::NorthDown
            | Self::SouthDown
            | Self::EastDown
            | Self::WestDown
            | Self::NorthShallow
            | Self::SouthShallow
            | Self::EastShallow
            | Self::WestShallow
            | Self::NorthUp
            | Self::SouthUp
            | Self::EastUp
            | Self::WestUp => {
                return Err("vertical or angled direction is for aiming, not walking".to_owned());
            }
        };
        let vector = HorizontalControlInput::new(x, z).map_err(|error| error.to_string())?;
        Ok(PlayerControlInput::new(vector))
    }
}

impl Session {
    fn parse_aim(&self, args: &[&str]) -> Result<ViewDirection, String> {
        match args {
            [] => Ok(Direction::Down.aim()),
            [direction] => Ok(Direction::parse(direction)?.aim()),
            ["at", x, y, z] => {
                let target = parse_voxel(x, y, z)?;
                aim_player_at_voxel(&self.registries, &self.state, target)
                    .map_err(|error| error.to_string())
            }
            ["at", x, y, z, end @ ("top" | "bottom")] => {
                let target = parse_voxel(x, y, z)?;
                let face = if *end == "top" { CubeFace::Top } else { CubeFace::Bottom };
                aim_player_at_voxel_end(&self.registries, &self.state, target, face)
                    .map_err(|error| error.to_string())
            }
            _ => Err("use a direction, 'at X Y Z' for the centre, or 'at X Y Z top|bottom' for an end face".to_owned()),
        }
    }

    fn build_at_command(&mut self, args: &[&str], preview: bool) -> Result<String, String> {
        let target = parse_voxel(args[1], args[2], args[3])?;
        let oriented = match args.get(4).copied() {
            None => None,
            Some("wall-x") => Some(deep_hearth::content::BasicStructuralMember::WallX),
            Some("wall-z") => Some(deep_hearth::content::BasicStructuralMember::WallZ),
            Some("span-x") => Some(deep_hearth::content::BasicStructuralMember::SpanX),
            Some("span-z") => Some(deep_hearth::content::BasicStructuralMember::SpanZ),
            Some("gate-x") => Some(deep_hearth::content::BasicStructuralMember::GateX),
            Some("gate-z") => Some(deep_hearth::content::BasicStructuralMember::GateZ),
            _ => {
                return Err(
                    "optional orientation: wall-x, wall-z, span-x, span-z, gate-x or gate-z (X east-west; Z north-south)"
                        .to_owned(),
                );
            }
        };
        self.build_at(args[0], target, preview, oriented)
    }

    fn passage_command(&mut self, verb: &str, args: &[&str]) -> Result<String, String> {
        let output = match verb {
            "parley" if args == ["supply"] => self.supply_command(false)?,
            "offer" if args == ["supply"] => self.supply_command(true)?,
            "parley" if args == ["provision"] => self.provision_command(false)?,
            "offer" if args == ["provision"] => self.provision_command(true)?,
            "parley" if args.len() == 2 && args[0] == "request" => {
                self.duty_command(args[1], false)?
            }
            "request" if args.len() == 1 => self.duty_command(args[0], true)?,
            "parley" if args == ["haul"] || args == ["forage"] => {
                self.den_work_command(args[0], false)?
            }
            "offer" if args == ["haul"] || args == ["forage"] => {
                self.den_work_command(args[0], true)?
            }
            "parley" if args.is_empty() => {
                if let Some(terms) =
                    deep_hearth::kobolds::available_den_passage(&self.registries, &self.state)
                {
                    format!(
                        "{} No unsolicited raids. Drawing a melee weapon in their sight ends the agreement.\n{}",
                        view::den_agreement_label(terms),
                        view::den_work_terms(&self.registries, terms)
                    )
                } else {
                    let terms = match deep_hearth::kobolds::assess_den_passage_offer(
                        &self.registries,
                        &self.state,
                    ) {
                        Ok(terms) => format!(
                            "Proposed payment: {} g {}. 'offer passage' accepts these terms.\n",
                            view::grams(terms.paid()),
                            view::name(&self.registries, terms.commodity())
                        ),
                        Err(reason) => format!("Not ready: {reason}\n"),
                    };
                    format!(
                        "Offer passage: leave fresh food at the den, step back with an empty hand and say 'offer passage' while both residents are visible. A hungry scout may accept the remainder of its 20 g meal in exchange for six minutes without patrols or theft. They can refuse. Use 'end passage' to end an active local agreement. 'parley haul' previews a paid delivery; 'parley forage' previews paid wild-food gathering. 'parley provision' previews renewable cooperation.\n{terms}"
                    )
                }
            }
            "offer" if args == ["passage"] => {
                let terms =
                    deep_hearth::kobolds::offer_den_passage(&self.registries, &mut self.state)
                        .map_err(str::to_owned)?;
                format!(
                    "Agreement accepted: the scout ate {} g of the offered food. Both residents agree to stay home until simulation tick {}. No allegiance or protection is promised.\n",
                    view::grams(terms.paid()),
                    terms.expires_at().value()
                )
            }
            "end" if args == ["passage"] => {
                deep_hearth::kobolds::end_den_passage(&self.registries, &mut self.state)
                    .map_err(str::to_owned)?;
                "Den agreement ended; patrols may resume. Consumed food is not refunded.\n"
                    .to_owned()
            }
            _ => {
                return Err(
                    "Use 'parley [haul|forage|provision]', 'offer passage|haul|forage|provision', 'request haul|forage', 'parley supply', 'offer supply', or 'end passage'."
                        .to_owned(),
                );
            }
        };
        Ok(output)
    }

    fn provision_command(&mut self, accept: bool) -> Result<String, String> {
        use deep_hearth::kobolds::{assess_den_provision_offer, offer_den_provision};
        let result = if accept {
            offer_den_provision(&self.registries, &mut self.state)
        } else {
            assess_den_provision_offer(&self.registries, &self.state)
        };
        match result {
            Ok(terms) => Ok(format!(
                "{}: {} g {} now, then 20 g from this exact parcel at each scheduled meal. Next meal at simulation tick {}. Keep drinkable water available at the den. Use 'parley supply' and 'offer supply' to replace the food parcel. One voluntary task per paid meal; no raids. Either side can end cooperation; eaten food is not refunded.\n",
                if accept {
                    "Provision agreement accepted"
                } else {
                    "Proposed provision payment"
                },
                view::grams(terms.paid()),
                view::name(&self.registries, terms.commodity()),
                terms.expires_at().value()
            )),
            Err(reason) if !accept => Ok(format!(
                "Leave fresh food for at least two meals at the den and plan a local water supply. 'offer provision' authorizes scheduled consumption of the chosen parcel.\nNot ready: {reason}\n"
            )),
            Err(reason) => Err(reason.to_owned()),
        }
    }

    fn supply_command(&mut self, accept: bool) -> Result<String, String> {
        use deep_hearth::kobolds::{assess_den_supply, authorize_den_supply};
        let terms = if accept {
            authorize_den_supply(&self.registries, &mut self.state)
        } else {
            assess_den_supply(&self.registries, &self.state)
        }
        .map_err(str::to_owned)?;
        Ok(format!(
            "{}: {} g {} authorized for future 20 g meals; next meal at simulation tick {}. No food taken now.\n",
            if accept {
                "Replacement supply accepted"
            } else {
                "Proposed replacement supply"
            },
            view::grams(terms.mass()),
            view::name(&self.registries, terms.commodity()),
            terms.next_meal().value()
        ))
    }

    fn duty_command(&mut self, kind: &str, accept: bool) -> Result<String, String> {
        use deep_hearth::kobolds::{DenDuty, assess_den_duty, request_den_duty};
        let duty = match kind {
            "haul" => DenDuty::Haul,
            "forage" => DenDuty::Forage,
            _ => return Err("Choose 'request haul' or 'request forage'.".to_owned()),
        };
        let terms = if accept {
            request_den_duty(&self.registries, &mut self.state, duty)
        } else {
            assess_den_duty(&self.registries, &self.state, duty)
        }
        .map_err(str::to_owned)?;
        Ok(format!(
            "{}: covered by this meal; no additional food taken.\n{}",
            if accept {
                "Duty accepted"
            } else {
                "Proposed duty"
            },
            view::den_work_terms(&self.registries, terms)
        ))
    }

    fn den_work_command(&mut self, kind: &str, accept: bool) -> Result<String, String> {
        use deep_hearth::kobolds::{
            assess_den_forage_offer, assess_den_haul_offer, offer_den_forage, offer_den_haul,
        };
        let forage = kind == "forage";
        let terms = match (forage, accept) {
            (true, true) => offer_den_forage(&self.registries, &mut self.state),
            (true, false) => assess_den_forage_offer(&self.registries, &self.state),
            (false, true) => offer_den_haul(&self.registries, &mut self.state),
            (false, false) => assess_den_haul_offer(&self.registries, &self.state),
        };
        let label = match (forage, accept) {
            (true, true) => "Foraging agreement accepted",
            (true, false) => "Proposed foraging payment",
            (false, true) => "Hauling agreement accepted",
            (false, false) => "Proposed hauling payment",
        };
        match terms {
            Ok(terms) => Ok(format!(
                "{}: {} g {} for one delivery and stand-down until simulation tick {}. The scout may withdraw; food already eaten is not refunded.\n{}",
                label,
                view::grams(terms.paid()),
                view::name(&self.registries, terms.commodity()),
                terms.expires_at().value(),
                view::den_work_terms(&self.registries, terms)
            )),
            Err(reason) if !accept => Ok(format!(
                "{}\nNot ready: {reason}\n",
                if forage {
                    "Leave fresh food at the den with room for the gathered parcel. Stand clear of the junction. Use 'offer forage' to accept the preview."
                } else {
                    "Leave one cool nonfood drop of at most 1 kg and food at the den. Stand clear of the junction. Use 'offer haul' to agree to the preview."
                }
            )),
            Err(reason) => Err(reason.to_owned()),
        }
    }

    fn backfill_command(&mut self, args: &[&str], preview: bool) -> Result<String, String> {
        let [choice, amount, aim @ ..] = args else {
            return Err(
                "usage: plan-backfill|backfill STACK|C:STACK GRAMS|max [direction|at X Y Z]"
                    .to_owned(),
            );
        };
        let stack = self.construction_stack(choice)?;
        let requested = if *amount == "max" {
            None
        } else {
            Some(super::quantity::parse_decimal_grams(
                amount,
                "backfill mass",
            )?)
        };
        let direction = if let ["at", x, y, z] = aim {
            deep_hearth::world::aim_at_backfill_target(
                &self.registries,
                &self.state,
                parse_voxel(x, y, z)?,
            )
            .map_err(|error| error.to_string())?
        } else {
            self.parse_aim(aim)?
        };
        let receipt = if preview {
            deep_hearth::world::project_terrain_backfill_from_stack(
                &self.registries,
                &self.state,
                &stack,
                direction,
                requested,
            )
        } else {
            deep_hearth::world::backfill_terrain_from_stack(
                &self.registries,
                &mut self.state,
                &stack,
                direction,
                requested,
            )
        }
        .map_err(|error| error.to_string())?;
        Ok(format!(
            "{} {} g at ({},{},{}); {} g of missing terrain mass {}.\n",
            if preview {
                "Ready to backfill"
            } else {
                "Backfilled"
            },
            view::grams(receipt.added),
            receipt.target.x(),
            receipt.target.y(),
            receipt.target.z(),
            view::grams(receipt.remaining_deficit),
            if preview { "would remain" } else { "remains" }
        ))
    }

    pub fn command(&mut self, line: &str) -> Result<(String, bool), String> {
        let tokens = line.split_ascii_whitespace().collect::<Vec<_>>();
        let Some(&verb) = tokens.first() else {
            return Ok((String::new(), true));
        };
        let args = &tokens[1..];
        if let Some(result) = self.work_command(verb, args) {
            return result;
        }
        if let Some(output) = self.control_command(verb, args)? {
            return Ok((output, true));
        }
        let output = match verb {
            "help" if args.is_empty() => {
                super::super::usage().to_owned()
                    + "\nField journal: knowledge sites [PAGE], knowledge at X Y Z [width].\nBulk kiln fuel: feed-heat STORE STACK|C:STACK fill.\nwait personal: watch active hand work for up to an hour, reporting local stationary production without stopping for its receipts alone.\n"
            }
            "look" if args.first() == Some(&"minerals") => {
                view::mineral_scan_report(&self.registries, &self.state, &args[1..].join(" "))
            }
            "look" => {
                let aim = if args.is_empty() {
                    None
                } else {
                    Some(self.parse_aim(args)?)
                };
                view::look(&self.registries, &self.state, aim)
            }
            "status" if args.is_empty() => view::status(&self.registries, &self.state),
            "plan-backfill" | "backfill" => self.backfill_command(args, verb == "plan-backfill")?,
            "inventory" | "inv" if args.is_empty() => {
                view::inventory(&self.registries, &self.state)?
            }
            "parley" | "offer" | "end" | "request" => self.passage_command(verb, args)?,
            "gather" => self.gather(args)?,
            "quarry" if args.is_empty() => view::quarry_report(&self.registries, &self.state),
            "cancel-work" if args.is_empty() => self.cancel_work()?,
            "resume-work" if args.len() == 1 => self.resume_work(args[0])?,
            "cancel-gather" if args.is_empty() => {
                let work = deep_hearth::surface::cancel_player_surface_gathering(&mut self.state)
                    .map_err(|error| error.to_string())?;
                format!(
                    "Cancelled gathering {} g; source and destination capacity released.\n{}",
                    view::grams(work.gathered_mass()),
                    view::status(&self.registries, &self.state)
                )
            }
            "grove" if args.is_empty() => woodland::catalog(&self.registries, &self.state)?,
            "garden" if args.is_empty() => woodland::garden(&self.registries, &self.state)?,
            "plant" if args.len() == 2 => {
                woodland::plant(&self.registries, &mut self.state, args[0], args[1])?
            }
            "recover-seed" if args.len() == 1 => {
                woodland::recover_seed(&self.registries, &mut self.state, args[0])?
            }
            "shrub" | "fungus" | "tuber" if args.len() == 2 => woodland::transplant_shrub(
                &self.registries,
                &mut self.state,
                args[0],
                args[1],
                verb,
            )?,
            "transplant" if args.len() == 2 => {
                woodland::transplant(&self.registries, &mut self.state, args[0], args[1])?
            }
            "eat" => self.eat_command(args)?,
            "meal" => self.meal(args)?,
            "sleep" => self.sleep(args)?,
            "wake" if args.is_empty() => self.wake()?,
            "drink" if args.is_empty() => view::drink_options(&self.registries, &self.state),
            "drink" if args.len() == 1 => self.drink(args[0])?,
            "drink" if args.len() == 2 => self.drink_exact(args[0], args[1])?,
            "water" | "jar" if args.is_empty() => water::catalog(&self.registries, &self.state),
            "water" if args.first() == Some(&"gate") => {
                water::gate(&self.registries, &mut self.state, &args[1..])?
            }
            "jar" => water::jar(&self.registries, &mut self.state, args)?,
            "pour" if args.len() == 3 => water::pour(&self.registries, &mut self.state, args)?,
            "pour-down" | "scoop" if args.len() == 2 => {
                water::terrace_transfer(&self.registries, &mut self.state, args, verb == "scoop")?
            }
            "surveys" if args.len() <= 1 => {
                let width = args.first().map_or(Ok(1_usize), |value| {
                    value
                        .parse::<usize>()
                        .map_err(|_| "survey width must be a number")
                })?;
                geology::catalog(&self.registries, &self.state, width)?
            }
            "knowledge" => geology::knowledge_command(&self.registries, &self.state, args)?,
            "prospect" => {
                let result = geology::start(&self.registries, &mut self.state, args)?;
                result + &view::status(&self.registries, &self.state)
            }
            "mine" if args.is_empty() => geology::mining_catalog(&self.registries, &self.state)?,
            "mine" => {
                let order = geology::resolve_mining_order(&self.registries, &self.state, args)?;
                self.execute_mining_order(order)?
            }
            "ore" if args.is_empty() => ore::catalog(&self.registries, &self.state)?,
            "dress" => {
                let order = ore::resolve_dressing_order(&self.registries, &self.state, args)?;
                self.execute_dressing_order(order)?
            }
            "materials" if !args.is_empty() => handbook::search(&self.registries, &args.join(" ")),
            "materials" => {
                "Use 'materials NAME' to inspect authored sources and uses of a commodity.\n"
                    .to_owned()
            }
            "recipes" if args.is_empty() || args == ["all"] => {
                crafting::catalog(&self.registries, &self.state, args == ["all"], None)?
            }
            "recipes" if args.first() == Some(&"find") && args.len() > 1 => crafting::catalog(
                &self.registries,
                &self.state,
                true,
                Some(&args[1..].join(" ")),
            )?,
            "craft" => {
                let started = crafting::start(&self.registries, &mut self.state, args)?;
                started + &view::status(&self.registries, &self.state)
            }
            "gear" if args.is_empty() || args == ["all"] => {
                equipment::catalog(&self.registries, &self.state, args == ["all"], None)?
            }
            "gear" if args.first() == Some(&"find") && args.len() > 1 => equipment::catalog(
                &self.registries,
                &self.state,
                true,
                Some(&args[1..].join(" ")),
            )?,
            "assemble" | "take" | "equip" | "recover" if args.len() == 1 => {
                let index = parse_index(args[0], usize::MAX)?;
                let report = match verb {
                    "assemble" => {
                        equipment::assemble(&self.registries, &mut self.state, index, None, false)
                    }
                    "take" => equipment::take(&self.registries, &mut self.state, index),
                    "equip" => equipment::equip(&self.registries, &mut self.state, index),
                    _ => equipment::recover(&self.registries, &mut self.state, index, None),
                }?;
                report + &view::status(&self.registries, &self.state)
            }
            "assemble" if let [id, "from", source] = args => equipment::assemble(
                &self.registries,
                &mut self.state,
                parse_index(id, usize::MAX)?,
                Some(source),
                false,
            )?,
            "assemble" if matches!(args, [_, "equip"] | [_, "from", _, "equip"]) => {
                let report = equipment::assemble(
                    &self.registries,
                    &mut self.state,
                    parse_index(args[0], usize::MAX)?,
                    args.get(2).copied(),
                    true,
                )?;
                report + &view::status(&self.registries, &self.state)
            }
            "recover" if let [id, "to", target] = args => equipment::recover(
                &self.registries,
                &mut self.state,
                parse_index(id, usize::MAX)?,
                Some(target),
            )?,
            "service" if matches!(args, [_, _] | [_, _, "from", _]) => {
                let report = equipment::ServiceOrder::resolve(&self.registries, &self.state, args)?
                    .start(&self.registries, &mut self.state)?;
                report + &view::status(&self.registries, &self.state)
            }
            "upgrade" if matches!(args, [_, _] | [_, _, "from", _]) => {
                let index = parse_index(args[0], usize::MAX)?;
                let target = args[1]
                    .parse::<u32>()
                    .map_err(|_| "equipment definition ID must be a positive integer")?;
                let report = equipment::upgrade(
                    &self.registries,
                    &mut self.state,
                    index,
                    target,
                    args.get(3).copied(),
                )?;
                report + &view::status(&self.registries, &self.state)
            }
            "plan-at" if args.is_empty() => self.construction_catalog()?,
            "structures" if args.is_empty() => self.structural_members(),
            "gate" if args.len() == 2 => self.timber_gate_action(args)?,
            "support" => self.support_action(args)?,
            "finish-member" | "dismantle-member" | "cancel-plan"
                if args.len() == 1
                    || (verb == "dismantle-member" && args.len() == 3 && args[1] == "to") =>
            {
                let id = args[0]
                    .parse::<u32>()
                    .ok()
                    .filter(|id| *id != 0)
                    .ok_or("structural member ID must be a positive integer")?;
                self.structural_action(
                    verb,
                    deep_hearth::structural::StructuralElementId::new(id),
                    args.get(2).copied(),
                )?
            }
            "plan-at" | "build-at" if (4..=5).contains(&args.len()) => {
                self.build_at_command(args, verb == "plan-at")?
            }
            "tray" => storage::drag_tray(&self.registries, &mut self.state, args)?,
            "ground" if args.is_empty() => storage::ground(&self.registries, &mut self.state)?,
            "storage" if args.is_empty() || args == ["all"] => {
                storage::catalog(&self.registries, &self.state, args == ["all"])?
            }
            "seal-transfer" => storage::sealed_transfer(&self.registries, &mut self.state, args)?,
            "dismantle-store" if args.len() == 1 || args.len() == 3 => {
                storage::dismantle(&self.registries, &mut self.state, args)?
            }
            "workshop" if args.is_empty() => {
                workshop::catalog(&self.registries, &self.state, None)?
            }
            "workshop" if args.first() == Some(&"find") && args.len() > 1 => {
                workshop::catalog(&self.registries, &self.state, Some(&args[1..].join(" ")))?
            }
            "machine" => workshop::start(&self.registries, &mut self.state, args)?,
            "machine-order" => workshop::control(self, args)?,
            "order-charge" => power::order_charge(self, args)?,
            "enclose" => {
                let report = storage::enclose(&self.registries, &mut self.state, args)?;
                report + &storage::catalog(&self.registries, &self.state, false)?
            }
            "place-store" => {
                let report = storage::place(&self.registries, &mut self.state, args)?;
                report + &storage::catalog(&self.registries, &self.state, false)?
            }
            "stash" | "withdraw" if args.len() >= 2 => {
                let container = parse_index(args[0], usize::MAX)?;
                let report = storage::move_stack(
                    &self.registries,
                    &mut self.state,
                    container,
                    &args[1..],
                    verb == "withdraw",
                )?;
                report + &view::inventory(&self.registries, &self.state)?
            }
            "transfer" if args.len() >= 3 => {
                let report = storage::transfer_local(
                    &self.registries,
                    &mut self.state,
                    parse_index(args[0], usize::MAX)?,
                    parse_index(args[1], usize::MAX)?,
                    &args[2..],
                )?;
                report + &view::inventory(&self.registries, &self.state)?
            }
            "fire" if args.is_empty() => fire::catalog(&self.registries, &self.state)?,
            "build-fire" => {
                let report = fire::build(&self.registries, &mut self.state, args)?;
                report + &fire::catalog(&self.registries, &self.state)?
            }
            "upgrade-fire" => {
                let report = fire::upgrade(&self.registries, &mut self.state, args)?;
                report + &fire::catalog(&self.registries, &self.state)?
            }
            "feed-fire" if matches!(args, [_, _, "fill"]) => fire::fill(self, args)?,
            "feed-fire" | "plan-feed-fire" if (2..=3).contains(&args.len()) => fire::fuel(
                &self.registries,
                &mut self.state,
                parse_index(args[0], usize::MAX)?,
                args[1],
                args.get(2).copied(),
                verb == "plan-feed-fire",
            )?,
            "tend-fire" => fire::tend(self, args)?,
            "recover-energy" if args.is_empty() => {
                power::recovery_catalog(&self.registries, &self.state)?
            }
            "recover-energy" if args.len() == 1 || args.len() == 3 => {
                power::recover(&self.registries, &mut self.state, args)?
            }
            "power" => power::command(&self.registries, &mut self.state, args)?,
            "build-power" if args.len() == 1 || matches!(args, [_, "from", _]) => power::build(
                &self.registries,
                &mut self.state,
                args[0],
                args.get(2).copied(),
            )?,
            "upgrade-power" if matches!(args, [_, _] | [_, _, "from", _]) => {
                power::upgrade(&self.registries, &mut self.state, args)?
            }
            "generate" => {
                let report = power::start(&self.registries, &mut self.state, args)?;
                report + &view::status(&self.registries, &self.state)
            }
            "crush" | "separate" | "screen" => {
                let operation = match verb {
                    "crush" => PlayerPoweredOreOperation::Comminution,
                    "separate" => PlayerPoweredOreOperation::Separation,
                    _ => PlayerPoweredOreOperation::Screening,
                };
                powered_ore::command(self, args, operation)?
            }
            "ore-order" => powered_ore::control(self, args)?,
            "smelt" => self.smelt(args)?,
            "thermal" if args.is_empty() => thermal::catalog(&self.registries, &self.state, None)?,
            "thermal" if args.first() == Some(&"find") && args.len() > 1 => {
                thermal::catalog(&self.registries, &self.state, Some(&args[1..].join(" ")))?
            }
            "cooling" if args.is_empty() => cooling::catalog(&self.registries, &self.state)?,
            "wait" => self.wait_local_resource(args)?,
            "build-heat" if args.len() == 1 || matches!(args, [_, "from", _]) => thermal::build(
                &self.registries,
                &mut self.state,
                args[0],
                args.get(2).copied(),
            )?,
            "feed-heat" if (2..=3).contains(&args.len()) => thermal::fuel_command(self, args)?,
            "thermal-order" => thermal::control(self, args)?,
            "handoff" => thermal::handoff_control(self, args)?,
            "heat" => thermal::start(&self.registries, &mut self.state, args)?,
            "drop" if let [stack, amount] = args => {
                storage::drop_loose(&self.registries, &mut self.state, stack, amount)?
            }
            "select" if args.len() == 1 => self.select(args[0])?,
            "empty" if args.is_empty() => self.set_selection(None)?,
            "respawn" if args.is_empty() => self.respawn()?,
            "save" => self.save_command(args)?,
            "quit" if args.is_empty() => return Ok(("Session ended.\n".to_owned(), false)),
            _ => return Err(format!("unknown command or arguments: {line}; type help")),
        };
        Ok((output, true))
    }

    fn work_command(
        &mut self,
        verb: &str,
        args: &[&str],
    ) -> Option<Result<(String, bool), String>> {
        match (verb, args) {
            ("begin", _) => Some(self.begin_aligned(args)),
            ("work", _) => Some(self.work_to_completion(args)),
            ("wait", ["personal"]) => Some(self.wait_personal().map(|output| (output, true))),
            _ => None,
        }
    }

    fn cancel_work(&mut self) -> Result<String, String> {
        let label = self
            .state
            .player_work()
            .active()
            .map(|work| super::activity::label(&self.registries, &self.state, work));
        let stopped = deep_hearth::labor::cancel_player_work(&self.registries, &mut self.state)
            .map_err(|error| error.to_string())?;
        let detail = match stopped {
            deep_hearth::labor::PlayerWork::ManualProduction { job } => format!(
                " Batch #{} paused; inputs, equipment and output reservations retained. Use 'resume-work {}' at a work boundary.",
                job.value(),
                job.value()
            ),
            deep_hearth::labor::PlayerWork::StructuralConstruction { work } => format!(
                " Member #{} remains planned; use 'finish-member {}' to resume construction.",
                work.element().value(),
                work.element().value()
            ),
            deep_hearth::labor::PlayerWork::ManualPower { .. } => {
                " No generation output credited.".to_owned()
            }
            deep_hearth::labor::PlayerWork::EquipmentMaintenance { .. } => {
                " Paid service materials and partial recovery retained.".to_owned()
            }
            _ => String::new(),
        };
        Ok(format!(
            "Stopped {}. Elapsed work costs retained.{detail}\n{}",
            label.expect("successful stop had active work"),
            view::status(&self.registries, &self.state)
        ))
    }

    fn resume_work(&mut self, id: &str) -> Result<String, String> {
        let id = id
            .parse::<u64>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("resume-work requires a positive local production job ID")?;
        let job = deep_hearth::production::ProductionJobId::new(id);
        deep_hearth::production::resume_player_production(&self.registries, &mut self.state, job)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Resumed batch #{id}; retained inputs and remaining work.\n{}",
            view::status(&self.registries, &self.state)
        ))
    }

    fn save_command(&self, args: &[&str]) -> Result<String, String> {
        let (slot, compressed) = match args {
            [slot] => (*slot, false),
            [slot, "compressed"] => (*slot, true),
            _ => return Err("usage: save SLOT [compressed]".to_owned()),
        };
        self.save(slot, compressed)?;
        let format = if compressed { " (compressed)" } else { "" };
        Ok(format!(
            "Saved current validated campaign as {slot}{format}.\n"
        ))
    }

    fn wait_local_resource(&mut self, args: &[&str]) -> Result<String, String> {
        match args {
            ["cool", index] => cooling::wait(self, index),
            ["empty", id] => power::wait_empty(self, id),
            ["charge", id, target] => power::wait_charge(self, id, target),
            ["order", id] => power::wait_order(self, id, None),
            ["order", id, minutes] => power::wait_order(self, id, Some(minutes)),
            ["collect", index, target] => water::wait_collect(self, index, target),
            ["crop", site] => woodland::wait_crop(self, site, None),
            ["crop", site, minutes] => woodland::wait_crop(self, site, Some(minutes)),
            _ => Err(
                "usage: wait cool CONTAINER | wait empty ID | wait charge ID JOULES|fill | wait order ORDER_ID [MINUTES] | wait collect N ML|fill | wait crop SITE [MINUTES]".to_owned(),
            ),
        }
    }

    /// Compose a single personal task with the ordinary interruptible finish wait.
    /// Never select a different production job when admission was interrupted.
    fn work_to_completion(&mut self, args: &[&str]) -> Result<(String, bool), String> {
        let Some((&verb, operands)) = args.split_first() else {
            return Err(WORK_USAGE.to_owned());
        };
        if operands.is_empty()
            || !matches!(
                verb,
                "craft"
                    | "gather"
                    | "prospect"
                    | "mine"
                    | "dress"
                    | "build-at"
                    | "eat"
                    | "meal"
                    | "drink"
            )
            || (matches!(verb, "gather" | "mine" | "dress") && operands.contains(&"repeat"))
        {
            return Err(WORK_USAGE.to_owned());
        }
        // Gathering has a physical admission frame which may also contain an
        // independent pickup, warning or event. Reuse the typed batch watcher
        // rather than swallowing that event into a new wait baseline.
        if verb == "gather" {
            let mut single = args.to_vec();
            let insert = if matches!(args, [.., "to", _]) {
                single.len() - 2
            } else {
                single.len()
            };
            single.insert(insert, "repeat");
            single.insert(insert + 1, "1");
            return self.begin_aligned(&single);
        }
        let (mut report, running) = self.begin_aligned(args)?;
        if self.state.player_work().active().is_some()
            || self.state.logistics().has_pending_direct_action()
        {
            report.push_str(&self.command("wait finish")?.0);
        }
        Ok((report, running))
    }

    /// Opt in to advancing the real clock to a scheduled-work boundary before
    /// using the same validation and commitment path as the ordinary command.
    /// A rejected command may still have spent up to one simulation tick.
    fn begin_aligned(&mut self, args: &[&str]) -> Result<(String, bool), String> {
        let Some((&verb, operands)) = args.split_first() else {
            return Err(BEGIN_USAGE.to_owned());
        };
        if operands.is_empty()
            || !matches!(
                verb,
                "craft"
                    | "gather"
                    | "prospect"
                    | "mine"
                    | "dress"
                    | "build-at"
                    | "heat"
                    | "generate"
                    | "machine"
                    | "crush"
                    | "separate"
                    | "screen"
                    | "smelt"
                    | "service"
                    | "eat"
                    | "meal"
                    | "drink"
            )
            || (matches!(verb, "crush" | "separate" | "screen") && operands[0] == "find")
            || (verb == "smelt" && operands.len() == 1)
        {
            return Err(BEGIN_USAGE.to_owned());
        }
        if self.state.player_work().active().is_some()
            || self.state.logistics().has_pending_direct_action()
        {
            return Err(
                "finish existing work or a queued interaction before beginning a new task"
                    .to_owned(),
            );
        }
        let clock_before = self.state.control_tick().value();
        let scale = deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
        let remainder = clock_before % scale;
        if remainder == 0 {
            // Do not silently turn an aligned exact intake into automatic intake.
            if matches!(verb, "eat" | "meal" | "drink") {
                ExactIntakeOrder::resolve(self, verb, operands)?;
            }
            return self.command(&args.join(" "));
        }

        // Capture physical selections before advancing time. Defer selection
        // errors until alignment finishes so independent events take precedence.
        let order = AlignedOrder::resolve(self, verb, operands);
        let work_location = self.player_position()?;
        let alignment = self.advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            scale - remainder,
            false,
            super::stepping::TimedWaitMode::Work,
        )?;
        let mut report = alignment.output;
        if alignment.stop != super::stepping::TimedStop::HorizonReached {
            report.push_str(
                "Begin interrupted during boundary alignment; requested work was not started.\n",
            );
            return Ok((report, true));
        }
        if self.player_position()? != work_location {
            report.push_str(
                "Begin interrupted: your location changed during boundary alignment; requested work was not started.\n",
            );
            return Ok((report, true));
        }

        let aligned = self.state.control_tick().value() - clock_before;
        match order.and_then(|order| order.start(self, args)) {
            Ok(AlignedStart::Started(started)) => {
                // Keep alignment events but replace the pre-work look and elapsed summary.
                report.truncate(alignment.summary_start);
                report.push_str(&format!(
                    "Begin: advanced {aligned} control ticks to the next work boundary.\n"
                ));
                report.push_str(&started);
                Ok((report, true))
            }
            Ok(AlignedStart::Interrupted(reason)) => {
                report.push_str(reason);
                Ok((report, true))
            }
            Err(error) => Err(format!(
                "begin {verb} rejected after advancing {aligned} control ticks to the next boundary: {error}"
            )),
        }
    }
}

const BEGIN_USAGE: &str = "usage: begin craft|gather|prospect|mine|dress|build-at|heat|generate|machine|crush|separate|screen|smelt|service|eat|meal|drink ... (intake requires exact portions)";
const WORK_USAGE: &str = "usage: work craft|gather|prospect|mine|dress|build-at|eat|meal|drink ... (one task, no repeat; intake requires exact portions)";

enum AlignedStart {
    Started(String),
    Interrupted(&'static str),
}

/// Read-side intent captured before the real clock moves. These are not
/// admission tokens: each order still validates and commits through its owner.
enum AlignedOrder {
    Gathering(GatheringOrder),
    Survey(geology::SurveyOrder),
    Mining(geology::MiningOrder),
    Dressing(ore::DressingOrder),
    Thermal(thermal::ThermalOrder),
    Craft(crafting::ResolvedCraftOrder),
    Construction(deep_hearth::inventory::MaterialStackProjection),
    Generation(power::GenerationOrder),
    Machine(workshop::MachineOrder<deep_hearth::inventory::MaterialStackProjection>),
    PoweredOre(powered_ore::PoweredOreOrder),
    Smelt(smelting::SmeltOrder),
    Service(equipment::ServiceOrder),
    Intake(ExactIntakeOrder),
}

impl AlignedOrder {
    fn resolve(session: &Session, verb: &str, args: &[&str]) -> Result<Self, String> {
        let registries = &session.registries;
        let state = &session.state;
        match verb {
            "gather" => GatheringOrder::resolve(registries, state, args).map(Self::Gathering),
            "prospect" => geology::resolve_survey_order(registries, state, args).map(Self::Survey),
            "mine" => geology::resolve_mining_order(registries, state, args).map(Self::Mining),
            "dress" => ore::resolve_dressing_order(registries, state, args).map(Self::Dressing),
            "heat" => thermal::resolve_thermal_order(registries, state, args).map(Self::Thermal),
            "craft" => crafting::resolve_craft_order(registries, state, args).map(Self::Craft),
            "build-at" if (4..=5).contains(&args.len()) => {
                session.construction_stack(args[0]).map(Self::Construction)
            }
            "generate" => power::resolve_generation(registries, state, args).map(Self::Generation),
            "machine" => workshop::resolve_machine(registries, state, args).map(Self::Machine),
            "crush" | "separate" | "screen" => {
                let operation = match verb {
                    "crush" => PlayerPoweredOreOperation::Comminution,
                    "separate" => PlayerPoweredOreOperation::Separation,
                    _ => PlayerPoweredOreOperation::Screening,
                };
                powered_ore::resolve_order(registries, state, args, operation).map(Self::PoweredOre)
            }
            "smelt" => smelting::resolve_order(registries, state, args).map(Self::Smelt),
            "service" => {
                equipment::ServiceOrder::resolve(registries, state, args).map(Self::Service)
            }
            "eat" | "meal" | "drink" => {
                ExactIntakeOrder::resolve(session, verb, args).map(Self::Intake)
            }
            _ => Err(BEGIN_USAGE.to_owned()),
        }
    }

    fn start(self, session: &mut Session, args: &[&str]) -> Result<AlignedStart, String> {
        let output = match self {
            Self::Gathering(mut order) => {
                if !order.refresh(&session.registries, &session.state)? {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected gathering source or method is no longer available; requested work was not started.\n",
                    ));
                }
                session.execute_gathering_order(order)?
            }
            Self::Survey(order) => {
                order.start(&session.registries, &mut session.state)?
                    + &view::status(&session.registries, &session.state)
            }
            Self::Mining(order) => session.execute_mining_order(order)?,
            Self::Dressing(mut order) => {
                if !order.refresh(&session.registries, &session.state) {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected ore changed during boundary alignment; requested work was not started. Inspect ore again.\n",
                    ));
                }
                session.execute_dressing_order(order)?
            }
            Self::Thermal(mut order) => {
                if !order.refresh(&session.registries, &session.state) {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected thermal feed changed during boundary alignment; requested work was not started. Inspect inventory again.\n",
                    ));
                }
                order.start(&session.registries, &mut session.state)?
            }
            Self::Craft(mut order) => {
                if !order.refresh(&session.registries, &session.state) {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected crafting input changed during boundary alignment; requested work was not started. Inspect recipes again.\n",
                    ));
                }
                order.start(&session.registries, &mut session.state)?
                    + &view::status(&session.registries, &session.state)
            }
            Self::Construction(original) => {
                let same = original
                    .refreshed(&session.registries, &session.state)
                    .ok()
                    .zip(session.construction_stack(args[1]).ok())
                    .is_some_and(|(stack, current)| current == stack);
                if !same {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected construction supply changed during boundary alignment; requested work was not started. Inspect plan-at again.\n",
                    ));
                }
                session.command(&args.join(" "))?.0
            }
            Self::Generation(order) => {
                order.start(&session.registries, &mut session.state)?
                    + &view::status(&session.registries, &session.state)
            }
            Self::Machine(mut order) => {
                if !order.refresh(&session.registries, &session.state) {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected machine feed changed during boundary alignment; requested work was not started. Inspect workshop again.\n",
                    ));
                }
                order.start(&session.registries, &mut session.state)?
            }
            Self::PoweredOre(mut order) => {
                if !order.refresh(&session.registries, &session.state)? {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected powered ore route is no longer available; requested work was not started. Inspect the ore operation again.\n",
                    ));
                }
                session.execute_powered_ore_order(order)?
            }
            Self::Smelt(mut order) => {
                if !order.refresh(&session.registries, &session.state) {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected reaction charge changed during boundary alignment; requested work was not started. Inspect smelt again.\n",
                    ));
                }
                session.execute_smelt_order(order)?
            }
            Self::Intake(order) => {
                let Some(output) = order.start(session)? else {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected food or drink source changed during boundary alignment; intake was not started. Inspect eat or drink again.\n",
                    ));
                };
                output
            }
            Self::Service(order) => {
                if equipment::ServiceOrder::resolve(&session.registries, &session.state, &args[1..])
                    .ok()
                    != Some(order)
                {
                    return Ok(AlignedStart::Interrupted(
                        "Begin interrupted: the selected maintenance equipment or source changed during boundary alignment; requested work was not started. Inspect gear again.\n",
                    ));
                }
                order.start(&session.registries, &mut session.state)?
                    + &view::status(&session.registries, &session.state)
            }
        };
        Ok(AlignedStart::Started(output))
    }
}

pub(super) fn parse_voxel(x: &str, y: &str, z: &str) -> Result<VoxelCoord, String> {
    let coordinate = |value: &str| {
        value
            .parse::<i64>()
            .map_err(|_| "coordinates must be whole voxel coordinates".to_owned())
    };
    Ok(VoxelCoord::new(
        coordinate(x)?,
        coordinate(y)?,
        coordinate(z)?,
    ))
}

pub(super) fn parse_index(text: &str, maximum: usize) -> Result<usize, String> {
    let index: usize = text
        .parse()
        .map_err(|_| "selection must be a 1-based number")?;
    if maximum == 0 {
        return Err("no selections are currently available".to_owned());
    }
    if index == 0 || index > maximum {
        return Err(format!(
            "selection {index} is not available (1..={maximum})"
        ));
    }
    Ok(index)
}

pub(super) const MAX_REPEAT_COUNT: usize = 32;

pub(super) fn parse_repeat_count(text: &str) -> Result<usize, String> {
    let count = text
        .parse::<usize>()
        .map_err(|_| "repeat count must be a whole number")?;
    if !(1..=MAX_REPEAT_COUNT).contains(&count) {
        return Err("repeat count must be between 1 and 32".to_owned());
    }
    Ok(count)
}
