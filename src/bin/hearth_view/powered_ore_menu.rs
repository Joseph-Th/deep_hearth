//! Powered ore preparation over the shared actor-local production catalog.

use super::{Action, CraftRow, geology_menu::grams, power_menu::joules};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    PlayerPoweredOreChargeNeed, PlayerPoweredOreOperation, PlayerPoweredOreOption,
    PlayerPoweredOreOptionError, player_local_powered_ore_catalog,
    validate_start_player_powered_ore_option_routed,
};
use deep_hearth::production::{
    LocalOrderError, ProductionOccupancyRelease, SingleFeedOrder, StartPlayerProcessError,
    StartProcessError, ValidatedStartProcess, cancel_powered_ore_order,
    powered_ore_order_feed_limit, project_player_local_production_jobs, resume_powered_ore_order,
    start_powered_ore_order, validate_resume_powered_ore_order,
};

#[derive(Clone)]
pub(super) struct Order {
    option: PlayerPoweredOreOption,
    secondary: Option<StockpileId>,
}

impl Order {
    fn validate(
        &self,
        scene: &Scene,
        mass: Mass,
    ) -> Result<ValidatedStartProcess, PlayerPoweredOreOptionError> {
        validate_start_player_powered_ore_option_routed(
            &scene.registries,
            &scene.state,
            &self.option,
            mass,
            self.secondary,
        )
    }

    pub(super) fn execute(&self, scene: &mut Scene, mass: Option<Mass>) -> Result<String, String> {
        let mass = mass.unwrap_or(self.option.maximum_mass());
        let plan = self.validate(scene, mass).map_err(|error| status(&error))?;
        plan.commit(&mut scene.state)
            .map_err(|error| error.to_string())?;
        let name = scene
            .registries
            .production()
            .get_process(self.option.process())
            .expect("authored process")
            .name();
        Ok(format!("Started {name} {}g; unattended", grams(mass)))
    }
}

#[derive(Clone)]
pub(super) struct Queue {
    order: Order,
    mass: Option<Mass>,
}

impl Queue {
    pub(super) fn has_mass(&self) -> bool {
        self.mass.is_some()
    }
    pub(super) fn select_mass(&mut self, scene: &Scene, value: u128) -> Result<String, String> {
        let mass = Mass::from_milligrams(u64::try_from(value).map_err(|_| "Mass too large")?);
        let limit = powered_ore_order_feed_limit(
            &scene.state,
            &self.order.option,
            mass,
            self.order.secondary,
        );
        if limit == 0 {
            return Err("Choose positive batch grams within the route maximum; local bins and free order slot required".to_owned());
        }
        let _ = self
            .order
            .validate(scene, mass)
            .map_err(|error| status(&error))?;
        self.mass = Some(mass);
        Ok(format!("{}g per batch; enter count 1-{limit}", grams(mass)))
    }
    pub(super) fn execute(&self, scene: &mut Scene, count: u128) -> Result<String, String> {
        let mass = self.mass.ok_or("Enter batch grams first")?;
        let count = u8::try_from(count).map_err(|_| "Count must be 1-32")?;
        let job = start_powered_ore_order(
            &scene.registries,
            &mut scene.state,
            &self.order.option,
            mass,
            self.order.secondary,
            count,
        )
        .map_err(|e| order_status(&e))?;
        Ok(format!(
            "Queued {count} x {}g; job {}",
            grams(mass),
            job.value()
        ))
    }
}

fn order_status(error: &LocalOrderError) -> String {
    match error {
        LocalOrderError::Ore(error) => status(error),
        other => other.to_string(),
    }
}

