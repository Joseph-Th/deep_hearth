//! Persistent finite loose surface-resource ownership.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use serde::{Deserialize, Serialize, Serializer};

use crate::core::quantity::{Mass, Temperature};
use crate::core::time::{ControlTick, SimulationTick};
use crate::inventory::{
    AMBIENT_PRESERVATION_MULTIPLIER_PPM, MaterialLotProfile, MaterialLotProvenance,
    MaterialStorageHistory,
};
use crate::material::{CommodityKey, MaterialComposition, ParticleSizeRange};
use crate::spatial::{VoxelBounds, VoxelCoord, indexed_positions_in_box};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SurfaceResourceId(u32);

impl SurfaceResourceId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "surface resource id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceResourceLifecycle {
    Available,
    Depleted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceResourceKind {
    Opportunity,
    Drop,
}

/// Finite underground shrub roots or fungal mycelium, not directly gatherable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PerennialForage {
    pub(crate) root_reserve: Mass,
    pub(crate) original_fruit: Mass,
    pub(crate) ripened_at: SimulationTick,
    pub(crate) harvested: Mass,
    pub(crate) assimilated: Mass,
}

/// Exact physical/provenance parcel retained while finite loose matter is in surface custody.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SurfaceMaterialParcel {
    initial_mass: Mass,
    profile: MaterialLotProfile,
    provenance: MaterialLotProvenance,
    ambient_age_parts_at_created_at: u128,
}

impl SurfaceMaterialParcel {
    pub(crate) fn existing(
        mass: Mass,
        profile: MaterialLotProfile,
        provenance: MaterialLotProvenance,
        ambient_age_parts_at_created_at: u128,
    ) -> Self {
        Self {
            initial_mass: mass,
            profile,
            provenance,
            ambient_age_parts_at_created_at,
        }
    }
}

/// A deliberate same-level move of a stripped, living shrub. The first
/// departure preserves its seeded origin even after relocation across chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShrubRelocation {
    revision: u64,
    at: SimulationTick,
    from: VoxelCoord,
    to: VoxelCoord,
}

/// Location changes of digestible wood and humus are retained in the surface owner's
/// exact revision order. A later drag cannot move a prior decay event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OrganicRelocation {
    revision: u64,
    from: VoxelCoord,
    to: VoxelCoord,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceResourceRecord {
    id: SurfaceResourceId,
    kind: SurfaceResourceKind,
    position: VoxelCoord,
    material: SurfaceMaterialParcel,
    organic_moves: Vec<OrganicRelocation>,
    shrub_moves: Vec<ShrubRelocation>,
    remaining_mass: Mass,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(crate) perennial: Option<PerennialForage>,
    lifecycle: SurfaceResourceLifecycle,
    created_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    automatic_pickup_delay_started_at: Option<ControlTick>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    depleted_at: Option<SimulationTick>,
}

impl SurfaceResourceRecord {
    pub(super) fn created(
        id: SurfaceResourceId,
        kind: SurfaceResourceKind,
        position: VoxelCoord,
        material: SurfaceMaterialParcel,
        created_at: SimulationTick,
        automatic_pickup_delay_started_at: Option<ControlTick>,
        perennial_reserve: Mass,
    ) -> Self {
        let mass = material.initial_mass;
        let visible = mass
            .checked_sub(perennial_reserve)
            .expect("bounded perennial reserve");
        let perennial = (!perennial_reserve.is_zero()).then_some(PerennialForage {
            root_reserve: perennial_reserve,
            original_fruit: visible,
            ripened_at: created_at,
            harvested: Mass::ZERO,
            assimilated: Mass::ZERO,
        });
        Self {
            id,
            kind,
            position,
            material,
            organic_moves: Vec::new(),
            shrub_moves: Vec::new(),
            remaining_mass: visible,
            perennial,
            lifecycle: SurfaceResourceLifecycle::Available,
            created_at,
            automatic_pickup_delay_started_at,
            depleted_at: None,
        }
    }

    pub(super) fn with_planted_annual(mut self) -> Self {
        let plant = self.perennial.as_mut().expect("annual seed reserve");
        plant.original_fruit = super::ANNUAL_MAX_CROP;
        self.lifecycle = SurfaceResourceLifecycle::Depleted;
        self.depleted_at = Some(self.created_at);
        self
    }

