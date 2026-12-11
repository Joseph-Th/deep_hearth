//! Convert canonical direct-control receipts into actionable player feedback.
//! No receipt is used to decide legality or mutate state.

use deep_hearth::combat::{
    PrimitiveAttackError, PrimitiveAttackOutcome, PrimitivePreparationOutcome,
};
use deep_hearth::inventory::MaterialStackProjectionError;
use deep_hearth::simulation::{
    ActiveSelectionDropOutcome, PrimaryActionOutcome, QuickAccessSelectionOutcome,
    SecondaryActionOutcome,
};
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralDismantlingError,
    StructuralElementId, StructuralLifecycle,
};
use deep_hearth::surface::SurfaceGatheringError;
use deep_hearth::world::BlockExcavationError;
use deep_hearth::{AppState, Registries};

use super::super::errors::{tree_felling_blocker, work_blocker, work_start_error};
use super::super::{fire, storage, view};

/// Construction completion is not evidence of a usable support: the canonical
/// activation can resolve immediate load failure on this same simulation tick.
pub(super) fn construction_finished(state: &AppState, element: StructuralElementId) -> String {
    construction_status(
        state
            .structures()
            .get_element(element)
            .map(|member| member.lifecycle()),
    )
    .to_owned()
}

pub(super) fn dismantling_blocker(error: &PlayerStructuralDismantlingError) -> String {
    match error {
        PlayerStructuralDismantlingError::RecoveryCapacity {
            required,
            available,
        } => format!(
            "Recovery needs {} g free; only {} g available. Free capacity or use 'ground' and 'structures' to select local storage.",
            view::grams(*required),
            view::grams(*available),
        ),
        _ => error.to_string(),
    }
}

fn construction_status(lifecycle: Option<StructuralLifecycle>) -> &'static str {
    match lifecycle {
        Some(StructuralLifecycle::Active) => "The built member is now load-bearing.",
        Some(StructuralLifecycle::Failed) => {
            "The built member failed under structural load and is not load-bearing. Its material can be recovered."
        }
        Some(StructuralLifecycle::Planned) => "The member remains planned and is not load-bearing.",
        None => "The completed member is no longer present.",
    }
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;

pub(super) fn slot(
    registries: &Registries,
    state: &AppState,
    outcome: &QuickAccessSelectionOutcome,
) -> String {
    match outcome {
        QuickAccessSelectionOutcome::Selected { slot, selection } => format!(
            "{} ({})",
            slot.index() + 1,
            view::hand_label(registries, state, *selection)
        ),
        QuickAccessSelectionOutcome::Rejected(error) => {
            format!("rejected: {error}")
        }
    }
}

pub(super) fn primary(outcome: &PrimaryActionOutcome) -> String {
    match outcome {
        PrimaryActionOutcome::PlayerNotAdmitted => "No active player.".to_owned(),
        PrimaryActionOutcome::PlayerDead => "Cannot act while dead. Use 'respawn'.".to_owned(),
        PrimaryActionOutcome::Shove(contact) => contact_label("Shove", contact),
        PrimaryActionOutcome::Strike(contact) => contact_label("Strike", contact),
        PrimaryActionOutcome::PreparedStrike(contact) => contact_label("Prepared strike", contact),
        PrimaryActionOutcome::ShoveRejected(error)
        | PrimaryActionOutcome::StrikeRejected(error)
        | PrimaryActionOutcome::PreparationRejected(error)
        | PrimaryActionOutcome::PreparedStrikeRejected(error) => combat_blocker(*error),
        PrimaryActionOutcome::Preparation(PrimitivePreparationOutcome::Prepared { ready_at }) => {
            format!(
                "Strike prepared; ready at control tick {}.",
                ready_at.value()
            )
        }
        PrimaryActionOutcome::Preparation(PrimitivePreparationOutcome::Cancelled) => {
            "Prepared strike cancelled.".to_owned()
        }
        PrimaryActionOutcome::BlockExcavationStarted(_) => {
            "Block breaking started; work will consume time.".to_owned()
        }
        PrimaryActionOutcome::BlockExcavationRejected(BlockExcavationError::NoActiveEquipment) => {
            "Block breaking requires a carried tool selected in the hotbar.".to_owned()
        }
        PrimaryActionOutcome::BlockExcavationRejected(
            BlockExcavationError::ActiveSelectionNotEquipment { .. },
        ) => "Block breaking requires a tool, not held material.".to_owned(),
        PrimaryActionOutcome::BlockExcavationRejected(error) => error.to_string(),
        PrimaryActionOutcome::TreeFellingStarted(_) => "Tree felling started.".to_owned(),
        PrimaryActionOutcome::TreeFellingRejected(error) => tree_felling_blocker(error),
        PrimaryActionOutcome::StructuralDismantlingStarted(_) => {
            "Structural dismantling started.".to_owned()
        }
        PrimaryActionOutcome::StructuralDismantlingRejected(error) => dismantling_blocker(error),
        PrimaryActionOutcome::AmbiguousStructuralTarget { count } => {
            format!("{count} structures overlap the target. Aim more precisely.")
        }
        PrimaryActionOutcome::QueuedUntilSimulationBoundary => {
            "Action queued for the next simulation boundary.".to_owned()
        }
        PrimaryActionOutcome::BufferedContextChanged => {
            "The target or held item changed before the queued action; try again.".to_owned()
        }
        PrimaryActionOutcome::BufferRejected(error) => error.to_string(),
    }
}

