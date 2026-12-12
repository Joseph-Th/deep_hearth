//! Durable equipment identity, record schema, operation traces, and owner-local mutation payloads.

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::time::SimulationTick;
use crate::inventory::ConsumedMaterialTrace;
use crate::maintenance::Condition;
use crate::structural::StructuralElementId;

use crate::equipment::definitions::EquipmentDefinitionId;

/// Persistent identifier for one runtime equipment record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EquipmentId(u32);

impl EquipmentId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "equipment id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Complete owner-local payload for one prevalidated additive equipment upgrade.
pub(in crate::equipment) struct EquipmentUpgradeMutation {
    pub(in crate::equipment) equipment: EquipmentId,
    pub(in crate::equipment) expected_definition: EquipmentDefinitionId,
    pub(in crate::equipment) target_definition: EquipmentDefinitionId,
    pub(in crate::equipment) expected_embodied_mass: Mass,
    pub(in crate::equipment) target_embodied_mass: Mass,
    pub(in crate::equipment) additions: Vec<ConsumedMaterialTrace>,
}

/// Complete owner-local payload for one prevalidated embodied-component service.
pub(in crate::equipment) struct EquipmentComponentMaintenanceMutation {
    pub(in crate::equipment) equipment: EquipmentId,
    pub(in crate::equipment) component: crate::material::CommodityKey,
    pub(in crate::equipment) condition_before: Condition,
    pub(in crate::equipment) replacement: Vec<ConsumedMaterialTrace>,
    pub(in crate::equipment) admission: EquipmentMaintenanceAdmission,
}

/// Durable receipt that one exact maintenance material exchange reached equipment authority.
///
/// The receipt remains as history after service completes or is interrupted. Active maintenance
/// binds to its unique equipment revision so trusted-load replay can distinguish legitimately paid
/// work from a work record grafted onto pre-admission state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EquipmentMaintenanceAdmission {
    equipment_revision: u64,
    condition_before: Condition,
    condition_after: Condition,
    admitted_at: SimulationTick,
}

impl EquipmentMaintenanceAdmission {
    pub(crate) const fn new(
        equipment_revision: u64,
        condition_before: Condition,
        condition_after: Condition,
        admitted_at: SimulationTick,
    ) -> Self {
        Self {
            equipment_revision,
            condition_before,
            condition_after,
            admitted_at,
        }
    }

    pub(crate) const fn equipment_revision(self) -> u64 {
        self.equipment_revision
    }

    pub(crate) const fn condition_before(self) -> Condition {
        self.condition_before
    }

    pub(crate) const fn condition_after(self) -> Condition {
        self.condition_after
    }

    pub(crate) const fn admitted_at(self) -> SimulationTick {
        self.admitted_at
    }
}

/// Persistent mutable state of one maintainable equipment instance.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentRecord {
    pub(in crate::equipment) id: EquipmentId,
    pub(in crate::equipment) definition: EquipmentDefinitionId,
    pub(in crate::equipment) condition: Condition,
    pub(in crate::equipment) embodied_mass: Mass,
    pub(in crate::equipment) embodied_material: Vec<ConsumedMaterialTrace>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(in crate::equipment) supported_by: Option<StructuralElementId>,
    pub(in crate::equipment) created_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(in crate::equipment) last_maintenance_admission: Option<EquipmentMaintenanceAdmission>,
    // Keep the existing serialized key so existing saves retain their clutch state.
    #[serde(rename = "converter_disengaged")]
    pub(in crate::equipment) clutch_disengaged: bool,
}

impl EquipmentRecord {
    #[must_use]
    pub const fn id(&self) -> EquipmentId {
        self.id
    }

    #[must_use]
    pub const fn definition(&self) -> EquipmentDefinitionId {
        self.definition
    }

    #[must_use]
    pub const fn condition(&self) -> Condition {
        self.condition
    }

    /// The integral passive-machine clutch is disengaged. Equipment without
    /// a clutch always has this field false, enforced at trusted load.
    #[must_use]
    pub const fn clutch_disengaged(&self) -> bool {
        self.clutch_disengaged
    }

    /// Returns conserved material mass currently owned by this equipment instance.
    #[must_use]
    pub const fn embodied_mass(&self) -> Mass {
        self.embodied_mass
    }

    /// Exact physical/provenance traces transferred into this instance at gameplay assembly.
    #[must_use]
    pub fn embodied_material(&self) -> &[ConsumedMaterialTrace] {
        &self.embodied_material
    }

    /// Returns the structural member currently carrying this equipment's weight, if assigned.
    #[must_use]
    pub const fn supported_by(&self) -> Option<StructuralElementId> {
        self.supported_by
    }

    #[must_use]
    pub const fn created_at(&self) -> SimulationTick {
        self.created_at
    }

    #[must_use]
    pub(crate) const fn last_maintenance_admission(&self) -> Option<EquipmentMaintenanceAdmission> {
        self.last_maintenance_admission
    }
}

/// Persistent provenance of the equipment instance that authorized a timed operation.
///
/// The operation owner enforces exclusivity while work is active; this trace preserves the provider
/// definition and condition that were validated at resolution time for deterministic replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EquipmentOperationTrace {
    equipment: EquipmentId,
    definition: EquipmentDefinitionId,
    condition: Condition,
}

impl EquipmentOperationTrace {
    pub(crate) const fn new(
        equipment: EquipmentId,
        definition: EquipmentDefinitionId,
        condition: Condition,
    ) -> Self {
        Self {
            equipment,
            definition,
            condition,
        }
    }

    #[must_use]
    pub const fn equipment(self) -> EquipmentId {
        self.equipment
    }

    #[must_use]
    pub const fn definition(self) -> EquipmentDefinitionId {
        self.definition
    }

    #[must_use]
    pub const fn condition(self) -> Condition {
        self.condition
    }
}

/// One completed operation's validated equipment-condition transition.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EquipmentOperationConditionOutcome {
    pub(super) equipment: EquipmentId,
    pub(super) before: Condition,
    pub(super) after: Condition,
}

impl EquipmentOperationConditionOutcome {
    pub(crate) const fn new(equipment: EquipmentId, before: Condition, after: Condition) -> Self {
        Self {
            equipment,
            before,
            after,
        }
    }
}
