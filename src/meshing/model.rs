//! Faceted solid geometry for authored presentation models.

use super::motion::{Motion, MovingPart};
use super::vertex::{SurfaceMesh, SurfaceVertex};
use std::f32::consts::TAU;

pub(super) type P = [f32; 3];
pub(super) fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn sub(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn mul(a: P, s: f32) -> P {
    a.map(|v| v * s)
}
fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(p: P) -> P {
    // Normalize even very small faces (e.g. a dropped flint flake).
    // A fixed epsilon in the denominator made their normals non-unit.
    let length = p.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length > 0.0 && length.is_finite() {
        mul(p, 1.0 / length)
    } else {
        [0.0; 3]
    }
}

#[derive(Clone, Copy)]
pub(super) struct Paint {
    key: u32,
    color: P,
}
impl Paint {
    pub(super) const fn color(color: P) -> Self {
        Self {
            key: u32::MAX,
            color,
        }
    }
    pub(super) const fn emissive(color: P) -> Self {
        Self {
            key: u32::MAX - 1,
            color,
        }
    }
    pub(super) const fn texture(key: u32) -> Self {
        Self {
            key,
            color: [1.0; 3],
        }
    }
    pub(super) fn tint(self, value: f32) -> Self {
        Self {
            color: mul(self.color, value),
            ..self
        }
    }
}

/// A model's local -Z is forward; a yaw rotates about its ground anchor.
pub(super) struct Model {
    pub(super) mesh: SurfaceMesh,
    origin: P,
    yaw: f32,
    scale: P,
    light: f32,
    motion_speed: f32,
}
impl Model {
    pub(super) fn new(origin: P, yaw: f32, scale: P, light: f32) -> Self {
        Self {
            mesh: SurfaceMesh::default(),
            origin,
            yaw,
            scale,
            light,
            motion_speed: 0.0,
        }
    }
    pub(super) fn with_motion(mut self, speed: f32) -> Self {
        self.motion_speed = speed;
        self
    }
    /// Capture exactly the vertices authored by one rigid part.
    pub(super) fn moving(
        &mut self,
        pivot: P,
        axis: P,
        motion: Motion,
        frequency: f32,
        build: impl FnOnce(&mut Self),
    ) {
        let start = self.mesh.vertices().len();
        build(self);
        if self.motion_speed <= 0.0 {
            return;
        }
        let (s, c) = self.yaw.sin_cos();
        let [x, y, z] = axis;
        let axis = [c * x + s * z, y, -s * x + c * z];
        let pivot = self.transform(pivot);
        // Stable local phase gives neighboring residents different idle cycles.
        let phase = (self.origin[0] * 0.71 + self.origin[2] * 0.37).rem_euclid(TAU);
        self.mesh.add_motion(MovingPart {
            vertices: start..self.mesh.vertices().len(),
            pivot,
            axis,
            motion,
            radians_per_second: frequency * self.motion_speed * TAU,
            phase,
        });
    }
    fn transform(&self, p: P) -> P {
        let [x, y, z] = std::array::from_fn(|i| p[i] * self.scale[i]);
        let (s, c) = self.yaw.sin_cos();
        add(self.origin, [c * x + s * z, y, -s * x + c * z])
    }
    pub(super) fn polygon<const N: usize>(&mut self, points: [P; N], paint: Paint) {
        let positions = points.map(|p| self.transform(p));
        let n = unit(cross(
            sub(positions[1], positions[0]),
            sub(positions[2], positions[0]),
        ));
        if n == [0.0; 3] {
            return;
        }
        // Each small tool part gets one material tile rather than a cropped
        // fraction of a world-metre tile. Face winding supplies its lighting.
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let vertex = |i: usize| {
            SurfaceVertex::new(
                positions[i],
                uv[i],
                [self.light, 0.0],
                n,
                1.0,
                paint.key,
                [paint.color[0], paint.color[1], paint.color[2], 1.0],
            )
        };
        if N == 3 {
            self.mesh.push_triangle([vertex(0), vertex(1), vertex(2)]);
        } else {
            self.mesh
                .push_quad([vertex(0), vertex(1), vertex(2), vertex(3)], false);
        }
    }
    /// Closed faceted ellipsoid or tapered part, along an arbitrary axis.
    /// The profile is (fraction along axis, radius along each transverse axis).
    pub(super) fn profile(
        &mut self,
        a: P,
        b: P,
        rings: &[(f32, f32, f32)],
        sides: usize,
        paint: Paint,
    ) {
        let axis = unit(sub(b, a));
        let reference = if axis[1].abs() > 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let u = unit(cross(axis, reference));
        let v = cross(axis, u);
        let point = |ring: usize, i: usize| {
            let (t, rx, ry) = rings[ring];
            let angle = (i as f32 + 0.5) * TAU / sides as f32;
            add(
                add(a, mul(sub(b, a), t)),
                add(mul(u, angle.cos() * rx), mul(v, angle.sin() * ry)),
            )
        };
        for i in 0..sides {
            let j = (i + 1) % sides;
            for k in 0..rings.len() - 1 {
                self.polygon(
                    [point(k, i), point(k, j), point(k + 1, j), point(k + 1, i)],
                    paint,
                );
            }
            let first = add(a, mul(sub(b, a), rings[0].0));
            let last = rings.len() - 1;
            let end = add(a, mul(sub(b, a), rings[last].0));
            self.polygon([first, point(0, j), point(0, i)], paint.tint(0.9));
            self.polygon([end, point(last, i), point(last, j)], paint);
        }
    }
    pub(super) fn taper(&mut self, a: P, b: P, r0: f32, r1: f32, paint: Paint) {
        self.profile(a, b, &[(0.0, r0, r0), (1.0, r1, r1)], 6, paint);
    }
    pub(super) fn oval(&mut self, c: P, r: P, paint: Paint) {
        self.profile(
            add(c, [0.0, -r[1], 0.0]),
            add(c, [0.0, r[1], 0.0]),
            &[
                (0.0, r[0] * 0.45, r[2] * 0.45),
                (0.20, r[0] * 0.88, r[2] * 0.88),
                (0.50, r[0], r[2]),
                (0.80, r[0] * 0.88, r[2] * 0.88),
                (1.0, r[0] * 0.45, r[2] * 0.45),
            ],
            8,
            paint,
        );
    }
    pub(super) fn box_part(&mut self, c: P, r: P, paint: Paint) {
        let a = sub(c, r);
        let b = add(c, r);
        let p = [
            [a[0], a[1], a[2]],
            [b[0], a[1], a[2]],
            [b[0], b[1], a[2]],
            [a[0], b[1], a[2]],
            [a[0], a[1], b[2]],
            [b[0], a[1], b[2]],
            [b[0], b[1], b[2]],
            [a[0], b[1], b[2]],
        ];
        for indices in [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 4, 7, 3],
            [1, 2, 6, 5],
            [0, 1, 5, 4],
            [3, 7, 6, 2],
        ] {
            self.polygon(indices.map(|i| p[i]), paint);
        }
    }
}
