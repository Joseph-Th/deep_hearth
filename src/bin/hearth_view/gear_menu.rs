//! Local equipment lifecycle actions, using the same owner admissions as text play.

use super::{Action, CraftRow, duration_label, geology_menu::grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::equipment::{
    EquipmentDefinitionId, EquipmentId, PlayerEquipmentUpgradeOption,
    player_equipment_maintenance_options_from, player_equipment_upgrade_options,
    validate_disassemble_equipment, validate_start_player_equipment_maintenance_from,
    validate_upgrade_player_equipment_option,
};
use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::MaterialInputSpec;

pub(super) enum GearAction {
    Service(EquipmentId, StockpileId),
    Upgrade(PlayerEquipmentUpgradeOption),
    Recover(EquipmentId, StockpileId),
}

impl GearAction {
    pub(super) fn needs_boundary(&self) -> bool {
        matches!(self, Self::Service(..))
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Service(id, source) => {
                let plan =
                    validate_start_player_equipment_maintenance_from(reg, state, *id, *source)
                        .map_err(|error| error.to_string())?;
                let outcome = plan.commit(state).map_err(|error| error.to_string())?;
                let tool = outcome
                    .exchange_tool()
                    .map_or_else(String::new, |tool| format!(" | used E{}", tool.value()));
                Ok(format!(
                    "Started service E{} using {}g replacement{tool}",
                    id.value(),
                    grams(outcome.material_mass())
                ))
            }
            Self::Upgrade(option) => {
                validate_upgrade_player_equipment_option(reg, state, option)
                    .map_err(|error| error.to_string())?
                    .commit(state)
                    .map_err(|error| error.to_string())?;
                Ok(format!("Upgraded to {}", option.target_name()))
            }
            Self::Recover(id, destination) => {
                let receipt = validate_disassemble_equipment(reg, state, *id, *destination)
                    .map_err(|error| error.to_string())?
                    .commit(state)
                    .map_err(|error| error.to_string())?;
                Ok(format!(
                    "Recovered E{}: {} lots",
                    id.value(),
                    receipt.recovered_lots().len()
                ))
            }
        }
    }
}

fn name(scene: &Scene, definition: EquipmentDefinitionId) -> &str {
    scene
        .registries
        .equipment()
        .get_equipment(definition)
        .expect("observed equipment definition")
        .name()
}

fn additions(scene: &Scene, inputs: &[MaterialInputSpec]) -> String {
    inputs
        .iter()
        .map(|input| {
            let material = scene
                .registries
                .materials()
                .commodity_name(input.commodity())
                .unwrap_or("material");
            format!("{}g {material}", grams(input.mass()))
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn service_rows(scene: &Scene, source: StockpileId, suffix: &str, rows: &mut Vec<CraftRow>) {
    let Ok(options) =
        player_equipment_maintenance_options_from(&scene.registries, &scene.state, source)
    else {
        return;
    };
    for option in options {
        if !suffix.is_empty() && !option.replacement_ready() {
            continue;
        }
        let before = f64::from(option.condition_before().parts_per_million()) / 10_000.0;
        let after = f64::from(option.target_condition().parts_per_million()) / 10_000.0;
        let material = scene
            .registries
            .materials()
            .commodity_name(option.replacement())
            .unwrap_or("material");
        let tool = scene
            .registries
            .equipment()
            .get_equipment(option.definition())
            .and_then(|d| d.maintenance_profile())
            .and_then(|p| p.exchange_tool())
            .map_or_else(String::new, |(definition, _)| {
                format!(" + carried {}", name(scene, definition))
            });
        let status = option
            .admission()
            .as_ref()
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Service E{} {}{suffix} {before:.2}>{after:.2}% | {}g {material}{tool} | {} | {status}",
                option.equipment().value(),
                name(scene, option.definition()),
                grams(option.required_replacement_mass()),
                duration_label(Some(option.duration()))
            ),
            icon: Icon::Equipment(option.definition()),
            action: option
                .admission()
                .is_ok()
                .then_some(Action::Gear(GearAction::Service(
                    option.equipment(),
                    option.source(),
                ))),
        });
    }
}

fn upgrade_rows(scene: &Scene, source: StockpileId, suffix: &str, rows: &mut Vec<CraftRow>) {
    let Ok(options) = player_equipment_upgrade_options(&scene.registries, &scene.state, source)
    else {
        return;
    };
    for option in options {
        if !suffix.is_empty() && !option.material_ready() {
            continue;
        }
        let status = option
            .admission()
            .as_ref()
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Upgrade E{} to {}{suffix} | {} | {status}",
                option.equipment().value(),
                option.target_name(),
                additions(scene, option.additions())
            ),
            icon: Icon::Equipment(option.target_definition()),
            action: option
                .admission()
                .is_ok()
                .then_some(Action::Gear(GearAction::Upgrade(option))),
        });
    }
}

fn carried_upgrade_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    for id in scene.state.logistics().carried_equipment() {
        let Some(record) = scene.state.equipment().get_equipment(id) else {
            continue;
        };
        for target in scene.registries.equipment().definitions() {
            let Some(profile) = target
                .upgrade_profile()
                .filter(|profile| profile.from() == record.definition())
            else {
                continue;
            };
            rows.push(CraftRow {
                label: format!(
                    "Upgrade E{} to {} | E bind then Q drop | {}",
                    id.value(),
                    target.name(),
                    additions(scene, profile.additions().inputs())
                ),
                icon: Icon::Equipment(target.id()),
                action: None,
            });
        }
    }
}

pub(super) fn append_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return;
    };
    let pack = inventory.carried().stockpile();
    service_rows(scene, pack, "", rows);
    upgrade_rows(scene, pack, "", rows);
    for pile in inventory.local_containers() {
        if pile.stacks().is_empty() {
            continue;
        }
        let source = pile.stockpile();
        let suffix = format!(" from #{}", source.value());
        service_rows(scene, source, &suffix, rows);
        upgrade_rows(scene, source, &suffix, rows);
    }
    carried_upgrade_rows(scene, rows);
    for record in scene
        .state
        .available_local_equipment()
        .filter(|record| !scene.state.logistics().is_equipment_carried(record.id()))
    {
        for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
            let destination = pile.stockpile();
            let suffix = if destination == inventory.carried().stockpile() {
                String::new()
            } else {
                format!(" > #{}", destination.value())
            };
            let admission = validate_disassemble_equipment(
                &scene.registries,
                &scene.state,
                record.id(),
                destination,
            );
            let status = admission
                .as_ref()
                .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
            rows.push(CraftRow {
                label: format!(
                    "Recover E{} {}{suffix} | {status}",
                    record.id().value(),
                    name(scene, record.definition())
                ),
                icon: Icon::Equipment(record.definition()),
                action: admission
                    .is_ok()
                    .then_some(Action::Gear(GearAction::Recover(record.id(), destination))),
            });
        }
    }
}
