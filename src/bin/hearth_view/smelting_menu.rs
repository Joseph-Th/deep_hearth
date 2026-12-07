//! Exact local two-reactant choices in the thermal workshop.
use super::{Action, CraftRow, ThermalAction, destination_label, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{
    FORM_CHIP, FORM_CRUSHED, FORM_SCRAP, MATERIAL_GALENA, MATERIAL_IRON,
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::PlayerInventoryProjection;
use deep_hearth::material::{CommodityKey, MaterialPhase};
use deep_hearth::ore_processing::{
    GALENA_PRECIPITATION_CHARGE, PlayerPrecipitationRequest, galena_precipitation_energy,
    validate_start_player_precipitation,
};

pub(in crate::crafting) struct SmeltAction {
    galena: MaterialStackProjection,
    iron: MaterialStackProjection,
    station: EquipmentId,
    energy: EnergyStoreId,
    lead: StockpileId,
    matte: StockpileId,
}

impl SmeltAction {
    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let (_, start) = validate_start_player_precipitation(
            &scene.registries,
            &scene.state,
            PlayerPrecipitationRequest {
                galena: &self.galena,
                iron: &self.iron,
                equipment: self.station,
                energy_store: self.energy,
                lead_destination: self.lead,
                matte_destination: self.matte,
            },
        )
        .map_err(|e| e.to_string())?;
        start.commit(&mut scene.state).map_err(|e| e.to_string())?;
        Ok("Started lead precipitation".to_owned())
    }
}

fn pure(stack: &MaterialStackProjection, material: deep_hearth::material::MaterialId) -> bool {
    stack.commodity().material() == material
        && stack.composition().parts_per_million(material) == 1_000_000
}

struct SmeltRoutes {
    pack: StockpileId,
    stations: Vec<EquipmentId>,
    stores: Vec<EnergyStoreId>,
    vessels: Vec<StockpileId>,
    residues: Vec<StockpileId>,
}

fn pair_rows(
    scene: &Scene,
    routes: &SmeltRoutes,
    feed_label: &str,
    galena: &MaterialStackProjection,
    iron: &MaterialStackProjection,
    rows: &mut Vec<CraftRow>,
) {
    for &station in &routes.stations {
        for &energy in &routes.stores {
            for &lead in &routes.vessels {
                for &matte in &routes.residues {
                    let request = PlayerPrecipitationRequest {
                        galena,
                        iron,
                        equipment: station,
                        energy_store: energy,
                        lead_destination: lead,
                        matte_destination: matte,
                    };
                    let result = validate_start_player_precipitation(
                        &scene.registries,
                        &scene.state,
                        request,
                    );
                    let status = result
                        .as_ref()
                        .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
                    rows.push(CraftRow {
                        label: format!(
                            "Smelt {feed_label} E{} H{} > {} / {} | {status}",
                            station.value(),
                            energy.value(),
                            destination_label(scene, routes.pack, lead),
                            destination_label(scene, routes.pack, matte)
                        ),
                        icon: Icon::Material(galena.commodity()),
                        action: result.ok().map(|_| {
                            Action::Thermal(ThermalAction::Smelt(Box::new(SmeltAction {
                                galena: galena.clone(),
                                iron: iron.clone(),
                                station,
                                energy,
                                lead,
                                matte,
                            })))
                        }),
                    });
                }
            }
        }
    }
}

pub(super) fn rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let process = PROCESS_PRECIPITATE_LEAD_FROM_GALENA;
    let (Some(definition), Some(topology), Some(required)) = (
        reg.ore_processing().get_precipitation(process),
        reg.process_topology(process),
        galena_precipitation_energy(reg),
    ) else {
        return;
    };
    let charge = GALENA_PRECIPITATION_CHARGE;
    let icon = Icon::Material(CommodityKey::new(MATERIAL_GALENA, FORM_CRUSHED));
    let before = rows.len();
    let pack = inventory.carried().stockpile();
    let destinations = |phase| {
        inventory
            .local_containers()
            .iter()
            .map(|pile| pile.stockpile())
            .filter(|id| {
                state.inventory().get_stockpile(*id).is_some_and(|pile| {
                    let profile = pile.storage_profile();
                    profile.can_store_phase(phase)
                        && profile.maximum_temperature() >= definition.operating_temperature()
                })
            })
            .collect::<Vec<_>>()
    };
    let routes = SmeltRoutes {
        pack,
        stations: state
            .available_local_equipment()
            .filter(|r| topology.nominal_providers().contains(&r.definition()))
            .map(|r| r.id())
            .collect(),
        stores: state
            .available_local_energy_stores()
            .filter(|r| {
                topology
                    .compatible_energy_stores()
                    .contains(&r.definition())
                    && reg
                        .energy()
                        .get_store(r.definition())
                        .is_some_and(|d| d.capacity() >= required)
            })
            .map(|r| r.id())
            .collect(),
        vessels: destinations(MaterialPhase::Liquid),
        residues: destinations(MaterialPhase::Solid),
    };
    for source in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let label = |index| {
            if source.stockpile() == pack {
                format!("P{}", index + 1)
            } else {
                format!("#{}:{}", source.stockpile().value(), index + 1)
            }
        };
        for (gi, galena) in source.stacks().iter().enumerate().filter(|(_, s)| {
            pure(s, MATERIAL_GALENA)
                && s.commodity().form() == FORM_CRUSHED
                && s.mass() >= charge.galena
        }) {
            for (ii, iron) in source.stacks().iter().enumerate().filter(|(_, s)| {
                pure(s, MATERIAL_IRON)
                    && matches!(s.commodity().form(), FORM_SCRAP | FORM_CHIP)
                    && s.mass() >= charge.iron
            }) {
                pair_rows(
                    scene,
                    &routes,
                    &format!("{}+{}", label(gi), label(ii)),
                    galena,
                    iron,
                    rows,
                );
            }
        }
    }
    if rows.len() == before {
        rows.push(CraftRow {
            label: format!(
                "Smelt lead: {} pure crushed galena + {} iron; same pile",
                grams(charge.galena),
                grams(charge.iron)
            ),
            icon,
            action: None,
        });
        rows.push(CraftRow {
            label: format!(
                "Need four-pot furnace, {} electrical, vessel + hot-solid ground",
                super::super::power_menu::joules(required)
            ),
            icon,
            action: None,
        });
    }
}
