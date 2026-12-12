//! Exact accessible-stack manual ore work through the existing production owners.

use super::{Action, CraftRow, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Mass;
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::inventory::MaterialStackProjection;
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::ore_processing::{
    ManualOreProcessProfile, ValidatedManualComminutionStart,
    ValidatedManualConstituentSeparationStart, resolve_manual_comminution_from_stack,
    resolve_manual_constituent_separation_from_stack, validate_start_manual_comminution,
    validate_start_manual_constituent_separation,
};
use deep_hearth::production::ProcessId;

#[derive(Clone)]
pub(in crate::crafting) struct OreAction {
    process: ProcessId,
    stack: MaterialStackProjection,
    mass: Mass,
    tool: Option<EquipmentId>,
}

enum OrePlan {
    Break(ValidatedManualComminutionStart),
    Sort(ValidatedManualConstituentSeparationStart),
}

impl OreAction {
    pub(in crate::crafting) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        Self {
            mass,
            ..self.clone()
        }
        .execute(scene)
    }

    fn validate(&self, scene: &Scene) -> Result<(OrePlan, String), String> {
        let reg = &scene.registries;
        let state = &scene.state;
        let source = self.stack.stockpile();
        if reg
            .ore_processing()
            .get_manual_comminution(self.process)
            .is_some()
        {
            let resolved = resolve_manual_comminution_from_stack(
                reg,
                state,
                self.process,
                &self.stack,
                self.mass,
                self.tool,
            )
            .map_err(|e| e.to_string())?;
            let plan = validate_start_manual_comminution(reg, state, &resolved, source, source)
                .map_err(|e| e.to_string())?;
            Ok((OrePlan::Break(plan), "ready".to_owned()))
        } else {
            let resolved = resolve_manual_constituent_separation_from_stack(
                reg,
                state,
                self.process,
                &self.stack,
                self.mass,
                self.tool,
            )
            .map_err(|e| e.to_string())?;
            let plan = validate_start_manual_constituent_separation(
                reg, state, &resolved, source, source, source,
            )
            .map_err(|e| e.to_string())?;
            Ok((
                OrePlan::Sort(plan),
                format!(
                    "{}g + {}g residue | ready",
                    grams(resolved.target_mass()),
                    grams(resolved.residue_mass())
                ),
            ))
        }
    }

    pub(in crate::crafting) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let (plan, _) = self.validate(scene)?;
        match plan {
            OrePlan::Break(plan) => plan.commit(&mut scene.state).map_err(|e| e.to_string())?,
            OrePlan::Sort(plan) => plan.commit(&mut scene.state).map_err(|e| e.to_string())?,
        };
        let name = scene
            .registries
            .production()
            .get_process(self.process)
            .expect("authored ore process")
            .name();
        Ok(format!("Started {name}: {} g", grams(self.mass)))
    }
}

fn tools(scene: &Scene, profile: ManualOreProcessProfile) -> Vec<(Option<EquipmentId>, String)> {
    let mut choices = vec![(None, "by hand".to_owned())];
    let Some(equipment) = profile.equipment_profile() else {
        return choices;
    };
    for gear in scene.state.available_local_equipment() {
        let Ok(provider) =
            resolve_available_equipment_provider(&scene.registries, &scene.state, gear.id())
        else {
            continue;
        };
        if !matches!(provider.get_capability(equipment.mass_flow_capability()),Some(CapabilityValue::MassFlow(flow)) if flow.milligrams_per_second()>0)
        {
            continue;
        }
        let name = scene
            .registries
            .equipment()
            .get_equipment(gear.definition())
            .expect("local gear")
            .name();
        choices.push((Some(gear.id()), format!("E{} {name}", gear.id().value())));
    }
    choices
}

struct Recipe {
    process: ProcessId,
    maximum: Mass,
    profile: ManualOreProcessProfile,
}

fn append_choices(
    scene: &Scene,
    stack: &MaterialStackProjection,
    source_label: &str,
    recipe: Recipe,
    rows: &mut Vec<CraftRow>,
) {
    let mass = stack.mass().min(recipe.maximum);
    let reg = &scene.registries;
    let name = if let Some(sort) = reg
        .ore_processing()
        .get_manual_constituent_separation(recipe.process)
    {
        format!(
            "sort {}",
            reg.materials()
                .get_material(sort.target_material())
                .expect("authored target")
                .name()
        )
    } else {
        reg.production()
            .get_process(recipe.process)
            .expect("authored ore process")
            .name()
            .trim_start_matches("hand ")
            .to_owned()
    };
    for (tool, tool_name) in tools(scene, recipe.profile) {
        let request = OreAction {
            process: recipe.process,
            stack: stack.clone(),
            mass,
            tool,
        };
        let result = request.validate(scene);
        let status = result
            .as_ref()
            .map_or_else(|e| e.clone(), |(_, label)| label.clone());
        rows.push(CraftRow {
            label: format!(
                "Dress {source_label} {}g {name} {tool_name} | {status}",
                grams(mass)
            ),
            icon: Icon::Material(stack.commodity()),
            action: result.ok().map(|_| Action::Ore(request)),
        });
    }
}

pub(super) fn rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let Ok(inventory) = project_player_inventory(&scene.registries, &scene.state) else {
        return;
    };
    let pack = inventory.carried().stockpile();
    for pile in std::iter::once(inventory.carried()).chain(inventory.local_containers()) {
        for (i, stack) in pile.stacks().iter().enumerate() {
            let label = if pile.stockpile() == pack {
                format!("P{}", i + 1)
            } else {
                format!("#{}:{}", pile.stockpile().value(), i + 1)
            };
            append_stack_rows(scene, stack, &label, rows);
        }
    }
}

fn append_stack_rows(
    scene: &Scene,
    stack: &MaterialStackProjection,
    source_label: &str,
    rows: &mut Vec<CraftRow>,
) {
    let ore = scene.registries.ore_processing();
    for recipe in ore.manual_comminution_definitions().filter(|d| {
        d.input_form() == stack.commodity().form()
            && scene
                .registries
                .materials()
                .has_commodity(deep_hearth::material::CommodityKey::new(
                    stack.commodity().material(),
                    d.output_form(),
                ))
    }) {
        append_choices(
            scene,
            stack,
            source_label,
            Recipe {
                process: recipe.process(),
                maximum: recipe.max_batch_mass(),
                profile: recipe.operating_profile(),
            },
            rows,
        );
    }
    for recipe in ore.manual_constituent_separation_definitions().filter(|d| {
        d.input_form() == stack.commodity().form()
            && stack.composition().parts_per_million(d.target_material()) > 0
    }) {
        append_choices(
            scene,
            stack,
            source_label,
            Recipe {
                process: recipe.process(),
                maximum: recipe.max_batch_mass(),
                profile: recipe.operating_profile(),
            },
            rows,
        );
    }
}
