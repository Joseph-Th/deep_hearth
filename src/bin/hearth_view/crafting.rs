//! Actor-local recipe and assembly menus; all starts reuse owner admission operations.

use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Mass;
use deep_hearth::crafting::{
    ManualCraftInputMode, ManualCraftStockpileOption, player_manual_craft_options,
    validate_start_player_manual_craft_from_stack, validate_start_player_manual_craft_option,
};
use deep_hearth::equipment::{
    EquipmentDefinitionId, EquipmentId, PlayerEquipmentAssemblyAvailability,
    player_equipment_assembly_options, resolve_available_equipment_provider,
    validate_assemble_equipment,
};
use deep_hearth::inventory::MaterialStackProjection;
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
use provisions_menu::ProvisionAction;
#[path = "geology_menu.rs"]
mod geology_menu;
use geology_menu::{GeologyAction, OreAction};
#[path = "power_menu.rs"]
mod power_menu;
use power_menu::PowerAction;
#[path = "powered_ore_menu.rs"]
mod powered_ore_menu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Inventory,
    Recipes,
    Assembly,
    Gather,
    Storage,
    Garden,
    Thermal,
    Provisions,
    Geology,
    Power,
    PoweredOre,
}

impl Menu {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Inventory => "CARRIED INVENTORY",
            Self::Recipes => "MANUAL CRAFTING",
            Self::Assembly => "EQUIPMENT ASSEMBLY",
            Self::Gather => "LOCAL GATHERING",
            Self::Storage => "LOCAL STORAGE",
            Self::Garden => "LOCAL GARDEN",
            Self::Thermal => "THERMAL WORKSHOP",
            Self::Provisions => "FOOD AND WATER",
            Self::Geology => "FIELD GEOLOGY AND ORE",
            Self::Power => "POWER WORKSHOP",
            Self::PoweredOre => "POWERED ORE PROCESSING",
        }
    }
}

enum Action {
    Manual {
        option: ManualCraftStockpileOption,
        stack: Option<MaterialStackProjection>,
        equipment: Option<EquipmentId>,
    },
    Assemble(EquipmentDefinitionId),
    Gather(PlayerSurfaceGatheringOption, Mass),
    Storage(StorageAction),
    Shrub(PlayerShrubOption),
    Thermal(ThermalAction),
    Provision(ProvisionAction),
    Geology(GeologyAction),
    Ore(OreAction),
    Power(PowerAction),
    PoweredOre(deep_hearth::ore_processing::PlayerPoweredOreOption),
}

pub struct CraftRow {
    pub label: String,
    pub icon: Icon,
    action: Option<Action>,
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
) -> Vec<(Option<MaterialStackProjection>, String)> {
    match option.input_mode() {
        ManualCraftInputMode::Automatic(input) if input.maximum_batches() > 0 => {
            vec![(None, format!("{} batches", input.maximum_batches()))]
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
                )
            })
            .collect(),
    }
}

fn recipe_rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(options) = player_manual_craft_options(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for option in options {
        let Some(process) = scene.registries.production().get_process(option.process()) else {
            continue;
        };
        let inputs = recipe_inputs(scene, option, inventory.carried().stacks());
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
        for (stack, input) in &inputs {
            for (equipment, tool) in &choices {
                rows.push(CraftRow {
                    label: format!("{} | {tool} | {input}", process.name()),
                    icon: Icon::Recipe(option.process()),
                    action: Some(Action::Manual {
                        option,
                        stack: stack.clone(),
                        equipment: *equipment,
                    }),
                });
            }
        }
    }
    rows
}

fn assembly_rows(scene: &Scene) -> Vec<CraftRow> {
    let Some(player) = scene.state.logistics().player() else {
        return Vec::new();
    };
    let Ok(options) = player_equipment_assembly_options(
        &scene.registries,
        &scene.state,
        player.carried_stockpile(),
    ) else {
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
                label: format!("{} | {status}", option.name()),
                icon: Icon::Equipment(option.definition()),
                action: ready.then(|| Action::Assemble(option.definition())),
            }
        })
        .collect()
}

