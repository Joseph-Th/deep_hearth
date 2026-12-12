//! Derived, ground-anchored representations of finite wild foods.
//! No marker is invented by the renderer: surface custody determines presence.

use std::collections::BTreeMap;
use std::f32::consts::TAU;

use crate::content::{
    MATERIAL_BERRIES, MATERIAL_EDIBLE_FUNGI, MATERIAL_GRAIN, MATERIAL_LEGUMES, MATERIAL_WILD_NUTS,
    MATERIAL_WILD_TUBERS,
};
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;
use crate::surface::{SurfaceResourceKind, SurfaceResourceLifecycle, SurfaceResourceRecord};
use crate::world::ChunkCoord;

use super::vertex::{SectionMesh, SurfaceMesh, SurfaceVertex};
use super::wind::Wind;

type Point = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plant {
    Shrub { fruit: Option<Point>, nut: bool },
    Tuber { ripe: bool },
    Fungi { ripe: bool },
    Grain { ripe: bool },
    Legume { ripe: bool },
}

fn appearance(resource: &SurfaceResourceRecord) -> Option<Plant> {
    if resource.kind() != SurfaceResourceKind::Opportunity {
        return None;
    }
    let available = resource.lifecycle() == SurfaceResourceLifecycle::Available;
    let living = resource.rooted_biomass_occupies_site();
    match resource.commodity().material() {
        MATERIAL_BERRIES if living => Some(Plant::Shrub {
            fruit: available.then_some([0.48, 0.035, 0.065]),
            nut: false,
        }),
        MATERIAL_WILD_NUTS if living => Some(Plant::Shrub {
            fruit: available.then_some([0.37, 0.20, 0.055]),
            nut: true,
        }),
        MATERIAL_WILD_TUBERS if living || available => Some(Plant::Tuber { ripe: available }),
        MATERIAL_EDIBLE_FUNGI if living || available => Some(Plant::Fungi { ripe: available }),
        MATERIAL_GRAIN if available || living => Some(Plant::Grain { ripe: available }),
        MATERIAL_LEGUMES if available || living => Some(Plant::Legume { ripe: available }),
        _ => None,
    }
}

/// Visible living or available food sites, shared by forage and cosmetic
/// cover so decoration never obscures the very plant the player needs to see.
#[derive(Debug, PartialEq)]
pub(super) struct ForageSites(BTreeMap<[i128; 3], Plant>);

impl ForageSites {
    pub(super) fn contains(&self, cell: &[i128; 3]) -> bool {
        self.0.contains_key(cell)
    }
}

pub(super) fn sites(state: &AppState, chunk: ChunkCoord) -> ForageSites {
    ForageSites(
        state
            .surface()
            .available_resources_in_chunk(chunk)
            .chain(state.surface().perennial_resources_in_chunk(chunk))
            .filter_map(|resource| {
                let p = resource.position();
                appearance(resource).map(|plant| {
                    (
                        [i128::from(p.x()), i128::from(p.y()), i128::from(p.z())],
                        plant,
                    )
                })
            })
            .collect(),
    )
}

pub(super) fn mesh_forage(
    terrain: &SectionMesh,
    sites: &ForageSites,
    origin: VoxelCoord,
    wind: Wind,
) -> SurfaceMesh {
    let mut mesh = SurfaceMesh::default();
    if sites.0.is_empty() {
        return mesh;
    }
    for (cell, _, face) in super::ground::upward_patches(terrain, origin) {
        if let Some(&plant) = sites.0.get(&cell) {
            let center = face[8];
            let root = center.position();
            let light = center.light()[0];
            let angle = (cell[0]
                .wrapping_mul(73)
                .wrapping_add(cell[2].wrapping_mul(151))
                .rem_euclid(360) as f32)
                .to_radians();
            emit_plant(&mut mesh, plant, root, light, angle, face, wind);
        }
    }
    mesh
}

fn offset(p: Point, x: f32, y: f32, z: f32) -> Point {
    [p[0] + x, p[1] + y, p[2] + z]
}

fn shade(color: Point, factor: f32) -> Point {
    color.map(|c| c * factor)
}

