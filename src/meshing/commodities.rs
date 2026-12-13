//! Material and loose-resource models. The material form determines the silhouette;
//! exact commodity appearance bindings take precedence over fallback natural pigments.

use super::infrastructure::pigment;
use super::machine_parts::{basin, cylinder};
use super::model::{Model, P, Paint};
use super::vertex::SectionMesh;
use crate::content::*;
use crate::core::quantity::Mass;
use crate::material::{CommodityKey, MaterialId};
use crate::registry::Registries;
use crate::texture::BakedTextureArray;

fn fallback(textures: &BakedTextureArray, material: MaterialId) -> Paint {
    match material {
        MATERIAL_WOOD => pigment(textures, TEXTURE_WOOD_SIDE),
        MATERIAL_COPPER => pigment(textures, TEXTURE_COPPER_HAMMERED),
        MATERIAL_STONE | MATERIAL_FLINT => pigment(textures, TEXTURE_STONE),
        MATERIAL_CLAY | MATERIAL_SOIL => pigment(textures, TEXTURE_CLAY_EARTH),
        MATERIAL_HUMUS | MATERIAL_SPENT_HUMUS => Paint::color([0.14, 0.087, 0.041]),
        MATERIAL_SLAG | MATERIAL_IRON_SULFIDE => pigment(textures, TEXTURE_SLAG),
        MATERIAL_BERRIES => Paint::color([0.47, 0.028, 0.085]),
        MATERIAL_WILD_NUTS => Paint::color([0.36, 0.20, 0.073]),
        MATERIAL_WILD_TUBERS => Paint::color([0.52, 0.31, 0.15]),
        MATERIAL_EDIBLE_FUNGI => Paint::color([0.59, 0.32, 0.19]),
        MATERIAL_MEAT => Paint::color([0.43, 0.065, 0.048]),
        MATERIAL_GRAIN => Paint::color([0.66, 0.45, 0.19]),
        MATERIAL_LEGUMES => Paint::color([0.31, 0.43, 0.17]),
        MATERIAL_WATER => Paint::color([0.05, 0.29, 0.42]),
        _ => pigment(textures, TEXTURE_WORKING_METAL),
    }
}

fn paints(registries: &Registries, textures: &BakedTextureArray, key: CommodityKey) -> [Paint; 2] {
    let base = fallback(textures, key.material());
    let Some(object) = registries
        .textures()
        .get_commodity_appearance(key)
        .and_then(|binding| binding.object())
        .and_then(|id| textures.get_object(id))
    else {
        return [base, base.tint(0.84)];
    };
    let slots = object.textures();
    let a = slots.first().map_or(base, |d| Paint::texture(d.gpu_key()));
    [
        a,
        slots
            .get(1)
            .map_or(a.tint(0.84), |d| Paint::texture(d.gpu_key())),
    ]
}

fn logs(m: &mut Model, a: Paint, b: Paint) {
    for i in 0..3 {
        let (x, y, z) = match i {
            0 => (-0.13, 0.11, 0.0),
            1 => (0.13, 0.10, 0.025),
            _ => (0.0, 0.27, -0.015),
        };
        m.profile(
            [x, y, z - 0.38],
            [x + 0.035, y, z + 0.36],
            &[(0.0, 0.095, 0.095), (0.5, 0.105, 0.10), (1.0, 0.088, 0.089)],
            8,
            a,
        );
        for s in [-1.0, 1.0] {
            cylinder(
                m,
                [x + if s > 0.0 { 0.035 } else { 0.0 }, y, z + s * 0.38],
                [x + if s > 0.0 { 0.035 } else { 0.0 }, y, z + s * 0.389],
                0.086,
                b,
            );
        }
    }
}

fn pile(m: &mut Model, a: Paint, b: Paint, small: bool) {
    let count = if small { 19 } else { 7 };
    let radius = if small { 0.071 } else { 0.13 };
    // Fixed golden-angle packing is deterministic and avoids a repetitive grid.
    for i in 0..count {
        let angle = i as f32 * 2.3999631;
        let (s, c) = angle.sin_cos();
        let spread = (i as f32 / count as f32).sqrt() * 0.25;
        let height = radius * (0.66 + (i % 4) as f32 * 0.11);
        m.profile(
            [spread * c, 0.0, spread * s],
            [
                spread * c + radius * 0.19,
                height * 2.0,
                spread * s - radius * 0.12,
            ],
            &[
                (0.0, radius * 0.53, radius * 0.45),
                (0.20, radius, radius * 0.82),
                (0.62, radius * 0.88, radius),
                (1.0, radius * 0.32, radius * 0.40),
            ],
            5 + i % 3,
            if i % 3 == 0 {
                b
            } else {
                a.tint(0.86 + (i % 5) as f32 * 0.07)
            },
        );
    }
}

