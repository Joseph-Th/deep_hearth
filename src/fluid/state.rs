//! Owns persistent finite fluid stores, contents, support assignment, and identity/revision state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Mass, Temperature, Volume};
use crate::core::time::SimulationTick;
use crate::inventory::ConsumedMaterialTrace;
use crate::spatial::VoxelCoord;
use crate::structural::{
    StructuralElementId, apply_support_index_change, assert_support_index_change_available,
};

use super::definitions::FluidDefinitionId;

/// Persistent identity of one finite runtime fluid store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FluidStoreId(u64);

impl FluidStoreId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        assert!(value != 0, "fluid store id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u64 {
        self.0
    }
}

/// Homogeneous contents of one finite store.
///
/// Temperature is retained because merging different thermal states without a heat-balance
/// resolver would create or destroy modeled sensible heat. Empty stores use `None` rather than a
/// zero-volume fluid identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FluidContents {
    pub(super) fluid: FluidDefinitionId,
    pub(super) volume: Volume,
    pub(super) temperature: Temperature,
}

impl FluidContents {
    #[must_use]
    pub const fn fluid(self) -> FluidDefinitionId {
        self.fluid
    }

    #[must_use]
    pub const fn volume(self) -> Volume {
        self.volume
    }

    #[must_use]
    pub const fn temperature(self) -> Temperature {
        self.temperature
    }
}

/// Authoritative runtime state for one finite fluid store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FluidStoreRecord {
    pub(super) id: FluidStoreId,
    pub(super) capacity: Volume,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) contents: Option<FluidContents>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) supported_by: Option<StructuralElementId>,
    pub(super) created_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) jar_body: Option<Vec<ConsumedMaterialTrace>>,
}

impl FluidStoreRecord {
    /// The vessel body is embodied in fluid custody, not in the water volume.
    pub fn jar_body(&self) -> Option<&[ConsumedMaterialTrace]> {
        self.jar_body.as_deref()
    }

    #[must_use]
    pub const fn is_water_jar(&self) -> bool {
        self.jar_body.is_some()
    }

    /// The embodied material identifies the vessel without duplicating custody.
    pub fn is_stone_water_jar(&self) -> bool {
        self.jar_body()
            .and_then(|body| body.first())
            .is_some_and(|trace| {
                trace.profile().commodity() == super::water_jar::STONE_WATER_JAR_BODY
            })
    }

    /// Small stone vessel, distinct from the extendable full-size crock.
    pub fn is_travel_water_jar(&self) -> bool {
        self.jar_body()
            .and_then(|body| body.first())
            .is_some_and(|trace| {
                trace.profile().commodity() == super::water_jar::TRAVEL_WATER_JAR_BODY
            })
    }

    /// Wide-mouth stationary stone vessel, distinct from the extendable bank.
    pub fn is_rain_basin(&self) -> bool {
        self.jar_body()
            .and_then(|body| body.first())
            .is_some_and(|trace| trace.profile().commodity() == super::water_jar::RAIN_BASIN_BODY)
    }

    /// A material-backed stationary reservoir rather than a portable jar.
    #[must_use]
    pub fn is_stone_water_bank(&self) -> bool {
        self.is_stone_water_jar() && self.capacity() > super::water_jar::WATER_JAR_CAPACITY
    }

    pub fn jar_body_mass(&self) -> Option<Mass> {
        crate::inventory::checked_consumed_material_mass(self.jar_body()?)
    }

    pub fn jar_reserved_mass(&self) -> Option<Mass> {
        self.jar_body_mass()?
            .checked_add(Mass::from_milligrams(self.capacity().microliters()))
    }

    /// Actual carried jar load. Water has exactly one mg per microliter in this model.
    #[must_use]
    pub fn jar_loaded_mass(&self) -> Option<Mass> {
        self.jar_body_mass()?
            .checked_add(Mass::from_milligrams(self.stored_volume().microliters()))
    }

    #[must_use]
    pub const fn id(&self) -> FluidStoreId {
        self.id
    }

    #[must_use]
    pub const fn capacity(&self) -> Volume {
        self.capacity
    }

    #[must_use]
    pub const fn contents(&self) -> Option<FluidContents> {
        self.contents
    }

