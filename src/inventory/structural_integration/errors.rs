//! Public validation and commit errors for stockpile structural support transactions.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::Force;
use crate::inventory::StockpileId;
use crate::logistics::PlayerStockpileAccessError;
use crate::production::{ProductionJobId, ProductionOccupancyRelease};
use crate::spatial::VoxelCoord;
use crate::structural::{
    StructuralCommitError, StructuralElementId, StructuralLifecycle, StructuralMutationError,
};

/// Failure while deriving structure-owned load from stockpile matter ownership.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StockpileStructuralLoadError {
    UnknownStockpile {
        stockpile: StockpileId,
    },
    UnknownSupport {
        stockpile: StockpileId,
        element: StructuralElementId,
    },
    SupportNotActiveForIncrease {
        stockpile: StockpileId,
        element: StructuralElementId,
        lifecycle: StructuralLifecycle,
    },
    AggregateMassOverflow {
        element: StructuralElementId,
    },
    WeightForceOverflow {
        element: StructuralElementId,
    },
    ExistingLoadMismatch {
        element: StructuralElementId,
        stored: Force,
        expected: Force,
    },
    Structure(StructuralMutationError),
}

impl Display for StockpileStructuralLoadError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownStockpile { stockpile } => {
                write!(formatter, "unknown stockpile id {}", stockpile.value())
            }
            Self::UnknownSupport { stockpile, element } => write!(
                formatter,
                "stockpile {} references missing structural support {}",
                stockpile.value(),
                element.value()
            ),
            Self::SupportNotActiveForIncrease {
                stockpile,
                element,
                lifecycle,
            } => write!(
                formatter,
                "stockpile {} cannot add stored matter while structural support {} is {lifecycle:?}",
                stockpile.value(),
                element.value()
            ),
            Self::AggregateMassOverflow { element } => write!(
                formatter,
                "stored matter mass overflows aggregate accounting on structural element {}",
                element.value()
            ),
            Self::WeightForceOverflow { element } => write!(
                formatter,
                "stored matter weight exceeds structural force range on element {}",
                element.value()
            ),
            Self::ExistingLoadMismatch {
                element,
                stored,
                expected,
            } => write!(
                formatter,
                "structural element {} stores {} mN stored-matter load but inventory ownership requires {} mN",
                element.value(),
                stored.millinewtons(),
                expected.millinewtons()
            ),
            Self::Structure(error) => {
                write!(formatter, "stored-matter structural load failed: {error}")
            }
        }
    }
}

impl Error for StockpileStructuralLoadError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Structure(error) => Some(error),
            Self::UnknownStockpile { .. }
            | Self::UnknownSupport { .. }
            | Self::SupportNotActiveForIncrease { .. }
            | Self::AggregateMassOverflow { .. }
            | Self::WeightForceOverflow { .. }
            | Self::ExistingLoadMismatch { .. } => None,
        }
    }
}

/// Failure while assigning or removing a stockpile's structural support.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StockpileSupportError {
    PlayerDead,
    PlayerBusy,
    PreparedStrikeActive,
    UnknownStockpile {
        stockpile: StockpileId,
    },
    AlreadyMounted {
        stockpile: StockpileId,
        element: StructuralElementId,
    },
    NotMounted {
        stockpile: StockpileId,
    },
    PlayerCarried {
        stockpile: StockpileId,
    },
    StockpileNotOnTarget {
        stockpile: StockpileId,
        position: VoxelCoord,
        element: StructuralElementId,
    },
    Access(PlayerStockpileAccessError),
    TargetNotActive {
        element: StructuralElementId,
        lifecycle: StructuralLifecycle,
    },
    StockpileBusy {
        stockpile: StockpileId,
        job: ProductionJobId,
        release: ProductionOccupancyRelease,
    },
    StockpileBusySurfaceGathering {
        stockpile: StockpileId,
    },
    StockpileBusyStorageDismantling {
        stockpile: StockpileId,
    },
    StockpileBusyStructuralDismantling {
        stockpile: StockpileId,
    },
    UnmountedMatterRequiresFixedFloor {
        stockpile: StockpileId,
        position: VoxelCoord,
    },
    InventoryRevisionExhausted,
    Load(StockpileStructuralLoadError),
}