fn food(m: &mut Model, key: CommodityKey, a: Paint, b: Paint) {
    let material = key.material();
    let (count, r) = match material {
        MATERIAL_BERRIES => (15, 0.055),
        MATERIAL_WILD_NUTS | MATERIAL_GRAIN | MATERIAL_LEGUMES => (13, 0.067),
        MATERIAL_WILD_TUBERS => (5, 0.11),
        MATERIAL_EDIBLE_FUNGI => (5, 0.10),
        _ => (4, 0.13),
    };
    for i in 0..count {
        let t = i as f32 * 2.3999631;
        let (s, c) = t.sin_cos();
        let d = (i as f32 / count as f32).sqrt() * 0.25;
        if material == MATERIAL_EDIBLE_FUNGI {
            cylinder(
                m,
                [c * d, 0.0, s * d],
                [c * d, r * 1.0, s * d],
                r * 0.25,
                Paint::color([0.62, 0.52, 0.34]),
            );
            m.oval([c * d, r * 1.1, s * d], [r, r * 0.47, r], a);
        } else {
            let h = r * if material == MATERIAL_WILD_TUBERS {
                0.67
            } else {
                0.85
            };
            m.oval(
                [c * d, h, s * d],
                [
                    r,
                    h,
                    r * if material == MATERIAL_WILD_TUBERS {
                        0.68
                    } else {
                        0.94
                    },
                ],
                if i % 4 == 0 { b } else { a },
            );
            if material == MATERIAL_BERRIES {
                m.oval(
                    [c * d, 2.0 * h, s * d],
                    [r * 0.18, 0.012, r * 0.18],
                    Paint::color([0.14, 0.18, 0.05]),
                );
            }
        }
    }
}

fn planks(m: &mut Model, a: Paint, b: Paint) {
    for i in 0..3 {
        let y = 0.025 + i as f32 * 0.055;
        m.box_part(
            [0.0, y, 0.02 * i as f32],
            [0.18, 0.025, 0.39],
            a.tint(0.94 + i as f32 * 0.04),
        );
        m.box_part([0.0, y, 0.39 + 0.02 * i as f32], [0.18, 0.024, 0.004], b);
    }
}

fn ingots(m: &mut Model, a: Paint, b: Paint) {
    for i in 0..3 {
        let x = (i as f32 - 1.0) * 0.19;
        m.profile(
            [x, 0.0, 0.0],
            [x, 0.12, 0.0],
            &[
                (0.0, 0.085, 0.23),
                (0.1, 0.09, 0.24),
                (0.85, 0.074, 0.21),
                (1.0, 0.065, 0.20),
            ],
            4,
            a,
        );
        m.box_part([x, 0.12, 0.0], [0.033, 0.004, 0.055], b.tint(0.83));
    }
}

fn wheel_part(m: &mut Model, a: Paint, b: Paint) {
    cylinder(m, [0.0, 0.0, 0.0], [0.0, 0.16, 0.0], 0.33, a);
    cylinder(m, [0.0, 0.16, 0.0], [0.0, 0.185, 0.0], 0.085, b);
    m.oval(
        [0.0, 0.19, 0.0],
        [0.037, 0.008, 0.037],
        Paint::color([0.055, 0.04, 0.03]),
    );
}

/// Shared shallow retaining tray and its visibly uneven wood-shaving fill.
/// The same part appears loose and fitted to the sleeping platform.
pub(super) fn bedding_tray(m: &mut Model, a: Paint, b: Paint, floor: f32) {
    m.box_part([0.0, floor + 0.008, 0.0], [0.41, 0.008, 0.845], a);
    for x in [-0.39, 0.39] {
        m.box_part([x, floor + 0.055, 0.0], [0.025, 0.045, 0.84], a);
    }
    for z in [-0.82, 0.82] {
        m.box_part([0.0, floor + 0.055, z], [0.39, 0.045, 0.025], a);
    }
    m.box_part([0.0, floor + 0.038, 0.0], [0.36, 0.03, 0.79], b.tint(1.15));
    for i in 0..9 {
        for j in 0..4 {
            let x = -0.27 + j as f32 * 0.18 + ((i + j) % 3) as f32 * 0.008;
            let z = -0.70 + i as f32 * 0.175 + ((2 * i + j) % 4) as f32 * 0.009;
            let lift = ((i + 2 * j) % 3) as f32 * 0.005;
            m.box_part(
                [x, floor + 0.065 + lift, z],
                [
                    0.052 + (i % 3) as f32 * 0.006,
                    0.012,
                    0.063 + (j % 3) as f32 * 0.006,
                ],
                b.tint(0.92 + lift * 10.0),
            );
        }
    }
}

