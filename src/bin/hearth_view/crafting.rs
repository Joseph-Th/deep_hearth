//! Actor-local recipe and assembly menus; all starts reuse owner admission operations.

use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Mass;
use deep_hearth::core::time::{CONTROL_TICK_DURATION, CONTROL_TICKS_PER_SIMULATION_TICK, TickSpan};
use deep_hearth::crafting::{
    ManualCraftInputMode, ManualCraftStockpileOption, PlayerManualCraftError,
    ValidatedManualCraftStart, player_manual_craft_options, project_manual_craft_equipment,
    project_manual_craft_hand_work, validate_start_player_local_manual_craft_from_stack,
    validate_start_player_manual_craft_option,
    validate_start_player_manual_craft_with_residue_destination,
};
use deep_hearth::equipment::{
    EquipmentDefinitionId, EquipmentId, PlayerEquipmentAssemblyAvailability,
    player_equipment_assembly_options, resolve_available_equipment_provider,
    validate_assemble_equipment,
};
use deep_hearth::inventory::{MaterialStackProjection, StockpileId};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::registry::ProcessEquipmentRole;
use deep_hearth::surface::{
    PlayerShrubOption, PlayerSurfaceGatheringOption, player_surface_gathering_options,
    validate_player_shrub_option, validate_start_player_surface_gathering_option,
};
use std::num::NonZeroU64;

#[path = "garden_menu.rs"]
mod garden_menu;
#[path = "storage_menu.rs"]
mod storage_menu;
use storage_menu::StorageAction;
#[path = "thermal_menu.rs"]
mod thermal_menu;
use thermal_menu::ThermalAction;
#[path = "provisions_menu.rs"]
mod provisions_menu;
pub(super) use provisions_menu::MealDraft;
use provisions_menu::ProvisionAction;
#[path = "geology_menu.rs"]
mod geology_menu;
use geology_menu::{GeologyAction, OreAction};
#[path = "power_menu.rs"]
mod power_menu;
use power_menu::PowerAction;
pub(crate) use power_menu::joules as power_joules;
#[path = "catalog_menu.rs"]
mod catalog_menu;
#[path = "gear_menu.rs"]
mod gear_menu;
#[path = "handbook_menu.rs"]
mod handbook_menu;
#[path = "powered_craft_menu.rs"]
mod powered_craft_menu;
#[path = "powered_ore_menu.rs"]
mod powered_ore_menu;
#[path = "sight_menu.rs"]
mod sight_menu;
#[path = "structure_menu.rs"]
mod structure_menu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Inventory,
    Recipes,
    Catalog,
    Handbook,
    Assembly,
    Gather,
    Storage,
    Garden,
    Thermal,
    Provisions,
    Geology,
    Power,
    PoweredOre,
    PoweredCraft,
    Structures,
}

impl Menu {
    pub const fn is_reference(self) -> bool {
        matches!(self, Self::Catalog | Self::Handbook)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Inventory => "CARRIED INVENTORY",
            Self::Recipes => "MANUAL CRAFTING",
            Self::Catalog => "AUTHORED RECIPE BOOK",
            Self::Handbook => "MATERIAL HANDBOOK",
            Self::Assembly => "EQUIPMENT AND SERVICE",
            Self::Gather => "LOCAL GATHERING",
            Self::Storage => "LOCAL STORAGE",
            Self::Garden => "LOCAL GARDEN",
            Self::Thermal => "THERMAL WORKSHOP",
            Self::Provisions => "FOOD, WATER AND REST",
            Self::Geology => "FIELD GEOLOGY AND ORE",
            Self::Power => "POWER WORKSHOP",
            Self::PoweredOre => "POWERED ORE PROCESSING",
            Self::PoweredCraft => "POWERED FABRICATION",
            Self::Structures => "LOCAL STRUCTURAL WORK",
        }
    }
}

