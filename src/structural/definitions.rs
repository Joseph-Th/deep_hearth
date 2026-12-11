//! Defines immutable structural response profiles and load modes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Normalization scale for structural utilization and retained-capacity fractions.
pub const STRUCTURAL_PARTS_PER_MILLION: u32 = crate::core::arithmetic::NORMALIZED_PARTS_PER_MILLION;

/// Stable authored identifier for one structural response profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StructuralProfileId(u32);

impl StructuralProfileId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "structural profile id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Material-strength axis used by one member under its modeled load path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum StructuralLoadMode {
    Compression,
    Tension,
}

/// Immutable authored mapping from physical strength to readable warning and damage behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuralProfileDefinition {
    id: StructuralProfileId,
    name: String,
    load_mode: StructuralLoadMode,
    strained_at_ppm: u32,
    cracking_at_ppm: u32,
    cracked_capacity_ppm: u32,
    capacity_ceiling: Option<crate::core::quantity::Force>,
}

impl StructuralProfileDefinition {
    #[must_use]
    pub fn new(
        id: StructuralProfileId,
        name: impl Into<String>,
        load_mode: StructuralLoadMode,
        strained_at_ppm: u32,
        cracking_at_ppm: u32,
        cracked_capacity_ppm: u32,
    ) -> Self {
        let name = name.into();
        assert!(
            !name.trim().is_empty(),
            "structural profile name must not be empty"
        );
        assert!(
            strained_at_ppm > 0 && strained_at_ppm < cracking_at_ppm,
            "structural profile strained threshold must be positive and below cracking threshold"
        );
        assert!(
            cracking_at_ppm <= STRUCTURAL_PARTS_PER_MILLION,
            "structural profile cracking threshold exceeds normalized strength"
        );
        assert!(
            cracking_at_ppm < cracked_capacity_ppm
                && cracked_capacity_ppm < STRUCTURAL_PARTS_PER_MILLION,
            "structural profile cracked capacity must leave a nonzero damaged range between cracking and pristine strength"
        );
        Self {
            id,
            name,
            load_mode,
            strained_at_ppm,
            cracking_at_ppm,
            cracked_capacity_ppm,
            capacity_ceiling: None,
        }
    }

    #[must_use]
    pub fn with_capacity_ceiling(mut self, ceiling: crate::core::quantity::Force) -> Self {
        assert!(
            !ceiling.is_zero(),
            "authored capacity ceiling must be positive"
        );
        self.capacity_ceiling = Some(ceiling);
        self
    }

    #[must_use]
    pub const fn capacity_ceiling(&self) -> Option<crate::core::quantity::Force> {
        self.capacity_ceiling
    }

    #[must_use]
    pub const fn id(&self) -> StructuralProfileId {
        self.id
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn load_mode(&self) -> StructuralLoadMode {
        self.load_mode
    }

    #[must_use]
    pub const fn strained_at_ppm(&self) -> u32 {
        self.strained_at_ppm
    }

    #[must_use]
    pub const fn cracking_at_ppm(&self) -> u32 {
        self.cracking_at_ppm
    }

    #[must_use]
    pub const fn cracked_capacity_ppm(&self) -> u32 {
        self.cracked_capacity_ppm
    }
}

#[cfg(test)]
#[path = "definitions_tests.rs"]
mod tests;

/// Immutable deterministic structural-profile lookup table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructuralRegistry {
    definitions: BTreeMap<StructuralProfileId, StructuralProfileDefinition>,
}

impl StructuralRegistry {
    pub(crate) fn new(definitions: impl IntoIterator<Item = StructuralProfileDefinition>) -> Self {
        let mut by_id = BTreeMap::new();
        for definition in definitions {
            let id = definition.id();
            assert!(
                by_id.insert(id, definition).is_none(),
                "duplicate structural profile id {}",
                id.value()
            );
        }
        Self { definitions: by_id }
    }

    #[must_use]
    pub fn get_profile(&self, id: StructuralProfileId) -> Option<&StructuralProfileDefinition> {
        self.definitions.get(&id)
    }
}
