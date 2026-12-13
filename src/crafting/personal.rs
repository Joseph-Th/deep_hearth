//! Ordinary personal crafting over the player's carried inventory projection.

use std::error::Error;
use std::fmt::{Display, Formatter};
use std::num::NonZeroU64;

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, MaterialStackProjectionError, StockpileId};
use crate::material::CommodityKey;
use crate::production::ProcessId;
use crate::registry::Registries;

use super::{
    ManualCraftInputPlanError, ManualCraftRequest, ManualCraftStartRequest,
    ManualCraftStockpileOption, StartManualCraftError, ValidatedManualCraftStart,
    manual_craft_options_from_stockpile, plan_manual_craft_from_stockpile,
    validate_start_manual_craft,
};

/// Failure while converting one familiar personal-crafting request into canonical manual work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerManualCraftError {
    PlayerNotAdmitted,
    PlayerDead,
    InputPlan(ManualCraftInputPlanError),
    Stack(MaterialStackProjectionError),
    StackCommodityMismatch {
        expected: CommodityKey,
        actual: CommodityKey,
    },
    Start(StartManualCraftError),
}

impl Display for PlayerManualCraftError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerNotAdmitted => formatter.write_str("player is not admitted"),
            Self::PlayerDead => formatter.write_str("player is dead"),
            Self::InputPlan(error) => {
                write!(formatter, "personal craft input planning failed: {error}")
            }
            Self::Stack(error) => {
                write!(formatter, "personal craft stack selection failed: {error}")
            }
            Self::StackCommodityMismatch { expected, actual } => write!(
                formatter,
                "personal craft expects material {} form {} but selected stack contains material {} form {}",
                expected.material().value(),
                expected.form().value(),
                actual.material().value(),
                actual.form().value()
            ),
            Self::Start(error) => write!(formatter, "personal craft could not start: {error}"),
        }
    }
}

impl Error for PlayerManualCraftError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::PlayerNotAdmitted | Self::PlayerDead | Self::StackCommodityMismatch { .. } => {
                None
            }
            Self::InputPlan(error) => Some(error),
            Self::Stack(error) => Some(error),
            Self::Start(error) => Some(error),
        }
    }
}

fn carried_stockpile(
    state: &AppState,
) -> Result<crate::inventory::StockpileId, PlayerManualCraftError> {
    let carried = state
        .logistics()
        .player()
        .ok_or(PlayerManualCraftError::PlayerNotAdmitted)?
        .carried_stockpile();
    // Logistics-only capability fixtures can inspect catalogs without a survival actor.
    // A dead admitted actor cannot inspect inputs through any personal start path.
    if state.player_observation_position().is_none() {
        return Err(PlayerManualCraftError::PlayerDead);
    }
    Ok(carried)
}

fn with_optional_equipment(
    craft: ManualCraftRequest,
    equipment: Option<EquipmentId>,
) -> ManualCraftRequest {
    match equipment {
        Some(equipment) => craft.with_equipment(equipment),
        None => craft,
    }
}

/// Projects the stable manual-recipe catalog against the player's carried inventory only.
///
/// Material availability is current read-side evidence. Starting work still revalidates exact
/// inventory, tool, survival, attention, and output-capacity state through the canonical owners.
pub fn player_manual_craft_options(
    registries: &Registries,
    state: &AppState,
) -> Result<Vec<ManualCraftStockpileOption>, PlayerManualCraftError> {
    let carried = carried_stockpile(state)?;
    manual_craft_options_from_stockpile(registries, state, carried)
        .map_err(PlayerManualCraftError::InputPlan)
}

/// Starts an ordinary recipe/batch choice from carried custody and returns output there in place.
///
/// Durable homogeneous inputs are selected deterministically behind this boundary. Recipes whose
/// inputs have gameplay-relevant stack-local state, currently age-sensitive food, reject here and
/// must use [`validate_start_player_manual_craft_from_stack`] with an explicit projected stack.
pub fn validate_start_player_manual_craft(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    equipment: Option<EquipmentId>,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let carried = carried_stockpile(state)?;
    let craft = plan_manual_craft_from_stockpile(registries, state, process, carried, batches)
        .map_err(PlayerManualCraftError::InputPlan)?;
    let craft = with_optional_equipment(craft, equipment);
    validate_start_manual_craft(registries, state, ManualCraftStartRequest::in_place(craft))
        .map_err(PlayerManualCraftError::Start)
}

/// Starts personal crafting while routing physical offcuts, chips and other residual forms into
/// an accessible waste stockpile instead of mixing them with carried products.
/// Both destinations must satisfy canonical capacity, locality and revision checks.
pub fn validate_start_player_manual_craft_with_residue_destination(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    equipment: Option<EquipmentId>,
    residue_destination: crate::inventory::StockpileId,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let carried = carried_stockpile(state)?;
    let craft = plan_manual_craft_from_stockpile(registries, state, process, carried, batches)
        .map_err(PlayerManualCraftError::InputPlan)?;
    let craft = with_optional_equipment(craft, equipment);
    validate_start_manual_craft(
        registries,
        state,
        ManualCraftStartRequest::in_place(craft).with_residue_destination(residue_destination),
    )
    .map_err(PlayerManualCraftError::Start)
}

