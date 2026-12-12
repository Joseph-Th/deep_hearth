//! Human-readable diagnostics for trusted production-state validation failures.

use std::fmt::{Display, Formatter};

use crate::production::ProductionJobId;

use super::ProductionValidationError;

impl Display for ProductionValidationError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidProductionHandoff => {
                formatter.write_str("invalid persisted production handoff or job association")
            }
            Self::InvalidLocalOrderIdentity => {
                formatter.write_str("invalid local order identity, station, or bounded collection")
            }
            Self::DuplicateLocalOrderJob { job } => write!(
                formatter,
                "production job {} belongs to multiple local orders",
                job.value()
            ),
            Self::InvalidPoweredOreOrder => formatter
                .write_str("invalid persisted powered ore order or active batch association"),
            Self::InvalidPoweredCraftOrder => formatter.write_str(
                "invalid persisted powered fabrication order or active batch association",
            ),
            Self::InvalidThermalOrder => {
                formatter.write_str("invalid persisted thermal order or active batch association")
            }
            Self::InvalidReactionOrder => {
                formatter.write_str("invalid persisted reaction order or active charge association")
            }
            Self::ZeroNextJobId => formatter.write_str("next production job id must not be zero"),
            Self::ZeroJobId => formatter.write_str("production job id must not be zero"),
            Self::NextIdNotAfterExisting { next, highest } => write!(
                formatter,
                "next production job id {next} is not after existing id {}",
                highest.value()
            ),
            Self::JobIdMismatch { key, record } => write!(
                formatter,
                "production map key {} disagrees with record id {}",
                key.value(),
                record.value()
            ),
            Self::JobStartedInFuture {
                job,
                started_at,
                current,
            } => write!(
                formatter,
                "production job {} starts at tick {} after current tick {}",
                job.value(),
                started_at.value(),
                current.value()
            ),
            Self::CompletionNotAfterStart { job } => write!(
                formatter,
                "production job {} does not complete after its start tick",
                job.value()
            ),
            Self::RunningJobAlreadyDue { job, due, current } => write!(
                formatter,
                "running production job {} was due at tick {} by current tick {}",
                job.value(),
                due.value(),
                current.value()
            ),
            Self::FutureCompletionRevisionCapacityExhausted { revision, required } => write!(
                formatter,
                "production revision {revision} cannot reserve {required} already-admitted completion revisions"
            ),
            Self::ZeroActiveDuration { job } => write!(
                formatter,
                "production job {} has zero required active duration",
                job.value()
            ),
            Self::CompletionScheduleOverflow { job } => write!(
                formatter,
                "production job {} active duration plus completed suspension time exceeds the simulation clock range",
                job.value()
            ),
            Self::CompletionScheduleMismatch {
                job,
                expected_due,
                actual_due,
            } => write!(
                formatter,
                "production job {} active-time history implies due tick {} but stores due tick {}",
                job.value(),
                expected_due.value(),
                actual_due.value()
            ),
            Self::CompletedSuspensionTimeExceedsElapsed {
                job,
                completed,
                elapsed,
            } => write!(
                formatter,
                "production job {} records {} completed suspension ticks after only {} elapsed wall-clock ticks",
                job.value(),
                completed.value(),
                elapsed.value()
            ),
            Self::StorageHistoryTransitionMismatch {
                job,
                transition,
                started_at,
            } => write!(
                formatter,
                "production job {} material storage history is rebased at tick {} instead of start tick {}",
                job.value(),
                transition.value(),
                started_at.value()
            ),
            Self::RequiredSupportWithoutEquipment { job } => write!(
                formatter,
                "production job {} requires active equipment support but has no equipment provider",
                job.value()
            ),
            Self::SuspensionEquipmentSupportNotRequired { job } => write!(
                formatter,
                "production job {} is suspended for equipment support without requiring active equipment support",
                job.value()
            ),
            Self::ZeroSuspensionRemaining { job } => write!(
                formatter,
                "production job {} suspension retains zero active time",
                job.value()
            ),
            Self::SuspensionBeforeStart {
                job,
                started_at,
                suspended_at,
            } => write!(
                formatter,
                "production job {} claims suspension at tick {} before its start tick {}",
                job.value(),
                suspended_at.value(),
                started_at.value()
            ),
            Self::SuspensionInFuture {
                job,
                current,
                suspended_at,
            } => write!(
                formatter,
                "production job {} claims suspension at tick {} after current tick {}",
                job.value(),
                suspended_at.value(),
                current.value()
            ),
            Self::SuspensionRemainingExceedsActiveDuration {
                job,
                remaining,
                active_duration,
            } => write!(
                formatter,
                "production job {} suspension retains {} active ticks but the operation requires only {} active ticks total",
                job.value(),
                remaining.value(),
                active_duration.value()
            ),
            Self::SuspensionScheduleOverflow { job } => write!(
                formatter,
                "production job {} suspension schedule exceeds simulation tick range",
                job.value()
            ),
            Self::SuspensionScheduleMismatch {
                job,
                expected_due,
                actual_due,
            } => write!(
                formatter,
                "production job {} suspended schedule implies due tick {} but stores due tick {}",
                job.value(),
                expected_due.value(),
                actual_due.value()
            ),
            Self::SuspensionEquipmentMismatch {
                job,
                expected,
                reason,
            } => write!(
                formatter,
                "production job {} suspension references equipment {} but provider is {}",
                job.value(),
                reason.value(),
                expected.value()
            ),
            Self::SuspensionOutputMismatch { job, stockpile } => write!(
                formatter,
                "production job {} suspension references stockpile {} that is not one of its output destinations",
                job.value(),
                stockpile.value()
            ),
            Self::NoOutputs { job } => write!(
                formatter,
                "production job {} owns no in-process output matter",
                job.value()
            ),
            Self::ZeroOutputStreamId { job } => write!(
                formatter,
                "production job {} contains a zero output stream id",
                job.value()
            ),
            Self::DuplicateOutputStreamId { job, stream } => write!(
                formatter,
                "production job {} contains duplicate output stream id {}",
                job.value(),
                stream.value()
            ),
            Self::NonCanonicalOutputStreamOrder { job } => write!(
                formatter,
                "production job {} output streams are not in canonical stream-id order",
                job.value()
            ),
            Self::EmptyOutputStream { job } => write!(
                formatter,
                "production job {} contains an empty output stream",
                job.value()
            ),
            Self::NoConsumedInputs { job } => write!(
                formatter,
                "production job {} has no consumed input traces",
                job.value()
            ),
            Self::ZeroConsumedInputMass { job } => write!(
                formatter,
                "production job {} contains a zero-mass consumed input trace",
                job.value()
            ),
            Self::InvalidConsumedInputComposition { job, error } => write!(
                formatter,
                "production job {} contains invalid consumed input composition: {error}",
                job.value()
            ),
            Self::ConsumedInputCompositionMissingHost { job, host } => write!(
                formatter,
                "production job {} consumed input composition omits host material {}",
                job.value(),
                host.value()
            ),
            Self::ConsumedInputMassOverflow { job } => write!(
                formatter,
                "production job {} consumed input trace mass overflows authoritative quantity storage",
                job.value()
            ),
            Self::ConsumedInputCreatedAfterStart {
                job,
                latest_created_at,
                started_at,
            } => write!(
                formatter,
                "production job {} consumed input provenance reaches tick {} after job start tick {}",
                job.value(),
                latest_created_at.value(),
                started_at.value()
            ),
            Self::ZeroConsumedEnergy { job } => write!(
                formatter,
                "production job {} traces a zero-energy operation input",
                job.value()
            ),
            Self::InvalidConsumedEnergySource { job } => write!(
                formatter,
                "production job {} traces invalid zero energy-store identity",
                job.value()
            ),
            Self::InvalidConsumedEnergyDefinition { job } => write!(
                formatter,
                "production job {} traces invalid zero energy-store definition identity",
                job.value()
            ),
            Self::ZeroReleasedEnergy { job } => write!(
                formatter,
                "production job {} traces zero released energy",
                job.value()
            ),
            Self::InvalidReleasedEnergyDestination { job } => write!(
                formatter,
                "production job {} traces invalid zero released-energy destination identity",
                job.value()
            ),
            Self::InvalidReleasedEnergyDefinition { job } => write!(
                formatter,
                "production job {} traces invalid zero released-energy definition identity",
                job.value()
            ),
            Self::MissingEquipmentConditionOutcome { job } => write!(
                formatter,
                "production job {} occupies equipment without a post-operation condition outcome",
                job.value()
            ),
            Self::EquipmentConditionWithoutProvider { job } => write!(
                formatter,
                "production job {} stores an equipment condition outcome without a provider",
                job.value()
            ),
            Self::EquipmentConditionImproved { job, before, after } => write!(
                formatter,
                "production job {} improves equipment condition from {} ppm to {} ppm",
                job.value(),
                before.parts_per_million(),
                after.parts_per_million()
            ),
            Self::DuplicateOutputSpecification { job } => write!(
                formatter,
                "production job {} contains duplicate resolved output lot specifications",
                job.value()
            ),
            Self::NonCanonicalOutputOrder { job, stream } => write!(
                formatter,
                "production job {} output stream {} lot specifications are not in canonical order",
                job.value(),
                stream.value()
            ),
            Self::OutputMassMismatch {
                job,
                output,
                consumed,
            } => write!(
                formatter,
                "production job {} owns {} mg output but records {} mg consumed",
                job.value(),
                output.milligrams(),
                consumed.milligrams()
            ),
            Self::OutputMassOverflow { job } => write!(
                formatter,
                "production job {} output mass overflows authoritative quantity storage",
                job.value()
            ),
            Self::MissingDueIndex { job, due } => write!(
                formatter,
                "production job {} is missing from due index tick {}",
                job.value(),
                due.value()
            ),
            Self::UnexpectedDueIndex { job, due } => write!(
                formatter,
                "due index tick {} references inconsistent production job {}",
                due.value(),
                job.value()
            ),
            Self::SuspendedJobInDueIndex { job, due } => write!(
                formatter,
                "suspended production job {} remains indexed for completion at tick {}",
                job.value(),
                due.value()
            ),
            Self::EmptyDueIndex { due } => write!(
                formatter,
                "production due index contains an empty bucket at tick {}",
                due.value()
            ),
            Self::InverseDueIndexMismatch => {
                formatter.write_str("inverse production due index disagrees with durable jobs")
            }
            Self::SuspendedJobIndexMismatch => {
                formatter.write_str("production suspension index disagrees with durable jobs")
            }
            Self::PlayerLaborSuspendedJobIndexMismatch => formatter
                .write_str("production player-labor suspension index disagrees with durable jobs"),
            Self::RequiredActiveSupportIndexMismatch => {
                formatter.write_str("production active-support index disagrees with durable jobs")
            }
            Self::CompletionRevisionDemandIndexMismatch {
                indexed_equipment,
                expected_equipment,
                indexed_energy,
                expected_energy,
            } => write!(
                formatter,
                "production completion revision index reserves equipment {indexed_equipment} and energy {indexed_energy}; expected equipment {expected_equipment} and energy {expected_energy}"
            ),
            Self::FutureMaterialLotIdDemandIndexMismatch { indexed, expected } => write!(
                formatter,
                "production future material-lot identity demand index stores {indexed} parcels but durable jobs require {expected}"
            ),
            Self::EnergyOccupancyIndexMismatch {
                store,
                indexed,
                expected,
            } => write!(
                formatter,
                "energy occupancy index for store {} records job {:?} but durable jobs require {:?}",
                store.value(),
                indexed.map(ProductionJobId::value),
                expected.map(ProductionJobId::value)
            ),
            Self::EnergyDoubleBooked { store } => write!(
                formatter,
                "multiple production jobs exclusively reserve energy store {}",
                store.value()
            ),
            Self::EquipmentOccupancyIndexMismatch {
                equipment,
                indexed,
                expected,
            } => write!(
                formatter,
                "equipment occupancy index for equipment {} records job {:?} but durable jobs require {:?}",
                equipment.value(),
                indexed.map(ProductionJobId::value),
                expected.map(ProductionJobId::value)
            ),
            Self::EquipmentDoubleBooked { equipment } => write!(
                formatter,
                "multiple production jobs exclusively occupy equipment {}",
                equipment.value()
            ),
            Self::OutputStockpileOccupancyIndexMismatch { stockpile } => write!(
                formatter,
                "output-stockpile occupancy index for stockpile {} disagrees with durable production jobs",
                stockpile.value()
            ),
        }
    }
}
