//! Exact-cohort powered fabrication using the same admission as text play.

use super::{Action, CraftRow, duration_label, geology_menu::grams, power_menu::joules};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::core::quantity::Mass;
use deep_hearth::crafting::{
    PlayerPoweredCraftOption, PoweredCraftRequest, player_powered_craft_options,
    project_powered_craft_work, validate_start_powered_craft,
    validate_start_powered_craft_with_residue_destination,
};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::material::MaterialPhase;
use deep_hearth::production::{
    PoweredCraftOrderRequest, ProductionOccupancyRelease, SingleFeedOrder, ValidatedStartProcess,
    cancel_powered_craft_order, powered_craft_order_feed_limit,
    project_player_local_production_jobs, resume_powered_craft_order, start_powered_craft_order,
    validate_resume_powered_craft_order,
};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(super) struct Order {
    option: PlayerPoweredCraftOption,
    stack: MaterialStackProjection,
    mass: Mass,
    destination: StockpileId,
    waste: Option<StockpileId>,
}

impl Order {
    fn request(&self) -> PoweredCraftOrderRequest<'_> {
        PoweredCraftOrderRequest {
            process: self.option.process(),
            stack: &self.stack,
            mass: self.mass,
            equipment: self.option.equipment(),
            energy: self.option.energy_store(),
            destination: self.destination,
            waste: self.waste,
        }
    }

    pub(super) fn execute_queue(&self, scene: &mut Scene, count: u128) -> Result<String, String> {
        let count = u8::try_from(count).map_err(|_| "Count must be 1-32")?;
        let job =
            start_powered_craft_order(&scene.registries, &mut scene.state, self.request(), count)
                .map_err(|error| error.to_string())?;
        Ok(format!(
            "Queued {count} x {}g; job {}",
            grams(self.mass),
            job.value()
        ))
    }

    pub(super) fn execute_batches(
        &self,
        scene: &mut Scene,
        batches: u64,
    ) -> Result<String, String> {
        let powered = scene
            .registries
            .crafting()
            .get_powered(self.option.process())
            .expect("authored powered recipe");
        let recipe = scene
            .registries
            .crafting()
            .get_manual(powered.transform())
            .expect("authored transform");
        let mass = recipe
            .input_mass()
            .milligrams()
            .checked_mul(batches)
            .filter(|mass| *mass > 0)
            .ok_or("Batch mass overflow or zero batch")?;
        let order = Self {
            mass: Mass::from_milligrams(mass),
            ..self.clone()
        };
        order.execute(scene)
    }

    fn validate(&self, scene: &Scene) -> Result<ValidatedStartProcess, String> {
        let request = PoweredCraftRequest::from_player_stack(
            &scene.state,
            self.option.process(),
            &self.stack,
            self.mass,
            self.option.equipment(),
            self.option.energy_store(),
        )
        .map_err(|error| error.to_string())?;
        match self.waste {
            Some(waste) => validate_start_powered_craft_with_residue_destination(
                &scene.registries,
                &scene.state,
                request,
                self.destination,
                waste,
            ),
            None => validate_start_powered_craft(
                &scene.registries,
                &scene.state,
                request,
                self.destination,
            ),
        }
        .map_err(|error| error.to_string())
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let plan = self.validate(scene)?;
        let _ = plan
            .commit(&mut scene.state)
            .map_err(|error| error.to_string())?;
        let name = scene
            .registries
            .production()
            .get_process(self.option.process())
            .expect("authored process")
            .name();
        Ok(format!("Started {name}; unattended"))
    }
}

fn custody(inventory: &PlayerInventoryProjection, id: StockpileId) -> String {
    if inventory.carried().stockpile() == id {
        "P".to_owned()
    } else {
        format!("C{}", id.value())
    }
}

