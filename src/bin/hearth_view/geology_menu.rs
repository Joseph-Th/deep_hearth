//! Acquired evidence and exact-local extraction, without displaying hidden deposits.

use super::{Action, CraftRow, duration_label};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{FORM_ORE, MATERIAL_COPPER};
use deep_hearth::core::quantity::Mass;
use deep_hearth::equipment::EquipmentId;
use deep_hearth::geology::{
    FieldProspectingRequest, GeologicalEvidenceConsistency, build_geological_knowledge_map,
    player_prospecting_options, validate_start_field_prospecting, visible_weathered_copper_sites,
};
use deep_hearth::inventory::StockpileId;
use deep_hearth::material::{CommodityKey, MaterialId};
use deep_hearth::mining::{
    MiningMethodId, MiningTargetRequest, MiningTargetResolution, PlayerMiningChoice,
    player_mining_choices, player_mining_choices_to, resolve_mining_target, validate_start_mining,
};
use deep_hearth::spatial::{VoxelBounds, VoxelCoord};

#[path = "ore_menu.rs"]
mod ore_menu;
pub(super) use ore_menu::OreAction;

pub(super) enum GeologyAction {
    Survey(FieldProspectingRequest),
    Mine {
        target: MiningTargetResolution,
        method: MiningMethodId,
        destination: StockpileId,
        tool: EquipmentId,
        mass: Mass,
    },
}

impl GeologyAction {
    pub(super) fn supports_exact_mass(&self) -> bool {
        matches!(self, Self::Mine { .. })
    }

    pub(super) fn execute_exact_mass(
        &self,
        scene: &mut Scene,
        mass: Mass,
    ) -> Result<String, String> {
        let Self::Mine {
            target,
            method,
            destination,
            tool,
            ..
        } = self
        else {
            return Err("Select an extraction row".to_owned());
        };
        Self::Mine {
            target: *target,
            method: *method,
            destination: *destination,
            tool: *tool,
            mass,
        }
        .execute(scene)
    }

    pub(super) fn execute(&self, scene: &mut Scene) -> Result<String, String> {
        let reg = &scene.registries;
        let state = &mut scene.state;
        match self {
            Self::Survey(request) => {
                validate_start_field_prospecting(reg, state, *request)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok("Started field survey; inspect M after work completes".to_owned())
            }
            Self::Mine {
                target,
                method,
                destination,
                tool,
                mass,
            } => {
                validate_start_mining(reg, state, *method, *target, *destination, *tool, *mass)
                    .map_err(|e| e.to_string())?
                    .commit(state)
                    .map_err(|e| e.to_string())?;
                Ok(format!("Started extraction up to {} g", grams(*mass)))
            }
        }
    }
}

pub(super) fn grams(mass: Mass) -> String {
    let mg = mass.milligrams();
    if mg % 1000 == 0 {
        format!("{}", mg / 1000)
    } else {
        format!("{}.{:03}", mg / 1000, mg % 1000)
    }
}
fn material_name(scene: &Scene, material: MaterialId) -> &str {
    scene
        .registries
        .materials()
        .get_material(material)
        .map_or("unknown material", |d| d.name())
}
fn icon(material: MaterialId) -> Icon {
    Icon::Material(CommodityKey::new(material, FORM_ORE))
}

fn local_region(scene: &Scene, width: i64) -> Option<VoxelBounds> {
    if scene.state.survival().player()?.vitality() == deep_hearth::survival::Vitality::ZERO {
        return None;
    }
    let p = scene.state.logistics().player()?.position();
    VoxelBounds::new(
        p,
        VoxelCoord::new(
            p.x().checked_add(width)?,
            p.y().checked_add(1)?,
            p.z().checked_add(width)?,
        ),
    )
    .ok()
}

fn survey_row(
    scene: &Scene,
    material: MaterialId,
    request: FieldProspectingRequest,
    label: String,
) -> CraftRow {
    let admission = validate_start_field_prospecting(&scene.registries, &scene.state, request);
    let status = admission
        .as_ref()
        .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
    CraftRow {
        label: format!("{label} | {status}"),
        icon: icon(material),
        action: admission
            .ok()
            .map(|_| Action::Geology(GeologyAction::Survey(request))),
    }
}

