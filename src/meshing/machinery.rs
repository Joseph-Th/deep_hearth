//! Equipment presentation with authored rigid motion on operating mechanisms.

use super::machine_parts::{Parts, basin, bench, cylinder, frame, wheel};
use super::model::{Model, P, Paint};
use super::motion::Motion;
use super::vertex::SectionMesh;
use crate::content::*;
use crate::equipment::EquipmentDefinitionId;
use crate::registry::Registries;
use crate::texture::BakedTextureArray;

const DARK: Paint = Paint::color([0.065, 0.048, 0.035]);

fn crusher(m: &mut Model, p: Parts, industrial: bool, reinforced: bool) {
    let (base, jaw) = if industrial { (p.a, p.b) } else { (p.b, p.a) };
    frame(m, base, 0.60, 0.42, 0.83);
    m.box_part([0.0, 0.35, 0.0], [0.49, 0.09, 0.34], jaw);
    for side in [-1.0, 1.0] {
        m.box_part([side * 0.43, 0.76, 0.0], [0.07, 0.34, 0.31], base);
        m.taper(
            [side * 0.38, 0.44, -0.25],
            [side * 0.15, 1.02, -0.25],
            0.07,
            0.09,
            jaw,
        );
        m.taper(
            [side * 0.38, 0.44, 0.25],
            [side * 0.15, 1.02, 0.25],
            0.07,
            0.09,
            jaw,
        );
        m.moving([0.0; 3], [side, 0.0, 0.0], Motion::Slide(0.025), 1.1, |m| {
            m.box_part([side * 0.28, 0.76, 0.0], [0.12, 0.25, 0.24], jaw.tint(0.84));
        });
        if reinforced {
            m.box_part([side * 0.51, 0.78, 0.0], [0.025, 0.16, 0.27], p.c);
        }
    }
    m.taper([-0.58, 0.95, 0.0], [0.58, 0.95, 0.0], 0.06, 0.06, jaw);
    wheel(
        m,
        [0.0, 0.61, -0.43],
        0.29,
        0.065,
        if reinforced { p.c } else { base },
    );
    cylinder(m, [0.0, 0.61, -0.52], [0.0, 0.61, 0.03], 0.065, jaw);
    m.taper([0.0, 0.61, -0.49], [0.23, 1.31, -0.49], 0.045, 0.035, base);
    m.box_part([0.0, 0.19, -0.36], [0.30, 0.055, 0.22], jaw);
}

fn screen(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    let primitive = matches!(
        id,
        EQUIPMENT_STONE_SEPARATOR | EQUIPMENT_COPPER_REINFORCED_STONE_SEPARATOR
    );
    let wood = if primitive { p.b } else { p.a };
    let slat = match id {
        EQUIPMENT_COPPER_PLATE_SIZING_SCREEN => Paint::color([0.48, 0.20, 0.075]),
        EQUIPMENT_COPPER_REINFORCED_STONE_SEPARATOR => p.d,
        EQUIPMENT_GRAVITY_SEPARATOR => p.b,
        EQUIPMENT_DRY_SCREEN => Paint::color([0.25, 0.27, 0.29]),
        EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN => p.b,
        _ => wood.tint(0.78),
    };
    let long = id == EQUIPMENT_TIMBER_ORE_DRESSING_TABLE;
    let width = if long { 0.79 } else { 0.63 };
    frame(m, wood, width, 0.40, 0.73);
    for x in [-width, width] {
        m.taper([x, 0.72, -0.45], [x, 0.97, 0.45], 0.055, 0.055, wood);
    }
    for i in 0..13 {
        let z = -0.42 + i as f32 * 0.07;
        m.box_part([0.0, 0.845 + z * 0.28, z], [width, 0.021, 0.020], slat);
    }
    for i in 0..7 {
        let x = width * (i as f32 / 3.0 - 1.0);
        m.taper([x, 0.74, -0.46], [x, 0.99, 0.46], 0.021, 0.021, wood);
    }
    m.box_part([0.0, 0.74, -0.48], [width, 0.07, 0.05], wood);
    m.box_part([0.0, 0.99, 0.48], [width, 0.08, 0.05], wood);
    if long || primitive || id == EQUIPMENT_GRAVITY_SEPARATOR {
        m.box_part([0.0, 0.24, -0.45], [width * 0.69, 0.06, 0.25], slat);
        m.taper([0.0, 0.63, -0.43], [0.46, 0.89, -0.68], 0.04, 0.04, wood);
    }
    if id == EQUIPMENT_COPPER_PLATE_SIZING_SCREEN {
        for x in [-width, width] {
            m.box_part([x, 0.85, 0.0], [0.03, 0.06, 0.38], p.b);
        }
    }
}

