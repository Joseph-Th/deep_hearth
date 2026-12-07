//! Shared read-only construction guidance from authored process topology.

use std::fmt::Write as _;

use deep_hearth::core::quantity::Energy;
use deep_hearth::energy::{EnergyCarrier, EnergyStoreDefinition};
use deep_hearth::equipment::{EquipmentDefinition, EquipmentDefinitionId};
use deep_hearth::production::ProcessId;
use deep_hearth::{AppState, Registries};

pub(super) fn equipment_label(registries: &Registries, definition: &EquipmentDefinition) -> String {
    if definition.assembly_profile().is_some() {
        format!(
            "{} (assemble {})",
            definition.name(),
            definition.id().value()
        )
    } else if let Some(base) = definition
        .upgrade_profile()
        .and_then(|profile| registries.equipment().get_equipment(profile.from()))
    {
        format!(
            "{} (upgrade local {} to {})",
            definition.name(),
            base.name(),
            definition.id().value()
        )
    } else {
        definition.name().to_owned()
    }
}

/// Nominal provider definitions with an authored player acquisition route.
pub(super) fn equipment_acquisition_choices(
    registries: &Registries,
    providers: &[EquipmentDefinitionId],
) -> String {
    providers
        .iter()
        .filter_map(|id| registries.equipment().get_equipment(*id))
        .filter(|definition| {
            definition.assembly_profile().is_some() || definition.upgrade_profile().is_some()
        })
        .map(|definition| equipment_label(registries, definition))
        .collect::<Vec<_>>()
        .join(" / ")
}

pub(super) fn store_label(definition: &EnergyStoreDefinition) -> String {
    if definition.assembly_profile().is_some() {
        let command = if definition.carrier() == EnergyCarrier::Thermal {
            "build-heat"
        } else {
            "build-power"
        };
        format!(
            "{} ({command} {})",
            definition.name(),
            definition.id().value()
        )
    } else {
        definition.name().to_owned()
    }
}

/// Authored topology describes possible infrastructure, not current admission.
pub(super) fn describe_missing(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    out: &mut String,
) {
    describe_missing_for_charge(registries, state, process, Energy::ZERO, out);
}

/// Fixed-size charges must fit the full nominal energy capacity, not merely
/// match the carrier and transfer direction.
pub(super) fn describe_missing_for_charge(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    minimum_capacity: Energy,
    out: &mut String,
) {
    let Some(topology) = registries.process_topology(process) else {
        return;
    };
    let providers = topology.nominal_providers();
    if !state.available_local_equipment().any(|record| {
        !state.logistics().is_equipment_carried(record.id())
            && providers.contains(&record.definition())
    }) {
        let choices = equipment_acquisition_choices(registries, providers);
        if choices.is_empty() {
            out.push_str(
                "     Needs compatible local station: no authored player construction route.\n",
            );
        } else {
            let _ = writeln!(out, "     Needs compatible local station: {choices}");
        }
    }
    let stores = topology.compatible_energy_stores();
    if !state.available_local_energy_stores().any(|record| {
        stores.contains(&record.definition())
            && registries
                .energy()
                .get_store(record.definition())
                .is_some_and(|definition| definition.capacity() >= minimum_capacity)
    }) {
        let choices = stores
            .iter()
            .filter_map(|id| registries.energy().get_store(*id))
            .filter(|definition| {
                definition.assembly_profile().is_some() && definition.capacity() >= minimum_capacity
            })
            .map(store_label)
            .collect::<Vec<_>>()
            .join(" / ");
        if choices.is_empty() {
            out.push_str("     Needs compatible local energy store: no authored player construction route.\n");
        } else {
            let _ = writeln!(out, "     Needs compatible local energy store: {choices}");
        }
    }
}