enum Action {
    Manual(ManualOrder),
    ResumeProduction(
        deep_hearth::production::ProductionJobId,
        deep_hearth::production::ProductionSuspension,
    ),
    Assemble(EquipmentDefinitionId, StockpileId),
    Gear(gear_menu::GearAction),
    Gather(PlayerSurfaceGatheringOption, Mass),
    CancelGathering(u64),
    Storage(StorageAction),
    Shrub(PlayerShrubOption),
    PlantAnnual(MaterialStackProjection, deep_hearth::spatial::VoxelCoord),
    RecoverAnnual(deep_hearth::surface::SurfaceResourceId),
    WatchCrop(
        deep_hearth::surface::SurfaceResourceId,
        deep_hearth::spatial::VoxelCoord,
    ),
    Sapling(deep_hearth::world::PlayerSaplingTransplantOption),
    Thermal(ThermalAction),
    Provision(ProvisionAction),
    Geology(GeologyAction),
    Ore(OreAction),
    Power(PowerAction),
    PoweredOre(powered_ore_menu::Order),
    PoweredOreQueue(Box<powered_ore_menu::Queue>),
    ControlOreOrder(Box<deep_hearth::production::SingleFeedOrder>, bool),
    PoweredCraft(powered_craft_menu::Order),
    PoweredCraftQueue(Box<powered_craft_menu::Order>),
    ControlCraftOrder(Box<deep_hearth::production::SingleFeedOrder>, bool),
    Member(structure_menu::MemberAction),
}

pub struct CraftRow {
    pub label: String,
    pub icon: Icon,
    action: Option<Action>,
}

#[derive(Clone)]
struct ManualOrder {
    option: ManualCraftStockpileOption,
    stack: Option<MaterialStackProjection>,
    equipment: Option<EquipmentId>,
    batches: NonZeroU64,
    residue: Option<StockpileId>,
    destination: Option<StockpileId>,
}

impl ManualOrder {
    fn plan(
        &self,
        registries: &deep_hearth::Registries,
        state: &deep_hearth::AppState,
        batches: NonZeroU64,
    ) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
        if let Some(destination) = self.destination {
            deep_hearth::crafting::validate_start_player_routed_manual_craft(
                registries,
                state,
                self.option.process(),
                batches,
                self.stack.as_ref(),
                self.equipment,
                (destination, self.residue),
            )
        } else if let Some(stack) = &self.stack {
            validate_start_player_local_manual_craft_from_stack(
                registries,
                state,
                self.option.process(),
                batches,
                stack,
                self.equipment,
                self.residue,
            )
        } else if let Some(residue) = self.residue {
            validate_start_player_manual_craft_with_residue_destination(
                registries,
                state,
                self.option.process(),
                batches,
                self.equipment,
                residue,
            )
        } else {
            validate_start_player_manual_craft_option(
                registries,
                state,
                self.option,
                batches,
                self.equipment,
            )
        }
    }

    fn execute(&self, scene: &mut Scene, batches: NonZeroU64) -> Result<String, String> {
        self.plan(&scene.registries, &scene.state, batches)
            .map_err(|error| error.to_string())?
            .commit(&mut scene.state)
            .map_err(|error| error.to_string())?;
        Ok(format!("Started x{batches} manual crafting"))
    }
}

fn tool_choices(
    scene: &Scene,
    option: ManualCraftStockpileOption,
) -> Vec<(Option<EquipmentId>, String)> {
    let mut choices = Vec::new();
    if option.equipment_role() != ProcessEquipmentRole::Required {
        choices.push((None, "by hand".to_owned()));
    }
    let Some(profile) = scene
        .registries
        .crafting()
        .get_manual(option.process())
        .and_then(|d| d.equipment_profile())
    else {
        return choices;
    };
    let capability = profile.mass_flow_capability();
    for record in scene.state.available_local_equipment() {
        let id = record.id();
        let Ok(provider) =
            resolve_available_equipment_provider(&scene.registries, &scene.state, id)
        else {
            continue;
        };
        if !matches!(provider.get_capability(capability),Some(CapabilityValue::MassFlow(rate)) if rate.milligrams_per_second()>0)
        {
            continue;
        }
        if let Some(definition) = scene
            .registries
            .equipment()
            .get_equipment(record.definition())
        {
            choices.push((Some(id), format!("{} #{}", definition.name(), id.value())));
        }
    }
    choices
}

fn recipe_inputs(
    scene: &Scene,
    option: ManualCraftStockpileOption,
    stacks: &[MaterialStackProjection],
) -> Vec<(Option<MaterialStackProjection>, String, u64)> {
    match option.input_mode() {
        ManualCraftInputMode::Automatic(input) if input.maximum_batches() > 0 => {
            vec![(
                None,
                format!("{} material batches", input.maximum_batches()),
                input.maximum_batches(),
            )]
        }
        ManualCraftInputMode::Automatic(_) => Vec::new(),
        ManualCraftInputMode::ExplicitStackChoice { input, batch_mass } => stacks
            .iter()
            .enumerate()
            .filter(|(_, stack)| stack.commodity() == input && stack.mass() >= batch_mass)
            .map(|(i, stack)| {
                let name = scene
                    .registries
                    .materials()
                    .commodity_name(input)
                    .unwrap_or("food");
                (
                    Some(stack.clone()),
                    format!(
                        "stack {} {name} {:.0} g",
                        i + 1,
                        stack.mass().milligrams() as f64 / 1000.0
                    ),
                    stack.mass().milligrams() / batch_mass.milligrams(),
                )
            })
            .collect(),
    }
}

