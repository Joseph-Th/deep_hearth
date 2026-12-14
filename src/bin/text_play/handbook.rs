//! Authored commodity relationships, without inspecting or predicting undiscovered world state.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use deep_hearth::Registries;
use deep_hearth::core::quantity::Mass;
use deep_hearth::energy::EnergyStoreDefinitionId;
use deep_hearth::equipment::EquipmentDefinitionId;
use deep_hearth::inventory::StorageDefinitionId;
use deep_hearth::ore_processing::ChemicalReactionKind;
use deep_hearth::production::ProcessId;
use deep_hearth::registry::{
    CommoditySource, CommodityUse, EquipmentDisassemblyRecovery, ProcessExecutionFamily,
};

use super::view;

pub(super) fn search(registries: &Registries, query: &str) -> String {
    let query = query.to_ascii_lowercase();
    let mut matches = registries
        .materials()
        .commodities()
        .filter_map(|commodity| {
            let name = registries.materials().commodity_name(commodity)?;
            name.to_ascii_lowercase()
                .contains(&query)
                .then_some((commodity, name))
        })
        .collect::<Vec<_>>();
    if matches
        .iter()
        .any(|(_, name)| name.eq_ignore_ascii_case(&query))
    {
        matches.retain(|(_, name)| name.eq_ignore_ascii_case(&query));
    }
    let [(commodity, name)] = matches.as_slice() else {
        if matches.is_empty() {
            return format!(
                "No authored commodity matches '{query}'. Try a shorter material or form name.\n"
            );
        }
        let mut out =
            String::from("Matching commodities (use 'materials NAME' with the full name):\n");
        for (_, name) in matches {
            let _ = writeln!(out, "  {name}");
        }
        return out;
    };
    let entry = registries
        .commodity_handbook_entry(*commodity)
        .expect("authored commodity");
    let mut out = format!(
        "{name}\nAuthored relationships only; no guarantee of local availability, acquisition, or admission. Check inventory and the indicated action catalogs.\nSources:\n"
    );
    for source in entry.sources() {
        let _ = writeln!(out, "  {}", source_label(registries, *source, name));
    }
    append_habitat_guidance(&mut out, registries, *commodity);
    append_mineral_guidance(&mut out, registries, *commodity);
    if *commodity
        == deep_hearth::material::CommodityKey::new(
            deep_hearth::content::MATERIAL_COPPER,
            deep_hearth::content::FORM_ORE,
        )
    {
        out.push_str("  Natural mining: search with 'trek DIRECTION CELLS rugged prospect' or 'trek DIRECTION CELLS rugged find copper ore'. Stand at copper-stained rock, inspect 'surveys', and try 'work prospect copper 4' for an exact-site hand survey. A geological sampling hammer improves uncertain evidence. Inspect 'knowledge' and 'mine'; a knapped stone pick can work suitable deposits. A survey need not reveal a mineable deposit.\n");
    }
    if entry.sources().is_empty() {
        out.push_str("  No source in the handbook. Survey-bound deposits require acquired geological evidence; inspect 'look', 'mine' and 'surveys'.\n");
    }
    out.push_str("Uses:\n");
    for usage in entry.uses() {
        let _ = writeln!(out, "  {}", use_label(registries, *usage));
    }
    if entry.uses().is_empty() {
        out.push_str("  No use in the handbook. Other direct world interactions are separate.\n");
    }
    out
}

/// Authored regional preferences, not a resource locator or a probability of
/// finding a parcel at any specific location.
pub(super) fn append_habitat_guidance(
    out: &mut String,
    registries: &Registries,
    commodity: deep_hearth::material::CommodityKey,
) {
    use deep_hearth::world::{HabitatKind, loose_material_habitat_preferences};
    let preferences = loose_material_habitat_preferences(commodity);
    if preferences.len() < 2
        || preferences.first().map(|(_, w)| w) == preferences.last().map(|(_, w)| w)
    {
        return;
    }
    let best = preferences[0].1;
    let habitats = preferences
        .iter()
        .take_while(|(_, weight)| *weight == best)
        .map(|(habitat, _)| match habitat {
            HabitatKind::DampGrove => "damp grove",
            HabitatKind::MixedWoodland => "mixed woodland",
            HabitatKind::DryScrub => "dry scrub",
        })
        .collect::<Vec<_>>()
        .join(" or ");
    let name = registries
        .materials()
        .commodity_name(commodity)
        .unwrap_or("material");
    let _ = writeln!(
        out,
        "  Natural loose-material search: {name} is favored in {habitats}. Other habitats and acquisition routes can still supply it; no location or remaining amount is guaranteed."
    );
}

