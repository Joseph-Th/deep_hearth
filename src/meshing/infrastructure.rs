//! Enclosures, energy accumulators and vessels rendered from their authored identities.

use super::machine_parts::{basin, cylinder, frame, wheel};
use super::model::{Model, P, Paint};
use super::motion::Motion;
use super::vertex::{SectionMesh, SurfaceVertex};
use crate::content::*;
use crate::energy::EnergyStoreDefinitionId;
use crate::inventory::StorageDefinitionId;
use crate::texture::{BakedTextureArray, TextureId};
use std::f32::consts::TAU;

pub(super) fn pigment(textures: &BakedTextureArray, id: TextureId) -> Paint {
    textures
        .get_descriptor(id)
        .map_or(Paint::color([0.42, 0.38, 0.32]), |d| {
            Paint::texture(d.gpu_key())
        })
}

fn finish(m: Model) -> SectionMesh {
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    mesh
}

const DARK: Paint = Paint::color([0.085, 0.057, 0.032]);

fn chest(
    m: &mut Model,
    id: StorageDefinitionId,
    wood: Paint,
    end: Paint,
    clay: Paint,
    stone: Paint,
) {
    let (x, z, h) = match id {
        STORAGE_ROUGH_TIMBER_FIELD_BOX => (0.32, 0.22, 0.27),
        STORAGE_BULK_TIMBER_PROVISIONS_CRATE
        | STORAGE_CLAY_DAUBED_TIMBER_PROVISIONS_BIN
        | STORAGE_CLAY_LINED_SPOIL_BAY => (0.61, 0.39, 0.50),
        STORAGE_STONE_AND_TIMBER_WINTER_CACHE => (0.60, 0.42, 0.63),
        STORAGE_WORKSITE_STAGING_BAY => (0.68, 0.46, 0.45),
        STORAGE_STONE_ORE_BIN => (0.47, 0.43, 0.72),
        STORAGE_INSULATED_TIMBER_PANTRY => (0.30, 0.28, 0.65),
        _ => (0.44, 0.30, 0.42),
    };
    let open = matches!(
        id,
        STORAGE_CLAY_LINED_SPOIL_BAY | STORAGE_WORKSITE_STAGING_BAY | STORAGE_STONE_ORE_BIN
    );
    let double = matches!(
        id,
        STORAGE_DOUBLE_WALL_TIMBER_PROVISIONS_CHEST
            | STORAGE_INSULATED_TIMBER_PANTRY
            | STORAGE_STONE_AND_TIMBER_WINTER_CACHE
    );
    let stone_base = matches!(
        id,
        STORAGE_STONE_AND_TIMBER_WINTER_CACHE
            | STORAGE_WORKSITE_STAGING_BAY
            | STORAGE_STONE_ORE_BIN
    );
    let side = match id {
        STORAGE_STONE_ORE_BIN => stone,
        STORAGE_CLAY_DAUBED_TIMBER_PROVISIONS_BIN | STORAGE_CLAY_LINED_SPOIL_BAY => clay,
        _ => wood,
    };
    m.box_part(
        [0.0, 0.035, 0.0],
        [x, 0.035, z],
        if stone_base { stone } else { wood },
    );
    let boards = if h > 0.5 { 5 } else { 3 };
    let step = (h - 0.07) / boards as f32;
    for i in 0..boards {
        let y = 0.07 + step * (i as f32 + 0.5);
        let shade = 0.88 + (i % 3) as f32 * 0.06;
        for s in [-1.0, 1.0] {
            m.box_part(
                [s * (x - 0.035), y, 0.0],
                [0.035, step * 0.495, z - 0.035],
                side.tint(shade),
            );
            m.box_part(
                [0.0, y, s * (z - 0.035)],
                [x, step * 0.495, 0.035],
                side.tint(shade),
            );
        }
    }
    for a in [-1.0, 1.0] {
        for b in [-1.0, 1.0] {
            m.box_part(
                [a * (x - 0.035), h * 0.5, b * (z - 0.035)],
                [0.045, h * 0.5, 0.045],
                end.tint(0.84),
            );
        }
        let band_y = h * 0.25;
        m.box_part(
            [0.0, band_y, a * (z + 0.006)],
            [x, 0.037, 0.023],
            wood.tint(0.74),
        );
        if double {
            m.box_part(
                [0.0, h * 0.71, a * (z + 0.006)],
                [x, 0.047, 0.026],
                end.tint(0.78),
            );
        }
        if stone_base {
            for i in -2..=2 {
                m.box_part(
                    [i as f32 * x * 0.37, 0.13, a * z],
                    [x * 0.176, 0.105, 0.052],
                    stone.tint(0.88 + (i + 2) as f32 * 0.045),
                );
            }
        }
    }
    if !open {
        chest_lid(m, x, z, h, wood, end);
    } else {
        let floor = if stone_base { stone } else { clay };
        m.box_part(
            [0.0, 0.08, 0.0],
            [x - 0.07, 0.04, z - 0.07],
            floor.tint(0.8),
        );
    }
}

