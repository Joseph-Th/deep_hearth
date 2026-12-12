//! Player-facing equipment maintenance and additive upgrades.

use std::fmt::Write as _;

use crate::text_play::storage;
use deep_hearth::equipment::{
    EquipmentDefinitionId, EquipmentId, EquipmentMaintenanceError,
    EquipmentMaintenanceResolutionError, EquipmentUpgradeError,
    PlayerEquipmentMaintenanceStartError, player_equipment_maintenance_options_from,
    player_equipment_upgrade_options, validate_start_player_equipment_maintenance_from,
    validate_upgrade_equipment,
};
use deep_hearth::inventory::StockpileId;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::material::MaterialInputSpec;
use deep_hearth::{AppState, Registries};

use super::{local_stationary, tool_name};
use crate::text_play::{activity, errors, view};

fn service_blocker(registries: &Registries, error: PlayerEquipmentMaintenanceStartError) -> String {
    match error {
        PlayerEquipmentMaintenanceStartError::Resolution(
            EquipmentMaintenanceResolutionError::InsufficientReplacementMaterial {
                commodity,
                available,
                required,
                ..
            },
        ) => view::missing_construction_material(registries, commodity, available, required),
        PlayerEquipmentMaintenanceStartError::Resolution(
            EquipmentMaintenanceResolutionError::ReplacementMaterialTooHot {
                commodity,
                temperature,
                maximum,
            },
        ) => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "equipment maintenance",
        ),
        PlayerEquipmentMaintenanceStartError::Validation(
            EquipmentMaintenanceError::ExchangeToolUnavailable { definition },
        ) => format!(
            "carry an idle usable {} (definition {}); see 'gear' and 'take'",
            tool_name(registries, definition),
            definition.value()
        ),
        other => errors::work_start_error(other),
    }
}

fn upgrade_blocker(registries: &Registries, error: EquipmentUpgradeError) -> String {
    match error {
        EquipmentUpgradeError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EquipmentUpgradeError::UpgradeMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "equipment upgrades",
        ),
        other => other.to_string(),
    }
}

/// Use exactly the same carried numbering as inventory, and the same stationary
/// numbering as take/recover. No remote equipment can enter this catalog.
fn equipment_selector(state: &AppState, local: &[EquipmentId], id: EquipmentId) -> Option<String> {
    if let Some(index) = state
        .logistics()
        .carried_equipment()
        .position(|item| item == id)
    {
        return Some(format!("carried {}", index + 1));
    }
    local
        .iter()
        .position(|item| *item == id)
        .map(|index| format!("local {}", index + 1))
}

pub(super) fn catalog(
    registries: &Registries,
    state: &AppState,
    local: &[EquipmentId],
    output: &mut String,
) -> Result<(), String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    output.push_str(
        "Equipment maintenance (service carried N / service local N [from CONTAINER]; prefix 'begin' to align to a work boundary):\n",
    );
    maintenance_catalog(
        registries,
        state,
        local,
        (inventory.carried().stockpile(), None),
        output,
    )?;
    output.push_str("Equipment upgrades (upgrade LOCAL_N DEFINITION_ID [from CONTAINER]):\n");
    upgrade_catalog(
        registries,
        state,
        local,
        (inventory.carried().stockpile(), None),
        output,
    )?;
    for (i, pile) in inventory.local_containers().iter().enumerate() {
        if pile.stacks().is_empty() {
            continue;
        }
        let source = (pile.stockpile(), Some(i + 1));
        maintenance_catalog(registries, state, local, source, output)?;
        upgrade_catalog(registries, state, local, source, output)?;
    }
    carried_upgrade_guidance(registries, state, output);
    Ok(())
}