/// Explain authored search opportunities without disclosing any world seed
/// or unobserved coordinates. Both handbook and focused travel use it.
pub(super) fn append_mineral_guidance(
    out: &mut String,
    registries: &Registries,
    commodity: deep_hearth::material::CommodityKey,
) {
    let preferences =
        deep_hearth::world::mineral_outcrop_preferences(registries.world(), commodity);
    let Some(&(_, best)) = preferences.first() else {
        return;
    };
    let names = preferences
        .iter()
        .take_while(|&&(_, weight)| weight == best)
        .map(|&(province, _)| province.name())
        .collect::<Vec<_>>()
        .join(" or ");
    let name = registries
        .materials()
        .commodity_name(commodity)
        .unwrap_or("mineral");
    let _ = writeln!(
        out,
        "  Surface geology: {name} outcrops are most favored in {names}. Check the current regional geology in 'look'; use 'look minerals {name}' from different vantage points. This is regional tendency, not a location or guarantee."
    );
}

fn grams(mass: Mass) -> String {
    format!("{} g", view::grams(mass))
}

fn equipment(registries: &Registries, id: EquipmentDefinitionId) -> &str {
    registries
        .equipment()
        .get_equipment(id)
        .expect("authored equipment")
        .name()
}

fn storage(registries: &Registries, id: StorageDefinitionId) -> &str {
    registries
        .storage()
        .get(id)
        .expect("authored storage")
        .name()
}

fn store(registries: &Registries, id: EnergyStoreDefinitionId) -> &str {
    registries
        .energy()
        .get_store(id)
        .expect("authored energy store")
        .name()
}

fn process_label(registries: &Registries, id: ProcessId) -> String {
    use ProcessExecutionFamily::*;
    let name = registries
        .production()
        .get_process(id)
        .expect("authored process")
        .name();
    let family = registries
        .process_topology(id)
        .expect("authored topology")
        .execution_family();
    let guide = match family {
        ManualCraft => format!("recipes find {name}"),
        PoweredCraft => format!("workshop find {name}"),
        ManualComminution | ManualSeparation => "ore".to_owned(),
        Comminution => format!("crush find {name}"),
        Screening => format!("screen find {name}"),
        ConstituentSeparation => format!("separate find {name}"),
        ChemicalReaction => match registries
            .ore_processing()
            .get_chemical_reaction(id)
            .expect("authored reaction")
            .kind()
        {
            ChemicalReactionKind::LeadPrecipitation => "smelt lead",
            ChemicalReactionKind::HematiteReduction => "smelt iron",
            ChemicalReactionKind::TinReduction => "smelt tin",
        }
        .to_owned(),
        SensibleHeating | SensibleCooling | Melting | Casting => format!("thermal find {name}"),
    };
    format!("{name} ({}) | inspect '{guide}'", id.value())
}

/// Cross-reference specialist operations from the recipe search, using the
/// same authored relationships and action routing as the material handbook.
pub(super) fn append_processing_search_matches(
    registries: &Registries,
    query: &str,
    output: &mut String,
) {
    let mut processes: BTreeSet<_> = registries
        .production()
        .definitions()
        .filter(|definition| definition.name().to_ascii_lowercase().contains(query))
        .map(|definition| definition.id())
        .collect();
    for commodity in registries.materials().commodities().filter(|&commodity| {
        registries
            .materials()
            .commodity_name(commodity)
            .is_some_and(|name| name.to_ascii_lowercase().contains(query))
    }) {
        let entry = registries
            .commodity_handbook_entry(commodity)
            .expect("authored commodity");
        processes.extend(entry.sources().iter().filter_map(|source| match *source {
            CommoditySource::ManualCraft { process, .. }
            | CommoditySource::OreProcessing { process }
            | CommoditySource::ThermalPhaseChange { process }
            | CommoditySource::ThermalConditioning { process } => Some(process),
            _ => None,
        }));
        processes.extend(entry.uses().iter().filter_map(|usage| match *usage {
            CommodityUse::ManualCraft { process, .. }
            | CommodityUse::OreProcessing { process }
            | CommodityUse::ThermalPhaseChange { process }
            | CommodityUse::ThermalConditioning { process } => Some(process),
            _ => None,
        }));
    }
    let powered = processes
        .iter()
        .flat_map(|&process| registries.crafting().powered_variants(process))
        .map(|variant| variant.process())
        .collect::<Vec<_>>();
    processes.extend(powered);
    for process in processes {
        if registries
            .process_topology(process)
            .is_some_and(|topology| {
                topology.execution_family() != ProcessExecutionFamily::ManualCraft
            })
        {
            let _ = writeln!(
                output,
                "Matching specialist processing: {}",
                process_label(registries, process)
            );
        }
    }
}

fn crafting_label(
    registries: &Registries,
    process: ProcessId,
    mass: Mass,
    direction: &str,
) -> String {
    let mut out = format!(
        "{} per batch {direction}: {}",
        grams(mass),
        process_label(registries, process)
    );
    for variant in registries.crafting().powered_variants(process) {
        let _ = write!(
            out,
            "; powered alternative: {}",
            process_label(registries, variant.process())
        );
    }
    out
}