fn survey_rows(scene: &Scene, region: VoxelBounds, material: MaterialId, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let Ok(methods) = player_prospecting_options(reg, state, region) else {
        return;
    };
    let name = material_name(scene, material);
    for option in methods {
        let mut label = format!(
            "Survey {name} {} {:?} +/-{}% {}",
            option.method().value(),
            option.evidence(),
            f64::from(option.abundance_uncertainty_ppm()) / 10_000.0,
            duration_label(Some(option.duration()))
        );
        label.push_str(match option.spatial_resolution() {
            deep_hearth::labor::ProspectingSpatialResolution::PerVoxel => " | per cell",
            deep_hearth::labor::ProspectingSpatialResolution::AggregateRegion => " | aggregate",
        });
        if let Some(mass) = option.resource_mass_resolution() {
            label.push_str(&format!(" | mass step {}g", grams(mass)));
        }
        if let Some(hardness) = option.excavation_hardness_resolution() {
            label.push_str(&format!(
                " | hardness step {}MPa",
                hardness.pascals() as f64 / 1_000_000.0
            ));
        }
        if !option.requires_equipment() {
            rows.push(survey_row(
                scene,
                material,
                FieldProspectingRequest::new(option.method(), region, material),
                label,
            ));
            continue;
        }
        if option.instruments().is_empty() {
            let accepted = option
                .accepted_instrument_definitions()
                .iter()
                .filter_map(|id| reg.equipment().get_equipment(*id))
                .map(|d| d.name())
                .collect::<Vec<_>>()
                .join(" / ");
            rows.push(CraftRow {
                label: format!("{label} | need {accepted}"),
                icon: icon(material),
                action: None,
            });
        }
        for instrument in option.instruments() {
            let id = instrument.equipment();
            let tool = reg
                .equipment()
                .get_equipment(instrument.definition())
                .expect("observed instrument")
                .name();
            rows.push(survey_row(
                scene,
                material,
                FieldProspectingRequest::new_with_equipment(option.method(), region, material, id),
                format!("{label} E{} {tool}", id.value()),
            ));
        }
    }
}

fn mining_rows(scene: &Scene, region: VoxelBounds, material: MaterialId, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let state = &scene.state;
    let name = material_name(scene, material);
    let target = match resolve_mining_target(state, MiningTargetRequest::new(region, material)) {
        Ok(target) => target,
        Err(_) => {
            rows.push(CraftRow {
                label: format!("Mine {name} | needs sufficient local survey evidence"),
                icon: icon(material),
                action: None,
            });
            return;
        }
    };
    let Some(player) = state.logistics().player() else {
        return;
    };
    let destination = player.carried_stockpile();
    let choices = player_mining_choices(reg, state, target);
    if choices.is_empty() {
        rows.push(CraftRow {
            label: format!("Mine {name} | need usable carried pick (G gear / E take)"),
            icon: icon(material),
            action: None,
        });
    }
    append_mining_rows(scene, target, destination, choices, "", rows);
    if let Ok(inventory) = deep_hearth::logistics::project_player_inventory(reg, state) {
        for pile in inventory.local_containers() {
            let source = pile.stockpile();
            let choices = player_mining_choices_to(reg, state, target, source);
            append_mining_rows(
                scene,
                target,
                source,
                choices,
                &format!(" >#{}", source.value()),
                rows,
            );
        }
    }
}

fn append_mining_rows(
    scene: &Scene,
    target: MiningTargetResolution,
    destination: StockpileId,
    choices: Vec<PlayerMiningChoice>,
    suffix: &str,
    rows: &mut Vec<CraftRow>,
) {
    let reg = &scene.registries;
    let state = &scene.state;
    let name = material_name(scene, target.material());
    for choice in choices {
        let gear = state
            .equipment()
            .get_equipment(choice.tool)
            .expect("observed tool");
        let tool_name = reg
            .equipment()
            .get_equipment(gear.definition())
            .expect("local gear")
            .name();
        let status = choice
            .admission
            .as_ref()
            .map_or_else(|e| e.to_string(), |_| "ready".to_owned());
        rows.push(CraftRow {
            label: format!(
                "Mine {name} {}g E{} {tool_name}{suffix} | {} | {status}",
                grams(choice.mass),
                choice.tool.value(),
                duration_label(choice.duration)
            ),
            icon: Icon::Equipment(gear.definition()),
            action: choice.admission.ok().map(|_| {
                Action::Geology(GeologyAction::Mine {
                    target,
                    method: choice.method,
                    destination,
                    tool: choice.tool,
                    mass: choice.mass,
                })
            }),
        });
    }
}

