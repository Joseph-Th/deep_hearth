//! Exact physical food cohorts and local drink sources, over survival admission.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{FORM_FIRED_CROCK, FORM_FOOD, MATERIAL_BERRIES, MATERIAL_CLAY};
use deep_hearth::core::quantity::{Mass, Temperature, Volume};
use deep_hearth::core::time::{DayPhase, TickSpan};
use deep_hearth::energy::project_player_nearby_warmth_loss_horizon;
use deep_hearth::fluid::{FluidContents, FluidStoreId};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::labor::{PlayerWork, validate_start_player_sleep, wake_player};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::CommodityKey;
use deep_hearth::survival::{
    DrinkError, DrinkStoreToTargetError, EatError, EatStackPortionsError, EatStackToTargetError,
    FoodCategory, FoodFreshness, FoodStackPortion, PlayerRestingProvisionRunway,
    assess_food_stack_freshness, assess_player_resting_provision_runway,
    assess_player_sleep_cold_warning, assess_survival, available_local_drink_sources,
    validate_drink, validate_drink_store_to_full, validate_eat_stack_portions,
    validate_eat_stack_to_full,
};

#[path = "den_menu.rs"]
mod den_menu;

pub(super) enum ProvisionAction {
    Den(den_menu::DenAction),
    Sleep(TickSpan),
    WatchDaylight(DayPhase),
    Wake,
    Eat(MaterialStackProjection),
    Meal(MealDraft),
    Drink {
        store: FluidStoreId,
        contents: FluidContents,
    },
}

impl ProvisionAction {
    pub(super) fn exact_quantity(&self) -> Option<super::ExactQuantity> {
        match self {
            Self::Eat(_) => Some(super::ExactQuantity::Grams),
            Self::Drink { .. } => Some(super::ExactQuantity::Milliliters),
            Self::Sleep(_) | Self::WatchDaylight(_) | Self::Wake | Self::Den(_) | Self::Meal(_) => {
                None
            }
        }
    }

    pub(super) fn needs_boundary(&self) -> bool {
        !matches!(self, Self::WatchDaylight(_) | Self::Wake | Self::Den(_))
    }

    pub(super) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        let Self::Eat(stack) = self else {
            return Err("Select food".to_owned());
        };
        let outcome = validate_eat_stack_portions(
            &scene.registries,
            &scene.state,
            &[FoodStackPortion::new(stack, mass)],
        )
        .map_err(|e| match e {
            EatStackPortionsError::Eat(error) => exact_meal_blocker(&error),
            other => other.to_string(),
        })?
        .commit(&mut scene.state)
        .map_err(|e| e.to_string())?;
        Ok(format!("Eating {} g", grams(outcome.total_mass())))
    }

    pub(super) fn execute_exact_volume(
        &self,
        scene: &mut Scene,
        volume: Volume,
    ) -> Result<String, String> {
        let Self::Drink { store, contents } = self else {
            return Err("Select water".to_owned());
        };
        if scene
            .state
            .fluid()
            .get_store(*store)
            .and_then(|s| s.contents())
            != Some(*contents)
        {
            return Err("Water source changed; inspect it again".to_owned());
        }
        let outcome = validate_drink(&scene.registries, &scene.state, *store, volume)
            .map_err(|e| exact_drink_blocker(&e))?
            .commit(&mut scene.state)
            .map_err(|e| e.to_string())?;
        Ok(format!("Drinking {} mL", ml(outcome.volume())))
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Den(action) => action.execute(scene),
            Self::WatchDaylight(_) => Err("Arm a daylight watch through live controls".to_owned()),
            Self::Sleep(duration) => {
                let _ = validate_start_player_sleep(reg, state, *duration)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                let warning = sleep_heat_warning(
                    project_player_nearby_warmth_loss_horizon(reg, state),
                    *duration,
                ) + &sleep_provision_warning(
                    assess_player_resting_provision_runway(reg, state),
                    *duration,
                ) + &sleep_cold_warning(
                    assess_player_sleep_cold_warning(reg, state, *duration),
                    *duration,
                );
                Ok(format!("Sleeping{warning}; open L to wake"))
            }
            Self::Wake => {
                wake_player(state).map_err(|e| e.to_string())?;
                Ok("Woke from sleep".to_owned())
            }
            Self::Meal(draft) => draft.execute(scene),
            Self::Eat(stack) => {
                let plan = validate_eat_stack_to_full(reg, state, stack)
                    .map_err(|e| meal_blocker(&e))?
                    .ok_or("Food and this dietary reserve already full")?;
                let outcome = plan.commit(state).map_err(|e| e.to_string())?;
                let name = reg
                    .materials()
                    .commodity_name(stack.commodity())
                    .unwrap_or("food");
                Ok(format!("Eating {} g {name}", grams(outcome.total_mass())))
            }
            Self::Drink { store, contents } => {
                if state.fluid().get_store(*store).and_then(|s| s.contents()) != Some(*contents) {
                    return Err("Water source changed; inspect it again".to_owned());
                }
                let plan = validate_drink_store_to_full(reg, state, *store)
                    .map_err(|e| drink_blocker(&e))?
                    .ok_or("Hydration already full")?;
                let outcome = plan.commit(state).map_err(|e| e.to_string())?;
                Ok(format!("Drinking {} mL", ml(outcome.volume())))
            }
        }
    }
}

