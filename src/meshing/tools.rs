//! Authored handheld tool forms using the existing equipment texture bindings.

use super::model::{Model, P, Paint};
use super::vertex::SectionMesh;
use crate::content::*;
use crate::equipment::EquipmentDefinitionId;
use crate::registry::Registries;
use crate::texture::BakedTextureArray;

#[derive(Clone, Copy)]
enum Shape {
    Pick,
    IronPick,
    Quarry,
    Hammer,
    Cobbing,
    Adze,
    Shovel,
    Knife,
    Saw,
    Chisel,
    Club,
    Spear,
    Crank,
}
struct Tool {
    shape: Shape,
    wood: usize,
    head: usize,
    collar: Option<usize>,
}
fn spec(id: EquipmentDefinitionId) -> Option<Tool> {
    use Shape::*;
    let (shape, wood, head, collar) = match id {
        EQUIPMENT_STONE_PICK => (Pick, 1, 0, None),
        EQUIPMENT_IRON_PICK => (IronPick, 1, 0, None),
        EQUIPMENT_COPPER_REINFORCED_PICK => (Pick, 2, 0, Some(1)),
        EQUIPMENT_STONE_QUARRY_PICK => (Quarry, 1, 0, None),
        EQUIPMENT_COPPER_REINFORCED_STONE_QUARRY_PICK => (Quarry, 2, 0, Some(1)),
        EQUIPMENT_STONE_GEOLOGICAL_HAMMER => (Hammer, 1, 0, None),
        EQUIPMENT_STONE_COBBING_HAMMER => (Cobbing, 1, 0, None),
        EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER => (Hammer, 2, 0, Some(1)),
        EQUIPMENT_STONE_WOODWORKING_ADZE => (Adze, 1, 0, None),
        EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE => (Adze, 2, 0, Some(1)),
        EQUIPMENT_STONE_DIGGING_SHOVEL => (Shovel, 1, 0, None),
        EQUIPMENT_FLINT_WOODWORKING_KNIFE => (Knife, 1, 0, None),
        EQUIPMENT_COPPER_HAND_SAW => (Saw, 1, 0, None),
        EQUIPMENT_COPPER_STONE_CHISEL => (Chisel, 1, 0, None),
        EQUIPMENT_WOODEN_CLUB => (Club, 0, 0, None),
        EQUIPMENT_STONE_SPEAR => (Spear, 0, 1, None),
        EQUIPMENT_STONE_HAND_CRANK => (Crank, 1, 0, None),
        EQUIPMENT_COPPER_REINFORCED_HAND_CRANK => (Crank, 2, 0, Some(1)),
        _ => return None,
    };
    Some(Tool {
        shape,
        wood,
        head,
        collar,
    })
}
pub(super) fn has_tool_model(id: EquipmentDefinitionId) -> bool {
    spec(id).is_some()
}

/// Local grip center and handle radius from the same authored tool family.
pub(super) fn tool_grip(id: EquipmentDefinitionId) -> Option<(P, f32)> {
    let tool = spec(id)?;
    Some(match tool.shape {
        Shape::Saw => ([-0.22, 0.012, 0.0], 0.040),
        Shape::Knife | Shape::Chisel => ([0.0, 0.125, 0.0], 0.044),
        Shape::Quarry => ([0.0, 0.25, 0.0], 0.050),
        Shape::Cobbing => ([0.0, 0.20, 0.0], 0.040),
        Shape::Spear => ([0.0, 0.48, 0.0], 0.024),
        Shape::Club => ([0.0, 0.19, 0.0], 0.041),
        Shape::Shovel => ([0.0, 0.24, 0.0], 0.034),
        _ => ([0.0, 0.20, 0.0], 0.035),
    })
}

