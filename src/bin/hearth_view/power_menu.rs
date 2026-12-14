//! Graphical local power construction, upgrades and manual generation.

use super::{Action, CraftRow};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Energy;
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinitionId, EnergyStoreDisassemblyError, EnergyStoreId,
    EnergyStoreUpgradeError, passive_dissipation_ticks_until_empty, validate_assemble_energy_store,
    validate_disassemble_energy_store, validate_upgrade_energy_store,
};
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::inventory::StockpileId;
use deep_hearth::labor::{
    ManualPowerDestinationTargetAssessment, ManualPowerDestinationTargetBlocker,
    ManualPowerDestinationTargetRequest, ManualPowerFillAssessment, ManualPowerMethodId,
    ManualPowerRequest, assess_manual_power_destination_target, assess_manual_power_fill,
    validate_start_manual_power,
};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};

pub(super) enum PowerAction {
    Build(EnergyStoreDefinitionId, StockpileId),
    Upgrade(EnergyStoreId, EnergyStoreDefinitionId, StockpileId),
    Recover(EnergyStoreId, StockpileId),
    WatchEmpty(EnergyStoreId),
    WatchCharge(EnergyStoreId),
    Clutch(EquipmentId, bool),
    OrderCharge(deep_hearth::production::ChargeResumeSetting),
    Generate {
        method: ManualPowerMethodId,
        gear: EquipmentId,
        store: EnergyStoreId,
        amount: Option<Energy>,
    },
}

impl CraftRow {
    pub(crate) fn charge_watch_store(&self) -> Option<EnergyStoreId> {
        match &self.action {
            Some(Action::Power(PowerAction::WatchCharge(store))) => Some(*store),
            _ => None,
        }
    }

    pub(crate) fn energy_watch_store(&self) -> Option<EnergyStoreId> {
        match &self.action {
            Some(Action::Power(PowerAction::WatchEmpty(store))) => Some(*store),
            _ => None,
        }
    }
}

pub(crate) fn joules(energy: Energy) -> String {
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
        EnergyStoreUpgradeError::StoreNotEmpty { store, stored } => {
            empty_store_status(scene, *store, *stored)
        }
        _ => error.to_string(),
    }
}

fn empty_store_status(scene: &Scene, id: EnergyStoreId, stored: Energy) -> String {
    let horizon = scene.state.energy().get_store(id).and_then(|record| {
        passive_dissipation_ticks_until_empty(&scene.registries, record.definition(), stored).ok()
    });
    let guidance = match horizon {
        Some(Some(ticks)) => format!(
            "est. {} to empty without ingress",
            super::duration_label(Some(ticks))
        ),
        Some(None) => "no passive loss; consume charge".to_owned(),
        None => "emptying time unknown".to_owned(),
    };
    format!("{} stored; {guidance}", joules(stored))
}

fn recovery_status(scene: &Scene, error: &EnergyStoreDisassemblyError) -> String {
    match error {
        EnergyStoreDisassemblyError::StoreNotEmpty { store, stored } => {
            empty_store_status(scene, *store, *stored)
        }
        EnergyStoreDisassemblyError::DestinationCapacityExceeded {
            capacity,
            committed,
            requested,
            ..
        } => format!(
            "need {}g free ({}g free)",
            super::geology_menu::grams(*requested),
            super::geology_menu::grams(
                capacity
                    .checked_sub(*committed)
                    .unwrap_or(deep_hearth::core::quantity::Mass::ZERO)
            )
        ),
        _ => error.to_string(),
    }
}

pub(super) fn recovery_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    id: EnergyStoreId,
    icon: Icon,
    rows: &mut Vec<CraftRow>,
) {
    let Some(store) = scene.state.energy().get_store(id) else {
        return;
    };
    if store.embodied_mass().is_zero() {
        return;
    }
    watch_empty_row(scene, store, icon, rows);
    let name = scene
        .registries
        .energy()
        .get_store(store.definition())
        .expect("authored store")
        .name();
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let destination = pile.stockpile();
        if !scene
            .state
            .inventory()
            .get_stockpile(destination)
            .is_some_and(|pile| {
                pile.storage_profile()
                    .can_store_phase(deep_hearth::material::MaterialPhase::Solid)
            })
        {
            continue;
        }
        let tag = if destination == inventory.carried().stockpile() {
            "pack".to_owned()
        } else {
            format!("#{}", destination.value())
        };
        let plan =
            validate_disassemble_energy_store(&scene.registries, &scene.state, id, destination);
        let status = plan.as_ref().map_or_else(
            |error| recovery_status(scene, error),
            |_| "ready".to_owned(),
        );
        rows.push(CraftRow {
            label: format!(
                "Recover H{} {name} > {tag} {}g | {status}",
                id.value(),
                super::geology_menu::grams(store.embodied_mass())
            ),
            icon,
            action: plan
                .ok()
                .map(|_| Action::Power(PowerAction::Recover(id, destination))),
        });
    }
}