fn chest_lid(m: &mut Model, x: f32, z: f32, h: f32, wood: Paint, end: Paint) {
    for i in 0..5 {
        let step = x * 0.4;
        m.box_part(
            [(i as f32 - 2.0) * step, h + 0.025, 0.0],
            [step * 0.498, 0.035, z + 0.035],
            wood.tint(0.94 + (i % 3) as f32 * 0.04),
        );
    }
    for s in [-0.55, 0.55] {
        m.box_part(
            [s * x, h + 0.071, 0.0],
            [0.045, 0.015, z + 0.03],
            end.tint(0.80),
        );
    }
    // A shaped wooden latch, not invented iron hardware.
    m.box_part([0.0, h - 0.035, -z - 0.025], [0.06, 0.077, 0.026], DARK);
    m.box_part([0.0, h - 0.035, -z - 0.052], [0.085, 0.022, 0.022], wood);
}

fn crock(m: &mut Model, body: Paint, band: Option<Paint>) {
    m.profile(
        [0.0, 0.0, 0.0],
        [0.0, 0.40, 0.0],
        &[
            (0.0, 0.15, 0.15),
            (0.12, 0.21, 0.21),
            (0.52, 0.26, 0.26),
            (0.78, 0.24, 0.24),
            (0.94, 0.18, 0.18),
            (1.0, 0.18, 0.18),
        ],
        12,
        body,
    );
    cylinder(m, [0.0, 0.38, 0.0], [0.0, 0.42, 0.0], 0.22, body.tint(0.80));
    m.profile(
        [0.0, 0.42, 0.0],
        [0.0, 0.49, 0.0],
        &[(0.0, 0.23, 0.23), (0.42, 0.22, 0.22), (1.0, 0.13, 0.13)],
        12,
        body,
    );
    m.oval([0.0, 0.51, 0.0], [0.064, 0.036, 0.064], body.tint(0.86));
    if let Some(copper) = band {
        for y in [0.19, 0.28] {
            cylinder(
                m,
                [0.0, y - 0.019, 0.0],
                [0.0, y + 0.019, 0.0],
                0.257,
                copper,
            );
        }
    }
}

fn rack(m: &mut Model, wood: Paint, end: Paint) {
    for x in [-0.64, 0.64] {
        for z in [-0.32, 0.32] {
            let h = if z < 0.0 { 0.98 } else { 0.80 };
            m.box_part([x, h * 0.5, z], [0.036, h * 0.5, 0.036], wood);
        }
        m.taper([x, 0.15, -0.32], [x, 0.78, 0.32], 0.028, 0.028, wood);
    }
    for i in 0..7 {
        let x = (i as f32 - 3.0) * 0.195;
        m.box_part([x, 0.14, 0.0], [0.085, 0.025, 0.35], wood);
        m.taper([x, 0.99, -0.43], [x, 0.81, 0.43], 0.035, 0.035, end);
    }
    for z in [-0.32, 0.32] {
        m.box_part([0.0, 0.10, z], [0.69, 0.045, 0.045], end);
    }
    for i in 0..5 {
        let z = -0.40 + i as f32 * 0.20;
        m.box_part(
            [0.0, 0.92 - z * 0.21, z],
            [0.72, 0.026, 0.103],
            wood.tint(0.85 + (i % 3) as f32 * 0.065),
        );
    }
}

