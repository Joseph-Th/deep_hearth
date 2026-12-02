//! Non-persisted, bounded local lookup for structural element geometry.
//!
//! Ordinary posts and panels occupy a few cells. Index those exactly so
//! control-rate body collision and eye-ray targeting do not scan every built
//! element. Unusually broad valid prisms remain searchable without allocating
//! a voxel-sized index for their potentially enormous bounds.

use std::collections::{BTreeMap, BTreeSet};

use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::structural::StructuralProfileId;

use super::StructuralElementId;

const MAX_INDEXED_VOXELS_PER_ELEMENT: u128 = 512;

fn index_locally(bounds: VoxelBounds) -> bool {
    bounds
        .voxel_count()
        .is_some_and(|count| count <= MAX_INDEXED_VOXELS_PER_ELEMENT)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ElementSpatialIndex {
    by_voxel: BTreeMap<VoxelCoord, BTreeSet<StructuralElementId>>,
    /// Two-level horizontal projection so thermal cover and bounded rectangle
    /// queries seek both axes instead of walking every Z entry that shares an X.
    by_column: BTreeMap<i64, BTreeMap<i64, BTreeSet<StructuralElementId>>>,
    /// Members grouped by authored profile. A caller that only cares about one
    /// kind of member (for example a line-shaft roller) must not scan an entire
    /// settlement's posts and panels on every tick.
    by_profile: BTreeMap<StructuralProfileId, BTreeSet<StructuralElementId>>,
    broad_elements: BTreeMap<StructuralElementId, VoxelBounds>,
}

impl ElementSpatialIndex {
    pub(super) const fn new() -> Self {
        Self {
            by_voxel: BTreeMap::new(),
            by_column: BTreeMap::new(),
            by_profile: BTreeMap::new(),
            broad_elements: BTreeMap::new(),
        }
    }

    pub(super) fn insert(
        &mut self,
        id: StructuralElementId,
        profile: StructuralProfileId,
        bounds: VoxelBounds,
    ) {
        assert!(
            self.by_profile.entry(profile).or_default().insert(id),
            "duplicate structural profile index entry"
        );
        if !index_locally(bounds) {
            assert!(
                self.broad_elements.insert(id, bounds).is_none(),
                "duplicate broad structural index entry"
            );
            return;
        }
        for voxel in occupied_voxels(bounds) {
            assert!(
                self.by_voxel.entry(voxel).or_default().insert(id),
                "duplicate structural voxel index entry"
            );
        }
        for column in occupied_columns(bounds) {
            assert!(
                self.by_column
                    .entry(column.0)
                    .or_default()
                    .entry(column.1)
                    .or_default()
                    .insert(id),
                "duplicate structural column index entry"
            );
        }
    }

    pub(super) fn remove(
        &mut self,
        id: StructuralElementId,
        profile: StructuralProfileId,
        bounds: VoxelBounds,
    ) {
        let by_profile = self
            .by_profile
            .get_mut(&profile)
            .expect("structural profile index row disappeared");
        assert!(
            by_profile.remove(&id),
            "structural profile index identity missing"
        );
        if by_profile.is_empty() {
            self.by_profile.remove(&profile);
        }
        if !index_locally(bounds) {
            assert_eq!(
                self.broad_elements.remove(&id),
                Some(bounds),
                "broad structural index entry missing or changed"
            );
            return;
        }
        for voxel in occupied_voxels(bounds) {
            let occupants = self
                .by_voxel
                .get_mut(&voxel)
                .expect("prevalidated structural voxel index entry disappeared");
            assert!(
                occupants.remove(&id),
                "structural voxel index identity missing"
            );
            if occupants.is_empty() {
                self.by_voxel.remove(&voxel);
            }
        }
        for column in occupied_columns(bounds) {
            let by_z = self
                .by_column
                .get_mut(&column.0)
                .expect("structural column index X row disappeared");
            let occupants = by_z
                .get_mut(&column.1)
                .expect("structural column index entry disappeared");
            assert!(
                occupants.remove(&id),
                "structural column index identity missing"
            );
            if occupants.is_empty() {
                by_z.remove(&column.1);
            }
            if by_z.is_empty() {
                self.by_column.remove(&column.0);
            }
        }
    }

    pub(super) fn candidates(
        &self,
        voxel: VoxelCoord,
    ) -> impl Iterator<Item = StructuralElementId> + '_ {
        self.by_voxel
            .get(&voxel)
            .into_iter()
            .flat_map(|ids| ids.iter().copied())
            .chain(
                self.broad_elements
                    .iter()
                    .filter(move |(_, bounds)| bounds.has_voxel(voxel))
                    .map(|(&id, _)| id),
            )
    }

    pub(super) fn column_candidates(
        &self,
        x: i64,
        z: i64,
    ) -> impl Iterator<Item = StructuralElementId> + '_ {
        self.by_column
            .get(&x)
            .and_then(|by_z| by_z.get(&z))
            .into_iter()
            .flat_map(|ids| ids.iter().copied())
            .chain(
                self.broad_elements
                    .iter()
                    .filter(move |(_, bounds)| {
                        let min = bounds.min();
                        let max = bounds.max_exclusive();
                        (min.x()..max.x()).contains(&x) && (min.z()..max.z()).contains(&z)
                    })
                    .map(|(&id, _)| id),
            )
    }

    /// Every member authored with one profile, in stable element-ID order.
    ///
    /// Broad geometries are included through their profile entry, so a caller
    /// never needs an exact-bounds fallback of its own.
    pub(super) fn profile_candidates(
        &self,
        profile: StructuralProfileId,
    ) -> impl Iterator<Item = StructuralElementId> + '_ {
        self.by_profile
            .get(&profile)
            .into_iter()
            .flat_map(|ids| ids.iter().copied())
    }

    /// Stable IDs intersecting a bounded horizontal rectangle, with broad
    /// prisms considered by exact bounds and without spatial enumeration.
    /// Both axes are sought so a sparse X row cannot be scanned in full.
    pub(super) fn candidates_in_columns(
        &self,
        min_x: i64,
        max_x: i64,
        min_z: i64,
        max_z: i64,
    ) -> impl Iterator<Item = StructuralElementId> {
        let mut found = BTreeSet::new();
        for by_z in self.by_column.range(min_x..=max_x).map(|(_, by_z)| by_z) {
            for ids in by_z.range(min_z..=max_z).map(|(_, ids)| ids) {
                found.extend(ids.iter().copied());
            }
        }
        for (&id, bounds) in &self.broad_elements {
            let min = bounds.min();
            let max = bounds.max_exclusive();
            if min.x() <= max_x && max.x() > min_x && min.z() <= max_z && max.z() > min_z {
                found.insert(id);
            }
        }
        found.into_iter()
    }
}

fn occupied_columns(bounds: VoxelBounds) -> impl Iterator<Item = (i64, i64)> {
    let start = bounds.min();
    let end = bounds.max_exclusive();
    (start.z()..end.z()).flat_map(move |z| (start.x()..end.x()).map(move |x| (x, z)))
}

pub(super) fn occupied_voxels(bounds: VoxelBounds) -> impl Iterator<Item = VoxelCoord> {
    let start = bounds.min();
    let end = bounds.max_exclusive();
    (start.y()..end.y()).flat_map(move |y| {
        (start.z()..end.z())
            .flat_map(move |z| (start.x()..end.x()).map(move |x| VoxelCoord::new(x, y, z)))
    })
}

#[cfg(test)]
#[path = "spatial_index_tests.rs"]
mod tests;