/// Suggest an admitted larger job at a settled work boundary. The halving
/// search is bounded by the material count and does not claim an exact maximum.
/// Before settling, offer the material-limited candidate for the refreshed menu.
fn larger_recipe_batch(scene: &Scene, order: &ManualOrder, mut count: u64) -> Option<NonZeroU64> {
    while count > 1 {
        let batches = NonZeroU64::new(count).expect("positive batch count");
        if !scene.state.control_tick().is_simulation_boundary()
            || order.plan(&scene.registries, &scene.state, batches).is_ok()
        {
            return Some(batches);
        }
        count /= 2;
    }
    None
}

fn duration_label(duration: Option<TickSpan>) -> String {
    let Some(duration) = duration else {
        return "time unknown".to_owned();
    };
    let seconds = (u128::from(duration.value())
        * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK)
        * u128::from(CONTROL_TICK_DURATION.microseconds()))
    .div_ceil(1_000_000);
    if seconds >= 60 {
        format!("{}m{}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

fn craft_duration(
    scene: &Scene,
    option: ManualCraftStockpileOption,
    equipment: Option<EquipmentId>,
    batches: NonZeroU64,
) -> String {
    let duration = if let Some(id) = equipment {
        scene
            .state
            .equipment()
            .get_equipment(id)
            .and_then(|record| {
                project_manual_craft_equipment(
                    &scene.registries,
                    option.process(),
                    batches,
                    record.definition(),
                    record.condition(),
                )
                .ok()
                .map(|projection| projection.duration())
            })
    } else {
        project_manual_craft_hand_work(&scene.registries, option.process(), batches)
            .ok()
            .map(|projection| projection.duration())
    };
    let loss = deep_hearth::energy::project_player_nearby_warmth_loss_horizon(
        &scene.registries,
        &scene.state,
    );
    let warning = if loss
        .zip(duration)
        .is_some_and(|(loss, duration)| loss.value() < duration.value())
    {
        " | Fire may expire"
    } else {
        ""
    };
    format!("{}{warning}", duration_label(duration))
}

fn append_local_recipe_inputs(
    scene: &Scene,
    option: ManualCraftStockpileOption,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    inputs: &mut Vec<(Option<MaterialStackProjection>, String, u64)>,
) {
    let definition = scene
        .registries
        .crafting()
        .get_manual(option.process())
        .expect("authored recipe");
    for pile in inventory.local_containers() {
        for (i, stack) in pile.stacks().iter().enumerate() {
            if stack.commodity() != definition.input() || stack.mass() < definition.input_mass() {
                continue;
            }
            inputs.push((
                Some(stack.clone()),
                format!("#{}:{} in place", pile.stockpile().value(), i + 1),
                stack.mass().milligrams() / definition.input_mass().milligrams(),
            ));
        }
    }
}

fn recipe_rows(scene: &Scene) -> Vec<CraftRow> {
    let mut rows = paused_production_rows(scene);
    let Ok(options) = player_manual_craft_options(&scene.registries, &scene.state) else {
        return rows;
    };
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return rows;
    };
    for option in options {
        let Some(process) = scene.registries.production().get_process(option.process()) else {
            continue;
        };
        let mut inputs = recipe_inputs(scene, option, inventory.carried().stacks());
        append_local_recipe_inputs(scene, option, &inventory, &mut inputs);
        if inputs.is_empty() {
            continue;
        }
        let choices = tool_choices(scene, option);
        if choices.is_empty() {
            rows.push(CraftRow {
                label: format!("{} - needs compatible tool", process.name()),
                icon: Icon::Recipe(option.process()),
                action: None,
            });
            continue;
        }
        for (stack, input, maximum) in &inputs {
            for (equipment, tool) in &choices {
                let order = ManualOrder {
                    option,
                    stack: stack.clone(),
                    equipment: *equipment,
                    batches: NonZeroU64::MIN,
                    residue: None,
                    destination: None,
                };
                append_recipe_routes(
                    scene,
                    &inventory,
                    order,
                    *maximum,
                    (process.name(), tool, input),
                    &mut rows,
                );
            }
        }
    }
    rows
}

fn paused_production_rows(scene: &Scene) -> Vec<CraftRow> {
    use deep_hearth::production::{
        project_player_local_production_jobs, validate_player_production_resume,
    };
    project_player_local_production_jobs(&scene.state)
        .into_iter()
        .filter_map(|job| {
            let pause = job.player_pause?;
            let name = scene
                .registries
                .production()
                .get_process(job.process)?
                .name();
            let status = if scene.state.control_tick().is_simulation_boundary() {
                validate_player_production_resume(&scene.registries, &scene.state, job.job)
                    .map_or_else(|error| error.to_string(), |_| "ready".to_owned())
            } else {
                "B to settle".to_owned()
            };
            let seconds = pause
                .remaining_active_time()
                .value()
                .saturating_mul(36)
                .div_ceil(10);
            Some(CraftRow {
                label: format!(
                    "Resume #{} {name} | {}m {}s left | {status}",
                    job.job.value(),
                    seconds / 60,
                    seconds % 60
                ),
                icon: Icon::Recipe(job.process),
                action: Some(Action::ResumeProduction(job.job, pause)),
            })
        })
        .collect()
}

fn append_recipe_routes(
    scene: &Scene,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    order: ManualOrder,
    maximum: u64,
    labels: (&str, &str, &str),
    rows: &mut Vec<CraftRow>,
) {
    append_manual_route(scene, &order, maximum, labels, "", rows);
    append_product_routes(scene, inventory, &order, maximum, labels, rows);
    let definition = scene
        .registries
        .crafting()
        .get_manual(order.option.process())
        .expect("authored recipe");
    let residual = |output: &deep_hearth::crafting::ManualCraftOutput| {
        scene
            .registries
            .materials()
            .is_residual_commodity(output.commodity())
    };
    if !definition.outputs().iter().any(residual)
        || !definition.outputs().iter().any(|output| !residual(output))
    {
        return;
    }
    let pack = inventory.carried().stockpile();
    let source = order.stack.as_ref().map_or(pack, |stack| stack.stockpile());
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let destination = pile.stockpile();
        if destination == source
            || !scene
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
        let route = if destination == pack {
            " | W pack".to_owned()
        } else {
            format!(" | W#{}", destination.value())
        };
        let split = ManualOrder {
            residue: Some(destination),
            ..order.clone()
        };
        append_manual_route(scene, &split, maximum, labels, &route, rows);
    }
}

