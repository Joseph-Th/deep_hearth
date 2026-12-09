//! Read-only rendering of the canonical commodity relationship projection.

use super::{CraftRow, geology_menu::grams};
use crate::icons::Icon;
use deep_hearth::Registries;
use deep_hearth::core::quantity::Mass;
use deep_hearth::energy::EnergyStoreDefinitionId;
use deep_hearth::equipment::EquipmentDefinitionId;
use deep_hearth::inventory::StorageDefinitionId;
use deep_hearth::material::CommodityKey;
use deep_hearth::production::ProcessId;
use deep_hearth::registry::{
    CommoditySource, CommodityUse, EquipmentDisassemblyRecovery, ProcessExecutionFamily,
};

pub(super) fn matches<'a>(reg: &'a Registries, query: &str) -> Vec<(CommodityKey, &'a str)> {
    let query = query.trim().to_ascii_lowercase();
    let mut entries: Vec<_> = reg
        .materials()
        .commodities()
        .filter_map(|key| {
            let name = reg.materials().commodity_name(key)?;
            name.to_ascii_lowercase()
                .contains(&query)
                .then_some((key, name))
        })
        .collect();
    entries.sort_by_key(|(key, name)| (name.to_ascii_lowercase(), *key));
    entries
}

fn row(key: CommodityKey, label: impl Into<String>) -> CraftRow {
    CraftRow {
        label: label.into(),
        icon: Icon::Material(key),
        action: None,
    }
}

fn mass(value: Mass) -> String {
    format!("{}g", grams(value))
}

fn equipment(reg: &Registries, id: EquipmentDefinitionId) -> &str {
    reg.equipment()
        .get_equipment(id)
        .expect("authored equipment")
        .name()
}

fn store(reg: &Registries, id: EnergyStoreDefinitionId) -> &str {
    reg.energy()
        .get_store(id)
        .expect("authored energy store")
        .name()
}

fn store_route(reg: &Registries, id: EnergyStoreDefinitionId) -> &'static str {
    if reg
        .energy()
        .get_store(id)
        .expect("authored store")
        .carrier()
        == deep_hearth::energy::EnergyCarrier::Thermal
    {
        "K heat"
    } else {
        "P power"
    }
}

fn storage(reg: &Registries, id: StorageDefinitionId) -> &str {
    reg.storage().get(id).expect("authored storage").name()
}

fn process(reg: &Registries, id: ProcessId) -> String {
    use ProcessExecutionFamily::*;
    let name = reg
        .production()
        .get_process(id)
        .expect("authored process")
        .name();
    let route = match reg
        .process_topology(id)
        .expect("authored topology")
        .execution_family()
    {
        ManualCraft => "F craft",
        PoweredCraft => "U fabrication",
        ManualComminution | ManualSeparation => "M ore",
        Comminution | Screening | ConstituentSeparation => "O mill",
        ChemicalReaction | SensibleHeating | SensibleCooling | Melting | Casting => "K heat",
    };
    format!("{name} | {route}")
}

fn craft(reg: &Registries, id: ProcessId, amount: Mass, direction: &str) -> Vec<String> {
    let mut labels = vec![format!(
        "{} {direction}/batch: {}",
        mass(amount),
        process(reg, id)
    )];
    labels.extend(
        reg.crafting()
            .powered_variants(id)
            .map(|variant| format!("  Powered: {}", process(reg, variant.process()))),
    );
    labels
}

fn source(reg: &Registries, source: CommoditySource) -> Vec<String> {
    use CommoditySource::*;
    vec![match source {
        SurfaceGathering {
            maximum_batch_mass, ..
        } => format!("Gather up to {}/batch | H gather", mass(maximum_batch_mass)),
        TerrainExcavation { block } => format!(
            "Excavate {} | equip tool, aim + LMB",
            reg.world().get_block(block).expect("authored block").name()
        ),
        TreeFelling => {
            "Fell mature tree | equip woodworking adze, aim + LMB, then H gather".to_owned()
        }
        FungalDecomposition => {
            "Humus from fungal decay of exposed timber or food trimmings (30+ days) | H gather"
                .to_owned()
        }
        ManualCraft {
            process,
            output_mass,
        } => return craft(reg, process, output_mass, "output"),
        EquipmentDisassembly {
            equipment: id,
            recovered_mass,
            recovery,
        } => format!(
            "Recover {} from {} ({}) | G gear",
            mass(recovered_mass),
            equipment(reg, id),
            match recovery {
                EquipmentDisassemblyRecovery::PristineExact => "pristine",
                EquipmentDisassemblyRecovery::WornComponentSpent => "worn",
            }
        ),
        EnergyStoreDisassembly {
            store: id,
            recovered_mass,
        } => format!(
            "Recover {} from {} | {}",
            mass(recovered_mass),
            store(reg, id),
            store_route(reg, id)
        ),
        StorageDismantling {
            storage: id,
            recovered_mass,
        } => format!(
            "Recover {} from {} | T store",
            mass(recovered_mass),
            storage(reg, id)
        ),
        EquipmentMaintenanceSpent {
            equipment: id,
            full_service_mass,
        } => format!(
            "Up to {} spent from servicing {} | G gear",
            mass(full_service_mass),
            equipment(reg, id)
        ),
        OreProcessing { process: id }
        | ThermalPhaseChange { process: id }
        | ThermalConditioning { process: id } => process(reg, id),
    }]
}

