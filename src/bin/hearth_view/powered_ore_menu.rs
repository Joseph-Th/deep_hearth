//! Powered ore preparation over the shared actor-local production catalog.

use super::{Action, CraftRow, geology_menu::grams, power_menu::joules};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::ore_processing::{
    PlayerPoweredOreOperation, PlayerPoweredOreOption, player_local_powered_ore_options,
    validate_start_player_powered_ore_option,
};
use deep_hearth::production::{ProductionOccupancyRelease, project_player_local_production_jobs};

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

pub(super) fn execute(
    scene: &mut Scene,
    option: &PlayerPoweredOreOption,
) -> Result<String, String> {
    let mass = option.maximum_mass();
    let name = scene
        .registries
        .production()
        .get_process(option.process())
        .expect("authored process")
        .name();
    validate_start_player_powered_ore_option(&scene.registries, &scene.state, option, mass)
        .map_err(|error| error.to_string())?
        .commit(&mut scene.state)
        .map_err(|error| error.to_string())?;
    Ok(format!("Started {name} {}g; unattended", grams(mass)))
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
            let source = source_label(&inventory, &option);
            let dest = custody(&inventory, option.destination());
            let mass = grams(option.maximum_mass());
            let energy = joules(option.required_energy_for_maximum());
            let label = format!(
                "{source}>{dest} {mass}g {energy} E{} H{} | {} ({feed})",
                option.equipment().value(),
                option.energy_store().value(),
                process.name()
            );
            rows.push(CraftRow {
                label,
                icon: Icon::Material(option.feed()),
                action: Some(Action::PoweredOre(option)),
            });
        }
    }
    rows
}