/// Direct product destinations use the same admission as in-place recipes.
fn append_product_routes(
    scene: &Scene,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    order: &ManualOrder,
    maximum: u64,
    labels: (&str, &str, &str),
    rows: &mut Vec<CraftRow>,
) {
    let pack = inventory.carried().stockpile();
    let source = order.stack.as_ref().map_or(pack, |stack| stack.stockpile());
    let definition = scene
        .registries
        .crafting()
        .get_manual(order.option.process())
        .expect("authored recipe");
    let residual = |output: &deep_hearth::crafting::ManualCraftOutput| {
        scene
            .registries
            .materials()
            .is_residual_commodity(output.commodity())
    };
    let split = definition.outputs().iter().any(residual)
        && definition.outputs().iter().any(|out| !residual(out));
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let destination = pile.stockpile();
        if destination == source
            || !scene
                .state
                .inventory()
                .get_stockpile(destination)
                .is_some_and(|p| {
                    p.storage_profile()
                        .can_store_phase(deep_hearth::material::MaterialPhase::Solid)
                })
        {
            continue;
        }
        let route = if destination == pack {
            " | to pack".to_owned()
        } else {
            format!(" | to #{}", destination.value())
        };
        let routed = ManualOrder {
            destination: Some(destination),
            ..order.clone()
        };
        append_manual_route(scene, &routed, maximum, labels, &route, rows);
        if split {
            let routed = ManualOrder {
                residue: Some(source),
                ..routed
            };
            append_manual_route(
                scene,
                &routed,
                maximum,
                labels,
                &format!("{route} | W source"),
                rows,
            );
        }
    }
}

fn append_manual_route(
    scene: &Scene,
    order: &ManualOrder,
    maximum: u64,
    (name, tool, input): (&str, &str, &str),
    route: &str,
    rows: &mut Vec<CraftRow>,
) {
    let larger = larger_recipe_batch(scene, order, maximum);
    for batches in std::iter::once(NonZeroU64::MIN).chain(larger) {
        let duration = craft_duration(scene, order.option, order.equipment, batches);
        let label = format!("{name} | x{batches} {duration} | {tool} | {input}{route}");
        rows.push(CraftRow {
            label,
            icon: Icon::Recipe(order.option.process()),
            action: Some(Action::Manual(ManualOrder {
                batches,
                ..order.clone()
            })),
        });
    }
}