fn contact_label(action: &str, outcome: &PrimitiveAttackOutcome) -> String {
    let result = match outcome {
        PrimitiveAttackOutcome::Miss => "missed",
        PrimitiveAttackOutcome::Startled { .. } => "startled a resident",
        PrimitiveAttackOutcome::Staggered { .. } => "staggered a resident",
    };
    format!("{action} {result}.")
}

fn combat_blocker(error: PrimitiveAttackError) -> String {
    use PrimitiveAttackError as Error;
    match error {
        Error::PlayerNotAdmitted => "No active player.",
        Error::PlayerDead => "Cannot attack while dead.",
        Error::PlayerBusy | Error::OccupiedHand => "Finish current hand work first.",
        Error::NoHeldWeapon => "Select a carried weapon first.",
        Error::WeaponNotCarried => "The selected weapon is not carried.",
        Error::UnsupportedWeapon => "The held tool cannot be used as a weapon.",
        Error::BrokenWeapon => "The held weapon is broken.",
        Error::WeaponBusy => "The selected weapon is occupied by another task.",
        Error::AlreadyPreparing => "A strike is already being prepared.",
        Error::NotPreparing => "No prepared strike is active.",
        Error::PreparationNotReady { .. } => "The prepared strike is not ready yet.",
        Error::PreparationWeaponChanged => "The prepared weapon has changed.",
        Error::PreparationAimChanged => "The prepared strike no longer faces the same direction.",
        Error::EquipmentRevisionExhausted => "The weapon cannot reserve more condition changes.",
        Error::InsufficientMetabolicEnergy => "Not enough energy to attack.",
        Error::InsufficientHydration => "Not enough hydration to attack.",
        Error::ExertionOverflow => "The attack would exceed physical exertion capacity.",
        Error::SurvivalRevisionExhausted => "The survival state cannot admit this attack.",
        Error::Recovering { .. } => "Still recovering from the last attack.",
        Error::RevisionExhausted => "The attack cannot reserve its combat state change.",
        Error::Target(_) => "The target is not reachable with the current aim.",
        Error::AmbiguousContact { .. } => "More than one resident occupies the contact point.",
    }
    .to_owned()
}

