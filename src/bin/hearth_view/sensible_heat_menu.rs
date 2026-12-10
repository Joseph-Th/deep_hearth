//! Player-selected thermal temperature and mass, retaining the displayed physical route.

use super::{Action, CraftRow, ThermalAction, batch_status, destination_label, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::core::quantity::{Mass, Temperature};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::PlayerInventoryProjection;
use deep_hearth::production::ProcessId;
use deep_hearth::thermal::{PlayerThermalTarget, validate_start_player_thermal_target_from_stack};

pub(in crate::crafting) struct Order {
    process: ProcessId,
    stack: MaterialStackProjection,
    station: EquipmentId,
    energy: EnergyStoreId,
    destination: StockpileId,
    target: Option<Temperature>,
}

impl Order {
    pub(super) fn needs_target(&self) -> bool {
        self.target.is_none()
    }

    pub(super) fn select_target(&mut self, value: u128) -> Result<String, String> {
        let target = Temperature::from_millikelvin(
            u32::try_from(value).map_err(|_| "Temperature too large")?,
        );
        if target <= self.stack.temperature() {
            return Err("Target must exceed feed temperature".to_owned());
        }
        self.target = Some(target);
        Ok(format!(
            "{} K | Grams (up to {}): Enter starts, X cancels",
            kelvin(target),
            grams(self.stack.mass())
        ))
    }

    pub(super) fn execute(&self, scene: &mut Scene, mass: Mass) -> Result<String, String> {
        let target = self
            .target
            .ok_or("Select an exact temperature and mass first")?;
        let plan = validate_start_player_thermal_target_from_stack(
            &scene.registries,
            &scene.state,
            PlayerThermalTarget::SensibleHeating {
                process: self.process,
                target,
            },
            &self.stack,
            mass,
            self.station,
            self.energy,
            self.destination,
        )
        .map_err(|e| batch_status(&e))?;
        plan.commit(&mut scene.state).map_err(|e| e.to_string())?;
        Ok(format!(
            "Started sensible heating | {} to {} K",
            grams(mass),
            kelvin(target)
        ))
    }
}

fn kelvin(temperature: Temperature) -> String {
    let mk = temperature.millikelvin();
    format!("{}.{:03}", mk / 1000, mk % 1000)
}

struct Route {
    process: ProcessId,
    station: EquipmentId,
    energy: EnergyStoreId,
}

impl Route {
    fn append_rows(
        &self,
        scene: &Scene,
        inventory: &PlayerInventoryProjection,
        rows: &mut Vec<CraftRow>,
    ) {
        let pack = inventory.carried().stockpile();
        for source in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
            for (index, stack) in source.stacks().iter().enumerate() {
                let phase = scene
                    .registries
                    .materials()
                    .get_form(stack.commodity().form())
                    .expect("authored form")
                    .phase();
                let name = scene
                    .registries
                    .materials()
                    .commodity_name(stack.commodity())
                    .expect("authored commodity");
                let from = if source.stockpile() == pack {
                    format!("P{}", index + 1)
                } else {
                    format!("#{}:{}", source.stockpile().value(), index + 1)
                };
                for dest in std::iter::once(inventory.carried()).chain(inventory.local_containers())
                {
                    let destination = dest.stockpile();
                    if !scene
                        .state
                        .inventory()
                        .get_stockpile(destination)
                        .is_some_and(|pile| pile.storage_profile().can_store_phase(phase))
                    {
                        continue;
                    }
                    rows.push(CraftRow {
                        label: format!(
                            "Heat {from} {name} {} K > {} E{} H{} | enter K + g",
                            kelvin(stack.temperature()),
                            destination_label(scene, pack, destination),
                            self.station.value(),
                            self.energy.value()
                        ),
                        icon: Icon::Material(stack.commodity()),
                        action: Some(Action::Thermal(ThermalAction::SensibleHeat(Box::new(
                            Order {
                                process: self.process,
                                stack: stack.clone(),
                                station: self.station,
                                energy: self.energy,
                                destination,
                                target: None,
                            },
                        )))),
                    });
                }
            }
        }
    }
}

pub(super) fn append_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    for definition in reg
        .thermal()
        .sensible_heating_definitions()
        .filter(|d| d.firing_conversion().is_none())
    {
        let process = definition.process();
        let topology = reg
            .process_topology(process)
            .expect("authored heating topology");
        let mut found = false;
        for station in state.available_local_equipment().filter(|record| {
            !state.logistics().is_equipment_carried(record.id())
                && topology.nominal_providers().contains(&record.definition())
        }) {
            for energy in state.available_local_energy_stores().filter(|store| {
                topology
                    .compatible_energy_stores()
                    .contains(&store.definition())
            }) {
                found = true;
                Route {
                    process,
                    station: station.id(),
                    energy: energy.id(),
                }
                .append_rows(scene, inventory, rows);
            }
        }
        if !found {
            rows.push(CraftRow {
                label: "Sensible heating: needs compatible local gear and energy | I book"
                    .to_owned(),
                icon: Icon::Equipment(topology.nominal_providers()[0]),
                action: None,
            });
        }
    }
}
