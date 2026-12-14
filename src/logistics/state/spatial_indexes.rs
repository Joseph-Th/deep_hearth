//! Derived local position indexes. Authoritative custody stays in LogisticsState.

use std::collections::{BTreeMap, BTreeSet};

use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::fluid::FluidStoreId;
use crate::inventory::StockpileId;
use crate::spatial::{VoxelCoord, indexed_positions_in_box};
use crate::world::ChunkCoord;

use super::LogisticsState;

/// Visit only the positions in a representable chunk column, including the
/// final inclusive voxel at either coordinate extreme.
fn indexed_positions_in_chunk<T: Ord>(
    positions: &BTreeMap<VoxelCoord, BTreeSet<T>>,
    chunk: ChunkCoord,
) -> impl Iterator<Item = (&VoxelCoord, &BTreeSet<T>)> {
    chunk
        .inclusive_column_bounds()
        .into_iter()
        .flat_map(move |(low, high)| indexed_positions_in_box(positions, low, high))
}

/// Project a drawable window in stable identity order, independent of the
/// order (or duplication) of its chunk list. Small settlements are cheaper
/// to filter directly; larger worlds seek only the selected columns.
fn locations_in_chunks<T: Copy + Ord>(
    locations: &BTreeMap<T, VoxelCoord>,
    positions: &BTreeMap<VoxelCoord, BTreeSet<T>>,
    chunks: &[ChunkCoord],
) -> Vec<(T, VoxelCoord)> {
    if chunks.is_empty() {
        return Vec::new();
    }
    if locations.len() <= chunks.len() {
        return locations
            .iter()
            .filter(|(_, at)| chunks.contains(&ChunkCoord::containing(**at)))
            .map(|(&id, &at)| (id, at))
            .collect();
    }
    let mut visible = chunks
        .iter()
        .copied()
        .flat_map(|chunk| indexed_positions_in_chunk(positions, chunk))
        .flat_map(|(at, ids)| ids.iter().map(move |&id| (id, *at)))
        .collect::<Vec<_>>();
    visible.sort_unstable_by_key(|(id, _)| *id);
    visible.dedup_by_key(|(id, _)| *id);
    visible
}

/// Invert authoritative custody into the derived location index used by
/// both reconstruction and invariant verification.
fn position_index<T: Copy + Ord>(
    locations: &BTreeMap<T, VoxelCoord>,
) -> BTreeMap<VoxelCoord, BTreeSet<T>> {
    let mut index = BTreeMap::<VoxelCoord, BTreeSet<T>>::new();
    for (id, position) in locations {
        index.entry(*position).or_default().insert(*id);
    }
    index
}

/// Query a bounded cube in position order, with overflow-safe limits.
fn indexed_positions_near<T: Copy + Ord>(
    positions: &BTreeMap<VoxelCoord, BTreeSet<T>>,
    position: VoxelCoord,
    radius: u8,
) -> impl Iterator<Item = (T, VoxelCoord)> + '_ {
    let reach = i64::from(radius);
    let low = VoxelCoord::new(
        position.x().saturating_sub(reach),
        position.y().saturating_sub(reach),
        position.z().saturating_sub(reach),
    );
    let high = VoxelCoord::new(
        position.x().saturating_add(reach),
        position.y().saturating_add(reach),
        position.z().saturating_add(reach),
    );
    indexed_positions_in_box(positions, low, high)
        .flat_map(|(at, ids)| ids.iter().map(move |id| (*id, *at)))
}

