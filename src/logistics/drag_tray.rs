//! Local pulling of a material-backed timber drag tray. Inventory ownership
//! never changes; only the stationary custody voxel and paid exertion do.
use crate::content::STORAGE_TIMBER_DRAG_TRAY;
use crate::core::{
    quantity::{Energy, Mass, Volume},
    state::AppState,
};
use crate::inventory::StockpileId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::survival::{SurvivalExertion, apply_survival_tick, decide_immediate_exertion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragTrayError {
    PlayerUnavailable,
    HandsBusy,
    NotAdjacentLevelTray,
    MountedOrReserved,
    BlockedGround,
    InsufficientReserves,
    RevisionExhausted,
}
impl std::fmt::Display for DragTrayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerUnavailable => "a living player must stand on fixed ground",
            Self::HandsBusy => "empty your hand and finish active work or pending interactions",
            Self::NotAdjacentLevelTray => {
                "select a timber drag tray in a cardinally adjacent cell at the same height"
            }
            Self::MountedOrReserved => {
                "tray is mounted or participates in admitted work; settle or release it first"
            }
            Self::BlockedGround => {
                "pull needs clear generated level ground and an unobstructed destination"
            }
            Self::InsufficientReserves => {
                "insufficient metabolic energy or hydration for this loaded pull"
            }
            Self::RevisionExhausted => "logistics revision exhausted",
        })
    }
}
impl std::error::Error for DragTrayError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragTrayPull {
    pub stockpile: StockpileId,
    pub from: VoxelCoord,
    pub to: VoxelCoord,
    pub cargo: Mass,
    pub exertion: SurvivalExertion,
}

fn level_neighbors(position: VoxelCoord) -> impl Iterator<Item = VoxelCoord> {
    use crate::spatial::CubeFace;
    [
        CubeFace::North,
        CubeFace::East,
        CubeFace::South,
        CubeFace::West,
    ]
    .into_iter()
    .filter_map(move |face| face.adjacent_voxel(position))
}

/// Only query the four adjacent cells, not remote storage contents.
pub fn nearby_drag_trays(state: &AppState) -> Vec<StockpileId> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    level_neighbors(player.position())
        .flat_map(|at| state.logistics().stockpiles_at(at))
        .filter(|id| is_tray(state, *id))
        .collect()
}

fn is_tray(state: &AppState, id: StockpileId) -> bool {
    state
        .inventory()
        .get_stockpile(id)
        .and_then(|pile| pile.enclosure())
        .is_some_and(|body| body.definition() == STORAGE_TIMBER_DRAG_TRAY)
}

fn clear_ground(registries: &Registries, state: &AppState, at: VoxelCoord) -> bool {
    state.world().block_at(at) == Some(crate::world::BlockStateId::AIR)
        && state.world().full_cell_collision_at(registries.world(), at) == Some(false)
        && !state.structures().has_materialized_member_at(at)
        && !crate::world::generated_position_lacks_fixed_footing(registries, state, at)
        && !crate::kobolds::opening_kobold_occupies_voxel(state, at)
        && !crate::kobolds::temple_caste_occupies_voxel(registries, state, at)
}

fn destination_clear(state: &AppState, at: VoxelCoord) -> bool {
    state.logistics().equipment_at(at).next().is_none()
        && state.logistics().energy_stores_at(at).next().is_none()
        && state.logistics().fluid_stores_at(at).next().is_none()
        && state.logistics().stockpiles_at(at).all(|id| {
            state
                .inventory()
                .get_stockpile(id)
                .is_some_and(|pile| pile.enclosure().is_none() && pile.supported_by().is_none())
        })
}

fn in_work(state: &AppState, id: StockpileId) -> bool {
    state.production().jobs().any(|job| {
        job.source() == id
            || job
                .output_streams()
                .iter()
                .any(|stream| stream.destination() == id)
    })
}