fn mill(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    let quern = matches!(
        id,
        EQUIPMENT_STONE_ROTARY_QUERN | EQUIPMENT_COPPER_REINFORCED_STONE_ROTARY_QUERN
    );
    let reinforced = id == EQUIPMENT_COPPER_REINFORCED_STONE_ROTARY_QUERN;
    let (support, stone, y) = if quern {
        (if reinforced { p.c } else { p.b }, p.a, 0.22)
    } else {
        (
            p.a,
            if id == EQUIPMENT_GRINDING_MILL {
                p.b
            } else {
                p.c
            },
            0.79,
        )
    };
    if !quern {
        frame(m, support, 0.62, 0.42, 0.70);
        m.box_part([0.0, 0.72, 0.0], [0.64, 0.07, 0.46], support);
    }
    cylinder(
        m,
        [0.0, if quern { 0.0 } else { y - 0.12 }, 0.0],
        [0.0, y, 0.0],
        0.44,
        stone,
    );
    basin(m, [0.0, y, 0.0], 0.40, 0.17, stone, 12);
    cylinder(m, [0.0, y + 0.02, 0.0], [0.0, y + 0.20, 0.0], 0.09, support);
    m.moving([0.0, y, 0.0], [0.0, 1.0, 0.0], Motion::Spin, 1.1, |m| {
        m.taper(
            [0.0, y + 0.20, 0.0],
            [0.37, y + 0.25, 0.0],
            0.045,
            0.04,
            support,
        );
        m.taper(
            [0.37, y + 0.25, 0.0],
            [0.37, y + 0.47, 0.0],
            0.05,
            0.04,
            support,
        );
    });
    if reinforced {
        cylinder(m, [0.0, y - 0.025, 0.0], [0.0, y + 0.005, 0.0], 0.45, p.b);
    }
    if !quern {
        wheel(m, [0.44, 0.44, -0.48], 0.36, 0.065, support);
        cylinder(m, [0.44, 0.44, -0.56], [0.44, 0.44, 0.05], 0.05, support);
        m.box_part([0.44, 0.35, -0.34], [0.07, 0.16, 0.09], support);
        m.taper(
            [0.0, y + 0.28, 0.0],
            [0.0, y + 0.60, 0.0],
            0.07,
            0.08,
            stone,
        );
        basin(m, [0.0, y + 0.55, 0.0], 0.24, 0.18, stone, 8);
    }
}

fn drive(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    let walking = id == EQUIPMENT_TIMBER_WALKING_WHEEL_DRIVE;
    let radius = if walking { 0.86 } else { 0.46 };
    let y = radius + 0.15;
    frame(m, p.a, if walking { 0.95 } else { 0.64 }, 0.42, y);
    wheel(m, [0.0, y, -0.30], radius, 0.075, p.a);
    wheel(m, [0.0, y, 0.30], radius, 0.075, p.a);
    cylinder(m, [0.0, y, -0.49], [0.0, y, 0.49], 0.085, p.b);
    for z in [-0.43, 0.43] {
        m.box_part([0.0, y * 0.5, z], [0.08, y * 0.5, 0.065], p.a);
        m.box_part([0.0, y, z], [0.14, 0.11, 0.08], p.b);
    }
    if walking {
        m.moving([0.0, y, 0.0], [0.0, 0.0, 1.0], Motion::Spin, 1.1, |m| {
            for i in 0..16 {
                let a = i as f32 * std::f32::consts::TAU / 16.0;
                let (s, c) = a.sin_cos();
                m.taper(
                    [s * radius, y + c * radius, -0.30],
                    [s * radius, y + c * radius, 0.30],
                    0.06,
                    0.06,
                    p.b,
                );
            }
        });
    } else {
        m.box_part([0.0, 0.17, -0.59], [0.28, 0.045, 0.28], p.b);
        m.taper([0.21, 0.19, -0.58], [0.27, y, -0.34], 0.035, 0.035, p.a);
    }
    if matches!(
        id,
        EQUIPMENT_TIMBER_TREADLE_DYNAMO | EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO
    ) {
        let count = if id == EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO {
            2
        } else {
            1
        };
        for i in 0..count {
            let x = -0.53 + i as f32 * 1.06;
            cylinder(m, [x, 0.46, -0.20], [x, 0.46, 0.20], 0.17, p.b);
            for j in 0..9 {
                let z = -0.16 + j as f32 * 0.04;
                cylinder(m, [x, 0.46, z], [x, 0.46, z + 0.027], 0.20, p.c);
            }
            m.box_part([x, 0.23, 0.0], [0.23, 0.07, 0.25], p.a);
        }
    }
}