fn leaf(
    mesh: &mut SurfaceMesh,
    root: Point,
    angle: f32,
    reach: f32,
    rise: f32,
    width: f32,
    color: Point,
    light: f32,
    wind: Wind,
) {
    let (s, c) = angle.sin_cos();
    let tip = offset(root, c * reach, rise, s * reach);
    let at = |t: f32, lateral: f32, crease: f32| {
        offset(
            root,
            c * reach * t - s * lateral,
            rise * t + crease,
            s * reach * t + c * lateral,
        )
    };
    let n = [-c * 0.3, 0.95, -s * 0.3];
    let v = |p: Point, k| {
        let t = ((p[0] - root[0]) * c + (p[2] - root[2]) * s) / reach;
        SurfaceVertex::colored(p, n, shade(color, k), light)
            .with_wind(wind, t.clamp(0.0, 1.0) * 0.55)
    };
    let base = v(root, 0.70);
    let near_l = v(at(0.27, width * 0.65, 0.0), 1.0);
    let far_l = v(at(0.67, width, 0.015), 1.05);
    let ridge = v(at(0.53, 0.0, 0.045), 1.22);
    let far_r = v(at(0.67, -width, 0.015), 0.82);
    let near_r = v(at(0.27, -width * 0.65, 0.0), 0.80);
    mesh.push_double_quad([base, near_l, far_l, ridge]);
    mesh.push_double_quad([ridge, far_l, v(tip, 1.08), far_r]);
    mesh.push_double_quad([base, ridge, far_r, near_r]);
}

/// A tapered hexagonal stem. The short wood and mushroom stems share this solid shape.
fn stem(
    mesh: &mut SurfaceMesh,
    base: Point,
    tip: Point,
    r0: f32,
    r1: f32,
    color: Point,
    light: f32,
) {
    let ring = |center, radius, i| {
        let a = i as f32 * TAU / 6.0;
        offset(center, radius * a.cos(), 0.0, radius * a.sin())
    };
    for i in 0..6 {
        let j = (i + 1) % 6;
        let a = (i as f32 + 0.5) * TAU / 6.0;
        let n = [a.cos(), 0.0, a.sin()];
        let v = |p| SurfaceVertex::colored(p, n, color, light);
        mesh.push_quad(
            [
                v(ring(base, r0, i)),
                v(ring(tip, r1, i)),
                v(ring(tip, r1, j)),
                v(ring(base, r0, j)),
            ],
            false,
        );
    }
}

/// A shallow domed cap with an ivory underside and a broad upper shoulder.
fn mushroom(mesh: &mut SurfaceMesh, base: Point, radius: f32, light: f32) {
    let cap = offset(base, 0.0, radius * 1.15, 0.0);
    let stem_color = [0.66, 0.55, 0.35];
    stem(
        mesh,
        offset(base, 0.0, -0.025, 0.0),
        cap,
        radius * 0.22,
        radius * 0.17,
        stem_color,
        light,
    );
    let ring = |i: usize, r: f32, y: f32| {
        let a = i as f32 * TAU / 8.0;
        offset(cap, r * a.cos(), y, r * a.sin())
    };
    for i in 0..8 {
        let j = (i + 1) % 8;
        let a = (i as f32 + 0.5) * TAU / 8.0;
        let n = [a.cos() * 0.58, 0.82, a.sin() * 0.58];
        let v = |p| SurfaceVertex::colored(p, n, [0.42, 0.24, 0.105], light);
        let upper = |p| SurfaceVertex::colored(p, [0.0, 1.0, 0.0], [0.49, 0.31, 0.15], light);
        let underside = |p| SurfaceVertex::colored(p, [0.0, -1.0, 0.0], stem_color, light);
        let a0 = ring(i, radius, 0.0);
        let b0 = ring(j, radius, 0.0);
        let a1 = ring(i, radius * 0.65, radius * 0.32);
        let b1 = ring(j, radius * 0.65, radius * 0.32);
        mesh.push_quad([v(b0), v(a0), v(a1), v(b1)], false);
        mesh.push_triangle([
            upper(b1),
            upper(a1),
            upper(offset(cap, 0.0, radius * 0.39, 0.0)),
        ]);
        mesh.push_triangle([underside(a0), underside(b0), underside(cap)]);
    }
}

