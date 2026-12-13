//! Read-only field and camp sightings for local action menus.

use crate::crafting::{CraftRow, Menu};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{
    FORM_FIRED_CROCK, FORM_LOG, FORM_LUMP, FORM_RAIN_BASIN_BODY, FORM_STONE_CROCK_BODY,
    FORM_TRAVEL_CROCK_BODY, MATERIAL_CLAY, MATERIAL_STONE, MATERIAL_WOOD,
};
use deep_hearth::energy::EnergyCarrier;
use deep_hearth::material::CommodityKey;
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::surface::{AdjacentSurfaceResource, available_visible_surface_landmarks};
use deep_hearth::world::{
    PlacedAssetKind, available_placed_assets, available_visible_campfires,
    available_visible_dry_spring_basins, available_visible_generated_trees,
    available_visible_generated_water, available_visible_water_landmarks,
};

fn bearing(from: VoxelCoord, to: VoxelCoord) -> String {
    let axes = [
        (from.x(), to.x(), "E", "W"),
        (from.z(), to.z(), "S", "N"),
        (from.y(), to.y(), "up", "down"),
    ];
    let parts = axes
        .into_iter()
        .filter(|(a, b, _, _)| a != b)
        .map(|(a, b, positive, negative)| {
            format!(
                "{} {}",
                a.abs_diff(b),
                if b > a { positive } else { negative }
            )
        })
        .collect::<Vec<_>>();
    if parts.is_empty() {
        "here".to_owned()
    } else {
        parts.join(", ")
    }
}

fn distance(from: VoxelCoord, to: VoxelCoord) -> u128 {
    u128::from(from.x().abs_diff(to.x()))
        + u128::from(from.y().abs_diff(to.y()))
        + u128::from(from.z().abs_diff(to.z()))
}

fn resource_rows(scene: &Scene, from: VoxelCoord, provisions: bool, rows: &mut Vec<CraftRow>) {
    let (reg, state) = (&scene.registries, &scene.state);
    let nearby = AdjacentSurfaceResource::visible_in_generated_world(reg, state)
        .map(|source| (source.position(), source.commodity()));
    let distant = available_visible_surface_landmarks(reg, state)
        .into_iter()
        .map(|source| (source.position(), source.commodity()));
    let mut sightings = nearby
        .chain(distant)
        .filter(|(position, commodity)| {
            if provisions {
                reg.survival().get_food(*commodity).is_some()
            } else {
                *position != from
            }
        })
        .collect::<Vec<_>>();
    sightings.sort_unstable_by_key(|(position, commodity)| {
        (distance(from, *position), *position, *commodity)
    });
    sightings.dedup();
    for (position, commodity) in sightings {
        let name = reg
            .materials()
            .commodity_name(commodity)
            .unwrap_or("material");
        rows.push(CraftRow {
            label: format!(
                "Sight: {name} | {} | {}",
                bearing(from, position),
                if position == from {
                    "inspect H here"
                } else {
                    "approach; inspect H"
                }
            ),
            icon: Icon::Material(commodity),
            action: None,
        });
    }
}

fn water_rows(scene: &Scene, from: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let (reg, state) = (&scene.registries, &scene.state);
    let mut sightings = available_visible_generated_water(reg, state)
        .into_iter()
        .chain(available_visible_water_landmarks(reg, state))
        .map(|source| (source.position(), false))
        .chain(
            available_visible_dry_spring_basins(reg, state)
                .into_iter()
                .map(|position| (position, true)),
        )
        .filter(|(position, _)| *position != from)
        .collect::<Vec<_>>();
    sightings.sort_unstable_by_key(|(position, dry)| (distance(from, *position), *position, *dry));
    sightings.dedup();
    for (position, dry) in sightings {
        let label = if dry {
            format!(
                "Sight: dry basin | {} | no water; approach, inspect T",
                bearing(from, position)
            )
        } else {
            format!(
                "Sight: water | {} | approach to inspect",
                bearing(from, position)
            )
        };
        rows.push(CraftRow {
            label,
            icon: Icon::Material(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK)),
            action: None,
        });
    }
}

