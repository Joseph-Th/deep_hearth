//! Horizontal body sweep against voxel faces.

use crate::core::state::AppState;
use crate::registry::Registries;
use crate::spatial::{HorizontalVelocity, NANOMETERS_PER_VOXEL, VoxelCoord, WorldPoint};
use crate::survival::LocomotionDefinition;

use super::collision::{CellFootprint, body_cell_blocks_motion, player_motion_footprint};
use crate::logistics::PlayerBodyState;

use super::{
    PlayerBodyMotionError, body_height, horizontal_voxel_bounds, integrate_velocity,
    length_nanometers,
};

/// Checks the straight standing-body sweep from the actual current foot
/// position to a neighboring cell, preserving the perpendicular offset.
/// This is geometric advice only, not a walk-time or permission guarantee.
pub fn project_player_level_approach(
    registries: &Registries,
    state: &AppState,
    destination: VoxelCoord,
) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    let body = player
        .body()
        .with_stance(crate::logistics::PlayerStance::Standing);
    let origin = body.voxel_position();
    let dx = i128::from(destination.x()) - i128::from(origin.x());
    let dz = i128::from(destination.z()) - i128::from(origin.z());
    if destination.y() != origin.y() || dx.abs() + dz.abs() != 1 {
        return false;
    }
    let Some(center) = WorldPoint::centered_on_voxel_floor(destination) else {
        return false;
    };
    let locomotion = registries.survival().physiology().locomotion();
    let foot = body.foot_position();
    let (axis, proposed) = if dx != 0 {
        (HorizontalAxis::X, center.x_nanometers())
    } else {
        (HorizontalAxis::Z, center.z_nanometers())
    };
    let footprint = |voxel| player_motion_footprint(registries, state, voxel);
    if super::collision::first_player_body_collision_where(body, locomotion, |voxel| {
        body_cell_blocks_motion(registries, state, body, locomotion, voxel)
    })
    .is_some()
    {
        return false;
    }
    if !matches!(
        sweep_horizontal_axis(body, locomotion, proposed, axis, &footprint),
        Ok((resolved, _)) if resolved == proposed
    ) {
        return false;
    }
    let endpoint = match axis {
        HorizontalAxis::X => WorldPoint::new(proposed, foot.y_nanometers(), foot.z_nanometers()),
        HorizontalAxis::Z => WorldPoint::new(foot.x_nanometers(), foot.y_nanometers(), proposed),
    };
    super::collision::player_body_is_grounded_at(
        registries,
        state,
        body.with_motion(
            endpoint,
            crate::spatial::HorizontalVelocity::ZERO,
            crate::spatial::VerticalVelocity::ZERO,
            body.stance(),
        ),
    )
}

pub(super) fn resolve_horizontal_motion(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
    velocity: HorizontalVelocity,
    footprint: &impl Fn(VoxelCoord) -> Option<CellFootprint>,
) -> Result<(WorldPoint, bool, bool), PlayerBodyMotionError> {
    let position = body.foot_position();
    let proposed_x = position
        .x_nanometers()
        .checked_add(integrate_velocity(velocity.x_nanometers_per_second())?)
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    let proposed_z = position
        .z_nanometers()
        .checked_add(integrate_velocity(velocity.z_nanometers_per_second())?)
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    let (resolved_x, collided_x) =
        sweep_horizontal_axis(body, locomotion, proposed_x, HorizontalAxis::X, footprint)?;
    let x_resolved = body.with_motion(
        WorldPoint::new(resolved_x, position.y_nanometers(), position.z_nanometers()),
        velocity,
        body.vertical_velocity(),
        body.stance(),
    );
    let (resolved_z, collided_z) = sweep_horizontal_axis(
        x_resolved,
        locomotion,
        proposed_z,
        HorizontalAxis::Z,
        footprint,
    )?;
    Ok((
        WorldPoint::new(resolved_x, position.y_nanometers(), resolved_z),
        collided_x,
        collided_z,
    ))
}

#[derive(Clone, Copy)]
pub(super) enum HorizontalAxis {
    X,
    Z,
}

