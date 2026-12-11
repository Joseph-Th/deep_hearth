//! Return matching carried fragments to an existing damaged terrain cell.

use crate::content::{
    BLOCK_STATE_SOIL, BLOCK_STATE_STONE, FORM_CHIP, MATERIAL_SOIL, MATERIAL_STONE,
};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::inventory::{
    MaterialStackProjection, ValidatedMaterialEgress, apply_material_egress,
    project_material_stacks, validate_explicit_consumption_selection,
    validate_material_egress_from_selection,
};
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::{HorizontalVelocity, VerticalVelocity, ViewDirection, VoxelCoord};

use super::{BlockStateId, raycast_player_block};

pub(super) const BACKFILL_BATCH: Mass = Mass::from_milligrams(1_000_000);

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainBackfillOutcome {
    pub target: VoxelCoord,
    pub added: Mass,
    pub remaining_deficit: Mass,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerrainBackfillError {
    PlayerUnavailable,
    PlayerOccupied,
    UnstableBody,
    NoTerrainTarget,
    WrongMaterial,
    IntactTerrain,
    InvalidSource,
    AmbiguousSource,
    RevisionExhausted,
}

impl std::fmt::Display for TerrainBackfillError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerUnavailable => "No living player can backfill terrain.",
            Self::PlayerOccupied => "Finish current work or queued interactions before backfilling.",
            Self::UnstableBody => "Stand still on solid ground to backfill terrain.",
            Self::NoTerrainTarget => "Aim at a reachable, partially excavated soil or stone cell.",
            Self::WrongMaterial => "Backfill requires matching pure soil or stone fragments at the terrain's authored temperature.",
            Self::IntactTerrain => "This terrain cell is already at full mass.",
            Self::InvalidSource => "The carried fragment stack is unavailable or has changed.",
            Self::AmbiguousSource => "More than one carried fragment cohort matches; store the other cohorts first.",
            Self::RevisionExhausted => "There is insufficient revision capacity to backfill terrain.",
        })
    }
}

impl std::error::Error for TerrainBackfillError {}

pub(crate) fn is_backfill_material(commodity: CommodityKey) -> bool {
    commodity == CommodityKey::new(MATERIAL_SOIL, FORM_CHIP)
        || commodity == CommodityKey::new(MATERIAL_STONE, FORM_CHIP)
}

struct BackfillPlan {
    target: VoxelCoord,
    block: BlockStateId,
    full: Mass,
    restored: Mass,
    egress: ValidatedMaterialEgress,
}

impl BackfillPlan {
    fn outcome(&self) -> TerrainBackfillOutcome {
        TerrainBackfillOutcome {
            target: self.target,
            added: self.egress.total_consumed(),
            remaining_deficit: self
                .full
                .checked_sub(self.restored)
                .expect("bounded restoration"),
        }
    }
}

fn selected_stack(
    registries: &Registries,
    state: &AppState,
    commodity: CommodityKey,
) -> Result<MaterialStackProjection, TerrainBackfillError> {
    use TerrainBackfillError as E;
    let carried = state
        .logistics()
        .player()
        .ok_or(E::PlayerUnavailable)?
        .carried_stockpile();
    let mut matches = project_material_stacks(registries, state, carried)
        .map_err(|_| E::InvalidSource)?
        .into_iter()
        .filter(|stack| stack.commodity() == commodity);
    let stack = matches.next().ok_or(E::InvalidSource)?;
    if matches.next().is_some() {
        return Err(E::AmbiguousSource);
    }
    Ok(stack)
}

