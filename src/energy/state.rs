//! Owns persistent finite energy stores, embodied matter, identity, and revision state.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::core::quantity::{AggregateMass, Energy};
use crate::material::MaterialId;

use super::definitions::EnergyStoreDefinitionId;

mod record;

pub(super) use record::EnergyStoreUpgradeMutation;
pub use record::{EnergyStoreId, EnergyStoreRecord};

/// Persistent owner for finite energy stores and their monotonic identity/revision cursors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnergyState {
    revision: u64,
    next_store_id: u64,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    records: BTreeMap<EnergyStoreId, EnergyStoreRecord>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    combusted_matter: BTreeMap<MaterialId, AggregateMass>,
    #[serde(skip)]
    nonempty_stores_by_definition: BTreeMap<EnergyStoreDefinitionId, BTreeSet<EnergyStoreId>>,
}

impl EnergyState {
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            next_store_id: 1,
            records: BTreeMap::new(),
            combusted_matter: BTreeMap::new(),
            nonempty_stores_by_definition: BTreeMap::new(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub(crate) const fn next_store_id(&self) -> u64 {
        self.next_store_id
    }

    #[must_use]
    pub fn get_store(&self, id: EnergyStoreId) -> Option<&EnergyStoreRecord> {
        self.records.get(&id)
    }

    pub fn stores(&self) -> impl Iterator<Item = &EnergyStoreRecord> {
        self.records.values()
    }

    /// Iterates matter transferred into the terminal combustion-products boundary.
    ///
    /// Ash, smoke, and atmospheric chemistry are outside the current material model, so burned
    /// fuel remains explicitly conserved here instead of disappearing from world accounting.
    pub(crate) fn combusted_matter(
        &self,
    ) -> impl Iterator<Item = (MaterialId, AggregateMass)> + '_ {
        self.combusted_matter
            .iter()
            .map(|(material, mass)| (*material, *mass))
    }

    pub(crate) fn combusted_mass(&self, material: MaterialId) -> AggregateMass {
        self.combusted_matter
            .get(&material)
            .copied()
            .unwrap_or(AggregateMass::ZERO)
    }

    /// Iterates nonempty store IDs grouped by immutable definition in stable authored-ID order.
    pub(crate) fn nonempty_store_groups(
        &self,
    ) -> impl Iterator<Item = (EnergyStoreDefinitionId, &BTreeSet<EnergyStoreId>)> {
        self.nonempty_stores_by_definition
            .iter()
            .map(|(definition, stores)| (*definition, stores))
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        let mut by_definition = BTreeMap::<EnergyStoreDefinitionId, BTreeSet<EnergyStoreId>>::new();
        for (id, record) in &self.records {
            if !record.stored.is_zero() {
                by_definition
                    .entry(record.definition)
                    .or_default()
                    .insert(*id);
            }
        }
        self.nonempty_stores_by_definition = by_definition;
    }

