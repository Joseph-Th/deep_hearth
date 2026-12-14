//! Exact same-voxel hand transfer between carried and stationary custody.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::{Mass, Temperature};
use crate::core::state::AppState;
use crate::inventory::{
    ExplicitConsumptionSelectionError, MaterialLotSelection, MaterialRelocationCommitError,
    MaterialRelocationError, MaterialStackProjection, MaterialStackProjectionError, StockpileId,
    ValidatedMaterialRelocation, validate_explicit_consumption_selection,
    validate_material_relocation_from_selection,
};
use crate::material::{CommodityKey, MAX_HAND_SAFE_MATERIAL_TEMPERATURE, MaterialPhase};
use crate::player::{PlayerActionGuard, validate_optional_player_action};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::super::{PlayerLogisticsRecord, player_stationary_placement_supported};

/// Failure while authorizing material movement between carried custody and a ground stockpile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroundMaterialTransferError {
    PlayerUninitialized,
    PlayerDead,
    PlayerBusy,
    PreparedStrikeActive,
    MaterialTooHot {
        commodity: CommodityKey,
        temperature: Temperature,
        maximum: Temperature,
    },
    GroundStockpileNotLocated {
        stockpile: StockpileId,
    },
    GroundStockpileNotAtPlayer {
        stockpile: StockpileId,
        ground: VoxelCoord,
        player: VoxelCoord,
    },
    DestinationRequiresFixedFloor {
        stockpile: StockpileId,
    },
    HandTransferLimit {
        requested: Mass,
        maximum: Mass,
    },
    NonSolidHandTransfer {
        commodity: CommodityKey,
    },
    SealedGasEndpointRequired {
        stockpile: StockpileId,
    },
    SealedGasCoolingRequired {
        commodity: CommodityKey,
    },
    Stack(MaterialStackProjectionError),
    Selection(ExplicitConsumptionSelectionError),
    Inventory(MaterialRelocationError),
}

impl Display for GroundMaterialTransferError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerUninitialized => {
                formatter.write_str("player logistics must be initialized before ground transfer")
            }
            Self::PlayerDead => formatter.write_str("dead player cannot transfer ground material"),
            Self::PlayerBusy => {
                formatter.write_str("player cannot transfer ground material while work is active")
            }
            Self::PreparedStrikeActive => formatter.write_str(
                "player must lower the prepared weapon before transferring ground material",
            ),
            Self::MaterialTooHot {
                commodity,
                temperature,
                maximum,
            } => write!(
                formatter,
                "cannot pick up material {} form {} at {} mK by hand; maximum is {} mK",
                commodity.material().value(),
                commodity.form().value(),
                temperature.millikelvin(),
                maximum.millikelvin(),
            ),
            Self::GroundStockpileNotLocated { stockpile } => write!(
                formatter,
                "stockpile {} has no logistics-owned ground location",
                stockpile.value()
            ),
            Self::GroundStockpileNotAtPlayer {
                stockpile,
                ground,
                player,
            } => write!(
                formatter,
                "stockpile {} is at voxel ({},{},{}) but player is at ({},{},{})",
                stockpile.value(),
                ground.x(),
                ground.y(),
                ground.z(),
                player.x(),
                player.y(),
                player.z()
            ),
            Self::DestinationRequiresFixedFloor { stockpile } => write!(
                formatter,
                "cannot deposit into loose ground cache {} without fixed footing beneath it",
                stockpile.value()
            ),
            Self::HandTransferLimit { requested, maximum } => write!(
                formatter,
                "local hand transfer requests {} mg; maximum per move is {} mg",
                requested.milligrams(),
                maximum.milligrams()
            ),
            Self::NonSolidHandTransfer { commodity } => write!(
                formatter,
                "material {} form {} is not solid; use the appropriate fluid or thermal operation",
                commodity.material().value(),
                commodity.form().value()
            ),
            Self::SealedGasEndpointRequired { stockpile } => write!(
                formatter,
                "stockpile {} must be a stationary sealed gas enclosure",
                stockpile.value()
            ),
            Self::SealedGasCoolingRequired { commodity } => write!(
                formatter,
                "material {} form {} must have an authored sealed cooling route and be at or below its cooling target; inspect the thermal catalog",
                commodity.material().value(),
                commodity.form().value()
            ),
            Self::Stack(error) => write!(formatter, "ground stack projection failed: {error}"),
            Self::Selection(error) => {
                write!(formatter, "ground transfer selection failed: {error}")
            }
            Self::Inventory(error) => {
                write!(formatter, "ground transfer inventory move failed: {error}")
            }
        }
    }
}

