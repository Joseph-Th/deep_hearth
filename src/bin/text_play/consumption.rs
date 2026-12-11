//! Exact carried/local food cohorts and exact-local water commands.

use std::fmt::Write as _;

use super::quantity::{parse_decimal_grams, parse_decimal_ml};
use super::{Session, command::parse_index, stepping::AdmissionWatch, storage, view};
use deep_hearth::core::quantity::{Mass, Volume};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::simulation::{PlayerDirectControlInput, SecondaryControlIntent};
use deep_hearth::survival::{
    FoodStackPortion, LocalDrinkSource, available_local_drink_sources, validate_drink,
    validate_eat_stack_portions,
};
use deep_hearth::{AppState, Registries};

fn sleep_surface(state: &deep_hearth::AppState) -> String {
    use deep_hearth::labor::{SleepSurface, local_sleep_surface};
    let surface = local_sleep_surface(state);
    let (name, hint) = match surface {
        SleepSurface::Ground => (
            "Bare ground",
            " Use 'gear find sleeping platform' to discover a bed.",
        ),
        SleepSurface::Platform => (
            "Timber sleeping platform here",
            " Use 'gear find sleeping platform' to inspect the chip-bedded upgrade.",
        ),
        SleepSurface::BeddedPlatform => ("Chip-bedded sleeping platform here", ""),
    };
    let wetness = state
        .survival()
        .player()
        .map_or(0, |player| player.wetness_ppm());
    let cooling = surface.cooling_reduction_ppm(wetness) / 10_000;
    format!(
        "{name}: restorative sleep removes {} wake-debt ticks per tick; while sleeping, generated-air cooling reduced by {cooling}% at current dampness.{hint}",
        surface.recovery_rate()
    )
}

fn sleep_fire_warning(session: &Session, duration: deep_hearth::core::time::TickSpan) -> String {
    let first_loss = deep_hearth::energy::project_player_nearby_warmth_loss_horizon(
        &session.registries,
        &session.state,
    )
    .map(|ticks| ticks.value());
    match first_loss {
        Some(ticks) if ticks < duration.value() => format!(
            "\nWarning: at current charge, a nearby fire may stop providing warmth in about {}, before this sleep ends. Reassess when the wait stops; use 'wake' before tending fuel.",
            view::runway_label(Some(ticks))
        ),
        _ => String::new(),
    }
}

fn sleep_cold_warning(session: &Session, duration: deep_hearth::core::time::TickSpan) -> String {
    if !deep_hearth::energy::project_player_nearby_warmth_sources(
        &session.registries,
        &session.state,
    )
    .is_empty()
    {
        return String::new();
    }
    let Some(runway) = deep_hearth::survival::assess_player_unheated_comfort_runway(
        &session.registries,
        &session.state,
    ) else {
        return String::new();
    };
    let Some(ticks) = runway
        .current()
        .filter(|ticks| ticks.value() <= duration.value())
    else {
        return String::new();
    };
    let timing = if ticks.is_zero() {
        "now".to_owned()
    } else {
        format!("in about {}", view::runway_label(Some(ticks.value())))
    };
    format!(
        "\nWarning: without local heat, cold warning {timing} by sleep end at current exposure. Weather may change; inspect 'fire' for warmth and use 'wake' before tending fuel or moving."
    )
}

fn sleep_provision_warning(
    session: &Session,
    duration: deep_hearth::core::time::TickSpan,
) -> String {
    let Some(runway) = deep_hearth::survival::assess_player_resting_provision_runway(
        &session.registries,
        &session.state,
    ) else {
        return String::new();
    };
    let mut output = String::new();
    for (label, horizon, remedy) in [
        ("hunger", runway.hungry_in(), "eat"),
        ("thirst", runway.thirsty_in(), "drink"),
    ] {
        if let Some(ticks) = horizon.filter(|ticks| ticks.value() <= duration.value()) {
            let timing = if ticks.is_zero() {
                "now".to_owned()
            } else {
                format!("in about {}", view::runway_label(Some(ticks.value())))
            };
            let _ = write!(
                output,
                "\nWarning: at resting consumption, {label} warning {timing}, by sleep end. Rest will not be restorative while this warning persists; use 'wake' to {remedy}."
            );
        }
    }
    output
}

/// An exact intake request captures physical sources, never display row numbers,
/// before boundary alignment. The ordinary intake validators still own admission.
pub(super) enum ExactIntakeOrder {
    Meal(Vec<(MaterialStackProjection, Mass)>),
    Drink(LocalDrinkSource, Volume),
}

