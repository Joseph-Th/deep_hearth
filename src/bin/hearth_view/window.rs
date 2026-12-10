//! Interactive window: free-fly camera over the generated scene with a live day cycle.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use glam::Vec3;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::camera::Camera;
use crate::capture::{instance, request_device};
use crate::daylight::{Daylight, DisplayClock};
use crate::hud::Hud;
use crate::live::Live;
use crate::renderer::{FrameInput, Renderer};
use crate::scene::Scene;
use crate::viewmodel::ViewModelInput;

const WALK_SPEED: f32 = 9.0;
const FAST_MULTIPLIER: f32 = 5.0;
/// Displayed hours per real second while time runs.
const HOURS_PER_SECOND: f64 = 0.5;

struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
}

struct App {
    scene: Scene,
    clock: DisplayClock,
    camera: Camera,
    gpu: Option<Gpu>,
    keys: HashSet<KeyCode>,
    started: Instant,
    last_frame: Instant,
    frame: u32,
    mouse_captured: bool,
    time_running: bool,
    error: Option<String>,
    live: Option<Live>,
}

pub fn run(scene: Scene, camera: Camera, live: Option<Live>) -> Result<Scene, String> {
    let event_loop =
        EventLoop::new().map_err(|error| format!("cannot open event loop: {error}"))?;
    let mut app = App {
        clock: DisplayClock::new(scene.day_fraction()),
        live,
        scene,
        camera,
        gpu: None,
        keys: HashSet::new(),
        started: Instant::now(),
        last_frame: Instant::now(),
        frame: 0,
        mouse_captured: false,
        time_running: false,
        error: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| format!("event loop failed: {error}"))?;
    app.error.map_or(Ok(app.scene), Err)
}

fn create_gpu(event_loop: &ActiveEventLoop, scene: &Scene) -> Result<Gpu, String> {
    let attributes = Window::default_attributes()
        .with_title("Deep Hearth")
        .with_inner_size(winit::dpi::LogicalSize::new(1600.0, 900.0));
    let window = Arc::new(
        event_loop
            .create_window(attributes)
            .map_err(|error| format!("cannot create window: {error}"))?,
    );
    let instance = instance();
    let surface = instance
        .create_surface(Arc::clone(&window))
        .map_err(|error| format!("cannot create surface: {error}"))?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: Some(&surface),
        apply_limit_buckets: false,
    }))
    .map_err(|error| format!("no GPU adapter for this window: {error}"))?;
    let (device, queue) = request_device(&adapter)?;
    let size = window.inner_size();
    let mut config = surface
        .get_default_config(&adapter, size.width.max(1), size.height.max(1))
        .ok_or("window surface is not supported by the adapter")?;
    let formats = surface.get_capabilities(&adapter).formats;
    if let Some(format) = formats.iter().copied().find(wgpu::TextureFormat::is_srgb) {
        config.format = format;
    }
    config.present_mode = wgpu::PresentMode::AutoVsync;
    surface.configure(&device, &config);
    let renderer = Renderer::new(
        device,
        queue,
        config.format,
        (config.width, config.height),
        scene,
    )?;
    Ok(Gpu {
        window,
        surface,
        config,
        renderer,
    })
}

