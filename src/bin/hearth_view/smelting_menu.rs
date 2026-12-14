//! Exact local two-reactant choices in the thermal workshop.
use super::{Action, CraftRow, ThermalAction, destination_label, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::energy::EnergyStoreId;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::PlayerInventoryProjection;
use deep_hearth::ore_processing::{
    ChemicalReactionDefinition, ChemicalReactionKind, MissingReactionPrerequisite,
    PlayerReactionChoice, PlayerReactionRequest, chemical_reaction_energy, player_reaction_catalog,
    validate_start_player_reaction,
};
use deep_hearth::production::{
    ProcessId, ReactionOrder, cancel_reaction_order, reaction_order_feed_limit,
    resume_reaction_order, start_reaction_order, validate_resume_reaction_order,
};

pub(in crate::crafting) struct SmeltAction {
    process: ProcessId,
    ore: MaterialStackProjection,
    reductant: MaterialStackProjection,
    station: EquipmentId,
    energy: EnergyStoreId,
    primary: StockpileId,
    residue: StockpileId,
    queue_limit: u8,
}

impl SmeltAction {
    fn request(&self) -> PlayerReactionRequest<'_> {
        PlayerReactionRequest {
            process: self.process,
            ore: &self.ore,
            reductant: &self.reductant,
            equipment: self.station,
            energy_store: self.energy,
            primary_destination: self.primary,
            residue_destination: self.residue,
        }
    }

    pub(super) fn supports_queue(&self) -> bool {
        self.queue_limit > 0
    }

    pub(super) fn execute_queue(&self, scene: &mut Scene, value: u128) -> Result<String, String> {
        let count = u8::try_from(value).map_err(|_| "Reaction order count must be 1-32")?;
        let job = start_reaction_order(&scene.registries, &mut scene.state, self.request(), count)
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Queued {count} charges; started job {}",
            job.value()
        ))
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let (_, start) =
            validate_start_player_reaction(&scene.registries, &scene.state, self.request())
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
    let queue_limit = if choice.admission.is_ok() {
        reaction_order_feed_limit(&scene.registries, &scene.state, request)
    } else {
        0
    };
    let queue_label = if queue_limit > 0 {
        format!(" | X queue 1-{queue_limit}")
    } else {
        String::new()
    };
    CraftRow {
        label: format!(
            "Smelt {name} {feed_label} E{} H{} > {} / {}{queue_label} | {status}",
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
                queue_limit,
            })))
        }),
    }
}

pub(super) fn order_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let multiple = scene.state.production().reaction_orders().count() > 1;
    for order in scene.state.production().reaction_orders() {
        let first_row = rows.len();
        let name = scene
            .registries
            .production()
            .get_process(order.process())
            .expect("authored order")
            .name();
        let icon = Icon::Material(
            scene
                .registries
                .ore_processing()
                .get_chemical_reaction(order.process())
                .expect("authored reaction")
                .charge()
                .ore,
        );
        let status = if order.is_finished() {
            if scene
                .state
                .production()
                .recurring_handoff(order.id())
                .is_some()
            {
                "final handoff pending"
            } else {
                "complete"
            }
            .to_owned()
        } else if let Some(job) = order.active_job() {
            format!("job {} active", job.value())
        } else {
            "awaiting resume".to_owned()
        };
        rows.push(CraftRow {
            label: format!(
                "Order: {name} | {}/{} charges | {status}",
                order.completed(),
                order.total()
            ),
            icon,
            action: None,
        });
        if !order.is_finished() && order.active_job().is_none() {
            let status = if scene.state.control_tick().is_simulation_boundary() {
                validate_resume_reaction_order(&scene.registries, &scene.state, Some(order.id()))
                    .map_or_else(|error| error.to_string(), |_| "ready".to_owned())
            } else {
                "B to settle".to_owned()
            };
            rows.push(CraftRow {
                label: format!("Resume reaction order | {status}"),
                icon,
                action: Some(Action::Thermal(ThermalAction::ResumeReaction(Box::new(
                    order.clone(),
                )))),
            });
        }
        rows.push(CraftRow {
            label: if order.is_finished()
                && scene
                    .state
                    .production()
                    .recurring_handoff(order.id())
                    .is_none()
            {
                "Clear completed reaction order".to_owned()
            } else {
                "Cancel future reaction charges (keeps active job)".to_owned()
            },
            icon,
            action: Some(Action::Thermal(ThermalAction::CancelReaction(Box::new(
                order.clone(),
            )))),
        });
        if multiple {
            for row in &mut rows[first_row..] {
                row.label = format!(
                    "#{} E{} | {}",
                    order.id().value(),
                    order.equipment().value(),
                    row.label
                );
            }
        }
    }
}

pub(super) fn control_order(
    scene: &mut Scene,
    expected: &ReactionOrder,
    resume: bool,
) -> Result<String, String> {
    if scene.state.production().reaction_order(Some(expected.id())) != Ok(expected) {
        return Err("Reaction order changed; refresh K".to_owned());
    }
    if resume {
        let job = resume_reaction_order(&scene.registries, &mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok(format!(
            "Resumed reaction order; started job {}",
            job.value()
        ))
    } else {
        cancel_reaction_order(&mut scene.state, Some(expected.id()))
            .map_err(|error| error.to_string())?;
        Ok("Cleared reaction order; admitted jobs retained".to_owned())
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
    let catalog = player_reaction_catalog(reg, &scene.state, inventory, process);
    let no_routes = catalog.choices.is_empty();
    rows.extend(
        catalog
            .choices
            .into_iter()
            .map(|choice| choice_row(scene, inventory, choice)),
    );
    if no_routes {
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
        use MissingReactionPrerequisite::*;
        let pair = if catalog.missing.contains(&ChargePair) {
            "same pile; missing charge pair"
        } else {
            "same pile; charge pair present"
        };
        rows.push(CraftRow {
            label: format!(
                "Smelt {metal}: {} pure {} + {} {reductant}; {pair}",
                grams(charge.ore_mass),
                reg.materials()
                    .commodity_name(charge.ore)
                    .expect("authored ore"),
                grams(charge.reductant_mass)
            ),
            icon,
            action: None,
        });
        for requirement in catalog.missing {
            let need = match requirement {
                ChargePair => continue,
                Station => gear.to_owned(),
                EnergyCapacity => format!(
                    "{} electrical capacity",
                    super::super::power_menu::joules(required)
                ),
                ProductDestination => format!("{product} for product"),
                ResidueDestination => format!("{residue} for residue"),
            };
            rows.push(CraftRow {
                label: format!("Smelt {metal}: need {need}"),
                icon,
                action: None,
            });
        }
    }
}