/// Both horizontal axes use the same checked leading-face sweep. The perpendicular body
/// footprint is examined at each crossed cell, so a faster input cannot tunnel through a wall.
/// The contact flag includes exact-face arrival even when no displacement is clipped.
pub(super) fn sweep_horizontal_axis(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
    proposed: i64,
    axis: HorizontalAxis,
    footprint: &impl Fn(VoxelCoord) -> Option<CellFootprint>,
) -> Result<(i64, bool), PlayerBodyMotionError> {
    let position = body.foot_position();
    let current = match axis {
        HorizontalAxis::X => position.x_nanometers(),
        HorizontalAxis::Z => position.z_nanometers(),
    };
    if proposed == current {
        return Ok((current, false));
    }
    let (lower, upper) = body_horizontal_extents(locomotion)?;
    let (min_y, max_y) = vertical_voxel_bounds(body, locomotion)?;
    let (min_x, max_x, min_z, max_z) = horizontal_voxel_bounds(body, locomotion)
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    let (min_other, max_other) = match axis {
        HorizontalAxis::X => (min_z, max_z),
        HorizontalAxis::Z => (min_x, max_x),
    };
    let other_center = match axis {
        HorizontalAxis::X => position.z_nanometers(),
        HorizontalAxis::Z => position.x_nanometers(),
    };
    let column = |cell, leading, proposed| {
        column_contact(
            axis,
            cell,
            (min_y, max_y),
            (min_other, max_other),
            other_center,
            lower + upper,
            leading,
            proposed,
            footprint,
        )
    };
    if proposed > current {
        let current_leading = current
            .checked_add(upper)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
        let proposed_leading = proposed
            .checked_add(upper)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
        let first = current_leading.div_euclid(NANOMETERS_PER_VOXEL);
        let last = proposed_leading.div_euclid(NANOMETERS_PER_VOXEL);
        for cell in first..=last {
            if let Some(wall) = column(cell, current_leading, proposed_leading)? {
                return Ok((
                    wall.checked_sub(upper)
                        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?,
                    true,
                ));
            }
        }
    } else {
        let current_leading = current
            .checked_sub(lower)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
        let proposed_leading = proposed
            .checked_sub(lower)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
        let first = proposed_leading.div_euclid(NANOMETERS_PER_VOXEL)
            - i64::from(proposed_leading.rem_euclid(NANOMETERS_PER_VOXEL) == 0);
        let last = current_leading
            .checked_sub(1)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?
            .div_euclid(NANOMETERS_PER_VOXEL);
        for cell in (first..=last).rev() {
            if let Some(wall) = column(cell, current_leading, proposed_leading)? {
                return Ok((
                    wall.checked_add(lower)
                        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?,
                    true,
                ));
            }
        }
    }
    Ok((proposed, false))
}

fn column_contact(
    axis: HorizontalAxis,
    cell: i64,
    (min_y, max_y): (i64, i64),
    (min_other, max_other): (i64, i64),
    other_center: i64,
    width: i64,
    leading: i64,
    proposed: i64,
    footprint: &impl Fn(VoxelCoord) -> Option<CellFootprint>,
) -> Result<Option<i64>, PlayerBodyMotionError> {
    let positive = proposed > leading;
    let mut nearest: Option<i64> = None;
    let origin = i128::from(cell) * i128::from(NANOMETERS_PER_VOXEL);
    for y in min_y..=max_y {
        for other in min_other..=max_other {
            let voxel = match axis {
                HorizontalAxis::X => VoxelCoord::new(cell, y, other),
                HorizontalAxis::Z => VoxelCoord::new(other, y, cell),
            };
            let Some(shape) = footprint(voxel) else {
                continue;
            };
            let (along, across) = match axis {
                HorizontalAxis::X => (shape.x, shape.z),
                HorizontalAxis::Z => (shape.z, shape.x),
            };
            if !CellFootprint::overlaps_axis(across, other_center, width, other) {
                continue;
            }
            let face = origin + i128::from(if positive { along.0 } else { along.1 });
            if !(i128::from(leading.min(proposed))..=i128::from(leading.max(proposed)))
                .contains(&face)
            {
                continue;
            }
            let face =
                i64::try_from(face).map_err(|_| PlayerBodyMotionError::CoordinateOverflow)?;
            nearest = Some(nearest.map_or(face, |prior| {
                if positive {
                    prior.min(face)
                } else {
                    prior.max(face)
                }
            }));
        }
    }
    Ok(nearest)
}

fn body_horizontal_extents(
    locomotion: LocomotionDefinition,
) -> Result<(i64, i64), PlayerBodyMotionError> {
    let width = length_nanometers(locomotion.body_width())
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    let lower = width / 2;
    Ok((lower, width - lower))
}

fn vertical_voxel_bounds(
    body: PlayerBodyState,
    locomotion: LocomotionDefinition,
) -> Result<(i64, i64), PlayerBodyMotionError> {
    let foot_y = body.foot_position().y_nanometers();
    let height = length_nanometers(body_height(locomotion, body.stance()))
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    let top_exclusive = foot_y
        .checked_add(height)
        .ok_or(PlayerBodyMotionError::CoordinateOverflow)?;
    Ok((
        foot_y.div_euclid(NANOMETERS_PER_VOXEL),
        top_exclusive
            .checked_sub(1)
            .ok_or(PlayerBodyMotionError::CoordinateOverflow)?
            .div_euclid(NANOMETERS_PER_VOXEL),
    ))
}

#[cfg(test)]
#[path = "horizontal_tests.rs"]
mod tests;