impl Display for StockpileSupportError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerDead => formatter.write_str("dead player cannot move stockpile support"),
            Self::PlayerBusy => {
                formatter.write_str("player cannot move stockpile support while work is active")
            }
            Self::PreparedStrikeActive => formatter
                .write_str("player must lower the prepared weapon before moving stockpile support"),
            Self::UnknownStockpile { stockpile } => {
                write!(formatter, "unknown stockpile id {}", stockpile.value())
            }
            Self::AlreadyMounted { stockpile, element } => write!(
                formatter,
                "stockpile {} is already supported by structural element {}",
                stockpile.value(),
                element.value()
            ),
            Self::NotMounted { stockpile } => write!(
                formatter,
                "stockpile {} has no structural support assignment to remove",
                stockpile.value()
            ),
            Self::PlayerCarried { stockpile } => write!(
                formatter,
                "stockpile {} is player-carried custody and cannot also be structurally mounted",
                stockpile.value()
            ),
            Self::StockpileNotOnTarget {
                stockpile,
                position,
                element,
            } => write!(
                formatter,
                "stockpile {} is at voxel ({},{},{}) outside structural element {}",
                stockpile.value(),
                position.x(),
                position.y(),
                position.z(),
                element.value()
            ),
            Self::Access(error) => write!(formatter, "stockpile access failed: {error}"),
            Self::TargetNotActive { element, lifecycle } => write!(
                formatter,
                "structural element {} is {lifecycle:?} and cannot receive a stockpile",
                element.value()
            ),
            Self::StockpileBusy {
                stockpile,
                job,
                release,
            } => write!(
                formatter,
                "stockpile {} is an in-flight output destination for production job {} {release} and cannot be moved",
                stockpile.value(),
                job.value()
            ),
            Self::StockpileBusySurfaceGathering { stockpile } => write!(
                formatter,
                "stockpile {} is the destination of active surface gathering and cannot be moved",
                stockpile.value()
            ),
            Self::StockpileBusyStorageDismantling { stockpile } => write!(
                formatter,
                "stockpile {} participates in active storage-enclosure dismantling and cannot be moved",
                stockpile.value()
            ),
            Self::StockpileBusyStructuralDismantling { stockpile } => write!(
                formatter,
                "stockpile {} is reserved for structural recovery and cannot be mounted",
                stockpile.value()
            ),
            Self::UnmountedMatterRequiresFixedFloor {
                stockpile,
                position,
            } => write!(
                formatter,
                "cannot unmount physical or reserved stockpile matter {} at ({},{},{}) without fixed ground footing",
                stockpile.value(),
                position.x(),
                position.y(),
                position.z()
            ),
            Self::InventoryRevisionExhausted => {
                formatter.write_str("inventory revision space is exhausted")
            }
            Self::Load(error) => write!(formatter, "stockpile support load failed: {error}"),
        }
    }
}

impl Error for StockpileSupportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Load(error) => Some(error),
            Self::Access(error) => Some(error),
            Self::PlayerDead
            | Self::PlayerBusy
            | Self::PreparedStrikeActive
            | Self::UnknownStockpile { .. }
            | Self::AlreadyMounted { .. }
            | Self::NotMounted { .. }
            | Self::PlayerCarried { .. }
            | Self::StockpileNotOnTarget { .. }
            | Self::TargetNotActive { .. }
            | Self::StockpileBusy { .. }
            | Self::StockpileBusySurfaceGathering { .. }
            | Self::StockpileBusyStorageDismantling { .. }
            | Self::StockpileBusyStructuralDismantling { .. }
            | Self::UnmountedMatterRequiresFixedFloor { .. }
            | Self::InventoryRevisionExhausted => None,
        }
    }
}