fn watch_empty_row(
    scene: &Scene,
    store: &deep_hearth::energy::EnergyStoreRecord,
    icon: Icon,
    rows: &mut Vec<CraftRow>,
) {
    if store.stored().is_zero() {
        return;
    }
    let estimate = passive_dissipation_ticks_until_empty(
        &scene.registries,
        store.definition(),
        store.stored(),
    );
    let status = match &estimate {
        Ok(Some(ticks)) => format!(
            "est. {} without ingress | ready",
            super::duration_label(Some(*ticks))
        ),
        Ok(None) => "no passive loss; consume charge".to_owned(),
        Err(error) => error.to_string(),
    };
    rows.push(CraftRow {
        label: format!("Watch H{} empty | {status}", store.id().value()),
        icon,
        action: matches!(estimate, Ok(Some(_)))
            .then_some(Action::Power(PowerAction::WatchEmpty(store.id()))),
    });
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
    pub(super) fn supports_target_charge(&self) -> bool {
        matches!(self, Self::Generate { .. } | Self::WatchCharge(_))
    }

    pub(super) fn execute_target_charge(
        &self,
        scene: &mut Scene,
        target: Energy,
    ) -> Result<String, String> {
        let Self::Generate {
            method,
            gear,
            store,
            ..
        } = *self
        else {
            return Err("Select a generation row".to_owned());
        };
        let plan = match assess_manual_power_destination_target(
            &scene.registries,
            &scene.state,
            ManualPowerDestinationTargetRequest::new(method, gear, store, target),
        )
        .map_err(|error| error.to_string())?
        {
            ManualPowerDestinationTargetAssessment::AlreadySatisfied { .. } => {
                return Ok("Target charge already satisfied".to_owned());
            }
            ManualPowerDestinationTargetAssessment::Feasible(plan) => plan,
            ManualPowerDestinationTargetAssessment::Blocked(blocker) => {
                return Err(format!("Target {} blocked: {blocker:?}", joules(target)));
            }
        };
        let projected = plan.destination_energy_after();
        let message = generate(scene, method, gear, store, Some(plan.generated_energy()))?;
        Ok(format!("{message} -> {}", joules(projected)))
    }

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
        let reg = &scene.registries;
        match *self {
            Self::Build(id, source) => {
                let store = validate_assemble_energy_store(reg, &scene.state, id, source)
                    .map_err(|error| super::thermal_menu::assembly_status(scene, &error))?
                    .commit(&mut scene.state)
                    .map_err(|error| error.to_string())?;
                Ok(format!("Built power store H{}", store.value()))
            }
            Self::Upgrade(store, target, source) => {
                validate_upgrade_energy_store(reg, &scene.state, store, target, source)
                    .map_err(|error| upgrade_status(scene, &error))?
                    .commit(&mut scene.state)
                    .map_err(|error| error.to_string())?;
                Ok(format!("Upgraded power store H{}", store.value()))
            }
            Self::Recover(store, destination) => {
                let outcome =
                    validate_disassemble_energy_store(reg, &scene.state, store, destination)
                        .map_err(|error| recovery_status(scene, &error))?
                        .commit(&mut scene.state)
                        .map_err(|error| error.to_string())?;
                Ok(format!(
                    "Recovered power store H{} ({} lots)",
                    store.value(),
                    outcome.recovered_lots().len()
                ))
            }
            Self::WatchEmpty(_) | Self::WatchCharge(_) => {
                Err("Arm an energy watch through live controls".to_owned())
            }
            Self::Clutch(machine, disengaged) => {
                deep_hearth::equipment::validate_machine_clutch(
                    reg,
                    &scene.state,
                    machine,
                    disengaged,
                )
                .map_err(|error| error.to_string())?
                .commit(&mut scene.state)
                .map_err(|error| error.to_string())?;
                Ok(format!(
                    "Machine #{} clutch {}",
                    machine.value(),
                    if disengaged { "disengaged" } else { "engaged" }
                ))
            }
            Self::OrderCharge(setting) => {
                if !deep_hearth::production::local_charge_resume_settings(&scene.state)
                    .contains(&setting)
                {
                    return Err("Order recharge setting changed; refresh P".to_owned());
                }
                deep_hearth::production::set_order_charge_resume(
                    &mut scene.state,
                    setting.id,
                    !setting.enabled,
                )
                .map_err(|error| error.to_string())?;
                Ok(format!(
                    "Order #{} auto resume after energy ingress {} (stationary routes unattended)",
                    setting.id.value(),
                    if setting.enabled { "off" } else { "on" }
                ))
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

pub(super) fn upgrade_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    id: EnergyStoreId,
    icon: Icon,
    rows: &mut Vec<CraftRow>,
) {
    let store = scene.state.energy().get_store(id).expect("local store");
    let pack = inventory.carried().stockpile();
    for target in scene.registries.energy().definitions().filter(|target| {
        target
            .upgrade_profile()
            .is_some_and(|p| p.from() == store.definition())
    }) {
        let ready =
            validate_upgrade_energy_store(&scene.registries, &scene.state, id, target.id(), pack);
        let status = ready
            .as_ref()
            .map_or_else(|error| upgrade_status(scene, error), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!("Upgrade H{} to {} | {status}", id.value(), target.name()),
            icon,
            action: ready
                .ok()
                .map(|_| Action::Power(PowerAction::Upgrade(id, target.id(), pack))),
        });
        for pile in inventory.local_containers() {
            let source = pile.stockpile();
            if validate_upgrade_energy_store(
                &scene.registries,
                &scene.state,
                id,
                target.id(),
                source,
            )
            .is_ok()
            {
                rows.push(CraftRow {
                    label: format!(
                        "Upgrade H{} to {} from #{} | ready",
                        id.value(),
                        target.name(),
                        source.value()
                    ),
                    icon,
                    action: Some(Action::Power(PowerAction::Upgrade(id, target.id(), source))),
                });
            }
        }
    }
}

fn local_rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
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
        recovery_rows(
            scene,
            inventory,
            store.id(),
            Icon::Material(profile.inputs()[0].commodity()),
            rows,
        );
        upgrade_rows(
            scene,
            inventory,
            store.id(),
            Icon::Material(profile.inputs()[0].commodity()),
            rows,
        );
    }
}