fn saw(m: &mut Model, p: Parts, sash: bool) {
    bench(m, p.a, 0.78, 0.36, 0.70);
    let h = if sash { 1.72 } else { 1.26 };
    for x in [-0.51, 0.51] {
        m.box_part(
            [x, (h + 0.70) * 0.5, 0.0],
            [0.055, (h - 0.70) * 0.5, 0.075],
            p.a,
        );
    }
    m.box_part([0.0, h, 0.0], [0.61, 0.065, 0.075], p.b);
    m.box_part([0.0, 0.90, 0.0], [0.49, 0.045, 0.06], p.a);
    m.moving([0.0; 3], [0.0, 1.0, 0.0], Motion::Slide(0.055), 1.1, |m| {
        m.box_part(
            [0.0, (h + 0.90) * 0.5, -0.025],
            [0.035, (h - 0.90) * 0.5, 0.012],
            p.c,
        );
        for i in 0..9 {
            m.box_part(
                [0.045, 0.94 + i as f32 * (h - 0.94) / 9.0, -0.025],
                [0.018, 0.012, 0.012],
                p.c,
            );
        }
    });
    if sash {
        wheel(m, [0.0, 0.42, -0.40], 0.34, 0.07, p.a);
    }
}

fn hammer(m: &mut Model, p: Parts, helve: bool) {
    frame(m, p.a, 0.67, 0.35, 0.53);
    m.box_part([-0.37, 0.33, 0.0], [0.22, 0.24, 0.20], p.c);
    m.box_part([-0.37, 0.59, 0.0], [0.23, 0.035, 0.23], p.c.tint(0.88));
    for z in [-0.25, 0.25] {
        m.box_part([0.31, 0.69, z], [0.085, 0.65, 0.07], p.a);
    }
    cylinder(m, [0.31, 1.03, -0.32], [0.31, 1.03, 0.32], 0.075, p.b);
    m.moving(
        [0.31, 1.03, 0.0],
        [0.0, 0.0, 1.0],
        Motion::Rock(0.055),
        1.1,
        |m| {
            m.taper([-0.39, 1.03, 0.0], [0.73, 1.18, 0.0], 0.10, 0.073, p.a);
            m.box_part([-0.37, 0.86, 0.0], [0.17, 0.15, 0.16], p.c);
        },
    );
    if helve {
        wheel(m, [0.49, 0.48, -0.41], 0.36, 0.065, p.a);
        cylinder(m, [0.31, 1.03, -0.34], [0.31, 1.03, -0.26], 0.10, p.d);
    } else {
        m.box_part([0.42, 0.15, -0.35], [0.24, 0.04, 0.27], p.b);
        m.taper([0.48, 0.15, -0.20], [0.73, 1.18, 0.0], 0.028, 0.028, p.a);
    }
}

fn drill(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    if id == EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL {
        cylinder(m, [0.0, 0.25, 0.0], [0.0, 0.36, 0.0], 0.30, p.a);
        m.taper([0.0, 0.06, 0.0], [0.0, 1.10, 0.0], 0.035, 0.035, p.b);
        m.moving([0.0; 3], [0.0, 1.0, 0.0], Motion::Slide(0.055), 1.1, |m| {
            m.box_part([0.0, 0.68, 0.0], [0.38, 0.05, 0.045], p.b);
            for x in [-0.34, 0.34] {
                m.taper([x, 0.69, 0.0], [0.0, 1.08, 0.0], 0.013, 0.013, DARK);
            }
        });
    } else {
        let tripod = id == EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL;
        let h = if tripod { 2.05 } else { 1.44 };
        if tripod {
            for foot in [[-0.60, 0.06, -0.43], [0.60, 0.06, -0.43], [0.0, 0.06, 0.62]] {
                m.taper(foot, [0.0, h, 0.0], 0.075, 0.06, p.a);
            }
        } else {
            bench(m, p.a, 0.53, 0.33, 0.62);
            for x in [-0.45, 0.45] {
                m.box_part([x, 1.0, 0.10], [0.06, 0.44, 0.06], p.a);
            }
            m.box_part([0.0, h, 0.10], [0.52, 0.06, 0.12], p.b);
        }
        cylinder(
            m,
            [0.0, if tripod { 0.10 } else { 0.73 }, 0.0],
            [0.0, h, 0.0],
            0.044,
            p.c,
        );
        cylinder(m, [0.0, h - 0.34, 0.0], [0.0, h - 0.25, 0.0], 0.20, p.a);
        m.moving(
            [0.0, h - 0.21, 0.0],
            [0.0, 1.0, 0.0],
            Motion::Spin,
            1.1,
            |m| {
                m.box_part([0.0, h - 0.21, 0.0], [0.40, 0.035, 0.035], p.b);
            },
        );
        cylinder(m, [0.0, h - 0.42, 0.0], [0.0, h - 0.34, 0.0], 0.075, p.d);
    }
}

