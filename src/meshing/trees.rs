//! Deterministic living-tree presentation: tapered wood and open, species-shaped leaf sprays.
//! Collision, growth and canopy shade remain owned by the authoritative world.

use std::f32::consts::TAU;

use crate::core::time::{Season, SimulationTick};
use crate::spatial::{CubeFace, VoxelCoord};
use crate::world::{ChunkCoord, TreeRecord, TreeSpecies, WorldState};

use super::SectionMesher;
use super::vertex::{SectionMesh, SurfaceVertex};
use super::wind::Wind;

type Point = [f32; 3];
const HALF_CHUNK: i64 = 8;
const GOLDEN_ANGLE: f32 = 2.399_963_1;

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn scale(a: Point, k: f32) -> Point {
    a.map(|v| v * k)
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
        1.0 / a.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.0001),
    )
}
fn mix(a: Point, b: Point, t: f32) -> Point {
    add(scale(a, 1.0 - t), scale(b, t))
}
fn axes(direction: Point) -> (Point, Point) {
    let reference = if direction[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(reference, direction));
    (u, cross(direction, u))
}

fn mix64(mut value: u64) -> u64 {
    value ^= value >> 30;
    value = value.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}

/// Local random stream; independent of traversal order and render origin.
struct Variation(u64);
impl Variation {
    fn next(&mut self) -> f32 {
        self.0 = mix64(self.0.wrapping_add(0x9e37_79b9_7f4a_7c15));
        (self.0 >> 40) as f32 / 16_777_216.0
    }
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

struct TreeForm {
    species: TreeSpecies,
    height: f32,
    spread: f32,
    girth: f32,
    tint: Point,
    seed: u64,
    bark: Point,
    crown_bias: Point,
}

impl TreeForm {
    fn new(tree: TreeRecord, at: SimulationTick, season: Season) -> Self {
        let origin = tree.origin_root();
        let seed =
            mix64((origin.x() as u64).wrapping_mul(0xd1b5_4a32_d192_ed03) ^ (origin.z() as u64));
        let species = tree.species();
        let radius = f32::from(tree.canopy_radius_voxels(at));
        let (height, spread, girth, tint, bark) = match species {
            TreeSpecies::Alder => (1.12, 0.92, 0.93, [0.72, 0.94, 0.73], [0.91, 0.87, 0.82]),
            TreeSpecies::Willow => (0.96, 1.38, 0.87, [0.96, 1.02, 0.71], [0.90, 0.84, 0.72]),
            TreeSpecies::Oak => (1.02, 1.32, 1.48, [0.68, 0.82, 0.58], [0.89, 0.78, 0.63]),
            TreeSpecies::Birch => (1.50, 0.63, 0.65, [1.02, 1.08, 0.66], [1.0, 1.0, 1.0]),
            TreeSpecies::Pinyon => (0.91, 1.20, 1.12, [0.50, 0.77, 0.77], [0.95, 0.79, 0.62]),
            TreeSpecies::Juniper => (1.18, 0.69, 0.87, [0.50, 0.70, 0.85], [1.03, 0.84, 0.69]),
            TreeSpecies::Pioneer => (1.0, 0.88, 0.75, [0.93, 0.98, 0.76], [0.92, 0.85, 0.76]),
        };
        let mut rng = Variation(seed);
        let fall = rng.range(0.0, 1.0);
        let tint = if season == Season::Autumn && !species.evergreen() {
            [1.20 + fall * 0.25, 0.49 + fall * 0.39, 0.29 + fall * 0.13]
        } else {
            tint
        };
        let crown_bias = [
            rng.range(0.82, 1.18),
            rng.range(0.87, 1.15),
            rng.range(0.82, 1.18),
        ];
        Self {
            species,
            crown_bias,
            height: (2.4 + radius * 1.15) * height * rng.range(0.88, 1.14),
            spread: (0.65 + radius * 0.83) * spread * rng.range(0.9, 1.12),
            girth: (0.085 + radius * 0.077) * girth,
            tint: scale(tint, rng.range(0.86, 1.08)),
            seed,
            bark,
        }
    }
}

struct TreeMesh<'a> {
    mesh: &'a mut SectionMesh,
    bark_key: u32,
    foliage_key: u32,
    form: TreeForm,
    rng: Variation,
    leaves: Variation,
    base: Point,
    leafed: bool,
    wind: Wind,
}

