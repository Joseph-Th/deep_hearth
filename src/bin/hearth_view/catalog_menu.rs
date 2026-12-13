//! Definition-level recipe and equipment discovery. No world or inventory state is inspected.

use super::{CraftRow, geology_menu::grams};
use crate::icons::Icon;
use deep_hearth::Registries;
use deep_hearth::content::{
    FORM_FIRED_CROCK, FORM_RAIN_BASIN_BODY, FORM_STONE_CROCK_BODY, FORM_TRAVEL_CROCK_BODY,
    MATERIAL_CLAY, MATERIAL_STONE,
};
use deep_hearth::core::quantity::Mass;
use deep_hearth::fluid::{
    RAIN_BASIN_BODY_MASS, RAIN_BASIN_CAPACITY, STONE_WATER_BANK_BODY_MASS,
    STONE_WATER_BANK_CAPACITY, STONE_WATER_JAR_BODY_MASS, TRAVEL_WATER_JAR_BODY_MASS,
    TRAVEL_WATER_JAR_CAPACITY, WATER_JAR_BODY_MASS, WATER_JAR_CAPACITY,
};
use deep_hearth::material::{CommodityKey, MaterialAssemblyProfile, MaterialPhase};
use deep_hearth::production::ProcessId;
use deep_hearth::registry::{ProcessEnergyRole, ProcessEquipmentRole};

