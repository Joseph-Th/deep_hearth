//! Target corner brackets on actual terrain faces, including shaped patches.
//! These are transient presentation only and add no collision or interaction authority.

use super::model::{P, add, mul, sub};
use super::quad::FaceAxes;
use super::vertex::{SurfaceMesh, SurfaceVertex};
use crate::spatial::{CubeFace, VoxelCoord};
use crate::world::PlayerBlockTarget;

fn cell_relative(cell: VoxelCoord, origin: VoxelCoord) -> P {
    [
        (i128::from(cell.x()) - i128::from(origin.x())) as f32,
        (i128::from(cell.y()) - i128::from(origin.y())) as f32,
        (i128::from(cell.z()) - i128::from(origin.z())) as f32,
    ]
}

fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn mix(a: P, b: P, t: f32) -> P {
    add(a, mul(sub(b, a), t))
}

fn axes(face: CubeFace) -> FaceAxes {
    FaceAxes::ALL
        .into_iter()
        .find(|a| a.face == face)
        .expect("all six cube faces")
}

/// Read the rendered perimeter, not a second approximation of the terrain's shape.
/// Greedy faces may cover many cells; only the selected unit cell is outlined.
fn face_corners(vertices: &[SurfaceVertex], cell: P, face: CubeFace) -> Option<[P; 4]> {
    let axes = axes(face);
    let corners: [P; 4] = std::array::from_fn(|i| vertices[i].position());
    let rounded = corners.map(|p| p.map(f32::round));
    let plane = cell[axes.normal_axis] + if axes.positive { 1.0 } else { 0.0 };
    if rounded.iter().any(|p| p[axes.normal_axis] != plane) {
        return None;
    }
    let n = cross(sub(rounded[1], rounded[0]), sub(rounded[2], rounded[0]));
    if (n[axes.normal_axis] > 0.0) != axes.positive || n[axes.normal_axis] == 0.0 {
        return None;
    }
    for axis in [axes.a, axes.b] {
        let lo = rounded
            .iter()
            .map(|p| p[axis])
            .fold(f32::INFINITY, f32::min);
        let hi = rounded
            .iter()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max);
        if cell[axis] < lo || cell[axis] + 1.0 > hi {
            return None;
        }
    }
    if vertices.len() == 9 {
        return Some(corners);
    }
    // Exact coplanar greedy rectangle: preserve the orientation of the emitted face.
    Some(rounded.map(|p| {
        let mut q = cell;
        q[axes.normal_axis] = plane;
        for axis in [axes.a, axes.b] {
            let lo = rounded
                .iter()
                .map(|p| p[axis])
                .fold(f32::INFINITY, f32::min);
            q[axis] += if p[axis] == lo { 0.0 } else { 1.0 };
        }
        q
    }))
}

fn corner_marks(corners: [P; 4], patch: Option<&[SurfaceVertex]>, face: CubeFace) -> SurfaceMesh {
    let n = axes(face).normal().map(|v| v as f32);
    let center = patch.map_or_else(
        || mul(corners.into_iter().fold([0.0; 3], add), 0.25),
        |v| v[8].position(),
    );
    let mut mesh = SurfaceMesh::default();
    // Short, narrow corner marks preserve the material surface and avoid a full glowing cage.
    let vertex = |p| {
        SurfaceVertex::new(
            add(p, mul(n, 0.022)),
            [0.0; 2],
            [1.0, 0.0],
            n,
            1.0,
            u32::MAX - 1,
            [0.80, 0.48, 0.12, 1.0],
        )
    };
    for i in 0..4 {
        for (edge, neighbor) in [(i, (i + 1) % 4), ((i + 3) % 4, (i + 3) % 4)] {
            let midpoint = patch.map_or_else(
                || mix(corners[i], corners[neighbor], 0.5),
                |v| v[4 + edge].position(),
            );
            // Each strip lies in one of the actual rendered corner triangles.
            let point = |along: f32, inward: f32| {
                add(
                    corners[i],
                    add(
                        mul(sub(midpoint, corners[i]), along),
                        mul(sub(center, corners[i]), inward),
                    ),
                )
            };
            mesh.push_quad(
                [
                    vertex(point(0.06, 0.035)),
                    vertex(point(0.44, 0.035)),
                    vertex(point(0.44, 0.075)),
                    vertex(point(0.06, 0.075)),
                ],
                false,
            );
        }
    }
    mesh
}

/// Returns at most eight small quads on the exact visible face of a selected block.
/// The source is the existing terrain opaque mesh, whose contiguous natural patches
/// precede appended vertex-colored ground detail. Other surfaces never match.
#[must_use]
pub fn mesh_target_highlight(
    source: &SurfaceMesh,
    target: PlayerBlockTarget,
    origin: VoxelCoord,
) -> SurfaceMesh {
    let cell = cell_relative(target.voxel(), origin);
    let mut vertices = source.vertices();
    while let Some(first) = vertices.first() {
        if first.texture_key() == u32::MAX || first.texture_key() == u32::MAX - 1 {
            break;
        }
        let count = if first.texture_key() == first.secondary_texture_key() {
            4
        } else {
            9
        };
        let Some(face) = vertices.get(..count) else {
            break;
        };
        if let Some(corners) = face_corners(face, cell, target.face()) {
            return corner_marks(corners, (count == 9).then_some(face), target.face());
        }
        vertices = &vertices[count..];
    }
    SurfaceMesh::default()
}

#[cfg(test)]
#[path = "target_highlight_tests.rs"]
mod tests;