impl App {
    fn set_mouse_capture(&mut self, captured: bool) {
        let Some(gpu) = &self.gpu else { return };
        let grabbed = !captured
            || gpu.window.set_cursor_grab(CursorGrabMode::Locked).is_ok()
            || gpu.window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
        if !captured {
            let _ = gpu.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.mouse_captured = captured && grabbed;
        gpu.window.set_cursor_visible(!self.mouse_captured);
        if !self.mouse_captured {
            self.keys.clear();
            if let Some(live) = &mut self.live {
                live.release();
            }
        }
    }

    fn key(&mut self, event: &KeyEvent, event_loop: &ActiveEventLoop) {
        let PhysicalKey::Code(code) = event.physical_key else {
            return;
        };
        if event.state == ElementState::Released {
            self.keys.remove(&code);
            return;
        }
        self.keys.insert(code);
        if event.repeat {
            return;
        }
        if let Some(live) = &mut self.live
            && let Some(text) = &event.text
        {
            live.save_browser_text(text);
        }
        if self.checkpoint_key(code) {
            return;
        }
        if let Some(live) = &mut self.live {
            if code == KeyCode::Escape && live.menu_open() {
                live.close_menu();
                return;
            }
            if code != KeyCode::Escape {
                if !self.mouse_captured && !live.menu_open() && crate::live::is_combat_key(code) {
                    return;
                }
                if live.catalog_editing()
                    && let Some(text) = &event.text
                {
                    live.catalog_text(text);
                }
                live.key(&mut self.scene, code);
                if live.menu_open() {
                    self.set_mouse_capture(false);
                }
                return;
            }
        }
        match code {
            KeyCode::Escape if self.mouse_captured => self.set_mouse_capture(false),
            KeyCode::Escape => event_loop.exit(),
            KeyCode::BracketLeft => self.clock.shift_hours(-0.5),
            KeyCode::BracketRight => self.clock.shift_hours(0.5),
            KeyCode::KeyT => self.time_running = !self.time_running,
            _ => {}
        }
    }

    fn checkpoint_key(&mut self, code: KeyCode) -> bool {
        if self.live.is_none() {
            return false;
        }
        if self.live.as_ref().is_some_and(Live::save_browser_open) {
            if let Some(path) = self
                .live
                .as_mut()
                .and_then(|live| live.save_browser_key(code))
            {
                self.restore_path(path);
            }
            return true;
        }
        match code {
            KeyCode::F8 => {
                self.set_mouse_capture(false);
                if let Some(live) = &mut self.live {
                    live.open_save_browser(std::path::Path::new("saves"));
                }
                true
            }
            KeyCode::F5 => {
                self.set_mouse_capture(false);
                if let Some(live) = &mut self.live {
                    live.checkpoint(&self.scene, std::path::Path::new("saves"));
                }
                true
            }
            KeyCode::F9 => {
                self.restore_checkpoint();
                true
            }
            _ => {
                let cancelled = self
                    .live
                    .as_mut()
                    .is_some_and(Live::cancel_checkpoint_restore);
                cancelled && code == KeyCode::Escape
            }
        }
    }

    fn restore_checkpoint(&mut self) {
        self.set_mouse_capture(false);
        let Some(path) = self
            .live
            .as_mut()
            .and_then(Live::request_checkpoint_restore)
        else {
            return;
        };
        self.restore_path(path);
    }

    fn restore_path(&mut self, path: std::path::PathBuf) {
        self.set_mouse_capture(false);
        match self.prepare_checkpoint(&path) {
            Ok((scene, renderer)) => {
                self.camera.position = Vec3::from_array(scene.spawn_eye());
                self.clock = DisplayClock::new(scene.day_fraction());
                self.scene = scene;
                if let Some(gpu) = &mut self.gpu {
                    gpu.renderer = renderer;
                }
                if let Some(live) = &mut self.live {
                    live.checkpoint_restored(path);
                }
            }
            Err(error) => {
                eprintln!("checkpoint restore failed: {error}");
                if let Some(live) = &mut self.live {
                    live.notice = format!("Restore failed: {error}");
                }
            }
        }
        self.last_frame = Instant::now();
    }

    fn prepare_checkpoint(&self, path: &std::path::Path) -> Result<(Scene, Renderer), String> {
        let gpu = self.gpu.as_ref().ok_or("window renderer unavailable")?;
        let scene = self.scene.restore_checkpoint(path)?;
        // Build the new renderer against the existing device/surface before
        // replacing either old scene or old renderer. Load errors are recoverable.
        let renderer = Renderer::new(
            gpu.renderer.device.clone(),
            gpu.renderer.queue.clone(),
            gpu.config.format,
            (gpu.config.width, gpu.config.height),
            &scene,
        )?;
        Ok((scene, renderer))
    }

    fn movement(&self) -> Vec3 {
        let (forward, right) = self.camera.ground_axes();
        let bindings = [
            (KeyCode::KeyW, forward),
            (KeyCode::KeyS, -forward),
            (KeyCode::KeyD, right),
            (KeyCode::KeyA, -right),
            (KeyCode::Space, Vec3::Y),
            (KeyCode::KeyC, -Vec3::Y),
        ];
        bindings
            .iter()
            .filter(|(key, _)| self.keys.contains(key))
            .map(|(_, direction)| *direction)
            .sum::<Vec3>()
            .normalize_or_zero()
    }

    fn advance_frame(&mut self, elapsed: f64) -> Result<(), String> {
        if let Some(live) = &mut self.live {
            if let Some(changes) = live.advance(
                &mut self.scene,
                &mut self.camera,
                &self.keys,
                elapsed,
                self.mouse_captured,
            )? {
                if let Some(gpu) = &mut self.gpu {
                    gpu.renderer.refresh_live(&self.scene, changes)?;
                }
            }
            return Ok(());
        }
        let fast =
            self.keys.contains(&KeyCode::ShiftLeft) || self.keys.contains(&KeyCode::ShiftRight);
        let speed = WALK_SPEED * if fast { FAST_MULTIPLIER } else { 1.0 };
        self.camera.position += self.movement() * speed * elapsed.min(0.1) as f32;
        if self.time_running {
            self.clock.shift_hours(HOURS_PER_SECOND * elapsed);
        }
        Ok(())
    }

    fn mouse(&mut self, state: ElementState, button: MouseButton) {
        if self.mouse_captured {
            if let Some(live) = &mut self.live {
                live.mouse(button, state == ElementState::Pressed);
            }
        } else if state == ElementState::Pressed
            && button == MouseButton::Left
            && self.live.as_ref().is_none_or(|live| !live.menu_open())
        {
            if let Some(live) = &mut self.live {
                live.cancel_checkpoint_restore();
            }
            self.set_mouse_capture(true);
        }
    }

    fn redraw(&mut self) {
        let now = Instant::now();
        let elapsed = (now - self.last_frame).as_secs_f64();
        self.last_frame = now;
        if let Err(error) = self.advance_frame(elapsed) {
            self.error = Some(error);
            return;
        }
        let Some(gpu) = &mut self.gpu else { return };
        let texture = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let hud = self
            .live
            .as_ref()
            .map(|live| Hud::project(&self.scene, &self.camera, live, self.mouse_captured));
        let daylight = Daylight::for_scene(
            &self.scene,
            if self.scene.live {
                self.scene.day_fraction()
            } else {
                self.clock.day_fraction()
            },
        );
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        gpu.renderer.render(
            &view,
            &FrameInput {
                scene: &self.scene,
                camera: &self.camera,
                daylight: &daylight,
                time_seconds: (now - self.started).as_secs_f32(),
                frame_index: self.frame,
                hud: hud.as_ref(),
                viewmodel: self
                    .live
                    .as_ref()
                    .map(|live| ViewModelInput::new(&self.scene, live, self.mouse_captured)),
            },
        );
        gpu.renderer.queue.present(texture);
        self.frame = self.frame.wrapping_add(1);
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        match create_gpu(event_loop, &self.scene) {
            Ok(gpu) => {
                self.gpu = Some(gpu);
                self.last_frame = Instant::now();
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu
                    && size.width > 0
                    && size.height > 0
                {
                    gpu.config.width = size.width;
                    gpu.config.height = size.height;
                    gpu.surface.configure(&gpu.renderer.device, &gpu.config);
                    gpu.renderer.resize((size.width, size.height));
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(&event, event_loop),
            WindowEvent::MouseInput { state, button, .. } => self.mouse(state, button),
            WindowEvent::Focused(false) => {
                self.keys.clear();
                self.set_mouse_capture(false);
                if let Some(live) = &mut self.live {
                    live.cancel_checkpoint_restore();
                }
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                if self.error.is_some() {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self.mouse_captured
        {
            self.camera.look(delta.0 as f32, delta.1 as f32);
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(gpu) = &self.gpu {
            gpu.window.request_redraw();
        }
    }
}
