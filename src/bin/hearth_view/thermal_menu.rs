//! Graphical thermal workshop over exact local stack, station, energy and destination choices.

use super::{Action, CraftRow};
use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::core::quantity::{Energy, Mass};
use deep_hearth::energy::{
    CombustionError, EnergyCarrier, EnergySinkError, EnergyStoreAssemblyError,
    EnergyStoreDefinitionId, EnergyStoreId, EnergySupplyError, validate_assemble_energy_store,
    validate_combust_stack_fuel, validate_combust_stack_fuel_fitting,
    validate_combust_stack_fuel_mass,
};
use deep_hearth::equipment::EquipmentId;
use deep_hearth::inventory::{
    MaterialStackProjection, StockpileId, project_player_ambient_solid_cooling,
};
use deep_hearth::logistics::{PlayerInventoryProjection, project_player_inventory};
use deep_hearth::production::{
    ProcessId, ProductionOccupancyRelease, ReactionOrder, SingleFeedOrder,
    project_player_local_production_jobs,
};
use deep_hearth::thermal::{
    PlayerThermalBatchError, PlayerThermalRecipe, player_thermal_batch_choices,
    player_thermal_recipes, validate_start_player_thermal_batch_from_stack,
};
use std::error::Error;

#[path = "smelting_menu.rs"]
mod smelting_menu;

#[path = "sensible_heat_menu.rs"]
mod sensible_heat_menu;

#[path = "thermal_handoff_menu.rs"]
mod thermal_handoff_menu;
#[path = "thermal_order_menu.rs"]
mod thermal_order_menu;

pub(super) enum ThermalAction {
    Smelt(Box<smelting_menu::SmeltAction>),
    ResumeReaction(Box<ReactionOrder>),
    CancelReaction(Box<ReactionOrder>),
    SensibleHeat(Box<sensible_heat_menu::Order>),
    Queue(Box<thermal_order_menu::Queue>),
    ControlOrder(Box<SingleFeedOrder>, bool),
    AssignHandoff(
        deep_hearth::production::ProductionHandoffRequest,
        Option<deep_hearth::production::ProductionJobId>,
    ),
    ControlHandoff(Box<deep_hearth::production::ProductionHandoff>, bool),
    Build(EnergyStoreDefinitionId, StockpileId),
    WatchCooling(StockpileId),
    Fuel {
        store: EnergyStoreId,
        stack: MaterialStackProjection,
    },
    Batch {
        process: ProcessId,
        stack: MaterialStackProjection,
        mass: Mass,
        station: EquipmentId,
        energy: EnergyStoreId,
        destination: StockpileId,
    },
}

impl CraftRow {
    pub(crate) fn cooling_watch_stockpile(&self) -> Option<StockpileId> {
        match &self.action {
            Some(Action::Thermal(ThermalAction::WatchCooling(pile))) => Some(*pile),
            _ => None,
        }
    }
}

impl ThermalAction {
    pub(super) fn supports_queue(&self) -> bool {
        matches!(self, Self::Smelt(action) if action.supports_queue())
            || matches!(self, Self::Queue(queue) if queue.has_mass())
    }

    pub(super) fn needs_order_mass(&self) -> bool {
        matches!(self, Self::Queue(queue) if !queue.has_mass())
    }

    pub(super) fn select_order_mass(
        &mut self,
        scene: &Scene,
        value: u128,
    ) -> Result<String, String> {
        match self {
            Self::Queue(queue) => queue.select_mass(scene, value),
            _ => Err("Select a queued thermal route".to_owned()),
        }
    }

    pub(super) fn execute_queue(&self, scene: &mut Scene, count: u128) -> Result<String, String> {
        match self {
            Self::Smelt(action) => action.execute_queue(scene, count),
            Self::Queue(queue) => queue.execute(scene, count),
            _ => Err("Select a reaction charge route".to_owned()),
        }
    }

    pub(super) fn supports_exact_mass(&self) -> bool {
        matches!(self, Self::Fuel { .. } | Self::Batch { .. })
            || matches!(self, Self::SensibleHeat(order) if !order.needs_target())
    }