/// A paused menu's explicit food choices. No reservations or time advance
/// occur until the player serves the entire meal through survival admission.
#[derive(Clone, Default)]
pub(crate) struct MealDraft {
    portions: Vec<(MaterialStackProjection, Mass)>,
}

impl MealDraft {
    pub(crate) fn add(
        &mut self,
        stack: &MaterialStackProjection,
        mass: Mass,
    ) -> Result<String, String> {
        if self
            .portions
            .first()
            .is_some_and(|(first, _)| first.stockpile() != stack.stockpile())
        {
            return Err(
                "Meal portions must share one stockpile; clear draft or transfer food first"
                    .to_owned(),
            );
        }
        if let Some((_, amount)) = self.portions.iter_mut().find(|(old, _)| old == stack) {
            *amount = mass;
        } else {
            if self.portions.len() == 16 {
                return Err("Meal draft has 16 portions; edit one or clear it".to_owned());
            }
            self.portions.push((stack.clone(), mass));
        }
        Ok("Portion set; Y adds/edits food, Home then Enter serves, Delete clears".to_owned())
    }

    fn plan(&self, scene: &Scene) -> Result<deep_hearth::survival::ValidatedEat, String> {
        let portions: Vec<_> = self
            .portions
            .iter()
            .map(|(stack, mass)| FoodStackPortion::new(stack, *mass))
            .collect();
        validate_eat_stack_portions(&scene.registries, &scene.state, &portions).map_err(|error| {
            match error {
                EatStackPortionsError::Eat(error) => exact_meal_blocker(&error),
                other => other.to_string(),
            }
        })
    }

    fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let outcome = self
            .plan(scene)?
            .commit(&mut scene.state)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Eating {} g mixed meal",
            grams(outcome.total_mass())
        ))
    }

    pub(crate) fn rows(&self, scene: &Scene) -> Vec<CraftRow> {
        let icon = Icon::Material(CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD));
        if self.portions.is_empty() {
            return vec![CraftRow {
                label: "Mixed meal | select food, Y sets portion; Home to serve".to_owned(),
                icon,
                action: None,
            }];
        }
        let status = self.plan(scene);
        let hint = match &status {
            Ok(plan) => format!("{}g | ready", grams(plan.outcome().total_mass())),
            Err(error) => format!("blocked: {error}"),
        };
        let mut rows = vec![CraftRow {
            label: format!(
                "Serve mixed meal: {} portions | {hint}",
                self.portions.len()
            ),
            icon,
            action: status
                .ok()
                .map(|_| Action::Provision(ProvisionAction::Meal(self.clone()))),
        }];
        for (stack, mass) in &self.portions {
            let name = scene
                .registries
                .materials()
                .commodity_name(stack.commodity())
                .unwrap_or("food");
            rows.push(CraftRow {
                label: format!("  Draft: {}g {name}", grams(*mass)),
                icon: Icon::Material(stack.commodity()),
                action: None,
            });
        }
        rows.push(CraftRow {
            label: "Y on food to add/edit; Delete clears all portions".to_owned(),
            icon,
            action: None,
        });
        rows
    }
}

fn decimal_thousandths(value: u64) -> String {
    if value % 1000 == 0 {
        format!("{}", value / 1000)
    } else {
        format!("{}.{:03}", value / 1000, value % 1000)
    }
}
fn grams(mass: Mass) -> String {
    decimal_thousandths(mass.milligrams())
}
fn ml(volume: Volume) -> String {
    decimal_thousandths(volume.microliters())
}

fn celsius(temperature: Temperature) -> f64 {
    f64::from(temperature.millikelvin()) / 1000.0 - 273.15
}