    pub(super) fn assert_allocation_available(
        &self,
        record: &EnergyStoreRecord,
        next_store_id: u64,
        next_revision: u64,
    ) {
        assert_eq!(
            record.id.value(),
            self.next_store_id,
            "energy store allocation must consume the current identity cursor"
        );
        assert_eq!(
            self.next_store_id.checked_add(1),
            Some(next_store_id),
            "energy store allocation must advance the identity cursor exactly once"
        );
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "energy store allocation must advance the owner revision exactly once"
        );
        assert!(
            !self.records.contains_key(&record.id),
            "Runtime Invariant 4 (Index Uniqueness): energy store allocation replaced an existing record"
        );
    }

    pub(super) fn insert_store(
        &mut self,
        record: EnergyStoreRecord,
        next_store_id: u64,
        next_revision: u64,
    ) {
        self.assert_allocation_available(&record, next_store_id, next_revision);
        let id = record.id;
        let definition = record.definition;
        let nonempty = !record.stored.is_zero();
        let previous = self.records.insert(record.id, record);
        assert!(
            previous.is_none(),
            "prechecked energy store insertion unexpectedly replaced a record"
        );
        if nonempty {
            assert!(
                self.nonempty_stores_by_definition
                    .entry(definition)
                    .or_default()
                    .insert(id),
                "new nonempty energy store unexpectedly already existed in the nonempty index"
            );
        }
        self.next_store_id = next_store_id;
        self.revision = next_revision;
    }

    pub(super) fn add_stored_energy(&mut self, store: EnergyStoreId, energy: Energy) {
        let record = self.records.get_mut(&store).unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: energy sink {} disappeared before commit",
                store.value()
            )
        });
        let was_empty = record.stored.is_zero();
        let definition = record.definition;
        record.stored = record
            .stored
            .checked_add(energy)
            .unwrap_or_else(|| panic!("runtime invariant broken: energy sink overflowed"));
        if was_empty && !record.stored.is_zero() {
            assert!(
                self.nonempty_stores_by_definition
                    .entry(definition)
                    .or_default()
                    .insert(store),
                "runtime invariant broken: empty energy store was already indexed as nonempty"
            );
        }
    }

    pub(super) fn apply_combustion(
        &mut self,
        store: EnergyStoreId,
        energy: Energy,
        material: MaterialId,
        next_combusted_mass: AggregateMass,
        expected_revision: u64,
        next_revision: u64,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        let before = self.combusted_mass(material);
        assert!(next_combusted_mass > before);
        self.add_stored_energy(store, energy);
        self.combusted_matter.insert(material, next_combusted_mass);
        self.revision = next_revision;
    }

    pub(super) fn subtract_stored_energy(&mut self, store: EnergyStoreId, energy: Energy) {
        let record = self.records.get_mut(&store).unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: energy source {} disappeared before commit",
                store.value()
            )
        });
        let definition = record.definition;
        assert!(
            self.nonempty_stores_by_definition
                .get(&definition)
                .is_some_and(|stores| stores.contains(&store)),
            "runtime invariant broken: energy subtraction source is absent from nonempty index"
        );
        assert!(!record.stored.is_zero());
        record.stored = record
            .stored
            .checked_sub(energy)
            .unwrap_or_else(|| panic!("runtime invariant broken: prevalidated energy disappeared"));
        if record.stored.is_zero() {
            let stores = self
                .nonempty_stores_by_definition
                .get_mut(&definition)
                .unwrap_or_else(|| {
                    panic!("runtime invariant broken: nonempty definition index disappeared")
                });
            assert!(
                stores.remove(&store),
                "runtime invariant broken: emptied energy store was missing from nonempty index"
            );
            if stores.is_empty() {
                self.nonempty_stores_by_definition.remove(&definition);
            }
        }
    }

    /// Settles one physically coupled shaft transfer; the difference is dissipated
    /// into bearing and shaft friction rather than a fictional energy store.
    pub(super) fn transfer_line_energy(
        &mut self,
        source: EnergyStoreId,
        destination: EnergyStoreId,
        drawn: Energy,
        delivered: Energy,
    ) {
        assert_ne!(source, destination);
        assert!(!delivered.is_zero() && delivered <= drawn);
        self.subtract_stored_energy(source, drawn);
        self.add_stored_energy(destination, delivered);
    }

    pub(super) fn assert_upgrade_available(
        &self,
        mutation: &EnergyStoreUpgradeMutation,
        expected_revision: u64,
        next_revision: u64,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        assert!(
            !mutation.additions.is_empty(),
            "energy-store upgrade additions must be nonempty"
        );
        let record = self.records.get(&mutation.store).unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: energy store {} disappeared before upgrade",
                mutation.store.value()
            )
        });
        assert_eq!(record.definition, mutation.expected_definition);
        assert_eq!(record.stored, mutation.expected_stored);
        assert_eq!(record.embodied_mass(), mutation.expected_embodied_mass);
    }

    /// Applies one additive energy-store upgrade without replacing runtime identity.
    pub(super) fn apply_upgrade(
        &mut self,
        mutation: EnergyStoreUpgradeMutation,
        expected_revision: u64,
        next_revision: u64,
    ) {
        self.assert_upgrade_available(&mutation, expected_revision, next_revision);
        let record = self
            .records
            .get_mut(&mutation.store)
            .unwrap_or_else(|| unreachable!("energy-store upgrade record was prechecked"));
        record.definition = mutation.target_definition;
        record.embodied_material.extend(mutation.additions);
        // Keep the existing charge, migrating its derived definition index.
        if !mutation.expected_stored.is_zero() {
            let prior = self
                .nonempty_stores_by_definition
                .get_mut(&mutation.expected_definition)
                .expect("charged upgrade base is indexed");
            assert!(prior.remove(&mutation.store));
            if prior.is_empty() {
                self.nonempty_stores_by_definition
                    .remove(&mutation.expected_definition);
            }
            assert!(
                self.nonempty_stores_by_definition
                    .entry(mutation.target_definition)
                    .or_default()
                    .insert(mutation.store)
            );
        }
        self.revision = next_revision;
    }

    pub(super) fn assert_removal_available(
        &self,
        store: EnergyStoreId,
        expected_revision: u64,
        next_revision: u64,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        let record = self.records.get(&store).unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: energy store {} disappeared before disassembly",
                store.value()
            )
        });
        assert_eq!(record.stored, Energy::ZERO);
    }

    /// Removes one prevalidated empty energy store without rewinding its ID cursor.
    pub(super) fn remove_store(
        &mut self,
        store: EnergyStoreId,
        expected_revision: u64,
        next_revision: u64,
    ) {
        self.assert_removal_available(store, expected_revision, next_revision);
        let definition = self
            .records
            .get(&store)
            .unwrap_or_else(|| unreachable!("removable energy store was prechecked"))
            .definition;
        assert!(
            self.nonempty_stores_by_definition
                .get(&definition)
                .is_none_or(|stores| !stores.contains(&store)),
            "runtime invariant broken: empty removable store remains indexed as nonempty"
        );
        assert!(self.records.remove(&store).is_some());
        self.revision = next_revision;
    }

    pub(super) fn apply_revision(&mut self, next_revision: u64) {
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "energy revision must advance exactly once per canonical mutation batch"
        );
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

pub use validation::EnergyValidationError;
pub(crate) use validation::validate_loaded_energy;