    /// Reconcile the first unpicked crop's completed senescence before a
    /// previously undiscovered seeded plant enters authoritative surface
    /// custody. This is the same matter transfer as a live vegetation front.
    pub(super) fn with_elapsed_initial_senescence(mut self, at: SimulationTick) -> Self {
        let plant = self
            .perennial
            .as_mut()
            .expect("only a rooted perennial can enter after senescence");
        plant.root_reserve = self.material.initial_mass;
        self.remaining_mass = Mass::ZERO;
        self.lifecycle = SurfaceResourceLifecycle::Depleted;
        self.depleted_at = Some(at);
        self
    }

    #[must_use]
    pub const fn id(&self) -> SurfaceResourceId {
        self.id
    }
    #[must_use]
    pub const fn kind(&self) -> SurfaceResourceKind {
        self.kind
    }
    #[must_use]
    pub const fn position(&self) -> VoxelCoord {
        self.position
    }
    /// The donor's location when a decay plan observed the surface owner.
    pub(crate) fn organic_position_at(&self, revision: u64) -> VoxelCoord {
        let next = self
            .organic_moves
            .partition_point(|movement| movement.revision <= revision);
        self.organic_moves
            .get(next)
            .map_or(self.position, |movement| movement.from)
    }

    #[must_use]
    pub const fn commodity(&self) -> CommodityKey {
        self.material.profile.commodity()
    }
    #[must_use]
    pub const fn initial_mass(&self) -> Mass {
        self.material.initial_mass
    }
    #[must_use]
    pub const fn remaining_mass(&self) -> Mass {
        self.remaining_mass
    }
    #[must_use]
    pub const fn temperature(&self) -> Temperature {
        self.material.profile.temperature()
    }
    #[must_use]
    pub const fn composition(&self) -> &MaterialComposition {
        self.material.profile.composition()
    }
    #[must_use]
    pub fn particle_size(&self) -> Option<ParticleSizeRange> {
        self.material.profile.particle_size()
    }
    #[must_use]
    pub const fn lifecycle(&self) -> SurfaceResourceLifecycle {
        self.lifecycle
    }
    #[must_use]
    pub(crate) const fn created_at(&self) -> SimulationTick {
        self.created_at
    }

    pub(crate) const fn depleted_at(&self) -> Option<SimulationTick> {
        self.depleted_at
    }

    #[must_use]
    pub(crate) const fn automatic_pickup_delay_started_at(&self) -> Option<ControlTick> {
        self.automatic_pickup_delay_started_at
    }

    pub(crate) fn is_planted_annual(&self) -> bool {
        self.perennial.is_some() && super::is_annual_seed(self.commodity())
    }

    /// Only atmospheric assimilation from annual plots belongs to the external mass ledger.
    pub(crate) fn annual_photosynthetic_input(&self) -> Mass {
        if self.is_planted_annual() {
            self.perennial.expect("annual crop").assimilated
        } else {
            Mass::ZERO
        }
    }

    pub(crate) const fn material_profile(&self) -> &MaterialLotProfile {
        &self.material.profile
    }

    pub(crate) const fn material_provenance(&self) -> MaterialLotProvenance {
        self.material.provenance
    }

    pub(crate) fn ambient_storage_history_at(
        &self,
        at: SimulationTick,
    ) -> Option<MaterialStorageHistory> {
        MaterialStorageHistory::with_ambient_age_parts(
            if self.perennial.is_some() {
                0
            } else {
                self.material.ambient_age_parts_at_created_at
            },
            self.perennial
                .map_or(self.created_at, |plant| plant.ripened_at),
        )
        .rebase(at, AMBIENT_PRESERVATION_MULTIPLIER_PPM)
    }

    pub(crate) fn ambient_storage_age_parts_at(&self, at: SimulationTick) -> Option<u128> {
        self.ambient_storage_history_at(at)?
            .project(at, AMBIENT_PRESERVATION_MULTIPLIER_PPM)
    }

    pub(crate) const fn ambient_age_parts_at_created_at(&self) -> u128 {
        self.material.ambient_age_parts_at_created_at
    }

    #[must_use]
    pub(crate) const fn perennial_root_mass(&self) -> Mass {
        match self.perennial {
            Some(plant) => plant.root_reserve,
            None => Mass::ZERO,
        }
    }