fn meal_blocker(error: &EatStackToTargetError) -> String {
    match error {
        EatStackToTargetError::Eat(error) => exact_meal_blocker(error),
        _ => error.to_string(),
    }
}

fn exact_meal_blocker(error: &EatError) -> String {
    match error {
        EatError::SimulationBoundary(_) => "press B to settle".to_owned(),
        EatError::PlayerBusy { .. } => "finish current work".to_owned(),
        EatError::Spoiled { .. } => "spoiled; cannot eat".to_owned(),
        EatError::TemperatureOutsideConsumptionRange {
            temperature,
            minimum,
            maximum,
            ..
        } => format!(
            "{:.3}C; needs {:.3}-{:.3}C",
            celsius(*temperature),
            celsius(*minimum),
            celsius(*maximum)
        ),
        EatError::MealMassBelowIntakeMinimum { mass, minimum } => {
            format!(
                "Meal {} g below minimum {} g",
                grams(*mass),
                grams(*minimum)
            )
        }
        EatError::MealMassExceedsIntakeLimit { mass, maximum } => {
            format!(
                "Meal {} g exceeds limit {} g",
                grams(*mass),
                grams(*maximum)
            )
        }
        _ => error.to_string(),
    }
}

fn drink_blocker(error: &DrinkStoreToTargetError) -> String {
    match error {
        DrinkStoreToTargetError::Drink(error) => exact_drink_blocker(error),
        _ => error.to_string(),
    }
}

fn exact_drink_blocker(error: &DrinkError) -> String {
    match error {
        DrinkError::SimulationBoundary(_) => "press B to settle".to_owned(),
        DrinkError::PlayerBusy { .. } => "finish current work".to_owned(),
        DrinkError::DrinkVolumeBelowIntakeMinimum { volume, minimum } => {
            format!("Drink {} mL below minimum {} mL", ml(*volume), ml(*minimum))
        }
        DrinkError::DrinkVolumeExceedsIntakeLimit { volume, maximum } => {
            format!("Drink {} mL exceeds limit {} mL", ml(*volume), ml(*maximum))
        }
        DrinkError::InsufficientVolume {
            available,
            requested,
            ..
        } => {
            format!(
                "Source has {} mL; requested {} mL",
                ml(*available),
                ml(*requested)
            )
        }
        _ => error.to_string(),
    }
}

fn freshness(scene: &Scene, stack: &MaterialStackProjection) -> String {
    match assess_food_stack_freshness(&scene.registries, &scene.state, stack) {
        Ok(FoodFreshness::Fresh { remaining, .. }) => {
            let minutes = remaining.value().saturating_mul(36).div_ceil(600);
            if minutes >= 60 {
                format!("fresh {}h {}m", minutes / 60, minutes % 60)
            } else {
                format!("fresh {minutes}m")
            }
        }
        Ok(FoodFreshness::Spoiled { .. }) => "spoiled".to_owned(),
        Err(_) => "freshness unavailable".to_owned(),
    }
}

fn food_row(scene: &Scene, stack: &MaterialStackProjection, location: &str) -> Option<CraftRow> {
    let reg = &scene.registries;
    let state = &scene.state;
    let food = reg.survival().get_food(stack.commodity())?;
    let name = reg
        .materials()
        .commodity_name(stack.commodity())
        .unwrap_or("food");
    let status = validate_eat_stack_to_full(reg, state, stack);
    let hint = match &status {
        Ok(Some(plan)) => format!("eat {}g", grams(plan.outcome().total_mass())),
        Ok(None) => "satisfied".to_owned(),
        Err(error) => meal_blocker(error),
    };
    let fresh = freshness(scene, stack);
    Some(CraftRow {
        label: format!(
            "{location} {name} {}g | {hint} | {fresh} {:?}",
            grams(stack.mass()),
            food.category()
        ),
        icon: Icon::Material(stack.commodity()),
        action: status
            .ok()
            .map(|_| Action::Provision(ProvisionAction::Eat(stack.clone()))),
    })
}