impl Error for GroundMaterialTransferError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Stack(error) => Some(error),
            Self::Selection(error) => Some(error),
            Self::Inventory(error) => Some(error),
            Self::PlayerUninitialized
            | Self::PlayerDead
            | Self::PlayerBusy
            | Self::PreparedStrikeActive
            | Self::MaterialTooHot { .. }
            | Self::GroundStockpileNotLocated { .. }
            | Self::GroundStockpileNotAtPlayer { .. }
            | Self::HandTransferLimit { .. }
            | Self::NonSolidHandTransfer { .. }
            | Self::SealedGasEndpointRequired { .. }
            | Self::SealedGasCoolingRequired { .. }
            | Self::DestinationRequiresFixedFloor { .. } => None,
        }
    }
}

/// Failure when a validated same-voxel ground transfer becomes stale before commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroundMaterialTransferCommitError {
    PlayerBecameBusy,
    StaleCombatRevision { expected: u64, actual: u64 },
    StaleSurvivalRevision { expected: u64, actual: u64 },
    StaleLogisticsRevision { expected: u64, actual: u64 },
    StaleWorldRevision { expected: u64, actual: u64 },
    StaleStructureRevision { expected: u64, actual: u64 },
    Inventory(MaterialRelocationCommitError),
}

impl Display for GroundMaterialTransferCommitError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerBecameBusy => {
                formatter.write_str("player work started before ground transfer commit")
            }
            Self::StaleCombatRevision { expected, actual } => write!(
                formatter,
                "ground transfer expected combat revision {expected} but current revision is {actual}"
            ),
            Self::StaleSurvivalRevision { expected, actual } => write!(
                formatter,
                "ground transfer expected survival revision {expected} but current revision is {actual}"
            ),
            Self::StaleLogisticsRevision { expected, actual } => write!(
                formatter,
                "ground transfer expected logistics revision {expected} but current revision is {actual}"
            ),
            Self::StaleWorldRevision { expected, actual } => write!(
                formatter,
                "ground transfer expected terrain revision {expected} but current revision is {actual}"
            ),
            Self::StaleStructureRevision { expected, actual } => write!(
                formatter,
                "ground transfer expected structure revision {expected} but current revision is {actual}"
            ),
            Self::Inventory(error) => write!(formatter, "ground transfer commit failed: {error}"),
        }
    }
}

impl Error for GroundMaterialTransferCommitError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Inventory(error) => Some(error),
            Self::PlayerBecameBusy
            | Self::StaleCombatRevision { .. }
            | Self::StaleSurvivalRevision { .. }
            | Self::StaleLogisticsRevision { .. }
            | Self::StaleWorldRevision { .. }
            | Self::StaleStructureRevision { .. } => None,
        }
    }
}

/// Revision-bound exact material movement between the player and one co-located ground stockpile.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct ValidatedGroundMaterialTransfer {
    player_action: PlayerActionGuard,
    expected_logistics_revision: u64,
    expected_combat_revision: u64,
    expected_footing_revisions: Option<(u64, u64)>,
    relocation: ValidatedMaterialRelocation,
}

