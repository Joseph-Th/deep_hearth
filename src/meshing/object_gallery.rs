//! Review pages for non-equipment models; samples never spawn simulation objects.

use super::commodities::commodity;
use super::infrastructure::{energy, storage, vessel};
use super::model::{Model, P, Paint};
use super::model_scene::ModelGallery;
use super::vertex::SectionMesh;
use super::world_objects::structural_sample;
use crate::content::ENERGY_STONE_RING_CAMPFIRE;
use crate::core::quantity::Mass;
use crate::registry::Registries;
use crate::texture::BakedTextureArray;

pub(super) const PAGE_SIZE: usize = 8;
pub(super) const MATERIAL_PAGE_SIZE: usize = 12;

fn pedestal_anchor(i: usize, columns: usize, spacing: f32, depth: f32) -> P {
    let row = i / columns;
    [
        (columns as f32 * 0.5 - 0.5 - (i % columns) as f32) * spacing,
        0.16 + row as f32 * 0.44,
        row as f32 * depth,
    ]
}

pub(super) fn fire_sample(registries: &Registries, kind: ModelGallery) -> Option<P> {
    let ModelGallery::Energy(page) = kind else {
        return None;
    };
    registries
        .energy()
        .definitions()
        .skip(usize::from(page) * PAGE_SIZE)
        .take(PAGE_SIZE)
        .position(|d| d.id() == ENERGY_STONE_RING_CAMPFIRE)
        .map(|i| pedestal_anchor(i, 4, 1.8, 2.0))
}

fn pedestal(
    stage: &mut Model,
    paint: Paint,
    i: usize,
    columns: usize,
    spacing: f32,
    depth: f32,
) -> P {
    let [x, height, z] = pedestal_anchor(i, columns, spacing, depth);
    stage.box_part(
        [x, height * 0.5, z],
        [spacing * 0.48, height * 0.5, depth * 0.47],
        paint,
    );
    [x, height, z]
}

pub(super) fn gallery(
    registries: &Registries,
    textures: &BakedTextureArray,
    kind: ModelGallery,
    stage: &mut Model,
    plinth: Paint,
) -> Vec<SectionMesh> {
    let mut result = Vec::new();
    match kind {
        ModelGallery::Storage(page) => {
            for (i, definition) in registries
                .storage()
                .definitions()
                .skip(usize::from(page) * PAGE_SIZE)
                .take(PAGE_SIZE)
                .enumerate()
            {
                let at = pedestal(stage, plinth, i, 4, 1.7, 1.65);
                if let Some(mesh) = storage(textures, definition.id(), at, 0.36, 1.0) {
                    result.push(mesh);
                }
            }
        }
        ModelGallery::Energy(page) => {
            for (i, definition) in registries
                .energy()
                .definitions()
                .skip(usize::from(page) * PAGE_SIZE)
                .take(PAGE_SIZE)
                .enumerate()
            {
                let at = pedestal(stage, plinth, i, 4, 1.8, 2.0);
                if let Some(mesh) = energy(
                    textures,
                    definition.id(),
                    at,
                    0.38,
                    1.0,
                    definition.id() == ENERGY_STONE_RING_CAMPFIRE,
                    0.65,
                ) {
                    result.push(mesh);
                }
            }
        }
        ModelGallery::Materials(page) => {
            for (i, key) in registries
                .materials()
                .commodities()
                .skip(usize::from(page) * MATERIAL_PAGE_SIZE)
                .take(MATERIAL_PAGE_SIZE)
                .enumerate()
            {
                let at = pedestal(stage, plinth, i, 4, 1.10, 1.10);
                let density = registries
                    .materials()
                    .get_material(key.material())
                    .map_or(1000, |d| d.properties().density_kg_per_m3());
                let mass = Mass::from_milligrams(u64::from(density) * 8_000);
                if let Some(mesh) = commodity(registries, textures, key, mass, at, 0.32, 1.0) {
                    result.push(mesh);
                }
            }
        }
        ModelGallery::Structures => {
            for i in 0..5 {
                let at = pedestal(stage, plinth, i, 3, 2.1, 1.7);
                result.push(structural_sample(
                    textures,
                    [at[0] - 0.5, at[1], at[2] - 0.5],
                    i as u8,
                ));
            }
        }
        ModelGallery::Utilities => {
            for (i, fill) in [0.0, 0.35, 0.75, 1.0].into_iter().enumerate() {
                let at = pedestal(stage, plinth, i, 4, 1.05, 1.0);
                result.push(vessel(textures, at, 1.0, 0.035, fill));
            }
        }
        _ => unreachable!("only infrastructure gallery variants are routed here"),
    }
    result
}