fn tree_rows(scene: &Scene, from: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let mut trees = available_visible_generated_trees(&scene.registries, &scene.state)
        .filter(|tree| !tree.is_juvenile())
        .collect::<Vec<_>>();
    trees.sort_by_key(|tree| distance(from, tree.root()));
    for tree in trees {
        rows.push(CraftRow {
            label: format!(
                "Sight: {} tree | {} | G: adze; aim at trunk",
                tree.species().name(),
                bearing(from, tree.root())
            ),
            icon: Icon::Material(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
            action: None,
        });
    }
}

fn campfire_rows(scene: &Scene, from: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let mut fires = available_visible_campfires(&scene.registries, &scene.state);
    fires.sort_by_key(|fire| distance(from, fire.position));
    for fire in fires {
        let Some(definition) = scene.registries.energy().get_store(fire.definition) else {
            continue;
        };
        rows.push(CraftRow {
            label: format!(
                "Sight: {} | {} | {}; approach, inspect K",
                definition.name(),
                bearing(from, fire.position),
                if fire.burning { "lit" } else { "extinguished" }
            ),
            icon: Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_LUMP)),
            action: None,
        });
    }
}

fn asset_rows(scene: &Scene, menu: Menu, from: VoxelCoord, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    let mut assets = available_placed_assets(reg, &scene.state);
    assets.sort_by_key(|asset| distance(from, asset.position));
    for asset in assets.into_iter().filter(|asset| asset.position != from) {
        let (name, icon) = match asset.kind {
            PlacedAssetKind::Equipment(id) if menu == Menu::Assembly => {
                let Some(definition) = reg.equipment().get_equipment(id) else {
                    continue;
                };
                (definition.name(), Icon::Equipment(id))
            }
            PlacedAssetKind::Storage(id) if menu == Menu::Storage => {
                let Some(definition) = reg.storage().get(id) else {
                    continue;
                };
                (
                    definition.name(),
                    Icon::Material(definition.assembly_profile().inputs()[0].commodity()),
                )
            }
            PlacedAssetKind::OpenGround if menu == Menu::Storage => (
                "open ground stockpile",
                Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_LUMP)),
            ),
            PlacedAssetKind::WaterJar if menu == Menu::Storage => (
                "ceramic water jar",
                Icon::Material(CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK)),
            ),
            PlacedAssetKind::RainBasin if menu == Menu::Storage => (
                "stationary stone rain basin",
                Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY)),
            ),
            PlacedAssetKind::StoneWaterBank if menu == Menu::Storage => (
                "stationary stone water bank",
                Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY)),
            ),
            PlacedAssetKind::TravelWaterJar if menu == Menu::Storage => (
                "stone travel water jar",
                Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY)),
            ),
            PlacedAssetKind::StoneWaterJar if menu == Menu::Storage => (
                "stone water jar",
                Icon::Material(CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY)),
            ),
            PlacedAssetKind::EnergyStore(id) if matches!(menu, Menu::Thermal | Menu::Power) => {
                let Some(definition) = reg.energy().get_store(id) else {
                    continue;
                };
                if (definition.carrier() == EnergyCarrier::Thermal) != (menu == Menu::Thermal) {
                    continue;
                }
                let Some(input) = definition
                    .assembly_profile()
                    .and_then(|profile| profile.inputs().first())
                else {
                    continue;
                };
                (definition.name(), Icon::Material(input.commodity()))
            }
            _ => continue,
        };
        rows.push(CraftRow {
            label: format!(
                "Sight: {name} | {} | approach to inspect",
                bearing(from, asset.position)
            ),
            icon,
            action: None,
        });
    }
}

pub(super) fn append_rows(scene: &Scene, menu: Menu, rows: &mut Vec<CraftRow>) {
    let Some(from) = scene
        .state
        .logistics()
        .player()
        .map(|player| player.position())
    else {
        return;
    };
    match menu {
        Menu::Gather => {
            resource_rows(scene, from, false, rows);
            tree_rows(scene, from, rows);
        }
        Menu::Provisions => {
            water_rows(scene, from, rows);
            resource_rows(scene, from, true, rows);
            campfire_rows(scene, from, rows);
        }
        Menu::Thermal => {
            asset_rows(scene, menu, from, rows);
            campfire_rows(scene, from, rows);
        }
        Menu::Assembly | Menu::Storage | Menu::Power => asset_rows(scene, menu, from, rows),
        _ => {}
    }
}
