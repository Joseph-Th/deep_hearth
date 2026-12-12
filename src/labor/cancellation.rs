//! Voluntary release of unfinished personal work through the owning physical settlement paths.

use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::equipment::{
    apply_equipment_maintenance_interruption, decide_equipment_maintenance_interruption,
};
use crate::geology::{apply_field_prospecting_interruption, decide_field_prospecting_interruption};
use crate::inventory::{
    apply_storage_enclosure_dismantling_cancellation,
    decide_storage_enclosure_dismantling_cancellation,
};
use crate::mining::{apply_mining_cancellation, decide_mining_cancellation};
use crate::registry::Registries;
use crate::structural::{
    apply_structural_dismantling_cancellation, decide_structural_dismantling_cancellation,
};
use crate::survival::{
    apply_survival_tick, control_exertion_between, decide_control_exertion_settlement,
};
use crate::world::{
    apply_block_excavation_cancellation, apply_tree_felling_wear,
    decide_block_excavation_cancellation, decide_tree_felling_wear,
};

use super::{PlayerWork, apply_manual_power_interruption, decide_manual_power_interruption};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerWorkCancellationError {
    Idle,
    ProductionInProcess,
    IntakeInProcess,
    SettlementRevisionExhausted,
}

impl Display for PlayerWorkCancellationError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Idle => f.write_str("No active personal work to stop"),
            Self::ProductionInProcess => f.write_str("Finish the material transformation; its inputs already belong to the production job"),
            Self::IntakeInProcess => f.write_str("Finish the admitted meal or drink; its portion has already been consumed"),
            Self::SettlementRevisionExhausted => f.write_str("Cannot settle interrupted work: owner revision space is exhausted"),
        }
    }
}

impl std::error::Error for PlayerWorkCancellationError {}

/// The same action eligibility used by both clients. Consumption and manual
/// transformations already own committed inputs and are excluded.
#[must_use]
pub const fn player_work_can_cancel(work: PlayerWork) -> bool {
    !matches!(
        work,
        PlayerWork::ManualProduction { .. }
            | PlayerWork::Eating { .. }
            | PlayerWork::Drinking { .. }
    )
}

/// Stop the current personal operation at the current authoritative time.
/// No completion output is manufactured. Elapsed physical costs and partial
/// maintenance recovery settle through their existing owner plans; any
/// already embodied construction remains a planned, resumable member.
pub fn cancel_player_work(
    registries: &Registries,
    state: &mut AppState,
) -> Result<PlayerWork, PlayerWorkCancellationError> {
    use PlayerWorkCancellationError as Error;
    let active = state.player_work().active().ok_or(Error::Idle)?;
    let revision = state.player_work().revision();
    let next = revision
        .checked_add(1)
        .expect("active work reserved its release revision");
    match active {
        PlayerWork::ManualProduction { .. } => return Err(Error::ProductionInProcess),
        PlayerWork::Eating { .. } | PlayerWork::Drinking { .. } => {
            return Err(Error::IntakeInProcess);
        }
        PlayerWork::SurfaceGathering { .. } => {
            crate::surface::cancel_player_surface_gathering(state)
                .map_err(|_| Error::SettlementRevisionExhausted)?;
            return Ok(active);
        }
        PlayerWork::BlockExcavation { work } => cancel_excavation(registries, state, work)?,
        PlayerWork::Mining { job } => {
            let plan =
                decide_mining_cancellation(registries, state, state.inventory(), job, state.tick())
                    .map_err(|_| Error::SettlementRevisionExhausted)?;
            apply_mining_cancellation(state, plan);
        }
        PlayerWork::StorageEnclosureDismantling { work } => {
            let plan = decide_storage_enclosure_dismantling_cancellation(state.inventory(), work)
                .map_err(|_| Error::SettlementRevisionExhausted)?;
            apply_storage_enclosure_dismantling_cancellation(state, plan);
        }
        PlayerWork::StructuralDismantling { work } => {
            let plan = decide_structural_dismantling_cancellation(state.inventory(), work)
                .map_err(|_| Error::SettlementRevisionExhausted)?;
            apply_structural_dismantling_cancellation(state, plan);
        }
        PlayerWork::TreeFelling { .. }
        | PlayerWork::ManualPower { .. }
        | PlayerWork::Prospecting { .. }
        | PlayerWork::EquipmentMaintenance { .. } => settle_tool_work(registries, state, active),
        PlayerWork::Sleeping { .. } | PlayerWork::StructuralConstruction { .. } => {}
    }
    state
        .player_work_state_mut()
        .apply_release(revision, next, active);
    Ok(active)
}

fn settle_tool_work(registries: &Registries, state: &mut AppState, active: PlayerWork) {
    let tick = state.tick();
    match active {
        PlayerWork::TreeFelling { work } if tick > work.started_at() => {
            let plan = decide_tree_felling_wear(state, tick, true);
            apply_tree_felling_wear(state, plan);
        }
        PlayerWork::ManualPower { work } if tick > work.started_at() => {
            if let Some(plan) = decide_manual_power_interruption(registries, state, tick) {
                apply_manual_power_interruption(state, plan);
            }
        }
        PlayerWork::Prospecting { work } if tick > work.started_at() => {
            if let Some(plan) = decide_field_prospecting_interruption(registries, state, tick) {
                apply_field_prospecting_interruption(state, plan);
            }
        }
        PlayerWork::EquipmentMaintenance { work } if tick > work.started_at() => {
            if let Some(plan) = decide_equipment_maintenance_interruption(state, tick) {
                apply_equipment_maintenance_interruption(state, plan);
            }
        }
        _ => {}
    }
}

fn cancel_excavation(
    registries: &Registries,
    state: &mut AppState,
    work: super::BlockExcavationWork,
) -> Result<(), PlayerWorkCancellationError> {
    use PlayerWorkCancellationError as Error;
    let current = state.control_tick();
    let plan =
        decide_block_excavation_cancellation(registries, state, state.inventory(), work, current)
            .map_err(|_| Error::SettlementRevisionExhausted)?;
    let settled = work
        .elapsed_control_ticks_at_boundary(state.tick())
        .expect("valid excavation boundary");
    let elapsed = current
        .checked_steps_since(work.started_at())
        .expect("valid excavation interval");
    let survival = if elapsed > settled {
        let method = registries
            .mining()
            .get_method(work.method())
            .expect("admitted excavation method");
        let cost = control_exertion_between(method.exertion(), settled, elapsed)
            .expect("admitted excavation exertion");
        decide_control_exertion_settlement(registries, state, cost)
            .map_err(|_| Error::SettlementRevisionExhausted)?
    } else {
        None
    };
    apply_block_excavation_cancellation(state, plan);
    let _ = apply_survival_tick(state, survival);
    Ok(())
}