    pub(super) fn needs_temperature(&self) -> bool {
        matches!(self, Self::SensibleHeat(order) if order.needs_target())
    }

    pub(super) fn select_temperature(&mut self, value: u128) -> Result<String, String> {
        match self {
            Self::SensibleHeat(order) => order.select_target(value),
            _ => Err("Select a sensible heating route".to_owned()),
        }
    }

    pub(super) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        match self {
            Self::Fuel { store, stack } => fuel(scene, *store, stack, Some(mass)),
            Self::SensibleHeat(order) => order.execute(scene, mass),
            Self::Batch {
                process,
                stack,
                station,
                energy,
                destination,
                ..
            } => Self::Batch {
                process: *process,
                stack: stack.clone(),
                mass,
                station: *station,
                energy: *energy,
                destination: *destination,
            }
            .execute(scene),
            _ => Err("Select a fuel or thermal batch row".to_owned()),
        }
    }

    pub(super) fn needs_boundary(&self) -> bool {
        matches!(
            self,
            Self::Batch { .. }
                | Self::Smelt(_)
                | Self::SensibleHeat(_)
                | Self::ResumeReaction(_)
                | Self::Queue(_)
                | Self::ControlOrder(_, true)
                | Self::ControlHandoff(_, true)
        )
    }
    pub(super) fn keeps_menu_open(&self) -> bool {
        !self.needs_boundary()
    }
    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::WatchCooling(_) => Err("Arm a cooling watch through live controls".to_owned()),
            Self::Smelt(action) => action.execute(scene),
            Self::ResumeReaction(order) => smelting_menu::control_order(scene, order, true),
            Self::CancelReaction(order) => smelting_menu::control_order(scene, order, false),
            Self::SensibleHeat(_) => Err("Enter temperature and mass first".to_owned()),
            Self::Queue(_) => Err("X enters batch grams and count".to_owned()),
            Self::ControlOrder(order, resume) => {
                thermal_order_menu::control_order(scene, order, *resume)
            }
            Self::AssignHandoff(request, order) => {
                thermal_handoff_menu::assign(scene, *request, *order)
            }
            Self::ControlHandoff(entry, resume) => {
                thermal_handoff_menu::control(scene, entry, *resume)
            }
            Self::Build(id, source) => {
                let store = validate_assemble_energy_store(reg, state, *id, *source)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Built heat store H{}", store.value()))
            }
            Self::Fuel { store, stack } => fuel(scene, *store, stack, None),
            Self::Batch {
                process,
                stack,
                mass,
                station,
                energy,
                destination,
            } => {
                let plan = validate_start_player_thermal_batch_from_stack(
                    reg,
                    state,
                    *process,
                    stack,
                    *mass,
                    *station,
                    *energy,
                    *destination,
                )
                .map_err(|e| batch_status(&e))?;
                plan.commit(state).map_err(|e| e.to_string())?;
                Ok(format!(
                    "Started {} | {}",
                    reg.production()
                        .get_process(*process)
                        .expect("authored thermal process")
                        .name(),
                    grams(*mass)
                ))
            }
        }
    }
}

fn fuel(
    scene: &mut Scene,
    store: EnergyStoreId,
    stack: &MaterialStackProjection,
    mass: Option<Mass>,
) -> Result<String, String> {
    let reg = &scene.registries;
    let state = &mut scene.state;
    let plan = match mass {
        Some(mass) => {
            validate_combust_stack_fuel_mass(reg, state, store, stack.stockpile(), stack, mass)
        }
        None => validate_combust_stack_fuel(reg, state, store, stack.stockpile(), stack),
    }
    .map_err(|e| fuel_status(&e))?;
    let mass = plan.consumed_mass();
    let energy = plan.released_energy();
    plan.commit(state).map_err(|e| e.to_string())?;
    Ok(format!(
        "Fueled H{} with {}: {}",
        store.value(),
        grams(mass),
        heat(energy)
    ))
}