#[path = "ore_catalog.rs"]
mod ore_catalog;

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
    let energy = match topology.energy_role() {
        ProcessEnergyRole::None => return,
        ProcessEnergyRole::Supply(deep_hearth::energy::EnergyCarrier::Thermal) => {
            "  Requires thermal supply | K heat".to_owned()
        }
        ProcessEnergyRole::Supply(carrier) => format!("  Requires {carrier:?} power | P power"),
        ProcessEnergyRole::Sink(carrier) => format!("  Requires {carrier:?} sink | K heat"),
    };
    rows.push(info(energy, icon));
    for id in topology.compatible_energy_stores() {
        let definition = reg.energy().get_store(*id).expect("authored store");
        rows.push(info(format!("    {}", definition.name()), icon));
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

fn named_commodity(reg: &Registries, key: CommodityKey) -> &str {
    reg.materials()
        .commodity_name(key)
        .expect("authored commodity")
}

fn append_generic_heating(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for definition in reg
        .thermal()
        .sensible_heating_definitions()
        .filter(|d| d.heat_conversion().is_none())
    {
        let process = definition.process();
        let topology = reg.process_topology(process).expect("authored topology");
        let icon = Icon::Equipment(topology.nominal_providers()[0]);
        let mut group = vec![
            info(
                format!(
                    "THERMAL #{}: {} | K heat",
                    process.value(),
                    process_name(reg, process)
                ),
                icon,
            ),
            info(
                "  Sensible heating: changes temperature, not commodity".to_owned(),
                icon,
            ),
            info(
                "  Select local feed, station, energy, destination; enter K then grams".to_owned(),
                icon,
            ),
        ];
        append_providers(reg, process, icon, &mut group);
        append_matching(rows, group, query);
    }
}

fn append_thermal_rows(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    append_generic_heating(reg, query, rows);
    for recipe in deep_hearth::thermal::player_thermal_recipes(reg) {
        let icon = Icon::Material(recipe.output);
        let mut group = vec![info(
            format!(
                "THERMAL #{}: {} | K heat",
                recipe.process.value(),
                process_name(reg, recipe.process)
            ),
            icon,
        )];
        for key in recipe.inputs {
            group.push(info(
                format!("  Input option: {}", named_commodity(reg, key)),
                Icon::Material(key),
            ));
        }
        group.push(info(
            format!(
                "  Output: {} at {:.3} C",
                named_commodity(reg, recipe.output),
                f64::from(recipe.target.millikelvin()) / 1000.0 - 273.15
            ),
            icon,
        ));
        let vessel = match recipe.output_phase {
            MaterialPhase::Liquid => Some("liquid vessel"),
            MaterialPhase::Gas => Some("sealed gas vessel"),
            MaterialPhase::Solid => None,
        };
        if let Some(vessel) = vessel {
            group.push(info(
                format!("  Requires compatible {vessel} | T storage"),
                icon,
            ));
        }
        append_providers(reg, recipe.process, icon, &mut group);
        append_matching(rows, group, query);
    }
}

fn append_reaction_rows(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    for reaction in reg.ore_processing().chemical_reaction_definitions() {
        let charge = reaction.charge();
        let process = reaction.process();
        let icon = Icon::Material(charge.ore);
        let mut group = vec![
            info(
                format!(
                    "SMELT #{}: {} | K heat",
                    process.value(),
                    process_name(reg, process)
                ),
                icon,
            ),
            info("  Smallest exact charge:".to_owned(), icon),
            info(
                format!("  Ore: {}", material(reg, charge.ore, charge.ore_mass)),
                icon,
            ),
            info(
                format!(
                    "  Reductant: {}",
                    material(reg, charge.reductant, charge.reductant_mass)
                ),
                Icon::Material(charge.reductant),
            ),
        ];
        for key in charge.alternative_reductants.into_iter().flatten() {
            group.push(info(
                format!("  Or: {}", material(reg, key, charge.reductant_mass)),
                Icon::Material(key),
            ));
        }
        for (label, key, mass) in [
            ("Product", charge.primary, charge.primary_mass),
            ("Residue", charge.residue, charge.residue_mass),
        ] {
            group.push(info(
                format!("  {label}: {}", material(reg, key, mass)),
                Icon::Material(key),
            ));
        }
        group.push(info(
            "  Requires separate compatible product and residue storage | T".to_owned(),
            icon,
        ));
        append_providers(reg, process, icon, &mut group);
        append_matching(rows, group, query);
    }
}

fn append_infrastructure_rows(reg: &Registries, query: &str, rows: &mut Vec<CraftRow>) {
    let jar_body = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let icon = Icon::Material(jar_body);
    append_matching(
        rows,
        vec![
            info(
                "BUILD WATER: ceramic water jar | T storage".to_owned(),
                icon,
            ),
            info(
                format!("  Input: {}", material(reg, jar_body, WATER_JAR_BODY_MASS)),
                icon,
            ),
            info(
                format!(
                    "  Capacity: {}mL | carry or collect rain under open sky",
                    WATER_JAR_CAPACITY.microliters() / 1000
                ),
                icon,
            ),
        ],
        query,
    );
    let travel_body = CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY);
    let icon = Icon::Material(travel_body);
    append_matching(
        rows,
        vec![
            info(
                "BUILD WATER: stone travel water jar | T storage".to_owned(),
                icon,
            ),
            info(
                format!(
                    "  Input: {}",
                    material(reg, travel_body, TRAVEL_WATER_JAR_BODY_MASS)
                ),
                icon,
            ),
            info(
                format!(
                    "  Capacity: {}mL | lighter travel vessel; cannot extend to a bank",
                    TRAVEL_WATER_JAR_CAPACITY.microliters() / 1000
                ),
                icon,
            ),
        ],
        query,
    );
    let basin_body = CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY);
    let icon = Icon::Material(basin_body);
    append_matching(
        rows,
        vec![
            info(
                "BUILD WATER: stationary stone rain basin | T storage".to_owned(),
                icon,
            ),
            info(
                format!(
                    "  Input: {}",
                    material(reg, basin_body, RAIN_BASIN_BODY_MASS)
                ),
                icon,
            ),
            info(
                format!(
                    "  Capacity: {}mL | wide-mouth collector; stationary",
                    RAIN_BASIN_CAPACITY.microliters() / 1000
                ),
                icon,
            ),
        ],
        query,
    );
    let stone_body = CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY);
    let icon = Icon::Material(stone_body);
    append_matching(
        rows,
        vec![
            info("BUILD WATER: stone water jar | T storage".to_owned(), icon),
            info(
                format!(
                    "  Input: {}",
                    material(reg, stone_body, STONE_WATER_JAR_BODY_MASS)
                ),
                icon,
            ),
            info(
                "  Capacity: 1000mL | hand-shaped, no kiln required".to_owned(),
                icon,
            ),
        ],
        query,
    );
    append_matching(
        rows,
        vec![
            info(
                "BUILD WATER: stationary stone water bank | T storage".to_owned(),
                icon,
            ),
            info(
                format!(
                    "  Input: {}",
                    material(reg, stone_body, STONE_WATER_BANK_BODY_MASS)
                ),
                icon,
            ),
            info(
                format!(
                    "  Max: {}mL | extend/reduce by 1 L per body; recover all when empty",
                    STONE_WATER_BANK_CAPACITY.microliters() / 1000
                ),
                icon,
            ),
        ],
        query,
    );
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
    ore_catalog::append_rows(reg, &query, &mut rows);
    append_thermal_rows(reg, &query, &mut rows);
    append_reaction_rows(reg, &query, &mut rows);
    append_infrastructure_rows(reg, &query, &mut rows);
    rows
}