fn batch_row(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    order: &Order,
    stack_index: usize,
) -> CraftRow {
    let process = order.option.process();
    let name = scene
        .registries
        .production()
        .get_process(process)
        .expect("authored process")
        .name();
    let source = custody(inventory, order.stack.stockpile());
    let dest = custody(inventory, order.destination);
    let waste = order
        .waste
        .map(|id| format!(" W{}", custody(inventory, id)))
        .unwrap_or_default();
    let work = project_powered_craft_work(
        &scene.registries,
        &scene.state,
        process,
        order.mass,
        order.option.equipment(),
        order.option.energy_store(),
    )
    .ok();
    let costs = work
        .map(|work| {
            format!(
                "{} {}",
                joules(work.required_energy()),
                duration_label(Some(work.duration()))
            )
        })
        .unwrap_or_default();
    let admission = order.validate(scene);
    let ready = admission.is_ok();
    let status = admission.err().unwrap_or_else(|| "ready".to_owned());
    CraftRow {
        label: format!(
            "{source}:{stack_index}>{dest}{waste} {}g {costs} E{} H{} | {name} | {status}",
            grams(order.mass),
            order.option.equipment().value(),
            order.option.energy_store().value()
        ),
        icon: Icon::Material(order.stack.commodity()),
        action: ready.then(|| Action::PoweredCraft(order.clone())),
    }
}

