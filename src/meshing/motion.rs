//! Renderer-neutral rigid part animation; no motion or energy authority.
//! Ranges identify authored mechanical parts, never infer joints from positions.

use super::model::{P, add, mul, sub};
use super::vertex::SurfaceVertex;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Motion {
    Spin,
    Rock(f32),
    Slide(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct MovingPart {
    pub vertices: Range<usize>,
    pub pivot: P,
    pub axis: P,
    pub motion: Motion,
    pub radians_per_second: f32,
    pub phase: f32,
}

fn dot(a: P, b: P) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

impl MovingPart {
    /// Conservative swept bounds from the actual geometry, not a fixed guess.
    pub fn padding(&self, vertices: &[SurfaceVertex]) -> f32 {
        if let Motion::Slide(distance) = self.motion {
            return distance.abs() * 2.0;
        }
        let radius = vertices[self.vertices.clone()]
            .iter()
            .map(|v| {
                let d = sub(v.position(), self.pivot);
                dot(d, d).sqrt()
            })
            .fold(0.0_f32, f32::max);
        match self.motion {
            Motion::Spin => radius * 2.0,
            Motion::Rock(angle) => radius * (angle.abs() * 2.0).min(2.0),
            Motion::Slide(_) => unreachable!(),
        }
    }

    /// Both normals and positions undergo the same rigid motion. Phase zero
    /// reproduces the neutral mesh exactly, even when a part has an offset.
    pub fn transform(&self, time: f32) -> impl Fn(P, P) -> (P, P) + use<> {
        let phase = time * self.radians_per_second + self.phase;
        let (angle, shift) = match self.motion {
            Motion::Spin => (time * self.radians_per_second, 0.0),
            Motion::Rock(a) => (a * (phase.sin() - self.phase.sin()), 0.0),
            Motion::Slide(d) => (0.0, d * (phase.sin() - self.phase.sin())),
        };
        let (s, c) = angle.sin_cos();
        let axis = self.axis;
        let pivot = self.pivot;
        let rotate = move |p: P| {
            add(
                add(mul(p, c), mul(cross(axis, p), s)),
                mul(axis, dot(axis, p) * (1.0 - c)),
            )
        };
        move |p, n| {
            if angle == 0.0 {
                (add(p, mul(axis, shift)), n)
            } else {
                (add(pivot, rotate(sub(p, pivot))), rotate(n))
            }
        }
    }
}
