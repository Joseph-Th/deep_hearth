//! Render-only shallow water from actual finite spring custody.
//! Each pool is clipped by the natural terrain patch; it does not modify terrain or fluid state.

use crate::content::FLUID_WATER;
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::world::{ChunkCoord, SECTION_SIDE};
use std::collections::BTreeMap;

use super::vertex::{PATCH_TRIANGLES, SectionMesh, SurfaceMesh, SurfaceVertex};

#[cfg(test)]
#[path = "water_tests.rs"]
mod tests;

type Point = [f32; 3];
pub(super) type Springs = BTreeMap<[i128; 3], f32>;

/// The indexed search is limited to the section and its top air-cell boundary.
pub(super) fn springs(state: &AppState, chunk: ChunkCoord, y: i64) -> Springs {
    let side = SECTION_SIDE as i64;
    let half = side / 2;
    let (Some(x), Some(z), Some(bottom)) = (
        chunk.world_min_x(),
        chunk.world_min_z(),
        y.checked_mul(side),
    ) else {
        return Springs::new();
    };
    let center = VoxelCoord::new(
        x.saturating_add(half),
        bottom.saturating_add(half),
        z.saturating_add(half),
    );
    state
        .logistics()
        .fluid_store_locations_near(center, half as u8)
        .filter(|(_, p)| {
            ChunkCoord::containing(*p) == chunk
                && p.y()
                    .checked_sub(1)
                    .is_some_and(|v| v.div_euclid(side) == y)
        })
        .filter_map(|(id, p)| {
            if !state.fluid().is_natural_spring(id) {
                return None;
            }
            let volume = state
                .fluid()
                .get_store(id)?
                .contents()
                .filter(|c| c.fluid() == FLUID_WATER)
                .map_or(0.0, |c| c.volume().microliters() as f32 / 1_000_000_000.0);
            Some((
                [i128::from(p.x()), i128::from(p.y()), i128::from(p.z())],
                volume,
            ))
        })
        .collect()
}

/// Lower only the private center of a natural spring patch. Its dry basin
/// retains the same silhouette when standing water is withdrawn.
pub(super) fn shape_basins(terrain: &mut SectionMesh, origin: VoxelCoord, springs: &Springs) {
    if springs.is_empty() {
        return;
    }
    let changes: Vec<_> = super::ground::upward_patches(terrain, origin)
        .filter_map(|(cell, start, face)| {
            let volume = springs.get(&cell)?;
            let rim = face[..8]
                .iter()
                .map(|v| v.position()[1])
                .fold(f32::INFINITY, f32::min);
            let floor = (cell[1] - i128::from(origin.y())) as f32;
            let height = (rim - 0.16).max(floor - 0.48).min(face[8].position()[1]);
            Some((start + 8, height, *volume > 0.0))
        })
        .collect();
    for (index, height, wet) in changes {
        terrain
            .pass_mut(false)
            .shape_spring_center(index, height, wet);
    }
}

pub(super) fn mesh_water(
    terrain: &SectionMesh,
    origin: VoxelCoord,
    springs: &Springs,
) -> SurfaceMesh {
    let mut mesh = SurfaceMesh::default();
    if springs.is_empty() {
        return mesh;
    }
    for (cell, _, face) in super::ground::upward_patches(terrain, origin) {
        if let Some(&volume) = springs.get(&cell).filter(|v| **v > 0.0) {
            pool(&mut mesh, face, volume);
        }
    }
    mesh
}

/// Clip the ground triangle below a horizontal water plane. Intersections
/// are computed in local coordinates so the result survives render rebasing.
fn submerged(triangle: [Point; 3], level: f32) -> Vec<Point> {
    let mut polygon = Vec::with_capacity(4);
    for i in 0..3 {
        let a = triangle[i];
        let b = triangle[(i + 1) % 3];
        if a[1] <= level {
            polygon.push(a);
        }
        if (a[1] <= level) != (b[1] <= level) {
            let t = (level - a[1]) / (b[1] - a[1]);
            polygon.push([a[0] + (b[0] - a[0]) * t, level, a[2] + (b[2] - a[2]) * t]);
        }
    }
    polygon
}

fn triangles(polygon: &[Point]) -> impl Iterator<Item = [Point; 3]> + '_ {
    (1..polygon.len().saturating_sub(1)).map(|i| [polygon[0], polygon[i], polygon[i + 1]])
}

fn volume_at(patches: &[[Point; 3]; 8], level: f32) -> f32 {
    patches
        .iter()
        .map(|&patch| {
            let polygon = submerged(patch, level);
            triangles(&polygon)
                .map(|[a, b, c]| {
                    let area =
                        ((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])).abs() * 0.5;
                    area * ((level - a[1]) + (level - b[1]) + (level - c[1])) / 3.0
                })
                .sum::<f32>()
        })
        .sum()
}

fn pool(mesh: &mut SurfaceMesh, face: &[SurfaceVertex], volume: f32) {
    // The finite basin is one cell wide. Pull the outer ring towards its
    // center along actual triangle edges, keeping an irregular dry margin.
    let center = face[8].position();
    let points: [Point; 9] = std::array::from_fn(|i| {
        let p = face[i].position();
        let factor = if i < 4 { 0.70 } else { 0.91 };
        std::array::from_fn(|axis| center[axis] + (p[axis] - center[axis]) * factor)
    });
    let patches = PATCH_TRIANGLES.map(|tri| tri.map(|i| points[i]));
    let mut lo = points.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
    let mut hi = points
        .iter()
        .map(|p| p[1])
        .fold(f32::NEG_INFINITY, f32::max)
        + volume / 0.1;
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        if volume_at(&patches, mid) < volume {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let level = (lo + hi) * 0.5;
    let light = face[8].light()[0];
    let tint = [0.45 + light * 0.55; 3];
    for patch in patches {
        let polygon = submerged(patch, level);
        for tri in triangles(&polygon) {
            mesh.push_triangle(tri.map(|p| {
                SurfaceVertex::colored([p[0], level, p[2]], [0.0, 1.0, 0.0], tint, light)
            }));
        }
    }
}
