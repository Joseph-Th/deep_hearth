//! Reusable compound shapes for workshop equipment.

use super::model::{Model, P, Paint, add};
use super::motion::Motion;
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Parts {
    pub a: Paint,
    pub b: Paint,
    pub c: Paint,
    pub d: Paint,
}

pub(super) fn cylinder(m: &mut Model, a: P, b: P, radius: f32, paint: Paint) {
    m.profile(
        a,
        b,
        &[(0.0, radius, radius), (1.0, radius, radius)],
        12,
        paint,
    );
}

pub(super) fn frame(m: &mut Model, wood: Paint, x: f32, z: f32, y: f32) {
    for side in [-1.0, 1.0] {
        for end in [-1.0, 1.0] {
            m.box_part([side * x, y * 0.5, end * z], [0.065, y * 0.5, 0.065], wood);
        }
        for height in [0.20, y - 0.06] {
            m.box_part([0.0, height, side * z], [x, 0.045, 0.045], wood);
            m.box_part([side * x, height, 0.0], [0.045, 0.045, z], wood);
        }
        m.taper(
            [side * x, 0.20, -z],
            [side * x, y - 0.07, z],
            0.035,
            0.035,
            wood.tint(0.86),
        );
    }
}

pub(super) fn bench(m: &mut Model, wood: Paint, x: f32, z: f32, y: f32) {
    frame(m, wood, x * 0.83, z * 0.83, y);
    for i in 0..5 {
        let dz = z * 0.4;
        m.box_part(
            [0.0, y + 0.045, (i as f32 - 2.0) * dz],
            [x, 0.045, dz * 0.49],
            wood.tint(0.92 + i as f32 * 0.025),
        );
    }
}

/// Hollow rim and individually connected spokes, not a solid disk.
pub(super) fn wheel(m: &mut Model, c: P, r: f32, thickness: f32, paint: Paint) {
    m.moving(c, [0.0, 0.0, 1.0], Motion::Spin, 1.1, |m| {
        wheel_geometry(m, c, r, thickness, paint);
    });
}

fn wheel_geometry(m: &mut Model, c: P, r: f32, thickness: f32, paint: Paint) {
    let point = |i: usize, radius: f32, z: f32| {
        let a = i as f32 * TAU / 16.0;
        add(c, [a.cos() * radius, a.sin() * radius, z])
    };
    let inner = r * 0.82;
    for i in 0..16 {
        let j = i + 1;
        let a = point(i, r, -thickness);
        let b = point(j, r, -thickness);
        let c0 = point(j, inner, -thickness);
        let d = point(i, inner, -thickness);
        let e = point(i, r, thickness);
        let f = point(j, r, thickness);
        let g = point(j, inner, thickness);
        let h = point(i, inner, thickness);
        m.polygon([a, d, c0, b], paint);
        m.polygon([e, f, g, h], paint);
        m.polygon([a, b, f, e], paint);
        m.polygon([d, h, g, c0], paint.tint(0.85));
        if i % 2 == 0 {
            m.taper(
                c,
                point(i, inner + 0.04, 0.0),
                thickness * 0.65,
                thickness * 0.55,
                paint,
            );
        }
    }
    cylinder(
        m,
        add(c, [0.0, 0.0, -thickness * 1.5]),
        add(c, [0.0, 0.0, thickness * 1.5]),
        r * 0.16,
        paint,
    );
}

/// Open vessel with a bottom, outward sloped sides, rim and recessed inner wall.
pub(super) fn basin(m: &mut Model, c: P, r: f32, height: f32, paint: Paint, sides: usize) {
    let point = |i: usize, radius: f32, y: f32| {
        let a = i as f32 * TAU / sides as f32;
        add(c, [a.cos() * radius, y, a.sin() * radius])
    };
    let floor = height * 0.20;
    for i in 0..sides {
        let j = i + 1;
        let a = point(i, r * 0.77, 0.0);
        let b = point(j, r * 0.77, 0.0);
        let d = point(i, r, height);
        let e = point(j, r, height);
        let f = point(i, r * 0.78, height);
        let g = point(j, r * 0.78, height);
        let h = point(i, r * 0.57, floor);
        let k = point(j, r * 0.57, floor);
        m.polygon([a, d, e, b], paint);
        m.polygon([d, f, g, e], paint);
        m.polygon([f, h, k, g], paint.tint(0.73));
        m.polygon([add(c, [0.0, floor, 0.0]), k, h], paint.tint(0.70));
        m.polygon([c, a, b], paint);
    }
}
