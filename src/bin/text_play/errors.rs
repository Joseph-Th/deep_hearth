//! Player-facing work admission errors without parsing formatted diagnostics.

use std::error::Error;

use deep_hearth::core::time::SimulationBoundaryError;
use deep_hearth::energy::{EnergySinkError, EnergySupplyError};
use deep_hearth::inventory::StockpileStorageError;
use deep_hearth::labor::PlayerWorkStartError;
use deep_hearth::maintenance::ActiveConditionDurationError;
use deep_hearth::mining::MiningStartError;
use deep_hearth::survival::{DrinkError, EatError};
use deep_hearth::world::{TreeFellingError, TreeFellingStartError};

use super::{activity, fire, view};

pub(super) const BUSY_WORK_GUIDANCE: &str =
    "Finish the current task with 'wait finish' before starting another.";

const BOUNDARY_GUIDANCE: &str = "This task must start on a simulation boundary. Run 'wait boundary', then retry. For supported work commands, prefix the command with 'begin' to align and attempt it in one step (see 'help').";

pub(super) fn work_blocker(error: &PlayerWorkStartError) -> String {
    use PlayerWorkStartError as Work;
    match error {
        Work::SimulationBoundary(_) => BOUNDARY_GUIDANCE,
        Work::SurvivalNotInitialized => "The player has no initialized survival state.",
        Work::PlayerDead => "Cannot start work while dead.",
        Work::PlayerAirborne => "Stand on fixed ground before starting work.",
        Work::PlayerMoving => "Stop moving before starting work; use 'wait 10' to settle.",
        Work::PreparedStrikeActive => "Cancel the prepared strike before starting work.",
        Work::Busy { .. } => BUSY_WORK_GUIDANCE,
        Work::MetabolicCostOverflow { .. } | Work::HydrationCostOverflow { .. } => {
            "The requested work exceeds the supported exertion range."
        }
        Work::InsufficientMetabolicEnergy { available, required } => {
            return format!(
                "Not enough metabolic energy to complete the requested work ({} available, {} required). Eat first, or try a smaller batch if the task allows it.",
                fire::energy_label(*available),
                fire::energy_label(*required),
            );
        }
        Work::InsufficientHydration { available, required } => {
            return format!(
                "Not enough hydration to complete the requested work ({} mL available, {} mL required). Drink first, or try a smaller batch if the task allows it.",
                view::milliliters(*available),
                view::milliliters(*required),
            );
        }
        Work::RevisionExhausted | Work::SurvivalRevisionExhausted { .. } => {
            "The work cannot reserve another state change."
        }
    }
    .to_owned()
}

/// Shared by pointed inspection and the actual primary action receipt.
pub(super) fn tree_felling_blocker(error: &TreeFellingStartError) -> String {
    use TreeFellingError as Tree;
    use TreeFellingStartError as Start;
    match error {
        Start::NoActiveChoppingTool => {
            "Select a carried woodworking adze before felling a tree. Use 'gear find adze' to inspect assembly requirements, then 'take' and 'equip'."
        }
        Start::UnsupportedChoppingTool => {
            "The selected tool cannot fell a tree. Use 'gear find adze' to inspect chopping tools."
        }
        Start::ChoppingToolUnavailable => "The chopping tool is unavailable.",
        Start::ChoppingToolTooWorn => "The chopping tool needs repair or replacement.",
        Start::EquipmentRevisionExhausted => "The tool cannot reserve further wear.",
        Start::CompletionTickOverflow => "The felling work cannot be scheduled.",
        Start::Work(error) => return work_blocker(error),
        Start::Tree(Tree::PlayerNotAdmitted) => "No active player.",
        Start::Tree(Tree::PlayerDead) => "Cannot fell trees while dead.",
        Start::Tree(Tree::PlayerBusy) => "Finish the current hand work first.",
        Start::Tree(Tree::TreeUnavailable { .. }) => "No standing tree at that target.",
        Start::Tree(Tree::TreeSupportsFixedFooting { .. }) => {
            "The tree supports material or a resident. Clear its upper trunk before felling."
        }
        Start::Tree(Tree::TooFar { .. }) => {
            "Move to a cardinally adjacent position within one metre of the tree's base."
        }
        Start::Tree(Tree::WorldRevisionExhausted) => "World state cannot admit the felling.",
        Start::Tree(Tree::AtmosphericInputOverflow) => "Tree energy accounting exceeds capacity.",
        Start::Tree(Tree::SurfaceIdExhausted | Tree::SurfaceRevisionExhausted) => {
            "The ground cannot admit another wood parcel."
        }
        Start::Tree(Tree::SurfacePlacement(_)) => "The felled wood has no valid ground landing.",
    }
    .to_owned()
}