fn fuel_status(error: &CombustionError) -> String {
    match error {
        CombustionError::InsufficientThermalCapacity {
            stored,
            capacity,
            released,
            ..
        } => format!(
            "{} + {} exceeds {}",
            heat(*stored),
            heat(*released),
            heat(*capacity)
        ),
        CombustionError::ChargeMassExceedsMaximum { requested, maximum } => format!(
            "{} exceeds {} charge limit",
            grams(*requested),
            grams(*maximum)
        ),
        CombustionError::InsufficientFuel {
            available,
            required,
            ..
        } => format!("{} available; need {}", grams(*available), grams(*required)),
        other => other.to_string(),
    }
}

fn grams(mass: Mass) -> String {
    let mg = mass.milligrams();
    if mg % 1000 == 0 {
        format!("{}g", mg / 1000)
    } else {
        format!("{}.{:03}g", mg / 1000, mg % 1000)
    }
}
fn heat(energy: Energy) -> String {
    let nanojoules = energy.nanojoules();
    const NANOJOULES_PER_MJ: u128 = 1_000_000_000_000_000;
    let fraction = format!("{:015}", nanojoules % NANOJOULES_PER_MJ);
    let precision = fraction.trim_end_matches('0').len().max(3);
    format!(
        "{}.{}MJ",
        nanojoules / NANOJOULES_PER_MJ,
        &fraction[..precision]
    )
}

fn batch_status(error: &PlayerThermalBatchError) -> String {
    let mut cause: Option<&(dyn Error + 'static)> = Some(error);
    while let Some(current) = cause {
        if let Some(EnergySupplyError::InsufficientEnergy {
            available,
            requested,
            ..
        }) = current.downcast_ref::<EnergySupplyError>()
        {
            return format!("{} available; need {}", heat(*available), heat(*requested));
        }
        if let Some(EnergySinkError::InsufficientCapacity {
            stored,
            requested,
            capacity,
            ..
        }) = current.downcast_ref::<EnergySinkError>()
        {
            return format!(
                "sink {} + {} exceeds {}",
                heat(*stored),
                heat(*requested),
                heat(*capacity)
            );
        }
        if current.is::<deep_hearth::core::time::SimulationBoundaryError>() {
            return "press B to settle work clock".to_owned();
        }
        cause = current.source();
    }
    error.to_string()
}

fn destination_label(scene: &Scene, pack: StockpileId, id: StockpileId) -> String {
    if pack == id {
        "PACK".to_owned()
    } else if scene
        .state
        .inventory()
        .get_stockpile(id)
        .is_some_and(|pile| pile.enclosure().is_none() && pile.supported_by().is_none())
    {
        format!("GROUND#{}", id.value())
    } else {
        format!("#{}", id.value())
    }
}

pub(super) fn assembly_status(scene: &Scene, error: &EnergyStoreAssemblyError) -> String {
    match error {
        EnergyStoreAssemblyError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => {
            let name = scene
                .registries
                .materials()
                .commodity_name(*commodity)
                .unwrap_or("material");
            format!(
                "need {} {name} (have {})",
                grams(*required),
                grams(*available)
            )
        }
        _ => error.to_string(),
    }
}

fn build_rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
    for definition in scene
        .registries
        .energy()
        .definitions()
        .filter(|d| d.carrier() == EnergyCarrier::Thermal)
    {
        let Some(profile) = definition.assembly_profile() else {
            continue;
        };
        let ready = validate_assemble_energy_store(
            &scene.registries,
            &scene.state,
            definition.id(),
            inventory.carried().stockpile(),
        );
        let status = ready
            .as_ref()
            .map_or_else(|e| assembly_status(scene, e), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!("Build {} | {status}", definition.name()),
            icon: Icon::Material(profile.inputs()[0].commodity()),
            action: ready.ok().map(|_| {
                Action::Thermal(ThermalAction::Build(
                    definition.id(),
                    inventory.carried().stockpile(),
                ))
            }),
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
                    action: Some(Action::Thermal(ThermalAction::Build(
                        definition.id(),
                        source,
                    ))),
                });
            }
        }
    }
}