pub(super) fn storage(
    textures: &BakedTextureArray,
    id: StorageDefinitionId,
    anchor: P,
    yaw: f32,
    light: f32,
) -> Option<SectionMesh> {
    let wood = pigment(textures, TEXTURE_WOOD_SIDE);
    let end = pigment(textures, TEXTURE_WOOD_END);
    let clay = pigment(textures, TEXTURE_CLAY_EARTH);
    let stone = pigment(textures, TEXTURE_STONE);
    let copper = pigment(textures, TEXTURE_COPPER_HAMMERED);
    let mut m = Model::new(anchor, yaw, [1.0; 3], light);
    match id {
        STORAGE_CARVED_STONE_PROVISIONS_CROCK => crock(&mut m, stone, None),
        STORAGE_COPPER_BANDED_STONE_PROVISIONS_CROCK => crock(&mut m, stone, Some(copper)),
        STORAGE_FIRED_CERAMIC_PROVISIONS_CROCK => crock(&mut m, clay.tint(0.78), None),
        STORAGE_REFRACTORY_COPPER_VESSEL => crock(&mut m, clay.tint(0.48), None),
        STORAGE_GRAPHITE_REFRACTORY_VESSEL => crock(&mut m, clay.tint(0.25), None),
        STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL => {
            m.box_part([0.0, 0.06, 0.0], [0.45, 0.06, 0.45], stone);
            basin(&mut m, [0.0, 0.12, 0.0], 0.42, 0.47, clay.tint(0.25), 16);
        }
        STORAGE_REFRACTORY_EXHAUST_RECEIVER => {
            // Closed vessel with a banded shell and a capped inlet, not an open crock.
            cylinder(
                &mut m,
                [0.0, 0.05, 0.0],
                [0.0, 0.58, 0.0],
                0.32,
                clay.tint(0.48),
            );
            for y in [0.12, 0.49] {
                cylinder(&mut m, [0.0, y, 0.0], [0.0, y + 0.04, 0.0], 0.33, copper);
            }
            cylinder(&mut m, [0.0, 0.58, 0.0], [0.0, 0.68, 0.0], 0.11, clay);
            cylinder(&mut m, [0.0, 0.68, 0.0], [0.0, 0.72, 0.0], 0.13, copper);
        }
        STORAGE_COOLED_EXHAUST_BANK => {
            // A lower, wider sealed bank with a separate capped manifold.
            cylinder(
                &mut m,
                [0.0, 0.05, 0.0],
                [0.0, 0.48, 0.0],
                0.43,
                clay.tint(0.65),
            );
            for y in [0.10, 0.28, 0.42] {
                cylinder(&mut m, [0.0, y, 0.0], [0.0, y + 0.035, 0.0], 0.44, copper);
            }
            for x in [-0.19, 0.19] {
                cylinder(&mut m, [x, 0.48, 0.0], [x, 0.60, 0.0], 0.075, clay);
                cylinder(&mut m, [x, 0.60, 0.0], [x, 0.64, 0.0], 0.095, copper);
            }
        }
        STORAGE_TIMBER_DRAG_TRAY => {
            // Low open deck with two runners and upturned handgrips.
            for x in [-0.27, 0.27] {
                m.box_part([x, 0.055, 0.0], [0.06, 0.055, 0.46], end);
                m.taper([x, 0.055, -0.46], [x, 0.23, -0.56], 0.045, 0.035, wood);
            }
            for i in 0..6 {
                let z = -0.36 + i as f32 * 0.144;
                m.box_part([0.0, 0.14, z], [0.40, 0.035, 0.069], wood);
            }
            for x in [-0.38, 0.38] {
                m.box_part([x, 0.245, 0.0], [0.035, 0.07, 0.42], wood);
            }
            m.box_part([0.0, 0.245, 0.40], [0.38, 0.07, 0.035], end);
            m.taper([-0.27, 0.23, -0.56], [0.27, 0.23, -0.56], 0.035, 0.035, end);
        }
        STORAGE_PRIMITIVE_FUELWOOD_RACK => rack(&mut m, wood, end),
        STORAGE_TIMBER_PROVISIONS_CHEST
        | STORAGE_DOUBLE_WALL_TIMBER_PROVISIONS_CHEST
        | STORAGE_BULK_TIMBER_PROVISIONS_CRATE
        | STORAGE_INSULATED_TIMBER_PANTRY
        | STORAGE_ROUGH_TIMBER_FIELD_BOX
        | STORAGE_CLAY_DAUBED_TIMBER_PROVISIONS_BIN
        | STORAGE_CLAY_LINED_SPOIL_BAY
        | STORAGE_STONE_AND_TIMBER_WINTER_CACHE
        | STORAGE_STONE_ORE_BIN
        | STORAGE_WORKSITE_STAGING_BAY => chest(&mut m, id, wood, end, clay, stone),
        _ => return None,
    }
    Some(finish(m))
}

