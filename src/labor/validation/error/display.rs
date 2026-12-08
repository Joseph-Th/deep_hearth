//! Human-readable diagnostics for trusted player-work validation failures.

use std::fmt::{Display, Formatter};

use super::PlayerWorkValidationError;

impl Display for PlayerWorkValidationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TreeFellingTargetMissing => formatter.write_str("active tree felling references missing standing timber"),
            Self::TreeFellingTargetRemote => formatter.write_str("active tree felling requires an adjacent player"),
            Self::TreeFellingTargetSupportsFixedFooting => formatter.write_str("active tree felling conflicts with stationary custody on the trunk"),
            Self::TreeFellingEquipmentInvalid => formatter.write_str("active tree felling requires a carried woodcutting adze"),
            Self::TreeFellingEquipmentConditionMismatch => formatter.write_str("active tree chopping has a forged equipment-condition trace"),
            Self::TreeFellingEquipmentTooWorn => formatter.write_str("active chopping equipment cannot survive its required work duration"),
            Self::TreeFellingScheduleInvalid => formatter.write_str("active tree felling has an invalid schedule"),
            Self::TreeFellingDurationMismatch => formatter.write_str("active tree felling duration disagrees with wood mass and equipment"),
            Self::SleepScheduleInvalid => formatter.write_str("active sleep has an invalid schedule"),
            Self::WorkWithoutPlayer => formatter.write_str("player work exists without a player"),
            Self::PlayerAirborne => formatter.write_str(
                "active player work requires the generated-world body to remain grounded",
            ),
            Self::PlayerMoving => formatter.write_str(
                "active player work requires the generated-world body to remain motionless",
            ),
            Self::LifecycleRevisionMismatch => formatter.write_str(
                "player-work revision disagrees with the presence of an active attention hold",
            ),
            Self::RevisionExhausted => formatter.write_str(
                "active player work cannot reserve the revision required to release attention",
            ),
            Self::SurvivalRevisionExhausted => formatter.write_str(
                "active player work cannot reserve survival revisions through its completion tick",
            ),
            Self::SurfaceGatheringMethodMissing => formatter
                .write_str("surface gathering work references a missing authored method"),
            Self::SurfaceGatheringResourceMissing => formatter
                .write_str("surface gathering work references a missing world resource"),
            Self::SurfaceGatheringResourceDepleted => formatter
                .write_str("surface gathering work references an already depleted world resource"),
            Self::SurfaceGatheringSourceMassMismatch => formatter.write_str(
                "surface gathering work disagrees with the remaining world-resource mass",
            ),
            Self::SurfaceGatheringSourceTooHot => formatter.write_str(
                "active hand-gathering work references material above the safe handling temperature",
            ),
            Self::SurfaceGatheringMassInvalid => formatter
                .write_str("surface gathering mass exceeds the current authored hand-gather batch"),
            Self::SurfaceGatheringPlayerNotLocated => formatter
                .write_str("surface gathering requires initialized player world position"),
            Self::SurfaceGatheringPlayerRemote => formatter
                .write_str("surface gathering resource is no longer at the player's voxel"),
            Self::SurfaceGatheringCommodityMismatch { expected, actual } => write!(
                formatter,
                "surface gathering method expects commodity {} but active resource is {}",
                expected.value(),
                actual.value()
            ),
            Self::SurfaceGatheringDestinationAccess(error) => write!(
                formatter,
                "surface gathering destination access is invalid: {error}"
            ),
            Self::SurfaceGatheringDestinationMissing => formatter
                .write_str("surface gathering work references a missing destination stockpile"),
            Self::SurfaceGatheringDestinationMounted => formatter.write_str(
                "surface gathering requires an unmounted destination so structural load is not bypassed",
            ),
            Self::SurfaceGatheringDestinationStorage(error) => write!(
                formatter,
                "surface gathering destination cannot accept the source material: {error}"
            ),
            Self::SurfaceGatheringReservationMissing => formatter.write_str(
                "surface gathering destination no longer retains its reserved inbound capacity",
            ),
            Self::SurfaceGatheringScheduleInvalid => formatter
                .write_str("surface gathering work has an invalid persisted schedule"),
            Self::SurfaceGatheringDurationMismatch => formatter.write_str(
                "surface gathering duration disagrees with its current authored labor method",
            ),
            Self::BlockExcavationMethodMissing => formatter
                .write_str("block excavation work references a missing authored mining method"),
            Self::BlockExcavationTargetMissing => formatter
                .write_str("block excavation work references unavailable world authority"),
            Self::BlockExcavationTargetStateMismatch => formatter
                .write_str("block excavation target state changed from its persisted start trace"),
            Self::BlockExcavationAimInvalid => formatter
                .write_str("block excavation has an invalid persisted view direction"),
            Self::BlockExcavationTargetRayMismatch => formatter
                .write_str("block excavation target is not the first reachable hit of its persisted aim"),
            Self::BlockExcavationDefinitionMissing => formatter
                .write_str("block excavation target no longer has an authored excavation profile"),
            Self::BlockExcavationSourceMassMismatch => formatter.write_str(
                "block excavation source mass disagrees with the current represented cell mass",
            ),
            Self::BlockExcavationMassInvalid => formatter
                .write_str("block excavation mass is zero or exceeds the represented cell mass"),
            Self::BlockExcavationEquipmentMissing => formatter
                .write_str("block excavation work references missing equipment"),
            Self::BlockExcavationEquipmentAccess(error) => write!(
                formatter,
                "block excavation equipment access is invalid: {error}"
            ),
            Self::BlockExcavationEquipmentDefinitionMismatch => formatter.write_str(
                "block excavation equipment definition disagrees with its persisted trace",
            ),
            Self::BlockExcavationEquipmentConditionMismatch => formatter.write_str(
                "block excavation equipment condition disagrees with its persisted trace",
            ),
            Self::BlockExcavationEquipmentMounted => formatter
                .write_str("block excavation requires portable unmounted equipment"),
            Self::BlockExcavationEquipmentResourceDoubleBooked => formatter.write_str(
                "block excavation equipment is simultaneously owned by another operation",
            ),
            Self::BlockExcavationPlayerNotLocated => {
                formatter.write_str("block excavation work requires an admitted player location")
            }
            Self::BlockExcavationDestinationMissing => formatter
                .write_str("block excavation work references a missing destination stockpile"),
            Self::BlockExcavationDestinationNotCarried => formatter.write_str(
                "block excavation output destination is not the player's carried stockpile",
            ),
            Self::BlockExcavationDestinationAccess(error) => write!(
                formatter,
                "block excavation destination access is invalid: {error}"
            ),
            Self::BlockExcavationDestinationMounted => formatter.write_str(
                "block excavation output destination must remain unmounted carried custody",
            ),
            Self::BlockExcavationDestinationStorage(error) => write!(
                formatter,
                "block excavation destination cannot accept fragmented output: {error}"
            ),
            Self::BlockExcavationReservationMissing => formatter.write_str(
                "block excavation destination no longer retains its reserved inbound capacity",
            ),
            Self::BlockExcavationSurfacePositionMismatch { stored, player } => write!(
                formatter,
                "block excavation surface output is anchored at ({},{},{}) but the player work position is ({},{},{})",
                stored.x(),
                stored.y(),
                stored.z(),
                player.x(),
                player.y(),
                player.z()
            ),
            Self::BlockExcavationSurfaceRequiresFixedFloor => formatter.write_str(
                "persisted block excavation surface output lacks fixed footing beneath its destination voxel",
            ),
            Self::BlockExcavationPhysicsInvalid => formatter.write_str(
                "block excavation persisted work no longer resolves against authored mining physics",
            ),
            Self::BlockExcavationScheduleInvalid => formatter
                .write_str("block excavation work has an invalid persisted schedule"),
            Self::BlockExcavationDurationMismatch => formatter.write_str(
                "block excavation duration disagrees with current authored mining physics",
            ),
            Self::BlockExcavationConditionOutcomeMismatch => formatter.write_str(
                "block excavation tool-condition outcome disagrees with current authored wear",
            ),
            Self::ManualProductionJobMissing => {
                formatter.write_str("player work references missing manual production job")
            }
            Self::ManualProductionProcessMismatch => formatter.write_str(
                "player work references a production job that is not direct player labor",
            ),
            Self::ManualProductionScheduleInvalid => formatter
                .write_str("player manual-production work has an invalid persisted schedule"),
            Self::ManualProductionAccess(error) => write!(
                formatter,
                "player manual-production output access is invalid: {error}"
            ),
            Self::MiningJobMissing => {
                formatter.write_str("player work references missing mining job")
            }
            Self::MiningJobNotWorking => {
                formatter.write_str("player work references mining that is no longer active")
            }
            Self::MiningMethodMissing => {
                formatter.write_str("player mining work references a missing authored method")
            }
            Self::MiningScheduleInvalid => {
                formatter.write_str("player mining work has an invalid persisted schedule")
            }
            Self::ManualProductionMissingWork => {
                formatter.write_str("active manual production job does not own player labor")
            }
            Self::MultiplePlayerJobs => {
                formatter.write_str("more than one active job requires exclusive player labor")
            }
            Self::MiningMissingWork => {
                formatter.write_str("working mining job does not own player labor")
            }
            Self::ManualPowerMethodMissing => {
                formatter.write_str("manual power work references missing authored method")
            }
            Self::ManualPowerEquipmentMissing => {
                formatter.write_str("manual power work references missing equipment")
            }
            Self::ManualPowerEquipmentAccess(error) => write!(
                formatter,
                "manual power equipment access is invalid: {error}"
            ),
            Self::ManualPowerEquipmentDefinitionMismatch => formatter
                .write_str("manual power equipment definition disagrees with its persisted trace"),
            Self::ManualPowerEquipmentConditionMismatch => formatter
                .write_str("manual power equipment condition disagrees with its persisted trace"),
            Self::ManualPowerEquipmentRequiresStructuralSupport => formatter.write_str(
                "manual power work cannot use equipment that requires structural installation",
            ),
            Self::ManualPowerEquipmentMounted => {
                formatter.write_str("manual power work requires portable unmounted equipment")
            }
            Self::ManualPowerDestinationMissing => {
                formatter.write_str("manual power work references missing energy destination")
            }
            Self::ManualPowerDestinationAccess(error) => write!(
                formatter,
                "manual power destination access is invalid: {error}"
            ),
            Self::ManualPowerDestinationDefinitionMismatch => formatter.write_str(
                "manual power destination definition disagrees with its persisted trace",
            ),
            Self::ManualPowerCarrierMismatch => formatter
                .write_str("manual power destination carrier disagrees with its authored method"),
            Self::ManualPowerDestinationCannotAcceptEnergy => formatter
                .write_str("manual power destination has no authored input-power capability"),
            Self::ManualPowerDestinationCapacityExceeded => formatter.write_str(
                "manual power output exceeds destination capacity available by completion",
            ),
            Self::ManualPowerEquipmentCapabilityMissing => {
                formatter.write_str("manual power equipment lacks its authored power capability")
            }
            Self::ManualPowerEquipmentCapabilityKindMismatch => {
                formatter.write_str("manual power equipment capability is not a Power value")
            }
            Self::ManualPowerZeroPower => {
                formatter.write_str("manual power work persists zero usable transfer power")
            }
            Self::ManualPowerScheduleInvalid => {
                formatter.write_str("manual power work has an invalid persisted schedule")
            }
            Self::ManualPowerDurationMismatch => {
                formatter.write_str("manual power duration disagrees with current authored physics")
            }
            Self::ManualPowerExertionMismatch => {
                formatter.write_str("manual power exertion disagrees with current authored physics")
            }
            Self::ManualPowerConditionDuration(error) => write!(
                formatter,
                "manual power work exceeds equipment condition lifetime: {error}"
            ),
            Self::ManualPowerConditionMismatch => formatter
                .write_str("manual power condition outcome disagrees with current authored wear"),
            Self::ManualPowerResourceDoubleBooked => formatter.write_str(
                "manual power equipment or destination is simultaneously owned elsewhere",
            ),
            Self::ManualPowerEquipmentRevisionExhausted => formatter
                .write_str("active manual power cannot reserve its completion equipment revision"),
            Self::ManualPowerEnergyRevisionExhausted => formatter
                .write_str("active manual power cannot reserve its completion energy revision"),
            Self::ProspectingMethodMissing => {
                formatter.write_str("player prospecting work references a missing authored method")
            }
            Self::ProspectingUnknownMaterial { material } => write!(
                formatter,
                "player prospecting work references unknown material {}",
                material.value()
            ),
            Self::ProspectingRegionVolumeOverflow => {
                formatter.write_str("player prospecting region voxel count overflowed")
            }
            Self::ProspectingRegionTooLarge { actual, maximum } => write!(
                formatter,
                "player prospecting region contains {actual} voxels but method allows at most {maximum}"
            ),
            Self::ProspectingPlayerOutsideRegion {
                player_position,
                region,
            } => {
                let min = region.min();
                let max = region.max_exclusive();
                write!(
                    formatter,
                    "player at voxel ({},{},{}) is outside active prospecting region [({},{},{}),({},{},{}))",
                    player_position.x(),
                    player_position.y(),
                    player_position.z(),
                    min.x(),
                    min.y(),
                    min.z(),
                    max.x(),
                    max.y(),
                    max.z()
                )
            }
            Self::ProspectingRegionOutsideGeneratedWorld => formatter.write_str(
                "active prospecting region includes ungenerated or out-of-world cells",
            ),
            Self::ProspectingEquipmentMissing => formatter.write_str(
                "player prospecting method requires a persisted physical sampling instrument",
            ),
            Self::ProspectingUnexpectedEquipment { equipment } => write!(
                formatter,
                "player prospecting work unexpectedly occupies equipment {}",
                equipment.value()
            ),
            Self::ProspectingEquipmentAccess(error) => write!(
                formatter,
                "player prospecting equipment access is invalid: {error}"
            ),
            Self::ProspectingEquipmentDefinitionMismatch => formatter.write_str(
                "player prospecting equipment definition disagrees with its persisted trace",
            ),
            Self::ProspectingEquipmentDefinitionNotAccepted { equipment } => write!(
                formatter,
                "player prospecting method does not accept equipment {}",
                equipment.value()
            ),
            Self::ProspectingEquipmentConditionMismatch => formatter.write_str(
                "player prospecting equipment condition disagrees with its persisted trace",
            ),
            Self::ProspectingEquipmentMounted { equipment } => write!(
                formatter,
                "player prospecting requires portable unmounted equipment but equipment {} is mounted",
                equipment.value()
            ),
            Self::ProspectingEquipmentConditionDuration(error) => write!(
                formatter,
                "player prospecting exceeds sampling-instrument condition lifetime: {error}"
            ),
            Self::ProspectingEquipmentConditionOutcomeMismatch { stored, required } => write!(
                formatter,
                "player prospecting stores sampling-instrument condition {} ppm but authored wear requires {} ppm",
                stored.parts_per_million(),
                required.parts_per_million()
            ),
            Self::ProspectingEquipmentResourceDoubleBooked { equipment } => write!(
                formatter,
                "player prospecting equipment {} is simultaneously owned by another operation",
                equipment.value()
            ),
            Self::ProspectingObservationIdExhausted => formatter.write_str(
                "active prospecting cannot reserve its completion observation identities",
            ),
            Self::ProspectingKnowledgeRevisionExhausted => formatter
                .write_str("active prospecting cannot reserve its completion knowledge revisions"),
            Self::ProspectingEquipmentRevisionExhausted => formatter
                .write_str("active prospecting cannot reserve its completion equipment revision"),
            Self::ProspectingScheduleInvalid => {
                formatter.write_str("player prospecting work has an invalid persisted schedule")
            }
            Self::ProspectingDurationMismatch => formatter
                .write_str("player prospecting duration disagrees with its authored method"),
            Self::EatingMassInvalid { mass } => write!(
                formatter,
                "player eating work records invalid direct-consumption mass {} mg",
                mass.milligrams()
            ),
            Self::EatingScheduleInvalid => {
                formatter.write_str("player eating work has an invalid persisted schedule")
            }
            Self::EatingDurationMismatch => {
                formatter.write_str("player eating duration disagrees with authored intake timing")
            }
            Self::DrinkingVolumeInvalid { volume } => write!(
                formatter,
                "player drinking work records invalid direct-consumption volume {} uL",
                volume.microliters()
            ),
            Self::DrinkingScheduleInvalid => {
                formatter.write_str("player drinking work has an invalid persisted schedule")
            }
            Self::DrinkingDurationMismatch => formatter
                .write_str("player drinking duration disagrees with authored intake timing"),
            Self::EquipmentMaintenanceEquipmentMissing => {
                formatter.write_str("equipment maintenance work references missing equipment")
            }
            Self::EquipmentMaintenanceAccess(error) => write!(
                formatter,
                "equipment maintenance access is invalid: {error}"
            ),
            Self::EquipmentMaintenanceDefinitionMismatch => formatter.write_str(
                "equipment maintenance definition disagrees with its persisted equipment trace",
            ),
            Self::EquipmentMaintenanceConditionMismatch => formatter.write_str(
                "equipment maintenance condition disagrees with its persisted equipment trace",
            ),
            Self::EquipmentMaintenanceProfileMissing => formatter.write_str(
                "equipment maintenance work references equipment with no service profile",
            ),
            Self::EquipmentMaintenanceAdmissionMissing => formatter.write_str(
                "equipment maintenance work has no matching material-backed admission receipt",
            ),
            Self::EquipmentMaintenanceAdmissionMismatch => formatter.write_str(
                "equipment maintenance work disagrees with its material-backed admission receipt",
            ),
            Self::EquipmentMaintenanceTargetMismatch => formatter.write_str(
                "equipment maintenance target condition disagrees with current authored service",
            ),
            Self::EquipmentMaintenanceScheduleInvalid => {
                formatter.write_str("equipment maintenance work has an invalid persisted schedule")
            }
            Self::EquipmentMaintenanceDurationMismatch => formatter.write_str(
                "equipment maintenance duration disagrees with current authored service timing",
            ),
            Self::EquipmentMaintenanceResourceDoubleBooked => formatter.write_str(
                "equipment under maintenance is simultaneously occupied by another operation",
            ),
            Self::EquipmentMaintenanceEquipmentRevisionExhausted => formatter.write_str(
                "active equipment maintenance cannot reserve its completion equipment revision",
            ),
            Self::StorageDismantlingAccess(error) => write!(
                formatter,
                "storage dismantling stockpile access is invalid: {error}"
            ),
            Self::StorageDismantlingTargetMissing => formatter
                .write_str("storage dismantling work references a missing target stockpile"),
            Self::StorageDismantlingEnclosureMissing => formatter
                .write_str("storage dismantling target no longer has its persisted enclosure"),
            Self::StorageDismantlingDefinitionMissing => formatter
                .write_str("storage dismantling work references a missing authored definition"),
            Self::StorageDismantlingDefinitionMismatch => formatter
                .write_str("storage dismantling definition disagrees with the target enclosure"),
            Self::StorageDismantlingEnclosureIdentityMismatch => formatter.write_str(
                "storage dismantling enclosure identity disagrees with the installed enclosure",
            ),
            Self::StorageDismantlingRecoveredMassMismatch => formatter.write_str(
                "storage dismantling recovered mass disagrees with the installed enclosure",
            ),
            Self::StorageDismantlingTargetMounted => formatter
                .write_str("storage dismantling target must remain unmounted while work is active"),
            Self::StorageDismantlingTargetReservedInbound => formatter.write_str(
                "storage dismantling target gained an inbound reservation while work is active",
            ),
            Self::StorageDismantlingRecoveryMissing => formatter
                .write_str("storage dismantling work references a missing recovery stockpile"),
            Self::StorageDismantlingRecoveryIsTarget => formatter.write_str(
                "storage dismantling target and recovery stockpile must remain distinct",
            ),
            Self::StorageDismantlingRecoveryMounted => formatter.write_str(
                "storage dismantling recovery stockpile must remain unmounted while work is active",
            ),
            Self::StorageDismantlingRecoveryStorage(error) => write!(
                formatter,
                "storage dismantling recovery stockpile cannot accept the installed enclosure matter: {error}"
            ),
            Self::StorageDismantlingStorageProfileMismatch => formatter.write_str(
                "storage dismantling target profile disagrees with its authored enclosure",
            ),
            Self::StorageDismantlingTargetContentsIncompatible { lot } => write!(
                formatter,
                "storage dismantling target lot {} cannot remain in ambient storage at completion",
                lot.value()
            ),
            Self::StorageDismantlingRecoveryLotIdExhausted => formatter.write_str(
                "active storage dismantling cannot reserve its recovery material lot identities",
            ),
            Self::StorageDismantlingScheduleInvalid => {
                formatter.write_str("storage dismantling work has an invalid persisted schedule")
            }
            Self::StorageDismantlingDurationMismatch => formatter
                .write_str("storage dismantling duration disagrees with its authored definition"),
            Self::StorageDismantlingResourceDoubleBooked => formatter.write_str(
                "storage dismantling labor is simultaneously owned by another active job",
            ),
            Self::StorageDismantlingInventoryRevisionExhausted => formatter.write_str(
                "active storage dismantling cannot reserve its completion inventory revisions",
            ),
            Self::StructuralConstructionMethodMissing => formatter
                .write_str("structural construction work references a missing authored method"),
            Self::StructuralConstructionElementMissing => formatter
                .write_str("structural construction work references a missing member"),
            Self::StructuralConstructionElementNotPlanned => formatter.write_str(
                "structural construction work requires a member that remains in planned state",
            ),
            Self::StructuralConstructionElementUnsupported => formatter.write_str(
                "structural construction work requires a grounded member or retained structural support edge",
            ),
            Self::StructuralConstructionElementNotMaterialized => formatter.write_str(
                "structural construction work requires exact materialized member matter",
            ),
            Self::StructuralConstructionPlayerNotLocated => formatter.write_str(
                "structural construction requires initialized player world position",
            ),
            Self::StructuralConstructionPlayerRemote => formatter.write_str(
                "structural construction member is outside player interaction reach",
            ),
            Self::StructuralConstructionScheduleInvalid => formatter
                .write_str("structural construction work has an invalid persisted schedule"),
            Self::StructuralConstructionDurationMismatch => formatter.write_str(
                "structural construction duration disagrees with the authored labor method",
            ),
            Self::StructuralConstructionRevisionExhausted => formatter.write_str(
                "active structural construction cannot reserve its activation revision",
            ),
            Self::StructuralDismantlingMethodMissing => formatter
                .write_str("structural dismantling work references a missing authored method"),
            Self::StructuralDismantlingElementMissing => formatter
                .write_str("structural dismantling work references a missing member"),
            Self::StructuralDismantlingElementNotRecoverable => formatter.write_str(
                "structural dismantling requires a member with embodied material",
            ),
            Self::StructuralDismantlingElementNotLocal => formatter.write_str(
                "structural dismantling member is outside player interaction reach",
            ),
            Self::StructuralDismantlingElementHasDependents => formatter.write_str(
                "simple structural dismantling cannot remove a member supporting other members",
            ),
            Self::StructuralDismantlingElementHasExternalLoad => formatter.write_str(
                "simple structural dismantling cannot remove a member carrying external load",
            ),
            Self::StructuralDismantlingElementSupportsResource => formatter.write_str(
                "simple structural dismantling cannot remove a member supporting mounted resources or fixed-footing custody",
            ),
            Self::StructuralDismantlingRecoveryMismatch => formatter.write_str(
                "structural dismantling recovery custody no longer matches the player or member matter",
            ),
            Self::StructuralDismantlingRecoveryReservationMissing => formatter.write_str(
                "structural dismantling recovery capacity reservation is missing",
            ),
            Self::StructuralDismantlingScheduleInvalid => formatter
                .write_str("structural dismantling work has an invalid persisted schedule"),
            Self::StructuralDismantlingDurationMismatch => formatter.write_str(
                "structural dismantling duration disagrees with the authored labor method",
            ),
            Self::StructuralDismantlingLotDemandMismatch => formatter.write_str(
                "structural dismantling recovery parcel count disagrees with embodied material traces",
            ),
            Self::StructuralDismantlingInventoryRevisionExhausted => formatter.write_str(
                "active structural dismantling cannot reserve its recovery inventory revision",
            ),
            Self::StructuralDismantlingStructureRevisionExhausted => formatter.write_str(
                "active structural dismantling cannot reserve its member-removal revision",
            ),
            Self::PendingDirectConsumptionWithoutWork => formatter.write_str(
                "pending direct consumption exists without matching eating or drinking work",
            ),
            Self::EatingConsumptionMissing => {
                formatter.write_str("player eating work has no pending consumed matter")
            }
            Self::EatingConsumptionMismatch => {
                formatter.write_str("pending consumed meal disagrees with persisted eating work")
            }
            Self::DrinkingConsumptionMissing => {
                formatter.write_str("player drinking work has no pending consumed fluid")
            }
            Self::DrinkingConsumptionMismatch => {
                formatter.write_str("pending consumed drink disagrees with persisted drinking work")
            }
            Self::PlayerDead => {
                formatter.write_str("player-owned work remains active for a dead player")
            }
            Self::MetabolicCostOverflow => formatter.write_str(
                "remaining player-work metabolic cost exceeds authoritative energy range",
            ),
            Self::InsufficientMetabolicEnergy {
                available,
                required,
            } => write!(
                formatter,
                "player work needs {} nJ to finish but player retains only {} nJ metabolic energy",
                required.nanojoules(),
                available.nanojoules()
            ),
            Self::HydrationCostOverflow => formatter.write_str(
                "remaining player-work hydration cost exceeds authoritative volume range",
            ),
            Self::InsufficientHydration {
                available,
                required,
            } => write!(
                formatter,
                "player work needs {} uL hydration to finish but player retains only {} uL",
                required.microliters(),
                available.microliters()
            ),
        }
    }
}
