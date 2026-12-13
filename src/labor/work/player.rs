//! Aggregate durable player-work identity and owner-local variant queries.

use serde::{Deserialize, Serialize};

use crate::core::time::SimulationTick;
use crate::labor::SleepWork;
use crate::mining::MiningJobId;
use crate::production::ProductionJobId;

use super::{
    BlockExcavationWork, DrinkingWork, EatingWork, EquipmentMaintenanceWork, ManualPowerWork,
    ProspectingWork, StorageEnclosureDismantlingWork, StructuralConstructionWork,
    StructuralDismantlingWork, SurfaceGatheringWork, TreeFellingWork,
};

/// Durable activity currently monopolizing the local player's labor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PlayerWork {
    TreeFelling {
        work: TreeFellingWork,
    },
    SurfaceGathering {
        work: SurfaceGatheringWork,
    },
    BlockExcavation {
        work: BlockExcavationWork,
    },
    ManualProduction {
        job: ProductionJobId,
    },
    Mining {
        job: MiningJobId,
    },
    ManualPower {
        work: ManualPowerWork,
    },
    Prospecting {
        work: ProspectingWork,
    },
    Eating {
        work: EatingWork,
    },
    Drinking {
        work: DrinkingWork,
    },
    Sleeping {
        work: SleepWork,
    },
    EquipmentMaintenance {
        work: EquipmentMaintenanceWork,
    },
    StorageEnclosureDismantling {
        work: StorageEnclosureDismantlingWork,
    },
    StructuralConstruction {
        work: StructuralConstructionWork,
    },
    StructuralDismantling {
        work: StructuralDismantlingWork,
    },
}

impl PlayerWork {
    /// Eating and drinking claim the actor's unprotected hands even though
    /// independent long-running labor may coexist with equipment support changes.
    #[must_use]
    pub(crate) const fn is_direct_consumption(self) -> bool {
        matches!(self, Self::Eating { .. } | Self::Drinking { .. })
    }