    /// Original seed-selected site, independent of later player stewardship.
    pub(crate) fn perennial_origin(&self) -> VoxelCoord {
        self.shrub_moves
            .first()
            .map_or(self.position, |movement| movement.from)
    }

    /// The actual site at an earlier surface revision, even after a player
    /// transplanted the depleted living source. This preserves contract provenance.
    pub(crate) fn shrub_position_at_revision(&self, revision: u64) -> VoxelCoord {
        let next = self
            .shrub_moves
            .partition_point(|movement| movement.revision <= revision);
        self.shrub_moves
            .get(next)
            .map_or(self.position, |movement| movement.from)
    }

    pub(crate) fn last_shrub_transplant_at(&self) -> Option<SimulationTick> {
        self.shrub_moves.last().map(|movement| movement.at)
    }

    /// A perennial retains a physical footprint while either live roots or
    /// its final fruit crop still has mass. Its exhausted provenance record
    /// alone does not reserve land indefinitely.
    #[must_use]
    pub(crate) const fn rooted_biomass_occupies_site(&self) -> bool {
        self.perennial.is_some()
            && (!self.perennial_root_mass().is_zero() || !self.remaining_mass.is_zero())
    }
}

#[derive(Deserialize)]
#[cfg_attr(any(test, feature = "test-gameplay"), derive(Clone, PartialEq, Eq))]
#[serde(deny_unknown_fields)]
pub struct SurfaceResourceState {
    revision: u64,
    next_resource_id: u32,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    resources: BTreeMap<SurfaceResourceId, SurfaceResourceRecord>,
    /// Exact wood-to-mycelium and humus transfer history.
    decomposition: Vec<crate::world::OrganicDecayReceipt>,
    /// Rebuilt from persisted resource keys after decoding; never independent custody.
    #[serde(skip)]
    available_by_position: BTreeMap<VoxelCoord, BTreeSet<SurfaceResourceId>>,
    /// Rooted patches remain indexed even while depleted. Rebuilt from records on load.
    #[serde(skip)]
    perennial_ids: BTreeSet<SurfaceResourceId>,
    /// Records of rooted patches in ascending id order, rebuilt from authoritative
    /// records on load. Perennial iteration is a sequential walk of only rooted
    /// patches instead of one map lookup per id.
    #[serde(skip)]
    perennial_records: Vec<SurfaceResourceRecord>,
    /// Local root footprints, including harvest-depleted shrubs. Derived, never serialized.
    #[serde(skip)]
    perennial_by_position: BTreeMap<VoxelCoord, BTreeSet<SurfaceResourceId>>,
    /// Stable seed provenance by original chunk, even after transplantation.
    #[serde(skip)]
    perennial_by_origin: BTreeMap<crate::world::ChunkCoord, BTreeSet<SurfaceResourceId>>,
}

/// Keeps ordinary diagnostics from becoming a global world-resource oracle.
impl Debug for SurfaceResourceState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SurfaceResourceState")
            .finish_non_exhaustive()
    }
}

/// Serializes complete surface truth only through the trusted root persistence boundary.
pub(crate) fn serialize_surface_resource_state<S>(
    state: &SurfaceResourceState,
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    #[derive(Serialize)]
    struct PersistentSurfaceResourceState<'state> {
        revision: u64,
        next_resource_id: u32,
        resources: &'state BTreeMap<SurfaceResourceId, SurfaceResourceRecord>,
        decomposition: &'state [crate::world::OrganicDecayReceipt],
    }

    PersistentSurfaceResourceState {
        revision: state.revision,
        next_resource_id: state.next_resource_id,
        resources: &state.resources,
        decomposition: &state.decomposition,
    }
    .serialize(serializer)
}