/// A faceted rounded mass with a broad ring for berries and nuts.
fn lobe(
    mesh: &mut SurfaceMesh,
    center: Point,
    radius: f32,
    top: f32,
    bottom: f32,
    color: Point,
    light: f32,
) {
    let ring: [Point; 6] = std::array::from_fn(|i| {
        let a = i as f32 * TAU / 6.0;
        offset(center, radius * a.cos(), 0.0, radius * a.sin())
    });
    let upper = offset(center, 0.0, top, 0.0);
    let lower = offset(center, 0.0, -bottom, 0.0);
    for i in 0..6 {
        let j = (i + 1) % 6;
        let a = (i as f32 + 0.5) * TAU / 6.0;
        let n = [a.cos() * 0.65, 0.76, a.sin() * 0.65];
        let low_n = [a.cos() * 0.65, -0.76, a.sin() * 0.65];
        let v = |p| SurfaceVertex::colored(p, n, color, light);
        let low = |p| SurfaceVertex::colored(p, low_n, shade(color, 0.62), light);
        mesh.push_triangle([v(ring[j]), v(ring[i]), v(upper)]);
        mesh.push_triangle([low(ring[i]), low(ring[j]), low(lower)]);
    }
}

fn emit_plant(
    mesh: &mut SurfaceMesh,
    plant: Plant,
    root: Point,
    light: f32,
    angle: f32,
    face: &[SurfaceVertex],
    wind: Wind,
) {
    match plant {
        Plant::Shrub { fruit, nut } => shrub(mesh, root, light, angle, fruit, nut, wind),
        Plant::Tuber { ripe } => {
            let scale = if ripe { 1.0 } else { 0.45 };
            stem(
                mesh,
                root,
                offset(root, 0.0, 0.14 * scale, 0.0),
                0.025,
                0.015,
                [0.25, 0.095, 0.075],
                light,
            );
            for i in 0..if ripe { 7 } else { 3 } {
                let a = angle + i as f32 * 2.399_963;
                let crown = offset(root, 0.0, (0.075 + (i % 3) as f32 * 0.025) * scale, 0.0);
                leaf(
                    mesh,
                    crown,
                    a,
                    (0.33 + (i % 3) as f32 * 0.035) * scale,
                    (0.09 + (i % 2) as f32 * 0.04) * scale,
                    0.11 * scale,
                    [0.15, 0.31, 0.075],
                    light,
                    wind,
                );
            }
        }
        Plant::Grain { ripe } => staple_patch(mesh, root, light, angle, false, ripe, wind),
        Plant::Legume { ripe } => staple_patch(mesh, root, light, angle, true, ripe, wind),
        Plant::Fungi { ripe } => {
            if !ripe {
                mycelium(mesh, root, light, face);
                return;
            }
            for (i, size) in [0.15, 0.11, 0.08].into_iter().enumerate() {
                // Each stem stands on a triangle between the patch center and edge.
                let edge = face[4 + i].position();
                let base = std::array::from_fn(|axis| root[axis] * 0.62 + edge[axis] * 0.38);
                mushroom(mesh, base, size, light);
            }
        }
    }
}

/// Surface traces of the remaining live colony, distinct from edible caps.
fn mycelium(mesh: &mut SurfaceMesh, root: Point, light: f32, face: &[SurfaceVertex]) {
    for i in 0..8 {
        let edge = face[i].position();
        let dx = edge[0] - root[0];
        let dz = edge[2] - root[2];
        let v = |t: f32, side: f32| {
            let mut p = std::array::from_fn(|axis| root[axis] * (1.0 - t) + edge[axis] * t);
            p[0] -= dz * side;
            p[1] += 0.012;
            p[2] += dx * side;
            SurfaceVertex::colored(p, [0.0, 1.0, 0.0], [0.70, 0.64, 0.48], light)
        };
        mesh.push_double_quad([
            v(0.05, -0.035),
            v(0.05, 0.035),
            v(0.60, 0.012),
            v(0.60, -0.012),
        ]);
    }
}