fn flywheels(
    m: &mut Model,
    id: EnergyStoreDefinitionId,
    wood: Paint,
    stone: Paint,
    copper: Paint,
    metal: Paint,
) {
    let (count, r, disc, spoked) = match id {
        ENERGY_MECHANICAL_SMALL_DRIVE => (1, 0.27, metal, true),
        ENERGY_MECHANICAL_LARGE_DRIVE => (2, 0.37, metal, true),
        ENERGY_PAIRED_STONE_FLYWHEEL_DRIVE => (2, 0.31, stone, false),
        ENERGY_TIMBER_FRAME_FLYWHEEL_BANK => (10, 0.31, stone, false),
        ENERGY_TIMBER_FLYWHEEL_DRIVE => (1, 0.38, wood, true),
        _ => (1, 0.31, stone, false),
    };
    let y = r + 0.075;
    let half = ((count - 1) as f32 * 0.09 + 0.13).max(0.24);
    frame(m, wood, r + 0.07, half, y);
    cylinder(
        m,
        [0.0, y, -half - 0.08],
        [0.0, y, half + 0.08],
        0.045,
        wood,
    );
    for z in [-half, half] {
        m.box_part([0.0, y * 0.5, z], [0.052, y * 0.5, 0.046], wood);
        m.box_part([0.0, y, z], [0.08, 0.055, 0.055], wood);
    }
    for i in 0..count {
        let z = (i as f32 - (count - 1) as f32 * 0.5) * 0.18;
        if spoked {
            wheel(m, [0.0, y, z], r, 0.06, disc);
        } else {
            m.moving([0.0, y, z], [0.0, 0.0, 1.0], Motion::Spin, 1.1, |m| {
                cylinder(m, [0.0, y, z - 0.06], [0.0, y, z + 0.06], r, disc);
                for s in [-1.0, 1.0] {
                    cylinder(
                        m,
                        [0.0, y, z + s * 0.06],
                        [0.0, y, z + s * 0.075],
                        r * 0.23,
                        wood,
                    );
                    // Small wooden hub pins also make rotation visible on a solid disc.
                    for i in 0..3 {
                        let a = i as f32 * TAU / 3.0;
                        let (sn, cs) = a.sin_cos();
                        m.oval(
                            [cs * r * 0.14, y + sn * r * 0.14, z + s * 0.079],
                            [0.018, 0.018, 0.012],
                            wood.tint(1.25),
                        );
                    }
                }
            });
            if id == ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE {
                wheel(m, [0.0, y, z], r + 0.012, 0.065, copper);
            }
        }
    }
}

