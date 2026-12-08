//! Shared depth-tested atmospheric billboards: combustion smoke and precipitation.
//! Particle trajectories are deterministic presentation, not atmospheric state.

use deep_hearth::content::SHADER_SMOKE;
use deep_hearth::meshing::ModelLight;
use deep_hearth::shader::{BakedShaderSet, ShaderProgramKind};
use glam::{Mat4, Vec3};
use wgpu::util::{BufferInitDescriptor, DeviceExt};

use crate::camera::{FAR, NEAR};
use crate::pipelines::{DEPTH_FORMAT, HDR_FORMAT};
use crate::renderer::FrameInput;

const PARTICLES_PER_SOURCE: usize = 16;
const INSTANCE_BYTES: u64 = 48;
const LIFETIME: f32 = 5.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Particle {
    pub(super) center_age: [f32; 4],
    pub(super) size_rotation_seed: [f32; 4],
    pub(super) color: [f32; 4],
}

pub(super) fn hash(n: u32) -> f32 {
    let n = n.wrapping_mul(0x45d9f3b);
    let n = (n ^ (n >> 16)).wrapping_mul(0x45d9f3b);
    ((n ^ (n >> 16)) & 0xffff) as f32 / 65536.0
}

fn particles(sources: &[ModelLight], time: f32, camera: Vec3, sunlight: f32) -> Vec<Particle> {
    let mut result = Vec::new();
    for source in sources.iter().filter(|s| s.combustion && s.level > 0) {
        let at = Vec3::from_array(source.position);
        if at.distance_squared(camera) > 70.0 * 70.0 {
            continue;
        }
        let seed = source
            .position
            .iter()
            .fold(0u32, |n, v| n.rotate_left(9) ^ v.to_bits());
        let strength = (f32::from(source.level) / 7.0).clamp(0.12, 1.0);
        for i in 0..PARTICLES_PER_SOURCE {
            let phase = (i as f32 + hash(seed)) / PARTICLES_PER_SOURCE as f32;
            let cycle = time / LIFETIME + phase;
            let age = cycle.rem_euclid(1.0);
            let serial = cycle.floor() as i64 as u32;
            let id = seed ^ (i as u32).wrapping_mul(0x9e3779b9) ^ serial.wrapping_mul(0x85ebca6b);
            let r = hash(id);
            let angle = hash(id ^ 0xa5a5) * std::f32::consts::TAU;
            let drift = age * age * (1.6 + r * 0.65);
            let spread = (0.07 + age * 0.28) * (0.55 + hash(id ^ 0x1234));
            let center = at
                + Vec3::new(
                    source.wind[0] * drift + angle.cos() * spread,
                    0.12 + age * (2.0 + strength * 1.3),
                    source.wind[1] * drift + angle.sin() * spread,
                );
            let size = (0.17 + age * 0.42) * (0.8 + r * 0.4);
            let lit = 0.18 + sunlight.clamp(0.0, 1.0) * 0.46;
            let ember = (1.0 - age).powi(5) * strength * 0.16;
            result.push(Particle {
                center_age: [center.x, center.y, center.z, age],
                size_rotation_seed: [size, size * 1.13, angle, r],
                color: [
                    lit + ember,
                    lit * 0.94 + ember * 0.34,
                    lit * 0.87,
                    (0.30 + r * 0.26) * strength,
                ],
            });
        }
    }
    sort_particles(&mut result, camera);
    result
}

fn sort_particles(result: &mut [Particle], camera: Vec3) {
    result.sort_by(|a, b| {
        let dist = |p: &Particle| {
            Vec3::from_array([p.center_age[0], p.center_age[1], p.center_age[2]])
                .distance_squared(camera)
        };
        dist(b).total_cmp(&dist(a))
    });
}

fn instance_bytes(particles: &[Particle]) -> Vec<u8> {
    particles
        .iter()
        .flat_map(|p| {
            [p.center_age, p.size_rotation_seed, p.color]
                .into_iter()
                .flatten()
                .flat_map(f32::to_le_bytes)
        })
        .collect()
}

fn depth_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    depth: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("smoke scene depth"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(depth),
        }],
    })
}

pub struct SmokeRenderer {
    sources: Vec<ModelLight>,
    pipeline: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    frame_group: wgpu::BindGroup,
    depth_layout: wgpu::BindGroupLayout,
    depth_group: wgpu::BindGroup,
    corners: wgpu::Buffer,
    instances: wgpu::Buffer,
}