fn usage(reg: &Registries, usage: CommodityUse) -> Vec<String> {
    use CommodityUse::*;
    vec![match usage {
        FungalDecomposition => {
            "Drop on soil near living fungi | monthly decay after 30+ days creates humus".to_owned()
        }
        FoodConsumption { shelf_life } => {
            let days = reg.core().calendar().ticks_per_day();
            let ticks = shelf_life.value();
            let lifetime = if ticks % days == 0 {
                format!("{} world days", ticks / days)
            } else {
                format!("{ticks} simulation ticks")
            };
            format!("Eat | nominal shelf life {lifetime} | L food")
        }
        ManualCraft {
            process,
            required_mass,
        } => return craft(reg, process, required_mass, "input"),
        EquipmentAssembly {
            equipment: id,
            required_mass,
        } => format!(
            "{} to assemble {} | G gear",
            mass(required_mass),
            equipment(reg, id)
        ),
        EquipmentUpgrade {
            from,
            to,
            required_mass,
        } => format!(
            "{} upgrade {} to {} | G gear",
            mass(required_mass),
            equipment(reg, from),
            equipment(reg, to)
        ),
        EquipmentMaintenance {
            equipment: id,
            full_service_mass,
        } => format!(
            "Up to {} to service {} | G gear",
            mass(full_service_mass),
            equipment(reg, id)
        ),
        StorageConstruction {
            storage: id,
            required_mass,
        } => format!(
            "{} to construct {} | T store",
            mass(required_mass),
            storage(reg, id)
        ),
        EnergyStoreAssembly {
            store: id,
            required_mass,
        } => format!(
            "{} to build {} | {}",
            mass(required_mass),
            store(reg, id),
            store_route(reg, id)
        ),
        StructuralConstruction {
            member,
            required_mass,
        } => format!(
            "{} per {} | N build/recover",
            mass(required_mass),
            member.name()
        ),
        EnergyStoreUpgrade {
            from,
            to,
            required_mass,
        } => format!(
            "{} upgrade {} to {} | {}",
            mass(required_mass),
            store(reg, from),
            store(reg, to),
            store_route(reg, from)
        ),
        Combustion {
            store: id,
            maximum_charge_mass,
        } => format!(
            "Fuel up to {}/charge in {} | K heat",
            mass(maximum_charge_mass),
            store(reg, id)
        ),
        OreProcessing { process: id }
        | ThermalPhaseChange { process: id }
        | ThermalConditioning { process: id } => process(reg, id),
    }]
}

pub(super) fn rows(reg: &Registries, query: &str, selected: Option<CommodityKey>) -> Vec<CraftRow> {
    let Some(key) = selected else {
        return matches(reg, query)
            .into_iter()
            .map(|(key, name)| row(key, name))
            .collect();
    };
    let Some(entry) = reg.commodity_handbook_entry(key) else {
        return Vec::new();
    };
    let mut rows = vec![
        row(key, entry.name()),
        row(key, "Authored relationships only; not current availability"),
        row(key, "SOURCES"),
    ];
    if entry.sources().is_empty() {
        rows.push(row(
            key,
            "No authored source here | M geology for surveyed deposits",
        ));
    }
    for &relation in entry.sources() {
        append_labels(key, source(reg, relation), &mut rows);
    }
    rows.push(row(key, "USES"));
    if entry.uses().is_empty() {
        rows.push(row(
            key,
            "No authored use here; direct world interactions may differ",
        ));
    }
    for &relation in entry.uses() {
        append_labels(key, usage(reg, relation), &mut rows);
    }
    rows
}

// The HUD's smallest detailed row fits 96 glyphs. Preserve long equipment
// names and action routes by wrapping rather than silently dropping words.
fn append_labels(key: CommodityKey, labels: Vec<String>, rows: &mut Vec<CraftRow>) {
    for label in labels {
        let mut line = String::new();
        for word in label.split_whitespace() {
            if line.chars().count() + 1 + word.chars().count() > 92 && !line.is_empty() {
                rows.push(row(key, line));
                line = "    ".to_owned();
            }
            if !line.is_empty() && !line.ends_with(' ') {
                line.push(' ');
            }
            line.push_str(word);
        }
        rows.push(row(key, line));
    }
}