fn electrical(
    m: &mut Model,
    id: EnergyStoreDefinitionId,
    wood: Paint,
    copper: Paint,
    metal: Paint,
) {
    let industrial = id == ENERGY_ELECTRICAL_BUFFER;
    let double = id == ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER;
    let quad = id == ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER;
    let count = if id == ENERGY_COPPER_RACK_ELECTRICAL_BUFFER || double || quad {
        8
    } else {
        4
    };
    let x = if count == 8 { 0.63 } else { 0.35 };
    let y = if quad {
        1.60
    } else if double {
        0.80
    } else if industrial {
        0.65
    } else {
        0.40
    };
    m.box_part(
        [0.0, 0.05, 0.0],
        [x + 0.06, 0.05, 0.32],
        if industrial { metal } else { wood },
    );
    for i in 0..count {
        let x = (i as f32 - (count - 1) as f32 * 0.5) * 0.14;
        m.box_part(
            [x, y * 0.5 + 0.1, 0.0],
            [0.028, y * 0.5, 0.22],
            copper.tint(0.85 + (i % 3) as f32 * 0.08),
        );
        m.box_part([x, y + 0.13, 0.0], [0.042, 0.03, 0.05], metal);
    }
    for z in [-0.24, 0.24] {
        m.box_part([0.0, 0.19, z], [x + 0.06, 0.045, 0.045], wood);
        m.box_part([0.0, y + 0.075, z], [x + 0.06, 0.045, 0.045], wood);
    }
    if matches!(
        id,
        ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER
            | ENERGY_COPPER_RACK_ELECTRICAL_BUFFER
            | ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER
            | ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER
            | ENERGY_ELECTRICAL_BUFFER
    ) {
        electrical_winding(m, 0.27, wood, copper, metal);
        if double || quad {
            electrical_winding(m, 0.67, wood, copper, metal);
        }
        if quad {
            electrical_winding(m, 1.07, wood, copper, metal);
            electrical_winding(m, 1.47, wood, copper, metal);
        }
    }
}

// Sixteen material-backed racks represented as a compact four-by-four bank.
fn banked_electrical(m: &mut Model, wood: Paint, copper: Paint, metal: Paint) {
    m.box_part([0.0, 0.06, 0.0], [0.77, 0.06, 0.47], wood);
    m.box_part([0.0, 1.66, 0.0], [0.77, 0.06, 0.47], wood);
    for x in [-0.72, 0.72] {
        for z in [-0.42, 0.42] {
            m.box_part([x, 0.86, z], [0.045, 0.8, 0.045], wood);
        }
    }
    for row in 0..4 {
        let y = 0.31 + row as f32 * 0.40;
        m.box_part([0.0, y - 0.19, 0.0], [0.72, 0.035, 0.40], wood);
        for x in [-0.51, -0.17, 0.17, 0.51] {
            m.box_part([x, y, 0.05], [0.135, 0.16, 0.25], copper);
            cylinder(m, [x, y, -0.21], [x, y, -0.40], 0.10, metal);
            for z in [-0.24, -0.29, -0.34, -0.39] {
                cylinder(m, [x, y, z], [x, y, z - 0.028], 0.13, copper);
            }
        }
    }
}

fn electrical_winding(m: &mut Model, y: f32, wood: Paint, copper: Paint, metal: Paint) {
    cylinder(m, [0.0, y, -0.34], [0.0, y, -0.60], 0.095, metal);
    for i in 0..7 {
        let z = -0.35 - i as f32 * 0.037;
        cylinder(m, [0.0, y, z - 0.025], [0.0, y, z], 0.13, copper);
    }
    m.box_part([0.0, y - 0.16, -0.44], [0.15, 0.11, 0.20], wood);
}

