//! Manual power generation through real local equipment and finite stores.

use std::fmt::Write as _;

use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Energy;
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinitionId, EnergyStoreId, EnergyStoreUpgradeError,
    validate_assemble_energy_store, validate_disassemble_energy_store,
    validate_upgrade_energy_store,
};
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::labor::{
    ManualPowerDestinationTargetAssessment, ManualPowerDestinationTargetBlocker,
    ManualPowerDestinationTargetRequest, ManualPowerEnergyEnvelopeRequest, ManualPowerMethodId,
    ManualPowerRequest, assess_manual_power_destination_target,
    assess_manual_power_energy_envelope, validate_start_manual_power,
};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, fire, storage, view};

/// Recovery covers all local embodied energy stores, including campfires,
/// thermal beds and electrical buffers. Stable IDs are explicit here so the
/// different power/fire/thermal display indexes can never be confused.
pub(super) fn recovery_catalog(
    registries: &Registries,
    state: &AppState,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let destination = inventory.carried().stockpile();
    let mut out = String::from(
        "Energy infrastructure recovery (recover-energy ID [to CONTAINER]; stable store IDs):\n",
    );
    for record in state.available_local_energy_stores() {
        let name = registries
            .energy()
            .get_store(record.definition())
            .expect("authored store")
            .name();
        let readiness =
            validate_disassemble_energy_store(registries, state, record.id(), destination);
        let _ = writeln!(
            out,
            "  {}. {name} | {} stored | {} g embodied | {}",
            record.id().value(),
            joule_label(record.stored()),
            view::grams(record.embodied_mass()),
            readiness.map_or_else(|e| e.to_string(), |_| "ready".to_owned())
        );
    }
    Ok(out)
}

pub(super) fn recover(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let value = args[0]
        .parse::<u64>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or("store IDs must be positive integers")?;
    let id = EnergyStoreId::new(value);
    let record = state
        .available_local_energy_stores()
        .find(|store| store.id() == id)
        .ok_or("use a local store ID from recover-energy")?;
    let name = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store")
        .name();
    let mass = record.embodied_mass();
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let destination = match &args[1..] {
        [] => inventory.carried().stockpile(),
        ["to", target] => storage::destination(&inventory, target)?,
        _ => return Err("usage: recover-energy ID [to CONTAINER]".to_owned()),
    };
    let _ = validate_disassemble_energy_store(registries, state, id, destination)
        .map_err(|e| e.to_string())?
        .commit(state)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Recovered {} g of {name} materials into the selected destination.\n",
        view::grams(mass)
    ))
}

pub(super) fn stores(registries: &Registries, state: &AppState) -> Vec<EnergyStoreId> {
    state
        .available_local_energy_stores()
        .filter(|store| {
            registries
                .energy()
                .get_store(store.definition())
                .is_some_and(|definition| definition.carrier() != EnergyCarrier::Thermal)
        })
        .map(|store| store.id())
        .collect()
}

fn positive_id(text: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or_else(|| "definition IDs must be positive integers".to_owned())
}

fn joules(text: &str) -> Result<Energy, String> {
    let amount = super::quantity::parse_decimal_units(text, "energy", "joules", 9)?;
    if amount == 0 {
        return Err("energy must be positive".to_owned());
    }
    Ok(Energy::from_nanojoules(amount))
}

fn upgrade_blocker(registries: &Registries, error: EnergyStoreUpgradeError) -> String {
    match error {
        EnergyStoreUpgradeError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EnergyStoreUpgradeError::UpgradeMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand assembly",
        ),
        EnergyStoreUpgradeError::StoreNotEmpty { stored, .. } => format!(
            "store still holds {}; it must be empty before upgrading",
            joule_label(stored)
        ),
        other => other.to_string(),
    }
}

