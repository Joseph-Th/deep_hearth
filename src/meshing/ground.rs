//! Presentation-only ground cover rooted in the actual curved terrain triangles.
//! No new authoritative plants, items, collision or simulated resources are introduced.

use super::vertex::{PATCH_TRIANGLES, SectionMesh, SurfaceMesh, SurfaceVertex};
use super::wind::Wind;
use crate::core::state::AppState;
use crate::core::time::{Season, SimulationTick};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::world::living_canopy_shade_at;
use std::f32::consts::TAU;

#[cfg(test)]
#[path = "ground_tests.rs"]
mod tests;

type Point = [f32; 3];

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn scale(a: Point, s: f32) -> Point {
    a.map(|v| v * s)
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: Point) -> Point {
    scale(
        a,
        1.0 / a.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.00001),
    )
}

struct Scatter(u64);
impl Scatter {
    fn new(cell: [i128; 3]) -> Self {
        Self(
            (cell[0] as u64).wrapping_mul(0xa24b_aed4_963e_e407)
                ^ (cell[1] as u64).wrapping_mul(0x9fb2_1c65_1e98_df25)
                ^ (cell[2] as u64).wrapping_mul(0xd6e8_feb8_6659_fd93),
        )
    }
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut h = self.0;
        h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((h ^ (h >> 31)) >> 40) as f32 / 16_777_216.0
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.next()
    }
}

struct GroundPoint {
    position: Point,
    soil: f32,
    moisture: f32,
    light: f32,
    slope: f32,
    normal: Point,
    wind: Wind,
    compliance: f32,
}

fn sample(face: &[SurfaceVertex], rng: &mut Scatter) -> GroundPoint {
    let triangle = PATCH_TRIANGLES[(rng.next() * PATCH_TRIANGLES.len() as f32) as usize];
    let [a, b, c] = triangle.map(|i| face[i]);
    let u = rng.range(0.12, 0.87).sqrt();
    let v = rng.range(0.10, 0.90);
    let weights = [1.0 - u, u * (1.0 - v), u * v];
    let position = std::array::from_fn(|i| {
        [a, b, c]
            .iter()
            .zip(weights)
            .map(|(p, w)| p.position()[i] * w)
            .sum()
    });
    let [soil, moisture] = std::array::from_fn(|i| {
        [a, b, c]
            .iter()
            .zip(weights)
            .map(|(p, w)| p.uv()[i] * w)
            .sum()
    });
    let light = [a, b, c]
        .iter()
        .zip(weights)
        .map(|(p, w)| p.light()[0] * w)
        .sum();
    let normal = unit(cross(
        sub(b.position(), a.position()),
        sub(c.position(), a.position()),
    ));
    let slope = normal[1];
    GroundPoint {
        position,
        soil,
        moisture,
        light,
        slope,
        normal,
        wind: Wind::default(),
        compliance: 1.0,
    }
}

/// Walk the source mesh's upward natural patches and recover the air cell
/// immediately above each face. Both cosmetic cover and actual forage use
/// this same geometry/coordinate contract, before any details are appended.
pub(super) fn upward_patches(
    terrain: &SectionMesh,
    origin: VoxelCoord,
) -> impl Iterator<Item = ([i128; 3], usize, &[SurfaceVertex])> {
    let mut vertices = terrain.opaque().vertices();
    let mut offset = 0;
    let origin = [origin.x(), origin.y(), origin.z()];
    std::iter::from_fn(move || {
        while let Some(first) = vertices.first() {
            let natural = first.texture_key() != first.secondary_texture_key();
            let (face, rest) = vertices.split_at(if natural { 9 } else { 4 });
            let start = offset;
            offset += face.len();
            vertices = rest;
            if !natural {
                continue;
            }
            let [a, b, c, d] =
                std::array::from_fn::<_, 4, _>(|i| face[i].position().map(f32::round));
            if b[1] != a[1] || c[1] != a[1] || d[1] != a[1] || cross(sub(b, a), sub(d, a))[1] <= 0.0
            {
                continue;
            }
            let cell = std::array::from_fn(|i| {
                i128::from(origin[i]) + a[i].min(b[i]).min(c[i]).min(d[i]) as i128
            });
            return Some((cell, start, face));
        }
        None
    })
}

