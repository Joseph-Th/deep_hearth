//! Exact local two-reactant choices in the thermal workshop.
use super::{Action, CraftRow, ThermalAction, destination_label, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::PlayerInventoryProjection;
use deep_hearth::ore_processing::{
    ChemicalReactionDefinition, ChemicalReactionKind, PlayerReactionChoice, PlayerReactionRequest,
    chemical_reaction_energy, player_reaction_choices, validate_start_player_reaction,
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

fn choice_row(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    choice: PlayerReactionChoice<'_>,
) -> CraftRow {
    let request = choice.request;
    let pack = inventory.carried().stockpile();
    let pile = std::iter::once(inventory.carried())
        .chain(inventory.local_containers())
        .find(|pile| pile.stockpile() == request.ore.stockpile())
        .expect("projected reaction source");
    let label = |stack: &MaterialStackProjection| {
        let index = pile
            .stacks()
            .iter()
            .position(|entry| entry == stack)
            .expect("projected reaction stack")
            + 1;
        if pile.stockpile() == pack {
            format!("P{index}")
        } else {
            format!("#{}:{index}", pile.stockpile().value())
        }
    };
    let feed_label = format!("{}+{}", label(request.ore), label(request.reductant));
    let name = scene
        .registries
        .materials()
        .commodity_name(request.ore.commodity())
        .unwrap_or("ore");
    let status = choice
        .admission
        .as_ref()
        .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
    CraftRow {
        label: format!(
            "Smelt {name} {feed_label} E{} H{} > {} / {} | {status}",
            request.equipment.value(),
            request.energy_store.value(),
            destination_label(scene, pack, request.primary_destination),
            destination_label(scene, pack, request.residue_destination)
        ),
        icon: Icon::Material(request.ore.commodity()),
        action: choice.admission.ok().map(|_| {
            Action::Thermal(ThermalAction::Smelt(Box::new(SmeltAction {
                process: request.process,
                ore: request.ore.clone(),
                reductant: request.reductant.clone(),
                station: request.equipment,
                energy: request.energy_store,
                primary: request.primary_destination,
                residue: request.residue_destination,
            })))
        }),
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
    let process = definition.process();
    let Some(required) = chemical_reaction_energy(reg, process) else {
        return;
    };
    let charge = definition.charge();
    let icon = Icon::Material(charge.ore);
    let before = rows.len();
    rows.extend(
        player_reaction_choices(reg, &scene.state, inventory, process)
            .into_iter()
            .map(|choice| choice_row(scene, inventory, choice)),
    );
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
