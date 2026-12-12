//! Independent ground-layer biology alongside berry and nut-bearing shrubs.
//!
//! Some otherwise bare districts support finite dry seed heads and pods.
//! Dry scrub supports buried starchy tubers; damp groves support edible fungal
//! fruiting bodies. Mixed woodland supports both in seed-varying patches.
//! Harvested tuber crowns and fungal colonies retain finite underground
//! reserves, so subsequent crops draw down the same real organic matter.

use crate::content::{
    BLOCK_STATE_STONE, FORM_FOOD, MATERIAL_EDIBLE_FUNGI, MATERIAL_GRAIN, MATERIAL_LEGUMES,
    MATERIAL_WILD_TUBERS,
};
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, MaterialComposition};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::surface::{SurfaceResourceKind, SurfaceResourceSpec};

use super::occupancy::natural_site_is_clear;
use super::terrain::{mix64, terrain_height};
use super::{ChunkCoord, HabitatKind, WorldChunk, WorldGenerationProfile};

const UNDERSTORY_SALT: u64 = 0x554E_4445_5253_5452;
const AMBIENT_TEMPERATURE: Temperature = Temperature::from_millikelvin(293_150);

fn district_hash(profile: WorldGenerationProfile, coord: ChunkCoord) -> u64 {
    mix64(
        profile.seed().value()
            ^ (coord.x().div_euclid(2) as u64).wrapping_mul(0xD9AB_BABC_D548_3F2B)
            ^ (coord.z().div_euclid(2) as u64).wrapping_mul(0xB9C4_325F_46A1_922E)
            ^ UNDERSTORY_SALT,
    )
}

/// A district has at most one low-growth site. Unlike artificial starter
/// resources, missing plants never get rerolled around the player.
fn site_origin(profile: WorldGenerationProfile, coord: ChunkCoord) -> Option<(u64, i64, i64)> {
    if profile.solid_state() != BLOCK_STATE_STONE {
        return None;
    }
    let hash = district_hash(profile, coord);
    if coord.x().rem_euclid(2) as u64 != hash & 1
        || coord.z().rem_euclid(2) as u64 != (hash >> 1) & 1
    {
        return None;
    }
    let x = coord
        .world_min_x()?
        .checked_add(3 + ((hash >> 10) % 10) as i64)?;
    let z = coord
        .world_min_z()?
        .checked_add(3 + ((hash >> 23) % 10) as i64)?;
    Some((hash, x, z))
}

fn understory_crop(habitat: HabitatKind, hash: u64) -> Option<(CommodityKey, Mass)> {
    let (material, base, spread) = match habitat {
        HabitatKind::DryScrub if (hash >> 43) & 7 != 0 => (MATERIAL_WILD_TUBERS, 350_000, 450_000),
        HabitatKind::DampGrove if (hash >> 43) & 7 < 6 => (MATERIAL_EDIBLE_FUNGI, 160_000, 400_000),
        HabitatKind::MixedWoodland if (hash >> 43) & 3 != 0 => {
            if (hash >> 47) & 1 == 0 {
                (MATERIAL_WILD_TUBERS, 250_000, 300_000)
            } else {
                (MATERIAL_EDIBLE_FUNGI, 120_000, 220_000)
            }
        }
        HabitatKind::DryScrub | HabitatKind::DampGrove | HabitatKind::MixedWoodland => return None,
    };
    Some((
        CommodityKey::new(material, FORM_FOOD),
        Mass::from_milligrams(base + ((hash >> 30) % spread)),
    ))
}

/// Enumerate the same seed-bound sites for natural generation and trusted load.
/// A candidate's habitat may not support this district's crop even when a
/// nearby alternative does.
fn seeded_low_growth_sites(
    profile: WorldGenerationProfile,
    coord: ChunkCoord,
) -> impl Iterator<Item = (VoxelCoord, HabitatKind, u64)> {
    let origin = site_origin(profile, coord);
    [(0, 0), (2, 0), (0, 2), (-2, 0), (0, -2)]
        .into_iter()
        .filter_map(move |(dx, dz)| {
            let (hash, base_x, base_z) = origin?;
            let x = base_x.checked_add(dx)?;
            let z = base_z.checked_add(dz)?;
            super::rooting_soil(profile.seed(), x, z)?;
            let y = terrain_height(profile.seed(), x, z).checked_add(1)?;
            Some((
                VoxelCoord::new(x, y, z),
                super::habitat_at(profile.seed(), x, z),
                hash,
            ))
        })
}

fn seeded_understory_candidates(
    profile: WorldGenerationProfile,
    coord: ChunkCoord,
) -> impl Iterator<Item = (VoxelCoord, CommodityKey, Mass)> {
    seeded_low_growth_sites(profile, coord).filter_map(|(position, habitat, hash)| {
        let (commodity, mass) = understory_crop(habitat, hash)?;
        Some((position, commodity, mass))
    })
}