fn lathe(m: &mut Model, p: Parts, flywheel: bool) {
    frame(m, p.a, 0.82, 0.34, 0.76);
    for z in [-0.15, 0.15] {
        m.box_part([0.0, 0.78, z], [0.83, 0.07, 0.07], p.a);
    }
    for x in [-0.58, 0.58] {
        m.box_part([x, 0.97, 0.0], [0.10, 0.21, 0.14], p.b);
    }
    m.moving([0.0, 1.10, 0.0], [1.0, 0.0, 0.0], Motion::Spin, 1.1, |m| {
        cylinder(m, [-0.49, 1.10, 0.0], [0.49, 1.10, 0.0], 0.062, p.c);
    });
    m.box_part([0.0, 0.95, -0.20], [0.39, 0.045, 0.045], p.a);
    if flywheel {
        wheel(m, [-0.52, 0.43, -0.39], 0.37, 0.065, p.a);
        cylinder(m, [-0.58, 1.10, 0.0], [-0.38, 1.10, 0.0], 0.13, p.d);
    } else {
        m.taper([-0.74, 0.72, 0.28], [-0.74, 1.88, 0.28], 0.06, 0.06, p.a);
        m.taper([-0.74, 1.88, 0.28], [0.58, 1.69, 0.0], 0.05, 0.025, p.a);
        m.taper([0.58, 1.69, 0.0], [0.0, 0.21, 0.0], 0.013, 0.013, DARK);
        m.box_part([0.0, 0.17, -0.28], [0.40, 0.04, 0.24], p.b);
    }
}

fn grindstone(m: &mut Model, p: Parts, flywheel: bool) {
    frame(m, p.a, 0.55, 0.40, 0.83);
    m.moving([0.0, 0.90, 0.0], [0.0, 0.0, 1.0], Motion::Spin, 1.1, |m| {
        cylinder(m, [0.0, 0.90, -0.19], [0.0, 0.90, 0.19], 0.36, p.c);
    });
    cylinder(m, [0.0, 0.90, -0.43], [0.0, 0.90, 0.43], 0.065, p.b);
    m.box_part([0.0, 0.64, 0.0], [0.42, 0.07, 0.25], p.a);
    m.box_part([0.0, 0.80, -0.26], [0.31, 0.04, 0.07], p.b);
    if flywheel {
        wheel(m, [0.40, 0.43, -0.44], 0.36, 0.065, p.a);
        cylinder(m, [0.0, 0.90, -0.28], [0.0, 0.90, -0.20], 0.11, p.d);
    } else {
        m.box_part([0.0, 0.15, -0.44], [0.25, 0.04, 0.28], p.b);
        m.taper([0.21, 0.17, -0.44], [0.25, 0.90, -0.19], 0.035, 0.035, p.a);
    }
}

fn expanded_fueled_furnace(m: &mut Model, p: Parts) {
    m.box_part([0.0, 0.20, 0.0], [0.73, 0.20, 0.50], p.a);
    m.box_part([0.0, 0.60, 0.0], [0.70, 0.20, 0.46], p.b);
    for x in [-0.35, 0.35] {
        m.box_part([x, 0.55, -0.47], [0.18, 0.09, 0.018], DARK);
        basin(m, [x, 0.87, -0.13], 0.28, 0.14, p.b, 12);
    }
    m.box_part([0.0, 0.83, -0.04], [0.68, 0.04, 0.40], p.a);
    m.box_part([0.0, 0.91, 0.33], [0.23, 0.40, 0.15], p.a);
    m.box_part([0.0, 1.32, 0.33], [0.26, 0.04, 0.18], p.b);
    m.box_part([0.0, 1.37, 0.33], [0.16, 0.012, 0.085], DARK);
}

fn sealed_reduction_furnace(m: &mut Model, p: Parts) {
    m.box_part([0.0, 0.18, 0.0], [0.65, 0.18, 0.55], p.a);
    cylinder(m, [0.0, 0.35, 0.0], [0.0, 1.0, 0.0], 0.43, p.b);
    cylinder(m, [0.0, 1.0, 0.0], [0.0, 1.1, 0.0], 0.46, p.c);
    cylinder(m, [0.0, 1.1, 0.0], [0.0, 1.28, 0.0], 0.12, p.c);
    m.box_part([0.0, 0.58, -0.45], [0.2, 0.18, 0.08], DARK);
    for y in [0.43, 0.87] {
        cylinder(m, [0.0, y, 0.0], [0.0, y + 0.045, 0.0], 0.45, p.c);
    }
}