pub(super) fn joule_label(energy: Energy) -> String {
    let n = energy.nanojoules();
    let fraction = format!("{:09}", n % 1_000_000_000);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{} J", n / 1_000_000_000)
    } else {
        format!("{}.{fraction} J", n / 1_000_000_000)
    }
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = inventory.carried().stockpile();
    let mut out = String::from("Power stores (build-power DEFINITION):\n");
    for definition in registries.energy().definitions().filter(|definition| {
        definition.carrier() != EnergyCarrier::Thermal && definition.assembly_profile().is_some()
    }) {
        let readiness = validate_assemble_energy_store(registries, state, definition.id(), source);
        let _ = writeln!(
            out,
            "  {}. {} | {} capacity | {}",
            definition.id().value(),
            definition.name(),
            joule_label(definition.capacity()),
            readiness.map_or_else(
                |e| fire::assembly_blocker(registries, e),
                |_| "ready".to_owned()
            )
        );
        for input in definition
            .assembly_profile()
            .expect("assemblable store")
            .inputs()
        {
            let _ = writeln!(
                out,
                "     Requires {} g {}",
                view::grams(input.mass()),
                registries
                    .materials()
                    .commodity_name(input.commodity())
                    .unwrap_or("material")
            );
        }
    }
    out.push_str("Local power stores:\n");
    let local = stores(registries, state);
    for (index, id) in local.iter().enumerate() {
        let record = state.energy().get_store(*id).expect("local store");
        let definition = registries
            .energy()
            .get_store(record.definition())
            .expect("authored store");
        let _ = writeln!(
            out,
            "  {}. {} | {} / {}",
            index + 1,
            definition.name(),
            joule_label(record.stored()),
            joule_label(definition.capacity())
        );
        for target in registries.energy().definitions().filter(|target| {
            target
                .upgrade_profile()
                .is_some_and(|profile| profile.from() == record.definition())
        }) {
            let readiness =
                validate_upgrade_energy_store(registries, state, *id, target.id(), source);
            let _ = writeln!(
                out,
                "     upgrade-power {} {}: {} | {}",
                index + 1,
                target.id().value(),
                target.name(),
                readiness.map_or_else(|e| upgrade_blocker(registries, e), |_| "ready".to_owned())
            );
        }
    }
    if local.is_empty() {
        out.push_str("  (none)\n");
    }
    let tools = inventory
        .equipment()
        .iter()
        .enumerate()
        .map(|(i, item)| (format!("with {}", i + 1), item.equipment()))
        .chain(
            equipment::local_stationary(state)
                .into_iter()
                .enumerate()
                .map(|(i, id)| (format!("at {}", i + 1), id)),
        )
        .collect::<Vec<_>>();
    out.push_str("Manual generation (generate METHOD STORE JOULES|fill with TOOL | at STATION):\n");
    for method in registries.labor().manual_power_definitions() {
        let name = registries
            .capabilities()
            .get_capability(method.power_capability())
            .map_or("power output", |definition| definition.name());
        let _ = writeln!(
            out,
            "  {}. {name} ({:?})",
            method.id().value(),
            method.carrier()
        );
        for (label, id) in &tools {
            let Ok(provider) = resolve_available_equipment_provider(registries, state, *id) else {
                continue;
            };
            if !matches!(provider.get_capability(method.power_capability()), Some(CapabilityValue::Power(p)) if !p.is_zero())
            {
                continue;
            }
            let record = state
                .equipment()
                .get_equipment(*id)
                .expect("local provider");
            if record.supported_by().is_some() {
                continue;
            }
            let definition = registries
                .equipment()
                .get_equipment(record.definition())
                .expect("authored equipment");
            let _ = writeln!(out, "     {label} ({})", definition.name());
            for (i, store_id) in local.iter().enumerate() {
                let store = state.energy().get_store(*store_id).expect("local store");
                if registries
                    .energy()
                    .get_store(store.definition())
                    .is_some_and(|d| d.carrier() == method.carrier())
                {
                    let _ = writeln!(
                        out,
                        "       generate {} {} JOULES {label}",
                        method.id().value(),
                        i + 1
                    );
                }
            }
        }
    }
    out.push_str("Generation accepts decimal joules to 0.000000001 J, or fill to target a full store after the scheduled work (accounting for dissipation during generation). If the release capacity prevents an exact fill, the command reports the best attainable post-work charge; insufficient labor or equipment still blocks the request. Generation spends real player labor and reserves store capacity; exact admission checks wear, headroom, survival and work boundary. Stored mechanical energy may dissipate.\n");
    out.push_str("Line shafts: build mechanical buffers at opposite ends of a level straight run. Use plan-at STACK X Y Z and build-at STACK X Y Z with a wood handle for each grounded roller cell. A completed shaft equalizes charge automatically at up to 50 W with 20% loss per roller. Inspect each endpoint with power.\n");
    Ok(out)
}

pub(super) fn build(
    registries: &Registries,
    state: &mut AppState,
    id: &str,
) -> Result<String, String> {
    let id = EnergyStoreDefinitionId::new(positive_id(id)?);
    let definition = registries
        .energy()
        .get_store(id)
        .filter(|definition| {
            definition.carrier() != EnergyCarrier::Thermal
                && definition.assembly_profile().is_some()
        })
        .ok_or("use an assemblable definition from 'power'")?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let store =
        validate_assemble_energy_store(registries, state, id, inventory.carried().stockpile())
            .map_err(|e| fire::assembly_blocker(registries, e))?
            .commit(state)
            .map_err(|e| e.to_string())?;
    Ok(format!(
        "Built {} (store {}).\n",
        definition.name(),
        store.value()
    ))
}