fn maintenance_catalog(
    registries: &Registries,
    state: &AppState,
    local: &[EquipmentId],
    source: (StockpileId, Option<usize>),
    output: &mut String,
) -> Result<(), String> {
    let (source, container) = source;
    let suffix = container.map_or_else(String::new, |i| format!(" from {i}"));
    let options = player_equipment_maintenance_options_from(registries, state, source)
        .map_err(|error| error.to_string())?;
    if options.is_empty() && container.is_none() {
        output.push_str("  (no idle equipment needs service)\n");
    }
    for option in options {
        if container.is_some() && !option.replacement_ready() {
            continue;
        }
        let selector = equipment_selector(state, local, option.equipment())
            .expect("maintenance projection refers to observable equipment");
        let replacement = registries
            .materials()
            .commodity_name(option.replacement())
            .unwrap_or("unidentified material");
        let spent = registries
            .materials()
            .commodity_name(option.spent())
            .unwrap_or("unidentified material");
        let tool = registries
            .equipment()
            .get_equipment(option.definition())
            .and_then(|d| d.maintenance_profile())
            .and_then(|p| p.exchange_tool())
            .map_or_else(String::new, |(definition, wear)| {
                format!(
                    "; uses carried {} ({} ppm wear)",
                    tool_name(registries, definition),
                    wear
                )
            });
        let availability = match option.admission() {
            Ok(()) => "ready".to_owned(),
            Err(error) => format!("blocked: {}", service_blocker(registries, error.clone())),
        };
        let _ = writeln!(
            output,
            "  service {selector}{suffix}: {} | condition {}% -> {}% | requires {} g {replacement}; returns {spent}{tool} | {} | {availability}",
            tool_name(registries, option.definition()),
            condition_label(option.condition_before()),
            condition_label(option.target_condition()),
            view::grams(option.required_replacement_mass()),
            activity::gathering_duration(option.duration().value()),
        );
        if !option.replacement_ready() {
            let _ = writeln!(
                output,
                "     Replacement sources: 'materials {replacement}'"
            );
        }
    }
    Ok(())
}

fn condition_label(condition: deep_hearth::maintenance::Condition) -> String {
    let ppm = condition.parts_per_million();
    format!("{}.{:02}", ppm / 10_000, ppm % 10_000 / 100)
}

fn upgrade_catalog(
    registries: &Registries,
    state: &AppState,
    local: &[EquipmentId],
    source: (StockpileId, Option<usize>),
    output: &mut String,
) -> Result<(), String> {
    let (source, container) = source;
    let suffix = container.map_or_else(String::new, |i| format!(" from {i}"));
    let options = player_equipment_upgrade_options(registries, state, source)
        .map_err(|error| error.to_string())?;
    if options.is_empty() && container.is_none() {
        output.push_str("  (no idle local equipment upgrades)\n");
    }
    for option in options {
        if container.is_some() && !option.material_ready() {
            continue;
        }
        let index = local
            .iter()
            .position(|id| *id == option.equipment())
            .expect("upgrade projection refers to stationary local equipment")
            + 1;
        let availability = match option.admission() {
            Ok(()) => "ready".to_owned(),
            Err(error) => format!("blocked: {}", upgrade_blocker(registries, error.clone())),
        };
        let _ = writeln!(
            output,
            "  upgrade {index} {}{suffix}: {} -> {} | {} g | {availability}",
            option.target_definition().value(),
            tool_name(registries, option.base_definition()),
            option.target_name(),
            view::grams(option.target_mass()),
        );
        append_upgrade_additions(registries, option.additions(), output);
    }
    Ok(())
}

fn append_upgrade_additions(
    registries: &Registries,
    inputs: &[MaterialInputSpec],
    output: &mut String,
) {
    for input in inputs {
        let name = registries
            .materials()
            .commodity_name(input.commodity())
            .unwrap_or("unidentified material");
        let _ = writeln!(
            output,
            "     Requires {} g {name}",
            view::grams(input.mass())
        );
    }
}