const LASH: Paint = Paint::color([0.19, 0.105, 0.045]);
fn handle(m: &mut Model, h: f32, r: f32, wood: Paint) {
    m.profile(
        [0.0, 0.02, 0.0],
        [0.0, h, 0.0],
        &[
            (0.0, r * 0.75, r * 0.75),
            (0.05, r, r),
            (0.85, r * 0.8, r * 0.8),
            (1.0, r, r),
        ],
        8,
        wood,
    );
}
fn binding(m: &mut Model, y: f32, r: f32, paint: Paint) {
    for offset in [-0.033, 0.0, 0.033] {
        m.profile(
            [0.0, y + offset - 0.012, 0.0],
            [0.0, y + offset + 0.012, 0.0],
            &[(0.0, r, r), (1.0, r, r)],
            8,
            paint,
        );
    }
}
// Reinforced tools have a broad visible hammered collar and a small pin,
// rather than merely recoloring the thin cord lashings.
fn haft_joint(m: &mut Model, y: f32, radius: f32, collar: Option<Paint>) {
    if let Some(copper) = collar {
        m.profile(
            [0.0, y - 0.075, 0.0],
            [0.0, y + 0.042, 0.0],
            &[
                (0.0, radius * 1.42, radius * 1.42),
                (0.20, radius * 1.85, radius * 1.85),
                (0.82, radius * 1.85, radius * 1.85),
                (1.0, radius * 1.42, radius * 1.42),
            ],
            8,
            copper,
        );
        m.oval(
            [0.0, y - 0.025, -radius * 1.78],
            [0.025, 0.025, 0.012],
            copper.tint(1.18),
        );
    } else {
        binding(m, y - 0.025, radius * 1.52, LASH);
    }
}

fn pick_head(m: &mut Model, shape: Shape, h: f32, head: Paint) {
    let (width, depth, thickness) = match shape {
        Shape::Quarry => (0.46, 0.13, 0.090),
        Shape::IronPick => (0.40, 0.14, 0.052),
        _ => (0.36, 0.09, 0.079),
    };
    // Two tapered cheeks intersect at the socket. Dropped ends give the
    // mining head a clear curved silhouette, even at inventory scale.
    for side in [-1.0, 1.0] {
        let end = width * if side < 0.0 { 1.0 } else { 0.83 };
        m.profile(
            [0.0, h + 0.015, 0.0],
            [side * end, h - depth, 0.0],
            &[
                (0.0, thickness, thickness),
                (0.32, thickness * 0.88, thickness * 0.96),
                (0.68, thickness * 0.55, thickness * 0.63),
                (1.0, 0.007, 0.008),
            ],
            6,
            head,
        );
    }
    m.oval(
        [0.0, h + 0.015, 0.0],
        [0.09, thickness * 1.18, thickness * 1.24],
        head,
    );
}