fn water_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let icon = Icon::Material(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK));
    if let Some(snow) =
        deep_hearth::world::assess_player_local_snowpack(state).filter(|snow| !snow.is_zero())
    {
        rows.push(CraftRow {
            label: format!("Basin snow {}mL equiv | frozen", ml(snow)),
            icon,
            action: None,
        });
    }
    if deep_hearth::world::assess_player_local_natural_spring(state)
        .is_some_and(|volume| volume.is_zero())
    {
        rows.push(CraftRow {
            label: "Dry spring basin here | 0mL | T to watch possible recharge".to_owned(),
            icon,
            action: None,
        });
    }
    let mut sources = available_local_drink_sources(reg, state).peekable();
    if sources.peek().is_none() {
        rows.push(CraftRow {
            label: "No drinkable water here | T: jars, rain collection".to_owned(),
            icon,
            action: None,
        });
    }
    for source in sources {
        let record = state
            .fluid()
            .get_store(source.store())
            .expect("observed water source");
        let contents = record.contents().expect("observed contents");
        let kind = if record.is_stone_water_bank() {
            "Stationary stone water bank"
        } else if state.logistics().carried_water_jar() == Some(source.store()) {
            "Carried jar"
        } else if record.is_water_jar() {
            "Ground jar"
        } else {
            "Local water"
        };
        let status = validate_drink_store_to_full(reg, state, source.store());
        let hint = match &status {
            Ok(Some(plan)) => format!("drink {}mL", ml(plan.outcome().volume())),
            Ok(None) => "hydration full".to_owned(),
            Err(error) => drink_blocker(error),
        };
        rows.push(CraftRow {
            label: format!(
                "{kind} #{} {}mL | {hint} | {:.1} C",
                source.store().value(),
                ml(source.available_volume()),
                celsius(source.temperature())
            ),
            icon,
            action: status.ok().map(|_| {
                Action::Provision(ProvisionAction::Drink {
                    store: source.store(),
                    contents,
                })
            }),
        });
    }
}

fn sleep_heat_warning(horizon: Option<TickSpan>, duration: TickSpan) -> String {
    match horizon {
        Some(ticks) if ticks.value() < duration.value() => {
            format!(
                " | fire may go out in {}",
                super::duration_label(Some(ticks))
            )
        }
        _ => String::new(),
    }
}

fn sleep_cold_warning(horizon: Option<TickSpan>, duration: TickSpan) -> String {
    match horizon.filter(|ticks| ticks.value() <= duration.value()) {
        Some(ticks) if ticks.is_zero() => " | unheated cold now".to_owned(),
        Some(ticks) => format!(
            " | unheated cold in ~{}",
            super::duration_label(Some(ticks))
        ),
        None => String::new(),
    }
}

fn sleep_provision_warning(
    runway: Option<PlayerRestingProvisionRunway>,
    duration: TickSpan,
) -> String {
    let Some(runway) = runway else {
        return String::new();
    };
    let mut output = String::new();
    for (label, horizon) in [
        ("hunger", runway.hungry_in()),
        ("thirst", runway.thirsty_in()),
    ] {
        if let Some(ticks) = horizon.filter(|ticks| ticks.value() <= duration.value()) {
            if ticks.is_zero() {
                output.push_str(&format!(" | {label} now"));
            } else {
                output.push_str(&format!(
                    " | {label} in {}",
                    super::duration_label(Some(ticks))
                ));
            }
        }
    }
    output
}