fn hardware(m: &mut Model, key: CommodityKey, a: Paint, b: Paint) {
    match key.form() {
        FORM_ELECTRICAL_WINDING => {
            cylinder(m, [0.0, 0.11, -0.24], [0.0, 0.11, 0.24], 0.075, b);
            for i in 0..12 {
                let z = -0.22 + i as f32 * 0.04;
                cylinder(m, [0.0, 0.11, z], [0.0, 0.11, z + 0.027], 0.11, a);
            }
        }
        FORM_SCREEN_PLATE | FORM_TIMBER_RIDDLE_PANEL => {
            for x in [-0.25, 0.25] {
                m.box_part([x, 0.035, 0.0], [0.025, 0.035, 0.30], b);
            }
            for i in 0..11 {
                let z = -0.30 + i as f32 * 0.06;
                m.box_part([0.0, 0.035, z], [0.25, 0.013, 0.012], a);
            }
            for x in [-0.12, 0.0, 0.12] {
                m.box_part([x, 0.035, 0.0], [0.012, 0.013, 0.30], a);
            }
        }
        FORM_SAW_BLADE => {
            m.box_part([0.0, 0.025, 0.0], [0.34, 0.012, 0.065], a);
            for i in 0..15 {
                let x = -0.32 + i as f32 * 0.045;
                m.profile(
                    [x, 0.024, -0.06],
                    [x + 0.015, 0.024, -0.10],
                    &[(0.0, 0.017, 0.012), (1.0, 0.002, 0.002)],
                    4,
                    a,
                );
            }
        }
        FORM_DRAWPLATE | FORM_REINFORCEMENT => {
            m.box_part([0.0, 0.04, 0.0], [0.25, 0.035, 0.12], a);
            for i in -2..=2 {
                m.oval(
                    [i as f32 * 0.075, 0.076, 0.0],
                    [0.018, 0.003, 0.018],
                    b.tint(0.24),
                );
            }
        }
        FORM_HANDLE => {
            m.profile(
                [-0.30, 0.052, 0.0],
                [0.30, 0.052, 0.0],
                &[
                    (0.0, 0.037, 0.037),
                    (0.25, 0.052, 0.052),
                    (0.85, 0.037, 0.037),
                    (1.0, 0.044, 0.044),
                ],
                8,
                a,
            );
        }
        FORM_DRILL_BIT | FORM_TOOL | FORM_CRUSHER_JAW_FACE => {
            m.profile(
                [-0.25, 0.08, 0.0],
                [0.26, 0.08, 0.0],
                &[
                    (0.0, 0.055, 0.053),
                    (0.22, 0.095, 0.075),
                    (0.70, 0.065, 0.04),
                    (1.0, 0.006, 0.008),
                ],
                6,
                a,
            );
        }
        _ => pile(m, a, b, false),
    }
}

fn container_body(m: &mut Model, key: CommodityKey, a: Paint, b: Paint) {
    match key.form() {
        FORM_RAIN_BASIN_BODY => basin(m, [0.0; 3], 0.36, 0.12, a, 16),
        FORM_TRAVEL_CROCK_BODY => basin(m, [0.0; 3], 0.25, 0.24, a, 12),
        FORM_FIRED_CROCK | FORM_GREENWARE_CROCK | FORM_STONE_CROCK_BODY => {
            basin(m, [0.0; 3], 0.30, 0.36, a, 12);
        }
        FORM_FIRED_INGOT_MOLD | FORM_GREENWARE_INGOT_MOLD => {
            m.box_part([0.0, 0.035, 0.0], [0.24, 0.035, 0.30], a);
            for x in [-0.21, 0.21] {
                m.box_part([x, 0.11, 0.0], [0.03, 0.07, 0.30], a);
            }
            for z in [-0.27, 0.27] {
                m.box_part([0.0, 0.11, z], [0.21, 0.07, 0.03], b);
            }
        }
        _ => {
            m.box_part([0.0, 0.03, 0.0], [0.28, 0.03, 0.21], a);
            for i in 0..3 {
                let y = 0.10 + i as f32 * 0.10;
                for s in [-1.0, 1.0] {
                    m.box_part([s * 0.26, y, 0.0], [0.024, 0.049, 0.20], a);
                    m.box_part([0.0, y, s * 0.20], [0.28, 0.049, 0.024], a);
                }
            }
            for x in [-0.26, 0.26] {
                for z in [-0.20, 0.20] {
                    m.box_part([x, 0.16, z], [0.032, 0.16, 0.032], b);
                }
            }
        }
    }
}