impl LogisticsState {
    /// Stationary stockpile identities at one exact voxel, sorted by stable
    /// stockpile ID. The carried pack is not stationary ground custody.
    pub(crate) fn stockpiles_at(
        &self,
        position: VoxelCoord,
    ) -> impl Iterator<Item = StockpileId> + '_ {
        self.stockpiles_by_position
            .get(&position)
            .into_iter()
            .flat_map(|ids| ids.iter().copied())
    }

    /// Stationary equipment in one exact voxel, excluding player-carried tools.
    pub(crate) fn equipment_at(
        &self,
        position: VoxelCoord,
    ) -> impl Iterator<Item = EquipmentId> + '_ {
        self.equipment_by_position
            .get(&position)
            .into_iter()
            .flat_map(|ids| ids.iter().copied())
    }

    /// Located stockpiles in one chunk column. Retain identity beside the
    /// position so callers can preserve deterministic ID-first collision order.
    pub(crate) fn stockpiles_in_chunk(
        &self,
        chunk: ChunkCoord,
    ) -> impl Iterator<Item = (StockpileId, VoxelCoord)> + '_ {
        indexed_positions_in_chunk(&self.stockpiles_by_position, chunk)
            .flat_map(|(position, ids)| ids.iter().map(move |id| (*id, *position)))
    }

    /// Exact chunk-column finite-fluid custody, independent of distant stores.
    /// Callers may select the lowest ID across returned indexed positions.
    pub(crate) fn fluid_stores_in_chunk(
        &self,
        chunk: ChunkCoord,
    ) -> impl Iterator<Item = (FluidStoreId, VoxelCoord)> + '_ {
        indexed_positions_in_chunk(&self.fluid_stores_by_position, chunk)
            .flat_map(|(position, ids)| ids.iter().map(move |id| (*id, *position)))
    }

    /// Exact chunk-column stationary energy custody, including uncharged stores.
    /// Material ownership is checked by the energy owner, not by this location index.
    pub(crate) fn energy_stores_in_chunk(
        &self,
        chunk: ChunkCoord,
    ) -> impl Iterator<Item = (EnergyStoreId, VoxelCoord)> + '_ {
        indexed_positions_in_chunk(&self.energy_stores_by_position, chunk)
            .flat_map(|(position, ids)| ids.iter().map(move |id| (*id, *position)))
    }

    /// The same location-indexed chunk scope for stationary equipment.
    /// Carried tools are excluded; their body belongs to the player.
    pub(crate) fn equipment_in_chunk(
        &self,
        chunk: ChunkCoord,
    ) -> impl Iterator<Item = (EquipmentId, VoxelCoord)> + '_ {
        indexed_positions_in_chunk(&self.equipment_by_position, chunk)
            .flat_map(|(position, ids)| ids.iter().map(move |id| (*id, *position)))
    }

    /// Read-only stationary custody for a render window, in stable ID order.
    pub(crate) fn stockpile_locations_in_chunks(
        &self,
        chunks: &[ChunkCoord],
    ) -> Vec<(StockpileId, VoxelCoord)> {
        locations_in_chunks(
            &self.stockpile_locations,
            &self.stockpiles_by_position,
            chunks,
        )
    }

    pub(crate) fn equipment_locations_in_chunks(
        &self,
        chunks: &[ChunkCoord],
    ) -> Vec<(EquipmentId, VoxelCoord)> {
        locations_in_chunks(
            &self.equipment_locations,
            &self.equipment_by_position,
            chunks,
        )
    }

    pub(crate) fn energy_store_locations_in_chunks(
        &self,
        chunks: &[ChunkCoord],
    ) -> Vec<(EnergyStoreId, VoxelCoord)> {
        locations_in_chunks(
            &self.energy_store_locations,
            &self.energy_stores_by_position,
            chunks,
        )
    }

    pub(crate) fn fluid_store_locations_in_chunks(
        &self,
        chunks: &[ChunkCoord],
    ) -> Vec<(FluidStoreId, VoxelCoord)> {
        locations_in_chunks(
            &self.fluid_store_locations,
            &self.fluid_stores_by_position,
            chunks,
        )
    }

    /// Bounded stationary stockpile candidates, excluding the carried pack.
    pub(crate) fn stockpile_locations_near(
        &self,
        position: VoxelCoord,
        radius: u8,
    ) -> impl Iterator<Item = (StockpileId, VoxelCoord)> + '_ {
        indexed_positions_near(&self.stockpiles_by_position, position, radius)
    }

    /// Only stores inside the maximum mathematically possible finite-light range.
    /// Source order remains stable by ID for deterministic equal-brightness ties.
    pub(crate) fn energy_store_locations_near(
        &self,
        position: VoxelCoord,
        radius: u8,
    ) -> Vec<(EnergyStoreId, VoxelCoord)> {
        let mut nearby = indexed_positions_near(&self.energy_stores_by_position, position, radius)
            .collect::<Vec<_>>();
        nearby.sort_unstable_by_key(|(store, _)| *store);
        nearby
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        self.traversal_neighbors.clear();
        for edge in &self.traversable_edges {
            Self::index_traversal_edge(&mut self.traversal_neighbors, *edge);
        }
        self.stockpiles_by_position = position_index(&self.stockpile_locations);
        self.equipment_by_position = position_index(&self.equipment_locations);
        self.energy_stores_by_position = position_index(&self.energy_store_locations);
        self.fluid_stores_by_position = position_index(&self.fluid_store_locations);
    }

    pub(crate) fn has_valid_stockpile_position_index(&self) -> bool {
        self.stockpiles_by_position == position_index(&self.stockpile_locations)
    }

    pub(crate) fn has_valid_fluid_position_index(&self) -> bool {
        self.fluid_stores_by_position == position_index(&self.fluid_store_locations)
    }

    pub(crate) fn has_valid_energy_position_index(&self) -> bool {
        self.energy_stores_by_position == position_index(&self.energy_store_locations)
    }

    pub(crate) fn has_valid_equipment_position_index(&self) -> bool {
        self.equipment_by_position == position_index(&self.equipment_locations)
    }

    /// Bounded spatial observation of stationary equipment, stable by equipment identity.
    pub(crate) fn equipment_locations_near(
        &self,
        position: VoxelCoord,
        radius: u8,
    ) -> Vec<(EquipmentId, VoxelCoord)> {
        let mut nearby = indexed_positions_near(&self.equipment_by_position, position, radius)
            .collect::<Vec<_>>();
        nearby.sort_unstable_by_key(|(equipment, _)| *equipment);
        nearby
    }

    /// Bounded candidate lookup for physical water landmark sightlines.
    pub(crate) fn fluid_store_locations_near(
        &self,
        position: VoxelCoord,
        radius: u8,
    ) -> impl Iterator<Item = (FluidStoreId, VoxelCoord)> + '_ {
        indexed_positions_near(&self.fluid_stores_by_position, position, radius)
    }

    #[must_use]
    pub(crate) fn has_stationary_occupant_at(&self, position: VoxelCoord) -> bool {
        self.stockpiles_by_position.contains_key(&position)
            || self.equipment_by_position.contains_key(&position)
            || self.energy_stores_by_position.contains_key(&position)
            || self.fluid_stores_by_position.contains_key(&position)
    }
}