fn append_route(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    order: Order,
    stack_index: usize,
    rows: &mut Vec<CraftRow>,
) {
    let one = batch_row(scene, inventory, &order, stack_index);
    let ready = one.action.is_some();
    let limit = powered_craft_order_feed_limit(&scene.state, order.request());
    if ready && limit > 0 {
        let queue = CraftRow {
            label: format!("Queue: {} | X count 1-{limit}", one.label),
            icon: one.icon,
            action: Some(Action::PoweredCraftQueue(Box::new(order.clone()))),
        };
        rows.push(one);
        rows.push(queue);
    } else {
        rows.push(one);
    }
    if !ready {
        return;
    }
    let Some(store) = scene.state.energy().get_store(order.option.energy_store()) else {
        return;
    };
    let charge = store
        .stored()
        .nanojoules()
        .checked_div(order.option.required_energy().nanojoules())
        .unwrap_or(0);
    let mut count = (order.stack.mass().milligrams() / order.mass.milligrams())
        .min(u64::try_from(charge).unwrap_or(u64::MAX));
    while count > 1 {
        let larger = Order {
            mass: Mass::from_milligrams(order.mass.milligrams() * count),
            ..order.clone()
        };
        let row = batch_row(scene, inventory, &larger, stack_index);
        if row.action.is_some() {
            rows.push(row);
            break;
        }
        count /= 2;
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
        .powered_craft_order(Some(expected.id()))
        != Ok(expected)
    {
        return Err("Machine order changed; refresh U".to_owned());
    }
    if resume {
        let job =
            resume_powered_craft_order(&scene.registries, &mut scene.state, Some(expected.id()))
                .map_err(|error| error.to_string())?;
        Ok(format!("Resumed machine order; job {}", job.value()))
    } else {
        cancel_powered_craft_order(&mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok("Cleared machine order; admitted work retained".to_owned())
    }
}

fn append_order(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let multiple = scene.state.production().powered_craft_orders().count() > 1;
    for order in scene.state.production().powered_craft_orders() {
        let first_row = rows.len();
        let name = scene
            .registries
            .production()
            .get_process(order.process())
            .expect("authored process")
            .name();
        let icon = Icon::Recipe(order.process());
        let status = if order.is_finished() {
            "complete".to_owned()
        } else if let Some(job) = order.active_job() {
            format!("job {}", job.value())
        } else if !scene.state.control_tick().is_simulation_boundary() {
            "B settle".to_owned()
        } else {
            match validate_resume_powered_craft_order(
                &scene.registries,
                &scene.state,
                Some(order.id()),
            ) {
                Ok(()) => "ready to resume".to_owned(),
                Err(error) => error.to_string(),
            }
        };
        rows.push(CraftRow {
            label: format!(
                "Machine order {}/{} x {}g | {name} | {status}",
                order.completed(),
                order.total(),
                grams(order.batch_mass())
            ),
            icon,
            action: None,
        });
        if !order.is_finished() && order.active_job().is_none() {
            rows.push(CraftRow {
                label: "Resume machine order".to_owned(),
                icon,
                action: Some(Action::ControlCraftOrder(Box::new(order.clone()), true)),
            });
        }
        rows.push(CraftRow {
            label: "Clear machine order (keeps admitted batch)".to_owned(),
            icon,
            action: Some(Action::ControlCraftOrder(Box::new(order.clone()), false)),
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

fn append_jobs(scene: &Scene, rows: &mut Vec<CraftRow>) {
    for job in project_player_local_production_jobs(&scene.state) {
        if scene
            .registries
            .crafting()
            .get_powered(job.process)
            .is_none()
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
                duration_label(Some(deep_hearth::core::time::TickSpan::new(
                    tick.value().saturating_sub(scene.state.tick().value()),
                )))
            }
            ProductionOccupancyRelease::AwaitingResume => "suspended".to_owned(),
        };
        rows.push(CraftRow {
            label: format!("Job {}: {name} | {status} left", job.job.value()),
            icon: Icon::Recipe(job.process),
            action: None,
        });
    }
}

fn append_destinations(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    order: Order,
    stack_index: usize,
    destinations: &[StockpileId],
    split: bool,
    rows: &mut Vec<CraftRow>,
) {
    append_route(scene, inventory, order.clone(), stack_index, rows);
    for &dest in destinations {
        append_route(
            scene,
            inventory,
            Order {
                destination: dest,
                ..order.clone()
            },
            stack_index,
            rows,
        );
        if split {
            if order.stack.stockpile() != inventory.carried().stockpile() {
                for &waste in destinations.iter().filter(|id| **id != dest) {
                    append_route(
                        scene,
                        inventory,
                        Order {
                            destination: dest,
                            waste: Some(waste),
                            ..order.clone()
                        },
                        stack_index,
                        rows,
                    );
                }
            }
            append_route(
                scene,
                inventory,
                Order {
                    waste: Some(dest),
                    ..order.clone()
                },
                stack_index,
                rows,
            );
        }
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    append_order(scene, &mut rows);
    append_jobs(scene, &mut rows);
    let pack = inventory.carried().stockpile();
    let destinations = inventory
        .local_containers()
        .iter()
        .map(|c| c.stockpile())
        .filter(|id| {
            scene
                .state
                .inventory()
                .get_stockpile(*id)
                .is_some_and(|pile| pile.storage_profile().can_store_phase(MaterialPhase::Solid))
        })
        .collect::<Vec<_>>();
    let transforms = scene
        .registries
        .crafting()
        .powered_definitions()
        .map(|variant| variant.transform())
        .collect::<BTreeSet<_>>();
    for transform in transforms {
        let recipe = scene
            .registries
            .crafting()
            .get_manual(transform)
            .expect("authored transform");
        let residual = |output: &deep_hearth::crafting::ManualCraftOutput| {
            scene
                .registries
                .materials()
                .is_residual_commodity(output.commodity())
        };
        let split = recipe.outputs().iter().any(residual)
            && recipe.outputs().iter().any(|output| !residual(output));
        for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
            if !pile.stacks().iter().any(|stack| {
                stack.commodity() == recipe.input() && stack.mass() >= recipe.input_mass()
            }) {
                continue;
            }
            let Ok(options) = player_powered_craft_options(
                &scene.registries,
                &scene.state,
                pile.stockpile(),
                transform,
            ) else {
                continue;
            };
            for option in options {
                for (i, stack) in pile.stacks().iter().enumerate().filter(|(_, stack)| {
                    stack.commodity() == recipe.input() && stack.mass() >= option.batch_mass()
                }) {
                    let order = Order {
                        option,
                        stack: stack.clone(),
                        mass: option.batch_mass(),
                        destination: pack,
                        waste: None,
                    };
                    append_destinations(
                        scene,
                        &inventory,
                        order,
                        i + 1,
                        &destinations,
                        split,
                        &mut rows,
                    );
                }
            }
        }
    }
    rows
}