fn assembly_rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        let source = pile.stockpile();
        let suffix = if source == inventory.carried().stockpile() {
            String::new()
        } else {
            format!(" from #{}", source.value())
        };
        rows.extend(assembly_rows_from(scene, source, &suffix));
    }
    rows
}

fn assembly_rows_from(scene: &Scene, source: StockpileId, suffix: &str) -> Vec<CraftRow> {
    let Ok(options) = player_equipment_assembly_options(&scene.registries, &scene.state, source)
    else {
        return Vec::new();
    };
    options
        .into_iter()
        .filter(|option| option.has_usable_materials())
        .map(|option| {
            let ready = matches!(
                option.availability(),
                PlayerEquipmentAssemblyAvailability::Ready
            );
            let status = match option.availability() {
                PlayerEquipmentAssemblyAvailability::Ready => "ready".to_owned(),
                PlayerEquipmentAssemblyAvailability::Blocked(error) => error.to_string(),
                other => format!("{other:?}"),
            };
            CraftRow {
                label: format!("{}{suffix} | {status}", option.name()),
                icon: Icon::Equipment(option.definition()),
                action: ready.then(|| Action::Assemble(option.definition(), source)),
            }
        })
        .collect()
}

fn gather(
    scene: &mut Scene,
    option: PlayerSurfaceGatheringOption,
    mass: Mass,
) -> Result<String, String> {
    validate_start_player_surface_gathering_option(&scene.registries, &scene.state, option, mass)
        .map_err(|error| error.to_string())?
        .commit(&mut scene.state)
        .map_err(|error| error.to_string())?;
    let name = scene
        .registries
        .materials()
        .commodity_name(option.commodity())
        .expect("authored commodity");
    Ok(format!(
        "Started gathering {} g {name}",
        geology_menu::grams(mass)
    ))
}

fn gathering_rows(scene: &Scene) -> Vec<CraftRow> {
    if let Some(commodity) =
        deep_hearth::surface::active_player_surface_gathering_commodity(&scene.state)
    {
        return vec![CraftRow {
            label: "Cancel gathering | leave material at source".to_owned(),
            icon: Icon::Material(commodity),
            action: Some(Action::CancelGathering(
                scene.state.player_work().revision(),
            )),
        }];
    }
    let Ok(options) = player_surface_gathering_options(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (i, option) in options.into_iter().enumerate() {
        let default = option.suggested_mass_at(&scene.state);
        let larger = larger_gather_mass(scene, option, default);
        let name = scene
            .registries
            .materials()
            .commodity_name(option.commodity())
            .unwrap_or("material");
        for mass in std::iter::once(default).chain(larger) {
            let duration = duration_label(option.duration_for_mass(mass));
            let label = format!(
                "{}: {name} | {} g | {duration}",
                i + 1,
                geology_menu::grams(mass)
            );
            rows.push(CraftRow {
                label,
                icon: Icon::Material(option.commodity()),
                action: (!mass.is_zero()).then_some(Action::Gather(option, mass)),
            });
        }
    }
    rows
}

/// The owner's maximum incorporates source and carried capacity. Smaller
/// candidates still go through the real labor/temperature admission.
fn larger_gather_mass(
    scene: &Scene,
    option: PlayerSurfaceGatheringOption,
    default: Mass,
) -> Option<Mass> {
    let mut mass = option.maximum_mass_at(&scene.state);
    while mass > default {
        if !scene.state.control_tick().is_simulation_boundary()
            || validate_start_player_surface_gathering_option(
                &scene.registries,
                &scene.state,
                option,
                mass,
            )
            .is_ok()
        {
            return Some(mass);
        }
        mass = Mass::from_milligrams(mass.milligrams() / 2);
    }
    None
}

pub fn rows(scene: &Scene, menu: Menu) -> Vec<CraftRow> {
    let mut rows = match menu {
        Menu::Recipes => recipe_rows(scene),
        Menu::Catalog => catalog_rows(scene, ""),
        Menu::Handbook => handbook_rows(scene, "", None),
        Menu::Assembly => {
            let mut rows = assembly_rows(scene);
            gear_menu::append_rows(scene, &mut rows);
            rows
        }
        Menu::Gather => gathering_rows(scene),
        Menu::Storage => storage_menu::rows(scene),
        Menu::Garden => garden_menu::rows(scene),
        Menu::Thermal => thermal_menu::rows(scene),
        Menu::Provisions => provisions_menu::rows(scene),
        Menu::Geology => return geology_rows(scene, 1),
        Menu::Power => power_menu::rows(scene),
        Menu::PoweredOre => powered_ore_menu::rows(scene),
        Menu::PoweredCraft => powered_craft_menu::rows(scene),
        Menu::Structures => structure_menu::rows(scene),
        Menu::Inventory => Vec::new(),
    };
    sight_menu::append_rows(scene, menu, &mut rows);
    rows
}

pub(crate) fn geology_rows(scene: &Scene, width: i64) -> Vec<CraftRow> {
    let mut rows = geology_menu::rows(scene, width);
    sight_menu::append_rows(scene, Menu::Geology, &mut rows);
    rows
}

pub fn catalog_rows(scene: &Scene, query: &str) -> Vec<CraftRow> {
    catalog_menu::rows(&scene.registries, query)
}

pub fn handbook_rows(
    scene: &Scene,
    query: &str,
    selected: Option<deep_hearth::material::CommodityKey>,
) -> Vec<CraftRow> {
    handbook_menu::rows(&scene.registries, query, selected)
}

pub fn handbook_selection(
    scene: &Scene,
    query: &str,
    index: usize,
) -> Option<deep_hearth::material::CommodityKey> {
    handbook_menu::matches(&scene.registries, query)
        .get(index)
        .map(|(key, _)| *key)
}

#[derive(Clone, Copy)]
pub enum ExactQuantity {
    Grams,
    Milliliters,
    TargetJoules,
    TargetKelvin,
    OrderBatchGrams,
    Batches,
}

impl ExactQuantity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Grams => "Grams",
            Self::OrderBatchGrams => "Batch grams",
            Self::Milliliters => "mL",
            Self::TargetJoules => "Target J",
            Self::TargetKelvin => "Target K",
            Self::Batches => "Batches",
        }
    }
    pub fn precision(self) -> u32 {
        match self {
            Self::TargetJoules => 9,
            Self::Batches => 0,
            _ => 3,
        }
    }
}