impl ValidatedGroundMaterialTransfer {
    pub fn commit(self, state: &mut AppState) -> Result<(), GroundMaterialTransferCommitError> {
        let actual = state.logistics().revision();
        if actual != self.expected_logistics_revision {
            return Err(GroundMaterialTransferCommitError::StaleLogisticsRevision {
                expected: self.expected_logistics_revision,
                actual,
            });
        }
        self.player_action.precheck(state).map_err(|stale| {
            GroundMaterialTransferCommitError::StaleSurvivalRevision {
                expected: stale.expected,
                actual: stale.actual,
            }
        })?;
        if state.player_work().active().is_some() {
            return Err(GroundMaterialTransferCommitError::PlayerBecameBusy);
        }
        let actual_combat_revision = state.combat().revision();
        if actual_combat_revision != self.expected_combat_revision {
            return Err(GroundMaterialTransferCommitError::StaleCombatRevision {
                expected: self.expected_combat_revision,
                actual: actual_combat_revision,
            });
        }
        if let Some((world, structures)) = self.expected_footing_revisions {
            let actual = state.world().revision();
            if actual != world {
                return Err(GroundMaterialTransferCommitError::StaleWorldRevision {
                    expected: world,
                    actual,
                });
            }
            let actual = state.structures().revision();
            if actual != structures {
                return Err(GroundMaterialTransferCommitError::StaleStructureRevision {
                    expected: structures,
                    actual,
                });
            }
        }
        self.relocation
            .commit(state)
            .map_err(GroundMaterialTransferCommitError::Inventory)
    }
}

