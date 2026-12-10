//! Late commit failures after validated equipment-maintenance dependencies change.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::time::{ControlTick, SimulationTick};
use crate::labor::PlayerWorkCommitError;
use crate::maintenance::Condition;
use crate::mining::MiningJobId;
use crate::production::{ProductionJobId, ProductionOccupancyRelease};
use crate::structural::StructuralCommitError;

use super::super::super::state::EquipmentId;

/// Commit failure after one or more maintenance owners changed since validation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EquipmentMaintenanceCommitError {
    StaleLogisticsRevision {
        expected: u64,
        actual: u64,
    },
    StaleEquipmentRevision {
        expected: u64,
        actual: u64,
    },
    UnknownEquipment {
        equipment: EquipmentId,
    },
    ConditionChanged {
        equipment: EquipmentId,
        expected: Condition,
        actual: Condition,
    },
    EquipmentBusy {
        equipment: EquipmentId,
        job: ProductionJobId,
        release: ProductionOccupancyRelease,
    },
    EquipmentBusyMining {
        equipment: EquipmentId,
        job: MiningJobId,
    },
    EquipmentBusyManualPower {
        equipment: EquipmentId,
    },
    EquipmentBusyProspecting {
        equipment: EquipmentId,
        completes_at: SimulationTick,
    },
    EquipmentBusyBlockExcavation {
        equipment: EquipmentId,
        completes_at: ControlTick,
    },
    EquipmentBusyTreeFelling {
        equipment: EquipmentId,
        completes_at: SimulationTick,
    },
    ExchangeToolUnavailable {
        equipment: EquipmentId,
    },
    StaleInventoryRevision {
        expected: u64,
        actual: u64,
    },
    StaleSimulationTick {
        expected: SimulationTick,
        actual: SimulationTick,
    },
    Structure(StructuralCommitError),
    PlayerWork(PlayerWorkCommitError),
}

impl Display for EquipmentMaintenanceCommitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleLogisticsRevision { expected, actual } => write!(
                formatter,
                "validated equipment maintenance expected logistics revision {expected} but current revision is {actual}"
            ),
            Self::StaleEquipmentRevision { expected, actual } => write!(
                formatter,
                "validated equipment maintenance expected equipment revision {expected} but current revision is {actual}"
            ),
            Self::UnknownEquipment { equipment } => write!(
                formatter,
                "equipment {} disappeared before maintenance commit",
                equipment.value()
            ),
            Self::ConditionChanged {
                equipment,
                expected,
                actual,
            } => write!(
                formatter,
                "equipment {} condition changed from expected {} ppm to {} ppm before maintenance commit",
                equipment.value(),
                expected.parts_per_million(),
                actual.parts_per_million()
            ),
            Self::EquipmentBusy {
                equipment,
                job,
                release,
            } => write!(
                formatter,
                "equipment {} became occupied by production job {} {release} before maintenance commit",
                equipment.value(),
                job.value()
            ),
            Self::EquipmentBusyMining { equipment, job } => write!(
                formatter,
                "equipment {} became occupied by mining job {} before maintenance commit",
                equipment.value(),
                job.value()
            ),
            Self::EquipmentBusyManualPower { equipment } => write!(
                formatter,
                "equipment {} became occupied by direct player-powered generation before maintenance commit",
                equipment.value()
            ),
            Self::EquipmentBusyProspecting {
                equipment,
                completes_at,
            } => write!(
                formatter,
                "equipment {} became occupied by geological sampling until tick {} before maintenance commit",
                equipment.value(),
                completes_at.value()
            ),
            Self::EquipmentBusyTreeFelling {
                equipment,
                completes_at,
            } => write!(
                formatter,
                "equipment {} is occupied by tree chopping until simulation tick {}",
                equipment.value(),
                completes_at.value()
            ),
            Self::EquipmentBusyBlockExcavation {
                equipment,
                completes_at,
            } => write!(
                formatter,
                "equipment {} became occupied by block excavation until control tick {} before maintenance commit",
                equipment.value(),
                completes_at.value()
            ),
            Self::ExchangeToolUnavailable { equipment } => write!(
                formatter,
                "service tool {} became unavailable before exchange",
                equipment.value()
            ),
            Self::StaleInventoryRevision { expected, actual } => write!(
                formatter,
                "validated equipment maintenance expected inventory revision {expected} but current revision is {actual}"
            ),
            Self::StaleSimulationTick { expected, actual } => write!(
                formatter,
                "validated equipment maintenance expected simulation tick {} but current tick is {}",
                expected.value(),
                actual.value()
            ),
            Self::Structure(error) => write!(
                formatter,
                "equipment maintenance material structural commit failed: {error}"
            ),
            Self::PlayerWork(error) => write!(
                formatter,
                "equipment maintenance labor commit failed: {error}"
            ),
        }
    }
}

impl Error for EquipmentMaintenanceCommitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Structure(error) => Some(error),
            Self::PlayerWork(error) => Some(error),
            Self::ExchangeToolUnavailable { .. } | Self::StaleLogisticsRevision { .. } => None,
            Self::StaleEquipmentRevision { .. }
            | Self::StaleInventoryRevision { .. }
            | Self::StaleSimulationTick { .. } => None,
            Self::UnknownEquipment {
                equipment: _equipment,
            } => None,
            Self::ConditionChanged {
                equipment: _equipment,
                expected: _expected,
                actual: _actual,
            } => None,
            Self::EquipmentBusy {
                equipment: _equipment,
                job: _job,
                release: _release,
            } => None,
            Self::EquipmentBusyMining {
                equipment: _equipment,
                job: _job,
            } => None,
            Self::EquipmentBusyManualPower {
                equipment: _equipment,
            } => None,
            Self::EquipmentBusyProspecting {
                equipment: _equipment,
                completes_at: _completes_at,
            } => None,
            Self::EquipmentBusyTreeFelling { .. } => None,
            Self::EquipmentBusyBlockExcavation {
                equipment: _equipment,
                completes_at: _completes_at,
            } => None,
        }
    }
}
