//! Player-facing exact-local chemical workshop.
use super::{activity, command::parse_index, equipment, power, storage, view};
use deep_hearth::content::{
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA, PROCESS_REDUCE_CASSITERITE, PROCESS_REDUCE_HEMATITE,
};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::ore_processing::{
    ChemicalReactionKind, PlayerReactionRequest, chemical_reaction_energy,
    validate_start_player_reaction,
};
use deep_hearth::production::ProcessId;
use deep_hearth::{AppState, Registries};
use std::fmt::Write as _;

pub(super) fn command(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let (process, operands) = match args {
        ["iron", rest @ ..] => (PROCESS_REDUCE_HEMATITE, rest),
        ["tin", rest @ ..] => (PROCESS_REDUCE_CASSITERITE, rest),
        ["lead", rest @ ..] => (PROCESS_PRECIPITATE_LEAD_FROM_GALENA, rest),
        _ => (PROCESS_PRECIPITATE_LEAD_FROM_GALENA, args),
    };
    match operands {
        [] => catalog(registries, state, process),
        [_, _, _, _, _, _] => start(registries, state, process, operands),
        _ => Err("Use 'smelt [lead|tin|iron]' or 'smelt [lead|tin|iron] ORE REDUCTANT STATION POWER PRODUCT RESIDUE'".to_owned()),
    }
}

fn catalog(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let definition = registries
        .ore_processing()
        .get_chemical_reaction(process)
        .ok_or("Reaction unavailable")?;
    let charge = definition.charge();
    let energy =
        chemical_reaction_energy(registries, process).ok_or("Reaction energy unavailable")?;
    let name = |key| {
        registries
            .materials()
            .commodity_name(key)
            .unwrap_or("unknown material")
    };
    let (title, reductant, guidance) = match definition.kind() {
        ChemicalReactionKind::LeadPrecipitation => (
            "Lead precipitation",
            "iron scrap, chips or reduced bloom",
            "Build a four-pot arc furnace (assemble 46), double-rack electrical buffer (build-power 18), refractory vessel (place-store 13), and designate ground for hot solid matte. Cast via 'thermal find lead'. See 'smelt iron' for a route from hematite and 'smelt tin' for tin oxide.",
        ),
        ChemicalReactionKind::HematiteReduction => (
            "Iron reduction",
            "crushed graphite",
            "Build a sealed oxide reduction furnace (assemble 65), quad-rack electrical buffer (build-power 19), and sealed refractory exhaust receiver (place-store 14). Designate open ground for hot solid iron bloom. Cool using 'wait cool CONTAINER' or 'thermal find bloom'; cooled bloom supplies 'smelt lead'. Further iron melting requires high-temperature equipment.",
        ),
        ChemicalReactionKind::TinReduction => (
            "Tin reduction",
            "crushed graphite",
            "Build a sealed oxide reduction furnace (assemble 65), quad-rack electrical buffer (build-power 19), refractory vessel (place-store 13), and sealed refractory exhaust receiver (place-store 14). The receiver must have enough remaining capacity; captured gas cannot be hand-transferred or vented. Cast via 'thermal find tin'.",
        ),
    };
    let mut out = format!(
        "{title}: {} g pure {} + {} g pure {reductant} -> {} g {} + {} g {}. Requires {} electrical energy.\nUse 'smelt [lead|tin|iron] ORE REDUCTANT STATION POWER PRODUCT RESIDUE'. Both inputs must share one source (pack or local container). Station indices: 'gear'; power indices: 'power'; output indices: 'storage'.\n{guidance}\nLocal reactant stacks:\n",
        view::grams(charge.ore_mass),
        name(charge.ore),
        view::grams(charge.reductant_mass),
        view::grams(charge.primary_mass),
        name(charge.primary),
        view::grams(charge.residue_mass),
        name(charge.residue),
        power::joule_label(energy)
    );
    let mut found = false;
    for (index, stack) in storage::stacks(&inventory) {
        let commodity = stack.commodity();
        if commodity == charge.ore || charge.matches_reductant(commodity) {
            found = true;
            let _ = writeln!(
                out,
                "  {index}: {} | {} g | {}",
                name(commodity),
                view::grams(stack.mass()),
                if stack.composition().parts_per_million(commodity.material()) == 1_000_000 {
                    "pure"
                } else {
                    "mixed; sort first"
                }
            );
        }
    }
    if !found {
        out.push_str("  No matching reactant stacks.\n");
    }
    Ok(out)
}

fn start(
    registries: &Registries,
    state: &mut AppState,
    process: ProcessId,
    args: &[&str],
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let request = PlayerReactionRequest {
        process,
        ore: storage::stack(&inventory, args[0])?,
        reductant: storage::stack(&inventory, args[1])?,
        equipment: stations[parse_index(args[2], stations.len())? - 1],
        energy_store: stores[parse_index(args[3], stores.len())? - 1],
        primary_destination: storage::destination(&inventory, args[4])?,
        residue_destination: storage::destination(&inventory, args[5])?,
    };
    let (preview, validated) = validate_start_player_reaction(registries, state, request)
        .map_err(super::errors::work_start_error)?;
    validated.commit(state).map_err(|e| e.to_string())?;
    let name = registries
        .production()
        .get_process(process)
        .expect("authored chemical reaction")
        .name();
    Ok(format!(
        "Started {name}: {} electrical energy, {}. Both output destinations reserved.\n",
        power::joule_label(preview.required_energy),
        activity::gathering_duration(preview.duration.value())
    ))
}