fn pipeline(
    device: &wgpu::Device,
    shaders: &BakedShaderSet,
    frame_layout: &wgpu::BindGroupLayout,
    depth_layout: &wgpu::BindGroupLayout,
) -> Result<wgpu::RenderPipeline, String> {
    let baked = shaders
        .get_program(SHADER_SMOKE)
        .ok_or("missing smoke shader")?;
    let ShaderProgramKind::Render { entry_points, .. } = baked.kind() else {
        return Err("smoke must be a render shader".into());
    };
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(baked.name()),
        source: wgpu::ShaderSource::Wgsl(baked.source().into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("smoke pipeline"),
        bind_group_layouts: &[Some(frame_layout), Some(depth_layout)],
        immediate_size: 0,
    });
    let corners = wgpu::vertex_attr_array![0 => Float32x2];
    let instances = wgpu::vertex_attr_array![1 => Float32x4,2 => Float32x4,3 => Float32x4];
    Ok(
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("soft combustion smoke"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(entry_points.vertex()),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &corners,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: INSTANCE_BYTES,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &instances,
                    }),
                ],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: entry_points.fragment(),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        }),
    )
}

pub struct SmokePass<'a> {
    pub frame: &'a FrameInput<'a>,
    pub view_projection: Mat4,
    pub size: (u32, u32),
    pub color: &'a wgpu::TextureView,
    pub depth: &'a wgpu::TextureView,
}

impl SmokeRenderer {
    pub fn new(
        device: &wgpu::Device,
        shaders: &BakedShaderSet,
        lights: &[ModelLight],
        depth: &wgpu::TextureView,
        weather_enabled: bool,
    ) -> Result<Option<Self>, String> {
        let sources: Vec<_> = lights
            .iter()
            .copied()
            .filter(|source| source.combustion)
            .collect();
        if sources.is_empty() && !weather_enabled {
            return Ok(None);
        }
        let frame_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smoke frame"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smoke scene depth"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("smoke frame"),
            size: 176,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let frame_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("smoke frame"),
            layout: &frame_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.as_entire_binding(),
            }],
        });
        let quad: [f32; 12] = [
            -1.0, -1.0, 1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0,
        ];
        let corners = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("smoke billboard"),
            contents: &quad
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("smoke instances"),
            size: (sources.len() * PARTICLES_PER_SOURCE
                + if weather_enabled {
                    crate::precipitation::MAX_PARTICLES
                } else {
                    0
                }) as u64
                * INSTANCE_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Ok(Some(Self {
            pipeline: pipeline(device, shaders, &frame_layout, &depth_layout)?,
            depth_group: depth_group(device, &depth_layout, depth),
            sources,
            frame,
            frame_group,
            depth_layout,
            corners,
            instances,
        }))
    }

    pub fn resize(&mut self, device: &wgpu::Device, depth: &wgpu::TextureView) {
        self.depth_group = depth_group(device, &self.depth_layout, depth);
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        input: SmokePass<'_>,
    ) {
        let frame = input.frame;
        let mut particles = particles(
            &self.sources,
            frame.time_seconds,
            frame.camera.position,
            frame.daylight.sun_intensity,
        );
        if frame.scene.live {
            particles.extend(crate::precipitation::particles(frame));
            sort_particles(&mut particles, frame.camera.position);
        }
        if particles.is_empty() {
            return;
        }
        queue.write_buffer(&self.instances, 0, &instance_bytes(&particles));
        let (_, right) = frame.camera.ground_axes();
        let up = right.cross(frame.camera.forward()).normalize();
        let extend = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
        let daylight = frame.daylight;
        let bytes: Vec<u8> = input
            .view_projection
            .to_cols_array()
            .into_iter()
            .chain(
                [
                    extend(frame.camera.position, frame.time_seconds),
                    extend(right, 0.0),
                    extend(up, 0.0),
                    extend(-daylight.to_sun, daylight.sun_intensity),
                    extend(daylight.sun_color, 1.0),
                    extend(daylight.horizon, 0.0055),
                    [NEAR, FAR, input.size.0 as f32, input.size.1 as f32],
                ]
                .into_iter()
                .flatten(),
            )
            .flat_map(f32::to_le_bytes)
            .collect();
        queue.write_buffer(&self.frame, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("atmospheric particles"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: input.color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: input.depth,
                depth_ops: None,
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.frame_group, &[]);
        pass.set_bind_group(1, &self.depth_group, &[]);
        pass.set_vertex_buffer(0, self.corners.slice(..));
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.draw(0..6, 0..particles.len() as u32);
    }
}

#[cfg(test)]
#[path = "smoke_tests.rs"]
mod tests;