fn field_rows(
    scene: &Scene,
    region: VoxelBounds,
    survey_region: VoxelBounds,
    rows: &mut Vec<CraftRow>,
    surveys: &mut Vec<CraftRow>,
) {
    let knowledge = scene.state.geological_knowledge();
    let map = build_geological_knowledge_map(knowledge, region);
    let area_map =
        (survey_region != region).then(|| build_geological_knowledge_map(knowledge, survey_region));
    let mut survey_materials = area_map
        .as_ref()
        .unwrap_or(&map)
        .assessments()
        .iter()
        .map(|a| a.material())
        .collect::<Vec<_>>();
    let mut materials = map
        .assessments()
        .iter()
        .map(|a| a.material())
        .collect::<Vec<_>>();
    let sites = visible_weathered_copper_sites(&scene.registries, &scene.state);
    let here = region.min();
    for site in sites {
        let label = if site == here {
            "Copper-stained rock here".to_owned()
        } else {
            format!(
                "Copper stain: E{:+} S{:+} Y{:+}",
                site.x() - here.x(),
                site.z() - here.z(),
                site.y() - here.y()
            )
        };
        rows.push(CraftRow {
            label,
            icon: icon(MATERIAL_COPPER),
            action: None,
        });
        if site == here {
            materials.push(MATERIAL_COPPER);
        }
        if survey_region.has_voxel(site) {
            survey_materials.push(MATERIAL_COPPER);
        }
    }
    append_evidence_rows(scene, &map, "Sampled", rows);
    if let Some(area) = &area_map {
        append_evidence_rows(scene, area, "Area evidence", rows);
    }
    materials.sort_unstable();
    materials.dedup();
    for material in materials {
        mining_rows(scene, region, material, rows);
    }
    survey_materials.sort_unstable();
    survey_materials.dedup();
    for material in survey_materials {
        survey_rows(scene, survey_region, material, surveys);
    }
}

fn append_evidence_rows(
    scene: &Scene,
    map: &deep_hearth::geology::GeologicalKnowledgeMap,
    prefix: &str,
    rows: &mut Vec<CraftRow>,
) {
    for assessment in map.assessments() {
        let material = assessment.material();
        let evidence = match assessment.consistency() {
            GeologicalEvidenceConsistency::Compatible {
                lower_ppm,
                upper_ppm,
            } => format!(
                "grade {:.2}-{:.2}%",
                f64::from(lower_ppm) / 10_000.0,
                f64::from(upper_ppm) / 10_000.0
            ),
            other => format!("{other:?}"),
        };
        let hardness = assessment.excavation_hardness().map_or(String::new(), |h| {
            format!(
                " | {}-{}MPa",
                h.lower().pascals() / 1_000_000,
                h.upper().pascals() / 1_000_000
            )
        });
        let mass = assessment.resource_mass().map_or(String::new(), |m| {
            format!(" | surveyed {}-{}g", grams(m.lower()), grams(m.upper()))
        });
        rows.push(CraftRow {
            label: format!(
                "{prefix} {} | {evidence}{hardness}{mass}",
                material_name(scene, material)
            ),
            icon: icon(material),
            action: None,
        });
    }
}

// Solid ore is visible terrain, not a surveyed deposit or a remote mining action.
fn solid_mineral_rows(scene: &Scene, here: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let mut faces =
        deep_hearth::world::available_visible_mineral_faces(&scene.registries, &scene.state);
    faces.sort_by_key(|(site, _)| {
        site.x().abs_diff(here.x()) + site.y().abs_diff(here.y()) + site.z().abs_diff(here.z())
    });
    for (site, commodity) in faces {
        let name = scene
            .registries
            .materials()
            .commodity_name(commodity)
            .unwrap_or("mineral");
        rows.push(CraftRow {
            label: format!(
                "Visible {name}: E{:+} S{:+} Y{:+} | equip pick, aim + LMB",
                site.x() - here.x(),
                site.z() - here.z(),
                site.y() - here.y()
            ),
            icon: Icon::Material(commodity),
            action: None,
        });
    }
}

pub(super) fn rows(scene: &Scene, width: i64) -> Vec<CraftRow> {
    let mut rows = Vec::new();
    if let (Some(region), Some(survey_region)) =
        (local_region(scene, 1), local_region(scene, width))
    {
        rows.push(CraftRow {
            label: format!("Survey area {width}x{width} east/south | left/right; mining local"),
            icon: icon(MATERIAL_COPPER),
            action: None,
        });
        if let Some(province) = deep_hearth::world::assess_player_geological_context(
            scene.registries.world(),
            &scene.state,
        ) {
            rows.push(CraftRow {
                label: format!(
                    "Regional geology: {} | {}",
                    province.name(),
                    province.surface_description()
                ),
                icon: icon(MATERIAL_COPPER),
                action: None,
            });
        }
        let mut surveys = Vec::new();
        field_rows(scene, region, survey_region, &mut rows, &mut surveys);
        solid_mineral_rows(scene, region.min(), &mut rows);
        ore_menu::rows(scene, &mut rows);
        rows.extend(surveys);
    }
    rows
}