pub(super) fn secondary(registries: &Registries, outcome: &SecondaryActionOutcome) -> String {
    use SecondaryActionOutcome as Action;
    match outcome {
        Action::EatingStarted(_) => "Eating started.".to_owned(),
        Action::TerrainBackfilled(outcome) => format!(
            "Backfilled {} g at ({},{},{}); {} g of missing terrain mass remains.",
            view::grams(outcome.added), outcome.target.x(), outcome.target.y(), outcome.target.z(),
            view::grams(outcome.remaining_deficit)
        ),
        Action::TerrainBackfillRejected(error) => error.to_string(),
        Action::DrinkingStarted(_) => "Drinking started.".to_owned(),
        Action::SurfaceGatheringStarted(_) => "Gathering started.".to_owned(),
        Action::EnergyStoreAssembled { definition, .. } => format!(
            "Built {}.",
            registries
                .energy()
                .get_store(*definition)
                .map_or("energy store", |record| record.name())
        ),
        Action::EnergyStoreAssemblyRejected { error, .. } => {
            fire::assembly_blocker(registries, error.clone())
        }
        Action::CombustionFuelAdded { released, .. } => {
            format!("Added {} of fuel energy.", fire::energy_label(*released))
        }
        Action::CombustionFuelRejected { error, .. } => {
            fire::fuel_blocker(registries, error.clone())
        }
        Action::StructuralConstructionStarted(_) => "Structural construction started.".to_owned(),
        Action::StoragePlaced { definition, .. } => format!(
            "Placed {}.",
            registries
                .storage()
                .get(*definition)
                .map_or("storage enclosure", |record| record.name())
        ),
        Action::StoragePlacementRejected { error, .. } => {
            storage::placement_blocker(registries, error.clone())
        }
        Action::StorageTargetRejected(error) | Action::StructuralTargetRejected(error) => {
            error.to_string()
        }
        Action::NoStoragePlacementTarget => "No storage placement target under the aim.".to_owned(),
        Action::StoragePlacementCoordinateOverflow
        | Action::StructuralPlacementCoordinateOverflow => {
            "The target lies outside the supported world coordinates.".to_owned()
        }
        Action::StoragePlacementWorldUnavailable { .. }
        | Action::StructuralPlacementWorldUnavailable { .. } => {
            "The target terrain is not available.".to_owned()
        }
        Action::StoragePlacementOccupied { .. }
        | Action::StoragePlacementLocationOccupied { .. }
        | Action::StructuralPlacementOccupied { .. }
        | Action::StructuralPlacementLocationOccupied { .. } => {
            "The target location is occupied.".to_owned()
        }
        Action::StoragePlacementIntersectsPlayer { .. } => {
            "The storage enclosure would intersect the player; choose a clear placement cell."
                .to_owned()
        }
        Action::StructuralPlacementIntersectsPlayer { .. } => {
            "The construction would intersect the player. Stand outside the destination cell; for timber covers, aim at the top of a neighboring post with 'look at X Y Z top', then 'use at X Y Z top'.".to_owned()
        }
        Action::StoragePlacementUnsupported { .. } => {
            "Storage needs stable ground support.".to_owned()
        }
        Action::NoStructuralPlacementTarget => {
            "No built structural support under the aim. Boards need a load-bearing post or member; inspect its coordinates with 'structures', then aim with 'look at X Y Z top' or 'look at X Y Z'.".to_owned()
        }
        Action::StructuralPlacementRequiresTopFace { .. } => {
            "Aim at the top face of the supporting block.".to_owned()
        }
        Action::AmbiguousStructuralPlacementTarget { count } => {
            format!("{count} structures overlap the placement target. Aim more precisely.")
        }
        Action::StructuralPlacementRejected(PlayerGroundedStructuralConstructionError::Stack(
            MaterialStackProjectionError::MassExceedsStack { requested, available },
        )) => format!(
            "Placement requires {} g; selected stack contains {} g. Gather more material or choose a sufficient stack.",
            view::grams(*requested),
            view::grams(*available)
        ),
        Action::StructuralPlacementRejected(error) => work_start_error(error.clone()),
        Action::ChannelGateChanged { element, closed } => format!(
            "Channel #{} gate {}.", element.value(), if *closed { "closed" } else { "opened" }
        ),
        Action::ConductorSwitchChanged { element, open } => format!(
            "Conductor #{} switch {}.", element.value(), if *open { "opened (isolated)" } else { "closed (connected)" }
        ),
        Action::ShaftCouplingChanged { element, disengaged } => format!(
            "Shaft #{} coupling {}.", element.value(),
            if *disengaged { "disengaged" } else { "engaged" }
        ),
        Action::TimberGateChanged { element, open } => format!(
            "Timber gate #{} {}.", element.value(), if *open { "opened" } else { "closed" }
        ),
        Action::UtilityControlRejected { error, .. } => error.to_string(),
        Action::AmbiguousUtilityTarget { count } => format!("{count} overlapping members. Aim more precisely or inspect 'structures'."),
        Action::AlreadySatisfied => "The food or hydration target is already satisfied; no intake was needed.".to_owned(),
        Action::QueuedUntilSimulationBoundary => {
            "Action queued for the next simulation boundary.".to_owned()
        }
        Action::BufferedContextChanged => {
            "The target or held item changed before the queued use; try again.".to_owned()
        }
        Action::BufferRejected(error) => error.to_string(),
        Action::PlayerNotAdmitted => "No active player.".to_owned(),
        Action::PlayerDead => "Cannot use items while dead. Use 'respawn'.".to_owned(),
        Action::NoActiveSelection => {
            "Nothing usable is selected here. Inspect 'gather' or 'drink' for local options."
                .to_owned()
        }
        Action::EquipmentPlaced { equipment, position } => format!("Placed equipment #{} at {}.", equipment.value(), view::pos(*position)),
        Action::EquipmentPlacementRejected(error) => error.to_string(),
        Action::EquipmentPickedUp { equipment } => format!("Picked up equipment #{}. See 'inventory'.", equipment.value()),
        Action::EquipmentPickupRejected(error) => error.to_string(),
        Action::MaterialUnavailable => {
            "The selected material is no longer in carried inventory.".to_owned()
        }
        Action::AmbiguousMaterialStacks { count } => {
            format!("{count} material stacks match. Choose one in 'inventory'.")
        }
        Action::AmbiguousStorageDefinitions { count } => {
            format!("{count} storage choices match. Use 'storage' and 'place-store'.")
        }
        Action::AmbiguousLocalCombustionStores { count } => {
            format!("{count} local fuel-burning stores match. Use 'fire' and 'feed-fire' for campfires, or 'thermal' and 'feed-heat' for workshop hearths.")
        }
        Action::AmbiguousCombustionDefinitions { count } => {
            format!("{count} fire construction choices match. Use 'fire'.")
        }
        Action::AmbiguousLocalDrinkSources { count } => {
            format!("{count} local drink sources match. Use 'drink' to choose one.")
        }
        Action::AmbiguousLocalSurfaceResources { count } => {
            format!("{count} local gathering sources match. Use 'gather' to choose one.")
        }
        Action::AmbiguousSurfaceGatheringMethods { count } => {
            format!("{count} gathering methods match. Use 'gather' to choose one.")
        }
        Action::AmbiguousEmptyHandContext {
            drink_sources,
            surface_resources,
        } => format!(
            "{drink_sources} drink sources and {surface_resources} gathering sources are available. Use 'drink' or 'gather'."
        ),
        Action::MaterialNotContextual => "The held material has no contextual use here.".to_owned(),
        Action::SurfaceGatheringRejected(SurfaceGatheringError::PlayerWork(error)) => {
            work_blocker(error)
        }
        Action::EatingRejected(error) => work_start_error(error.clone()),
        Action::DrinkingRejected(error) => work_start_error(error.clone()),
        Action::SurfaceGatheringRejected(error) => error.to_string(),
    }
}

