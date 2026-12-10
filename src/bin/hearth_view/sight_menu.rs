//! Read-only field sightings for gathering and provision menus.

use crate::crafting::{CraftRow, Menu};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::content::{FORM_FIRED_CROCK, MATERIAL_CLAY};
use deep_hearth::material::CommodityKey;
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::surface::{AdjacentSurfaceResource, available_visible_surface_landmarks};
use deep_hearth::world::{
    available_visible_dry_spring_basins, available_visible_generated_water,
    available_visible_water_landmarks,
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

pub(super) fn append_rows(scene: &Scene, menu: Menu, rows: &mut Vec<CraftRow>) {
    if !matches!(menu, Menu::Gather | Menu::Provisions) {
        return;
    }
    let Some(from) = scene
        .state
        .logistics()
        .player()
        .map(|player| player.position())
    else {
        return;
    };
    let provisions = menu == Menu::Provisions;
    if provisions {
        water_rows(scene, from, rows);
    }
    resource_rows(scene, from, provisions, rows);
}