pub(super) fn control_order(
    scene: &mut Scene,
    expected: &SingleFeedOrder,
    resume: bool,
) -> Result<String, String> {
    if scene
        .state
        .production()
        .powered_ore_order(Some(expected.id()))
        != Ok(expected)
    {
        return Err("Ore order changed; refresh O".to_owned());
    }
    if resume {
        let job =
            resume_powered_ore_order(&scene.registries, &mut scene.state, Some(expected.id()))
                .map_err(|error| order_status(&error))?;
        Ok(format!("Resumed ore order; job {}", job.value()))
    } else {
        cancel_powered_ore_order(&mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok("Cleared ore order; admitted work retained".to_owned())
    }
}

fn append_order_status(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let multiple = scene.state.production().powered_ore_orders().count() > 1;
    for order in scene.state.production().powered_ore_orders() {
        let first_row = rows.len();
        let name = scene
            .registries
            .production()
            .get_process(order.process())
            .expect("authored process")
            .name();
        let icon = Icon::Recipe(order.process());
        let state = if order.is_finished() {
            if scene
                .state
                .production()
                .recurring_handoff(order.id())
                .is_some()
            {
                "final handoff pending"
            } else {
                "complete"
            }
            .to_owned()
        } else if let Some(job) = order.active_job() {
            format!("job {}", job.value())
        } else if !scene.state.control_tick().is_simulation_boundary() {
            "B settle".to_owned()
        } else {
            match validate_resume_powered_ore_order(
                &scene.registries,
                &scene.state,
                Some(order.id()),
            ) {
                Ok(()) => "ready to resume".to_owned(),
                Err(error) => order_status(&error),
            }
        };
        rows.push(CraftRow {
            label: format!(
                "Ore order {}/{} x {}g | {name} | {state}",
                order.completed(),
                order.total(),
                grams(order.batch_mass())
            ),
            icon,
            action: None,
        });
        if !order.is_finished() && order.active_job().is_none() {
            rows.push(CraftRow {
                label: "Resume ore order".to_owned(),
                icon,
                action: Some(Action::ControlOreOrder(Box::new(order.clone()), true)),
            });
        }
        rows.push(CraftRow {
            label: "Clear ore order (keeps admitted batch)".to_owned(),
            icon,
            action: Some(Action::ControlOreOrder(Box::new(order.clone()), false)),
        });
        if multiple {
            for row in &mut rows[first_row..] {
                row.label = format!(
                    "#{} E{} | {}",
                    order.id().value(),
                    order.equipment().value(),
                    row.label
                );
            }
        }
    }
}

fn status(error: &PlayerPoweredOreOptionError) -> String {
    match error {
        PlayerPoweredOreOptionError::ZeroMass => "Batch must be greater than zero grams".to_owned(),
        PlayerPoweredOreOptionError::AboveCurrentMaximum { requested, maximum } => {
            format!(
                "{}g exceeds {}g batch limit",
                grams(*requested),
                grams(*maximum)
            )
        }
        PlayerPoweredOreOptionError::Start(StartPlayerProcessError::Process(
            StartProcessError::CapacityExceeded {
                capacity,
                committed_after_consumption,
                requested_inbound,
                stockpile,
            },
        )) => format!(
            "C{}: {}g + {}g exceeds {}g; X smaller batch",
            stockpile.value(),
            grams(*committed_after_consumption),
            grams(*requested_inbound),
            grams(*capacity)
        ),
        PlayerPoweredOreOptionError::Start(StartPlayerProcessError::Process(
            StartProcessError::SimulationBoundary(_),
        )) => "B settle, then choose again".to_owned(),
        other => other.to_string(),
    }
}

fn custody(inventory: &PlayerInventoryProjection, id: StockpileId) -> String {
    if inventory.carried().stockpile() == id {
        "P".to_owned()
    } else {
        format!("C{}", id.value())
    }
}

fn source_label(inventory: &PlayerInventoryProjection, stack: &MaterialStackProjection) -> String {
    let source = std::iter::once(inventory.carried())
        .chain(inventory.local_containers())
        .find(|pile| pile.stockpile() == stack.stockpile())
        .expect("visible feed source");
    let index = source
        .stacks()
        .iter()
        .position(|candidate| candidate == stack)
        .expect("exact visible feed stack");
    format!("{}:{}", custody(inventory, stack.stockpile()), index + 1)
}

fn schedule_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let ore = scene.registries.ore_processing();
    for job in project_player_local_production_jobs(&scene.state) {
        if ore.get_comminution(job.process).is_none()
            && ore.get_constituent_separation(job.process).is_none()
            && ore.get_screening(job.process).is_none()
        {
            continue;
        }
        let name = scene
            .registries
            .production()
            .get_process(job.process)
            .expect("authored process")
            .name();
        let status = match job.release {
            ProductionOccupancyRelease::Scheduled(tick) => {
                let seconds = tick
                    .value()
                    .saturating_sub(scene.state.tick().value())
                    .saturating_mul(36)
                    .div_ceil(10);
                format!("{}m {}s left", seconds / 60, seconds % 60)
            }
            ProductionOccupancyRelease::AwaitingResume => "suspended".to_owned(),
        };
        rows.push(CraftRow {
            label: format!("Job {}: {name} | {status}", job.job.value()),
            icon: Icon::Recipe(job.process),
            action: None,
        });
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    append_order_status(scene, &mut rows);
    schedule_rows(scene, &mut rows);
    let mut charge_rows = Vec::new();
    for operation in [
        PlayerPoweredOreOperation::Comminution,
        PlayerPoweredOreOperation::Separation,
        PlayerPoweredOreOperation::Screening,
    ] {
        let Ok(catalog) =
            player_local_powered_ore_catalog(&scene.registries, &scene.state, operation)
        else {
            continue;
        };
        for option in catalog.options {
            append_option_rows(scene, &inventory, operation, option, &mut rows);
        }
        for need in catalog.charge_needs {
            charge_rows.push(charge_row(scene, &inventory, &need));
        }
    }
    if let Some(first) = charge_rows.first() {
        rows.push(CraftRow {
            label: "Charge targets: P select H generator, X enter target, recheck O".to_owned(),
            icon: first.icon,
            action: None,
        });
        rows.append(&mut charge_rows);
    }
    rows
}

/// An insufficient-energy candidate is guidance only, not a retained order.
fn charge_row(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    need: &PlayerPoweredOreChargeNeed,
) -> CraftRow {
    let name = scene
        .registries
        .production()
        .get_process(need.process)
        .expect("authored process")
        .name();
    let source = source_label(inventory, &need.feed_stack);
    CraftRow {
        label: format!(
            "Charge H{} {} > {} | E{} {source} {}g | {name}",
            need.store.value(),
            joules(need.available_energy),
            joules(need.required_energy),
            need.equipment.value(),
            grams(need.mass),
        ),
        icon: Icon::Material(need.feed_stack.commodity()),
        action: None,
    }
}

fn append_option_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    operation: PlayerPoweredOreOperation,
    option: PlayerPoweredOreOption,
    rows: &mut Vec<CraftRow>,
) {
    let combined = Order {
        option: option.clone(),
        secondary: None,
    };
    let boundary = if option.deferred_until_boundary() {
        " | B settle"
    } else {
        ""
    };
    append_batch_rows(scene, inventory, combined, "", boundary, true, rows);
    let secondary_label = match operation {
        PlayerPoweredOreOperation::Comminution => return,
        PlayerPoweredOreOperation::Separation => "W",
        PlayerPoweredOreOperation::Screening => "O",
    };
    for destination in std::iter::once(inventory.carried())
        .chain(inventory.local_containers())
        .map(|pile| pile.stockpile())
        .filter(|id| *id != option.destination())
    {
        let order = Order {
            option: option.clone(),
            secondary: Some(destination),
        };
        let (suffix, actionable) = match order.validate(scene, option.maximum_mass()) {
            Ok(_) => (" | ready".to_owned(), true),
            Err(PlayerPoweredOreOptionError::Start(StartPlayerProcessError::Process(
                StartProcessError::SimulationBoundary(_),
            ))) => (" | B settle".to_owned(), true),
            Err(
                error @ PlayerPoweredOreOptionError::Start(StartPlayerProcessError::Process(
                    StartProcessError::CapacityExceeded { .. },
                )),
            ) => (format!(" | max blocked: {}", status(&error)), true),
            Err(error) => (format!(" | {}", status(&error)), false),
        };
        let route = format!(" {secondary_label}{}", custody(inventory, destination));
        append_batch_rows(scene, inventory, order, &route, &suffix, actionable, rows);
    }
}

