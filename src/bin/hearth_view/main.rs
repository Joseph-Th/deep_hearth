//! Desktop block-world viewer adapter.
//!
//! Creates a natural world through production generation operations, meshes it with the
//! renderer-neutral `meshing` owner, and draws it with the authored WGSL shader set. The viewer
//! never mutates simulation state; it only chooses a display tick for daylight and seasons.

#![forbid(unsafe_code)]

mod args;
mod camera;
mod capture;
mod daylight;
mod pipelines;
mod renderer;
mod scene;
mod window;

use std::process::ExitCode;

use glam::Vec3;

use args::{Options, Parsed};
use camera::Camera;
use daylight::Daylight;
use renderer::FrameInput;
use scene::Scene;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hearth-view: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let options = match args::parse(std::env::args().skip(1))? {
        Parsed::Run(options) => options,
        Parsed::Help => {
            println!("{}", args::USAGE);
            return Ok(());
        }
    };
    if let (Some(source), Some(destination)) = (&options.load, &options.screenshot) {
        if std::fs::canonicalize(source)
            .ok()
            .is_some_and(|source| std::fs::canonicalize(destination).ok().as_ref() == Some(&source))
        {
            return Err("screenshot destination is the loaded save".to_owned());
        }
    }
    let scene = Scene::generate(&options)?;
    let camera = initial_camera(&scene, &options);
    match &options.screenshot {
        Some(path) => {
            let daylight = Daylight::at(scene.day_fraction());
            let input = FrameInput {
                camera: &camera,
                daylight: &daylight,
                time_seconds: options.animation_time,
                frame_index: 0,
            };
            capture::render_to_file(
                &scene,
                &input,
                (options.width, options.height),
                path,
                options.benchmark_frames,
            )?;
            eprintln!("wrote {}", path.display());
            Ok(())
        }
        None => window::run(scene, camera),
    }
}

fn initial_camera(scene: &Scene, options: &Options) -> Camera {
    if let Some(gallery) = options.gallery {
        use deep_hearth::meshing::ModelGallery;
        let (position, pitch) = match gallery {
            ModelGallery::Kobolds => (Vec3::new(0.0, 1.62, -3.4), -5.0_f32),
            ModelGallery::Machines(5) => (Vec3::new(0.0, 2.6, -3.7), -30.0_f32),
            ModelGallery::Machines(_) => (Vec3::new(0.0, 3.7, -4.1), -30.0_f32),
            ModelGallery::Storage(_) | ModelGallery::Energy(_) => {
                (Vec3::new(0.0, 3.0, -3.4), -28.0_f32)
            }
            ModelGallery::Materials(_) => (Vec3::new(0.0, 2.85, -2.85), -30.0_f32),
            ModelGallery::Structures => (Vec3::new(0.0, 3.0, -3.4), -25.0_f32),
            ModelGallery::Utilities => (Vec3::new(0.0, 1.8, -2.3), -26.0_f32),
            ModelGallery::Tools | ModelGallery::Variants => {
                (Vec3::new(0.0, 2.35, -3.25), -13.0_f32)
            }
        };
        return Camera {
            position: position + Vec3::new(options.offset_x, 0.0, options.offset_z),
            yaw: 0.0,
            pitch: pitch.to_radians(),
        };
    }
    let eye = Vec3::from(scene.spawn_eye());
    Camera {
        position: eye + Vec3::new(options.offset_x, options.rise, options.offset_z),
        yaw: options.yaw_degrees.to_radians(),
        pitch: options.pitch_degrees.to_radians(),
    }
}
