//! GPU resources and the per-frame pass sequence from the shader contract:
//! directional shadow -> sky -> opaque/cutout surfaces -> water -> smoke -> tone-mapped display.
//!
//! Finite energy-backed point lights use the authored compute tile culler.
//! HDR bloom and depth-aware contact shading run after the scene passes.

use std::collections::HashMap;
use std::sync::Arc;

use glam::camera::rh::proj::directx::orthographic;
use glam::camera::rh::view::look_to_mat4;
use glam::{Mat4, Vec3};
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use deep_hearth::core::time::Season;
use deep_hearth::meshing::{ModelLight, SURFACE_VERTEX_STRIDE, SectionMesh, SurfaceMesh};
use deep_hearth::texture::BakedTextureArray;

use crate::camera::{Camera, FAR, Frustum, NEAR};
use crate::daylight::Daylight;
use crate::hud::{Hud, HudRenderer};
use crate::pipelines::{DEPTH_FORMAT, HDR_FORMAT, Layouts, Pipelines};
use crate::scene::{Placed, Scene, SceneChanges};
use crate::smoke::{SmokePass, SmokeRenderer};
use crate::viewmodel::{ViewModelInput, ViewModelPass, ViewModelRenderer};

const SHADOW_SIZE: u32 = 4096;
/// Half-widths of the square sun cascades, in blocks: a fine one around the
/// player's view for crisp contact shadows, then the wide landscape cascade.
const SHADOW_RADII: [f32; 2] = [20.0, 96.0];
const SHADOW_DEPTH: f32 = 600.0;

struct GpuMesh {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
    motion: Option<SurfaceMesh>,
}

struct HighlightBuffers {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
}

impl HighlightBuffers {
    fn new(device: &wgpu::Device) -> Self {
        let buffer = |label, size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        Self {
            vertex: buffer(
                "target highlight vertices",
                32 * SURFACE_VERTEX_STRIDE as u64,
                wgpu::BufferUsages::VERTEX,
            ),
            index: buffer(
                "target highlight indices",
                48 * 4,
                wgpu::BufferUsages::INDEX,
            ),
        }
    }

    fn draw(&self, queue: &wgpu::Queue, pass: &mut wgpu::RenderPass<'_>, mesh: &SurfaceMesh) {
        if mesh.is_empty() || mesh.vertices().len() > 32 || mesh.indices().len() > 48 {
            return;
        }
        queue.write_buffer(&self.vertex, 0, &mesh.vertex_bytes());
        queue.write_buffer(&self.index, 0, &mesh.index_bytes());
        pass.set_vertex_buffer(0, self.vertex.slice(..));
        pass.set_index_buffer(self.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.indices().len() as u32, 0, 0..1);
    }
}

struct Drawable {
    // Keep the source allocation alive as the exact identity of these GPU buffers.
    source: Arc<SectionMesh>,
    min: [f32; 3],
    max: [f32; 3],
    opaque: Option<GpuMesh>,
    cutout: Option<GpuMesh>,
    water: Option<GpuMesh>,
}

struct Targets {
    width: u32,
    height: u32,
    hdr_texture: wgpu::Texture,
    hdr: wgpu::TextureView,
    opaque_color: wgpu::Texture,
    water_textures: wgpu::BindGroup,
    depth: wgpu::TextureView,
    post_textures: wgpu::BindGroup,
    bloom_textures: wgpu::BindGroup,
}

struct FrameBuffers {
    surface: wgpu::Buffer,
    shadow: [wgpu::Buffer; 2],
    sky: wgpu::Buffer,
    water: wgpu::Buffer,
    post: wgpu::Buffer,
    bloom: wgpu::Buffer,
    light_cull: wgpu::Buffer,
}

struct Groups {
    surface_frame: wgpu::BindGroup,
    textures: wgpu::BindGroup,
    light_cull_frame: wgpu::BindGroup,
    shadow_frame: [wgpu::BindGroup; 2],
    sky_frame: wgpu::BindGroup,
    water_frame: wgpu::BindGroup,
    post_frame: wgpu::BindGroup,
    bloom_frame: wgpu::BindGroup,
}

struct LightGrid {
    surface: wgpu::BindGroup,
    compute: wgpu::BindGroup,
}

pub struct FrameInput<'a> {
    pub scene: &'a Scene,
    pub camera: &'a Camera,
    pub daylight: &'a Daylight,
    pub time_seconds: f32,
    pub frame_index: u32,
    pub hud: Option<&'a Hud>,
    pub viewmodel: Option<ViewModelInput<'a>>,
}

