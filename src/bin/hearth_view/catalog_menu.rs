//! Definition-level recipe and equipment discovery. No world or inventory state is inspected.

use super::{CraftRow, geology_menu::grams};
use crate::icons::Icon;
use deep_hearth::Registries;
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::CommodityKey;
use deep_hearth::production::ProcessId;
use deep_hearth::registry::{ProcessEnergyRole, ProcessEquipmentRole};

fn info(label: String, icon: Icon) -> CraftRow {
    CraftRow {
        label,
        icon,
        action: None,
    }
}

fn material(reg: &Registries, key: CommodityKey, mass: Mass) -> String {
    format!(
        "{}g {}",
        grams(mass),
        reg.materials()
            .commodity_name(key)
            .expect("authored commodity")
    )
}

fn process_name(reg: &Registries, process: ProcessId) -> &str {
    reg.production()
        .get_process(process)
        .expect("authored process")
        .name()
}

fn append_providers(reg: &Registries, process: ProcessId, icon: Icon, rows: &mut Vec<CraftRow>) {
    let topology = reg.process_topology(process).expect("authored topology");
    let requirement = match topology.equipment_role() {
        ProcessEquipmentRole::None => "Hand work",
        ProcessEquipmentRole::Optional => "Optional nominal tools",
        ProcessEquipmentRole::Required => "Requires compatible equipment",
    };
    rows.push(info(format!("  {requirement}"), icon));
    for id in topology.nominal_providers() {
        let equipment = reg
            .equipment()
            .get_equipment(*id)
            .expect("authored equipment");
        let route = if equipment.assembly_profile().is_some() {
            "G gear"
        } else {
            "inspect gear / upgrades"
        };
        rows.push(info(
            format!("    {} | {route}", equipment.name()),
            Icon::Equipment(*id),
        ));
    }
    if let ProcessEnergyRole::Supply(carrier) = topology.energy_role() {
        rows.push(info(
            format!("  Requires {carrier:?} power | P power"),
            icon,
        ));
        for id in topology.compatible_energy_stores() {
            let definition = reg.energy().get_store(*id).expect("authored store");
            rows.push(info(format!("    {}", definition.name()), icon));
        }
    }
}

fn recipe_rows(
    reg: &Registries,
    recipe: &deep_hearth::crafting::ManualCraftDefinition,
) -> Vec<CraftRow> {
    let process = recipe.process();
    let icon = Icon::Recipe(process);
    let mut rows = vec![
        info(
            format!(
                "MANUAL #{}: {} | F craft",
                process.value(),
                process_name(reg, process)
            ),
            icon,
        ),
        info(
            format!(
                "  Input: {}",
                material(reg, recipe.input(), recipe.input_mass())
            ),
            Icon::Material(recipe.input()),
        ),
    ];
    for output in recipe.outputs() {
        rows.push(info(
            format!(
                "  Output: {}",
                material(reg, output.commodity(), output.mass())
            ),
            Icon::Material(output.commodity()),
        ));
    }
    append_providers(reg, process, icon, &mut rows);
    if let Some(profile) = recipe.equipment_profile() {
        let capability = reg
            .capabilities()
            .get_capability(profile.mass_flow_capability())
            .expect("authored capability");
        rows.push(info(format!("  Ability: {}", capability.name()), icon));
    }
    for powered in reg.crafting().powered_variants(process) {
        rows.push(info(
            format!(
                "  POWERED #{}: {} | U fabrication",
                powered.process().value(),
                process_name(reg, powered.process())
            ),
            icon,
        ));
        append_providers(reg, powered.process(), icon, &mut rows);
        let capability = reg
            .capabilities()
            .get_capability(powered.mass_flow_capability())
            .expect("authored capability");
        rows.push(info(format!("  Ability: {}", capability.name()), icon));
    }
    rows
}

fn append_matching(rows: &mut Vec<CraftRow>, group: Vec<CraftRow>, query: &str) {
    if query.is_empty()
        || group
            .iter()
            .any(|row| row.label.to_ascii_lowercase().contains(query))
    {
        rows.extend(group);
    }
}

pub(super) fn rows(reg: &Registries, query: &str) -> Vec<CraftRow> {
    let query = query.trim().to_ascii_lowercase();
    let mut rows = Vec::new();
    for recipe in reg.crafting().definitions() {
        append_matching(&mut rows, recipe_rows(reg, recipe), &query);
    }
    for definition in reg.equipment().definitions() {
        let Some(assembly) = definition.assembly_profile() else {
            continue;
        };
        let icon = Icon::Equipment(definition.id());
        let mut group = vec![info(
            format!(
                "ASSEMBLE #{}: {} | G gear",
                definition.id().value(),
                definition.name()
            ),
            icon,
        )];
        for input in assembly.inputs() {
            group.push(info(
                format!(
                    "  Input: {}",
                    material(reg, input.commodity(), input.mass())
                ),
                Icon::Material(input.commodity()),
            ));
        }
        append_matching(&mut rows, group, &query);
    }
    rows
}
