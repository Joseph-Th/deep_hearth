//! Axis-aligned face geometry shared by greedy terrain and vegetation emission.

use crate::spatial::CubeFace;

use super::vertex::{SurfaceMesh, SurfaceVertex};

/// Darkening applied for 0..=3 occluding neighbors around one face corner.
const AMBIENT_OCCLUSION_LEVELS: [f32; 4] = [1.0, 0.78, 0.6, 0.42];

/// Corner light is a 0..=60 average of four 0..=15 sky samples.
pub(super) const CORNER_LIGHT_SCALE: f32 = 60.0;

/// Face orientation: normal axis, sign, and the two tangent axes with `a x b = +normal axis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FaceAxes {
    pub(super) face: CubeFace,
    pub(super) normal_axis: usize,
    pub(super) positive: bool,
    pub(super) a: usize,
    pub(super) b: usize,
}

impl FaceAxes {
    pub(super) const ALL: [Self; 6] = [
        Self::new(CubeFace::East, 0, true),
        Self::new(CubeFace::West, 0, false),
        Self::new(CubeFace::Top, 1, true),
        Self::new(CubeFace::Bottom, 1, false),
        Self::new(CubeFace::South, 2, true),
        Self::new(CubeFace::North, 2, false),
    ];

    const fn new(face: CubeFace, normal_axis: usize, positive: bool) -> Self {
        Self {
            face,
            normal_axis,
            positive,
            a: (normal_axis + 1) % 3,
            b: (normal_axis + 2) % 3,
        }
    }

    pub(super) const fn normal(self) -> [i64; 3] {
        let mut normal = [0; 3];
        normal[self.normal_axis] = if self.positive { 1 } else { -1 };
        normal
    }

    /// Corner tangent signs in canonical order (0,0), (1,0), (1,1), (0,1) over (a, b).
    pub(super) const fn corner_offsets(self, corner: usize) -> ([i64; 3], [i64; 3]) {
        let (along_a, along_b) = match corner {
            0 => (-1, -1),
            1 => (1, -1),
            2 => (1, 1),
            _ => (-1, 1),
        };
        let mut a = [0; 3];
        let mut b = [0; 3];
        a[self.a] = along_a;
        b[self.b] = along_b;
        (a, b)
    }
}

/// Per-corner shading for one emitted rectangle, in canonical corner order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct CornerShade {
    pub(super) occlusion: [u8; 4],
    pub(super) light: [u8; 4],
}

impl CornerShade {
    pub(super) fn is_uniform(self) -> bool {
        self.occlusion
            .iter()
            .all(|&value| value == self.occlusion[0])
            && self.light.iter().all(|&value| value == self.light[0])
    }

    fn brightness(self, corner: usize) -> u32 {
        u32::from(3 - self.occlusion[corner]) * 64 + u32::from(self.light[corner])
    }
}

/// A `width` x `height` rectangle of faces whose cell-space minimum corner is `cell`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Quad {
    pub(super) axes: FaceAxes,
    /// Origin-relative cell coordinate of the rectangle's minimum cell.
    pub(super) cell: [f64; 3],
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) texture_key: u32,
    pub(super) shade: CornerShade,
    pub(super) tint: [f32; 4],
}

#[derive(Clone, Copy)]
pub(super) struct SurfaceSample {
    pub(super) position: [f64; 3],
    pub(super) uv: [f32; 2],
    pub(super) tint: [f32; 4],
    pub(super) normal: Option<[f32; 3]>,
    pub(super) secondary_weight: f32,
    pub(super) shade: Option<[f32; 2]>,
}

impl Quad {
    pub(super) fn emit(self, mesh: &mut SurfaceMesh) {
        self.emit_with(mesh, self.texture_key, |position, uv| SurfaceSample {
            position,
            uv,
            tint: self.tint,
            normal: None,
            secondary_weight: 0.0,
            shade: None,
        });
    }

    pub(super) fn emit_with(
        self,
        mesh: &mut SurfaceMesh,
        secondary_key: u32,
        transform: impl Fn([f64; 3], [f32; 2]) -> SurfaceSample,
    ) {
        let axes = self.axes;
        let samples = std::array::from_fn::<_, 4, _>(|corner| {
            let (along_a, along_b) = match corner {
                0 => (0.0, 0.0),
                1 => (1.0, 0.0),
                2 => (1.0, 1.0),
                _ => (0.0, 1.0),
            };
            let mut position = self.cell;
            if axes.positive {
                position[axes.normal_axis] += 1.0;
            }
            position[axes.a] += along_a * f64::from(self.width);
            position[axes.b] += along_b * f64::from(self.height);
            transform(position, face_uv(axes, position))
        });
        let face_normal = shaped_normal(samples.map(|sample| sample.position), axes);
        let corners: [SurfaceVertex; 4] = std::array::from_fn(|corner| {
            let sample = samples[corner];
            let [light, ao] = sample.shade.unwrap_or([
                f32::from(self.shade.light[corner]) / CORNER_LIGHT_SCALE,
                AMBIENT_OCCLUSION_LEVELS[usize::from(self.shade.occlusion[corner])],
            ]);
            self.vertex(sample, face_normal, secondary_key, [light, ao])
        });
        // Canonical corners wind counter-clockwise around +normal; negative faces reverse.
        let order: [usize; 4] = if axes.positive {
            [0, 1, 2, 3]
        } else {
            [0, 3, 2, 1]
        };
        let oriented = order.map(|corner| corners[corner]);
        if secondary_key != self.texture_key && samples.iter().all(|sample| sample.shade.is_some())
        {
            let samples = order.map(|corner| samples[corner]);
            let edges =
                std::array::from_fn::<_, 4, _>(|i| edge_sample(samples[i], samples[(i + 1) % 4]));
            let mut center = midpoint(
                midpoint(samples[0], samples[2]),
                midpoint(samples[1], samples[3]),
            );
            // Coons patch center: the same four edge midpoints define the curved interior.
            for axis in 0..3 {
                center.position[axis] = 0.5 * edges.iter().map(|s| s.position[axis]).sum::<f64>()
                    - 0.25 * samples.iter().map(|s| s.position[axis]).sum::<f64>();
            }
            let vertex = |s: SurfaceSample| {
                self.vertex(s, face_normal, secondary_key, s.shade.unwrap_or([1.0, 1.0]))
            };
            mesh.push_patch([
                oriented[0],
                oriented[1],
                oriented[2],
                oriented[3],
                vertex(edges[0]),
                vertex(edges[1]),
                vertex(edges[2]),
                vertex(edges[3]),
                vertex(center),
            ]);
        } else {
            let bright = order.map(|corner| self.shade.brightness(corner));
            let split_odd = bright[0] + bright[2] < bright[1] + bright[3];
            mesh.push_quad(oriented, split_odd);
        }
    }