/// Preview exactly the selected-material backfill action, without changing custody or time.
pub fn project_pointed_terrain_backfill(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Option<Result<TerrainBackfillOutcome, TerrainBackfillError>> {
    let Some(crate::logistics::PlayerActiveSelection::Material(commodity)) =
        state.logistics().active_selection()
    else {
        return None;
    };
    if !is_backfill_material(commodity) {
        return None;
    }
    Some(
        selected_stack(registries, state, commodity)
            .and_then(|stack| validate(registries, state, &stack, direction))
            .map(|plan| plan.outcome()),
    )
}

pub(crate) fn backfill_selected_terrain(
    registries: &Registries,
    state: &mut AppState,
    commodity: CommodityKey,
    direction: ViewDirection,
) -> Result<TerrainBackfillOutcome, TerrainBackfillError> {
    let stack = selected_stack(registries, state, commodity)?;
    backfill_terrain(registries, state, &stack, direction)
}

fn validate(
    registries: &Registries,
    state: &AppState,
    stack: &MaterialStackProjection,
    direction: ViewDirection,
) -> Result<BackfillPlan, TerrainBackfillError> {
    use TerrainBackfillError as E;
    crate::player::validate_player_action(state).map_err(|_| E::PlayerUnavailable)?;
    let player = state.logistics().player().ok_or(E::PlayerUnavailable)?;
    if state.player_work().active().is_some()
        || state.logistics().has_pending_direct_action()
        || state.combat().has_prepared_strike()
    {
        return Err(E::PlayerOccupied);
    }
    if !crate::logistics::player_body_is_grounded(registries, state)
        || player.body().horizontal_velocity() != HorizontalVelocity::ZERO
        || player.body().vertical_velocity() != VerticalVelocity::ZERO
    {
        return Err(E::UnstableBody);
    }
    let hit = raycast_player_block(registries, state, direction)
        .map_err(|_| E::NoTerrainTarget)?
        .ok_or(E::NoTerrainTarget)?;
    if !matches!(hit.state(), BLOCK_STATE_SOIL | BLOCK_STATE_STONE) {
        return Err(E::NoTerrainTarget);
    }
    let block = registries
        .world()
        .block_for_state(hit.state())
        .ok_or(E::NoTerrainTarget)?;
    let fragments = block.excavation().ok_or(E::NoTerrainTarget)?;
    if stack.commodity() != fragments.fragmented_commodity()
        || stack.composition() != &fragments.composition()
        || stack.temperature() != fragments.temperature()
    {
        return Err(E::WrongMaterial);
    }
    let full = block.represented_mass();
    let current = state
        .world()
        .represented_mass_at(registries.world(), hit.voxel())
        .ok_or(E::NoTerrainTarget)?;
    let deficit = full.checked_sub(current).ok_or(E::NoTerrainTarget)?;
    if deficit.is_zero() {
        return Err(E::IntactTerrain);
    }
    if !state.can_spend_world_revisions(1) || !state.can_spend_inventory_revisions(1) {
        return Err(E::RevisionExhausted);
    }
    let mass = deficit.min(BACKFILL_BATCH).min(stack.mass());
    let carried = player.carried_stockpile();
    let slices = stack
        .selections_for_mass(state, carried, mass)
        .map_err(|_| E::InvalidSource)?;
    let selection = validate_explicit_consumption_selection(state.inventory(), carried, &slices)
        .map_err(|_| E::InvalidSource)?;
    let egress = validate_material_egress_from_selection(state.inventory(), selection)
        .map_err(|_| E::InvalidSource)?;
    Ok(BackfillPlan {
        target: hit.voxel(),
        block: hit.state(),
        full,
        restored: current
            .checked_add(mass)
            .expect("bounded by full cell mass"),
        egress,
    })
}

/// Validate and commit in one control action, without retaining a stale plan.
pub(crate) fn backfill_terrain(
    registries: &Registries,
    state: &mut AppState,
    stack: &MaterialStackProjection,
    direction: ViewDirection,
) -> Result<TerrainBackfillOutcome, TerrainBackfillError> {
    let plan = validate(registries, state, stack, direction)?;
    let outcome = plan.outcome();
    let at = state.tick();
    let revision = state.world().revision();
    apply_material_egress(state.inventory_state_mut(), plan.egress);
    state.world_state_mut().apply_timed_cell_mass_change(
        revision,
        revision + 1,
        plan.target,
        plan.block,
        plan.full,
        plan.restored,
        at,
    );
    Ok(outcome)
}