fn furnace(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    let four = id == EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE;
    let banked = id == EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE;
    let electric = matches!(
        id,
        EQUIPMENT_ELECTRIC_FURNACE
            | EQUIPMENT_GRAPHITE_ARC_FURNACE
            | EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE
    );
    let width = if four || banked { 0.78 } else { 0.47 };
    m.box_part([0.0, 0.20, 0.0], [width, 0.20, width], p.a);
    if id == EQUIPMENT_FUELED_COPPER_CRUCIBLE {
        // A covered refractory chamber with a low draft opening and rear chimney,
        // not the electrode frame used by the electrical crucibles.
        m.box_part([0.0, 0.60, 0.0], [0.44, 0.20, 0.43], p.b);
        m.box_part([0.0, 0.55, -0.44], [0.17, 0.09, 0.018], DARK);
        m.box_part([0.0, 0.83, -0.04], [0.43, 0.04, 0.38], p.a);
        basin(m, [0.0, 0.87, -0.13], 0.25, 0.14, p.b, 12);
        m.box_part([0.0, 0.91, 0.32], [0.17, 0.34, 0.15], p.a);
        m.box_part([0.0, 1.26, 0.32], [0.20, 0.04, 0.18], p.b);
        m.box_part([0.0, 1.31, 0.32], [0.10, 0.012, 0.085], DARK);
    } else if electric {
        electric_furnace(m, p, id, width);
    } else {
        let centers: &[P] = if four {
            &[
                [-0.35, 0.40, -0.35],
                [0.35, 0.40, -0.35],
                [-0.35, 0.40, 0.35],
                [0.35, 0.40, 0.35],
            ]
        } else {
            &[[0.0, 0.40, 0.0]]
        };
        for &c in centers {
            basin(m, c, if four { 0.30 } else { 0.42 }, 0.34, p.b, 12);
            if id != EQUIPMENT_STONE_PIT_KILN {
                m.box_part([c[0], 0.78, c[2] + 0.26], [0.065, 0.39, 0.065], p.a);
                m.box_part([c[0], 1.16, c[2] + 0.13], [0.065, 0.05, 0.13], p.a);
                m.taper(
                    [c[0] - 0.15, 0.76, c[2]],
                    [c[0] - 0.15, 1.16, c[2]],
                    0.04,
                    0.04,
                    p.c,
                );
                m.taper(
                    [c[0] + 0.15, 0.76, c[2]],
                    [c[0] + 0.15, 1.16, c[2]],
                    0.04,
                    0.04,
                    p.c,
                );
                m.box_part([c[0], 1.16, c[2]], [0.22, 0.05, 0.07], p.a);
            }
        }
    }
}

fn electric_furnace(m: &mut Model, p: Parts, id: EquipmentDefinitionId, width: f32) {
    m.box_part([0.0, 0.61, 0.0], [width, 0.24, width], p.a);
    let banked = id == EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE;
    let face = if id == EQUIPMENT_GRAPHITE_ARC_FURNACE || banked {
        p.b.tint(0.48)
    } else {
        p.b
    };
    m.box_part([0.0, 0.61, -width - 0.02], [0.31, 0.20, 0.04], face);
    m.box_part([0.0, 0.62, -width - 0.07], [0.24, 0.14, 0.014], DARK);
    m.box_part([0.0, 0.79, -width - 0.10], [0.23, 0.025, 0.025], p.a);
    if banked {
        for x in [-0.56, 0.56] {
            m.box_part([x, 0.61, -width - 0.035], [0.085, 0.18, 0.05], p.c);
            m.box_part([x, 0.91, 0.0], [0.08, 0.08, 0.62], p.c);
        }
    }
}

fn mold(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    let count = if matches!(
        id,
        EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD
            | EQUIPMENT_CLAY_FACED_STONE_CASTING_BED
            | EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD
    ) {
        4
    } else {
        1
    };
    let half = if count == 4 { 0.64 } else { 0.24 };
    let face = if id == EQUIPMENT_CLAY_FACED_STONE_CASTING_BED {
        p.c
    } else if matches!(
        id,
        EQUIPMENT_GRAPHITE_INGOT_MOLD | EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD
    ) {
        p.a.tint(0.35)
    } else {
        p.a
    };
    let base = if id == EQUIPMENT_CLAY_FACED_STONE_CASTING_BED {
        p.b
    } else {
        p.a
    };
    m.box_part([0.0, 0.065, 0.0], [half, 0.065, 0.36], base);
    for z in [-0.31, 0.31] {
        m.box_part([0.0, 0.17, z], [half, 0.10, 0.05], face);
    }
    for i in 0..=count {
        let x = -half + 2.0 * half * i as f32 / count as f32;
        m.box_part([x, 0.17, 0.0], [0.045, 0.10, 0.31], face);
    }
}