fn meal_portions<'a>(
    inventory: &'a PlayerInventoryProjection,
    args: &[&str],
) -> Result<Vec<FoodStackPortion<'a>>, String> {
    if args.is_empty() || args.len() % 2 != 0 {
        return Err("usage: meal STACK GRAMS [STACK GRAMS ...] (one stockpile)".to_owned());
    }
    args.chunks_exact(2)
        .map(|pair| {
            Ok(FoodStackPortion::new(
                storage::stack(inventory, pair[0])?,
                parse_decimal_grams(pair[1], "meal portion")?,
            ))
        })
        .collect()
}

fn eat_selection<'a>(
    registries: &Registries,
    inventory: &'a PlayerInventoryProjection,
    args: &[&str],
) -> Result<(&'a MaterialStackProjection, Option<Mass>), String> {
    let selection = args.join(" ");
    let (stack, portion) = if selection.contains(':') {
        (storage::stack(inventory, &selection)?, None)
    } else {
        storage::resolve_stack_amount(
            registries,
            inventory.carried().stacks(),
            args,
            "meal portion",
        )
        .map_err(|error| format!("{error}; use eat to inspect food and exact row choices"))?
    };
    if registries.survival().get_food(stack.commodity()).is_none() {
        let name = registries
            .materials()
            .commodity_name(stack.commodity())
            .unwrap_or("unidentified material");
        return Err(format!(
            "stack {selection} ({name}) is not edible; use eat to inspect food stacks"
        ));
    }
    Ok((stack, portion))
}

fn drink_selection(
    registries: &Registries,
    state: &AppState,
    index: &str,
) -> Result<LocalDrinkSource, String> {
    let sources = available_local_drink_sources(registries, state).collect::<Vec<_>>();
    let index = parse_index(index, sources.len())
        .map_err(|error| format!("{error}; inspect 'drink' for local choices and visible water"))?;
    Ok(sources[index - 1])
}

impl ExactIntakeOrder {
    pub(super) fn resolve(session: &Session, verb: &str, args: &[&str]) -> Result<Self, String> {
        if verb == "drink" {
            let [index, amount] = args else {
                return Err("usage: begin drink SOURCE ML".to_owned());
            };
            return Ok(Self::Drink(
                drink_selection(&session.registries, &session.state, index)?,
                parse_decimal_ml(amount, "drink portion")?,
            ));
        }
        let inventory = project_player_inventory(&session.registries, &session.state)
            .map_err(|error| error.to_string())?;
        let portions = if verb == "meal"
            || matches!(args, [stack, _] if stack.contains(':') || stack.bytes().all(|byte| byte.is_ascii_digit()))
        {
            meal_portions(&inventory, args)?
        } else {
            let (stack, mass) = eat_selection(&session.registries, &inventory, args)?;
            let mass = mass.ok_or("begin eat requires an exact gram portion; use eat STACK or eat NAME for automatic intake")?;
            vec![FoodStackPortion::new(stack, mass)]
        };
        Ok(Self::Meal(
            portions
                .into_iter()
                .map(|p| (p.stack().clone(), p.mass()))
                .collect(),
        ))
    }

    pub(super) fn start(self, session: &mut Session) -> Result<Option<String>, String> {
        match self {
            Self::Meal(mut portions) => {
                for (stack, _) in &mut portions {
                    let Ok(current) = stack.refreshed(&session.registries, &session.state) else {
                        return Ok(None);
                    };
                    *stack = current;
                }
                let portions = portions
                    .iter()
                    .map(|(stack, mass)| FoodStackPortion::new(stack, *mass))
                    .collect::<Vec<_>>();
                session.start_meal(&portions).map(Some)
            }
            Self::Drink(source, volume) => {
                if !available_local_drink_sources(&session.registries, &session.state).any(
                    |current| {
                        current.store() == source.store() && current.fluid() == source.fluid()
                    },
                ) {
                    return Ok(None);
                }
                session.start_drink(source, volume).map(Some)
            }
        }
    }
}