impl SurfaceResourceState {
    /// Privileged in-memory snapshot for the simulation's exceptional atomic
    /// control boundary. This does not expose global surface truth through Clone.
    pub(crate) fn snapshot_for_control_transaction(&self) -> Self {
        Self {
            revision: self.revision,
            next_resource_id: self.next_resource_id,
            resources: self.resources.clone(),
            decomposition: self.decomposition.clone(),
            available_by_position: self.available_by_position.clone(),
            perennial_ids: self.perennial_ids.clone(),
            perennial_records: self.perennial_records.clone(),
            perennial_by_position: self.perennial_by_position.clone(),
            perennial_by_origin: self.perennial_by_origin.clone(),
        }
    }

    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            next_resource_id: 1,
            resources: BTreeMap::new(),
            decomposition: Vec::new(),
            available_by_position: BTreeMap::new(),
            perennial_ids: BTreeSet::new(),
            perennial_records: Vec::new(),
            perennial_by_position: BTreeMap::new(),
            perennial_by_origin: BTreeMap::new(),
        }
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        self.available_by_position.clear();
        self.perennial_ids.clear();
        self.perennial_records.clear();
        self.perennial_by_position.clear();
        self.perennial_by_origin.clear();
        for (id, record) in &self.resources {
            if record.perennial.is_some() {
                self.perennial_ids.insert(*id);
                self.perennial_records.push(record.clone());
                self.perennial_by_origin
                    .entry(crate::world::ChunkCoord::containing(
                        record.perennial_origin(),
                    ))
                    .or_default()
                    .insert(*id);
                self.perennial_by_position
                    .entry(record.position)
                    .or_default()
                    .insert(*id);
            }
            if record.lifecycle == SurfaceResourceLifecycle::Available
                && !record.remaining_mass.is_zero()
            {
                self.available_by_position
                    .entry(record.position)
                    .or_default()
                    .insert(*id);
            }
        }
    }

    pub(super) fn has_valid_derived_indexes(&self) -> bool {
        let mut expected = BTreeMap::<VoxelCoord, BTreeSet<SurfaceResourceId>>::new();
        let mut perennial = BTreeSet::new();
        let mut perennial_positions = BTreeMap::<VoxelCoord, BTreeSet<SurfaceResourceId>>::new();
        let mut perennial_origins =
            BTreeMap::<crate::world::ChunkCoord, BTreeSet<SurfaceResourceId>>::new();
        for (id, record) in &self.resources {
            if record.perennial.is_some() {
                perennial.insert(*id);
                perennial_origins
                    .entry(crate::world::ChunkCoord::containing(
                        record.perennial_origin(),
                    ))
                    .or_default()
                    .insert(*id);
                perennial_positions
                    .entry(record.position)
                    .or_default()
                    .insert(*id);
            }
            if record.lifecycle == SurfaceResourceLifecycle::Available
                && !record.remaining_mass.is_zero()
            {
                expected.entry(record.position).or_default().insert(*id);
            }
        }
        expected == self.available_by_position
            && perennial == self.perennial_ids
            && perennial_positions == self.perennial_by_position
            && perennial_origins == self.perennial_by_origin
            && self.perennial_records
                == self
                    .resources
                    .values()
                    .filter(|record| record.perennial.is_some())
                    .cloned()
                    .collect::<Vec<_>>()
    }

    #[must_use]
    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub(crate) fn get(&self, id: SurfaceResourceId) -> Option<&SurfaceResourceRecord> {
        self.resources.get(&id)
    }

    /// Iterates currently gatherable loose resources at the supplied trusted observer voxel.
    pub(crate) fn available_resources_at(
        &self,
        position: Option<VoxelCoord>,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        position
            .into_iter()
            .filter_map(|position| self.available_by_position.get(&position))
            .flat_map(|ids| ids.iter())
            .map(|id| {
                self.resources.get(id).unwrap_or_else(|| {
                    unreachable!("surface location index references missing resource")
                })
            })
    }

    /// Point-local rooted record lookup, including stripped shrubs.
    pub(crate) fn perennial_resources_at(
        &self,
        position: VoxelCoord,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.perennial_by_position
            .get(&position)
            .into_iter()
            .flatten()
            .map(|id| self.resources.get(id).expect("indexed perennial"))
    }

    pub(crate) fn perennial_origins_in_chunk(
        &self,
        chunk: crate::world::ChunkCoord,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.perennial_by_origin
            .get(&chunk)
            .into_iter()
            .flatten()
            .map(|id| self.resources.get(id).expect("indexed perennial origin"))
    }

    /// A harvested perennial may retain buried biomass after its last visible
    /// fruit was gathered. Point occupancy uses the derived local root index.
    pub(crate) fn rooted_biomass_occupies_voxel(&self, position: VoxelCoord) -> bool {
        self.perennial_by_position
            .get(&position)
            .is_some_and(|ids| {
                ids.iter().any(|id| {
                    self.resources
                        .get(id)
                        .unwrap_or_else(|| {
                            unreachable!("perennial location index references missing resource")
                        })
                        .rooted_biomass_occupies_site()
                })
            })
    }

    /// Reads live surface custody within physical bounds using the local position index.
    /// Skip out-of-bounds runs on all axes before resolving each identity.
    pub(crate) fn available_resources_in_bounds(
        &self,
        bounds: VoxelBounds,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.indexed_resources_in_bounds(&self.available_by_position, bounds)
    }

    /// Local living-or-depleted root history without scanning all world plants.
    pub(crate) fn perennial_resources_in_bounds(
        &self,
        bounds: VoxelBounds,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.indexed_resources_in_bounds(&self.perennial_by_position, bounds)
    }

    fn indexed_resources_in_bounds<'a>(
        &'a self,
        index: &'a BTreeMap<VoxelCoord, BTreeSet<SurfaceResourceId>>,
        bounds: VoxelBounds,
    ) -> impl Iterator<Item = &'a SurfaceResourceRecord> + 'a {
        let end = bounds.max_exclusive();
        // Nonempty half-open bounds guarantee every exclusive endpoint can
        // be decremented to its final included voxel.
        let last = VoxelCoord::new(end.x() - 1, end.y() - 1, end.z() - 1);
        indexed_positions_in_box(index, bounds.min(), last).flat_map(|(_, ids)| {
            ids.iter().map(|id| {
                self.resources.get(id).unwrap_or_else(|| {
                    unreachable!("surface location index references missing resource")
                })
            })
        })
    }

    /// Live surface matter in a chunk column, even when its inclusive final
    /// voxel is i64::MAX and no half-open VoxelBounds can enclose that edge.
    pub(crate) fn available_resources_in_chunk(
        &self,
        chunk: crate::world::ChunkCoord,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.indexed_resources_in_chunk(&self.available_by_position, chunk)
    }

    /// Rooted biomass in one generated column, including still-living depleted sites.
    pub(crate) fn perennial_resources_in_chunk(
        &self,
        chunk: crate::world::ChunkCoord,
    ) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.indexed_resources_in_chunk(&self.perennial_by_position, chunk)
    }

    fn indexed_resources_in_chunk<'a>(
        &'a self,
        index: &'a BTreeMap<VoxelCoord, BTreeSet<SurfaceResourceId>>,
        chunk: crate::world::ChunkCoord,
    ) -> impl Iterator<Item = &'a SurfaceResourceRecord> + 'a {
        chunk
            .inclusive_column_bounds()
            .into_iter()
            .flat_map(move |(low, high)| indexed_positions_in_box(index, low, high))
            .flat_map(|(_, ids)| {
                ids.iter().map(|id| {
                    self.resources.get(id).unwrap_or_else(|| {
                        unreachable!("surface location index references missing resource")
                    })
                })
            })
    }

    pub(crate) fn resources(&self) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.resources.values()
    }

    /// Iterates only real rooted patches, including depleted roots awaiting their next crop.
    /// No global scan of dropped matter or non-perennial opportunities is needed per field front.
    ///
    /// Walks the contiguous rooted-record view sequentially instead of resolving one
    /// map lookup per id. `rebuild_derived_indexes` and the perennial mutators keep
    /// that view equal to the authoritative records, and derived-index validation
    /// rejects any drift.
    pub(crate) fn perennial_resources(&self) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.perennial_records.iter()
    }

    pub(crate) fn has_valid_id_cursor(&self) -> bool {
        self.next_resource_id != 0
            && self
                .resources
                .keys()
                .next_back()
                .is_none_or(|highest| highest.value() < self.next_resource_id)
    }

    pub(crate) const fn next_resource_id(&self) -> u32 {
        self.next_resource_id
    }

    #[must_use]
    pub(crate) fn is_pristine_generation_state(&self) -> bool {
        self.revision == 0 && self.next_resource_id == 1 && self.resources.is_empty()
    }

    pub(crate) fn apply_created_batch(
        &mut self,
        records: Vec<SurfaceResourceRecord>,
        next_resource_id: u32,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!records.is_empty());
        let mut expected_id = self.next_resource_id;
        for record in records {
            assert_eq!(record.id.value(), expected_id);
            assert!(
                record.lifecycle == SurfaceResourceLifecycle::Available
                    || (record.lifecycle == SurfaceResourceLifecycle::Depleted
                        && record.perennial.is_some())
            );
            if record.perennial.is_some() {
                assert!(self.perennial_ids.insert(record.id));
                assert!(
                    self.perennial_by_origin
                        .entry(crate::world::ChunkCoord::containing(
                            record.perennial_origin()
                        ))
                        .or_default()
                        .insert(record.id)
                );
                assert!(
                    self.perennial_by_position
                        .entry(record.position)
                        .or_default()
                        .insert(record.id)
                );
            }
            if record.lifecycle == SurfaceResourceLifecycle::Available {
                assert!(!record.remaining_mass.is_zero());
                assert!(
                    self.available_by_position
                        .entry(record.position)
                        .or_default()
                        .insert(record.id)
                );
            } else {
                assert!(record.remaining_mass.is_zero());
            }
            assert!(self.resources.insert(record.id, record.clone()).is_none());
            if record.perennial.is_some() {
                // New records always carry the highest id so far, so appending keeps
                // the rooted view in ascending id order.
                self.perennial_records.push(record);
            }
            expected_id = expected_id.checked_add(1).unwrap_or_else(|| {
                unreachable!("validated surface generation reserved the next id")
            });
        }
        assert_eq!(expected_id, next_resource_id);
        self.next_resource_id = next_resource_id;
        self.revision = next_revision;
    }

    /// Relocate a stripped shrub without altering the physical root or harvest ledger.
    pub(crate) fn apply_shrub_transplant(
        &mut self,
        id: SurfaceResourceId,
        from: VoxelCoord,
        to: VoxelCoord,
        at: SimulationTick,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let record = self.resources.get_mut(&id).expect("validated shrub");
        assert_eq!(record.position, from);
        assert_eq!(record.lifecycle, SurfaceResourceLifecycle::Depleted);
        assert!(!record.perennial_root_mass().is_zero());
        record.shrub_moves.push(ShrubRelocation {
            revision: next_revision,
            at,
            from,
            to,
        });
        record.position = to;
        let updated = record.clone();
        let old = self
            .perennial_by_position
            .get_mut(&from)
            .expect("indexed root");
        assert!(old.remove(&id));
        if old.is_empty() {
            self.perennial_by_position.remove(&from);
        }
        assert!(self.perennial_by_position.entry(to).or_default().insert(id));
        *self
            .perennial_records
            .iter_mut()
            .find(|entry| entry.id == id)
            .expect("root view") = updated;
        self.revision = next_revision;
    }

    /// Moves one entire available loose player drop by a single face-adjacent step.
    ///
    /// Scavenging changes only the location, never the parcel identity, age, provenance,
    /// composition or mass. Player pickup can still consume it at the new location.
    pub(crate) fn apply_scavenged_drop_step(
        &mut self,
        resource: SurfaceResourceId,
        from: VoxelCoord,
        to: VoxelCoord,
        next_revision: u64,
    ) {
        assert!(from.is_face_adjacent_to(to));
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let record = self.resources.get_mut(&resource).unwrap_or_else(|| {
            unreachable!("selected scavenged drop exists at this surface revision")
        });
        assert_eq!(record.kind, SurfaceResourceKind::Drop);
        assert_eq!(record.position, from);
        assert_eq!(record.lifecycle, SurfaceResourceLifecycle::Available);
        assert!(!record.remaining_mass.is_zero());
        if crate::world::is_decay_substrate(record) || crate::world::is_nutrient_substrate(record) {
            record.organic_moves.push(OrganicRelocation {
                revision: next_revision,
                from,
                to,
            });
        }
        record.position = to;
        self.remove_available_index(from, resource);
        assert!(
            self.available_by_position
                .entry(to)
                .or_default()
                .insert(resource)
        );
        self.revision = next_revision;
    }

    pub(crate) fn apply_gathering(
        &mut self,
        resource: SurfaceResourceId,
        gathered: Mass,
        gathered_at: SimulationTick,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        self.remove_surface_mass(resource, gathered, gathered_at);
        self.revision = next_revision;
    }

    fn remove_surface_mass(
        &mut self,
        resource: SurfaceResourceId,
        gathered: Mass,
        gathered_at: SimulationTick,
    ) {
        let (position_to_release, updated_rooted) = {
            let record = self.resources.get_mut(&resource).unwrap_or_else(|| {
                panic!("validated surface resource disappeared without revision change")
            });
            assert_eq!(record.lifecycle, SurfaceResourceLifecycle::Available);
            assert!(record.depleted_at.is_none());
            assert!(gathered_at >= record.created_at);
            assert!(!gathered.is_zero());
            let remaining = record
                .remaining_mass
                .checked_sub(gathered)
                .unwrap_or_else(|| panic!("surface gathering exceeded remaining resource mass"));
            record.remaining_mass = remaining;
            if let Some(plant) = &mut record.perennial {
                plant.harvested = plant
                    .harvested
                    .checked_add(gathered)
                    .expect("bounded perennial lifetime harvest");
            }
            let mut position_to_release = None;
            if remaining.is_zero() {
                record.lifecycle = SurfaceResourceLifecycle::Depleted;
                record.depleted_at = Some(gathered_at);
                position_to_release = Some(record.position);
            }
            let rooted = record.perennial.is_some().then(|| record.clone());
            (position_to_release, rooted)
        };
        if let Some(position) = position_to_release {
            self.remove_available_index(position, resource);
        }
        // Keep the contiguous rooted view equal to the authoritative record. Only
        // these fields can change here, so update them in place rather than
        // cloning the whole record. A single id has no ordering advantage, so the
        // direct scan is the measured choice.
        if let Some(updated) = updated_rooted
            && let Some(entry) = self
                .perennial_records
                .iter_mut()
                .find(|entry| entry.id == resource)
        {
            *entry = updated;
        }
    }

    /// Close a dormant annual after its original seed parcel returns to inventory.
    pub(super) fn apply_annual_seed_recovery(
        &mut self,
        id: SurfaceResourceId,
        at: SimulationTick,
        next_revision: u64,
    ) {
        let record = self.resources.get(&id).expect("validated dormant annual");
        let mut plant = record.perennial.expect("validated annual reserve");
        assert!(
            record.is_planted_annual()
                && plant.root_reserve == super::ANNUAL_SEED_MASS
                && plant.assimilated.is_zero()
        );
        plant.root_reserve = Mass::ZERO;
        plant.harvested = super::ANNUAL_SEED_MASS;
        self.apply_perennial_cycle(
            vec![(
                id,
                plant,
                Mass::ZERO,
                SurfaceResourceLifecycle::Depleted,
                Some(at),
            )],
            next_revision,
        );
    }

    /// Conserved field senescence and fruit ripening under one surface revision.
    pub(crate) fn apply_perennial_cycle(
        &mut self,
        changes: Vec<(
            SurfaceResourceId,
            PerennialForage,
            Mass,
            SurfaceResourceLifecycle,
            Option<SimulationTick>,
        )>,
        next_revision: u64,
    ) {
        assert!(!changes.is_empty());
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        // The derived rooted view is in ascending id order and changes arrive from
        // that same view, so one advancing cursor locates every entry in a single
        // amortised linear sweep. A per-change scan is O(n) each, which measured
        // 96 times slower at 808 rooted patches in a stabilized comparison.
        Self::assert_ascending_id_order(&changes);
        let mut cursor = 0_usize;
        for (id, perennial, visible, lifecycle, depleted_at) in changes {
            let (was_available, position) = {
                let record = self
                    .resources
                    .get_mut(&id)
                    .expect("preplanned perennial source");
                let was_available = record.lifecycle == SurfaceResourceLifecycle::Available;
                let position = record.position;
                record.perennial = Some(perennial);
                record.remaining_mass = visible;
                record.lifecycle = lifecycle;
                record.depleted_at = depleted_at;
                (was_available, position)
            };
            let now_available = lifecycle == SurfaceResourceLifecycle::Available;
            if was_available && !now_available {
                self.remove_available_index(position, id);
            } else if !was_available && now_available {
                assert!(
                    self.available_by_position
                        .entry(position)
                        .or_default()
                        .insert(id)
                );
            }
            // Keep the contiguous rooted view equal to the authoritative record.
            // Only these fields can change here, so update them in place rather
            // than cloning the whole record.
            while self
                .perennial_records
                .get(cursor)
                .is_some_and(|entry| entry.id < id)
            {
                cursor += 1;
            }
            if let Some(entry) = self.perennial_records.get_mut(cursor) {
                debug_assert_eq!(entry.id, id);
                entry.perennial = Some(perennial);
                entry.remaining_mass = visible;
                entry.lifecycle = lifecycle;
                entry.depleted_at = depleted_at;
            }
        }
        self.revision = next_revision;
    }

    /// Monthly nutrient settlement observes only live surface parcels, not
    /// the ever-growing history of consumed and gathered resources.
    pub(crate) fn available_humus(&self) -> impl Iterator<Item = &SurfaceResourceRecord> {
        self.available_by_position
            .values()
            .flatten()
            .filter_map(|id| self.resources.get(id))
            .filter(|record| crate::world::is_nutrient_substrate(record))
    }

    pub(crate) fn apply_woodland_nutrient_consumption(
        &mut self,
        receipts: &[crate::world::WoodlandNutrientReceipt],
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        for receipt in receipts {
            let source = self.resources.get(&receipt.source).expect("planned humus");
            assert_eq!(source.remaining_mass, receipt.source_before);
            assert_eq!(source.position, receipt.site);
            self.remove_surface_mass(
                receipt.source,
                receipt.processed().expect("planned mineralization"),
                receipt.at,
            );
        }
        self.revision = next_revision;
    }

    pub(crate) fn decomposition_receipts(&self) -> &[crate::world::OrganicDecayReceipt] {
        &self.decomposition
    }

    /// Creation has already installed the matching humus parcels in this
    /// slow transaction. Settle every donor and the corresponding living
    /// root reserve in one further revision, preserving surface indexes.
    pub(crate) fn apply_organic_decay(
        &mut self,
        receipts: Vec<crate::world::OrganicDecayReceipt>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        let mut changes = Vec::with_capacity(receipts.len());
        for receipt in &receipts {
            assert_eq!(
                self.resources
                    .get(&receipt.wood)
                    .expect("planned donor")
                    .remaining_mass,
                receipt.wood_before
            );
            self.remove_surface_mass(receipt.wood, receipt.decomposed, receipt.at);
            let fungus = self
                .resources
                .get(&receipt.fungus)
                .expect("planned living mycelium");
            let mut plant = fungus.perennial.expect("planned perennial");
            assert_eq!(plant.root_reserve, receipt.root_before);
            assert_eq!(fungus.remaining_mass, receipt.fruit_before);
            let assimilated = receipt.assimilated();
            plant.root_reserve = plant
                .root_reserve
                .checked_add(assimilated)
                .expect("planned biomass headroom");
            plant.assimilated = plant
                .assimilated
                .checked_add(assimilated)
                .expect("bounded lifetime assimilation");
            changes.push((
                receipt.fungus,
                plant,
                fungus.remaining_mass,
                fungus.lifecycle,
                fungus.depleted_at,
            ));
        }
        self.apply_perennial_cycle(changes, next_revision);
        self.decomposition.extend(receipts);
    }

    /// The single-sweep cursor above requires the changes to arrive in the same
    /// ascending id order as the derived rooted view.
    fn assert_ascending_id_order(
        changes: &[(
            SurfaceResourceId,
            PerennialForage,
            Mass,
            SurfaceResourceLifecycle,
            Option<SimulationTick>,
        )],
    ) {
        assert!(
            changes.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "perennial changes must arrive in strictly ascending id order"
        );
    }

    fn remove_available_index(&mut self, position: VoxelCoord, resource: SurfaceResourceId) {
        let ids = self
            .available_by_position
            .get_mut(&position)
            .unwrap_or_else(|| {
                unreachable!("available surface parcel must appear in its position index")
            });
        assert!(ids.remove(&resource));
        if ids.is_empty() {
            self.available_by_position.remove(&position);
        }
    }
}

mod decomposition;
mod organic_history;
pub(crate) use organic_history::{OrganicTransfer, OrganicTransferAudit};
pub(super) mod validation;

pub use validation::SurfaceResourceValidationError;
pub(crate) use validation::validate_loaded_surface_resources;

#[cfg(test)]
#[path = "state/perennial_view_tests.rs"]
mod perennial_view_tests;