impl TreeMesh<'_> {
    fn grow(&mut self) {
        let form = &self.form;
        let height = form.height;
        let spread = form.spread;
        let girth = form.girth;
        let angle = self.rng.range(0.0, TAU);
        let lean = [
            angle.cos() * spread * 0.19,
            0.0,
            angle.sin() * spread * 0.19,
        ];
        let base = add(self.base, [0.0, -0.34, 0.0]);
        let middle = add(add(self.base, scale(lean, 0.34)), [0.0, height * 0.47, 0.0]);
        let top = add(add(self.base, lean), [0.0, height, 0.0]);
        self.wood(base, middle, girth * 1.25, girth * 0.70);
        self.wood(middle, top, girth * 0.70, girth * 0.11);
        // Buttresses ground the bole without adding collidable root geometry.
        for i in 0..4 {
            let a = angle + i as f32 * TAU / 4.0 + self.rng.range(-0.32, 0.32);
            let foot = add(
                self.base,
                [a.cos() * girth * 2.6, -0.19, a.sin() * girth * 2.6],
            );
            self.wood(
                add(self.base, [0.0, girth * 1.6, 0.0]),
                foot,
                girth * 0.55,
                girth * 0.12,
            );
        }
        let evergreen = self.form.species.evergreen();
        let branches = (5.0 + spread * 2.7) as usize;
        for i in 0..branches {
            let t = (i as f32 + self.rng.range(0.15, 0.85)) / branches as f32;
            let a = angle + i as f32 * GOLDEN_ANGLE + self.rng.range(-0.28, 0.28);
            // Crown height and branch spacing distinguish species at a distance.
            let y = match self.form.species {
                TreeSpecies::Juniper => 0.22 + t * 0.71,
                TreeSpecies::Pinyon => 0.44 + t * 0.43,
                TreeSpecies::Birch => 0.47 + t * 0.47,
                TreeSpecies::Willow => 0.35 + t * 0.47,
                _ => 0.40 + t * 0.44,
            };
            let start = if y < 0.47 {
                mix(base, middle, y / 0.47)
            } else {
                mix(middle, top, (y - 0.47) / 0.53)
            };
            self.grow_branch(t, a, start);
        }
        if self.leafed {
            self.spray(top, 0.45 + spread * 0.20, evergreen);
        }
    }

    fn grow_branch(&mut self, t: f32, a: f32, start: Point) {
        let evergreen = self.form.species.evergreen();
        let spread = self.form.spread;
        let height = self.form.height;
        let girth = self.form.girth;
        let dome =
            |center: f32, width: f32| (1.0 - ((t - center) / width).powi(2)).max(0.10).sqrt();
        let profile = match self.form.species {
            TreeSpecies::Juniper => 1.0 - t * 0.84,
            TreeSpecies::Pinyon => dome(0.52, 0.64),
            TreeSpecies::Birch => dome(0.38, 0.64),
            TreeSpecies::Willow => dome(0.34, 0.72),
            _ => dome(0.48, 0.68),
        };
        let reach = spread * profile * self.rng.range(0.72, 1.08);
        let lift = match self.form.species {
            TreeSpecies::Willow => -0.23,
            TreeSpecies::Juniper => 0.34,
            TreeSpecies::Pinyon => 0.10,
            TreeSpecies::Birch => 0.62,
            _ => 0.28,
        };
        let end = add(
            start,
            [
                a.cos() * reach,
                reach * lift + height * 0.065,
                a.sin() * reach,
            ],
        );
        let bend = add(mix(start, end, 0.55), [0.0, reach * 0.12, 0.0]);
        let thickness = girth * (0.40 - t * 0.22);
        self.wood(start, bend, thickness, thickness * 0.58);
        self.wood(bend, end, thickness * 0.58, thickness * 0.10);
        for j in 0..2 {
            let u = 0.40 + j as f32 * 0.48;
            let fork = mix(bend, end, u);
            let side = if j % 2 == 0 { 1.0 } else { -1.0 };
            let twig_angle = a + side * self.rng.range(0.55, 1.20);
            let twig_length = reach * self.rng.range(0.22, 0.42);
            let twig = add(
                fork,
                [
                    twig_angle.cos() * twig_length,
                    twig_length * self.rng.range(0.10, 0.55),
                    twig_angle.sin() * twig_length,
                ],
            );
            self.wood(fork, twig, thickness * 0.30, thickness * 0.055);
            if self.leafed {
                let size = (0.48 + spread * 0.25) * self.leaves.range(0.88, 1.14);
                self.spray(twig, size, evergreen);
            }
        }
        if self.leafed {
            let size = (0.54 + spread * 0.32) * self.leaves.range(0.90, 1.12);
            self.spray(end, size, evergreen);
        }
    }

    fn wood(&mut self, a: Point, b: Point, r0: f32, r1: f32) {
        let direction = unit(sub(b, a));
        let (u, v) = axes(direction);
        let key = self.bark_key;
        let tint = self.form.bark;
        let length = sub(b, a).iter().map(|x| x * x).sum::<f32>().sqrt();
        let ring = |i: usize| {
            let theta = i as f32 * TAU / 7.0;
            add(scale(u, theta.cos()), scale(v, theta.sin()))
        };
        for i in 0..7 {
            let n = ring(i);
            let m = ring(i + 1);
            let uv0 = i as f32 / 7.0;
            let uv1 = (i + 1) as f32 / 7.0;
            let points = [
                add(a, scale(n, r0)),
                add(a, scale(m, r0)),
                add(b, scale(m, r1)),
                add(b, scale(n, r1)),
            ];
            let normals = [unit(add(n, m)); 4];
            let uv = [
                [uv0, 0.0],
                [uv1, 0.0],
                [uv1, length * 1.25],
                [uv0, length * 1.25],
            ];
            let corners =
                std::array::from_fn(|j| vertex(points[j], uv[j], normals[j], key, tint, 0.95));
            self.mesh.pass_mut(false).push_quad(corners, false);
        }
    }

    /// Overlapping broad sprays create readable crown masses without enclosing
    /// the canopy in a planar shell or axis-aligned leaf cube.
    fn spray(&mut self, center: Point, size: f32, evergreen: bool) {
        let trailing = self.form.species == TreeSpecies::Willow;
        let crown_shape = match self.form.species {
            TreeSpecies::Willow => [1.0, 1.28, 1.0],
            TreeSpecies::Juniper => [0.80, 1.42, 0.80],
            TreeSpecies::Pinyon => [1.20, 0.70, 1.20],
            TreeSpecies::Birch => [0.82, 1.20, 0.82],
            _ => [1.0, 0.90, 1.0],
        };
        let angle = self.leaves.range(0.0, TAU);
        // Varied offsets and smaller sprays create a crown with readable lobes
        // rather than a stack of identical leaf cards.
        for i in 0..10 {
            // Stratify orientations around the lobe rather than leaving random
            // gaps in the crown silhouette. Keep the top and lower faces distinct.
            let a = angle + i as f32 * GOLDEN_ANGLE;
            let h = 1.0 - (i as f32 + 0.5) * 0.20;
            let r = (1.0 - h * h).sqrt();
            let radial = [a.cos() * r, h, a.sin() * r];
            let offset = std::array::from_fn(|axis| {
                radial[axis] * crown_shape[axis] * self.form.crown_bias[axis]
            });
            let mut pos = add(center, scale(offset, size * self.leaves.range(0.22, 0.70)));
            if trailing {
                pos[1] -= size * self.leaves.range(0.05, 0.48);
            }
            let normal = unit(add(radial, [0.0, 0.65, 0.0]));
            let (u, v) = axes(normal);
            let theta = self.leaves.range(0.0, TAU);
            let x = add(scale(u, theta.cos()), scale(v, theta.sin()));
            let y = cross(normal, x);
            let half_x = size * self.leaves.range(0.34, 0.53);
            let half_y = size
                * self.leaves.range(0.37, 0.56)
                * if trailing {
                    1.50
                } else if evergreen {
                    1.25
                } else {
                    1.0
                };
            let dx = scale(x, half_x);
            let dy = scale(y, half_y);
            let tint = scale(
                self.form.tint,
                (0.62 + 0.38 * (h + 1.0) * 0.5) * self.leaves.range(0.84, 1.10),
            );
            // Fold each spray gently down its midrib. Rounded crown normals
            // prevent each card from reading as a uniformly lit flat rectangle.
            let bend = scale(normal, size * 0.14);
            let crown_normal = unit(add(radial, [0.0, 0.38, 0.0]));
            let make = |p: Point, uv: [f32; 2], side: f32| {
                let n = unit(add(crown_normal, scale(x, side * 0.22)));
                vertex(
                    p,
                    uv,
                    n,
                    self.foliage_key,
                    tint,
                    0.68 + 0.26 * (h + 1.0) * 0.5,
                )
                .with_wind(self.wind, 1.0)
            };
            let a = make(sub(sub(pos, dx), dy), [0.0, 0.0], -1.0);
            let b = make(add(sub(pos, dy), bend), [0.5, 0.0], 0.0);
            let c = make(add(add(pos, dy), bend), [0.5, 1.0], 0.0);
            let d = make(add(sub(pos, dx), dy), [0.0, 1.0], -1.0);
            let e = make(add(sub(pos, dy), dx), [1.0, 0.0], 1.0);
            let f = make(add(add(pos, dx), dy), [1.0, 1.0], 1.0);
            self.mesh
                .pass_mut(true)
                .push_folded_quad([a, b, e, f, c, d]);
        }
    }
}