/// An authored acquisition route is discoverable before dropping the tool,
/// but actual upgrade admission is only projected for stationary local gear.
fn carried_upgrade_guidance(registries: &Registries, state: &AppState, output: &mut String) {
    for (index, id) in state.logistics().carried_equipment().enumerate() {
        let Some(record) = state.equipment().get_equipment(id) else {
            continue;
        };
        for target in registries.equipment().definitions() {
            let Some(upgrade) = target
                .upgrade_profile()
                .filter(|upgrade| upgrade.from() == record.definition())
            else {
                continue;
            };
            let _ = writeln!(
                output,
                "  Carried {}: {} -> {} | equip {}, drop on fixed ground, then gear to inspect upgrade readiness",
                index + 1,
                tool_name(registries, record.definition()),
                target.name(),
                index + 1,
            );
            append_upgrade_additions(registries, upgrade.additions().inputs(), output);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::text_play) struct ServiceOrder {
    equipment: EquipmentId,
    source: StockpileId,
}

impl ServiceOrder {
    pub(in crate::text_play) fn resolve(
        registries: &Registries,
        state: &AppState,
        args: &[&str],
    ) -> Result<Self, String> {
        if !matches!(args, [_, _] | [_, _, "from", _]) {
            return Err("usage: service carried|local N [from CONTAINER]".to_owned());
        }
        let index = crate::text_play::command::parse_index(args[1], usize::MAX)? - 1;
        let equipment = match args[0] {
            "carried" => state.logistics().carried_equipment().nth(index),
            "local" => local_stationary(state).get(index).copied(),
            _ => return Err("service requires carried or local equipment".to_owned()),
        }
        .ok_or("no equipment at that index")?;
        let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
        let source = storage::destination(&inventory, args.get(3).copied().unwrap_or("pack"))?;
        Ok(Self { equipment, source })
    }

    pub(in crate::text_play) fn start(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<String, String> {
        start_service(registries, state, self.equipment, self.source)
    }
}

fn start_service(
    registries: &Registries,
    state: &mut AppState,
    equipment: EquipmentId,
    source: StockpileId,
) -> Result<String, String> {
    let validated =
        validate_start_player_equipment_maintenance_from(registries, state, equipment, source)
            .map_err(|error| service_blocker(registries, error))?;
    let name = tool_name(
        registries,
        state
            .equipment()
            .get_equipment(equipment)
            .expect("validated equipment exists")
            .definition(),
    );
    let outcome = validated.commit(state).map_err(|error| error.to_string())?;
    let tool = outcome.exchange_tool().map_or_else(String::new, |id| {
        format!(
            " Used {} (equipment {}).",
            tool_name(
                registries,
                state
                    .equipment()
                    .get_equipment(id)
                    .expect("committed service tool")
                    .definition()
            ),
            id.value()
        )
    });
    Ok(format!(
        "Started maintenance of {name} using {} g of replacement material.{tool} Scheduled completion in {}. Use 'wait finish'.\n",
        view::grams(outcome.material_mass()),
        activity::gathering_duration(outcome.completes_at().value() - state.tick().value()),
    ))
}

pub(in crate::text_play) fn upgrade(
    registries: &Registries,
    state: &mut AppState,
    index: usize,
    target: u32,
    source: Option<&str>,
) -> Result<String, String> {
    let equipment = *local_stationary(state)
        .get(index.checked_sub(1).ok_or("indices begin at 1")?)
        .ok_or("no stationary equipment at that local index")?;
    if target == 0 {
        return Err("equipment definition IDs start at 1".to_owned());
    }
    let target = EquipmentDefinitionId::new(target);
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = storage::destination(&inventory, source.unwrap_or("pack"))?;
    let validated = validate_upgrade_equipment(registries, state, equipment, target, source)
        .map_err(|error| upgrade_blocker(registries, error))?;
    let before = tool_name(
        registries,
        state
            .equipment()
            .get_equipment(equipment)
            .expect("validated equipment exists")
            .definition(),
    );
    let after = tool_name(registries, target);
    validated.commit(state).map_err(|error| error.to_string())?;
    Ok(format!(
        "Upgraded {before} to {after} at your current location.\n"
    ))
}