fn drawbench(m: &mut Model, p: Parts, flywheel: bool) {
    bench(m, p.a, 0.82, 0.33, 0.66);
    m.box_part([-0.41, 0.91, 0.0], [0.07, 0.19, 0.24], p.c);
    for y in [0.83, 0.93, 1.03] {
        cylinder(m, [-0.49, y, 0.0], [-0.48, y, 0.0], 0.025, DARK);
    }
    m.moving([0.44, 0.90, 0.0], [0.0, 0.0, 1.0], Motion::Spin, 1.1, |m| {
        cylinder(m, [0.44, 0.90, -0.23], [0.44, 0.90, 0.23], 0.13, p.d);
        cylinder(m, [0.44, 0.90, -0.25], [0.44, 0.90, -0.20], 0.21, p.b);
        cylinder(m, [0.44, 0.90, 0.20], [0.44, 0.90, 0.25], 0.21, p.b);
    });
    m.taper([-0.40, 0.93, 0.0], [0.44, 1.03, 0.0], 0.012, 0.012, p.d);
    if flywheel {
        wheel(m, [0.44, 0.44, -0.40], 0.36, 0.065, p.a);
    } else {
        m.taper([0.44, 0.90, -0.26], [0.72, 1.06, -0.26], 0.035, 0.035, p.b);
    }
}

fn sleep_platform(m: &mut Model, p: Parts, bedded: bool) {
    // Four short legs, two rails, and individual wooden slats.
    for x in [-0.33, 0.33] {
        for z in [-0.72, 0.72] {
            m.box_part([x, 0.11, z], [0.045, 0.11, 0.045], p.a);
        }
        m.box_part([x, 0.23, 0.0], [0.045, 0.055, 0.88], p.a);
    }
    for index in 0..12 {
        let z = -0.825 + index as f32 * 0.15;
        m.box_part([0.0, 0.31, z], [0.41, 0.025, 0.065], p.b);
    }
    m.box_part([0.0, 0.41, -0.84], [0.41, 0.075, 0.035], p.a);
    if bedded {
        super::commodities::bedding_tray(m, p.a, p.b, 0.335);
    }
}

fn misc(m: &mut Model, p: Parts, id: EquipmentDefinitionId) {
    match id {
        EQUIPMENT_STONE_MORTAR_AND_PESTLE => {
            basin(m, [0.0, 0.0, 0.0], 0.30, 0.25, p.a, 12);
            m.moving([0.0; 3], [0.0, 1.0, 0.0], Motion::Slide(0.075), 1.1, |m| {
                m.profile(
                    [0.05, 0.14, 0.0],
                    [0.34, 0.54, 0.0],
                    &[(0.0, 0.07, 0.07), (0.3, 0.06, 0.06), (1.0, 0.04, 0.04)],
                    8,
                    p.b,
                );
            });
        }
        EQUIPMENT_TIMBER_DRESSING_BENCH => {
            bench(m, p.a, 0.72, 0.40, 0.72);
            m.box_part([0.0, 0.84, 0.0], [0.37, 0.06, 0.28], p.c);
            for z in [-0.36, 0.36] {
                m.box_part([0.0, 0.88, z], [0.72, 0.06, 0.04], p.b);
            }
        }
        EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME => {
            for x in [-0.60, 0.60] {
                m.box_part([x, 0.07, 0.0], [0.06, 0.07, 0.32], p.a);
            }
            for z in [-0.30, 0.0, 0.30] {
                m.box_part([0.0, 0.07, z], [0.58, 0.045, 0.04], p.b);
            }
            for x in [-0.45, -0.15, 0.15, 0.45] {
                m.box_part([x, 0.125, 0.30], [0.02, 0.012, 0.05], p.c);
            }
        }
        EQUIPMENT_COPPER_WOUND_MAGNETIC_SEPARATOR => {
            bench(m, p.a, 0.68, 0.38, 0.67);
            cylinder(m, [0.0, 0.96, -0.32], [0.0, 0.96, 0.32], 0.24, p.c);
            for i in 0..10 {
                let z = -0.28 + i as f32 * 0.056;
                cylinder(m, [0.0, 0.96, z], [0.0, 0.96, z + 0.036], 0.26, p.b);
            }
            for z in [-0.36, 0.36] {
                m.box_part([0.0, 0.80, z], [0.15, 0.19, 0.055], p.d);
            }
            m.box_part([0.40, 0.74, 0.0], [0.24, 0.045, 0.27], p.a);
        }
        _ => unreachable!("only the four miscellaneous equipment shapes are dispatched here"),
    }
}

/// A stationary copper cylinder, timber reciprocating linkage and riser.
fn lift_pump(m: &mut Model, p: Parts) {
    frame(m, p.a, 0.31, 0.24, 0.44);
    let copper = Paint::color([0.60, 0.29, 0.13]);
    cylinder(m, [0.0, 0.22, 0.0], [0.0, 0.76, 0.0], 0.11, copper);
    cylinder(m, [0.0, 0.66, 0.0], [0.30, 0.66, 0.0], 0.035, copper);
    cylinder(m, [0.30, 0.66, 0.0], [0.30, 1.20, 0.0], 0.035, copper);
    cylinder(m, [0.30, 1.20, 0.0], [0.49, 1.20, 0.0], 0.035, copper);
    cylinder(m, [0.0, 0.74, 0.0], [0.0, 1.01, 0.0], 0.028, p.a);
    m.box_part([0.0, 1.01, 0.0], [0.28, 0.033, 0.035], p.a);
    wheel(m, [-0.26, 0.68, -0.27], 0.25, 0.035, p.a);
}

