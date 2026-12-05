//! Cached, depth-tested HUD previews of authored world models.

use crate::scene::Scene;
use deep_hearth::Registries;
use deep_hearth::core::quantity::Mass;
use deep_hearth::equipment::EquipmentDefinitionId;
use deep_hearth::logistics::PlayerActiveSelection;
use deep_hearth::material::CommodityKey;
use deep_hearth::meshing::{SurfaceMesh, SurfaceVertex, mesh_commodity, mesh_machine, mesh_tool};
use deep_hearth::texture::BakedTextureArray;
use glam::{Vec2, Vec3};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub const SIDE: usize = 32;
const SAMPLES: usize = 3;
const RASTER_SIDE: usize = SIDE * SAMPLES;
type Pixel = [u8; 4];
pub type Thumbnail = [Pixel; SIDE * SIDE];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Material(CommodityKey),
    Equipment(EquipmentDefinitionId),
    Recipe(deep_hearth::production::ProcessId),
}

impl Icon {
    pub fn selection(scene: &Scene, selection: PlayerActiveSelection) -> Option<Self> {
        match selection {
            PlayerActiveSelection::Material(key) => Some(Self::Material(key)),
            PlayerActiveSelection::Equipment(id) => scene
                .state
                .equipment()
                .get_equipment(id)
                .map(|r| Self::Equipment(r.definition())),
        }
    }

    fn thumbnail(self, reg: &Registries, tex: &BakedTextureArray) -> Thumbnail {
        let (mesh, tilt) = match self {
            Self::Material(key) => (
                mesh_commodity(
                    reg,
                    tex,
                    key,
                    Mass::from_milligrams(1_000_000),
                    [0.0; 3],
                    0.0,
                    1.0,
                ),
                0.0,
            ),
            Self::Equipment(id) => {
                if let Some(tool) = mesh_tool(reg, tex, id, [0.0; 3], 0.0, 1.0) {
                    (Some(tool), 0.58)
                } else {
                    (mesh_machine(reg, tex, id, [0.0; 3], 0.0, 1.0), 0.0)
                }
            }
            Self::Recipe(process) => {
                return reg
                    .crafting()
                    .get_manual(process)
                    .map_or([[0; 4]; SIDE * SIDE], |definition| {
                        Self::Material(definition.input()).thumbnail(reg, tex)
                    });
            }
        };
        mesh.map_or([[0; 4]; SIDE * SIDE], |m| rasterize(m.opaque(), tex, tilt))
    }
}

#[derive(Default)]
pub struct IconCache(RefCell<HashMap<Icon, Rc<Thumbnail>>>);

impl IconCache {
    pub fn get(&self, scene: &Scene, icon: Icon) -> Rc<Thumbnail> {
        self.0
            .borrow_mut()
            .entry(icon)
            .or_insert_with(|| Rc::new(icon.thumbnail(&scene.registries, &scene.textures)))
            .clone()
    }
}

// Coarsest authored mip supplies representative pigment; face normals supply shading.
fn pigment(vertex: &SurfaceVertex, tex: &BakedTextureArray) -> Pixel {
    let key = vertex.texture_key();
    let mut rgb = [1.0; 3];
    if key < u32::MAX - 1 {
        let layer = (key & 0xffff) as usize;
        let row = (key >> 16) as usize;
        if let Some(index) = tex.mip_levels().last().and_then(|m| m.texels().get(layer)) {
            let ramp = usize::from(tex.palette_rows()[row * 16 + usize::from(index >> 4)]);
            let offset = (ramp * 16 + usize::from(index & 15)) * 4;
            rgb = std::array::from_fn(|i| f32::from(tex.palette_color_bytes()[offset + i]) / 255.0);
        }
    }
    let light = Vec3::new(-0.4, 0.85, 0.45).normalize();
    let shade = 0.60 + 0.40 * Vec3::from_array(vertex.normal()).dot(light).max(0.0);
    let tint = vertex.tint();
    let rgb =
        std::array::from_fn::<_, 3, _>(|i| (rgb[i] * tint[i] * shade).clamp(0.0, 1.0) * 255.0);
    [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, 255]
}