pub struct Renderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    layouts: Layouts,
    pipelines: Pipelines,
    buffers: FrameBuffers,
    groups: Groups,
    /// Per-cascade depth attachments; the surface binds the whole array.
    shadow_layers: [wgpu::TextureView; 2],
    linear_sampler: wgpu::Sampler,
    targets: Targets,
    light_grid: LightGrid,
    point_buffer: wgpu::Buffer,
    lights: Vec<ModelLight>,
    smoke: Option<SmokeRenderer>,
    hud: Option<HudRenderer>,
    viewmodel: Option<ViewModelRenderer>,
    highlight: Option<HighlightBuffers>,
    terrain: Vec<Drawable>,
    trees: Vec<Drawable>,
    models: Vec<Drawable>,
    terrain_origin: [f32; 4],
    cloud_height: f32,
}

fn upload(device: &wgpu::Device, mesh: &SurfaceMesh) -> Option<GpuMesh> {
    if mesh.is_empty() {
        return None;
    }
    Some(GpuMesh {
        vertex: device.create_buffer_init(&BufferInitDescriptor {
            label: Some("surface vertices"),
            contents: &mesh.vertex_bytes(),
            usage: wgpu::BufferUsages::VERTEX
                | if mesh.is_animated() {
                    wgpu::BufferUsages::COPY_DST
                } else {
                    wgpu::BufferUsages::empty()
                },
        }),
        index: device.create_buffer_init(&BufferInitDescriptor {
            label: Some("surface indices"),
            contents: &mesh.index_bytes(),
            usage: wgpu::BufferUsages::INDEX,
        }),
        count: u32::try_from(mesh.indices().len()).unwrap_or(u32::MAX),
        motion: mesh.is_animated().then(|| mesh.clone()),
    })
}

fn drawable(device: &wgpu::Device, placed: &Placed) -> Drawable {
    // The shared vegetation shader moves at most 0.11 m along any axis.
    // Include that motion in both camera and shadow frustum tests.
    let padding: f32 = if placed
        .mesh
        .cutout()
        .vertices()
        .iter()
        .chain(placed.mesh.opaque().vertices())
        .any(|v| v.secondary_weight() <= -2.0)
    {
        0.12
    } else {
        0.0
    };
    let padding = padding.max(placed.mesh.opaque().motion_padding());
    Drawable {
        source: Arc::clone(&placed.mesh),
        min: placed.min.map(|v| v - padding),
        max: placed.max.map(|v| v + padding),
        opaque: upload(device, placed.mesh.opaque()),
        cutout: upload(device, placed.mesh.cutout()),
        water: upload(device, placed.mesh.water()),
    }
}

fn drawables(device: &wgpu::Device, placed: &[Placed]) -> Vec<Drawable> {
    placed.iter().map(|p| drawable(device, p)).collect()
}

/// Match by retained immutable mesh allocation, not list position. Reuse
/// vertex/index buffers and animated mesh state even after insertion, removal
/// or reordering. The new ordered list remains the only draw-order authority.
fn reconcile_drawables(
    previous: Vec<Drawable>,
    placed: &[Placed],
    mut build: impl FnMut(&Placed) -> Drawable,
) -> Vec<Drawable> {
    let mut reusable = HashMap::<*const SectionMesh, Vec<Drawable>>::new();
    for item in previous {
        reusable
            .entry(Arc::as_ptr(&item.source))
            .or_default()
            .push(item);
    }
    placed
        .iter()
        .map(|p| {
            reusable
                .get_mut(&Arc::as_ptr(&p.mesh))
                .and_then(Vec::pop)
                .unwrap_or_else(|| build(p))
        })
        .collect()
}

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;

fn texture_2d(
    device: &wgpu::Device,
    label: &str,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn write_texture(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    mip: u32,
    layer_stride: u32,
    size: wgpu::Extent3d,
    bytes: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(layer_stride),
            rows_per_image: Some(size.height),
        },
        size,
    );
}