    #[must_use]
    pub const fn stored_volume(&self) -> Volume {
        match self.contents {
            Some(contents) => contents.volume,
            None => Volume::ZERO,
        }
    }

    /// Returns the structural member carrying this store's fluid weight, if assigned.
    #[must_use]
    pub const fn supported_by(&self) -> Option<StructuralElementId> {
        self.supported_by
    }

    #[must_use]
    pub const fn created_at(&self) -> SimulationTick {
        self.created_at
    }
}

/// Finite soil water beneath one generated surface pocket, including its retained temperature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpringSoilWater {
    pub(crate) position: VoxelCoord,
    pub(crate) soaked: Volume,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(crate) soaked_temperature: Option<Temperature>,
    /// Liquid withdrawn into the local root zone, unavailable until discharge.
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(crate) root_zone: Option<FluidContents>,
    /// Liquid retained in the actual second soil horizon below the basin.
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(crate) deep_soil: Option<FluidContents>,
    /// Frozen water equivalent at the melting point, unavailable to drinking or roots.
    pub(crate) snowpack: Volume,
    /// Cumulative admitted snowfall. The difference from snowpack is cumulative melt.
    pub(crate) snow_received_ul: u128,
    /// Cumulative liquid withdrawals funding woodland growth, not another volume owner.
    pub(crate) woodland_withdrawn_ul: u128,
}

/// The jointly settled surface and subsurface state of one natural spring.
/// Only the natural-water planner constructs these prechecked changes.
pub(crate) struct SpringSoilExchange {
    pub(crate) store: FluidStoreId,
    pub(crate) surface: Option<FluidContents>,
    pub(crate) soaked: Volume,
    pub(crate) soaked_temperature: Option<Temperature>,
    pub(crate) root_zone: Option<FluidContents>,
    pub(crate) deep_soil: Option<FluidContents>,
    pub(crate) woodland_withdrawn_ul: u128,
    pub(super) rain_received: Option<FluidContents>,
    pub(super) snowpack: Volume,
    pub(super) snow_received_ul: u128,
    pub(super) snow_melted: Volume,
}

fn water_volume(contents: Option<FluidContents>) -> u128 {
    u128::from(
        contents
            .map_or(Volume::ZERO, FluidContents::volume)
            .microliters(),
    )
}

fn water_moment(contents: Option<FluidContents>) -> u128 {
    contents.map_or(0, |water| {
        u128::from(water.volume().microliters()) * u128::from(water.temperature().millikelvin())
    })
}

/// Equal liquid identity and density make volume and volume-temperature
/// moment sufficient to conserve both mass and sensible/latent heat.
fn assert_spring_exchange(
    record: &FluidStoreRecord,
    soil: &SpringSoilWater,
    change: &SpringSoilExchange,
) {
    let snowfall = change
        .snow_received_ul
        .checked_sub(soil.snow_received_ul)
        .expect("snow receipts are monotonic");
    assert_eq!(
        u128::from(soil.snowpack.microliters()) + snowfall,
        u128::from(change.snowpack.microliters()) + u128::from(change.snow_melted.microliters()),
        "snow custody must balance"
    );
    let before = [
        record.contents,
        soil.root_zone,
        soil.deep_soil,
        soil.soaked_temperature.map(|temperature| FluidContents {
            fluid: crate::content::FLUID_WATER,
            volume: soil.soaked,
            temperature,
        }),
        change.rain_received,
        (!change.snow_melted.is_zero()).then_some(FluidContents {
            fluid: crate::content::FLUID_WATER,
            volume: change.snow_melted,
            temperature: crate::content::WATER_MELTING_POINT,
        }),
    ];
    let after = [
        change.surface,
        change.root_zone,
        change.deep_soil,
        change.soaked_temperature.map(|temperature| FluidContents {
            fluid: crate::content::FLUID_WATER,
            volume: change.soaked,
            temperature,
        }),
    ];
    assert_eq!(
        before.into_iter().map(water_volume).sum::<u128>(),
        after.into_iter().map(water_volume).sum::<u128>(),
        "spring exchange must preserve custody plus rainfall"
    );
    assert_eq!(
        before.into_iter().map(water_moment).sum::<u128>(),
        after.into_iter().map(water_moment).sum::<u128>(),
        "spring exchange must preserve exact water heat plus incoming rainfall heat"
    );
}

