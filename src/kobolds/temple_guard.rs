//! Heavy temple wardens physically challenge intruders on a short, supported hall lane.
//!
//! The architect's original post is implicit in generated geometry. Only a
//! resident actually walking a challenge or local inspection needs persistent state.
//! Local sight uses the full two-high body and respects opaque stone. A guardian
//! advances defensively only while its next hall cell can still see the intruder;
//! it also makes brief, collision-checked quiet gallery inspections on a local clock.
//! It never pursues beyond its post. Distant temples are not scanned; there is no combat.

use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::survival::Vitality;
use crate::world::{BlockStateId, ChunkCoord, WORLD_MIN_Y, temple_warden_route_at};

use super::{
    SCOUT_STEP_TICKS,
    visibility::{scout_visible_from, within_manhattan_reach},
};

/// One inspection cycle every 120 slow ticks (7.2 simulated minutes). Unvisited
/// sanctuaries stay at their standing post and consume no offscreen AI work.
const TEMPLE_INSPECTION_CYCLE_TICKS: u64 = 120;
const TEMPLE_INSPECTION_LOCAL_REACH: u64 = 8;
/// Every third quiet circuit checks the existing dormant drive bay.
const TEMPLE_ENGINE_INSPECTION_INTERVAL_CYCLES: u64 = 3;

mod infrastructure;
pub(super) use infrastructure::{first_temple_member_overlap, validate_temple_occupancy};

#[cfg(test)]
#[path = "temple_guard/temporal_validation_tests.rs"]
mod temporal_validation_tests;

/// Resolve a durable cursor to the actual face-adjacent temple corridor.
/// The returning half repeats cells; no cursor enters the installed copper drive.
pub(super) fn warden_position(route: [VoxelCoord; 3], step: u8) -> Option<VoxelCoord> {
    match step {
        0..=2 => Some(route[usize::from(step)]),
        4..=12 => {
            let dx = match step {
                4 | 10 => 1,
                5 | 9 => 2,
                6 | 8 => 3,
                7 => 4,
                11 | 12 => 0,
                _ => unreachable!("bounded engine gallery cursor"),
            };
            Some(VoxelCoord::new(
                route[2].x().checked_add(dx)?,
                route[2].y(),
                if step == 12 {
                    route[1].z()
                } else {
                    route[2].z()
                },
            ))
        }
        _ => None,
    }
}