/// Uploads the indexed texture array, palette-row lookup and palette colors without transcoding.
fn indexed_texture_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    baked: &BakedTextureArray,
) -> wgpu::BindGroup {
    let layers = u32::from(baked.pattern_layer_count()).max(1);
    let base = baked
        .mip_levels()
        .first()
        .map_or(1, |mip| u32::from(mip.side()));
    let indexed = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("indexed texture array"),
        size: wgpu::Extent3d {
            width: base,
            height: base,
            depth_or_array_layers: layers,
        },
        mip_level_count: u32::try_from(baked.mip_levels().len()).unwrap_or(1).max(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Uint,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (mip, level) in baked.mip_levels().iter().enumerate() {
        let side = u32::from(level.side());
        let size = wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: layers,
        };
        if !level.texels().is_empty() {
            write_texture(queue, &indexed, mip as u32, side, size, level.texels());
        }
    }
    let row_count = u32::from(baked.palette_row_count()).max(1);
    let rows = texture_2d(
        device,
        "palette rows",
        (16, row_count),
        wgpu::TextureFormat::R16Uint,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    let row_bytes: Vec<u8> = baked
        .palette_rows()
        .iter()
        .flat_map(|row| row.to_le_bytes())
        .collect();
    if !row_bytes.is_empty() {
        write_texture(
            queue,
            &rows,
            0,
            32,
            wgpu::Extent3d {
                width: 16,
                height: row_count,
                depth_or_array_layers: 1,
            },
            &row_bytes,
        );
    }
    let color_rows = u32::try_from(baked.palette_color_bytes().len() / 64)
        .unwrap_or(1)
        .max(1);
    let colors = texture_2d(
        device,
        "palette colors",
        (16, color_rows),
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    write_texture(
        queue,
        &colors,
        0,
        64,
        wgpu::Extent3d {
            width: 16,
            height: color_rows,
            depth_or_array_layers: 1,
        },
        baked.palette_color_bytes(),
    );
    let array_view = indexed.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..wgpu::TextureViewDescriptor::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("indexed textures"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&array_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(
                    &rows.create_view(&wgpu::TextureViewDescriptor::default()),
                ),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(
                    &colors.create_view(&wgpu::TextureViewDescriptor::default()),
                ),
            },
        ],
    })
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn storage_buffer(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn light_grid(
    device: &wgpu::Device,
    layouts: &Layouts,
    points: &wgpu::Buffer,
    size: (u32, u32),
    enabled: bool,
) -> LightGrid {
    let tiles = if enabled {
        u64::from(size.0.max(1).div_ceil(16)) * u64::from(size.1.max(1).div_ceil(16))
    } else {
        1
    };
    let counts = storage_buffer(device, "tile counts", tiles * 4);
    let indices = storage_buffer(device, "tile indices", tiles * 32 * 4);
    let resources = [
        points.as_entire_binding(),
        counts.as_entire_binding(),
        indices.as_entire_binding(),
    ];
    LightGrid {
        surface: group(device, &layouts.lights, &resources),
        compute: group(device, &layouts.light_cull_data, &resources),
    }
}

fn point_bytes(lights: &[ModelLight], time: f32) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(lights.len() * 32);
    for light in lights {
        let level = f32::from(light.level);
        let phase = light.position[0] * 0.83 + light.position[2] * 1.7;
        let flicker =
            0.95 + 0.035 * (time * 13.0 + phase).sin() + 0.015 * (time * 29.0 - phase).sin();
        let intensity = level * 0.95 * flicker;
        bytes.extend(
            Uniform::default()
                .vec4([
                    light.position[0],
                    light.position[1],
                    light.position[2],
                    level.max(1.0),
                ])
                .vec4([1.0, 0.40, 0.095, intensity])
                .0,
        );
    }
    bytes
}