/// Read-only model for an authored material/form identity. Size follows mass
/// and density but is bounded for readability at world scale, not collision.
#[must_use]
pub fn commodity(
    registries: &Registries,
    textures: &BakedTextureArray,
    key: CommodityKey,
    mass: Mass,
    anchor: P,
    yaw: f32,
    light: f32,
) -> Option<SectionMesh> {
    if mass.is_zero() || !registries.materials().has_commodity(key) {
        return None;
    }
    let density = registries
        .materials()
        .get_material(key.material())?
        .properties()
        .density_kg_per_m3()
        .max(1) as f32;
    let volume = mass.milligrams() as f32 / 1_000_000.0 / density;
    let s = (volume / 0.008).cbrt().clamp(0.18, 1.40);
    let [a, b] = paints(registries, textures, key);
    let mut m = Model::new(anchor, yaw, [s; 3], light);
    match key.form() {
        FORM_LOG => logs(&mut m, a, b),
        FORM_BOARD => planks(&mut m, a, b),
        FORM_BEDDING_TRAY => bedding_tray(&mut m, a, b, 0.0),
        FORM_FOOD
        | FORM_COOKED_FOOD
        | FORM_COOKED_SORTED_FORAGE
        | FORM_SORTED_FORAGE
        | FORM_WINTER_PROVISIONS => food(&mut m, key, a, b),
        FORM_INGOT => ingots(&mut m, a, b),
        FORM_FLYWHEEL | FORM_GRINDSTONE_WHEEL => wheel_part(&mut m, a, b),
        FORM_BLOCK | FORM_CRUSHER_BLOCK | FORM_PACKED_CLAY_BINDER => {
            m.box_part([0.0, 0.20, 0.0], [0.23, 0.20, 0.24], a)
        }
        FORM_ELECTRICAL_WINDING
        | FORM_SCREEN_PLATE
        | FORM_TIMBER_RIDDLE_PANEL
        | FORM_SAW_BLADE
        | FORM_DRAWPLATE
        | FORM_REINFORCEMENT
        | FORM_HANDLE
        | FORM_DRILL_BIT
        | FORM_TOOL
        | FORM_CRUSHER_JAW_FACE => hardware(&mut m, key, a, b),
        FORM_CHEST_BODY
        | FORM_DOUBLE_WALL_CHEST_BODY
        | FORM_BULK_CRATE_BODY
        | FORM_INSULATED_PANTRY_BODY
        | FORM_ROUGH_BOX_BODY
        | FORM_STONE_CROCK_BODY
        | FORM_RAIN_BASIN_BODY
        | FORM_TRAVEL_CROCK_BODY
        | FORM_GREENWARE_CROCK
        | FORM_FIRED_CROCK
        | FORM_FIRED_INGOT_MOLD
        | FORM_GREENWARE_INGOT_MOLD => container_body(&mut m, key, a, b),
        FORM_REDUCED_BLOOM => {
            // Irregular porous reduced metal, not the shaped ingot or angular scrap.
            m.oval([0.0, 0.13, 0.0], [0.23, 0.13, 0.17], a.tint(0.72));
            for (x, z, h) in [
                (-0.14, -0.05, 0.13),
                (0.08, -0.11, 0.17),
                (0.11, 0.10, 0.10),
                (-0.07, 0.09, 0.16),
            ] {
                m.oval([x, h, z], [0.10, 0.08, 0.08], b.tint(0.65));
            }
        }
        FORM_CAPTURED_GAS => {
            // Inventory symbol for captured custody, not a visible volume of gas.
            m.box_part([0.0, 0.24, 0.0], [0.18, 0.22, 0.18], a);
            m.box_part([0.0, 0.48, 0.0], [0.08, 0.05, 0.08], b);
        }
        FORM_MOLTEN => m.oval([0.0, 0.04, 0.0], [0.30, 0.04, 0.23], a),
        FORM_CRUSHED | FORM_CONCENTRATE | FORM_CHIP | FORM_TAILINGS | FORM_EXHAUSTED_TAILINGS => {
            pile(&mut m, a, b, true)
        }
        _ => pile(&mut m, a, b, false),
    }
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    Some(mesh)
}