fn gathering_rows(scene: &Scene) -> Vec<CraftRow> {
    let Ok(options) = player_surface_gathering_options(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    options
        .into_iter()
        .enumerate()
        .map(|(i, option)| {
            let mass = option.suggested_mass_at(&scene.state);
            let name = scene
                .registries
                .materials()
                .commodity_name(option.commodity())
                .unwrap_or("material");
            let label = format!(
                "{}: {name} | {:.0} g | {} s",
                i + 1,
                mass.milligrams() as f64 / 1000.0,
                option
                    .duration_for_mass(mass)
                    .map_or(0.0, |d| d.value() as f64 * 3.6)
            );
            CraftRow {
                label,
                icon: Icon::Material(option.commodity()),
                action: (!mass.is_zero()).then_some(Action::Gather(option, mass)),
            }
        })
        .collect()
}

pub fn rows(scene: &Scene, menu: Menu) -> Vec<CraftRow> {
    match menu {
        Menu::Recipes => recipe_rows(scene),
        Menu::Assembly => assembly_rows(scene),
        Menu::Gather => gathering_rows(scene),
        Menu::Storage => storage_menu::rows(scene),
        Menu::Garden => garden_menu::rows(scene),
        Menu::Thermal => thermal_menu::rows(scene),
        Menu::Provisions => provisions_menu::rows(scene),
        Menu::Geology => geology_menu::rows(scene),
        Menu::Power => power_menu::rows(scene),
        Menu::PoweredOre => powered_ore_menu::rows(scene),
        Menu::Inventory => Vec::new(),
    }
}

impl CraftRow {
    pub fn needs_boundary(&self) -> bool {
        match &self.action {
            Some(Action::Storage(action)) => action.needs_boundary(),
            Some(Action::Thermal(action)) => action.needs_boundary(),
            Some(Action::Power(action)) => action.needs_boundary(),
            Some(Action::PoweredOre(_)) => true,
            Some(
                Action::Manual { .. }
                | Action::Gather(..)
                | Action::Provision(_)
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
        ) || matches!(&self.action, Some(Action::Shrub(_)))
            || matches!(&self.action, Some(Action::Thermal(action)) if action.keeps_menu_open())
            || matches!(&self.action, Some(Action::Power(action)) if !action.needs_boundary())
    }

    pub fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let action = self.action.as_ref().ok_or("Selected entry is blocked")?;
        let reg = &scene.registries;
        let state = &mut scene.state;
        match action {
            Action::Manual {
                option,
                stack,
                equipment,
            } => {
                let batches = NonZeroU64::MIN;
                let plan = if let Some(stack) = stack {
                    validate_start_player_manual_craft_from_stack(
                        reg,
                        state,
                        option.process(),
                        batches,
                        stack,
                        *equipment,
                    )
                } else {
                    validate_start_player_manual_craft_option(
                        reg, state, *option, batches, *equipment,
                    )
                }
                .map_err(|e| e.to_string())?;
                let _ = plan.commit(state).map_err(|e| e.to_string())?;
            }
            Action::Gather(option, mass) => {
                let _ = validate_start_player_surface_gathering_option(reg, state, *option, *mass)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
            }
            Action::Storage(action) => return action.execute(scene),
            Action::Thermal(action) => return action.execute(scene),
            Action::Provision(action) => return action.execute(scene),
            Action::Geology(action) => return action.execute(scene),
            Action::Ore(action) => return action.execute(scene),
            Action::Power(action) => return action.execute(scene),
            Action::PoweredOre(option) => return powered_ore_menu::execute(scene, option),
            Action::Shrub(option) => {
                validate_player_shrub_option(reg, state, *option)
                    .map_err(|e| e.to_string())?
                    .commit(reg, state)
                    .map_err(|e| e.to_string())?;
                return Ok("Transplanted living shrub; recovery restarts".to_owned());
            }
            Action::Assemble(definition) => {
                let carried = state
                    .logistics()
                    .player()
                    .ok_or("No admitted player")?
                    .carried_stockpile();
                let _ = validate_assemble_equipment(reg, state, *definition, carried)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(format!("Started {}", self.label))
    }
}
