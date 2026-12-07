//! Player-facing, exact-local lead precipitation.
use std::fmt::Write as _;

use deep_hearth::content::{FORM_CHIP, FORM_CRUSHED, FORM_SCRAP, MATERIAL_GALENA, MATERIAL_IRON};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::ore_processing::{
    GALENA_PRECIPITATION_CHARGE, PlayerPrecipitationRequest, galena_precipitation_energy,
    validate_start_player_precipitation,
};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, power, storage, view};

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let charge = GALENA_PRECIPITATION_CHARGE;
    let energy = galena_precipitation_energy(registries).ok_or("Lead reaction unavailable")?;
    let mut out = format!(
        "Lead precipitation: {} g pure crushed galena + {} g pure iron scrap or chips -> {} g molten lead + {} g hot iron sulfide matte. Requires {} electrical energy.\nUse 'smelt GALENA_STACK IRON_STACK STATION POWER VESSEL RESIDUE'. Both inputs must share one source (pack or local container). Station indices: 'gear'; power indices: 'power'; output indices: 'storage'.\nBuild a four-pot arc furnace (assemble 46), a double-rack electrical buffer (build-power 18 or upgrade the copper-rack buffer), and a refractory vessel (place-store 13). Designate ground for hot solid matte. Charge the buffer before starting; use 'thermal find lead' to cast the metal. Tin and iron oxide reduction are not this reaction.\nLocal reactant stacks:\n",
        view::grams(charge.galena),
        view::grams(charge.iron),
        view::grams(charge.lead),
        view::grams(charge.matte),
        power::joule_label(energy)
    );
    let mut found = false;
    for (index, stack) in storage::stacks(&inventory) {
        let commodity = stack.commodity();
        let material = commodity.material();
        if (material == MATERIAL_GALENA && commodity.form() == FORM_CRUSHED)
            || (material == MATERIAL_IRON && matches!(commodity.form(), FORM_SCRAP | FORM_CHIP))
        {
            found = true;
            let _ = writeln!(
                out,
                "  {index}: {} | {} g | {}",
                if material == MATERIAL_GALENA {
                    "crushed galena"
                } else {
                    "iron scrap/chips"
                },
                view::grams(stack.mass()),
                if stack.composition().parts_per_million(material) == 1_000_000 {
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

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let stations = equipment::local_stationary(state);
    let stores = power::stores(registries, state);
    let request = PlayerPrecipitationRequest {
        galena: storage::stack(&inventory, args[0])?,
        iron: storage::stack(&inventory, args[1])?,
        equipment: stations[parse_index(args[2], stations.len())? - 1],
        energy_store: stores[parse_index(args[3], stores.len())? - 1],
        lead_destination: storage::destination(&inventory, args[4])?,
        matte_destination: storage::destination(&inventory, args[5])?,
    };
    let (preview, validated) = validate_start_player_precipitation(registries, state, request)
        .map_err(super::errors::work_start_error)?;
    validated.commit(state).map_err(|e| e.to_string())?;
    Ok(format!(
        "Started lead precipitation: {} electrical energy, {}. Both output destinations reserved. Cast molten lead after completion.\n",
        power::joule_label(preview.required_energy),
        activity::gathering_duration(preview.duration.value())
    ))
}