fn group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    resources: &[wgpu::BindingResource<'_>],
) -> wgpu::BindGroup {
    let entries: Vec<wgpu::BindGroupEntry<'_>> = resources
        .iter()
        .enumerate()
        .map(|(binding, resource)| wgpu::BindGroupEntry {
            binding: binding as u32,
            resource: resource.clone(),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

/// Little-endian packing helper for WGSL uniform structs built from vec4/mat4 members.
#[derive(Default)]
struct Uniform(Vec<u8>);

impl Uniform {
    fn matrix(mut self, matrix: Mat4) -> Self {
        for value in matrix.to_cols_array() {
            self.0.extend_from_slice(&value.to_le_bytes());
        }
        self
    }

    fn vec4(mut self, values: [f32; 4]) -> Self {
        for value in values {
            self.0.extend_from_slice(&value.to_le_bytes());
        }
        self
    }

    fn uvec4(mut self, values: [u32; 4]) -> Self {
        for value in values {
            self.0.extend_from_slice(&value.to_le_bytes());
        }
        self
    }
}

fn extend(vector: Vec3, w: f32) -> [f32; 4] {
    [vector.x, vector.y, vector.z, w]
}

/// Texel-snapped orthographic sun views, so shadows do not shimmer as the camera moves. The fine
/// cascade leans along the horizontal view direction, where nearby ground fills the screen.
fn shadow_cascades(camera: &Camera, to_sun: Vec3) -> [Mat4; 2] {
    let (forward, _) = camera.ground_axes();
    let [near, far] = SHADOW_RADII;
    [
        shadow_view_projection(camera.position + forward * near * 0.45, to_sun, near),
        shadow_view_projection(camera.position, to_sun, far),
    ]
}

fn shadow_view_projection(camera: Vec3, to_sun: Vec3, radius: f32) -> Mat4 {
    let up = if to_sun.y.abs() > 0.99 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let rotation = look_to_mat4(Vec3::ZERO, -to_sun, up);
    let texel = 2.0 * radius / SHADOW_SIZE as f32;
    let center = rotation.transform_point3(camera);
    let snapped = Vec3::new(
        (center.x / texel).floor() * texel,
        (center.y / texel).floor() * texel,
        center.z,
    );
    let center = rotation.inverse().transform_point3(snapped);
    let view = look_to_mat4(center + to_sun * SHADOW_DEPTH * 0.5, -to_sun, up);
    let projection = orthographic(-radius, radius, -radius, radius, 0.0, SHADOW_DEPTH);
    projection * view
}

impl Renderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        display_format: wgpu::TextureFormat,
        size: (u32, u32),
        scene: &Scene,
    ) -> Result<Self, String> {
        let layouts = Layouts::new(&device);
        let pipelines = Pipelines::new(&device, &scene.shaders, &layouts, display_format)?;
        let buffers = FrameBuffers {
            surface: uniform_buffer(&device, "surface frame", 336),
            shadow: [
                uniform_buffer(&device, "near shadow frame", 80),
                uniform_buffer(&device, "far shadow frame", 80),
            ],
            sky: uniform_buffer(&device, "sky frame", 192),
            water: uniform_buffer(&device, "water frame", 288),
            post: uniform_buffer(&device, "post frame", 160),
            bloom: uniform_buffer(&device, "bloom frame", 48),
            light_cull: uniform_buffer(&device, "light cull frame", 112),
        };
        let shadow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shadow cascades"),
            size: wgpu::Extent3d {
                width: SHADOW_SIZE,
                height: SHADOW_SIZE,
                depth_or_array_layers: 2,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..wgpu::TextureViewDescriptor::default()
        });
        let shadow_layers = [0, 1].map(|layer| {
            shadow_texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..wgpu::TextureViewDescriptor::default()
            })
        });
        let clamp = wgpu::AddressMode::ClampToEdge;
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow comparison"),
            address_mode_u: clamp,
            address_mode_v: clamp,
            address_mode_w: clamp,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..wgpu::SamplerDescriptor::default()
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear clamp"),
            address_mode_u: clamp,
            address_mode_v: clamp,
            address_mode_w: clamp,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let lights = scene.lights.clone();
        let point_buffer = storage_buffer(&device, "point lights", lights.len().max(1) as u64 * 32);
        let light_grid = light_grid(&device, &layouts, &point_buffer, size, !lights.is_empty());
        let groups = Groups {
            surface_frame: group(
                &device,
                &layouts.surface_frame,
                &[
                    buffers.surface.as_entire_binding(),
                    wgpu::BindingResource::TextureView(&shadow_view),
                    wgpu::BindingResource::Sampler(&shadow_sampler),
                ],
            ),
            textures: indexed_texture_group(&device, &queue, &layouts.textures, &scene.textures),
            light_cull_frame: group(
                &device,
                &layouts.light_cull_frame,
                &[buffers.light_cull.as_entire_binding()],
            ),
            shadow_frame: buffers.shadow.each_ref().map(|buffer| {
                group(
                    &device,
                    &layouts.shadow_frame,
                    &[buffer.as_entire_binding()],
                )
            }),
            sky_frame: group(
                &device,
                &layouts.sky_frame,
                &[buffers.sky.as_entire_binding()],
            ),
            water_frame: group(
                &device,
                &layouts.water_frame,
                &[buffers.water.as_entire_binding()],
            ),
            post_frame: group(
                &device,
                &layouts.post_frame,
                &[buffers.post.as_entire_binding()],
            ),
            bloom_frame: group(
                &device,
                &layouts.bloom_frame,
                &[buffers.bloom.as_entire_binding()],
            ),
        };
        let targets = Self::create_targets(&device, &layouts, &linear_sampler, size);
        let smoke =
            SmokeRenderer::new(&device, &scene.shaders, &lights, &targets.depth, scene.live)?;
        let hud = scene
            .live
            .then(|| HudRenderer::new(&device, display_format));
        let viewmodel = scene.live.then(|| ViewModelRenderer::new(&device, size));
        let highlight = scene.live.then(|| HighlightBuffers::new(&device));
        let terrain = drawables(&device, &scene.terrain);
        let trees = drawables(&device, &scene.trees);
        let models = drawables(&device, &scene.models);
        Ok(Self {
            device,
            queue,
            layouts,
            pipelines,
            buffers,
            groups,
            shadow_layers,
            linear_sampler,
            targets,
            light_grid,
            point_buffer,
            lights,
            smoke,
            hud,
            viewmodel,
            highlight,
            terrain,
            trees,
            models,
            cloud_height: 96.0 - scene.origin.y() as f32,
            terrain_origin: terrain_origin(scene),
        })
    }

    /// Replace only changed drawable collections, retaining device and pipelines.
    pub fn refresh_live(&mut self, scene: &Scene, changes: SceneChanges) -> Result<(), String> {
        if changes.landscape {
            self.terrain = drawables(&self.device, &scene.terrain);
            self.trees = drawables(&self.device, &scene.trees);
            self.terrain_origin = terrain_origin(scene);
            self.cloud_height = 96.0 - scene.origin.y() as f32;
        }
        if changes.models {
            self.models =
                reconcile_drawables(std::mem::take(&mut self.models), &scene.models, |placed| {
                    drawable(&self.device, placed)
                });
        }
        if changes.lights {
            self.lights = scene.lights.clone();
            self.point_buffer = storage_buffer(
                &self.device,
                "point lights",
                self.lights.len().max(1) as u64 * 32,
            );
            self.light_grid = light_grid(
                &self.device,
                &self.layouts,
                &self.point_buffer,
                (self.targets.width, self.targets.height),
                !self.lights.is_empty(),
            );
            self.smoke = SmokeRenderer::new(
                &self.device,
                &scene.shaders,
                &self.lights,
                &self.targets.depth,
                scene.live,
            )?;
        }
        Ok(())
    }

    fn create_targets(
        device: &wgpu::Device,
        layouts: &Layouts,
        sampler: &wgpu::Sampler,
        (width, height): (u32, u32),
    ) -> Targets {
        let (width, height) = (width.max(1), height.max(1));
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let hdr_texture = texture_2d(
            device,
            "hdr color",
            (width, height),
            HDR_FORMAT,
            usage | wgpu::TextureUsages::COPY_SRC,
        );
        let hdr = hdr_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let opaque_color = texture_2d(
            device,
            "opaque scene for water",
            (width, height),
            HDR_FORMAT,
            wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let opaque_view = opaque_color.create_view(&wgpu::TextureViewDescriptor::default());
        let depth = texture_2d(device, "scene depth", (width, height), DEPTH_FORMAT, usage)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let bloom = texture_2d(
            device,
            "half-resolution bloom",
            (width.div_ceil(2), height.div_ceil(2)),
            HDR_FORMAT,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        )
        .create_view(&wgpu::TextureViewDescriptor::default());
        let water_textures = group(
            device,
            &layouts.water_textures,
            &[
                wgpu::BindingResource::TextureView(&opaque_view),
                wgpu::BindingResource::Sampler(sampler),
                wgpu::BindingResource::TextureView(&depth),
            ],
        );
        let bloom_textures = group(
            device,
            &layouts.bloom_textures,
            &[
                wgpu::BindingResource::TextureView(&hdr),
                wgpu::BindingResource::Sampler(sampler),
                wgpu::BindingResource::TextureView(&bloom),
            ],
        );
        let post_textures = group(
            device,
            &layouts.post_textures,
            &[
                wgpu::BindingResource::TextureView(&hdr),
                wgpu::BindingResource::TextureView(&bloom),
                wgpu::BindingResource::Sampler(sampler),
                wgpu::BindingResource::TextureView(&depth),
            ],
        );
        Targets {
            width,
            height,
            hdr_texture,
            hdr,
            opaque_color,
            water_textures,
            depth,
            post_textures,
            bloom_textures,
        }
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        if size != (self.targets.width, self.targets.height) && size.0 > 0 && size.1 > 0 {
            self.targets =
                Self::create_targets(&self.device, &self.layouts, &self.linear_sampler, size);
            if let Some(smoke) = &mut self.smoke {
                smoke.resize(&self.device, &self.targets.depth);
            }
            if let Some(viewmodel) = &mut self.viewmodel {
                viewmodel.resize(&self.device, size);
            }
            self.light_grid = light_grid(
                &self.device,
                &self.layouts,
                &self.point_buffer,
                size,
                !self.lights.is_empty(),
            );
        }
    }

    fn write_uniforms(&self, input: &FrameInput<'_>, view_projection: Mat4, shadows: [Mat4; 2]) {
        let daylight = input.daylight;
        let camera = input.camera.position;
        let (width, height) = (self.targets.width as f32, self.targets.height as f32);
        let light_direction = extend(-daylight.to_sun, daylight.sun_intensity);
        let tiles_x = self.targets.width.div_ceil(16);
        let surface = Uniform::default()
            .matrix(view_projection)
            .matrix(shadows[0])
            .matrix(shadows[1])
            .vec4(extend(camera, input.time_seconds))
            .vec4(light_direction)
            .vec4(extend(daylight.sun_color, 1.0))
            .vec4(extend(daylight.sky_ambient, 1.0))
            // Thin haze that thickens in valleys; distance fog reaches the horizon color.
            .vec4(extend(daylight.horizon, 0.0055))
            .vec4([-12.0, 0.035, FAR, daylight.cloudiness])
            .vec4([width, height, 1.0 / width, 1.0 / height])
            .uvec4([tiles_x, self.targets.height.div_ceil(16), self.lights.len() as u32, 0])
            .vec4(self.terrain_origin);
        self.queue
            .write_buffer(&self.buffers.surface, 0, &surface.0);
        if !self.lights.is_empty() {
            self.queue.write_buffer(
                &self.point_buffer,
                0,
                &point_bytes(&self.lights, input.time_seconds),
            );
            let (_, right) = input.camera.ground_axes();
            let cull = Uniform::default()
                .matrix(view_projection)
                .vec4(extend(right, 0.0))
                .uvec4([
                    self.targets.width,
                    self.targets.height,
                    tiles_x,
                    self.targets.height.div_ceil(16),
                ])
                .uvec4([self.lights.len() as u32, 0, 0, 0]);
            self.queue
                .write_buffer(&self.buffers.light_cull, 0, &cull.0);
        }
        for (buffer, shadow) in self.buffers.shadow.iter().zip(shadows) {
            self.queue.write_buffer(
                buffer,
                0,
                &Uniform::default()
                    .matrix(shadow)
                    .vec4([
                        self.terrain_origin[0],
                        self.terrain_origin[1],
                        self.terrain_origin[2],
                        input.time_seconds,
                    ])
                    .0,
            );
        }
        let sky = Uniform::default()
            .matrix(view_projection.inverse())
            .vec4(extend(camera, input.time_seconds))
            .vec4(light_direction)
            .vec4(extend(daylight.sun_color, 1.0))
            .vec4(extend(daylight.zenith, 1.0))
            .vec4(extend(daylight.horizon, 1.0))
            .vec4([0.53 - daylight.cloudiness * 0.31, 0.42, 0.18, 0.96])
            .vec4([0.008, 0.012, 0.030, daylight.night])
            .vec4([
                self.terrain_origin[0],
                self.terrain_origin[2],
                self.cloud_height,
                daylight.cloudiness,
            ]);
        self.queue.write_buffer(&self.buffers.sky, 0, &sky.0);
        let water = Uniform::default()
            .matrix(view_projection)
            .matrix(view_projection.inverse())
            .vec4(extend(camera, input.time_seconds))
            .vec4(light_direction)
            .vec4(extend(daylight.sun_color, 1.0))
            .vec4(extend(daylight.zenith, 1.0))
            .vec4(extend(daylight.horizon, 0.0055))
            .vec4([-12.0, 0.035, FAR, daylight.cloudiness])
            .vec4([width, height, 1.0 / width, 1.0 / height])
            .vec4([2.0, 0.85, 0.45, 0.45])
            .vec4(extend(
                Vec3::new(0.035, 0.25, 0.32) * daylight.sky_ambient.max_element(),
                0.007,
            ))
            .vec4([19.0, 1.3, 0.001, 0.0]);
        self.queue.write_buffer(&self.buffers.water, 0, &water.0);
        let (bw, bh) = (
            self.targets.width.div_ceil(2),
            self.targets.height.div_ceil(2),
        );
        let bloom = Uniform::default()
            .vec4([1.0 / width, 1.0 / height, 0.0, 0.0])
            .uvec4([bw, bh, 0, 0])
            .vec4([0.85, 0.25, 0.0, 0.0]);
        self.queue.write_buffer(&self.buffers.bloom, 0, &bloom.0);
        let post = Uniform::default()
            .vec4([daylight.exposure, 0.08, 1.0 / bw as f32, 1.0 / bh as f32])
            .vec4([daylight.saturation, 1.0, 1.0, 0.0])
            .vec4([0.12, 0.20, 1.0, 0.0])
            .uvec4([
                self.targets.width,
                self.targets.height,
                input.frame_index,
                0,
            ])
            .matrix(view_projection.inverse())
            .vec4(extend(camera, NEAR))
            .vec4([FAR, 0.65, 0.28, 0.0]);
        self.queue.write_buffer(&self.buffers.post, 0, &post.0);
    }

    /// Records and submits one frame into `display` (any texture of the display format).
    pub fn render(&self, display: &wgpu::TextureView, input: &FrameInput<'_>) {
        let aspect = self.targets.width as f32 / self.targets.height as f32;
        let view_projection = input.camera.view_projection(aspect);
        let shadows = shadow_cascades(input.camera, input.daylight.to_sun);
        self.write_uniforms(input, view_projection, shadows);
        self.pose_models(input.time_seconds);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        for (cascade, shadow) in shadows.into_iter().enumerate() {
            if input.daylight.sun_intensity > 0.001 {
                self.shadow_pass(&mut encoder, cascade, &Frustum::new(shadow));
            } else {
                self.clear_shadow(&mut encoder, cascade);
            }
        }
        self.sky_pass(&mut encoder);
        self.cull_lights(&mut encoder);
        let frustum = Frustum::new(view_projection);
        self.surface_pass(&mut encoder, &frustum, input.hud.and_then(Hud::highlight));
        self.water_pass(&mut encoder, &frustum, input.camera.position);
        if let Some(smoke) = &self.smoke {
            smoke.render(
                &mut encoder,
                &self.queue,
                SmokePass {
                    frame: input,
                    view_projection,
                    size: (self.targets.width, self.targets.height),
                    color: &self.targets.hdr,
                    depth: &self.targets.depth,
                },
            );
        }
        if let Some(viewmodel) = &self.viewmodel {
            viewmodel.render(
                &self.device,
                &self.queue,
                &mut encoder,
                ViewModelPass {
                    frame: input,
                    color: &self.targets.hdr,
                    size: (self.targets.width, self.targets.height),
                    pipeline: &self.pipelines.surface_opaque,
                    groups: [
                        &self.groups.surface_frame,
                        &self.groups.textures,
                        &self.light_grid.surface,
                    ],
                },
            );
        }
        self.bloom_pass(&mut encoder);
        self.post_pass(&mut encoder, display);
        if let (Some(renderer), Some(hud)) = (&self.hud, input.hud) {
            renderer.render(
                &mut encoder,
                &self.queue,
                display,
                (self.targets.width, self.targets.height),
                hud,
            );
        }
        self.queue.submit(Some(encoder.finish()));
    }

    fn pose_models(&self, time: f32) {
        // Update once before either shadow or color draw. Only model meshes
        // with authored moving parts retain a CPU vertex copy.
        for drawable in &self.models {
            if let Some(mesh) = &drawable.opaque
                && let Some(motion) = &mesh.motion
            {
                self.queue
                    .write_buffer(&mesh.vertex, 0, &motion.posed_vertex_bytes(time));
            }
        }
    }

    fn cull_lights(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.lights.is_empty() {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("light cull"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.light_cull);
        pass.set_bind_group(0, &self.groups.light_cull_frame, &[]);
        pass.set_bind_group(1, &self.light_grid.compute, &[]);
        pass.dispatch_workgroups(
            self.targets.width.div_ceil(16),
            self.targets.height.div_ceil(16),
            1,
        );
    }

    fn visible<'a>(&'a self, frustum: &'a Frustum) -> impl Iterator<Item = &'a Drawable> {
        self.terrain
            .iter()
            .chain(&self.trees)
            .chain(&self.models)
            .filter(|drawable| frustum.intersects(drawable.min, drawable.max))
    }

    fn depth_only_pass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
        cascade: usize,
    ) -> wgpu::RenderPass<'a> {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.shadow_layers[cascade],
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// Night keeps the comparison texture valid at depth 1.0 (fully lit), as the contract requires.
    fn clear_shadow(&self, encoder: &mut wgpu::CommandEncoder, cascade: usize) {
        drop(self.depth_only_pass(encoder, cascade));
    }

    fn shadow_pass(&self, encoder: &mut wgpu::CommandEncoder, cascade: usize, frustum: &Frustum) {
        let mut pass = self.depth_only_pass(encoder, cascade);
        pass.set_pipeline(&self.pipelines.shadow_opaque);
        pass.set_bind_group(0, &self.groups.shadow_frame[cascade], &[]);
        for drawable in self.visible(frustum) {
            draw(&mut pass, drawable.opaque.as_ref());
        }
        pass.set_pipeline(&self.pipelines.shadow_cutout);
        pass.set_bind_group(0, &self.groups.shadow_frame[cascade], &[]);
        pass.set_bind_group(1, &self.groups.textures, &[]);
        for drawable in self.visible(frustum) {
            draw(&mut pass, drawable.cutout.as_ref());
        }
    }

    fn sky_pass(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("sky"),
            color_attachments: &[Some(color_attachment(
                &self.targets.hdr,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            ))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipelines.sky);
        pass.set_bind_group(0, &self.groups.sky_frame, &[]);
        pass.draw(0..3, 0..1);
    }

    fn surface_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frustum: &Frustum,
        highlight: Option<&SurfaceMesh>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("surfaces"),
            color_attachments: &[Some(color_attachment(
                &self.targets.hdr,
                wgpu::LoadOp::Load,
            ))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.groups.surface_frame, &[]);
        pass.set_bind_group(1, &self.groups.textures, &[]);
        pass.set_bind_group(2, &self.light_grid.surface, &[]);
        pass.set_pipeline(&self.pipelines.surface_opaque);
        for drawable in self.visible(frustum) {
            draw(&mut pass, drawable.opaque.as_ref());
        }
        pass.set_pipeline(&self.pipelines.surface_cutout);
        for drawable in self.visible(frustum) {
            draw(&mut pass, drawable.cutout.as_ref());
        }
        if let (Some(buffers), Some(mesh)) = (&self.highlight, highlight) {
            buffers.draw(&self.queue, &mut pass, mesh);
        }
    }

    fn water_pass(&self, encoder: &mut wgpu::CommandEncoder, frustum: &Frustum, camera: Vec3) {
        let mut visible: Vec<_> = self
            .visible(frustum)
            .filter(|d| d.water.is_some())
            .collect();
        if visible.is_empty() {
            return;
        }
        let distance = |d: &Drawable| {
            ((Vec3::from_array(d.min) + Vec3::from_array(d.max)) * 0.5 - camera).length_squared()
        };
        visible.sort_by(|a, b| distance(b).total_cmp(&distance(a)));
        encoder.copy_texture_to_texture(
            self.targets.hdr_texture.as_image_copy(),
            self.targets.opaque_color.as_image_copy(),
            wgpu::Extent3d {
                width: self.targets.width,
                height: self.targets.height,
                depth_or_array_layers: 1,
            },
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("natural water"),
            color_attachments: &[Some(color_attachment(
                &self.targets.hdr,
                wgpu::LoadOp::Load,
            ))],
            // Read-only attachment: the fragment shader also samples this depth.
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipelines.water);
        pass.set_bind_group(0, &self.groups.water_frame, &[]);
        pass.set_bind_group(1, &self.targets.water_textures, &[]);
        for d in visible {
            draw(&mut pass, d.water.as_ref());
        }
    }

    fn bloom_pass(&self, encoder: &mut wgpu::CommandEncoder) {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("bloom"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipelines.bloom);
        pass.set_bind_group(0, &self.groups.bloom_frame, &[]);
        pass.set_bind_group(1, &self.targets.bloom_textures, &[]);
        pass.dispatch_workgroups(
            self.targets.width.div_ceil(16),
            self.targets.height.div_ceil(16),
            1,
        );
    }

    fn post_pass(&self, encoder: &mut wgpu::CommandEncoder, display: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("post process"),
            color_attachments: &[Some(color_attachment(
                display,
                wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            ))],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipelines.post);
        pass.set_bind_group(0, &self.groups.post_frame, &[]);
        pass.set_bind_group(1, &self.targets.post_textures, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn terrain_origin(scene: &Scene) -> [f32; 4] {
    [
        scene.origin.x().rem_euclid(1024) as f32,
        scene.origin.y().rem_euclid(1024) as f32,
        scene.origin.z().rem_euclid(1024) as f32,
        match scene
            .registries
            .core()
            .calendar()
            .date_at(scene.tick)
            .season()
        {
            Season::Spring | Season::Summer => 0.0,
            Season::Autumn => 0.65,
            Season::Winter => 1.0,
        },
    ]
}

fn color_attachment(
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPassColorAttachment<'_> {
    wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load,
            store: wgpu::StoreOp::Store,
        },
    }
}

fn draw(pass: &mut wgpu::RenderPass<'_>, mesh: Option<&GpuMesh>) {
    if let Some(mesh) = mesh {
        pass.set_vertex_buffer(0, mesh.vertex.slice(..));
        pass.set_index_buffer(mesh.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..mesh.count, 0, 0..1);
    }
}