/// Starts one actor-visible personal-crafting catalog row without exposing recipe identity at the
/// action boundary.
///
/// The option is read-side evidence rather than an authorization token. Current carried matter,
/// equipment, survival, attention, capacity, and owner revisions are re-read by the canonical
/// personal-craft path when work is admitted.
pub fn validate_start_player_manual_craft_option(
    registries: &Registries,
    state: &AppState,
    option: ManualCraftStockpileOption,
    batches: NonZeroU64,
    equipment: Option<EquipmentId>,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    validate_start_player_manual_craft(registries, state, option.process(), batches, equipment)
}

/// Starts personal crafting from one explicitly chosen familiar stack.
///
/// This is the player-facing path for freshness-sensitive or otherwise deliberately chosen
/// physical cohorts. The projection remains revision-bound and resolves back to exact lot slices
/// internally; callers never receive or persist lot identity.
pub fn validate_start_player_manual_craft_from_stack(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: &MaterialStackProjection,
    equipment: Option<EquipmentId>,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    start_from_stack(registries, state, process, batches, stack, equipment, None)
}

/// Prepare a selected food or material cohort, retaining the useful product in the pack
/// while reserving a separate physical destination for residual material.
pub fn validate_start_player_manual_craft_from_stack_with_residue_destination(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: &MaterialStackProjection,
    equipment: Option<EquipmentId>,
    residue_destination: StockpileId,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    start_from_stack(
        registries,
        state,
        process,
        batches,
        stack,
        equipment,
        Some(residue_destination),
    )
}

/// Work on an accessible local material cohort without passing it through the
/// pack. The selected source owns the input and receives the useful output;
/// optional residue is routed through the usual canonical reservations.
pub fn validate_start_player_local_manual_craft_from_stack(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: &MaterialStackProjection,
    equipment: Option<EquipmentId>,
    residue_destination: Option<StockpileId>,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let _ = carried_stockpile(state)?;
    let source = stack.stockpile();
    crate::logistics::validate_player_stockpile_access(state, source)
        .map_err(StartManualCraftError::StockpileAccess)
        .map_err(PlayerManualCraftError::Start)?;
    start_from_source(
        registries,
        state,
        process,
        batches,
        stack,
        equipment,
        (source, residue_destination),
        source,
    )
}

fn start_from_stack(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: &MaterialStackProjection,
    equipment: Option<EquipmentId>,
    residue_destination: Option<StockpileId>,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let carried = carried_stockpile(state)?;
    start_from_source(
        registries,
        state,
        process,
        batches,
        stack,
        equipment,
        (carried, residue_destination),
        carried,
    )
}

/// Route useful output and optional residue into explicitly selected local custody.
/// Automatic input comes from the pack; an explicit stack may be carried or local.
pub fn validate_start_player_routed_manual_craft(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: Option<&MaterialStackProjection>,
    equipment: Option<EquipmentId>,
    routes: (StockpileId, Option<StockpileId>),
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let carried = carried_stockpile(state)?;
    if let Some(stack) = stack {
        let source = stack.stockpile();
        crate::logistics::validate_player_stockpile_access(state, source)
            .map_err(StartManualCraftError::StockpileAccess)
            .map_err(PlayerManualCraftError::Start)?;
        return start_from_source(
            registries, state, process, batches, stack, equipment, routes, source,
        );
    }
    let craft = plan_manual_craft_from_stockpile(registries, state, process, carried, batches)
        .map_err(PlayerManualCraftError::InputPlan)?;
    start_routed(
        registries,
        state,
        with_optional_equipment(craft, equipment),
        routes,
    )
}

fn start_routed(
    registries: &Registries,
    state: &AppState,
    craft: ManualCraftRequest,
    (destination, residue): (StockpileId, Option<StockpileId>),
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let mut request = ManualCraftStartRequest::new(craft, destination);
    if let Some(residue) = residue {
        request = request.with_residue_destination(residue);
    }
    validate_start_manual_craft(registries, state, request).map_err(PlayerManualCraftError::Start)
}

fn start_from_source(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    batches: NonZeroU64,
    stack: &MaterialStackProjection,
    equipment: Option<EquipmentId>,
    routes: (StockpileId, Option<StockpileId>),
    source: StockpileId,
) -> Result<ValidatedManualCraftStart, PlayerManualCraftError> {
    let definition = registries.crafting().get_manual(process).ok_or({
        PlayerManualCraftError::InputPlan(ManualCraftInputPlanError::UnknownManualProcess {
            process,
        })
    })?;
    if stack.commodity() != definition.input() {
        return Err(PlayerManualCraftError::StackCommodityMismatch {
            expected: definition.input(),
            actual: stack.commodity(),
        });
    }
    let required = definition
        .input_mass()
        .milligrams()
        .checked_mul(batches.get())
        .map(Mass::from_milligrams)
        .ok_or({
            PlayerManualCraftError::InputPlan(ManualCraftInputPlanError::InputMassOverflow {
                process,
                batches,
            })
        })?;
    let selections = stack
        .selections_for_mass(state, source, required)
        .map_err(PlayerManualCraftError::Stack)?;
    let craft = with_optional_equipment(
        ManualCraftRequest::new(process, source, selections),
        equipment,
    );
    start_routed(registries, state, craft, routes)
}

#[cfg(test)]
#[path = "personal_tests.rs"]
mod tests;
