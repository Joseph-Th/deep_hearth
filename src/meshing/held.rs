//! First-person presentation geometry, built from the ordinary world models.
//! The camera-scale models and clothing carry no equipment or collision authority.

use super::commodities::commodity;
use super::model::{Model, P, Paint};
use super::tools::{mesh_tool, tool_grip};
use super::{SectionMesh, SurfaceMesh, mesh_machine};
use crate::core::quantity::Mass;
use crate::equipment::EquipmentDefinitionId;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::texture::BakedTextureArray;

/// The identity currently represented in the player's hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldAppearance {
    Empty,
    Material(CommodityKey),
    Equipment(EquipmentDefinitionId),
}

const SKIN: Paint = Paint::color([0.43, 0.24, 0.13]);
const PALM: Paint = Paint::color([0.52, 0.30, 0.18]);
const SLEEVE: Paint = Paint::color([0.15, 0.19, 0.12]);
const CUFF: Paint = Paint::color([0.16, 0.093, 0.045]);

fn add(a: P, b: P) -> P {
    std::array::from_fn(|i| a[i] + b[i])
}

fn bounds(mesh: &SurfaceMesh) -> (P, P) {
    mesh.vertices().iter().fold(
        ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]),
        |(lo, hi), vertex| {
            let p = vertex.position();
            (
                std::array::from_fn(|i| lo[i].min(p[i])),
                std::array::from_fn(|i| hi[i].max(p[i])),
            )
        },
    )
}

fn span(lo: P, hi: P) -> f32 {
    (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f32::max).max(0.001)
}

/// Rotate an upright tool toward the right side of the view and away from the eye.
fn tool_angle([x, y, z]: P) -> P {
    let (sx, cx) = (-0.30_f32).sin_cos();
    let (sz, cz) = (-0.36_f32).sin_cos();
    let (y, z) = (cx * y - sx * z, sx * y + cx * z);
    [cz * x - sz * y, sz * x + cz * y, z]
}

fn sleeve(m: &mut Model, wrist: P) {
    let cuff = add(wrist, [0.035, -0.048, 0.060]);
    let elbow = add(wrist, [0.18, -0.27, 0.28]);
    m.profile(
        elbow,
        cuff,
        &[
            (0.0, 0.077, 0.071),
            (0.50, 0.064, 0.060),
            (1.0, 0.049, 0.046),
        ],
        8,
        SLEEVE,
    );
    m.taper(cuff, add(wrist, [0.011, -0.014, 0.015]), 0.052, 0.045, CUFF);
    m.taper(
        add(wrist, [0.011, -0.014, 0.015]),
        wrist,
        0.037,
        0.040,
        SKIN,
    );
}

/// Four individually curled fingers enclose the handle, with a crossing thumb.
fn gripping_hand(radius: f32) -> SurfaceMesh {
    let r = radius.max(0.012);
    let mut m = Model::new([0.0; 3], 0.0, [1.0; 3], 1.0);
    let palm = [r + 0.027, 0.0, 0.006];
    m.oval(palm, [0.034, 0.062, 0.038], SKIN);
    for i in 0..4 {
        let y = 0.045 - i as f32 * 0.031;
        let knuckle = [r + 0.024, y, r + 0.020];
        let middle = [-r * 0.30, y, r + 0.019];
        let tip = [-r - 0.009, y, r * 0.08];
        m.taper(add(palm, [0.0, y, 0.012]), knuckle, 0.017, 0.017, SKIN);
        m.taper(knuckle, middle, 0.017, 0.015, SKIN);
        m.taper(middle, tip, 0.015, 0.012, PALM);
        m.oval(knuckle, [0.017, 0.016, 0.016], SKIN);
    }
    let thumb_base = add(palm, [0.008, -0.045, -0.012]);
    let thumb_joint = [r + 0.020, -0.008, -r - 0.018];
    let thumb_tip = [-r * 0.50, 0.018, -r - 0.015];
    m.taper(thumb_base, thumb_joint, 0.023, 0.018, SKIN);
    m.taper(thumb_joint, thumb_tip, 0.018, 0.013, PALM);
    let wrist = add(palm, [0.022, -0.066, 0.010]);
    m.taper(palm, wrist, 0.039, 0.035, SKIN);
    m.mesh.map_geometry(|p, n| (tool_angle(p), tool_angle(n)));
    let mut arm = Model::new([0.0; 3], 0.0, [1.0; 3], 1.0);
    sleeve(&mut arm, tool_angle(wrist));
    m.mesh.append(arm.mesh);
    m.mesh
}