/// Scatter only on upward natural surfaces with sufficient slope and light.
pub(super) fn mesh_cover(
    terrain: &SectionMesh,
    origin: VoxelCoord,
    registries: &Registries,
    state: &AppState,
    at: SimulationTick,
    springs: &super::water::Springs,
    forage: &super::forage::ForageSites,
    wind: Wind,
) -> SurfaceMesh {
    let mut result = SurfaceMesh::default();
    let season = registries.core().calendar().date_at(at).season();
    for (cell, _, face) in upward_patches(terrain, origin) {
        if forage.contains(&cell) || springs.get(&cell).is_some_and(|volume| *volume > 0.0) {
            continue;
        }
        // Only potentially vegetated and sky-lit soil needs a canopy query.
        let center = face[8];
        let shade = if center.uv()[0] > 0.25 && center.light()[0] >= 0.72 {
            match cell.map(i64::try_from) {
                [Ok(x), Ok(y), Ok(z)] => {
                    living_canopy_shade_at(registries, state, VoxelCoord::new(x, y, z), at)
                }
                _ => 0,
            }
        } else {
            0
        };
        scatter_face(&mut result, face, cell, season, shade, wind);
    }
    result
}

fn patch_at(cell: [i128; 3]) -> f32 {
    let x = cell[0].div_euclid(4);
    let z = cell[2].div_euclid(4);
    let tx = cell[0].rem_euclid(4) as f32 * 0.25;
    let tz = cell[2].rem_euclid(4) as f32 * 0.25;
    let blend = |v: f32| v * v * (3.0 - 2.0 * v);
    let (tx, tz) = (blend(tx), blend(tz));
    let a = Scatter::new([x, 0, z]).next();
    let b = Scatter::new([x + 1, 0, z]).next();
    let c = Scatter::new([x, 0, z + 1]).next();
    let d = Scatter::new([x + 1, 0, z + 1]).next();
    (a * (1.0 - tx) + b * tx) * (1.0 - tz) + (c * (1.0 - tx) + d * tx) * tz
}

fn scatter_face(
    mesh: &mut SurfaceMesh,
    face: &[SurfaceVertex],
    cell: [i128; 3],
    season: Season,
    shade: u8,
    wind: Wind,
) {
    let mut rng = Scatter::new(cell);
    let patch = patch_at(cell);
    for attempt in 0..2 {
        let mut point = sample(face, &mut rng);
        point.wind = wind;
        point.compliance = 1.0 - f32::from(shade) / 15.0 * 0.65;
        if point.light < 0.72 || point.slope < 0.50 {
            continue;
        }
        let growth = (point.moisture * 0.72 + patch * 0.42).clamp(0.0, 1.0);
        let shelter = f32::from(shade) / 15.0;
        if attempt == 0 && understory(mesh, &point, growth, season, shade, &mut rng) {
            continue;
        }
        let chance = point.soil.powf(0.82)
            * (0.06 + growth * growth * 1.30).min(0.94)
            * point.slope
            * (1.0 - shelter * 0.68);
        if rng.next() < chance {
            if growth > 0.58
                && rng.next() < 0.09
                && matches!(season, Season::Spring | Season::Summer)
            {
                rosette(mesh, &point, &mut rng);
            } else {
                grass(mesh, &point, growth, season, &mut rng);
            }
        } else if attempt == 0 && rng.next() < 0.065 + (1.0 - point.soil) * 0.055 {
            pebble(mesh, &point, &mut rng);
        }
    }
}

// A cosmetic shade response, never a new edible resource or ecological owner.
fn understory(
    mesh: &mut SurfaceMesh,
    point: &GroundPoint,
    growth: f32,
    season: Season,
    shade: u8,
    rng: &mut Scatter,
) -> bool {
    if point.soil <= 0.45 || point.slope <= 0.65 {
        return false;
    }
    let shelter = f32::from(shade) / 15.0;
    let litter_chance = shelter * 0.70 + if season == Season::Autumn { 0.12 } else { 0.0 };
    if rng.next() < litter_chance {
        litter(mesh, point, rng);
        return true;
    }
    if growth > 0.50
        && shade >= 2
        && matches!(season, Season::Spring | Season::Summer)
        && rng.next() < (0.10 + shelter * 0.35)
    {
        fern(mesh, point, rng);
        return true;
    }
    false
}

fn color_vertex(p: Point, normal: Point, color: Point, light: f32) -> SurfaceVertex {
    SurfaceVertex::colored(p, normal, color, light)
}