    fn vertex(
        self,
        sample: SurfaceSample,
        face: [f32; 3],
        key: u32,
        shade: [f32; 2],
    ) -> SurfaceVertex {
        SurfaceVertex::new(
            sample.position.map(|value| value as f32),
            sample.uv,
            [shade[0], 0.0],
            mixed_normal(
                face,
                sample.normal,
                sample.shade.map_or(1.0, |_| sample.uv[0]),
            ),
            shade[1],
            self.texture_key,
            sample.tint,
        )
        .with_blend(key, sample.secondary_weight)
    }
}

fn midpoint(a: SurfaceSample, b: SurfaceSample) -> SurfaceSample {
    SurfaceSample {
        position: std::array::from_fn(|i| (a.position[i] + b.position[i]) * 0.5),
        uv: std::array::from_fn(|i| (a.uv[i] + b.uv[i]) * 0.5),
        tint: std::array::from_fn(|i| (a.tint[i] + b.tint[i]) * 0.5),
        normal: a.normal.zip(b.normal).and_then(|(a, b)| {
            let n: [f32; 3] = std::array::from_fn(|i| a[i] + b[i]);
            let length = n.iter().map(|v| v * v).sum::<f32>().sqrt();
            (length > 0.01).then(|| n.map(|v| v / length))
        }),
        secondary_weight: (a.secondary_weight + b.secondary_weight) * 0.5,
        shade: a
            .shade
            .zip(b.shade)
            .map(|(a, b)| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]),
    }
}

/// Cubic Hermite midpoint from endpoint tangent planes. It depends only on
/// the two shared corners, not on the owning face or chunk. Pinned corners
/// leave a straight edge against authored structures and ore.
fn edge_sample(a: SurfaceSample, b: SurfaceSample) -> SurfaceSample {
    let mut mid = midpoint(a, b);
    if let Some((na, nb)) = a.normal.zip(b.normal) {
        let edge: [f64; 3] = std::array::from_fn(|i| b.position[i] - a.position[i]);
        let da = edge
            .iter()
            .zip(na)
            .map(|(v, n)| v * f64::from(n))
            .sum::<f64>();
        let db = edge
            .iter()
            .zip(nb)
            .map(|(v, n)| v * f64::from(n))
            .sum::<f64>();
        for i in 0..3 {
            let soil = f64::from((a.uv[0] + b.uv[0]) * 0.5);
            let curvature = 0.035 + 0.090 * soil;
            mid.position[i] +=
                ((db * f64::from(nb[i]) - da * f64::from(na[i])) * curvature).clamp(-0.10, 0.10);
        }
    }
    mid
}

/// Smooth shared corners while retaining a small amount of stone faceting.
fn mixed_normal(face: [f32; 3], hint: Option<[f32; 3]>, soil: f32) -> [f32; 3] {
    let Some(hint) = hint else {
        return face;
    };
    if face.iter().zip(hint).map(|(a, b)| a * b).sum::<f32>() <= 0.0 {
        return face;
    }
    // Bedrock retains a little of the actual plane, while earth stays smooth.
    let faceting = (1.0 - soil) * 0.24;
    let normal: [f32; 3] = std::array::from_fn(|i| hint[i] * (1.0 - faceting) + face[i] * faceting);
    let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt();
    normal.map(|v| v / length)
}

/// Area-weighted normal of the possibly nonplanar quad.
fn shaped_normal(positions: [[f64; 3]; 4], axes: FaceAxes) -> [f32; 3] {
    let [a, b, c, d] = positions;
    let u: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
    let v: [f64; 3] = std::array::from_fn(|i| d[i] - b[i]);
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = cross.iter().map(|value| value * value).sum::<f64>().sqrt();
    let sign = if axes.positive { 1.0 } else { -1.0 };
    if length > 0.0 {
        cross.map(|value| (sign * value / length) as f32)
    } else {
        let mut normal = [0.0; 3];
        normal[axes.normal_axis] = sign as f32;
        normal
    }
}

/// World-aligned UVs: horizontal faces tile in X/Z; vertical faces keep texture "up" as +Y.
fn face_uv(axes: FaceAxes, position: [f64; 3]) -> [f32; 2] {
    let [x, y, z] = position;
    let uv = match axes.normal_axis {
        0 => [z, -y],
        1 => [x, z],
        _ => [x, -y],
    };
    uv.map(|value| value as f32)
}