/// An open palm supports the bottom of a compact carried material or component.
fn supporting_hand() -> SurfaceMesh {
    let mut m = Model::new([0.0; 3], 0.0, [1.0; 3], 1.0);
    let palm = [0.020, -0.022, 0.033];
    let wrist = [0.077, -0.060, 0.098];
    m.oval(palm, [0.067, 0.030, 0.068], PALM);
    m.taper(wrist, palm, 0.037, 0.042, SKIN);
    for i in 0..4 {
        let x = -0.039 + i as f32 * 0.032;
        let a = [x, -0.009, -0.006];
        let b = [x - 0.006, -0.002, -0.063];
        let c = [x - 0.008, 0.022, -0.090];
        m.taper(a, b, 0.018, 0.016, SKIN);
        m.taper(b, c, 0.016, 0.012, PALM);
    }
    m.taper(
        [0.063, -0.023, 0.057],
        [0.094, 0.012, -0.018],
        0.023,
        0.016,
        SKIN,
    );
    sleeve(&mut m, wrist);
    m.mesh
}

fn held_tool(mut mesh: SectionMesh, grip: P, radius: f32) -> SectionMesh {
    let (lo, hi) = bounds(mesh.opaque());
    let scale = (0.76 / span(lo, hi)).min(1.0);
    mesh.pass_mut(false).map_geometry(|p, n| {
        let p = std::array::from_fn(|i| (p[i] - grip[i]) * scale);
        (tool_angle(p), tool_angle(n))
    });
    mesh.pass_mut(false).append(gripping_hand(radius * scale));
    mesh
}

fn held_load(mut mesh: SectionMesh, limit: f32) -> SectionMesh {
    let (lo, hi) = bounds(mesh.opaque());
    let center = [(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5];
    let scale = limit / span(lo, hi);
    let (s, c) = 0.42_f32.sin_cos();
    let rotate = |[x, y, z]: P| [c * x + s * z, y, -s * x + c * z];
    mesh.pass_mut(false).map_geometry(|p, n| {
        let p = std::array::from_fn(|i| (p[i] - center[i]) * scale);
        (add(rotate(p), [0.0, 0.009, 0.0]), rotate(n))
    });
    mesh.pass_mut(false).append(supporting_hand());
    mesh
}

/// A camera-local model with the grip/support at the origin and the wrist
/// extending toward the viewer (+Z). Camera presentation uses bounded sizing,
/// not the simulation's physical mass, reach or collision geometry.
#[must_use]
pub fn mesh_held_appearance(
    registries: &Registries,
    textures: &BakedTextureArray,
    appearance: HeldAppearance,
) -> Option<SectionMesh> {
    match appearance {
        HeldAppearance::Empty => {
            let mut mesh = SectionMesh::default();
            mesh.pass_mut(false).append(gripping_hand(0.0));
            Some(mesh)
        }
        HeldAppearance::Material(key) => commodity(
            registries,
            textures,
            key,
            Mass::from_milligrams(1_000_000),
            [0.0; 3],
            0.0,
            1.0,
        )
        .map(|mesh| held_load(mesh, 0.30)),
        HeldAppearance::Equipment(id) => {
            if let Some((grip, radius)) = tool_grip(id) {
                return mesh_tool(registries, textures, id, [0.0; 3], 0.0, 1.0)
                    .map(|mesh| held_tool(mesh, grip, radius));
            }
            mesh_machine(registries, textures, id, [0.0; 3], 0.0, 1.0)
                .map(|mesh| held_load(mesh, 0.38))
        }
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