impl CraftRow {
    pub(super) fn meal_food(&self) -> Option<&MaterialStackProjection> {
        match &self.action {
            Some(Action::Provision(ProvisionAction::Eat(stack))) => Some(stack),
            _ => None,
        }
    }

    pub fn select_temperature(&mut self, value: u128) -> Result<String, String> {
        match &mut self.action {
            Some(Action::Thermal(action)) => action.select_temperature(value),
            _ => Err("Select a sensible heating route".to_owned()),
        }
    }

    pub fn select_order_mass(&mut self, scene: &Scene, value: u128) -> Result<String, String> {
        match &mut self.action {
            Some(Action::PoweredOreQueue(queue)) => queue.select_mass(scene, value),
            Some(Action::Thermal(action)) => action.select_order_mass(scene, value),
            _ => Err("Select a queued ore route".to_owned()),
        }
    }

    pub fn exact_quantity(&self) -> Option<ExactQuantity> {
        match &self.action {
            Some(Action::Storage(action)) if action.supports_exact_mass() => {
                Some(ExactQuantity::Grams)
            }
            Some(Action::Member(action)) if action.supports_exact_mass() => {
                Some(ExactQuantity::Grams)
            }
            Some(Action::Thermal(action)) if action.needs_temperature() => {
                Some(ExactQuantity::TargetKelvin)
            }
            Some(Action::Thermal(action)) if action.supports_exact_mass() => {
                Some(ExactQuantity::Grams)
            }
            Some(Action::Thermal(action)) if action.needs_order_mass() => {
                Some(ExactQuantity::OrderBatchGrams)
            }
            Some(Action::Thermal(action)) if action.supports_queue() => {
                Some(ExactQuantity::Batches)
            }
            Some(Action::PoweredOre(_)) => Some(ExactQuantity::Grams),
            Some(Action::PoweredOreQueue(queue)) => Some(if queue.has_mass() {
                ExactQuantity::Batches
            } else {
                ExactQuantity::OrderBatchGrams
            }),
            Some(Action::Provision(action)) => action.exact_quantity(),
            Some(Action::Gather(..) | Action::Ore(_)) => Some(ExactQuantity::Grams),
            Some(Action::Geology(action)) if action.supports_exact_mass() => {
                Some(ExactQuantity::Grams)
            }
            Some(Action::Manual(_) | Action::PoweredCraft(_) | Action::PoweredCraftQueue(_)) => {
                Some(ExactQuantity::Batches)
            }
            Some(Action::Storage(action)) if action.supports_exact_volume() => {
                Some(ExactQuantity::Milliliters)
            }
            Some(Action::Power(action)) if action.supports_target_charge() => {
                Some(ExactQuantity::TargetJoules)
            }
            _ => None,
        }
    }

