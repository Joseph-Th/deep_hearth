//! Camera-relative hand and selected item using the world surface pipeline.
//! A private depth attachment prevents world geometry from slicing the hand.

use crate::camera::Camera;
use crate::live::{Live, selection_available};
use crate::pipelines::DEPTH_FORMAT;
use crate::renderer::FrameInput;
use crate::scene::Scene;
use deep_hearth::core::time::ControlTick;
use deep_hearth::labor::PlayerWork;
use deep_hearth::logistics::PlayerActiveSelection;
use deep_hearth::meshing::{
    HeldAppearance, SURFACE_VERTEX_OFFSETS, SURFACE_VERTEX_STRIDE, SectionMesh,
    mesh_held_appearance,
};
use glam::{Mat4, Quat, Vec3};
use std::cell::RefCell;
use std::f32::consts::TAU;
use wgpu::util::{BufferInitDescriptor, DeviceExt};

pub struct ViewModelInput<'a> {
    scene: &'a Scene,
    captured: bool,
    menu_open: bool,
    fraction: f32,
}

impl<'a> ViewModelInput<'a> {
    pub fn new(scene: &'a Scene, live: &Live, captured: bool) -> Self {
        Self {
            scene,
            captured,
            menu_open: live.menu_open(),
            fraction: live.animation_fraction(),
        }
    }
}

/// Material bindings survive depletion, so the binding alone is not an item.
pub fn active_appearance(scene: &Scene) -> HeldAppearance {
    let Some(selection) = scene.state.logistics().active_selection() else {
        return HeldAppearance::Empty;
    };
    if !selection_available(scene, selection) {
        return HeldAppearance::Empty;
    }
    match selection {
        PlayerActiveSelection::Material(key) => HeldAppearance::Material(key),
        PlayerActiveSelection::Equipment(id) => scene
            .state
            .equipment()
            .get_equipment(id)
            .map_or(HeldAppearance::Empty, |r| {
                HeldAppearance::Equipment(r.definition())
            }),
    }
}