/// Failure to commit a revision-bound stockpile support change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StockpileSupportCommitError {
    StaleWorldRevision {
        expected: u64,
        actual: u64,
    },
    StalePlayerWorkRevision {
        expected: u64,
        actual: u64,
    },
    StaleCombatRevision {
        expected: u64,
        actual: u64,
    },
    StaleSurvivalRevision {
        expected: u64,
        actual: u64,
    },
    StaleLogisticsRevision {
        expected: u64,
        actual: u64,
    },
    StaleInventoryRevision {
        expected: u64,
        actual: u64,
    },
    UnknownStockpile {
        stockpile: StockpileId,
    },
    SupportChanged {
        stockpile: StockpileId,
        expected: Option<StructuralElementId>,
        actual: Option<StructuralElementId>,
    },
    StockpileBusy {
        stockpile: StockpileId,
        job: ProductionJobId,
        release: ProductionOccupancyRelease,
    },
    StockpileBusySurfaceGathering {
        stockpile: StockpileId,
    },
    StockpileBusyStorageDismantling {
        stockpile: StockpileId,
    },
    StockpileBusyStructuralDismantling {
        stockpile: StockpileId,
    },
    Structure(StructuralCommitError),
}

impl Display for StockpileSupportCommitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StaleWorldRevision { expected, actual } => write!(
                formatter,
                "validated stockpile unmount expected world revision {expected} but current revision is {actual}"
            ),
            Self::StaleSurvivalRevision { expected, actual } => write!(
                formatter,
                "validated stockpile support change expected survival revision {expected} but current revision is {actual}"
            ),
            Self::StaleLogisticsRevision { expected, actual } => write!(
                formatter,
                "validated stockpile support change expected logistics revision {expected} but current revision is {actual}"
            ),
            Self::StalePlayerWorkRevision { expected, actual } => write!(
                formatter,
                "validated stockpile support change expected player work revision {expected} but current revision is {actual}"
            ),
            Self::StaleCombatRevision { expected, actual } => write!(
                formatter,
                "validated stockpile support change expected combat revision {expected} but current revision is {actual}"
            ),
            Self::StaleInventoryRevision { expected, actual } => write!(
                formatter,
                "validated stockpile support change expected inventory revision {expected} but current revision is {actual}"
            ),
            Self::UnknownStockpile { stockpile } => write!(
                formatter,
                "stockpile {} disappeared before support commit",
                stockpile.value()
            ),
            Self::SupportChanged {
                stockpile,
                expected,
                actual,
            } => write!(
                formatter,
                "stockpile {} support changed from expected {expected:?} to {actual:?} before commit",
                stockpile.value()
            ),
            Self::StockpileBusy {
                stockpile,
                job,
                release,
            } => write!(
                formatter,
                "stockpile {} became an in-flight output destination for production job {} {release} before support commit",
                stockpile.value(),
                job.value()
            ),
            Self::StockpileBusySurfaceGathering { stockpile } => write!(
                formatter,
                "stockpile {} became the destination of active surface gathering before support commit",
                stockpile.value()
            ),
            Self::StockpileBusyStorageDismantling { stockpile } => write!(
                formatter,
                "stockpile {} became occupied by active storage-enclosure dismantling before support commit",
                stockpile.value()
            ),
            Self::StockpileBusyStructuralDismantling { stockpile } => write!(
                formatter,
                "stockpile {} became reserved for structural recovery before support commit",
                stockpile.value()
            ),
            Self::Structure(error) => write!(
                formatter,
                "stockpile support structural commit failed: {error}"
            ),
        }
    }
}

impl Error for StockpileSupportCommitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Structure(error) => Some(error),
            Self::StaleWorldRevision { .. }
            | Self::StaleSurvivalRevision { .. }
            | Self::StaleLogisticsRevision { .. }
            | Self::StalePlayerWorkRevision { .. }
            | Self::StaleCombatRevision { .. }
            | Self::StaleInventoryRevision { .. }
            | Self::UnknownStockpile { .. }
            | Self::SupportChanged { .. }
            | Self::StockpileBusy { .. }
            | Self::StockpileBusySurfaceGathering { .. }
            | Self::StockpileBusyStorageDismantling { .. }
            | Self::StockpileBusyStructuralDismantling { .. } => None,
        }
    }
}
