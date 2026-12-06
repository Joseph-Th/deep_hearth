//! Graphical local power construction, upgrades and manual generation.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Energy;
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinitionId, EnergyStoreId, EnergyStoreUpgradeError,
    validate_assemble_energy_store, validate_upgrade_energy_store,
};
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::labor::{
    ManualPowerDestinationTargetBlocker, ManualPowerFillAssessment, ManualPowerMethodId,
    ManualPowerRequest, assess_manual_power_fill, validate_start_manual_power,
};
use deep_hearth::logistics::project_player_inventory;

pub(super) enum PowerAction {
    Build(EnergyStoreDefinitionId),
    Upgrade(EnergyStoreId, EnergyStoreDefinitionId),
    Generate {
        method: ManualPowerMethodId,
        gear: EquipmentId,
        store: EnergyStoreId,
        amount: Option<Energy>,
    },
}

pub(super) fn joules(energy: Energy) -> String {
    let n = energy.nanojoules();
    let fraction = format!("{:09}", n % 1_000_000_000);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{}J", n / 1_000_000_000)
    } else {
        format!("{}.{fraction}J", n / 1_000_000_000)
    }
}

fn upgrade_status(scene: &Scene, error: &EnergyStoreUpgradeError) -> String {
    match error {
        EnergyStoreUpgradeError::InsufficientMaterial {
            commodity,
            required,
            available,
            ..
        } => {
            let name = scene
                .registries
                .materials()
                .commodity_name(*commodity)
                .unwrap_or("material");
            format!(
                "need {}g {name} (have {}g)",
                super::geology_menu::grams(*required),
                super::geology_menu::grams(*available)
            )
        }
        EnergyStoreUpgradeError::StoreNotEmpty { stored, .. } => {
            format!("empty store first ({} stored)", joules(*stored))
        }
        _ => error.to_string(),
    }
}

fn generate(
    scene: &mut Scene,
    method: ManualPowerMethodId,
    gear: EquipmentId,
    store: EnergyStoreId,
    amount: Option<Energy>,
) -> Result<String, String> {
    let (energy, suffix) = if let Some(amount) = amount {
        (amount, String::new())
    } else {
        match assess_manual_power_fill(&scene.registries, &scene.state, method, gear, store)
            .map_err(|error| error.to_string())?
        {
            ManualPowerFillAssessment::AlreadyFull => return Ok("Store already full".to_owned()),
            ManualPowerFillAssessment::Charge {
                energy,
                projected,
                capacity,
            } => (
                energy,
                format!(" -> {}/{}", joules(projected), joules(capacity)),
            ),
            ManualPowerFillAssessment::NoImprovement => {
                return Err("Cannot improve this store's charge".to_owned());
            }
            ManualPowerFillAssessment::Blocked(
                ManualPowerDestinationTargetBlocker::GenerationCapacity,
            ) => return Err("Need better generator condition or smaller charge".to_owned()),
            ManualPowerFillAssessment::Blocked(
                ManualPowerDestinationTargetBlocker::SurvivalReserve,
            ) => return Err("Need food or water, or choose a smaller charge".to_owned()),
            ManualPowerFillAssessment::Blocked(
                ManualPowerDestinationTargetBlocker::DestinationCapacity,
            ) => return Err("Insufficient destination capacity".to_owned()),
        }
    };
    let _ = validate_start_manual_power(
        &scene.registries,
        &scene.state,
        ManualPowerRequest::new(method, gear, store, energy),
    )
    .map_err(|error| error.to_string())?
    .commit(&mut scene.state)
    .map_err(|error| error.to_string())?;
    Ok(format!("Generating {}{suffix}", joules(energy)))
}

impl PowerAction {
    pub(super) fn needs_boundary(&self) -> bool {
        matches!(self, Self::Generate { .. })
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        if let Self::Generate {
            method,
            gear,
            store,
            amount,
        } = *self
        {
            return generate(scene, method, gear, store, amount);
        }
        let pack = scene
            .state
            .logistics()
            .player()
            .ok_or("No admitted player")?
            .carried_stockpile();
        let reg = &scene.registries;
        match *self {
            Self::Build(id) => {
                let store = validate_assemble_energy_store(reg, &scene.state, id, pack)
                    .map_err(|error| super::thermal_menu::assembly_status(scene, &error))?
                    .commit(&mut scene.state)
                    .map_err(|error| error.to_string())?;
                Ok(format!("Built power store H{}", store.value()))
            }
            Self::Upgrade(store, target) => {
                validate_upgrade_energy_store(reg, &scene.state, store, target, pack)
                    .map_err(|error| upgrade_status(scene, &error))?
                    .commit(&mut scene.state)
                    .map_err(|error| error.to_string())?;
                Ok(format!("Upgraded power store H{}", store.value()))
            }
            Self::Generate { .. } => unreachable!("generation handled above"),
        }
    }
}

