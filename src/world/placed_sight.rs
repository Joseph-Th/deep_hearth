//! Physical sightings of stationary gear, storage, fluid and energy infrastructure, separate from custody.

use crate::core::state::AppState;
use crate::energy::EnergyStoreDefinitionId;
use crate::equipment::EquipmentDefinitionId;
use crate::inventory::StorageDefinitionId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::survival::Vitality;

/// Only the visible type and position; no remote interaction handle or contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacedAssetKind {
    Equipment(EquipmentDefinitionId),
    Storage(StorageDefinitionId),
    EnergyStore(EnergyStoreDefinitionId),
    OpenGround,
    WaterJar,
    StoneWaterJar,
    TravelWaterJar,
    StoneWaterBank,
    RainBasin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacedAsset {
    pub position: VoxelCoord,
    pub kind: PlacedAssetKind,
}

fn observable(
    registries: &Registries,
    state: &AppState,
    from: VoxelCoord,
    position: VoxelCoord,
) -> bool {
    // Exact-local physical custody is available even in darkness. Remote
    // discovery, in contrast, requires generated terrain and a lit eye ray.
    position == from
        || (position.y().abs_diff(from.y()) <= 6
            && state.world().has_generated_terrain_at(from)
            && super::targeting::player_can_see_distant_cell(registries, state, position))
}

/// Find co-located and physically visible placed equipment, storage, water jars and energy infrastructure.
/// Remote campfires have a separate flame-state projection; do not list them twice.
/// A bare, empty ground designation cannot be seen from another cell.
/// The carried pack, carried tools and carried jar are absent from stationary indexes.
/// Jar sightings disclose only the vessel, regardless of whether it contains water.
#[must_use]
pub fn available_placed_assets(registries: &Registries, state: &AppState) -> Vec<PlacedAsset> {
    let Some(from) = state.player_observation_position() else {
        return Vec::new();
    };
    if state
        .survival()
        .player()
        .is_none_or(|player| player.vitality() == Vitality::ZERO)
    {
        return Vec::new();
    }
    let radius = super::LANDMARK_SIGHT_HORIZONTAL_RADIUS;
    let gear = state
        .logistics()
        .equipment_locations_near(from, radius)
        .into_iter()
        .filter_map(|(id, position)| {
            let record = state.equipment().get_equipment(id)?;
            observable(registries, state, from, position).then_some(PlacedAsset {
                position,
                kind: PlacedAssetKind::Equipment(record.definition()),
            })
        });
    let storage = state
        .logistics()
        .stockpile_locations_near(from, radius)
        .filter_map(|(id, position)| {
            let record = state.inventory().get_stockpile(id)?;
            let kind = match record.enclosure() {
                Some(enclosure) => PlacedAssetKind::Storage(enclosure.definition()),
                None if position == from || !record.stored_mass().is_zero() => {
                    PlacedAssetKind::OpenGround
                }
                None => return None,
            };
            observable(registries, state, from, position).then_some(PlacedAsset { position, kind })
        });
    let energy = state
        .logistics()
        .energy_store_locations_near(from, radius)
        .into_iter()
        .filter_map(|(id, position)| {
            let record = state.energy().get_store(id)?;
            let definition = registries.energy().get_store(record.definition())?;
            if record.embodied_mass().is_zero()
                || (position != from && definition.is_warmth_only_fire())
            {
                return None;
            }
            observable(registries, state, from, position).then_some(PlacedAsset {
                position,
                kind: PlacedAssetKind::EnergyStore(record.definition()),
            })
        });
    let jars = state
        .logistics()
        .fluid_store_locations_near(from, radius)
        .filter_map(|(id, position)| {
            let record = state.fluid().get_store(id)?;
            (record.is_water_jar() && observable(registries, state, from, position)).then_some(
                PlacedAsset {
                    position,
                    kind: if record.is_rain_basin() {
                        PlacedAssetKind::RainBasin
                    } else if record.is_stone_water_bank() {
                        PlacedAssetKind::StoneWaterBank
                    } else if record.is_travel_water_jar() {
                        PlacedAssetKind::TravelWaterJar
                    } else if record.is_stone_water_jar() {
                        PlacedAssetKind::StoneWaterJar
                    } else {
                        PlacedAssetKind::WaterJar
                    },
                },
            )
        });
    gear.chain(storage).chain(energy).chain(jars).collect()
}

#[cfg(test)]
#[path = "placed_sight_tests.rs"]
mod tests;