fn conversion_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    for status in deep_hearth::energy::player_conversion_status(&scene.registries, &scene.state) {
        let label = status.flow.map_or_else(
            || {
                format!(
                    "{} #{} | {}",
                    status.kind.label(),
                    status.machine.value(),
                    status.readiness
                )
            },
            |flow| {
                format!(
                    "{} #{} | H{} > H{} | {} > {} per tick",
                    flow.kind.label(),
                    flow.machine.value(),
                    flow.source.value(),
                    flow.destination.value(),
                    joules(flow.drawn),
                    joules(flow.delivered)
                )
            },
        );
        rows.push(CraftRow {
            label,
            icon: Icon::Material(deep_hearth::material::CommodityKey::new(
                deep_hearth::content::MATERIAL_COPPER,
                deep_hearth::content::FORM_ELECTRICAL_WINDING,
            )),
            action: None,
        });
        rows.push(clutch_row(scene, status.machine, status.kind.label()));
    }
}

fn wind_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let icon = Icon::Equipment(deep_hearth::content::EQUIPMENT_TIMBER_WIND_DRIVE);
    for status in deep_hearth::energy::player_wind_drive_status(&scene.registries, &scene.state) {
        let label = status.flow.map_or_else(
            || {
                format!(
                    "Wind drive #{} | {}",
                    status.machine.value(),
                    status.readiness
                )
            },
            |flow| {
                format!(
                    "Wind drive #{} > H{} | +{} / tick (conditional)",
                    status.machine.value(),
                    flow.destination.value(),
                    joules(flow.energy)
                )
            },
        );
        rows.push(CraftRow {
            label,
            icon,
            action: None,
        });
        rows.push(clutch_row(scene, status.machine, "wind drive"));
        if let Some(flow) = status.flow
            && let Some(charge) = deep_hearth::energy::player_passive_charge_status(
                &scene.registries,
                &scene.state,
                flow.destination,
            )
            && charge.can_watch()
        {
            rows.push(CraftRow {
                label: format!(
                    "Watch H{} wind charge | +{} / tick | X target",
                    flow.destination.value(),
                    joules(charge.net_gain)
                ),
                icon,
                action: Some(Action::Power(PowerAction::WatchCharge(flow.destination))),
            });
        }
    }
}