fn retreat_step(step: u8) -> u8 {
    match step {
        0 => 0,
        4 => 2,
        1 | 2 | 5..=7 => step - 1,
        8..=11 => step + 1,
        12 => 0,
        _ => unreachable!("trusted temple cursor must name a real patrol cell"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TempleWardenRecord {
    pub(super) chunk: ChunkCoord,
    pub(super) step: u8,
}

fn warden_body_cells(position: VoxelCoord) -> Option<[VoxelCoord; 2]> {
    Some([
        position,
        VoxelCoord::new(position.x(), position.y().checked_add(1)?, position.z()),
    ])
}

fn clear_body_cell(registries: &Registries, state: &AppState, position: VoxelCoord) -> bool {
    // An air-valued terrain block can contain embodied living timber.
    // Reuse the world's complete physical collision truth for both body cells.
    warden_body_cells(position).is_some_and(|cells| {
        cells.into_iter().all(|cell| {
            state
                .world()
                .full_cell_collision_at(registries.world(), cell)
                == Some(false)
        })
    })
}

fn clear_standing_cell(registries: &Registries, state: &AppState, position: VoxelCoord) -> bool {
    let Some(top_y) = position.y().checked_add(2) else {
        return false;
    };
    let Some(max_x) = position.x().checked_add(1) else {
        return false;
    };
    let Some(max_z) = position.z().checked_add(1) else {
        return false;
    };
    let body_bounds =
        crate::spatial::VoxelBounds::new(position, VoxelCoord::new(max_x, top_y, max_z))
            .expect("positive one-cell warden footprint");
    position.y() > WORLD_MIN_Y
        && clear_body_cell(registries, state, position)
        && !state.structures().has_embodied_member_intersecting(body_bounds)
        // World air alone does not mean free space: built infrastructure has
        // separate durable custody and blocks both occupied warden cells.
        && [position, VoxelCoord::new(position.x(), position.y() + 1, position.z())]
            .into_iter()
            .all(|cell| !state.logistics().has_stationary_occupant_at(cell))
        && state
            .world()
            .full_cell_collision_at(
                registries.world(),
                VoxelCoord::new(position.x(), position.y() - 1, position.z()),
            )
            == Some(true)
}

/// Player sight resolves either visible cell of the actual two-high warden,
/// with real illumination on the observed cell. A waist-high obstruction may
/// hide the feet without hiding an illuminated head.
pub(super) fn warden_visible_to_player(
    registries: &Registries,
    state: &AppState,
    warden: VoxelCoord,
    player: VoxelCoord,
) -> bool {
    let Some(warden_y) = warden.y().checked_add(1) else {
        return false;
    };
    let warden_head = VoxelCoord::new(warden.x(), warden_y, warden.z());
    super::visibility::player_sees_resident_body(registries, state, player, [warden, warden_head])
}

/// The heavy guardian watches with its complete two-cell body, rather than
/// seeing only along the floor. The player's occupied head cell is similarly
/// observable. Each of the four local rays checks authoritative opacity and
/// range, so this never reveals a distant or hidden actor.
fn warden_sees_intruder(
    registries: &Registries,
    state: &AppState,
    warden: VoxelCoord,
    player: VoxelCoord,
) -> bool {
    let Some(warden_head_y) = warden.y().checked_add(1) else {
        return false;
    };
    let Some(player_head_y) = player.y().checked_add(1) else {
        return false;
    };
    let warden_head = VoxelCoord::new(warden.x(), warden_head_y, warden.z());
    let player_head = VoxelCoord::new(player.x(), player_head_y, player.z());
    [warden, warden_head].into_iter().any(|eye| {
        [player, player_head]
            .into_iter()
            .any(|target| scout_visible_from(registries, state, eye, target))
    })
}

/// Only a living intruder on the sanctuary side of the ancestral post can
/// trigger a challenge. The same rule owns visible defensive posture.
pub(super) fn warden_is_challenging(
    registries: &Registries,
    state: &AppState,
    post: VoxelCoord,
    current: VoxelCoord,
    player: VoxelCoord,
) -> bool {
    player.z() <= post.z()
        && state
            .survival()
            .player()
            .is_some_and(|actor| actor.vitality() != Vitality::ZERO)
        && warden_sees_intruder(registries, state, current, player)
}

fn inspection_step(at: SimulationTick, step: u8, player_near: bool, seen: bool) -> Option<u8> {
    if !player_near || seen {
        return None;
    }
    let phase = at.value() % TEMPLE_INSPECTION_CYCLE_TICKS;
    let engine_round = (at.value() / TEMPLE_INSPECTION_CYCLE_TICKS)
        .is_multiple_of(TEMPLE_ENGINE_INSPECTION_INTERVAL_CYCLES);
    match (step, phase) {
        (0, 0) => Some(1),
        (1, SCOUT_STEP_TICKS) => Some(2),
        (2, p) if p == 2 * SCOUT_STEP_TICKS && engine_round => Some(4),
        (2, p) if p == 2 * SCOUT_STEP_TICKS => Some(1),
        (1, p) if p == 3 * SCOUT_STEP_TICKS => Some(0),
        (4..=11, p) if p == (u64::from(step) - 1) * SCOUT_STEP_TICKS => Some(step + 1),
        (12, p) if p == 11 * SCOUT_STEP_TICKS => Some(0),
        _ => None,
    }
}

/// A warden can inherit a caste warning only by directly seeing the
/// archivist at its actual breached-archive post, not by knowing remote blocks.
pub(super) fn warden_sees_archive_vigil(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    super::temple_archivist::archive_vigil_visible_to_warden(registries, state, position)
}

/// The drive watch uses its actual adjacent copper housing, not a remotely
/// flagged machine. Only an empty authored drive cell is an observable breach;
/// a full-cube replacement or ungenerated terrain does not disclose what is
/// behind it. The resident must physically reach the end of the engine patrol.
pub(super) fn warden_sees_missing_drive(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    let Some(route) = temple_warden_route_at(registries, state, position) else {
        return false;
    };
    if warden_position(route, 7) != Some(position) {
        return false;
    }
    let Some(x) = position.x().checked_add(1) else {
        return false;
    };
    let housing = VoxelCoord::new(x, position.y(), position.z());
    state.world().block_at(housing) == Some(BlockStateId::AIR)
        && !state.structures().blocks_full_cell(housing)
}

pub(super) fn warden_has_damage_warning(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    warden_sees_archive_vigil(registries, state, position)
        || warden_sees_missing_drive(registries, state, position)
}

/// Choose between a real intruder challenge, a local inspection and retreat.
fn plan_warden_step(
    registries: &Registries,
    state: &AppState,
    route: [VoxelCoord; 3],
    step: u8,
    player: VoxelCoord,
    at: SimulationTick,
) -> u8 {
    let current = warden_position(route, step).expect("trusted patrol has a valid cursor");
    let alive = state
        .survival()
        .player()
        .is_some_and(|actor| actor.vitality() != Vitality::ZERO);
    // Home activates an implicit resident; once it travels, its actual body
    // remains locally relevant even when the player leaves the home radius.
    let nearby = alive
        && (within_manhattan_reach(route[0], player, TEMPLE_INSPECTION_LOCAL_REACH)
            || within_manhattan_reach(current, player, TEMPLE_INSPECTION_LOCAL_REACH));
    let seen = alive && warden_sees_intruder(registries, state, current, player);
    // The ancestral post determines the guarded boundary even if a side
    // intruder moves across the actual sentry's present position.
    let aware = seen && player.z() <= route[0].z();
    // Never advance into a blind spot merely because the previous cell saw
    // the same intruder.
    if aware
        && step < 2
        && warden_sees_intruder(registries, state, route[usize::from(step + 1)], player)
    {
        return step + 1;
    }
    // When the inner-hall sentry can actually see an archivist holding a
    // damaged archive, it keeps the threshold rather than wandering east
    // on routine machinery rounds. That posture vanishes when the visual
    // link is broken; no extra alarm entity or hidden knowledge is created.
    if nearby
        && ((step == 2 && warden_sees_archive_vigil(registries, state, current))
            || (step == 7 && warden_sees_missing_drive(registries, state, current)))
    {
        return step;
    }
    if let Some(round) = inspection_step(at, step, nearby, seen) {
        return round;
    }
    if !aware && step > 0 {
        retreat_step(step)
    } else {
        step
    }
}

/// Advance one resident over at most one real face-adjacent hall cell on the
/// existing sparse scout clock. A living, visible intruder draws the guardian
/// forward; otherwise a locally simulated, unseen resident may make a brief
/// scheduled inspection, or withdraw one cell toward its ancestral post.
pub(crate) fn apply_temple_warden_tick(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) -> Vec<crate::world::TempleDriveService> {
    let mut observed_service = Vec::new();
    if !at.value().is_multiple_of(SCOUT_STEP_TICKS) {
        return observed_service;
    }
    let Some(player) = state.logistics().player().map(|actor| actor.position()) else {
        return observed_service;
    };
    // Ordinary homebound defenders remain implicit. Only an actually displaced
    // defender continues its return after the player leaves its chunk. Iterating
    // the sparse saved cursors does not discover or animate dormant remote sites.
    let mut active = state
        .kobold_state()
        .temple_wardens
        .iter()
        .filter_map(|record| {
            let x = record.chunk.world_min_x()?.checked_add(8)?;
            let z = record.chunk.world_min_z()?.checked_add(8)?;
            temple_warden_route_at(registries, state, VoxelCoord::new(x, -19, z))
                .map(|route| (record.chunk, route))
        })
        .collect::<Vec<_>>();
    for [post, _] in crate::world::nearby_temple_residents(registries, state, player) {
        let chunk = ChunkCoord::containing(post);
        if !active.iter().any(|(present, _)| *present == chunk) {
            let route = temple_warden_route_at(registries, state, post)
                .expect("generated temple resident retains its patrol route");
            active.push((chunk, route));
        }
    }
    for (chunk, route) in active {
        let step = state.kobold_state().temple_warden_step(chunk);
        let current = warden_position(route, step).expect("trusted patrol has a valid cursor");
        if !clear_standing_cell(registries, state, current) {
            continue;
        }
        // Maintenance takes the entire patrol slot and cannot occur while
        // confronting a nearby threat or outside the local simulation radius.
        if let Some(service) = service_drive_at_post(registries, state, step, current, player, at) {
            if crate::world::player_can_see_from_eye_at(registries, state, player, current, at)
                && crate::world::player_sees_temple_service_face(
                    registries,
                    state,
                    service.target(),
                    current,
                )
            {
                observed_service.push(service);
            }
            continue;
        }
        let next_step = plan_warden_step(registries, state, route, step, player, at);
        if next_step == step {
            continue;
        }
        let destination = warden_position(route, next_step).expect("patrol plan names a real cell");
        // A warden fills two vertical cells. An airborne intruder may occupy
        // only the upper one, even when the floor cell is free.
        let intersects_player =
            crate::logistics::player_body_occupies_voxel(registries, state, destination)
                || destination.y().checked_add(1).is_none_or(|head_y| {
                    crate::logistics::player_body_occupies_voxel(
                        registries,
                        state,
                        VoxelCoord::new(destination.x(), head_y, destination.z()),
                    )
                });
        if intersects_player || !clear_standing_cell(registries, state, destination) {
            continue;
        }
        let displaced = &mut state.kobold_state_mut().temple_wardens;
        match displaced.binary_search_by_key(&chunk, |record| record.chunk) {
            Ok(index) if next_step == 0 => {
                displaced.remove(index);
            }
            Ok(index) => displaced[index].step = next_step,
            Err(index) => displaced.insert(
                index,
                TempleWardenRecord {
                    chunk,
                    step: next_step,
                },
            ),
        }
    }
    observed_service
}

/// Only the real engine-tour endpoint can seat a patch. The warden must
/// have a living nearby observer to be locally simulated. A directly
/// threatening player prevents service; more distant observation is permitted.
fn service_drive_at_post(
    registries: &Registries,
    state: &mut AppState,
    step: u8,
    current: VoxelCoord,
    player: VoxelCoord,
    at: SimulationTick,
) -> Option<crate::world::TempleDriveService> {
    if step != 7
        || !within_manhattan_reach(current, player, TEMPLE_INSPECTION_LOCAL_REACH)
        || super::living_player_observer(state).is_none()
        || super::patrol::living_player_deters_scout(registries, state, current)
        || crate::logistics::player_body_occupies_voxel(registries, state, current)
    {
        return None;
    }
    crate::world::reseat_temple_drive_scrap(registries, state, current, at)
}

/// A saved displacement is only a possible step along one real generated
/// temple lane. Validate the cursor before the shared current-body occupancy pass.
pub(super) fn validate_warden_cursors(
    registries: &Registries,
    state: &AppState,
) -> Result<(), &'static str> {
    let mut previous = None;
    for &TempleWardenRecord { chunk, step } in &state.kobold_state().temple_wardens {
        if previous.is_some_and(|before| before >= chunk) {
            return Err("kobold temple warden records must have unique sorted homes");
        }
        previous = Some(chunk);
        if !matches!(step, 1..=2 | 4..=12) {
            return Err("kobold temple warden has an invalid off-post cursor");
        }
        // A hall displacement needs one real scout-clock move per face-adjacent
        // cell. The engine-gallery cursor below already enforces its later
        // scheduled first tour; the ordinary hall steps need the same bound.
        if step <= 2 && state.tick().value() < u64::from(step) * SCOUT_STEP_TICKS {
            return Err("kobold temple warden precedes its first physical hall step");
        }
        if step >= 4 {
            // A forged future gallery position cannot appear before the first
            // scheduled engine tour could physically have reached that cell.
            let earliest = TEMPLE_INSPECTION_CYCLE_TICKS * TEMPLE_ENGINE_INSPECTION_INTERVAL_CYCLES
                + (u64::from(step) - 2) * SCOUT_STEP_TICKS;
            if state.tick().value() < earliest {
                return Err("kobold temple warden precedes its first physical engine tour");
            }
        }
        let Some(x) = chunk.world_min_x().and_then(|min| min.checked_add(8)) else {
            return Err("kobold temple warden has an overflowing home chunk");
        };
        let Some(z) = chunk.world_min_z().and_then(|min| min.checked_add(8)) else {
            return Err("kobold temple warden has an overflowing home chunk");
        };
        let Some(route) = temple_warden_route_at(registries, state, VoxelCoord::new(x, -19, z))
        else {
            return Err("kobold temple warden lacks an authored generated sanctuary");
        };
        if warden_position(route, step).is_none() {
            return Err("kobold temple warden cursor lacks a representable position");
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "temple_guard_tests.rs"]
mod tests;