/// Persistent owner for finite fluid stores and monotonic identity/revision cursors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FluidState {
    revision: u64,
    next_store_id: u64,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    records: BTreeMap<FluidStoreId, FluidStoreRecord>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    pub(crate) spring_soil: BTreeMap<FluidStoreId, SpringSoilWater>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    pub(super) rain_collectors: BTreeMap<FluidStoreId, SimulationTick>,
    rainwater_received_ul: u128,
    #[serde(skip)]
    stores_by_support: BTreeMap<StructuralElementId, BTreeSet<FluidStoreId>>,
}

impl FluidState {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            next_store_id: 1,
            records: BTreeMap::new(),
            spring_soil: BTreeMap::new(),
            rain_collectors: BTreeMap::new(),
            rainwater_received_ul: 0,
            stores_by_support: BTreeMap::new(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub(super) const fn next_store_id(&self) -> u64 {
        self.next_store_id
    }

    #[must_use]
    pub fn get_store(&self, id: FluidStoreId) -> Option<&FluidStoreRecord> {
        self.records.get(&id)
    }

    pub fn stores(&self) -> impl Iterator<Item = &FluidStoreRecord> {
        self.records.values()
    }

    /// Total water admitted from the external precipitation boundary, not additional custody.
    #[must_use]
    pub const fn rainwater_received_ul(&self) -> u128 {
        self.rainwater_received_ul
    }

    #[must_use]
    pub fn collects_rain(&self, id: FluidStoreId) -> bool {
        self.rain_collectors.contains_key(&id)
    }

    pub(crate) fn has_rain_collectors(&self) -> bool {
        !self.rain_collectors.is_empty()
    }

    pub(super) fn set_rain_collection(
        &mut self,
        store: FluidStoreId,
        enabled: bool,
        at: SimulationTick,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(
            self.records
                .get(&store)
                .is_some_and(FluidStoreRecord::is_water_jar)
        );
        if enabled {
            assert!(self.rain_collectors.insert(store, at).is_none());
        } else {
            assert!(self.rain_collectors.remove(&store).is_some());
        }
        self.revision = next_revision;
    }

    pub(crate) fn spring_soil(&self) -> impl Iterator<Item = (FluidStoreId, SpringSoilWater)> + '_ {
        self.spring_soil.iter().map(|(id, record)| (*id, *record))
    }

    /// Natural spring identity survives complete withdrawal of its standing water.
    #[must_use]
    pub(crate) fn is_natural_spring(&self, store: FluidStoreId) -> bool {
        self.spring_soil.contains_key(&store)
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        let mut stores_by_support = BTreeMap::<StructuralElementId, BTreeSet<FluidStoreId>>::new();
        for (store, record) in &self.records {
            if let Some(support) = record.supported_by {
                stores_by_support.entry(support).or_default().insert(*store);
            }
        }
        self.stores_by_support = stores_by_support;
    }