pub(super) fn clutch_row(scene: &Scene, machine: EquipmentId, label: &str) -> CraftRow {
    let record = scene
        .state
        .equipment()
        .get_equipment(machine)
        .expect("local machine");
    let disengage = !record.clutch_disengaged();
    let plan = deep_hearth::equipment::validate_machine_clutch(
        &scene.registries,
        &scene.state,
        machine,
        disengage,
    );
    let readiness = plan
        .as_ref()
        .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
    CraftRow {
        label: format!(
            "{} {label} #{} clutch | {readiness}",
            if disengage { "Disengage" } else { "Engage" },
            machine.value()
        ),
        icon: Icon::Equipment(record.definition()),
        action: plan
            .ok()
            .map(|_| Action::Power(PowerAction::Clutch(machine, disengage))),
    }
}

fn line_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    use deep_hearth::content::BasicStructuralMember;
    for flow in
        deep_hearth::energy::player_local_line_transmissions(&scene.registries, &scene.state)
    {
        let (kind, member) = match flow.carrier() {
            EnergyCarrier::Mechanical => ("Shaft", BasicStructuralMember::Roller),
            EnergyCarrier::Electrical => ("Copper line", BasicStructuralMember::Conductor),
            EnergyCarrier::Thermal => continue,
        };
        let icon = Icon::Material(member.commodity());
        rows.push(CraftRow {
            label: format!(
                "{kind} H{} > H{} | {} cells | {} > {} / tick",
                flow.source().value(),
                flow.destination().value(),
                flow.segments(),
                joules(flow.drawn()),
                joules(flow.delivered())
            ),
            icon,
            action: None,
        });
        rows.push(CraftRow {
            label: format!(
                "{kind} H{} > H{} | {} lost / 3.6s | conditional",
                flow.source().value(),
                flow.destination().value(),
                joules(flow.lost())
            ),
            icon,
            action: None,
        });
        if let Some(status) = deep_hearth::energy::player_passive_charge_status(
            &scene.registries,
            &scene.state,
            flow.destination(),
        ) && status.can_watch()
        {
            rows.push(CraftRow {
                label: format!(
                    "Watch H{} line charge | +{} / tick | X target",
                    flow.destination().value(),
                    joules(status.net_gain)
                ),
                icon,
                action: Some(Action::Power(PowerAction::WatchCharge(flow.destination()))),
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
    local_rows(scene, &inventory, &mut rows);
    line_rows(scene, &mut rows);
    conversion_rows(scene, &mut rows);
    wind_rows(scene, &mut rows);
    for setting in deep_hearth::production::local_charge_resume_settings(&scene.state) {
        rows.push(CraftRow {
            label: format!(
                "Order #{} H{} | resume after energy ingress: {} (unattended stationary route; toggle)",
                setting.id.value(),
                setting.store.value(),
                if setting.enabled { "ON" } else { "OFF" }
            ),
            icon: Icon::Recipe(setting.process),
            action: Some(Action::Power(PowerAction::OrderCharge(setting))),
        });
    }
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
                .map(|_| Action::Power(PowerAction::Build(definition.id(), pack))),
        });
        for pile in inventory.local_containers() {
            let source = pile.stockpile();
            if validate_assemble_energy_store(
                &scene.registries,
                &scene.state,
                definition.id(),
                source,
            )
            .is_ok()
            {
                rows.push(CraftRow {
                    label: format!(
                        "Build {} from #{} | ready",
                        definition.name(),
                        source.value()
                    ),
                    icon: Icon::Material(profile.inputs()[0].commodity()),
                    action: Some(Action::Power(PowerAction::Build(definition.id(), source))),
                });
            }
        }
    }
    rows
}