fn local_rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
    let recipes = player_thermal_recipes(&scene.registries);
    for station in scene
        .state
        .available_local_equipment()
        .filter(|r| !scene.state.logistics().is_equipment_carried(r.id()))
    {
        let definition = scene
            .registries
            .equipment()
            .get_equipment(station.definition())
            .expect("local equipment");
        let processes = recipes.iter().map(|recipe| recipe.process).chain(
            scene
                .registries
                .thermal()
                .sensible_heating_definitions()
                .map(|d| d.process()),
        );
        if !processes.into_iter().any(|process| {
            scene
                .registries
                .process_topology(process)
                .is_some_and(|topology| {
                    topology.nominal_providers().contains(&station.definition())
                })
        }) {
            continue;
        }
        rows.push(CraftRow {
            label: format!("E{}: {}", station.id().value(), definition.name()),
            icon: Icon::Equipment(station.definition()),
            action: None,
        });
    }
    for store in scene.state.available_local_energy_stores() {
        let definition = scene
            .registries
            .energy()
            .get_store(store.definition())
            .expect("local store");
        if !matches!(
            definition.carrier(),
            EnergyCarrier::Thermal | EnergyCarrier::Electrical
        ) {
            continue;
        }
        let icon = definition
            .assembly_profile()
            .and_then(|p| p.inputs().first())
            .map(|p| Icon::Material(p.commodity()))
            .unwrap_or(Icon::Material(deep_hearth::material::CommodityKey::new(
                deep_hearth::content::MATERIAL_STONE,
                deep_hearth::content::FORM_LUMP,
            )));
        rows.push(CraftRow {
            label: format!(
                "H{}: {} {}/{}",
                store.id().value(),
                definition.name(),
                if definition.carrier() == EnergyCarrier::Electrical {
                    super::power_menu::joules(store.stored())
                } else {
                    heat(store.stored())
                },
                if definition.carrier() == EnergyCarrier::Electrical {
                    super::power_menu::joules(definition.capacity())
                } else {
                    heat(definition.capacity())
                }
            ),
            icon,
            action: None,
        });
        if definition.carrier() == EnergyCarrier::Thermal {
            super::power_menu::recovery_rows(scene, inventory, store.id(), icon, rows);
            super::power_menu::upgrade_rows(scene, inventory, store.id(), icon, rows);
        }
        for (source_label, stack) in std::iter::once(inventory.carried())
            .chain(inventory.local_containers())
            .flat_map(|pile| {
                let prefix = if pile.stockpile() == inventory.carried().stockpile() {
                    "P".to_owned()
                } else {
                    format!("#{}:", pile.stockpile().value())
                };
                pile.stacks()
                    .iter()
                    .enumerate()
                    .map(move |(i, stack)| (format!("{prefix}{}", i + 1), stack))
            })
            .filter(|(_, s)| definition.combustion_profile_for(s.commodity()).is_some())
        {
            let name = scene
                .registries
                .materials()
                .commodity_name(stack.commodity())
                .unwrap_or("fuel");
            let result = validate_combust_stack_fuel(
                &scene.registries,
                &scene.state,
                store.id(),
                stack.stockpile(),
                stack,
            );
            // Retain strict default charging, but show the owner's largest
            // legal exact top-up when the default exceeds capacity.
            let fitting = if matches!(
                &result,
                Err(CombustionError::InsufficientThermalCapacity { .. })
            ) {
                validate_combust_stack_fuel_fitting(
                    &scene.registries,
                    &scene.state,
                    store.id(),
                    stack.stockpile(),
                    stack,
                )
                .ok()
            } else {
                None
            };
            let status = result.as_ref().map_or_else(
                |e| {
                    fitting.as_ref().map_or_else(
                        || fuel_status(e),
                        |plan| format!("X {} (full charge blocked)", grams(plan.consumed_mass())),
                    )
                },
                |plan| {
                    format!(
                        "{} / {}",
                        grams(plan.consumed_mass()),
                        heat(plan.released_energy())
                    )
                },
            );
            rows.push(CraftRow {
                label: format!(
                    "Fuel H{} {source_label} {name} | {status}",
                    store.id().value()
                ),
                icon: Icon::Material(stack.commodity()),
                action: (result.is_ok() || fitting.is_some()).then(|| {
                    Action::Thermal(ThermalAction::Fuel {
                        store: store.id(),
                        stack: stack.clone(),
                    })
                }),
            });
        }
    }
}

