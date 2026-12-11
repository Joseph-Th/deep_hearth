//! Player-facing labels for committed direct-control receipts and typed rejections.
//! This adapter describes outcomes; it does not decide action legality.

use deep_hearth::Registries;
use deep_hearth::combat::{
    PrimitiveAttackError, PrimitiveAttackOutcome, PrimitivePreparationOutcome,
};
use deep_hearth::inventory::MaterialStackProjectionError;
use deep_hearth::simulation::{
    ActiveSelectionDropOutcome, PrimaryActionOutcome, SecondaryActionOutcome,
};
use deep_hearth::structural::{
    PlayerGroundedStructuralConstructionError, PlayerStructuralDismantlingError,
};
use deep_hearth::world::{BlockExcavationError, TreeFellingError, TreeFellingStartError};

fn contact(action: &str, outcome: &PrimitiveAttackOutcome) -> String {
    let result = match outcome {
        PrimitiveAttackOutcome::Miss => "missed",
        PrimitiveAttackOutcome::Startled { .. } => "startled resident",
        PrimitiveAttackOutcome::Staggered { .. } => "staggered resident",
    };
    format!("{action}: {result}")
}

fn combat_blocker(error: PrimitiveAttackError) -> &'static str {
    use PrimitiveAttackError::*;
    match error {
        PlayerNotAdmitted => "No active player",
        PlayerDead => "Cannot attack while dead | R respawn",
        PlayerBusy | OccupiedHand => "Finish current hand work",
        NoHeldWeapon => "Select a carried weapon | E pack",
        WeaponNotCarried => "Selected weapon is not carried | E pack",
        UnsupportedWeapon => "Held tool is not a weapon",
        BrokenWeapon => "Weapon broken | G gear",
        WeaponBusy => "Weapon occupied by another task",
        AlreadyPreparing => "Strike already preparing",
        NotPreparing => "No prepared strike | Y prepare",
        PreparationNotReady { .. } => "Strike not ready; wait for windup",
        PreparationWeaponChanged | PreparationAimChanged => "Weapon or aim changed; prepare again",
        EquipmentRevisionExhausted => "Weapon cannot reserve more condition changes",
        InsufficientMetabolicEnergy => "Not enough energy to attack | L food",
        InsufficientHydration => "Not enough hydration to attack | L drink",
        ExertionOverflow => "Attack exceeds physical exertion capacity",
        SurvivalRevisionExhausted => "Survival state cannot admit this attack",
        Recovering { .. } => "Recovering from last attack",
        RevisionExhausted => "Combat state cannot admit this attack",
        Target(_) => "Target not reachable at current aim",
        AmbiguousContact { .. } => "Overlapping residents; aim precisely",
    }
}

fn tree_blocker(error: &TreeFellingStartError) -> String {
    use TreeFellingStartError::*;
    match error {
        NoActiveChoppingTool | UnsupportedChoppingTool => {
            "Felling needs a carried adze | G gear, E equip"
        }
        ChoppingToolUnavailable => "Adze unavailable | E pack",
        ChoppingToolTooWorn => "Adze worn out | G service",
        Tree(TreeFellingError::TooFar { .. }) => "Stand cardinally beside tree base",
        Tree(TreeFellingError::TreeSupportsFixedFooting { .. }) => {
            "Tree supports material or resident; clear upper trunk"
        }
        Work(error) => return error.to_string(),
        EquipmentRevisionExhausted => "Adze cannot reserve further wear",
        CompletionTickOverflow => "Felling cannot be scheduled",
        Tree(TreeFellingError::PlayerNotAdmitted) => "No active player",
        Tree(TreeFellingError::PlayerDead) => "Cannot fell trees while dead | R respawn",
        Tree(TreeFellingError::PlayerBusy) => "Finish current hand work",
        Tree(TreeFellingError::TreeUnavailable { .. }) => "No standing tree at target",
        Tree(
            TreeFellingError::WorldRevisionExhausted | TreeFellingError::AtmosphericInputOverflow,
        ) => "World cannot admit felling",
        Tree(
            TreeFellingError::SurfaceIdExhausted
            | TreeFellingError::SurfaceRevisionExhausted
            | TreeFellingError::SurfacePlacement(_),
        ) => "Wood has no valid ground landing",
    }
    .into()
}

pub(crate) fn dismantling_blocker(error: &PlayerStructuralDismantlingError) -> String {
    match error {
        PlayerStructuralDismantlingError::RecoveryCapacity {
            required,
            available,
        } => format!(
            "Recovery needs {}g free; {}g available | T ground; N choose storage",
            grams(*required),
            grams(*available),
        ),
        _ => error.to_string(),
    }
}