fn shaft_dynamo(m: &mut Model, p: Parts) {
    frame(m, p.a, 0.32, 0.28, 0.44);
    let copper = Paint::color([0.68, 0.32, 0.12]);
    let center = [0.0, 0.66, 0.0];
    cylinder(m, [-0.36, 0.66, 0.0], [0.36, 0.66, 0.0], 0.075, p.b);
    cylinder(m, [-0.17, 0.66, 0.0], [0.17, 0.66, 0.0], 0.19, p.b);
    for x in [-0.12, -0.04, 0.04, 0.12] {
        cylinder(
            m,
            [x - 0.025, 0.66, 0.0],
            [x + 0.025, 0.66, 0.0],
            0.22,
            copper,
        );
    }
    wheel(m, [0.0, 0.66, -0.32], 0.30, 0.035, p.a);
    m.box_part([center[0], 0.96, center[2]], [0.20, 0.04, 0.12], p.a);
    for x in [-0.11, 0.11] {
        cylinder(m, [x, 0.96, 0.0], [x, 1.09, 0.0], 0.026, copper);
    }
}

fn shaft_motor(m: &mut Model, p: Parts) {
    frame(m, p.a, 0.38, 0.27, 0.37);
    let copper = Paint::color([0.68, 0.32, 0.12]);
    cylinder(m, [-0.29, 0.64, 0.0], [0.29, 0.64, 0.0], 0.24, p.b);
    for x in [-0.21, -0.12, -0.03, 0.06, 0.15, 0.24] {
        cylinder(
            m,
            [x - 0.028, 0.64, 0.0],
            [x + 0.028, 0.64, 0.0],
            0.26,
            copper,
        );
    }
    cylinder(m, [-0.48, 0.64, 0.0], [-0.29, 0.64, 0.0], 0.075, p.b);
    wheel(m, [0.0, 0.64, -0.28], 0.22, 0.055, p.a);
    m.box_part([0.04, 0.94, 0.0], [0.23, 0.06, 0.12], p.a);
    for x in [-0.1, 0.16] {
        cylinder(m, [x, 1.0, 0.0], [x, 1.11, 0.0], 0.025, copper);
    }
}

fn timber_wind_drive(m: &mut Model, p: Parts) {
    frame(m, p.a, 0.40, 0.12, 0.40);
    cylinder(m, [0.0, 0.12, 0.0], [0.0, 0.94, 0.0], 0.05, p.b);
    cylinder(m, [0.0, 0.18, 0.0], [0.0, 0.27, 0.0], 0.28, p.b);
    for side in [-1.0, 1.0] {
        m.box_part([side * 0.19, 0.60, side * 0.08], [0.19, 0.29, 0.045], p.a);
        m.box_part([side * 0.08, 0.60, -side * 0.19], [0.045, 0.29, 0.19], p.a);
    }
    m.box_part([0.0, 0.91, 0.0], [0.39, 0.03, 0.06], p.b);
    m.box_part([0.0, 0.91, 0.0], [0.06, 0.03, 0.39], p.b);
}