impl Session {
    pub(super) fn sleep(&mut self, args: &[&str]) -> Result<String, String> {
        use deep_hearth::core::time::TickSpan;
        use deep_hearth::labor::{SleepError, validate_start_player_sleep};
        let [minutes] = args else {
            if !args.is_empty() {
                return Err("usage: sleep MINUTES (1-480)".to_owned());
            }
            return Ok(format!(
                "{}\nSleep on fixed ground: use 'wait boundary' to settle, then sleep MINUTES (1-480); 'wait finish' advances up to an hour, 'wake' ends sleep. Warmth, food and water are required for restorative rest; all world systems keep running. {}\n",
                view::status(&self.registries, &self.state),
                sleep_surface(&self.state)
            ));
        };
        let minutes = minutes
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=480).contains(n))
            .ok_or("sleep requires 1-480 whole minutes")?;
        let duration = TickSpan::new((minutes * 50).div_ceil(3));
        validate_start_player_sleep(&self.registries, &self.state, duration)
            .map_err(|error| match error {
                SleepError::Work(work) => super::errors::work_blocker(&work),
                other => other.to_string(),
            })?
            .commit(&mut self.state)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Sleeping for {}. Use 'wait finish' to advance, or 'wake' to stop. {}{}{}{}\n",
            super::activity::gathering_duration(duration.value()),
            sleep_surface(&self.state),
            sleep_fire_warning(self, duration),
            sleep_cold_warning(self, duration),
            sleep_provision_warning(self, duration)
        ))
    }

    pub(super) fn wake(&mut self) -> Result<String, String> {
        deep_hearth::labor::wake_player(&mut self.state).map_err(|error| error.to_string())?;
        Ok(format!(
            "Woke from sleep.\n{}",
            view::status(&self.registries, &self.state)
        ))
    }

    pub(super) fn eat_command(&mut self, args: &[&str]) -> Result<String, String> {
        match args {
            [] => view::food_options(&self.registries, &self.state),
            [stack, _]
                if stack.contains(':') || stack.bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                self.meal(args)
            }
            _ => self.eat(args),
        }
    }

    /// Exact portions use the ordinary scheduled-work boundary. Keep the
    /// automatic direct-control action unchanged for the short eat/drink verbs.
    pub(super) fn meal(&mut self, args: &[&str]) -> Result<String, String> {
        let inventory = project_player_inventory(&self.registries, &self.state)
            .map_err(|error| error.to_string())?;
        let portions = meal_portions(&inventory, args)?;
        self.start_meal(&portions)
    }

    fn start_meal(&mut self, portions: &[FoodStackPortion<'_>]) -> Result<String, String> {
        let outcome = validate_eat_stack_portions(&self.registries, &self.state, portions)
            .map_err(super::errors::work_start_error)?
            .commit(&mut self.state)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Eating {} g from selected portions.\n{}",
            view::grams(outcome.total_mass()),
            view::status(&self.registries, &self.state)
        ))
    }

    pub(super) fn drink_exact(&mut self, index: &str, amount: &str) -> Result<String, String> {
        let volume = parse_decimal_ml(amount, "drink portion")?;
        let source = drink_selection(&self.registries, &self.state, index)?;
        self.start_drink(source, volume)
    }

    fn start_drink(&mut self, source: LocalDrinkSource, volume: Volume) -> Result<String, String> {
        let outcome = validate_drink(&self.registries, &self.state, source.store(), volume)
            .map_err(super::errors::work_start_error)?
            .commit(&mut self.state)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Drinking {} mL from selected source.\n{}",
            view::milliliters(outcome.volume()),
            view::status(&self.registries, &self.state)
        ))
    }

    fn eat(&mut self, args: &[&str]) -> Result<String, String> {
        let inventory = project_player_inventory(&self.registries, &self.state)
            .map_err(|error| error.to_string())?;
        let (stack, portion) = eat_selection(&self.registries, &inventory, args)?;
        if let Some(mass) = portion {
            return self.start_meal(&[FoodStackPortion::new(stack, mass)]);
        }
        let mut output = String::new();
        // A boundary frame settles the slow owners before consuming input.
        // Advance that frame first, then reobserve the exact selected cohort.
        // Never reinterpret its row number after other inventory changes.
        let choice = if self
            .state
            .control_tick()
            .checked_next()
            .is_some_and(|tick| tick.is_simulation_boundary())
        {
            let watch = AdmissionWatch::capture(self);
            let report = self.step(PlayerDirectControlInput::NEUTRAL, &mut output)?;
            if report.interrupts_wait(false) || watch.changed(self, None, &mut output)? {
                output.push_str(
                    "Eating not started: alignment interrupted by an event or changed condition.\n",
                );
                output.push_str(&view::look(&self.registries, &self.state, None));
                return Ok(output);
            }
            match stack.refreshed(&self.registries, &self.state) {
                Ok(current) => current.choice(),
                Err(error) => {
                    let _ = writeln!(
                        output,
                        "Food selection changed: {error}. Inspect inventory and select again."
                    );
                    return Ok(output);
                }
            }
        } else {
            stack.choice()
        };
        output.push_str(
            &self.advance_one(
                PlayerDirectControlInput::NEUTRAL
                    .with_secondary(SecondaryControlIntent::eat_stack(choice)),
            )?,
        );
        Ok(output)
    }

    pub(super) fn drink(&mut self, index: &str) -> Result<String, String> {
        let source = drink_selection(&self.registries, &self.state, index)?;
        self.advance_one(
            PlayerDirectControlInput::NEUTRAL
                .with_secondary(SecondaryControlIntent::drink_source(source.store())),
        )
    }
}
