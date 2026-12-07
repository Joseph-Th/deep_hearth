//! Exact local two-reactant choices in the thermal workshop.
use super::{Action, CraftRow, ThermalAction, destination_label, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::PlayerInventoryProjection;
use deep_hearth::ore_processing::{
    ChemicalReactionDefinition, ChemicalReactionKind, PlayerReactionRequest,
    chemical_reaction_energy, validate_start_player_reaction,
};
use deep_hearth::production::ProcessId;

pub(in crate::crafting) struct SmeltAction {
    process: ProcessId,
    ore: MaterialStackProjection,
    reductant: MaterialStackProjection,
    station: EquipmentId,
    energy: EnergyStoreId,
    primary: StockpileId,
    residue: StockpileId,
}

impl SmeltAction {
    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let (_, start) = validate_start_player_reaction(
            &scene.registries,
            &scene.state,
            PlayerReactionRequest {
                process: self.process,
                ore: &self.ore,
                reductant: &self.reductant,
                equipment: self.station,
                energy_store: self.energy,
                primary_destination: self.primary,
                residue_destination: self.residue,
            },
        )
        .map_err(|e| e.to_string())?;
        start.commit(&mut scene.state).map_err(|e| e.to_string())?;
        Ok(format!(
            "Started {}",
            scene
                .registries
                .production()
                .get_process(self.process)
                .expect("authored reaction")
                .name()
        ))
    }
}

fn pure(stack: &MaterialStackProjection, material: deep_hearth::material::MaterialId) -> bool {
    stack.commodity().material() == material
        && stack.composition().parts_per_million(material) == 1_000_000
}

struct SmeltRoutes {
    process: ProcessId,
    pack: StockpileId,
    stations: Vec<EquipmentId>,
    stores: Vec<EnergyStoreId>,
    products: Vec<StockpileId>,
    residues: Vec<StockpileId>,
}

fn pair_rows(
    scene: &Scene,
    routes: &SmeltRoutes,
    feed_label: &str,
    ore: &MaterialStackProjection,
    reductant: &MaterialStackProjection,
    rows: &mut Vec<CraftRow>,
) {
    let name = scene
        .registries
        .materials()
        .commodity_name(ore.commodity())
        .unwrap_or("ore");
    for &station in &routes.stations {
        for &energy in &routes.stores {
            for &primary in &routes.products {
                for &residue in &routes.residues {
                    let request = PlayerReactionRequest {
                        process: routes.process,
                        ore,
                        reductant,
                        equipment: station,
                        energy_store: energy,
                        primary_destination: primary,
                        residue_destination: residue,
                    };
                    let result =
                        validate_start_player_reaction(&scene.registries, &scene.state, request);
                    let status = result
                        .as_ref()
                        .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
                    rows.push(CraftRow {
                        label: format!(
                            "Smelt {name} {feed_label} E{} H{} > {} / {} | {status}",
                            station.value(),
                            energy.value(),
                            destination_label(scene, routes.pack, primary),
                            destination_label(scene, routes.pack, residue)
                        ),
                        icon: Icon::Material(ore.commodity()),
                        action: result.ok().map(|_| {
                            Action::Thermal(ThermalAction::Smelt(Box::new(SmeltAction {
                                process: routes.process,
                                ore: ore.clone(),
                                reductant: reductant.clone(),
                                station,
                                energy,
                                primary,
                                residue,
                            })))
                        }),
                    });
                }
            }
        }
    }
}

pub(super) fn rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
    for definition in scene
        .registries
        .ore_processing()
        .chemical_reaction_definitions()
    {
        reaction_rows(scene, inventory, definition, rows);
    }
}

fn reaction_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    definition: ChemicalReactionDefinition,
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    let process = definition.process();
    let (Some(topology), Some(required)) = (
        reg.process_topology(process),
        chemical_reaction_energy(reg, process),
    ) else {
        return;
    };
    let charge = definition.charge();
    let icon = Icon::Material(charge.ore);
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
        process,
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
        products: destinations(
            reg.materials()
                .get_form(charge.primary.form())
                .expect("authored product")
                .phase(),
        ),
        residues: destinations(
            reg.materials()
                .get_form(charge.residue.form())
                .expect("authored residue")
                .phase(),
        ),
    };
    for source in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let label = |index| {
            if source.stockpile() == pack {
                format!("P{}", index + 1)
            } else {
                format!("#{}:{}", source.stockpile().value(), index + 1)
            }
        };
        for (gi, ore) in source.stacks().iter().enumerate().filter(|(_, s)| {
            s.commodity() == charge.ore
                && pure(s, charge.ore.material())
                && s.mass() >= charge.ore_mass
        }) {
            for (ii, reductant) in source.stacks().iter().enumerate().filter(|(_, s)| {
                charge.matches_reductant(s.commodity())
                    && pure(s, charge.reductant.material())
                    && s.mass() >= charge.reductant_mass
            }) {
                pair_rows(
                    scene,
                    &routes,
                    &format!("{}+{}", label(gi), label(ii)),
                    ore,
                    reductant,
                    rows,
                );
            }
        }
    }
    if rows.len() == before {
        let (metal, reductant, gear, product, residue) = match definition.kind() {
            ChemicalReactionKind::LeadPrecipitation => (
                "lead",
                "iron",
                "four-pot furnace",
                "vessel",
                "hot-solid ground",
            ),
            ChemicalReactionKind::HematiteReduction => (
                "iron",
                "crushed graphite",
                "sealed oxide furnace",
                "hot-solid ground",
                "sealed exhaust receiver",
            ),
            ChemicalReactionKind::TinReduction => (
                "tin",
                "crushed graphite",
                "sealed oxide furnace",
                "vessel",
                "sealed exhaust receiver",
            ),
        };
        rows.push(CraftRow {
            label: format!(
                "Smelt {metal}: {} pure {} + {} {reductant}; same pile",
                grams(charge.ore_mass),
                reg.materials()
                    .commodity_name(charge.ore)
                    .expect("authored ore"),
                grams(charge.reductant_mass)
            ),
            icon,
            action: None,
        });
        rows.push(CraftRow {
            label: format!(
                "Need {gear}, {} electrical, {product} + {residue}",
                super::super::power_menu::joules(required)
            ),
            icon,
            action: None,
        });
    }
}