fn shape(m: &mut Model, p: Parts, id: EquipmentDefinitionId) -> Option<()> {
    match id {
        EQUIPMENT_COPPER_LIFT_PUMP => lift_pump(m, p),
        EQUIPMENT_SHAFT_DYNAMO => shaft_dynamo(m, p),
        EQUIPMENT_SHAFT_MOTOR => shaft_motor(m, p),
        EQUIPMENT_TIMBER_WIND_DRIVE => timber_wind_drive(m, p),
        EQUIPMENT_JAW_CRUSHER
        | EQUIPMENT_STONE_CRUSHER
        | EQUIPMENT_COPPER_REINFORCED_STONE_CRUSHER => crusher(
            m,
            p,
            id == EQUIPMENT_JAW_CRUSHER,
            id == EQUIPMENT_COPPER_REINFORCED_STONE_CRUSHER,
        ),
        EQUIPMENT_DRY_SCREEN
        | EQUIPMENT_STONE_SEPARATOR
        | EQUIPMENT_GRAVITY_SEPARATOR
        | EQUIPMENT_COPPER_REINFORCED_STONE_SEPARATOR
        | EQUIPMENT_COPPER_PLATE_SIZING_SCREEN
        | EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN
        | EQUIPMENT_TIMBER_ORE_DRESSING_TABLE => screen(m, p, id),
        EQUIPMENT_GRINDING_MILL
        | EQUIPMENT_STONE_ROTARY_QUERN
        | EQUIPMENT_COPPER_REINFORCED_STONE_ROTARY_QUERN
        | EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL => mill(m, p, id),
        EQUIPMENT_TIMBER_TREADLE_DRIVE
        | EQUIPMENT_TIMBER_WALKING_WHEEL_DRIVE
        | EQUIPMENT_TIMBER_TREADLE_DYNAMO
        | EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO => drive(m, p, id),
        EQUIPMENT_TIMBER_FRAME_SAW_BENCH | EQUIPMENT_TIMBER_SASH_SAWMILL => {
            saw(m, p, id == EQUIPMENT_TIMBER_SASH_SAWMILL)
        }
        EQUIPMENT_TIMBER_TREADLE_HAMMER | EQUIPMENT_TIMBER_HELVE_HAMMER => {
            hammer(m, p, id == EQUIPMENT_TIMBER_HELVE_HAMMER)
        }
        EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL
        | EQUIPMENT_TIMBER_SPINDLE_DRILL
        | EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL => drill(m, p, id),
        EQUIPMENT_TIMBER_SPRING_POLE_LATHE | EQUIPMENT_TIMBER_FLYWHEEL_LATHE => {
            lathe(m, p, id == EQUIPMENT_TIMBER_FLYWHEEL_LATHE)
        }
        EQUIPMENT_TIMBER_TREADLE_GRINDSTONE | EQUIPMENT_TIMBER_FLYWHEEL_GRINDING_BENCH => {
            grindstone(m, p, id == EQUIPMENT_TIMBER_FLYWHEEL_GRINDING_BENCH)
        }
        EQUIPMENT_STONE_COOKING_SLAB => {
            m.box_part([0.0, 0.08, 0.0], [0.38, 0.08, 0.29], p.a);
            basin(m, [0.0, 0.17, 0.0], 0.28, 0.10, p.b, 12);
            m.box_part([0.0, 0.29, 0.0], [0.27, 0.04, 0.27], p.a);
        }
        EQUIPMENT_ELECTRIC_FURNACE
        | EQUIPMENT_GRAPHITE_ARC_FURNACE
        | EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE
        | EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE
        | EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE
        | EQUIPMENT_STONE_PIT_KILN
        | EQUIPMENT_FUELED_COPPER_CRUCIBLE => furnace(m, p, id),
        EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE => expanded_fueled_furnace(m, p),
        EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE => sealed_reduction_furnace(m, p),
        EQUIPMENT_CASTING_MOLD
        | EQUIPMENT_GRAPHITE_INGOT_MOLD
        | EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD
        | EQUIPMENT_STONE_INGOT_MOLD
        | EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD
        | EQUIPMENT_CLAY_FACED_STONE_CASTING_BED
        | EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD => mold(m, p, id),
        EQUIPMENT_TIMBER_WIRE_DRAWBENCH | EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH => {
            drawbench(m, p, id == EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH)
        }
        EQUIPMENT_TIMBER_SLEEP_PLATFORM | EQUIPMENT_BEDDED_SLEEP_PLATFORM => {
            sleep_platform(m, p, id == EQUIPMENT_BEDDED_SLEEP_PLATFORM)
        }
        EQUIPMENT_STONE_MORTAR_AND_PESTLE
        | EQUIPMENT_TIMBER_DRESSING_BENCH
        | EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME
        | EQUIPMENT_COPPER_WOUND_MAGNETIC_SEPARATOR => misc(m, p, id),
        _ => return None,
    }
    Some(())
}

/// An equipment definition's stationary presentation, independent of its work state.
#[must_use]
pub fn mesh_machine(
    registries: &Registries,
    textures: &BakedTextureArray,
    id: EquipmentDefinitionId,
    anchor: P,
    yaw: f32,
    light: f32,
) -> Option<SectionMesh> {
    machine_with_motion(registries, textures, id, anchor, yaw, light, 0.0)
}

/// Speed is a presentation cycle multiplier, not an asserted mechanical RPM.
pub(super) fn machine_with_motion(
    registries: &Registries,
    textures: &BakedTextureArray,
    id: EquipmentDefinitionId,
    anchor: P,
    yaw: f32,
    light: f32,
    speed: f32,
) -> Option<SectionMesh> {
    let object = registries.textures().get_equipment_appearance(id)?.object();
    let slots = textures.get_object(object)?.textures();
    let a = Paint::texture(slots.first()?.gpu_key());
    let paint = |i: usize| slots.get(i).map_or(a, |d| Paint::texture(d.gpu_key()));
    let p = Parts {
        a,
        b: paint(1),
        c: paint(2),
        d: paint(3),
    };
    let mut m = Model::new(anchor, yaw, [1.0; 3], light).with_motion(speed);
    shape(&mut m, p, id)?;
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    Some(mesh)
}