fn consumption_blocker(error: &(dyn Error + 'static)) -> Option<String> {
    if let Some(error) = error.downcast_ref::<EatError>() {
        return match error {
            EatError::PlayerBusy { .. } => Some(BUSY_WORK_GUIDANCE.to_owned()),
            EatError::MealMassBelowIntakeMinimum { mass, minimum } => Some(format!(
                "Meal of {} g is below the minimum of {} g.",
                view::grams(*mass),
                view::grams(*minimum)
            )),
            EatError::MealMassExceedsIntakeLimit { mass, maximum } => Some(format!(
                "Meal of {} g exceeds the limit of {} g.",
                view::grams(*mass),
                view::grams(*maximum)
            )),
            _ => None,
        };
    }
    match error.downcast_ref::<DrinkError>()? {
        DrinkError::PlayerBusy { .. } => Some(BUSY_WORK_GUIDANCE.to_owned()),
        DrinkError::DrinkVolumeBelowIntakeMinimum { volume, minimum } => Some(format!(
            "Drink of {} mL is below the minimum of {} mL.",
            view::milliliters(*volume),
            view::milliliters(*minimum)
        )),
        DrinkError::DrinkVolumeExceedsIntakeLimit { volume, maximum } => Some(format!(
            "Drink of {} mL exceeds the limit of {} mL.",
            view::milliliters(*volume),
            view::milliliters(*maximum)
        )),
        DrinkError::InsufficientVolume {
            available,
            requested,
            ..
        } => Some(format!(
            "Drink source contains {} mL; requested {} mL.",
            view::milliliters(*available),
            view::milliliters(*requested)
        )),
        _ => None,
    }
}

pub(super) fn condition_duration_blocker(error: &ActiveConditionDurationError) -> String {
    let ppm = error.before().parts_per_million();
    format!(
        "Equipment has {}.{:04}% condition remaining and can provide only {} of productive work; this batch needs {}. Inspect 'gear' for service requirements or choose a smaller batch.",
        ppm / 10_000,
        ppm % 10_000,
        activity::gathering_duration(error.maximum().value()),
        activity::gathering_duration(error.requested().value()),
    )
}

fn mining_admission_blocker(error: &MiningStartError) -> Option<String> {
    match error {
        MiningStartError::BatchTooLarge { maximum, requested } => Some(format!(
            "Mining batch {} g exceeds this tool's maximum {} g. Choose a smaller batch or inspect 'mine' for local choices.",
            view::grams(*requested),
            view::grams(*maximum),
        )),
        MiningStartError::DestinationCapacityExceeded {
            capacity,
            committed,
            requested,
            ..
        } => Some(format!(
            "Mining destination has {} g committed of {} g capacity; this batch requires {} g. Choose a smaller batch or a different local destination with 'to CONTAINER'.",
            view::grams(*committed),
            view::grams(*capacity),
            view::grams(*requested),
        )),
        MiningStartError::DestinationTemperatureNotAcquired { maximum, .. } => Some(format!(
            "Mining destination has a temperature limit of {} C, but output temperature is not known. Choose a compatible local destination.",
            view::celsius(*maximum),
        )),
        _ => None,
    }
}

fn occupied_energy_store_blocker(error: &(dyn Error + 'static)) -> Option<String> {
    if matches!(
        error.downcast_ref::<EnergySupplyError>(),
        Some(EnergySupplyError::StoreBusy { .. } | EnergySupplyError::StoreBusyManualPower { .. })
    ) || matches!(
        error.downcast_ref::<EnergySinkError>(),
        Some(EnergySinkError::StoreBusy { .. } | EnergySinkError::StoreBusyManualPower { .. })
    ) {
        Some(format!(
            "{error}. Use 'wait finish' until the store is released; refresh 'power' or the relevant process catalog before retrying."
        ))
    } else {
        None
    }
}

/// Canonical owners expose nested typed causes. Only an actual scheduling
/// boundary failure warrants the text client's boundary command suggestion;
/// unrelated errors retain their detailed owner diagnostic unchanged.
pub(super) fn work_start_error(error: impl Error + 'static) -> String {
    let mut cause: Option<&(dyn Error + 'static)> = Some(&error);
    while let Some(current) = cause {
        if let Some(work) = current.downcast_ref::<PlayerWorkStartError>() {
            return work_blocker(work);
        }
        if let Some(mining) = current.downcast_ref::<MiningStartError>()
            && let Some(blocker) = mining_admission_blocker(mining)
        {
            return blocker;
        }
        if let Some(blocker) = consumption_blocker(current) {
            return blocker;
        }
        if let Some(wear) = current.downcast_ref::<ActiveConditionDurationError>() {
            return condition_duration_blocker(wear);
        }
        if let Some(blocker) = occupied_energy_store_blocker(current) {
            return blocker;
        }
        if let Some(EnergySupplyError::InsufficientEnergy {
            available,
            requested,
            ..
        }) = current.downcast_ref::<EnergySupplyError>()
        {
            return format!(
                "Energy store has {} available; batch requires {}.",
                fire::energy_label(*available),
                fire::energy_label(*requested),
            );
        }
        if let Some(EnergySinkError::InsufficientCapacity {
            stored,
            requested,
            capacity,
            ..
        }) = current.downcast_ref::<EnergySinkError>()
        {
            return format!(
                "Heat sink would contain {} before completion; batch releases {}, exceeding capacity {}.",
                fire::energy_label(*stored),
                fire::energy_label(*requested),
                fire::energy_label(*capacity),
            );
        }
        if let Some(StockpileStorageError::TemperatureExceedsMaximum {
            temperature,
            maximum,
            ..
        }) = current.downcast_ref::<StockpileStorageError>()
        {
            return format!(
                "Destination rejects material at {} C (maximum {} C); choose a compatible container.",
                view::celsius(*temperature),
                view::celsius(*maximum)
            );
        }
        if current.is::<SimulationBoundaryError>() {
            return BOUNDARY_GUIDANCE.to_owned();
        }
        cause = current.source();
    }
    error.to_string()
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;