/// Only animate admitted excavation or felling with the selected provider.
fn swing_start(scene: &Scene) -> Option<ControlTick> {
    let PlayerActiveSelection::Equipment(selected) = scene.state.logistics().active_selection()?
    else {
        return None;
    };
    match scene.state.player_work().active()? {
        PlayerWork::BlockExcavation { work } if work.equipment() == selected => {
            Some(work.started_at())
        }
        PlayerWork::TreeFelling { work } if work.equipment() == selected => {
            ControlTick::from_simulation_tick(work.started_at())
        }
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
struct Pose {
    walk: f32,
    phase: f32,
    stroke: f32,
    breath: f32,
}

impl Pose {
    fn at(input: &ViewModelInput<'_>, time: f32) -> Self {
        if !input.captured {
            return Self::default();
        }
        let scene = input.scene;
        let tick = scene.state.control_tick().value();
        let velocity = scene
            .state
            .logistics()
            .player()
            .map(|p| p.body().horizontal_velocity());
        let speed = velocity.map_or(0.0, |v| {
            (v.x_nanometers_per_second() as f32).hypot(v.z_nanometers_per_second() as f32) * 1e-9
        });
        let phase = ((tick % 1200) as f32 + input.fraction) * (TAU * 1.6 / 20.0);
        let stroke = swing_start(scene).map_or(0.0, |start| {
            let age = (tick.saturating_sub(start.value()) % 20) as f32 + input.fraction;
            (1.0 - (age * TAU / 20.0).cos()) * 0.5
        });
        Self {
            walk: (speed / 3.0).clamp(0.0, 1.0),
            phase,
            stroke,
            breath: (time * 1.7).sin() * 0.004,
        }
    }

    fn matrix(self, camera: &Camera, aspect: f32, empty: bool) -> Mat4 {
        let (_, right) = camera.ground_axes();
        let forward = camera.forward();
        let up = right.cross(forward).normalize();
        let camera_to_world = Mat4::from_cols(
            right.extend(0.0),
            up.extend(0.0),
            (-forward).extend(0.0),
            camera.position.extend(1.0),
        );
        let sway = self.phase.sin() * self.walk;
        let bob = (self.phase * 2.0).cos() * self.walk;
        let grip = Vec3::new(
            (aspect * 0.20).min(0.34) + sway * 0.018 - self.stroke * 0.06,
            if empty { -0.38 } else { -0.30 } + bob * 0.014 + self.breath - self.stroke * 0.045,
            -0.76 - self.stroke * 0.14,
        );
        let rotation = Quat::from_rotation_x(-self.stroke * 0.78 + bob * 0.018)
            * Quat::from_rotation_z(sway * 0.025 - self.stroke * 0.12);
        camera_to_world * Mat4::from_translation(grip) * Mat4::from_quat(rotation)
    }
}

fn write_floats(destination: &mut [u8], values: impl IntoIterator<Item = f32>) {
    for (bytes, value) in destination.chunks_exact_mut(4).zip(values) {
        bytes.copy_from_slice(&value.to_le_bytes());
    }
}

struct GpuHeld {
    appearance: HeldAppearance,
    mesh: SectionMesh,
    bytes: Vec<u8>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl GpuHeld {
    fn new(device: &wgpu::Device, scene: &Scene, appearance: HeldAppearance) -> Option<Self> {
        let mesh = mesh_held_appearance(&scene.registries, &scene.textures, appearance)?;
        let bytes = mesh.opaque().vertex_bytes();
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("posed first-person vertices"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let indices = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("first-person indices"),
            contents: &mesh.opaque().index_bytes(),
            usage: wgpu::BufferUsages::INDEX,
        });
        Some(Self {
            appearance,
            mesh,
            bytes,
            vertices,
            indices,
        })
    }

    fn pose(&mut self, queue: &wgpu::Queue, transform: Mat4, sky: f32) {
        let light_offset = SURFACE_VERTEX_OFFSETS[1] + 8;
        let normal_offset = SURFACE_VERTEX_OFFSETS[2];
        for (bytes, vertex) in self
            .bytes
            .chunks_exact_mut(SURFACE_VERTEX_STRIDE)
            .zip(self.mesh.opaque().vertices())
        {
            let position = transform.transform_point3(Vec3::from_array(vertex.position()));
            let normal = transform.transform_vector3(Vec3::from_array(vertex.normal()));
            write_floats(&mut bytes[..12], position.to_array());
            write_floats(
                &mut bytes[normal_offset..normal_offset + 12],
                normal.to_array(),
            );
            bytes[light_offset..light_offset + 4].copy_from_slice(&sky.to_le_bytes());
        }
        queue.write_buffer(&self.vertices, 0, &self.bytes);
    }
}

fn depth(device: &wgpu::Device, (width, height): (u32, u32)) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("first-person depth"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

pub struct ViewModelPass<'a> {
    pub frame: &'a FrameInput<'a>,
    pub color: &'a wgpu::TextureView,
    pub size: (u32, u32),
    pub pipeline: &'a wgpu::RenderPipeline,
    pub groups: [&'a wgpu::BindGroup; 3],
}

pub struct ViewModelRenderer {
    cached: RefCell<Option<GpuHeld>>,
    depth: wgpu::TextureView,
}

impl ViewModelRenderer {
    pub fn new(device: &wgpu::Device, size: (u32, u32)) -> Self {
        Self {
            cached: RefCell::new(None),
            depth: depth(device, size),
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        self.depth = depth(device, size);
    }

    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        input: ViewModelPass<'_>,
    ) {
        let Some(view) = &input.frame.viewmodel else {
            return;
        };
        let scene = view.scene;
        if view.menu_open
            || deep_hearth::survival::assess_survival(&scene.registries, &scene.state)
                .map_or(true, |s| s.vitality().parts_per_million() == 0)
        {
            return;
        }
        let appearance = active_appearance(scene);
        let mut cached = self.cached.borrow_mut();
        if cached.as_ref().is_none_or(|m| m.appearance != appearance) {
            *cached = GpuHeld::new(device, scene, appearance);
        }
        let Some(model) = cached.as_mut() else { return };
        let aspect = input.size.0 as f32 / input.size.1 as f32;
        let pose = Pose::at(view, input.frame.time_seconds);
        let transform = pose.matrix(
            input.frame.camera,
            aspect,
            appearance == HeldAppearance::Empty,
        );
        let sky = deep_hearth::world::player_eye_position(&scene.registries, &scene.state).map_or(
            0.0,
            |eye| {
                f32::from(deep_hearth::world::assess_generated_skylight(
                    &scene.registries,
                    &scene.state,
                    eye.containing_voxel(),
                )) / 15.0
            },
        );
        model.pose(queue, transform, sky);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("first-person held item"),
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
                view: &self.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(input.pipeline);
        for (i, group) in input.groups.iter().enumerate() {
            pass.set_bind_group(i as u32, *group, &[]);
        }
        pass.set_vertex_buffer(0, model.vertices.slice(..));
        pass.set_index_buffer(model.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..model.mesh.opaque().indices().len() as u32, 0, 0..1);
    }
}

#[cfg(test)]
#[path = "viewmodel_tests.rs"]
mod tests;