pub(super) fn drop(registries: &Registries, outcome: &ActiveSelectionDropOutcome) -> String {
    match outcome {
        ActiveSelectionDropOutcome::PlayerNotAdmitted => "No active player.".to_owned(),
        ActiveSelectionDropOutcome::PlayerDead => "Cannot drop while dead.".to_owned(),
        ActiveSelectionDropOutcome::EquipmentDropped { position, .. } => format!(
            "Dropped held equipment at ({},{},{}).",
            position.x(),
            position.y(),
            position.z()
        ),
        ActiveSelectionDropOutcome::MaterialDropped(record) => format!(
            "Dropped {} g {} at ({},{},{}).",
            view::grams(record.dropped_mass()),
            registries
                .materials()
                .commodity_name(record.commodity())
                .unwrap_or("unidentified material"),
            record.position().x(),
            record.position().y(),
            record.position().z()
        ),
        ActiveSelectionDropOutcome::NoActiveSelection => "Nothing is selected to drop.".to_owned(),
        ActiveSelectionDropOutcome::EquipmentRejected(error) => error.to_string(),
        ActiveSelectionDropOutcome::MaterialRejected(error) => error.to_string(),
    }
}

mod events;
pub(super) use events::{
    alarm, excavation, landing, maintenance, pickup, power, scout, tree_felled,
};