    /// Atomically inserts one validated finite store and advances identity and revision cursors.
    pub(super) fn insert_store(
        &mut self,
        record: FluidStoreRecord,
        next_store_id: u64,
        next_revision: u64,
    ) {
        assert_eq!(
            record.id.value(),
            self.next_store_id,
            "fluid store allocation must consume the current identity cursor"
        );
        assert_eq!(
            self.next_store_id.checked_add(1),
            Some(next_store_id),
            "fluid store allocation must advance the identity cursor exactly once"
        );
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "fluid store allocation must advance the owner revision exactly once"
        );
        assert!(
            !self.records.contains_key(&record.id),
            "Runtime Invariant 4 (Index Uniqueness): fluid store allocation replaced an existing record"
        );
        let previous = self.records.insert(record.id, record);
        assert!(
            previous.is_none(),
            "prechecked fluid store insertion unexpectedly replaced a record"
        );
        self.next_store_id = next_store_id;
        self.revision = next_revision;
    }

    #[must_use]
    pub(crate) fn is_pristine_generation_state(&self) -> bool {
        self.revision == 0
            && self.next_store_id == 1
            && self.records.is_empty()
            && self.spring_soil.is_empty()
            && self.rain_collectors.is_empty()
            && self.rainwater_received_ul == 0
    }

    /// Append a prevalidated body without changing liquid custody or location.
    pub(super) fn apply_jar_extension(
        &mut self,
        store: FluidStoreId,
        capacity: Volume,
        additions: Vec<ConsumedMaterialTrace>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let record = self.records.get_mut(&store).expect("validated vessel");
        assert!(record.is_stone_water_jar());
        assert_eq!(
            record
                .capacity
                .checked_add(super::water_jar::WATER_JAR_CAPACITY),
            Some(capacity)
        );
        assert!(capacity <= super::water_jar::STONE_WATER_BANK_CAPACITY);
        record.capacity = capacity;
        record
            .jar_body
            .as_mut()
            .expect("validated body")
            .extend(additions);
        self.revision = next_revision;
    }

    /// Detach prevalidated body stock while retaining liquid and location.
    pub(super) fn apply_jar_reduction(
        &mut self,
        store: FluidStoreId,
        capacity: Volume,
        retained: Vec<ConsumedMaterialTrace>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let record = self.records.get_mut(&store).expect("validated vessel");
        assert!(record.is_stone_water_bank());
        assert_eq!(
            capacity.checked_add(super::water_jar::WATER_JAR_CAPACITY),
            Some(record.capacity)
        );
        assert!(record.stored_volume() <= capacity);
        record.capacity = capacity;
        record.jar_body = Some(retained);
        self.revision = next_revision;
    }

    /// Remove a prevalidated empty water jar, retaining the monotonic ID cursor.
    pub(super) fn remove_empty_jar(&mut self, store: FluidStoreId, next_revision: u64) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let record = self.records.remove(&store).expect("validated jar exists");
        assert!(
            record.is_water_jar() && record.contents.is_none() && record.supported_by.is_none()
        );
        assert!(!self.spring_soil.contains_key(&store));
        let _ = self.rain_collectors.remove(&store);
        self.revision = next_revision;
    }

    /// Batch natural-water creation consumes all IDs with one reserved revision.
    pub(crate) fn insert_generated_batch(
        &mut self,
        records: Vec<FluidStoreRecord>,
        spring_sites: &[(FluidStoreId, VoxelCoord)],
        next_store_id: u64,
        next_revision: u64,
    ) {
        assert!(!records.is_empty());
        assert_eq!(records.len(), spring_sites.len());
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert_eq!(
            self.next_store_id.checked_add(records.len() as u64),
            Some(next_store_id)
        );
        for (index, record) in records.into_iter().enumerate() {
            assert_eq!(record.id.value(), self.next_store_id + index as u64);
            let (spring_id, position) = spring_sites[index];
            assert_eq!(record.id, spring_id);
            assert!(
                self.spring_soil
                    .insert(
                        spring_id,
                        SpringSoilWater {
                            position,
                            soaked: Volume::ZERO,
                            soaked_temperature: None,
                            root_zone: None,
                            deep_soil: None,
                            woodland_withdrawn_ul: 0,
                            snowpack: Volume::ZERO,
                            snow_received_ul: 0,
                        },
                    )
                    .is_none()
            );
            assert!(self.records.insert(record.id, record).is_none());
        }
        self.next_store_id = next_store_id;
        self.revision = next_revision;
    }

    /// Exchange a finite batch of shallow soil and standing water under one
    /// fluid revision. All volume and temperature projections were checked before mutation.
    pub(crate) fn apply_spring_soil_exchange(
        &mut self,
        changes: Vec<SpringSoilExchange>,
        next_revision: u64,
    ) {
        self.apply_natural_water_exchange(
            changes,
            Vec::new(),
            self.rainwater_received_ul,
            next_revision,
        );
    }

    pub(super) fn apply_natural_water_exchange(
        &mut self,
        changes: Vec<SpringSoilExchange>,
        rainfall: Vec<(FluidStoreId, FluidContents)>,
        received: u128,
        next_revision: u64,
    ) {
        assert!(!changes.is_empty() || !rainfall.is_empty());
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        let mut admitted = self.rainwater_received_ul;
        for (store, contents) in rainfall {
            assert!(self.rain_collectors.contains_key(&store));
            let record = self.records.get_mut(&store).expect("prechecked collector");
            let increment = contents
                .volume()
                .checked_sub(record.stored_volume())
                .expect("rain only adds water");
            assert!(!increment.is_zero() && contents.volume() <= record.capacity());
            admitted = admitted
                .checked_add(u128::from(increment.microliters()))
                .expect("prechecked rain receipt headroom");
            record.contents = Some(contents);
        }
        for change in changes {
            admitted = admitted
                .checked_add(water_volume(change.rain_received))
                .expect("prechecked rainfall receipt");
            let soil = self
                .spring_soil
                .get_mut(&change.store)
                .expect("preplanned natural source");
            let record = self
                .records
                .get_mut(&change.store)
                .expect("preplanned natural store");
            assert_spring_exchange(record, soil, &change);
            soil.soaked = change.soaked;
            soil.soaked_temperature = change.soaked_temperature;
            soil.root_zone = change.root_zone;
            soil.deep_soil = change.deep_soil;
            soil.woodland_withdrawn_ul = change.woodland_withdrawn_ul;
            soil.snowpack = change.snowpack;
            soil.snow_received_ul = change.snow_received_ul;
            record.contents = change.surface;
        }
        assert_eq!(received, admitted);
        self.rainwater_received_ul = received;
        self.revision = next_revision;
    }

    /// Applies one validated egress final contents under one owner revision advance.
    pub(super) fn apply_egress_contents(
        &mut self,
        store: FluidStoreId,
        contents: Option<FluidContents>,
        next_revision: u64,
    ) {
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "fluid egress must advance the owner revision exactly once"
        );
        let Some(record) = self.records.get_mut(&store) else {
            unreachable!(
                "validated fluid egress source cannot disappear without a revision change"
            );
        };
        record.contents = contents;
        self.revision = next_revision;
    }

    /// Atomically changes both ends of a local decant under one fluid-owner revision.
    pub(super) fn apply_store_transfer(
        &mut self,
        source: FluidStoreId,
        source_after: Option<FluidContents>,
        destination: FluidStoreId,
        destination_after: FluidContents,
        next_revision: u64,
    ) {
        assert_ne!(
            source, destination,
            "fluid transfer must have distinct endpoints"
        );
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(self.records.contains_key(&source) && self.records.contains_key(&destination));
        self.records.get_mut(&source).unwrap().contents = source_after;
        self.records.get_mut(&destination).unwrap().contents = Some(destination_after);
        self.revision = next_revision;
    }

    /// Iterates fluid stores assigned to one structural support in stable store-ID order.
    pub(crate) fn supported_stores(
        &self,
        support: StructuralElementId,
    ) -> impl Iterator<Item = FluidStoreId> + '_ {
        self.stores_by_support
            .get(&support)
            .into_iter()
            .flat_map(|stores| stores.iter().copied())
    }

    pub(super) fn assert_support_change_available(
        &self,
        store: FluidStoreId,
        before: Option<StructuralElementId>,
        after: Option<StructuralElementId>,
        next_revision: u64,
    ) {
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "validated fluid support change must advance the owner revision exactly once"
        );
        let record = match self.records.get(&store) {
            Some(record) => record,
            None => panic!(
                "runtime invariant broken: fluid store {} disappeared during support update",
                store.value()
            ),
        };
        assert_eq!(
            record.supported_by, before,
            "runtime invariant broken: fluid store support record disagrees with support index"
        );
        assert_support_index_change_available(&self.stores_by_support, store, before, after);
    }

    pub(super) fn apply_support_change(
        &mut self,
        store: FluidStoreId,
        before: Option<StructuralElementId>,
        after: Option<StructuralElementId>,
        next_revision: u64,
    ) {
        self.assert_support_change_available(store, before, after, next_revision);
        apply_support_index_change(&mut self.stores_by_support, store, before, after);
        let record = match self.records.get_mut(&store) {
            Some(record) => record,
            None => unreachable!("fluid support record was prechecked before index mutation"),
        };
        record.supported_by = after;
        self.revision = next_revision;
    }

    pub(crate) fn has_valid_id_cursor(&self) -> bool {
        self.next_store_id != 0
            && self
                .records
                .keys()
                .next_back()
                .is_none_or(|largest| largest.value() < self.next_store_id)
    }
}

mod validation;

pub use validation::FluidValidationError;
pub(crate) use validation::{
    validate_loaded_fluid, validate_loaded_natural_spring_locations,
    validate_loaded_water_jar_custody,
};