/// Conditional projection of a single cardinal level pull. The player walks
/// first using ordinary movement, then draws the tray into their current cell.
pub fn assess_drag_tray_pull(
    registries: &Registries,
    state: &AppState,
    id: StockpileId,
) -> Result<DragTrayPull, DragTrayError> {
    let to = state
        .logistics()
        .player()
        .ok_or(DragTrayError::PlayerUnavailable)?
        .position();
    assess_at(registries, state, id, to, false)
}

/// Read-only departure check for a player-selected adjacent edge. The actual
/// pull still requires the player to traverse and settle at its destination.
pub fn assess_drag_tray_step(
    registries: &Registries,
    state: &AppState,
    id: StockpileId,
    to: VoxelCoord,
) -> Result<DragTrayPull, DragTrayError> {
    assess_at(registries, state, id, to, true)
}

fn assess_at(
    registries: &Registries,
    state: &AppState,
    id: StockpileId,
    to: VoxelCoord,
    departing: bool,
) -> Result<DragTrayPull, DragTrayError> {
    use DragTrayError as E;
    crate::player::validate_player_action(state).map_err(|_| E::PlayerUnavailable)?;
    let player = state.logistics().player().ok_or(E::PlayerUnavailable)?;
    let body = player.body();
    if body.horizontal_velocity() != crate::spatial::HorizontalVelocity::ZERO
        || body.vertical_velocity() != crate::spatial::VerticalVelocity::ZERO
        || !super::player_stationary_placement_supported(registries, state)
    {
        return Err(E::PlayerUnavailable);
    }
    if state.player_work().active().is_some()
        || state.combat().has_prepared_strike()
        || state.logistics().has_pending_direct_action()
        || state.logistics().active_selection().is_some()
    {
        return Err(E::HandsBusy);
    }
    let from = state
        .logistics()
        .stationary_stockpile_position(id)
        .filter(|from| level_neighbors(to).any(|at| at == *from))
        .filter(|from| {
            if departing {
                *from == player.position()
            } else {
                to == player.position()
            }
        })
        .filter(|_| is_tray(state, id))
        .ok_or(E::NotAdjacentLevelTray)?;
    if !clear_ground(registries, state, from)
        || !clear_ground(registries, state, to)
        || !destination_clear(state, to)
    {
        return Err(E::BlockedGround);
    }
    let pile = state.inventory().get_stockpile(id).expect("observed tray");
    if pile.supported_by().is_some() || !pile.reserved_inbound().is_zero() || in_work(state, id) {
        return Err(E::MountedOrReserved);
    }
    let cargo = pile.stored_mass();
    let total = cargo
        .checked_add(pile.embodied_mass())
        .expect("bounded tray mass")
        .milligrams();
    // 100 J plus 40 J per kg of actual moved mass; 100 uL plus 8 uL/kg,
    // rounded upward only at the represented hydration unit.
    let exertion = SurvivalExertion::new(
        Energy::from_nanojoules(100_000_000_000 + u128::from(total) * 40_000),
        Volume::from_microliters(100 + (total * 8).div_ceil(1_000_000)),
    );
    if !crate::survival::can_admit_immediate_exertion(state, exertion) {
        return Err(E::InsufficientReserves);
    }
    state
        .logistics()
        .revision()
        .checked_add(1)
        .ok_or(E::RevisionExhausted)?;
    Ok(DragTrayPull {
        stockpile: id,
        from,
        to,
        cargo,
        exertion,
    })
}

/// Atomic synchronous operation: all checks and both owner plans are resolved
/// immediately before publication; no tick or external caller can intervene.
pub fn pull_drag_tray(
    registries: &Registries,
    state: &mut AppState,
    id: StockpileId,
) -> Result<DragTrayPull, DragTrayError> {
    let plan = assess_drag_tray_pull(registries, state, id)?;
    let exertion = decide_immediate_exertion(registries, state, plan.exertion)
        .map_err(|_| DragTrayError::InsufficientReserves)?;
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_drag_tray_pull(
        revision,
        revision + 1,
        id,
        plan.from,
        plan.to,
    );
    let _ = apply_survival_tick(state, Some(exertion));
    Ok(plan)
}
