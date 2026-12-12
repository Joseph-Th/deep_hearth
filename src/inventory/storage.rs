//! Immutable material-backed storage-enclosure definitions.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::time::TickSpan;
use crate::material::{MaterialAssemblyProfile, MaterialPhase, MaterialRegistry};
use crate::survival::SurvivalExertion;

use super::{AMBIENT_PRESERVATION_MULTIPLIER_PPM, StockpileStorageProfile};

/// Stable authored identity for one constructible stockpile enclosure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StorageDefinitionId(u32);

impl StorageDefinitionId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "storage definition id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Authored physical enclosure that gives a stockpile bounded capacity and a storage environment.
///
/// Ventilated bulk stores may leave food aging at the ambient rate, while
/// joined, sealed enclosures can provide longer preservation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageDefinition {
    id: StorageDefinitionId,
    name: &'static str,
    maximum_stockpile_capacity: Mass,
    storage_profile: StockpileStorageProfile,
    assembly_profile: MaterialAssemblyProfile,
    dismantle_duration: TickSpan,
    dismantle_exertion: SurvivalExertion,
    residual_only: bool,
    ore_only: bool,
}

impl StorageDefinition {
    #[must_use]
    pub fn new(
        id: StorageDefinitionId,
        name: &'static str,
        maximum_stockpile_capacity: Mass,
        storage_profile: StockpileStorageProfile,
        assembly_profile: MaterialAssemblyProfile,
        dismantle_duration: TickSpan,
        dismantle_exertion: SurvivalExertion,
    ) -> Self {
        assert!(
            !name.trim().is_empty(),
            "storage definition name must not be empty"
        );
        assert!(
            !maximum_stockpile_capacity.is_zero(),
            "storage definition maximum capacity must be nonzero"
        );
        storage_profile
            .validate()
            .unwrap_or_else(|error| panic!("storage definition has invalid profile: {error}"));
        // Liquid-only vessels are legitimate enclosures, but they cannot
        // preserve food or mix solid and molten material. Dismantling already
        // validates every remaining lot against the restored dry profile and
        // rejects reserved inbound matter, so a vessel must first be emptied.
        assert!(
            !storage_profile.can_store_phase(MaterialPhase::Liquid)
                || (!storage_profile.can_store_phase(MaterialPhase::Solid)
                    && storage_profile.preservation_multiplier_ppm()
                        == AMBIENT_PRESERVATION_MULTIPLIER_PPM),
            "liquid enclosures must be dedicated non-preserving vessels"
        );
        assert!(
            storage_profile.preservation_multiplier_ppm() >= AMBIENT_PRESERVATION_MULTIPLIER_PPM,
            "constructible storage cannot shorten ambient shelf life"
        );
        assert!(
            !assembly_profile.input_mass().is_zero(),
            "constructible storage must embody nonzero construction matter"
        );
        assert!(
            dismantle_duration != TickSpan::ZERO,
            "storage dismantling duration must be nonzero"
        );
        dismantle_exertion.assert_active_player_work();
        Self {
            id,
            name,
            maximum_stockpile_capacity,
            storage_profile,
            assembly_profile,
            dismantle_duration,
            dismantle_exertion,
            residual_only: false,
            ore_only: false,
        }
    }

    /// Marks a purpose-built containment site for physical solid residue, not general provisions.
    /// Its non-preserving ambient environment is appropriate for spoil, chips and scrap.
    #[must_use]
    pub fn with_residual_only(mut self) -> Self {
        assert!(
            !self.residual_only
                && !self.ore_only
                && self.storage_profile.can_store_phase(MaterialPhase::Solid)
        );
        self.residual_only = true;
        self
    }

    /// Dedicated dry feedstock storage, excluding finished metal and waste.
    #[must_use]
    pub fn with_ore_only(mut self) -> Self {
        assert!(
            !self.residual_only
                && !self.ore_only
                && self.storage_profile.can_store_phase(MaterialPhase::Solid)
        );
        self.ore_only = true;
        self
    }

    #[must_use]
    pub const fn ore_only(&self) -> bool {
        self.ore_only
    }

    #[must_use]
    pub const fn residual_only(&self) -> bool {
        self.residual_only
    }

    /// A shared read-only label for client storage choices.
    #[must_use]
    pub const fn contents_restriction_label(&self) -> &'static str {
        if self.ore_only {
            " | ore, crushed feed, concentrate only"
        } else if self.residual_only {
            " | residue only"
        } else {
            ""
        }
    }

    #[must_use]
    pub const fn id(&self) -> StorageDefinitionId {
        self.id
    }

    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    #[must_use]
    pub const fn maximum_stockpile_capacity(&self) -> Mass {
        self.maximum_stockpile_capacity
    }

    #[must_use]
    pub const fn storage_profile(&self) -> StockpileStorageProfile {
        self.storage_profile
    }

    #[must_use]
    pub const fn assembly_profile(&self) -> &MaterialAssemblyProfile {
        &self.assembly_profile
    }

    #[must_use]
    pub const fn dismantle_duration(&self) -> TickSpan {
        self.dismantle_duration
    }

    #[must_use]
    pub const fn dismantle_exertion(&self) -> SurvivalExertion {
        self.dismantle_exertion
    }
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;

/// Immutable authored storage definitions keyed by stable identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageRegistry {
    definitions: BTreeMap<StorageDefinitionId, StorageDefinition>,
}

impl StorageRegistry {
    #[must_use]
    pub fn new(definitions: impl IntoIterator<Item = StorageDefinition>) -> Self {
        let mut by_id = BTreeMap::new();
        for definition in definitions {
            let id = definition.id();
            assert!(
                by_id.insert(id, definition).is_none(),
                "duplicate storage definition id {}",
                id.value()
            );
        }
        Self { definitions: by_id }
    }

    #[must_use]
    pub fn get(&self, id: StorageDefinitionId) -> Option<&StorageDefinition> {
        self.definitions.get(&id)
    }

    pub fn definitions(&self) -> impl Iterator<Item = &StorageDefinition> {
        self.definitions.values()
    }

    pub(crate) fn validate_references(&self, materials: &MaterialRegistry) {
        for definition in self.definitions.values() {
            definition
                .assembly_profile()
                .validate_infrastructure_references(materials)
                .unwrap_or_else(|error| {
                    panic!(
                        "storage definition {} has invalid construction material: {error:?}",
                        definition.id().value()
                    )
                });
        }
    }
}