pub(crate) fn primary(outcome: &PrimaryActionOutcome) -> String {
    use PrimaryActionOutcome::*;
    match outcome {
        PlayerNotAdmitted => "No active player".to_owned(),
        PlayerDead => "Cannot act while dead | R respawn".to_owned(),
        Shove(result) => contact("Shove", result),
        Strike(result) => contact("Strike", result),
        PreparedStrike(result) => contact("Prepared strike", result),
        ShoveRejected(error)
        | StrikeRejected(error)
        | PreparationRejected(error)
        | PreparedStrikeRejected(error) => combat_blocker(*error).to_owned(),
        Preparation(PrimitivePreparationOutcome::Prepared { .. }) => {
            "Strike preparing; wait for release-ready indicator".to_owned()
        }
        Preparation(PrimitivePreparationOutcome::Cancelled) => {
            "Prepared strike cancelled".to_owned()
        }
        BlockExcavationStarted(_) => "Excavating | hold position until work completes".to_owned(),
        BlockExcavationRejected(
            BlockExcavationError::NoActiveEquipment
            | BlockExcavationError::ActiveSelectionNotEquipment { .. },
        ) => "Select a carried excavation tool | G gear, E equip".to_owned(),
        BlockExcavationRejected(BlockExcavationError::NoApplicableMethod { .. }) => {
            "Held tool cannot excavate this terrain | G gear".to_owned()
        }
        BlockExcavationRejected(error) => error.to_string(),
        TreeFellingStarted(_) => "Felling tree | wood lands on ground".to_owned(),
        TreeFellingRejected(error) => tree_blocker(error),
        StructuralDismantlingStarted(_) => "Dismantling structural member".to_owned(),
        StructuralDismantlingRejected(error) => dismantling_blocker(error),
        AmbiguousStructuralTarget { count } => {
            format!("{count} overlapping members; aim more precisely")
        }
        QueuedUntilSimulationBoundary => "Action queued for next work boundary".to_owned(),
        BufferedContextChanged => "Target or held item changed; try again".to_owned(),
        BufferRejected(error) => error.to_string(),
    }
}