pub(in crate::logistics) fn validate_ground_access(
    state: &AppState,
    ground_stockpile: StockpileId,
) -> Result<(PlayerLogisticsRecord, PlayerActionGuard), GroundMaterialTransferError> {
    let player_action = validate_optional_player_action(state)
        .map_err(|_| GroundMaterialTransferError::PlayerDead)?;
    let player = state
        .logistics()
        .player()
        .copied()
        .ok_or(GroundMaterialTransferError::PlayerUninitialized)?;
    if state.player_work().active().is_some() {
        return Err(GroundMaterialTransferError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(GroundMaterialTransferError::PreparedStrikeActive);
    }
    let ground = state
        .logistics()
        .stationary_stockpile_position(ground_stockpile)
        .ok_or(GroundMaterialTransferError::GroundStockpileNotLocated {
            stockpile: ground_stockpile,
        })?;
    if ground != player.position() {
        return Err(GroundMaterialTransferError::GroundStockpileNotAtPlayer {
            stockpile: ground_stockpile,
            ground,
            player: player.position(),
        });
    }
    Ok((player, player_action))
}

/// Validates exact stack pickup from a ground stockpile at the player's current voxel.
pub fn validate_pickup_from_ground(
    registries: &Registries,
    state: &AppState,
    source: StockpileId,
    selections: &[MaterialLotSelection],
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let (player, player_action) = validate_ground_access(state, source)?;
    validate_pickup_selection(registries, state, source, selections, player, player_action)
}

fn validate_pickup_selection(
    registries: &Registries,
    state: &AppState,
    source: StockpileId,
    selections: &[MaterialLotSelection],
    player: PlayerLogisticsRecord,
    player_action: PlayerActionGuard,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let selection = validate_explicit_consumption_selection(state.inventory(), source, selections)
        .map_err(GroundMaterialTransferError::Selection)?;
    // This is a direct hand transfer into the player's pack. Ground storage
    // may legitimately hold hot matter, but neither exact lot selections nor
    // stack/quick-move UI gestures may bypass the unprotected handling limit.
    // The reverse movement remains legal so already-carried matter can be set down.
    validate_hand_temperature(&selection)?;
    let relocation = validate_material_relocation_from_selection(
        registries,
        state,
        player.carried_stockpile(),
        selection,
    )
    .map_err(GroundMaterialTransferError::Inventory)?;
    Ok(ValidatedGroundMaterialTransfer {
        player_action,
        expected_logistics_revision: state.logistics().revision(),
        expected_combat_revision: state.combat().revision(),
        expected_footing_revisions: None,
        relocation,
    })
}

fn validate_hand_temperature(
    selection: &crate::inventory::ConsumptionSelection,
) -> Result<(), GroundMaterialTransferError> {
    if let Some(trace) = selection
        .consumed_inputs()
        .iter()
        .find(|trace| trace.profile().temperature() > MAX_HAND_SAFE_MATERIAL_TEMPERATURE)
    {
        return Err(GroundMaterialTransferError::MaterialTooHot {
            commodity: trace.profile().commodity(),
            temperature: trace.profile().temperature(),
            maximum: MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
        });
    }
    Ok(())
}

/// Validates familiar stack pickup without exposing the projection's runtime lot identities.
pub fn validate_pickup_stack_from_ground(
    registries: &Registries,
    state: &AppState,
    source: StockpileId,
    stack: &MaterialStackProjection,
    mass: Mass,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    // A projected stack may be obsolete or intentionally opaque. Authorize the
    // actual ground endpoint before revealing any source selection details.
    let (player, player_action) = validate_ground_access(state, source)?;
    let selections = stack
        .selections_for_mass(state, source, mass)
        .map_err(GroundMaterialTransferError::Stack)?;
    validate_pickup_selection(
        registries,
        state,
        source,
        &selections,
        player,
        player_action,
    )
}

/// Validates exact stack drop from carried custody into a ground stockpile at the player's voxel.
pub fn validate_drop_to_ground(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    selections: &[MaterialLotSelection],
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let (player, player_action) = validate_ground_access(state, destination)?;
    validate_drop_selection(
        registries,
        state,
        destination,
        selections,
        player,
        player_action,
    )
}

fn validate_drop_selection(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    selections: &[MaterialLotSelection],
    player: PlayerLogisticsRecord,
    player_action: PlayerActionGuard,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let selection = validate_explicit_consumption_selection(
        state.inventory(),
        player.carried_stockpile(),
        selections,
    )
    .map_err(GroundMaterialTransferError::Selection)?;
    // Empty site markers can survive removal of their terrain, but filling
    // one must not suspend physical matter. Use the fixed-floor collision
    // query shared by player placement, not nearby ledge or actor support.
    let footing = destination_footing(registries, state, destination)?;
    let relocation =
        validate_material_relocation_from_selection(registries, state, destination, selection)
            .map_err(GroundMaterialTransferError::Inventory)?;
    Ok(ValidatedGroundMaterialTransfer {
        player_action,
        expected_logistics_revision: state.logistics().revision(),
        expected_combat_revision: state.combat().revision(),
        expected_footing_revisions: footing,
        relocation,
    })
}

fn destination_footing(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
) -> Result<Option<(u64, u64)>, GroundMaterialTransferError> {
    let loose_ground = state
        .inventory()
        .get_stockpile(destination)
        .is_some_and(|stockpile| {
            stockpile.enclosure().is_none() && stockpile.supported_by().is_none()
        });
    let footing = if loose_ground {
        if !player_stationary_placement_supported(registries, state) {
            return Err(GroundMaterialTransferError::DestinationRequiresFixedFloor {
                stockpile: destination,
            });
        }
        // Generation can establish a new physical floor obligation even
        // when the authorization began in an abstract opening.
        Some((state.world().revision(), state.structures().revision()))
    } else {
        None
    };
    Ok(footing)
}

/// Move one exact, hand-safe solid stack between two co-located stationary
/// containers without inventing an intermediate carried lot or storage history.
/// A single gesture is bounded by the pack's authored mass capacity, but does
/// not require free pack space: the material never enters carried custody.
pub fn validate_transfer_local_stack(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    destination: StockpileId,
    mass: Mass,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let source = stack.stockpile();
    let (player, player_action) = validate_ground_access(state, source)?;
    let _ = validate_ground_access(state, destination)?;
    let selections = stack
        .selections_for_mass(state, source, mass)
        .map_err(GroundMaterialTransferError::Stack)?;
    let maximum = state
        .inventory()
        .get_stockpile(player.carried_stockpile())
        .expect("admitted player has pack")
        .capacity();
    if mass > maximum {
        return Err(GroundMaterialTransferError::HandTransferLimit {
            requested: mass,
            maximum,
        });
    }
    if !registries
        .materials()
        .get_form(stack.commodity().form())
        .is_some_and(|form| form.phase() == crate::material::MaterialPhase::Solid)
    {
        return Err(GroundMaterialTransferError::NonSolidHandTransfer {
            commodity: stack.commodity(),
        });
    }
    let selection = validate_explicit_consumption_selection(state.inventory(), source, &selections)
        .map_err(GroundMaterialTransferError::Selection)?;
    validate_hand_temperature(&selection)?;
    let footing = destination_footing(registries, state, destination)?;
    let relocation =
        validate_material_relocation_from_selection(registries, state, destination, selection)
            .map_err(GroundMaterialTransferError::Inventory)?;
    Ok(ValidatedGroundMaterialTransfer {
        player_action,
        expected_logistics_revision: state.logistics().revision(),
        expected_combat_revision: state.combat().revision(),
        expected_footing_revisions: footing,
        relocation,
    })
}

/// Couple two local sealed enclosures to relocate already-cooled exhaust.
/// This is closed custody, not hand transfer, heating/cooling or a pressure
/// simulation. The exact lot profile and all stored heat remain unchanged.
pub fn validate_transfer_cooled_gas(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    destination: StockpileId,
    mass: Mass,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    let source = stack.stockpile();
    let (_, player_action) = validate_ground_access(state, source)?;
    let _ = validate_ground_access(state, destination)?;
    for stockpile in [source, destination] {
        if !state
            .inventory()
            .get_stockpile(stockpile)
            .is_some_and(|record| {
                record.enclosure().is_some()
                    && record.storage_profile().can_store_phase(MaterialPhase::Gas)
            })
        {
            return Err(GroundMaterialTransferError::SealedGasEndpointRequired { stockpile });
        }
    }
    if !player_stationary_placement_supported(registries, state) {
        return Err(GroundMaterialTransferError::DestinationRequiresFixedFloor {
            stockpile: destination,
        });
    }
    let selections = stack
        .selections_for_mass(state, source, mass)
        .map_err(GroundMaterialTransferError::Stack)?;
    let selection = validate_explicit_consumption_selection(state.inventory(), source, &selections)
        .map_err(GroundMaterialTransferError::Selection)?;
    let cooled = registries
        .thermal()
        .sensible_cooling_definitions()
        .any(|definition| {
            definition.phase() == MaterialPhase::Gas
                && definition.commodity() == stack.commodity()
                && selection
                    .consumed_inputs()
                    .iter()
                    .all(|trace| trace.profile().temperature() <= definition.target_temperature())
        });
    if !cooled {
        return Err(GroundMaterialTransferError::SealedGasCoolingRequired {
            commodity: stack.commodity(),
        });
    }
    let relocation =
        validate_material_relocation_from_selection(registries, state, destination, selection)
            .map_err(GroundMaterialTransferError::Inventory)?;
    Ok(ValidatedGroundMaterialTransfer {
        player_action,
        expected_logistics_revision: state.logistics().revision(),
        expected_combat_revision: state.combat().revision(),
        expected_footing_revisions: Some((state.world().revision(), state.structures().revision())),
        relocation,
    })
}

/// Validates familiar stack drop without exposing the projection's runtime lot identities.
pub fn validate_drop_stack_to_ground(
    registries: &Registries,
    state: &AppState,
    destination: StockpileId,
    stack: &MaterialStackProjection,
    mass: Mass,
) -> Result<ValidatedGroundMaterialTransfer, GroundMaterialTransferError> {
    // Locality, liveness and exclusive work precede inspecting even a stale
    // carried stack. Exact-lot transfers already use the same access gate.
    let (player, player_action) = validate_ground_access(state, destination)?;
    let selections = stack
        .selections_for_mass(state, player.carried_stockpile(), mass)
        .map_err(GroundMaterialTransferError::Stack)?;
    validate_drop_selection(
        registries,
        state,
        destination,
        &selections,
        player,
        player_action,
    )
}