fn sleep_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let state = &scene.state;
    let Some(player) = state.survival().player() else {
        return;
    };
    let icon = Icon::Material(CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD));
    let minutes = player.wake_debt_ticks().saturating_mul(36).div_ceil(600);
    rows.push(CraftRow {
        label: format!(
            "Wake debt {}h {}m{}",
            minutes / 60,
            minutes % 60,
            if player.is_fatigued() {
                " | fatigued"
            } else {
                ""
            }
        ),
        icon,
        action: None,
    });
    if matches!(
        state.player_work().active(),
        Some(PlayerWork::Sleeping { .. })
    ) {
        rows.push(CraftRow {
            label: "Wake from sleep".to_owned(),
            icon,
            action: Some(Action::Provision(ProvisionAction::Wake)),
        });
        return;
    }
    use deep_hearth::labor::{SleepSurface, local_sleep_surface};
    let surface = local_sleep_surface(state);
    let name = match surface {
        SleepSurface::Ground => "Ground",
        SleepSurface::Platform => "Platform",
        SleepSurface::BeddedPlatform => "Bedded platform",
    };
    rows.push(CraftRow {
        label: format!("Rest recovery: {name} {}x", surface.recovery_rate()),
        icon,
        action: None,
    });
    if surface != SleepSurface::Ground {
        rows.push(CraftRow {
            label: format!(
                "Sleep insulation: {}% less cooling at current dampness",
                surface.cooling_reduction_ppm(player.wetness_ppm()) / 10_000
            ),
            icon,
            action: None,
        });
    }
    if let Some(weather) = deep_hearth::world::assess_player_weather(&scene.registries, state) {
        let interception = weather.precipitation_interception_ppm(&scene.registries, state);
        if (1..1_000_000).contains(&interception) {
            rows.push(CraftRow {
                label: format!(
                    "Living canopy: {}% rain/snow intercepted | partial refuge",
                    interception / 10_000
                ),
                icon,
                action: None,
            });
        }
    }
    let fire_horizon = project_player_nearby_warmth_loss_horizon(&scene.registries, state);
    let provisions = assess_player_resting_provision_runway(&scene.registries, state);
    // A shorter sleep shares the same thermal trajectory until its end.
    let cold_horizon =
        assess_player_sleep_cold_warning(&scene.registries, state, TickSpan::new(8000));
    for hours in [1, 4, 8] {
        let duration = TickSpan::new(hours * 1000);
        let status = validate_start_player_sleep(&scene.registries, state, duration);
        let hint = match &status {
            Ok(_) => "ready".to_owned(),
            Err(deep_hearth::labor::SleepError::Work(
                deep_hearth::labor::PlayerWorkStartError::SimulationBoundary(_),
            )) => "press B to settle".to_owned(),
            Err(error) => error.to_string(),
        };
        rows.push(CraftRow {
            label: format!(
                "Sleep {hours}h | {hint}{}{}{}",
                sleep_provision_warning(provisions, duration),
                sleep_heat_warning(fire_horizon, duration),
                sleep_cold_warning(cold_horizon, duration)
            ),
            icon,
            action: status
                .ok()
                .map(|_| Action::Provision(ProvisionAction::Sleep(duration))),
        });
    }
}

impl CraftRow {
    pub(crate) fn daylight_watch_phase(&self) -> Option<DayPhase> {
        match &self.action {
            Some(Action::Provision(ProvisionAction::WatchDaylight(phase))) => Some(*phase),
            _ => None,
        }
    }
}

fn daylight_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let calendar = scene.registries.core().calendar();
    let now = scene.state.tick();
    let blocker = crate::live::local_watch_start_blocker(scene);
    let icon = Icon::Material(CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD));
    for phase in [
        DayPhase::Morning,
        DayPhase::Afternoon,
        DayPhase::Evening,
        DayPhase::Night,
    ] {
        let Some(span) = calendar.ticks_until_day_phase(now, phase) else {
            continue;
        };
        let rejection = if span.is_zero() {
            Some("already here")
        } else if now.checked_add_executable_span(span).is_none() {
            Some("beyond clock range")
        } else {
            blocker
        };
        let status = rejection.map_or_else(
            || format!("{} | ready", super::duration_label(Some(span))),
            str::to_owned,
        );
        rows.push(CraftRow {
            label: format!("Watch until {phase:?} (awake) | {status}"),
            icon,
            action: rejection
                .is_none()
                .then_some(Action::Provision(ProvisionAction::WatchDaylight(phase))),
        });
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if let Some(assessment) = assess_survival(&scene.registries, &scene.state) {
        let (food, water) = assessment.reserve_percentages(&scene.registries);
        let diet = assessment.nutrition();
        let icon = Icon::Material(CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD));
        rows.push(CraftRow {
            label: format!(
                "Food {food}% | Water {water}% | Diet quality {}%",
                assessment.diet_quality_ppm() / 10_000
            ),
            icon,
            action: None,
        });
        rows.push(CraftRow {
            label: format!(
                "Diet: Grain {}% | Fruit {}% | Protein {}%",
                diet.get(FoodCategory::Grain) / 10_000,
                diet.get(FoodCategory::Fruit) / 10_000,
                diet.get(FoodCategory::Protein) / 10_000
            ),
            icon,
            action: None,
        });
    }
    for (i, stack) in inventory.carried().stacks().iter().enumerate() {
        if let Some(row) = food_row(scene, stack, &format!("P{}", i + 1)) {
            rows.push(row);
        }
    }
    for container in inventory.local_containers() {
        for (i, stack) in container.stacks().iter().enumerate() {
            if let Some(row) = food_row(
                scene,
                stack,
                &format!("#{}:{}", container.stockpile().value(), i + 1),
            ) {
                rows.push(row);
            }
        }
    }
    water_rows(scene, &mut rows);
    den_menu::append_rows(scene, &mut rows);
    sleep_rows(scene, &mut rows);
    daylight_rows(scene, &mut rows);
    rows
}