/// Distinct seed-bearing silhouettes: tall narrow golden ears and
/// lower branching green stems with elongated brown pods.
fn staple_patch(
    mesh: &mut SurfaceMesh,
    root: Point,
    light: f32,
    angle: f32,
    legume: bool,
    ripe: bool,
    wind: Wind,
) {
    for i in 0..7 {
        let a = angle + i as f32 * 2.399_963;
        let (s, c) = a.sin_cos();
        let base = offset(root, c * 0.13, 0.0, s * 0.13);
        let height = if legume {
            0.28 + (i % 3) as f32 * 0.07
        } else {
            0.48 + (i % 4) as f32 * 0.07
        } * if ripe { 1.0 } else { 0.3 };
        let tip = offset(base, c * 0.07, height, s * 0.07);
        let stem_color = if legume {
            [0.20, 0.34, 0.09]
        } else {
            [0.48, 0.39, 0.15]
        };
        stem(mesh, base, tip, 0.012, 0.006, stem_color, light);
        for side in [-1.0, 1.0] {
            leaf(
                mesh,
                offset(base, 0.0, height * 0.35, 0.0),
                a + side * 1.2,
                0.18,
                0.12,
                if legume { 0.052 } else { 0.018 },
                stem_color,
                light,
                wind,
            );
        }
        if !ripe {
            continue;
        }
        if legume {
            legume_pods(mesh, tip, a, light);
        } else {
            grain_ear(mesh, tip, a, light);
        }
    }
}

fn legume_pods(mesh: &mut SurfaceMesh, tip: Point, angle: f32, light: f32) {
    let (s, c) = angle.sin_cos();
    for j in 0..2 {
        let p = offset(
            tip,
            c * (j as f32 - 0.5) * 0.12,
            -0.04,
            s * (j as f32 - 0.5) * 0.12,
        );
        lobe(mesh, p, 0.024, 0.032, 0.085, [0.31, 0.17, 0.055], light);
    }
}

fn grain_ear(mesh: &mut SurfaceMesh, tip: Point, angle: f32, light: f32) {
    let (s, c) = angle.sin_cos();
    for j in 0..4 {
        let side = if j % 2 == 0 { -1.0 } else { 1.0 };
        let p = offset(tip, -s * side * 0.021, j as f32 * 0.028, c * side * 0.021);
        lobe(mesh, p, 0.023, 0.04, 0.024, [0.78, 0.57, 0.19], light);
    }
}

fn shrub(
    mesh: &mut SurfaceMesh,
    root: Point,
    light: f32,
    angle: f32,
    fruit: Option<Point>,
    nut: bool,
    wind: Wind,
) {
    let color = if nut {
        [0.19, 0.29, 0.075]
    } else {
        [0.07, 0.25, 0.11]
    };
    for i in 0..7 {
        let a = angle + i as f32 * 2.399_963;
        let (s, c) = a.sin_cos();
        let h = 0.26 + (i % 4) as f32 * 0.085;
        let reach = 0.12 + (i % 3) as f32 * 0.045;
        let branch = offset(root, c * reach, h, s * reach);
        stem(
            mesh,
            offset(root, 0.0, -0.04, 0.0),
            branch,
            0.024,
            0.012,
            [0.20, 0.13, 0.06],
            light,
        );
        for j in 0..3 {
            let side = (j as f32 - 1.0) * 0.88;
            leaf(
                mesh,
                branch,
                a + side,
                0.21 + (j % 2) as f32 * 0.055,
                0.08 + (j % 2) as f32 * 0.07,
                if nut { 0.08 } else { 0.075 },
                color,
                light,
                wind,
            );
        }
        if let Some(pigment) = fruit {
            let r = if nut { 0.048 } else { 0.043 };
            let p = offset(branch, c * 0.14, 0.10 + (i % 2) as f32 * 0.04, s * 0.14);
            lobe(mesh, p, r, r * 1.2, r, pigment, light);
            if !nut {
                lobe(
                    mesh,
                    offset(p, -s * r * 1.5, -r * 0.7, c * r * 1.5),
                    r * 0.86,
                    r,
                    r * 0.85,
                    pigment,
                    light,
                );
            }
        }
    }
}