fn source_label(registries: &Registries, source: CommoditySource, name: &str) -> String {
    match source {
        CommoditySource::SurfaceGathering {
            maximum_batch_mass, ..
        } => format!(
            "Gather up to {} per batch; inspect 'gather' or search 'trek DIRECTION CELLS [rugged] find {name}'",
            grams(maximum_batch_mass)
        ),
        CommoditySource::TerrainExcavation { block } => format!(
            "Excavate {} with a suitable tool; inspect 'look DIRECTION', 'gear' and 'break DIRECTION'",
            registries
                .world()
                .get_block(block)
                .expect("authored block")
                .name()
        ),
        CommoditySource::TreeFelling => {
            "Fell a mature tree with a woodworking adze; inspect 'gear find adze', aim with 'look at X Y Z' and 'break at X Y Z', then gather the fallen timber".to_owned()
        }
        CommoditySource::FungalDecomposition => "Gather humus left by living fungi decomposing exposed timber or food trimmings on connected soil (monthly, after at least 30 world days of exposure)".to_owned(),
        CommoditySource::ManualCraft {
            process,
            output_mass,
        } => crafting_label(registries, process, output_mass, "output"),
        CommoditySource::EquipmentDisassembly {
            equipment: id,
            recovered_mass,
            recovery,
        } => {
            let condition = match recovery {
                EquipmentDisassemblyRecovery::PristineExact => "pristine",
                EquipmentDisassemblyRecovery::WornComponentSpent => "worn component",
            };
            format!(
                "Recover {} from {} ({condition}); inspect 'gear'",
                grams(recovered_mass),
                equipment(registries, id)
            )
        }
        CommoditySource::EnergyStoreDisassembly {
            store: id,
            recovered_mass,
        } => format!(
            "Recover {} from {}; inspect 'recover-energy'",
            grams(recovered_mass),
            store(registries, id)
        ),
        CommoditySource::StorageDismantling {
            storage: id,
            recovered_mass,
        } => format!(
            "Recover {} from {}; inspect 'storage'",
            grams(recovered_mass),
            storage(registries, id)
        ),
        CommoditySource::EquipmentMaintenanceSpent {
            equipment: id,
            full_service_mass,
        } => format!(
            "Up to {} spent material from servicing {}; inspect 'gear'",
            grams(full_service_mass),
            equipment(registries, id)
        ),
        CommoditySource::OreProcessing { process }
        | CommoditySource::ThermalPhaseChange { process }
        | CommoditySource::ThermalConditioning { process } => process_label(registries, process),
    }
}

fn use_label(registries: &Registries, usage: CommodityUse) -> String {
    match usage {
        CommodityUse::FungalDecomposition => "Drop on soil near living woodland fungi; monthly decay after 30 world days of exposure can replenish mycelium and leave humus. Stored matter does not qualify".to_owned(),
        CommodityUse::FoodConsumption { shelf_life } => format!(
            "Eat as food; nominal shelf life {}; inspect 'eat' for current freshness, portion and admission",
            view::runway_label(Some(shelf_life.value()))
        ),
        CommodityUse::ManualCraft {
            process,
            required_mass,
        } => crafting_label(registries, process, required_mass, "input"),
        CommodityUse::EquipmentAssembly {
            equipment: id,
            required_mass,
        } => format!(
            "{} to assemble {}; inspect 'gear find {}'",
            grams(required_mass),
            equipment(registries, id),
            equipment(registries, id)
        ),
        CommodityUse::EquipmentUpgrade {
            from,
            to,
            required_mass,
        } => format!(
            "{} to upgrade {} to {}; inspect 'gear'",
            grams(required_mass),
            equipment(registries, from),
            equipment(registries, to)
        ),
        CommodityUse::EquipmentMaintenance {
            equipment: id,
            full_service_mass,
        } => format!(
            "Up to {} to service {}; inspect 'gear'",
            grams(full_service_mass),
            equipment(registries, id)
        ),
        CommodityUse::StorageConstruction {
            storage: id,
            required_mass,
        } => format!(
            "{} to construct {}; inspect 'storage all'",
            grams(required_mass),
            storage(registries, id)
        ),
        CommodityUse::EnergyStoreAssembly {
            store: id,
            required_mass,
        } => format!(
            "{} to build {}; inspect 'power', 'thermal' or 'fire'",
            grams(required_mass),
            store(registries, id)
        ),
        CommodityUse::StructuralConstruction { member, required_mass } => format!(
            "{} per {}; inspect 'plan-at' for nearby placement and 'structures' for recovery",
            grams(required_mass),
            member.name()
        ),
        CommodityUse::EnergyStoreUpgrade {
            from,
            to,
            required_mass,
        } => format!(
            "{} to upgrade {} to {}; inspect 'power'",
            grams(required_mass),
            store(registries, from),
            store(registries, to)
        ),
        CommodityUse::Combustion {
            store: id,
            maximum_charge_mass,
        } => format!(
            "Fuel: up to {} per charge in {}; inspect 'fire' or 'thermal'",
            grams(maximum_charge_mass),
            store(registries, id)
        ),
        CommodityUse::OreProcessing { process }
        | CommodityUse::ThermalPhaseChange { process }
        | CommodityUse::ThermalConditioning { process } => process_label(registries, process),
    }
}

#[cfg(test)]
#[path = "handbook_tests.rs"]
mod tests;