fn grass(
    mesh: &mut SurfaceMesh,
    point: &GroundPoint,
    growth: f32,
    season: Season,
    rng: &mut Scatter,
) {
    let green = match season {
        Season::Spring | Season::Summer => growth,
        Season::Autumn => growth * 0.38,
        Season::Winter => growth * 0.10,
    };
    let base_color: Point = std::array::from_fn(|i| {
        [0.32, 0.245, 0.105][i] * (1.0 - green) + [0.10, 0.30, 0.045][i] * green
    });
    let count = if season == Season::Winter {
        2
    } else {
        3 + usize::from(growth > 0.68)
    };
    for _ in 0..count {
        let a = rng.range(0.0, TAU);
        let direction = [a.cos(), 0.0, a.sin()];
        let across = [-a.sin(), 0.0, a.cos()];
        let root = add(
            point.position,
            add(
                scale(direction, rng.range(-0.035, 0.035)),
                [0.0, -0.035, 0.0],
            ),
        );
        let h = rng.range(0.16, 0.43) * (0.48 + growth * 0.90);
        let w = h * rng.range(0.11, 0.19);
        let mid = add(root, add(scale(direction, h * 0.18), [0.0, h * 0.58, 0.0]));
        let tip = add(
            root,
            add(scale(direction, h * rng.range(0.40, 0.84)), [0.0, h, 0.0]),
        );
        let n = unit(add(scale(direction, -0.60), [0.0, 0.85, 0.0]));
        let color = scale(base_color, rng.range(0.90, 1.12));
        let v = |p, c| color_vertex(p, n, c, point.light);
        let lo = scale(color, 0.80);
        let hi = scale(color, 1.12);
        // Four-vertex tapered blade keeps denser tufts affordable.
        let a = v(root, lo).with_wind(point.wind, 0.0);
        let b = v(add(mid, scale(across, w)), color).with_wind(point.wind, point.compliance * 0.38);
        let c = v(tip, hi).with_wind(point.wind, point.compliance);
        let d = v(sub(mid, scale(across, w)), color).with_wind(point.wind, point.compliance * 0.38);
        mesh.push_double_quad([a, b, c, d]);
    }
}

/// Arching pinnate fronds, visually distinct from edible tuber rosettes.
fn fern(mesh: &mut SurfaceMesh, point: &GroundPoint, rng: &mut Scatter) {
    let angle = rng.range(0.0, TAU);
    let root = add(point.position, [0.0, -0.02, 0.0]);
    for i in 0..4 {
        let a = angle + i as f32 * 2.399_963;
        let direction = [a.cos(), 0.0, a.sin()];
        let across = [-a.sin(), 0.0, a.cos()];
        let size = rng.range(0.28, 0.46);
        let axis = |t: f32| {
            add(
                root,
                add(
                    scale(direction, size * t),
                    [0.0, size * (1.32 * t - 0.90 * t * t), 0.0],
                ),
            )
        };
        let color = scale([0.055, 0.21, 0.085], rng.range(0.80, 1.12));
        let v = |p, k| {
            let reach = sub(p, root).iter().map(|v| v * v).sum::<f32>().sqrt();
            color_vertex(p, [0.0, 1.0, 0.0], scale(color, k), point.light).with_wind(
                point.wind,
                ((reach - 0.02) / size).clamp(0.0, 1.0) * point.compliance * 0.70,
            )
        };
        // The thin central strip joins the leaflets and holds the arched silhouette.
        let w = scale(across, size * 0.018);
        let start = axis(0.0);
        let first = axis(0.22);
        mesh.push_double_quad([
            v(sub(start, w), 0.65),
            v(add(start, w), 0.65),
            v(add(first, w), 0.84),
            v(sub(first, w), 0.84),
        ]);
        for j in 0..3 {
            let t = 0.22 + j as f32 * 0.23;
            let base = axis(t);
            let end = axis(t + 0.24);
            mesh.push_double_quad([
                v(sub(base, w), 0.84),
                v(add(base, w), 0.84),
                v(add(end, w), 1.0),
                v(sub(end, w), 1.0),
            ]);
            for side in [-1.0, 1.0] {
                let reach = size * (0.31 - t * 0.22);
                let shoulder = add(axis(t + 0.10), scale(across, reach * side * 0.55));
                let tip = add(axis(t + 0.19), scale(across, reach * side));
                let keel = add(shoulder, [0.0, size * 0.025, 0.0]);
                mesh.push_double_quad([
                    v(base, 0.73),
                    v(add(shoulder, scale(direction, -size * 0.045)), 0.92),
                    v(tip, 1.15),
                    v(add(keel, scale(direction, size * 0.055)), 1.0),
                ]);
            }
        }
    }
}