fn long_tool(m: &mut Model, s: Shape, wood: Paint, head: Paint, collar: Option<Paint>) {
    let (h, r) = match s {
        Shape::Quarry => (1.17, 0.052),
        Shape::Cobbing => (0.62, 0.041),
        Shape::Shovel => (0.96, 0.035),
        Shape::Spear => (1.40, 0.026),
        Shape::Club => (0.72, 0.043),
        _ => (0.79, 0.036),
    };
    handle(m, h, r, wood);
    match s {
        Shape::Pick | Shape::IronPick | Shape::Quarry => {
            pick_head(m, s, h, head);
            haft_joint(m, h - 0.06, r, collar);
        }
        Shape::Hammer => {
            m.profile(
                [-0.20, h, 0.0],
                [0.22, h, 0.0],
                &[
                    (0.0, 0.077, 0.075),
                    (0.12, 0.10, 0.09),
                    (0.60, 0.095, 0.09),
                    (1.0, 0.026, 0.035),
                ],
                6,
                head,
            );
            haft_joint(m, h - 0.07, r, collar);
        }
        Shape::Cobbing => {
            m.profile(
                [-0.19, h, 0.0],
                [0.19, h, 0.0],
                &[
                    (0.0, 0.09, 0.086),
                    (0.14, 0.12, 0.11),
                    (0.86, 0.12, 0.11),
                    (1.0, 0.085, 0.082),
                ],
                8,
                head,
            );
            haft_joint(m, h - 0.08, r, None);
        }
        Shape::Adze => {
            m.profile(
                [0.0, h, 0.08],
                [0.0, h - 0.10, -0.28],
                &[(0.0, 0.075, 0.048), (0.45, 0.10, 0.05), (1.0, 0.14, 0.012)],
                6,
                head,
            );
            haft_joint(m, h - 0.055, r, collar);
        }
        Shape::Shovel => {
            m.profile(
                [0.0, h - 0.04, 0.0],
                [0.0, h + 0.34, -0.065],
                &[
                    (0.0, 0.05, 0.04),
                    (0.30, 0.145, 0.034),
                    (0.70, 0.165, 0.025),
                    (1.0, 0.018, 0.012),
                ],
                8,
                head,
            );
            binding(m, h, r * 1.45, LASH);
        }
        Shape::Spear => {
            m.profile(
                [0.0, h - 0.04, 0.0],
                [0.0, h + 0.30, 0.0],
                &[
                    (0.0, 0.026, 0.026),
                    (0.30, 0.09, 0.027),
                    (0.65, 0.058, 0.019),
                    (1.0, 0.004, 0.004),
                ],
                6,
                head,
            );
            binding(m, h - 0.025, r * 1.6, LASH);
        }
        Shape::Club => {
            m.profile(
                [0.0, 0.42, 0.0],
                [0.0, 0.88, 0.0],
                &[
                    (0.0, 0.058, 0.055),
                    (0.55, 0.092, 0.085),
                    (0.86, 0.085, 0.076),
                    (1.0, 0.045, 0.042),
                ],
                7,
                wood,
            );
        }
        Shape::Crank => {
            m.taper(
                [0.0, h - 0.08, 0.0],
                [0.23, h - 0.08, 0.0],
                0.045,
                0.045,
                head,
            );
            m.taper(
                [0.23, h - 0.08, 0.0],
                [0.23, h - 0.08, -0.18],
                0.05,
                0.045,
                wood,
            );
            haft_joint(m, h - 0.08, r, collar);
        }
        _ => unreachable!("short tools use a separate form"),
    }
}
fn short_tool(m: &mut Model, s: Shape, wood: Paint, head: Paint) {
    match s {
        Shape::Knife | Shape::Chisel => {
            let knife = matches!(s, Shape::Knife);
            handle(m, 0.25, 0.044, wood);
            m.profile(
                [0.0, 0.22, 0.0],
                [0.0, if knife { 0.58 } else { 0.49 }, 0.0],
                &[
                    (0.0, 0.034, 0.025),
                    (0.25, if knife { 0.087 } else { 0.046 }, 0.024),
                    (0.72, if knife { 0.067 } else { 0.045 }, 0.014),
                    (1.0, if knife { 0.005 } else { 0.038 }, 0.004),
                ],
                6,
                head,
            );
            binding(m, 0.24, 0.052, LASH);
        }
        Shape::Saw => {
            // Open wooden frame with a copper blade and clearly visible teeth.
            for x in [-0.22, 0.22] {
                m.box_part([x, 0.36, 0.0], [0.035, 0.30, 0.035], wood);
            }
            m.box_part([0.0, 0.53, 0.0], [0.24, 0.033, 0.032], wood);
            m.box_part([0.0, 0.18, 0.0], [0.22, 0.045, 0.012], head);
            for i in 0..9 {
                let x = -0.19 + i as f32 * 0.047;
                m.profile(
                    [x, 0.143, 0.0],
                    [x + 0.015, 0.115, 0.0],
                    &[(0.0, 0.019, 0.012), (1.0, 0.003, 0.003)],
                    4,
                    head,
                );
            }
            m.taper(
                [-0.22, 0.055, 0.0],
                [-0.22, -0.035, 0.0],
                0.047,
                0.035,
                wood,
            );
        }
        _ => unreachable!("long tools use a separate form"),
    }
}

/// A supported tool uses its authored equipment-to-object material slots.
/// Unknown or stationary machinery definitions deliberately return no mesh.
#[must_use]
pub fn mesh_tool(
    registries: &Registries,
    textures: &BakedTextureArray,
    id: EquipmentDefinitionId,
    anchor: P,
    yaw: f32,
    light: f32,
) -> Option<SectionMesh> {
    let s = spec(id)?;
    let object = registries.textures().get_equipment_appearance(id)?.object();
    let slots = textures.get_object(object)?.textures();
    let paint = |i: usize| slots.get(i).map(|d| Paint::texture(d.gpu_key()));
    let wood = paint(s.wood)?;
    let head = paint(s.head)?;
    let collar = match s.collar {
        Some(slot) => Some(paint(slot)?),
        None => None,
    };
    let mut m = Model::new(anchor, yaw, [1.0; 3], light);
    match s.shape {
        Shape::Knife | Shape::Chisel | Shape::Saw => short_tool(&mut m, s.shape, wood, head),
        _ => long_tool(&mut m, s.shape, wood, head, collar),
    }
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    Some(mesh)
}