fn verb(scene: &Scene, recipe: &PlayerThermalRecipe) -> &'static str {
    let thermal = scene.registries.thermal();
    if thermal.get_sensible_heating(recipe.process).is_some() {
        if scene
            .registries
            .survival()
            .get_food(recipe.output)
            .is_some()
        {
            "Cook"
        } else {
            "Fire"
        }
    } else if thermal.get_sensible_cooling(recipe.process).is_some() {
        "Cool"
    } else if thermal.get_melting(recipe.process).is_some() {
        "Melt"
    } else {
        "Cast"
    }
}

fn recipe_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    recipe: &PlayerThermalRecipe,
    stack: &MaterialStackProjection,
    from: &str,
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    let pack = inventory.carried().stockpile();
    let icon = Icon::Material(stack.commodity());
    let destinations = recipe.destinations(state, inventory);
    let verb = verb(scene, recipe);
    if destinations.is_empty() {
        rows.push(CraftRow {
            label: format!(
                "{verb} {from}: needs local {} (T STORAGE)",
                match recipe.output_phase {
                    deep_hearth::material::MaterialPhase::Liquid => "liquid vessel",
                    deep_hearth::material::MaterialPhase::Gas => "sealed gas vessel",
                    deep_hearth::material::MaterialPhase::Solid => "solid storage",
                }
            ),
            icon,
            action: None,
        });
        return;
    }
    let mut found = false;
    for destination in destinations {
        for choice in player_thermal_batch_choices(reg, state, recipe, stack, destination) {
            found = true;
            let status = choice
                .admission
                .as_ref()
                .map_or_else(batch_status, |_| "ready".to_owned());
            let label = format!(
                "{verb} {from} {} > {} E{} H{} | {status}",
                grams(choice.mass),
                destination_label(scene, pack, destination),
                choice.equipment.value(),
                choice.energy.value()
            );
            let ready = choice.admission.is_ok();
            rows.push(CraftRow {
                label: label.clone(),
                icon,
                action: choice.admission.ok().map(|_| {
                    Action::Thermal(ThermalAction::Batch {
                        process: recipe.process,
                        stack: stack.clone(),
                        mass: choice.mass,
                        station: choice.equipment,
                        energy: choice.energy,
                        destination,
                    })
                }),
            });
            if ready {
                let queue = thermal_order_menu::Queue::new(
                    recipe.process,
                    stack.clone(),
                    choice.equipment,
                    choice.energy,
                    destination,
                );
                if queue.eligible(scene) {
                    rows.push(CraftRow {
                        label: format!("Queue: {label} | X grams then count"),
                        icon,
                        action: Some(Action::Thermal(ThermalAction::Queue(Box::new(queue)))),
                    });
                }
            }
        }
    }
    if !found {
        rows.push(CraftRow {
            label: format!("{verb} {from}: needs compatible local gear and energy store"),
            icon,
            action: None,
        });
    }
}

fn batch_rows(scene: &Scene, inventory: &PlayerInventoryProjection, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let pack = inventory.carried().stockpile();
    let recipes = player_thermal_recipes(reg);
    for source in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        for (i, stack) in source.stacks().iter().enumerate() {
            let matches: Vec<_> = recipes
                .iter()
                .filter(|recipe| recipe.matches(stack))
                .collect();
            if matches.is_empty() {
                continue;
            }
            let from = if source.stockpile() == pack {
                format!("P{}", i + 1)
            } else {
                format!("#{}:{}", source.stockpile().value(), i + 1)
            };
            let name = reg
                .materials()
                .commodity_name(stack.commodity())
                .unwrap_or("material");
            rows.push(CraftRow {
                label: format!(
                    "{from}: {name} | {} | {:.1} C",
                    grams(stack.mass()),
                    f64::from(stack.temperature().millikelvin()) / 1000.0 - 273.15
                ),
                icon: Icon::Material(stack.commodity()),
                action: None,
            });
            for recipe in matches {
                recipe_rows(scene, inventory, recipe, stack, &from, rows);
            }
        }
    }
}

