//! Powered ore preparation over the shared actor-local production catalog.

use super::{Action, CraftRow, geology_menu::grams, power_menu::joules};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::core::quantity::Mass;
use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    PlayerPoweredOreOperation, PlayerPoweredOreOption, PlayerPoweredOreOptionError,
    player_local_powered_ore_options, validate_start_player_powered_ore_option_routed,
};
use deep_hearth::production::{
    ProductionOccupancyRelease, StartPlayerProcessError, StartProcessError, ValidatedStartProcess,
    project_player_local_production_jobs,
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

fn source_label(inventory: &PlayerInventoryProjection, option: &PlayerPoweredOreOption) -> String {
    let source = std::iter::once(inventory.carried())
        .chain(inventory.local_containers())
        .find(|pile| pile.stockpile() == option.source())
        .expect("visible feed source");
    let index = source
        .stacks()
        .iter()
        .position(|stack| stack == option.feed_stack())
        .expect("exact visible feed stack");
    format!("{}:{}", custody(inventory, option.source()), index + 1)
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
    schedule_rows(scene, &mut rows);
    for operation in [
        PlayerPoweredOreOperation::Comminution,
        PlayerPoweredOreOperation::Separation,
        PlayerPoweredOreOperation::Screening,
    ] {
        let Ok(options) =
            player_local_powered_ore_options(&scene.registries, &scene.state, operation)
        else {
            continue;
        };
        for option in options {
            append_option_rows(scene, &inventory, operation, option, &mut rows);
        }
    }
    rows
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
    rows.push(batch_row(scene, inventory, combined, "", boundary, true));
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
        rows.push(batch_row(
            scene, inventory, order, &route, &suffix, actionable,
        ));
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
    let source = source_label(inventory, option);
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