pub(crate) fn secondary(reg: &Registries, outcome: &SecondaryActionOutcome) -> String {
    use SecondaryActionOutcome::*;
    match outcome {
        EatingStarted(_) => "Eating started".to_owned(),
        TerrainBackfilled(outcome) => format!(
            "Backfilled {} g | {} g missing",
            grams(outcome.added),
            grams(outcome.remaining_deficit)
        ),
        TerrainBackfillRejected(error) => error.to_string(),
        DrinkingStarted(_) => "Drinking started".to_owned(),
        SurfaceGatheringStarted(_) => "Gathering started".to_owned(),
        EnergyStoreAssembled { definition, .. } => format!(
            "Built {}",
            reg.energy()
                .get_store(*definition)
                .map_or("energy store", |d| d.name())
        ),
        EnergyStoreAssemblyRejected { error, .. } => format!("Build blocked | K heat: {error}"),
        CombustionFuelAdded { released, .. } => format!(
            "Added {:.3} kJ fuel energy",
            released.nanojoules() as f64 / 1_000_000_000_000.0
        ),
        CombustionFuelRejected { error, .. } => format!("Fuel blocked | K heat: {error}"),
        StructuralConstructionStarted(_) => "Building structural member".to_owned(),
        StoragePlaced { definition, .. } => format!(
            "Placed {}",
            reg.storage()
                .get(*definition)
                .map_or("storage enclosure", |d| d.name())
        ),
        StoragePlacementRejected { error, .. } => format!("Placement blocked | T storage: {error}"),
        StorageTargetRejected(error) | StructuralTargetRejected(error) => error.to_string(),
        NoStoragePlacementTarget => {
            "Aim at a supported storage placement cell | T storage".to_owned()
        }
        StoragePlacementCoordinateOverflow | StructuralPlacementCoordinateOverflow => {
            "Target outside supported world coordinates".to_owned()
        }
        StoragePlacementWorldUnavailable { .. } | StructuralPlacementWorldUnavailable { .. } => {
            "Target terrain unavailable; approach site".to_owned()
        }
        StoragePlacementOccupied { .. }
        | StoragePlacementLocationOccupied { .. }
        | StructuralPlacementOccupied { .. }
        | StructuralPlacementLocationOccupied { .. } => {
            "Placement cell occupied; aim at clear space".to_owned()
        }
        StoragePlacementIntersectsPlayer { .. } | StructuralPlacementIntersectsPlayer { .. } => {
            "Placement intersects your body; stand outside destination".to_owned()
        }
        StoragePlacementUnsupported { .. } => "Storage needs stable ground support".to_owned(),
        NoStructuralPlacementTarget => {
            "No structural support at aim | N build; boards need framing".to_owned()
        }
        StructuralPlacementRequiresTopFace { .. } => {
            "Aim at top face of supporting block".to_owned()
        }
        AmbiguousStructuralPlacementTarget { count } => {
            format!("{count} overlapping supports; aim more precisely")
        }
        StructuralPlacementRejected(PlayerGroundedStructuralConstructionError::Stack(
            MaterialStackProjectionError::MassExceedsStack {
                requested,
                available,
            },
        )) => format!(
            "Need {} g; have {} g | F craft, H gather",
            grams(*requested),
            grams(*available)
        ),
        StructuralPlacementRejected(error) => error.to_string(),
        ChannelGateChanged { element, closed } => format!(
            "Channel #{} gate {}",
            element.value(),
            if *closed { "closed" } else { "opened" }
        ),
        ConductorSwitchChanged { element, open } => format!(
            "Conductor #{} switch {}",
            element.value(),
            if *open {
                "opened (isolated)"
            } else {
                "closed (connected)"
            }
        ),
        ShaftCouplingChanged {
            element,
            disengaged,
        } => format!(
            "Shaft #{} coupling {}",
            element.value(),
            if *disengaged { "disengaged" } else { "engaged" }
        ),
        TimberGateChanged { element, open } => format!(
            "Timber gate #{} {}",
            element.value(),
            if *open { "opened" } else { "closed" }
        ),
        UtilityControlRejected { error, .. } => error.to_string(),
        AmbiguousUtilityTarget { count } => {
            format!("{count} overlapping members | aim more precisely or use N")
        }
        AlreadySatisfied => "Food or hydration target already satisfied".to_owned(),
        QueuedUntilSimulationBoundary => "Action queued for next work boundary".to_owned(),
        BufferedContextChanged => "Target or held item changed; try again".to_owned(),
        BufferRejected(error) => error.to_string(),
        PlayerNotAdmitted => "No active player".to_owned(),
        PlayerDead => "Cannot act while dead | R respawn".to_owned(),
        NoActiveSelection => "Nothing usable here | H gather, L drink".to_owned(),
        EquipmentPlaced {
            equipment,
            position,
        } => format!(
            "Placed equipment #{} at ({},{},{})",
            equipment.value(),
            position.x(),
            position.y(),
            position.z()
        ),
        EquipmentPlacementRejected(error) => error.to_string(),
        EquipmentPickedUp { equipment } => {
            format!("Picked up equipment #{} | E pack", equipment.value())
        }
        EquipmentPickupRejected(error) => error.to_string(),
        MaterialUnavailable => "Selected material no longer carried | E pack".to_owned(),
        AmbiguousMaterialStacks { count } => {
            format!("{count} stacks match | choose exact source in local action menu")
        }
        AmbiguousStorageDefinitions { count } => format!("{count} storage choices | T storage"),
        AmbiguousLocalCombustionStores { count } => format!("{count} fuel stores match | K heat"),
        AmbiguousCombustionDefinitions { count } => format!("{count} fire choices | K heat"),
        AmbiguousLocalDrinkSources { count } => format!("{count} drink sources | L drink"),
        AmbiguousLocalSurfaceResources { count } => format!("{count} gathering sources | H gather"),
        AmbiguousSurfaceGatheringMethods { count } => {
            format!("{count} gathering methods | H gather")
        }
        AmbiguousEmptyHandContext {
            drink_sources,
            surface_resources,
        } => {
            format!("{drink_sources} drink, {surface_resources} gather options | L drink, H gather")
        }
        MaterialNotContextual => "Held material has no use here | I recipe book".to_owned(),
        EatingRejected(error) => error.to_string(),
        DrinkingRejected(error) => error.to_string(),
        SurfaceGatheringRejected(error) => error.to_string(),
    }
}

fn grams(mass: deep_hearth::core::quantity::Mass) -> String {
    let mg = mass.milligrams();
    if mg % 1000 == 0 {
        (mg / 1000).to_string()
    } else {
        format!("{}.{:03}", mg / 1000, mg % 1000)
    }
}

pub(crate) fn drop(reg: &Registries, outcome: &ActiveSelectionDropOutcome) -> String {
    use ActiveSelectionDropOutcome::*;
    match outcome {
        PlayerNotAdmitted => "No active player".to_owned(),
        PlayerDead => "Cannot drop while dead | R respawn".to_owned(),
        EquipmentDropped { .. } => "Dropped held equipment | E nearby".to_owned(),
        MaterialDropped(record) => format!(
            "Dropped {} g {}",
            grams(record.dropped_mass()),
            reg.materials()
                .commodity_name(record.commodity())
                .unwrap_or("material")
        ),
        NoActiveSelection => "Nothing selected to drop | E pack".to_owned(),
        EquipmentRejected(error) => error.to_string(),
        MaterialRejected(error) => error.to_string(),
    }
}