    pub fn execute_exact_quantity(&self, scene: &mut Scene, value: u128) -> Result<String, String> {
        use deep_hearth::core::quantity::{Energy, Volume};
        match (&self.action, self.exact_quantity()) {
            (_, Some(ExactQuantity::Grams)) => self.execute_exact_mass(
                scene,
                Mass::from_milligrams(u64::try_from(value).map_err(|_| "Mass too large")?),
            ),
            (Some(Action::Storage(action)), Some(ExactQuantity::Milliliters)) => action
                .execute_exact_volume(
                    scene,
                    Volume::from_microliters(u64::try_from(value).map_err(|_| "Volume too large")?),
                ),
            (Some(Action::Provision(action)), Some(ExactQuantity::Milliliters)) => action
                .execute_exact_volume(
                    scene,
                    Volume::from_microliters(u64::try_from(value).map_err(|_| "Volume too large")?),
                ),
            (Some(Action::Power(action)), Some(ExactQuantity::TargetJoules)) => {
                action.execute_target_charge(scene, Energy::from_nanojoules(value))
            }
            (Some(Action::Thermal(action)), Some(ExactQuantity::Batches)) => {
                action.execute_queue(scene, value)
            }
            (Some(Action::PoweredOreQueue(queue)), Some(ExactQuantity::Batches)) => {
                queue.execute(scene, value)
            }
            (Some(Action::Manual(order)), Some(ExactQuantity::Batches)) => {
                let batches = u64::try_from(value)
                    .ok()
                    .and_then(NonZeroU64::new)
                    .ok_or("Enter a positive whole batch count")?;
                order.execute(scene, batches)
            }
            (Some(Action::PoweredCraftQueue(order)), Some(ExactQuantity::Batches)) => {
                order.execute_queue(scene, value)
            }
            (Some(Action::PoweredCraft(order)), Some(ExactQuantity::Batches)) => order
                .execute_batches(
                    scene,
                    u64::try_from(value).map_err(|_| "Batch count too large")?,
                ),
            _ => Err("Select a quantity action".to_owned()),
        }
    }

    pub fn execute_exact_mass(&self, scene: &mut Scene, mass: Mass) -> Result<String, String> {
        match &self.action {
            Some(Action::Member(action)) => action.execute_exact_mass(scene, mass),
            Some(Action::Storage(action)) => action.execute_exact_mass(scene, mass),
            Some(Action::Thermal(action)) => action.execute_exact_mass(scene, mass),
            Some(Action::PoweredOre(order)) => order.execute(scene, Some(mass)),
            Some(Action::Gather(option, _)) => gather(scene, *option, mass),
            Some(Action::Geology(action)) => action.execute_exact_mass(scene, mass),
            Some(Action::Ore(action)) => action.execute_exact_mass(scene, mass),
            Some(Action::Provision(action)) => action.execute_exact_mass(scene, mass),
            _ => Err("Select a solid quantity action".to_owned()),
        }
    }

    pub fn needs_boundary(&self) -> bool {
        match &self.action {
            Some(Action::Storage(action)) => action.needs_boundary(),
            Some(Action::Thermal(action)) => action.needs_boundary(),
            Some(Action::Power(action)) => action.needs_boundary(),
            Some(Action::Gear(action)) => action.needs_boundary(),
            Some(Action::Member(action)) => action.needs_boundary(),
            Some(
                Action::PoweredOre(_)
                | Action::PoweredCraft(_)
                | Action::PoweredOreQueue(_)
                | Action::PoweredCraftQueue(_),
            ) => true,
            Some(Action::ControlOreOrder(_, resume) | Action::ControlCraftOrder(_, resume)) => {
                *resume
            }
            Some(Action::Provision(action)) => action.needs_boundary(),
            Some(
                Action::Manual(_)
                | Action::ResumeProduction(..)
                | Action::Gather(..)
                | Action::Geology(_)
                | Action::Ore(_),
            ) => true,
            _ => false,
        }
    }