/// A sparse, one-time crop occupies only a district with no seeded tuber
/// or fungal candidate. Existing plants and their trusted seed identities
/// remain unchanged. Half the formerly empty districts remain bare.
fn staple_crop(habitat: HabitatKind, hash: u64) -> Option<(CommodityKey, Mass)> {
    if (hash >> 51) & 1 != 0 {
        return None;
    }
    let (material, base, spread) = match habitat {
        HabitatKind::DryScrub => (MATERIAL_GRAIN, 180_000, 320_000),
        HabitatKind::DampGrove => (MATERIAL_LEGUMES, 160_000, 240_000),
        HabitatKind::MixedWoodland if (hash >> 52) & 1 == 0 => (MATERIAL_GRAIN, 180_000, 320_000),
        HabitatKind::MixedWoodland => (MATERIAL_LEGUMES, 160_000, 240_000),
    };
    Some((
        CommodityKey::new(material, FORM_FOOD),
        Mass::from_milligrams(base + ((hash >> 30) % spread)),
    ))
}

pub(super) fn seeded_staple_spec(
    registries: &Registries,
    state: &AppState,
    profile: WorldGenerationProfile,
    chunk: &WorldChunk,
    reserved: &[VoxelCoord],
) -> Option<SurfaceResourceSpec> {
    if seeded_understory_candidates(profile, chunk.coord())
        .next()
        .is_some()
    {
        return None;
    }
    let tree = super::super::generated_tree(profile, chunk);
    for (position, habitat, hash) in seeded_low_growth_sites(profile, chunk.coord()) {
        let Some((commodity, mass)) = staple_crop(habitat, hash) else {
            continue;
        };
        let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
        if chunk.block_at(floor) != crate::content::BLOCK_STATE_SOIL
            || !natural_site_is_clear(state, chunk, tree, position, reserved)
            || !registries.materials().has_commodity(commodity)
        {
            continue;
        }
        return Some(
            SurfaceResourceSpec::new(
                SurfaceResourceKind::Opportunity,
                position,
                commodity,
                mass,
                AMBIENT_TEMPERATURE,
                MaterialComposition::pure(commodity.material()),
            )
            .expect("seeded staple is positive finite food matter"),
        );
    }
    None
}

/// Trusted-load validation checks the original seed and species without
/// trusting harvest history, elapsed seasons, or changed physical occupancy.
pub(crate) fn seeded_understory_perennial_matches(
    profile: WorldGenerationProfile,
    position: VoxelCoord,
    commodity: CommodityKey,
    original_fruit: Mass,
) -> bool {
    if commodity.form() != FORM_FOOD
        || !matches!(
            commodity.material(),
            MATERIAL_EDIBLE_FUNGI | MATERIAL_WILD_TUBERS
        )
    {
        return false;
    }
    seeded_understory_candidates(profile, ChunkCoord::containing(position)).any(
        |(candidate, food, mass)| {
            candidate == position && food == commodity && mass == original_fruit
        },
    )
}

/// The same deterministic candidate geometry is used for generation and
/// negative terrain-coordinate coverage. No generated plant occupies a trunk,
/// standing spring, existing shrub or independently placed raw material.
pub(super) fn seeded_understory_spec(
    registries: &Registries,
    state: &AppState,
    profile: WorldGenerationProfile,
    chunk: &WorldChunk,
    reserved: &[VoxelCoord],
) -> Option<SurfaceResourceSpec> {
    if state
        .surface()
        .perennial_origins_in_chunk(chunk.coord())
        .any(|source| {
            matches!(
                source.commodity().material(),
                MATERIAL_EDIBLE_FUNGI | MATERIAL_WILD_TUBERS
            )
        })
    {
        return None;
    }
    let tree = super::super::generated_tree(profile, chunk);
    for (position, commodity, mass) in seeded_understory_candidates(profile, chunk.coord()) {
        let floor = VoxelCoord::new(position.x(), position.y() - 1, position.z());
        if chunk.block_at(floor) != crate::content::BLOCK_STATE_SOIL
            || !natural_site_is_clear(state, chunk, tree, position, reserved)
        {
            continue;
        }
        if !registries.materials().has_commodity(commodity) {
            return None;
        }
        let spec = SurfaceResourceSpec::new(
            SurfaceResourceKind::Opportunity,
            position,
            commodity,
            mass,
            AMBIENT_TEMPERATURE,
            MaterialComposition::pure(commodity.material()),
        )
        .expect("seeded edible understory has positive physical biomass");
        let spec = spec.with_perennial_reserve(Mass::from_milligrams(mass.milligrams() / 2));
        let first_senescence =
            SimulationTick::new(super::super::forage_cycle::FRUIT_SENESCENCE_TICKS);
        return Some(if state.tick() >= first_senescence {
            spec.with_elapsed_perennial_senescence(first_senescence)
        } else {
            spec
        });
    }
    None
}

#[cfg(test)]
#[path = "understory_tests.rs"]
mod tests;