/// Small dry leaves lie on the sampled terrain tangent, not a horizontal
/// billboard. Their ochre tones distinguish litter from edible plants.
fn litter(mesh: &mut SurfaceMesh, point: &GroundPoint, rng: &mut Scatter) {
    let a = rng.range(0.0, TAU);
    let horizontal = [a.cos(), 0.0, a.sin()];
    let tangent = unit(cross(point.normal, horizontal));
    let across = unit(cross(tangent, point.normal));
    let root = add(point.position, scale(point.normal, 0.018));
    for i in 0..3 {
        let center = add(
            root,
            add(
                scale(tangent, rng.range(-0.07, 0.07)),
                scale(across, rng.range(-0.07, 0.07)),
            ),
        );
        let angle = a + i as f32 * 2.399_963;
        let x = add(scale(tangent, angle.cos()), scale(across, angle.sin()));
        let y = cross(point.normal, x);
        let length = rng.range(0.038, 0.075);
        let pigment = rng.range(0.13, 0.24);
        let color = [pigment, pigment * 0.58, pigment * 0.26];
        let v = |p, k| color_vertex(p, point.normal, scale(color, k), point.light);
        mesh.push_double_quad([
            v(sub(center, scale(x, length)), 0.75),
            v(add(center, scale(y, length * 0.45)), 1.0),
            v(add(center, scale(x, length)), 1.10),
            v(sub(center, scale(y, length * 0.45)), 0.90),
        ]);
    }
}

/// Low broadleaf rosettes break up the grass silhouette in damp patches.
fn rosette(mesh: &mut SurfaceMesh, point: &GroundPoint, rng: &mut Scatter) {
    let root = add(point.position, [0.0, -0.015, 0.0]);
    let angle = rng.range(0.0, TAU);
    for i in 0..5 {
        let a = angle + i as f32 * 2.399_963;
        let direction = [a.cos(), 0.0, a.sin()];
        let across = [-a.sin(), 0.0, a.cos()];
        let length = rng.range(0.14, 0.27);
        let mid = add(
            root,
            add(scale(direction, length * 0.53), [0.0, length * 0.60, 0.0]),
        );
        let tip = add(
            root,
            add(scale(direction, length), [0.0, length * 0.38, 0.0]),
        );
        let width = length * rng.range(0.20, 0.34);
        let color = scale([0.058, 0.16, 0.032], rng.range(0.80, 1.20));
        let n = unit(add(scale(direction, 0.15), [0.0, 1.0, 0.0]));
        let v = |p, c| color_vertex(p, n, c, point.light);
        mesh.push_double_quad([
            v(root, scale(color, 0.52)).with_wind(point.wind, 0.0),
            v(add(mid, scale(across, width)), color).with_wind(point.wind, point.compliance * 0.30),
            v(tip, scale(color, 1.15)).with_wind(point.wind, point.compliance * 0.60),
            v(sub(mid, scale(across, width)), color).with_wind(point.wind, point.compliance * 0.30),
        ]);
    }
}

/// Low angular cobble, with a broad upper face and fractured shoulders.
/// The irregular rings avoid the pointed pyramids of the previous scatter.
fn pebble(mesh: &mut SurfaceMesh, point: &GroundPoint, rng: &mut Scatter) {
    let radius = rng.range(0.065, 0.19);
    let height = radius * rng.range(0.35, 0.69);
    let angle = rng.range(0.0, TAU);
    let center = add(point.position, [0.0, -0.045, 0.0]);
    let stretch = rng.range(0.62, 1.0);
    let ring: [Point; 6] = std::array::from_fn(|i| {
        let a = angle + i as f32 * TAU / 6.0 + rng.range(-0.13, 0.13);
        let r = radius * rng.range(0.74, 1.17);
        [a.cos() * r, 0.0, a.sin() * r * stretch]
    });
    let upper: [Point; 6] = ring.map(|p| {
        add(
            add(center, scale(p, rng.range(0.45, 0.77))),
            [
                radius * 0.12,
                height * rng.range(0.82, 1.15),
                -radius * 0.08,
            ],
        )
    });
    let lower = ring.map(|p| add(center, p));
    let cap = add(center, [radius * 0.12, height, -radius * 0.08]);
    let pigment = rng.range(0.14, 0.30);
    let color = [pigment, pigment * 0.96, pigment * 0.86];
    for i in 0..6 {
        let j = (i + 1) % 6;
        let p = [lower[j], lower[i], upper[i], upper[j]];
        let normal = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        let facet = scale(color, rng.range(0.82, 1.14));
        mesh.push_quad(
            p.map(|p| color_vertex(p, normal, facet, point.light)),
            false,
        );
        let p = [upper[j], upper[i], cap];
        let normal = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
        mesh.push_triangle(p.map(|p| color_vertex(p, normal, color, point.light)));
    }
}