pub(super) fn upgrade(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let local = stores(registries, state);
    let store = local[parse_index(args[0], local.len())? - 1];
    let target = EnergyStoreDefinitionId::new(positive_id(args[1])?);
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    validate_upgrade_energy_store(
        registries,
        state,
        store,
        target,
        inventory.carried().stockpile(),
    )
    .map_err(|e| upgrade_blocker(registries, e))?
    .commit(state)
    .map_err(|e| e.to_string())?;
    Ok("Upgraded local power store.\n".to_owned())
}

/// The existing physical charge-target projection accounts for the work duration
/// and passive loss. The exact returned charge is still admitted normally.
fn fill_energy(
    registries: &Registries,
    state: &AppState,
    method: ManualPowerMethodId,
    equipment: EquipmentId,
    store: EnergyStoreId,
) -> Result<Option<(Energy, Energy)>, String> {
    let record = state.energy().get_store(store).expect("local store");
    let capacity = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store")
        .capacity();
    let assessment = assess_manual_power_destination_target(
        registries,
        state,
        ManualPowerDestinationTargetRequest::new(method, equipment, store, capacity),
    )
    .map_err(super::errors::work_start_error)?;
    match assessment {
        ManualPowerDestinationTargetAssessment::AlreadySatisfied { .. } => Ok(None),
        ManualPowerDestinationTargetAssessment::Feasible(projection) => Ok(Some((
            projection.generated_energy(),
            projection.destination_energy_after(),
        ))),
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::DestinationCapacity) => {
            let envelope = assess_manual_power_energy_envelope(
                registries, state,
                ManualPowerEnergyEnvelopeRequest::new(method, equipment, store, capacity),
            ).map_err(super::errors::work_start_error)?;
            let energy = envelope.energy_for_maximum_destination();
            if energy.is_zero() {
                return Err("No single work order can increase this store's current charge with the selected generator.".to_owned());
            }
            Ok(Some((energy, envelope.maximum_destination_energy())))
        }
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::GenerationCapacity) => Err(
            "Cannot fill this store in one work order with the selected generator and its current condition; choose a smaller charge or service the equipment.".to_owned()
        ),
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::SurvivalReserve) => Err(
            "Insufficient survival reserves to fill this store in one work order; eat, drink, or request a smaller charge.".to_owned()
        ),
    }
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let [method, store, amount, kind, tool] = args else {
        return Err("usage: generate METHOD STORE JOULES|fill with TOOL | at STATION".to_owned());
    };
    let method = ManualPowerMethodId::new(positive_id(method)?);
    let local = stores(registries, state);
    let store = local[parse_index(store, local.len())? - 1];
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let id: EquipmentId = match *kind {
        "with" => {
            inventory.equipment()[parse_index(tool, inventory.equipment().len())? - 1].equipment()
        }
        "at" => {
            let stations = equipment::local_stationary(state);
            stations[parse_index(tool, stations.len())? - 1]
        }
        _ => {
            return Err("select a carried tool with 'with N' or local gear with 'at N'".to_owned());
        }
    };
    let (energy, projection) = if *amount == "fill" {
        let Some((energy, projected)) = fill_energy(registries, state, method, id, store)? else {
            return Ok(
                "The selected power store is already full; no generation started.\n".to_owned(),
            );
        };
        let capacity = registries
            .energy()
            .get_store(
                state
                    .energy()
                    .get_store(store)
                    .expect("local store")
                    .definition(),
            )
            .expect("authored store")
            .capacity();
        (
            energy,
            format!(
                " Projected completion charge: {} / {}.",
                joule_label(projected),
                joule_label(capacity)
            ),
        )
    } else {
        (joules(amount)?, String::new())
    };
    let work = validate_start_manual_power(
        registries,
        state,
        ManualPowerRequest::new(method, id, store, energy),
    )
    .map_err(super::errors::work_start_error)?
    .commit(state)
    .map_err(|e| e.to_string())?;
    Ok(format!(
        "Started generation of {}. Scheduled work: {}.{projection} Use 'wait finish'.\n",
        joule_label(energy),
        activity::gathering_duration(work.completes_at().value() - state.tick().value())
    ))
}