struct Raster {
    pixels: [Pixel; RASTER_SIDE * RASTER_SIDE],
    depth: [f32; RASTER_SIDE * RASTER_SIDE],
}

impl Raster {
    fn triangle(&mut self, p: [Vec3; 3], color: Pixel) {
        let [a, b, c] = p.map(|v| v.truncate());
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 0.0001 {
            return;
        }
        let lo = a.min(b).min(c).floor().max(Vec2::ZERO);
        let hi = a
            .max(b)
            .max(c)
            .ceil()
            .min(Vec2::splat((RASTER_SIDE - 1) as f32));
        for y in lo.y as usize..=hi.y as usize {
            for x in lo.x as usize..=hi.x as usize {
                let q = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let u = (q - a).perp_dot(c - a) / area;
                let v = (b - a).perp_dot(q - a) / area;
                if u < 0.0 || v < 0.0 || u + v > 1.0 {
                    continue;
                }
                let z = p[0].z + u * (p[1].z - p[0].z) + v * (p[2].z - p[0].z);
                let i = y * RASTER_SIDE + x;
                if z > self.depth[i] {
                    self.depth[i] = z;
                    self.pixels[i] = color;
                }
            }
        }
    }
}

fn rasterize(mesh: &SurfaceMesh, tex: &BakedTextureArray, tilt: f32) -> Thumbnail {
    let view = Vec3::new(0.65, 0.55, 1.0).normalize();
    let right = Vec3::Y.cross(view).normalize();
    let up = view.cross(right);
    let project = |vertex: &SurfaceVertex| {
        let p = Vec3::from_array(vertex.position());
        let xy = Vec2::new(p.dot(right), -p.dot(up));
        let (s, c) = tilt.sin_cos();
        Vec3::new(c * xy.x - s * xy.y, s * xy.x + c * xy.y, p.dot(view))
    };
    let mut points: Vec<_> = mesh.vertices().iter().map(project).collect();
    let mut raster = Raster {
        pixels: [[0; 4]; RASTER_SIDE * RASTER_SIDE],
        depth: [f32::NEG_INFINITY; RASTER_SIDE * RASTER_SIDE],
    };
    if points.is_empty() {
        return [[0; 4]; SIDE * SIDE];
    }
    let (lo, hi) = points.iter().fold(
        (Vec2::splat(f32::INFINITY), Vec2::splat(f32::NEG_INFINITY)),
        |(lo, hi), p| (lo.min(p.truncate()), hi.max(p.truncate())),
    );
    let scale = ((SIDE - 4) * SAMPLES) as f32 / (hi - lo).max_element().max(0.001);
    let center = (lo + hi) * 0.5;
    for p in &mut points {
        let xy = (p.truncate() - center) * scale + Vec2::splat(RASTER_SIDE as f32 * 0.5);
        p.x = xy.x;
        p.y = xy.y;
    }
    for triangle in mesh.indices().chunks_exact(3) {
        let i = [triangle[0], triangle[1], triangle[2]].map(|v| v as usize);
        raster.triangle(i.map(|v| points[v]), pigment(&mesh.vertices()[i[0]], tex));
    }
    downsample(&raster.pixels)
}

// Preserve subpixel handles and edges without enlarging the authored geometry.
fn downsample(pixels: &[Pixel; RASTER_SIDE * RASTER_SIDE]) -> Thumbnail {
    std::array::from_fn(|i| {
        let (x, y) = (i % SIDE * SAMPLES, i / SIDE * SAMPLES);
        let mut sum = [0u32; 3];
        let mut count = 0u32;
        for dy in 0..SAMPLES {
            for dx in 0..SAMPLES {
                let p = pixels[(y + dy) * RASTER_SIDE + x + dx];
                if p[3] != 0 {
                    count += 1;
                    for c in 0..3 {
                        sum[c] += u32::from(p[c]);
                    }
                }
            }
        }
        if count == 0 {
            return [0; 4];
        }
        let alpha = (count * 255 / (SAMPLES * SAMPLES) as u32).max(56) as u8;
        [
            (sum[0] / count) as u8,
            (sum[1] / count) as u8,
            (sum[2] / count) as u8,
            alpha,
        ]
    })
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
