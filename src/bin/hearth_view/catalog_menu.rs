//! Definition-level recipe and equipment discovery. No world or inventory state is inspected.

use super::{CraftRow, geology_menu::grams};
use crate::icons::Icon;
use deep_hearth::Registries;
use deep_hearth::core::quantity::Mass;
use deep_hearth::material::{CommodityKey, MaterialAssemblyProfile};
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

fn assembly_rows(
    reg: &Registries,
    title: String,
    icon: Icon,
    assembly: &MaterialAssemblyProfile,
) -> Vec<CraftRow> {
    let mut group = vec![info(title, icon)];
    for input in assembly.inputs() {
        group.push(info(
            format!(
                "  Input: {}",
                material(reg, input.commodity(), input.mass())
            ),
            Icon::Material(input.commodity()),
        ));
    }
    group
}

fn append_infrastructure_rows(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for definition in reg.storage().definitions() {
        let assembly = definition.assembly_profile();
        let icon = Icon::Material(assembly.inputs()[0].commodity());
        let title = format!("BUILD STORAGE: {} | T store", definition.name());
        append_matching(rows, assembly_rows(reg, title, icon, assembly), query);
    }
    for definition in reg.energy().definitions() {
        let Some(assembly) = definition.assembly_profile() else {
            continue;
        };
        let route = if definition.carrier() == deep_hearth::energy::EnergyCarrier::Thermal {
            "K heat"
        } else {
            "P power"
        };
        let icon = Icon::Material(assembly.inputs()[0].commodity());
        let title = format!("BUILD ENERGY: {} | {route}", definition.name());
        append_matching(rows, assembly_rows(reg, title, icon, assembly), query);
    }
}

pub(super) fn rows(reg: &Registries, query: &str) -> Vec<CraftRow> {
    let query = query.trim().to_ascii_lowercase();
    let mut rows = Vec::new();
    for recipe in reg.crafting().definitions() {
        append_matching(&mut rows, recipe_rows(reg, recipe), &query);
    }
    for member in deep_hearth::content::BasicStructuralMember::ALL {
        let Ok(required_mass) = member.required_mass(reg.materials()) else {
            continue;
        };
        let key = member.commodity();
        let icon = Icon::Material(key);
        append_matching(
            &mut rows,
            vec![
                info(format!("BUILD: {} | N structure", member.name()), icon),
                info(
                    format!("  Input: {}", material(reg, key, required_mass)),
                    icon,
                ),
            ],
            &query,
        );
    }
    for definition in reg.equipment().definitions() {
        let Some(assembly) = definition.assembly_profile() else {
            continue;
        };
        let icon = Icon::Equipment(definition.id());
        let title = format!(
            "ASSEMBLE #{}: {} | G gear",
            definition.id().value(),
            definition.name()
        );
        append_matching(&mut rows, assembly_rows(reg, title, icon, assembly), &query);
    }
    append_infrastructure_rows(reg, &query, &mut rows);
    rows
}