fn generation_rows(
    scene: &Scene,
    store: &deep_hearth::energy::EnergyStoreRecord,
    carrier: EnergyCarrier,
    capacity: Energy,
    rows: &mut Vec<CraftRow>,
) {
    let headroom = capacity
        .checked_sub(store.stored())
        .expect("validated capacity");
    if headroom.is_zero() {
        return;
    }
    for method in scene
        .registries
        .labor()
        .manual_power_definitions()
        .filter(|m| m.carrier() == carrier)
    {
        for gear in scene
            .state
            .available_local_equipment()
            .filter(|gear| gear.supported_by().is_none())
        {
            let Ok(provider) =
                resolve_available_equipment_provider(&scene.registries, &scene.state, gear.id())
            else {
                continue;
            };
            if !matches!(provider.get_capability(method.power_capability()), Some(CapabilityValue::Power(power)) if !power.is_zero())
            {
                continue;
            }
            let name = scene
                .registries
                .equipment()
                .get_equipment(gear.definition())
                .expect("authored gear")
                .name();
            // The expensive charge-target search is deliberately performed only
            // upon action, not during every render or cursor movement.
            let quarter = Energy::from_nanojoules(headroom.nanojoules() / 4);
            for (amount, verb) in [
                (None, "Fill".to_owned()),
                (Some(quarter), format!("Add {}", joules(quarter))),
            ] {
                if amount.is_some_and(Energy::is_zero) {
                    continue;
                }
                rows.push(CraftRow {
                    label: format!(
                        "{verb} H{} using E{} {name}",
                        store.id().value(),
                        gear.id().value()
                    ),
                    icon: Icon::Equipment(gear.definition()),
                    action: Some(Action::Power(PowerAction::Generate {
                        method: method.id(),
                        gear: gear.id(),
                        store: store.id(),
                        amount,
                    })),
                });
            }
        }
    }
}

fn local_rows(scene: &Scene, pack: deep_hearth::inventory::StockpileId, rows: &mut Vec<CraftRow>) {
    for store in scene.state.available_local_energy_stores() {
        let def = scene
            .registries
            .energy()
            .get_store(store.definition())
            .expect("authored store");
        if def.carrier() == EnergyCarrier::Thermal {
            continue;
        }
        let Some(profile) = def.assembly_profile() else {
            continue;
        };
        rows.push(CraftRow {
            label: format!(
                "H{} {} | {}/{}",
                store.id().value(),
                def.name(),
                joules(store.stored()),
                joules(def.capacity())
            ),
            icon: Icon::Material(profile.inputs()[0].commodity()),
            action: None,
        });
        generation_rows(scene, store, def.carrier(), def.capacity(), rows);
        for target in scene.registries.energy().definitions().filter(|target| {
            target
                .upgrade_profile()
                .is_some_and(|p| p.from() == store.definition())
        }) {
            let ready = validate_upgrade_energy_store(
                &scene.registries,
                &scene.state,
                store.id(),
                target.id(),
                pack,
            );
            let status = ready
                .as_ref()
                .map_or_else(|error| upgrade_status(scene, error), |_| "ready".to_owned());
            rows.push(CraftRow {
                label: format!(
                    "Upgrade H{} to {} | {status}",
                    store.id().value(),
                    target.name()
                ),
                icon: Icon::Material(profile.inputs()[0].commodity()),
                action: ready
                    .ok()
                    .map(|_| Action::Power(PowerAction::Upgrade(store.id(), target.id()))),
            });
        }
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let pack = inventory.carried().stockpile();
    let mut rows = Vec::new();
    local_rows(scene, pack, &mut rows);
    for definition in scene
        .registries
        .energy()
        .definitions()
        .filter(|d| d.carrier() != EnergyCarrier::Thermal)
    {
        let Some(profile) = definition.assembly_profile() else {
            continue;
        };
        let ready =
            validate_assemble_energy_store(&scene.registries, &scene.state, definition.id(), pack);
        let status = ready.as_ref().map_or_else(
            |error| super::thermal_menu::assembly_status(scene, error),
            |_| "ready".to_owned(),
        );
        rows.push(CraftRow {
            label: format!("Build {} | {status}", definition.name()),
            icon: Icon::Material(profile.inputs()[0].commodity()),
            action: ready
                .ok()
                .map(|_| Action::Power(PowerAction::Build(definition.id()))),
        });
    }
    rows
}