    pub fn keeps_menu_open(&self) -> bool {
        matches!(
            &self.action,
            Some(Action::Storage(action)) if action.keeps_menu_open()
        ) || matches!(&self.action, Some(Action::Shrub(_) | Action::Sapling(_)))
            || matches!(&self.action, Some(Action::Thermal(action)) if action.keeps_menu_open())
            || matches!(&self.action, Some(Action::Power(action)) if !action.needs_boundary())
            || matches!(&self.action, Some(Action::Member(action)) if !action.needs_boundary())
    }

    pub fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let action = self.action.as_ref().ok_or("Selected entry is blocked")?;
        let reg = &scene.registries;
        let state = &mut scene.state;
        match action {
            Action::Manual(order) => return order.execute(scene, order.batches),
            Action::ResumeProduction(job, pause) => {
                if state
                    .production()
                    .get_job(*job)
                    .and_then(|record| record.suspension())
                    != Some(*pause)
                {
                    return Err("Paused batch changed; refresh F".to_owned());
                }
                deep_hearth::production::resume_player_production(reg, state, *job)
                    .map_err(|error| error.to_string())?;
                return Ok(format!("Resumed batch #{}; retained inputs", job.value()));
            }
            Action::Gather(option, mass) => return gather(scene, *option, *mass),
            Action::CancelGathering(revision) => {
                if state.player_work().revision() != *revision {
                    return Err("Gathering changed; refresh H before cancelling".to_owned());
                }
                let work = deep_hearth::surface::cancel_player_surface_gathering(state)
                    .map_err(|error| error.to_string())?;
                return Ok(format!(
                    "Cancelled gathering {} g; material remains at source",
                    geology_menu::grams(work.gathered_mass())
                ));
            }
            Action::Storage(action) => return action.execute(scene),
            Action::Thermal(action) => return action.execute(scene),
            Action::Provision(action) => return action.execute(scene),
            Action::Geology(action) => return action.execute(scene),
            Action::Ore(action) => return action.execute(scene),
            Action::Power(action) => return action.execute(scene),
            Action::Gear(action) => return action.execute(scene),
            Action::PoweredOre(order) => return order.execute(scene, None),
            Action::PoweredOreQueue(_) => return Err("X enters batch grams and count".to_owned()),
            Action::ControlOreOrder(order, resume) => {
                return powered_ore_menu::control_order(scene, order, *resume);
            }
            Action::PoweredCraft(order) => return order.execute(scene),
            Action::PoweredCraftQueue(_) => return Err("X enters queued batch count".to_owned()),
            Action::ControlCraftOrder(order, resume) => {
                return powered_craft_menu::control_order(scene, order, *resume);
            }
            Action::Member(action) => return action.clone().execute(scene),
            Action::WatchCrop(..) => {
                return Err("Arm a crop watch through live controls".to_owned());
            }
            Action::PlantAnnual(stack, position) => {
                let stack = stack
                    .refreshed(reg, state)
                    .map_err(|error| error.to_string())?;
                deep_hearth::surface::plant_annual_crop(reg, state, &stack, *position)
                    .map_err(|error| error.to_string())?;
                return Ok("Planted 100 g seed; crop needs at least ten days".to_owned());
            }
            Action::RecoverAnnual(resource) => {
                deep_hearth::surface::recover_annual_seed(reg, state, *resource)
                    .map_err(|error| error.to_string())?;
                return Ok("Recovered 100 g original seed; plot cleared".to_owned());
            }
            Action::Shrub(option) => {
                validate_player_shrub_option(reg, state, *option)
                    .map_err(|e| e.to_string())?
                    .commit(reg, state)
                    .map_err(|e| e.to_string())?;
                let kind = match option.commodity.material() {
                    deep_hearth::content::MATERIAL_EDIBLE_FUNGI => "fungal colony",
                    deep_hearth::content::MATERIAL_WILD_TUBERS => "tuber patch",
                    _ => "shrub",
                };
                return Ok(format!("Transplanted living {kind}; recovery restarts"));
            }
            Action::Sapling(option) => {
                let _ = deep_hearth::world::validate_transplant_juvenile(
                    reg,
                    state,
                    option.from(),
                    option.to(),
                )
                .map_err(|error| garden_menu::tree_handling_status(&error).to_owned())?
                .commit(reg, state)
                .map_err(|error| format!("Tree transplant interrupted: {error:?}"))?;
                return Ok("Transplanted living juvenile tree".to_owned());
            }
            Action::Assemble(definition, source) => {
                let _ = validate_assemble_equipment(reg, state, *definition, *source)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(format!("Started {}", self.label))
    }
}