    /// Future world-owner revisions still owed directly by this work after admission.
    #[must_use]
    pub(in crate::labor) const fn future_world_revision_demand(self) -> u64 {
        match self {
            Self::BlockExcavation { .. } | Self::TreeFelling { .. } => 1,
            Self::SurfaceGathering { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => 0,
        }
    }

    /// Future surface-owner revisions still owed directly by this work record after admission.
    #[must_use]
    pub(in crate::labor) const fn future_surface_revision_demand(self) -> u64 {
        match self {
            Self::SurfaceGathering { .. } | Self::TreeFelling { .. } => 1,
            Self::BlockExcavation { work } if work.output().surface_position().is_some() => 1,
            Self::BlockExcavation { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => 0,
        }
    }

    /// Future inventory-owner revisions still owed by this direct-work record after admission.
    ///
    /// Manual production and mining keep their delayed owner effects in their own durable job
    /// records, so they deliberately contribute no direct-work demand here.
    #[must_use]
    pub(in crate::labor) const fn future_inventory_revision_demand(self) -> u64 {
        match self {
            Self::SurfaceGathering { .. } => 1,
            Self::BlockExcavation { work } if work.output().reserved_stockpile().is_some() => 1,
            Self::StorageEnclosureDismantling { .. } => 2,
            Self::StructuralDismantling { .. } => 1,
            Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StructuralConstruction { .. } => 0,
        }
    }

    /// Future surface-resource identities still owed directly by this work after admission.
    #[must_use]
    pub(in crate::labor) const fn future_surface_resource_id_demand(self) -> u32 {
        match self {
            Self::BlockExcavation { work } if work.output().surface_position().is_some() => 1,
            Self::TreeFelling { .. } => 1,
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => 0,
        }
    }

    /// Future energy-owner revisions still owed directly by this work record after admission.
    #[must_use]
    pub(in crate::labor) const fn future_energy_revision_demand(self) -> u64 {
        match self {
            Self::ManualPower { .. } => 1,
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => 0,
        }
    }

    /// Future equipment-owner revisions still owed directly by this work record after admission.
    ///
    /// Mining wear is scheduled by `MiningState`, while manual production wear is scheduled by
    /// `ProductionState`; counting either here would reserve the same completion twice.
    #[must_use]
    pub(in crate::labor) const fn future_equipment_revision_demand(self) -> u64 {
        match self {
            Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualPower { .. }
            | Self::EquipmentMaintenance { .. } => 1,
            Self::Prospecting { work } if work.equipment().is_some() => 1,
            Self::SurfaceGathering { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => 0,
        }
    }

    /// Future structure-owner revisions still owed directly by this work after admission.
    #[must_use]
    pub(in crate::labor) const fn future_structure_revision_demand(self) -> u64 {
        match self {
            Self::StructuralConstruction { .. } | Self::StructuralDismantling { .. } => 1,
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. } => 0,
        }
    }

    #[must_use]
    pub(crate) const fn prospecting(self) -> Option<ProspectingWork> {
        match self {
            Self::Prospecting { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn manual_power(self) -> Option<ManualPowerWork> {
        match self {
            Self::ManualPower { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    /// Start and completion boundaries for directly scheduled slow-tick work.
    /// Control-rate excavation and owner-scheduled jobs have separate clocks.
    #[must_use]
    pub const fn inline_schedule(self) -> Option<(SimulationTick, SimulationTick)> {
        match self {
            Self::SurfaceGathering { work } => Some((work.started_at(), work.completes_at())),
            Self::TreeFelling { work } => Some((work.started_at(), work.completes_at())),
            Self::ManualPower { work } => Some((work.started_at(), work.completes_at())),
            Self::Prospecting { work } => Some((work.started_at(), work.completes_at())),
            Self::Eating { work } => Some((work.started_at(), work.completes_at())),
            Self::Drinking { work } => Some((work.started_at(), work.completes_at())),
            Self::Sleeping { work } => Some((work.started_at(), work.completes_at())),
            Self::EquipmentMaintenance { work } => Some((work.started_at(), work.completes_at())),
            Self::StorageEnclosureDismantling { work } => {
                Some((work.started_at(), work.completes_at()))
            }
            Self::StructuralConstruction { work } => Some((work.started_at(), work.completes_at())),
            Self::StructuralDismantling { work } => Some((work.started_at(), work.completes_at())),
            Self::BlockExcavation { .. } | Self::ManualProduction { .. } | Self::Mining { .. } => {
                None
            }
        }
    }

    #[must_use]
    pub(crate) const fn structural_dismantling(self) -> Option<StructuralDismantlingWork> {
        match self {
            Self::StructuralDismantling { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn equipment_maintenance(self) -> Option<EquipmentMaintenanceWork> {
        match self {
            Self::EquipmentMaintenance { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn storage_dismantling(self) -> Option<StorageEnclosureDismantlingWork> {
        match self {
            Self::StorageEnclosureDismantling { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn structural_construction(self) -> Option<StructuralConstructionWork> {
        match self {
            Self::StructuralConstruction { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn surface_gathering(self) -> Option<SurfaceGatheringWork> {
        match self {
            Self::SurfaceGathering { work } => Some(work),
            Self::BlockExcavation { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn block_excavation(self) -> Option<BlockExcavationWork> {
        match self {
            Self::BlockExcavation { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::TreeFelling { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }

    #[must_use]
    pub(crate) const fn tree_felling(self) -> Option<TreeFellingWork> {
        match self {
            Self::TreeFelling { work } => Some(work),
            Self::SurfaceGathering { .. }
            | Self::BlockExcavation { .. }
            | Self::ManualProduction { .. }
            | Self::Mining { .. }
            | Self::ManualPower { .. }
            | Self::Prospecting { .. }
            | Self::Eating { .. }
            | Self::Drinking { .. }
            | Self::Sleeping { .. }
            | Self::EquipmentMaintenance { .. }
            | Self::StorageEnclosureDismantling { .. }
            | Self::StructuralConstruction { .. }
            | Self::StructuralDismantling { .. } => None,
        }
    }
}