fn vertex(
    position: Point,
    uv: [f32; 2],
    normal: Point,
    key: u32,
    tint: Point,
    ao: f32,
) -> SurfaceVertex {
    SurfaceVertex::new(
        position,
        uv,
        [1.0, 0.0],
        normal,
        ao,
        key,
        [tint[0], tint[1], tint[2], 1.0],
    )
}

pub(super) fn mesh_chunk_trees(
    mesher: &SectionMesher<'_>,
    world: &WorldState,
    chunk: ChunkCoord,
    at: SimulationTick,
    origin: VoxelCoord,
) -> SectionMesh {
    let mut mesh = SectionMesh::default();
    let (Some(trunk), Some(foliage), Some(min_x), Some(min_z)) = (
        mesher.trunk,
        mesher.foliage,
        chunk.world_min_x(),
        chunk.world_min_z(),
    ) else {
        return mesh;
    };
    let season = mesher.registries.core().calendar().date_at(at).season();
    let wind = Wind::for_chunk(mesher.registries, world, chunk, at);
    let center = VoxelCoord::new(min_x + HALF_CHUNK, 0, min_z + HALF_CHUNK);
    for tree in world
        .trees_near_horizontal(center, HALF_CHUNK)
        .filter(|tree| ChunkCoord::containing(tree.root()) == chunk)
    {
        let root = tree.root();
        // Opaque terrain hides buried wood in the depth pass; a buried root
        // must not remove an otherwise visible upper crown.
        let relative = |value: i64, origin: i64| (i128::from(value) - i128::from(origin)) as f32;
        let base = [
            relative(root.x(), origin.x()) + 0.5,
            relative(root.y(), origin.y()),
            relative(root.z(), origin.z()) + 0.5,
        ];
        let form = TreeForm::new(*tree, at, season);
        let leafed = form.species.evergreen() || season != Season::Winter;
        let rng = Variation(form.seed);
        let leaves = Variation(mix64(form.seed ^ 0x9e37_79b9_7f4a_7c15));
        TreeMesh {
            mesh: &mut mesh,
            bark_key: if form.species == TreeSpecies::Birch {
                mesher
                    .birch_bark
                    .unwrap_or_else(|| trunk.texture(CubeFace::East).gpu_key())
            } else {
                trunk.texture(CubeFace::East).gpu_key()
            },
            foliage_key: if form.species.evergreen() {
                mesher
                    .needles
                    .unwrap_or_else(|| foliage.texture(CubeFace::East).gpu_key())
            } else {
                foliage.texture(CubeFace::East).gpu_key()
            },
            form,
            rng,
            leaves,
            base,
            leafed,
            wind,
        }
        .grow();
    }
    mesh
}