fn ambient_cooling_rows(
    scene: &Scene,
    inventory: &PlayerInventoryProjection,
    rows: &mut Vec<CraftRow>,
) {
    for pile in inventory.local_containers() {
        let id = pile.stockpile();
        let Some(projection) =
            project_player_ambient_solid_cooling(&scene.registries, &scene.state, id)
        else {
            continue;
        };
        let horizon = projection.ready_horizon();
        if horizon.is_some_and(|ticks| ticks.is_zero()) {
            continue;
        }
        let Some(stack) = pile
            .stacks()
            .iter()
            .find(|stack| stack.temperature() == projection.hottest())
        else {
            continue;
        };
        let status = horizon.map_or_else(
            || "air too hot".to_owned(),
            |ticks| format!("est. {} | ready", super::duration_label(Some(ticks))),
        );
        rows.push(CraftRow {
            label: format!(
                "Watch #{} cool | {:.1} C {} | {status}",
                id.value(),
                f64::from(projection.hottest().millikelvin()) / 1000.0 - 273.15,
                if projection.contains_food() {
                    "handling/intake limits"
                } else {
                    "> hand-safe"
                },
            ),
            icon: Icon::Material(stack.commodity()),
            action: horizon.map(|_| Action::Thermal(ThermalAction::WatchCooling(id))),
        });
        rows.push(CraftRow {
            label: format!(
                "Ground #{} air {:.1} C | estimate assumes unchanged air",
                id.value(),
                f64::from(projection.ambient().millikelvin()) / 1000.0 - 273.15,
            ),
            icon: Icon::Material(stack.commodity()),
            action: None,
        });
    }
}

fn schedule_rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let recipes = player_thermal_recipes(&scene.registries);
    for job in project_player_local_production_jobs(&scene.state) {
        let (label, icon) = if let Some(recipe) = recipes.iter().find(|r| r.process == job.process)
        {
            (verb(scene, recipe), Icon::Material(recipe.inputs[0]))
        } else if scene
            .registries
            .thermal()
            .get_sensible_heating(job.process)
            .is_some()
        {
            let topology = scene
                .registries
                .process_topology(job.process)
                .expect("authored heating topology");
            ("Heat", Icon::Equipment(topology.nominal_providers()[0]))
        } else if let Some(reaction) = scene
            .registries
            .ore_processing()
            .get_chemical_reaction(job.process)
        {
            let name = scene
                .registries
                .production()
                .get_process(job.process)
                .expect("authored reaction")
                .name();
            (name, Icon::Material(reaction.charge().ore))
        } else {
            continue;
        };
        let status = match job.release {
            ProductionOccupancyRelease::Scheduled(tick) => {
                let seconds = tick
                    .value()
                    .saturating_sub(scene.state.tick().value())
                    .saturating_mul(36)
                    .div_ceil(10);
                format!("{}m {}s remaining", seconds / 60, seconds % 60)
            }
            ProductionOccupancyRelease::AwaitingResume => "suspended".to_owned(),
        };
        rows.push(CraftRow {
            label: format!("Job {}: {label} | {status} (resume play)", job.job.value(),),
            icon,
            action: None,
        });
    }
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    smelting_menu::order_rows(scene, &mut rows);
    thermal_order_menu::rows(scene, &mut rows);
    thermal_handoff_menu::rows(scene, &mut rows);
    schedule_rows(scene, &mut rows);
    ambient_cooling_rows(scene, &inventory, &mut rows);
    local_rows(scene, &inventory, &mut rows);
    batch_rows(scene, &inventory, &mut rows);
    sensible_heat_menu::append_rows(scene, &inventory, &mut rows);
    smelting_menu::rows(scene, &inventory, &mut rows);
    build_rows(scene, &inventory, &mut rows);
    rows
}