fn hearth(
    m: &mut Model,
    id: EnergyStoreDefinitionId,
    lit: bool,
    stone: Paint,
    clay: Paint,
    wood: Paint,
) {
    let kiln = id == ENERGY_STONE_PIT_KILN_HEARTH;
    let overnight = id == ENERGY_STONE_LINED_HEARTH;
    let r = if overnight {
        0.44
    } else if kiln {
        0.37
    } else {
        0.29
    };
    for i in 0..10 {
        let a = i as f32 * TAU / 10.0;
        let (s, c) = a.sin_cos();
        let height = 0.065 + (i % 3) as f32 * 0.012;
        m.oval(
            [r * c, height, r * s],
            [0.105, height, 0.10],
            stone.tint(0.82 + (i % 4) as f32 * 0.055),
        );
    }
    if kiln {
        basin(m, [0.0, 0.0, 0.0], r, 0.14, clay, 12);
    }
    if overnight {
        // A wider, double-course stone lining, not a duplicate small fire.
        for i in 0..12 {
            let a = (i as f32 + 0.5) * TAU / 12.0;
            let (s, c) = a.sin_cos();
            m.oval([r * c, 0.18, r * s], [0.13, 0.075, 0.12], stone.tint(0.9));
        }
    }
    m.oval([0.0, 0.018, 0.0], [r * 0.64, 0.018, r * 0.64], DARK);
    if lit {
        let coal = Paint::emissive([0.86, 0.16, 0.024]);
        let amber = Paint::emissive([1.0, 0.39, 0.055]);
        let core = Paint::emissive([1.0, 0.77, 0.24]);
        for i in 0..4 {
            let a = i as f32 * TAU / 4.0 + 0.3;
            let (s, c) = a.sin_cos();
            m.taper(
                [-0.15 * c, 0.06, -0.15 * s],
                [0.15 * c, 0.10, 0.15 * s],
                0.045,
                0.034,
                wood.tint(0.38),
            );
            m.oval([0.085 * c, 0.10, 0.085 * s], [0.075, 0.028, 0.055], coal);
            let root = [0.07 * c, 0.11, 0.07 * s];
            m.moving(
                root,
                [c, 0.0, s],
                Motion::Rock(0.10),
                2.0 + i as f32 * 0.31,
                |m| {
                    m.profile(
                        root,
                        [0.02 * c, 0.26 + (i % 3) as f32 * 0.055, 0.02 * s],
                        &[
                            (0.0, 0.045, 0.045),
                            (0.28, 0.065, 0.04),
                            (0.72, 0.025, 0.02),
                            (1.0, 0.003, 0.003),
                        ],
                        6,
                        amber,
                    );
                },
            );
        }
        m.moving(
            [0.0, 0.08, 0.0],
            [0.0, 0.0, 1.0],
            Motion::Rock(0.13),
            2.7,
            |m| {
                m.profile(
                    [0.0, 0.08, 0.0],
                    [0.035, 0.40, 0.0],
                    &[
                        (0.0, 0.055, 0.06),
                        (0.22, 0.095, 0.08),
                        (0.52, 0.06, 0.045),
                        (1.0, 0.003, 0.003),
                    ],
                    6,
                    core,
                );
            },
        );
    }
}

fn heat_sink(
    m: &mut Model,
    id: EnergyStoreDefinitionId,
    stone: Paint,
    copper: Paint,
    metal: Paint,
) {
    let industrial = id == ENERGY_THERMAL_SINK;
    let bulk = id == ENERGY_BULK_STONE_COOLING_BANK;
    let banded = bulk || id == ENERGY_COPPER_BANDED_STONE_THERMAL_SINK;
    let cooling = id == ENERGY_STONE_CERAMIC_COOLING_BED;
    let body = if industrial { metal } else { stone };
    let x = if bulk {
        0.68
    } else if banded {
        0.48
    } else {
        0.31
    };
    let h = if cooling {
        0.12
    } else if bulk {
        0.68
    } else if banded {
        0.42
    } else {
        0.26
    };
    m.box_part([0.0, h * 0.5, 0.0], [x, h * 0.5, 0.29], body);
    for i in 0..5 {
        let x0 = (i as f32 - 2.0) * x * 0.35;
        m.box_part(
            [x0, h + 0.035, 0.0],
            [x * 0.14, 0.035, 0.29],
            body.tint(0.84 + (i % 3) as f32 * 0.07),
        );
        if banded {
            m.box_part([x0, h + 0.075, 0.0], [0.023, 0.012, 0.30], copper);
        }
    }
    if industrial {
        for z in [-0.30, 0.30] {
            m.box_part([0.0, h * 0.5, z], [x + 0.04, 0.045, 0.045], metal.tint(0.7));
        }
    }
    if bulk {
        for y in [0.18, 0.48] {
            m.box_part([0.0, y, -0.30], [x, 0.025, 0.02], copper);
            m.box_part([0.0, y, 0.30], [x, 0.025, 0.02], copper);
        }
    }
}