fn append_batch_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    order: Order,
    route: &str,
    status: &str,
    actionable: bool,
    rows: &mut Vec<CraftRow>,
) {
    let row = batch_row(scene, inventory, order.clone(), route, status, actionable);
    let queue_eligible = actionable
        && powered_ore_order_feed_limit(
            &scene.state,
            &order.option,
            Mass::from_milligrams(1),
            order.secondary,
        ) > 0;
    let label = format!("Queue: {} | X grams then count", row.label);
    let icon = row.icon;
    rows.push(row);
    if queue_eligible {
        rows.push(CraftRow {
            label,
            icon,
            action: Some(Action::PoweredOreQueue(Box::new(Queue {
                order,
                mass: None,
            }))),
        });
    }
}

fn batch_row(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    order: Order,
    route: &str,
    status: &str,
    actionable: bool,
) -> CraftRow {
    let option = &order.option;
    let process = scene
        .registries
        .production()
        .get_process(option.process())
        .expect("authored process");
    let feed = scene
        .registries
        .materials()
        .commodity_name(option.feed())
        .unwrap_or("material");
    let source = source_label(inventory, option.feed_stack());
    let dest = custody(inventory, option.destination());
    let mass = grams(option.maximum_mass());
    let energy = joules(option.required_energy_for_maximum());
    let label = format!(
        "{source}>{dest}{route} {mass}g {energy} E{} H{} | {} ({feed}){status}",
        option.equipment().value(),
        option.energy_store().value(),
        process.name()
    );
    CraftRow {
        label,
        icon: Icon::Material(option.feed()),
        action: actionable.then(|| Action::PoweredOre(order)),
    }
}