/// Hearth flames have an authored motion rate, independent of fuel charge.
pub(super) fn energy_motion_speed(id: EnergyStoreDefinitionId, speed: f32) -> f32 {
    if matches!(
        id,
        ENERGY_STONE_RING_CAMPFIRE | ENERGY_STONE_PIT_KILN_HEARTH | ENERGY_STONE_LINED_HEARTH
    ) {
        1.0
    } else {
        speed
    }
}

pub(super) fn energy(
    textures: &BakedTextureArray,
    id: EnergyStoreDefinitionId,
    anchor: P,
    yaw: f32,
    light: f32,
    charged: bool,
    speed: f32,
) -> Option<SectionMesh> {
    let wood = pigment(textures, TEXTURE_WOOD_SIDE);
    let stone = pigment(textures, TEXTURE_STONE);
    let copper = pigment(textures, TEXTURE_COPPER_HAMMERED);
    let metal = pigment(textures, TEXTURE_WORKING_METAL);
    let clay = pigment(textures, TEXTURE_CLAY_EARTH);
    let speed = energy_motion_speed(id, speed);
    let mut m = Model::new(anchor, yaw, [1.0; 3], light).with_motion(speed);
    match id {
        ENERGY_MECHANICAL_SMALL_DRIVE
        | ENERGY_MECHANICAL_LARGE_DRIVE
        | ENERGY_STONE_FLYWHEEL_DRIVE
        | ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE
        | ENERGY_PAIRED_STONE_FLYWHEEL_DRIVE
        | ENERGY_TIMBER_FLYWHEEL_DRIVE
        | ENERGY_TIMBER_FRAME_FLYWHEEL_BANK => flywheels(&mut m, id, wood, stone, copper, metal),
        ENERGY_ELECTRICAL_BUFFER
        | ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER
        | ENERGY_COPPER_RACK_ELECTRICAL_BUFFER
        | ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER
        | ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER
        | ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER => electrical(&mut m, id, wood, copper, metal),
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER => {
            banked_electrical(&mut m, wood, copper, metal)
        }
        ENERGY_STONE_RING_CAMPFIRE | ENERGY_STONE_PIT_KILN_HEARTH | ENERGY_STONE_LINED_HEARTH => {
            hearth(&mut m, id, charged, stone, clay, wood)
        }
        ENERGY_THERMAL_SINK
        | ENERGY_STONE_THERMAL_SINK
        | ENERGY_COPPER_BANDED_STONE_THERMAL_SINK
        | ENERGY_BULK_STONE_COOLING_BANK
        | ENERGY_STONE_CERAMIC_COOLING_BED => heat_sink(&mut m, id, stone, copper, metal),
        _ => return None,
    }
    Some(finish(m))
}

/// A finite, non-spring container has no authored body material; use an explicitly
/// neutral vessel convention and show only the real filled fraction.
pub(super) fn vessel(
    textures: &BakedTextureArray,
    anchor: P,
    light: f32,
    capacity_m3: f32,
    fill: f32,
) -> SectionMesh {
    let r = (capacity_m3.max(0.00001) / 1.65).cbrt().clamp(0.07, 0.48);
    let h = r * 1.6;
    let mut m = Model::new(anchor, 0.0, [1.0; 3], light);
    let ceramic = pigment(textures, TEXTURE_REFRACTORY).tint(0.73);
    basin(&mut m, [0.0; 3], r, h, ceramic, 16);
    let mut mesh = finish(m);
    if fill > 0.0 {
        let y = h * (0.2 + fill.clamp(0.0, 1.0) * 0.79);
        let radius = r * (0.57 + 0.21 * fill.clamp(0.0, 1.0));
        let center = [anchor[0], anchor[1] + y, anchor[2]];
        for i in 0..16 {
            let point = |j| {
                let a = j as f32 * TAU / 16.0;
                [
                    center[0] + radius * a.cos(),
                    center[1],
                    center[2] + radius * a.sin(),
                ]
            };
            mesh.water
                .push_triangle([center, point(i + 1), point(i)].map(|p| {
                    SurfaceVertex::colored(p, [0.0, 1.0, 0.0], [0.45 + light * 0.55; 3], light)
                }));
        }
    }
    mesh
}
