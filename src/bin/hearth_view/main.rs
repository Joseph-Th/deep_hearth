//! Desktop block-world viewer adapter.
//!
//! Creates a natural world through production generation operations, meshes it with the
//! renderer-neutral `meshing` owner, and draws it with the authored WGSL shader set. The viewer
//! previews state without advancing it by default; opt-in live play uses canonical simulation control.

#![forbid(unsafe_code)]

mod args;
mod camera;
mod capture;
mod crafting;
mod daylight;
mod feedback;
mod hud;
mod icons;
mod live;
mod pipelines;
mod precipitation;
mod renderer;
mod save_browser;
#[path = "../save_loading.rs"]
mod save_loading;
#[path = "../save_publication.rs"]
mod save_publication;
mod scene;
mod smoke;
mod viewmodel;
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
    if let Some(destination) = &options.save_to {
        if destination.exists() {
            return Err(format!(
                "save destination already exists: {}",
                destination.display()
            ));
        }
        if options.screenshot.as_ref() == Some(destination) {
            return Err("screenshot and save destinations must differ".to_owned());
        }
    }
    let scene = Scene::generate(&options)?;
    let camera = initial_camera(&scene, &options);
    let live = scene.live.then(|| {
        let mut live = live::Live::with_menu(options.menu, options.reference_filter.as_deref());
        if options.browse_saves {
            live.open_save_browser(std::path::Path::new("saves"));
        }
        live
    });
    let scene = match &options.screenshot {
        Some(path) => {
            let daylight = Daylight::for_scene(&scene, scene.day_fraction());
            let hud = live
                .as_ref()
                .map(|live| hud::Hud::project(&scene, &camera, live, false));
            let input = FrameInput {
                scene: &scene,
                camera: &camera,
                daylight: &daylight,
                time_seconds: options.animation_time,
                frame_index: 0,
                hud: hud.as_ref(),
                viewmodel: live
                    .as_ref()
                    .map(|live| viewmodel::ViewModelInput::new(&scene, live, false)),
            };
            capture::render_to_file(
                &scene,
                &input,
                (options.width, options.height),
                path,
                options.benchmark_frames,
                options.load.is_some(),
            )?;
            eprintln!("wrote {}", path.display());
            scene
        }
        None => window::run(scene, camera, live)?,
    };
    if let Some(path) = &options.save_to {
        publish_save(&scene, path)?;
    }
    Ok(())
}

fn publish_save(scene: &Scene, path: &std::path::Path) -> Result<(), String> {
    use deep_hearth::persistence::{SaveEnvelope, validate_persistable_state};
    validate_persistable_state(&scene.registries, &scene.state)
        .map_err(|e| format!("cannot save invalid state: {e}"))?;
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state))
        .map_err(|e| e.to_string())?;
    save_publication::publish_new_save(path, &bytes)?;
    eprintln!("saved {}", path.display());
    Ok(())
}

/// A checkpoint names the actual authoritative control frame. Separate
/// sessions and repeated saves at the same frame cannot replace one another.
fn publish_checkpoint(
    scene: &Scene,
    directory: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let tick = scene.state.control_tick().value();
    for suffix in 1..=128 {
        let destination = directory.join(format!("checkpoint-{tick}-{suffix}.sav"));
        if destination
            .try_exists()
            .map_err(|e| format!("cannot inspect checkpoint path: {e}"))?
        {
            continue;
        }
        // Publication itself is atomic and refuses replacement even if a
        // different process claims the chosen name after the existence check.
        publish_save(scene, &destination)?;
        return Ok(destination);
    }
    Err("all 128 checkpoint names at this control tick are occupied".to_owned())
}

fn initial_camera(scene: &Scene, options: &Options) -> Camera {
    if let Some(gallery) = options.gallery {
        use deep_hearth::meshing::ModelGallery;
        let (position, pitch) = match gallery {
            ModelGallery::Kobolds => (Vec3::new(0.0, 1.62, -3.4), -5.0_f32),
            ModelGallery::Machines(5) => (Vec3::new(0.0, 2.4, -4.0), -18.0_f32),
            ModelGallery::Machines(_) => (Vec3::new(0.0, 3.3, -4.6), -20.0_f32),
            ModelGallery::Storage(_) | ModelGallery::Energy(_) => {
                (Vec3::new(0.0, 2.8, -4.0), -20.0_f32)
            }
            ModelGallery::Materials(_) => (Vec3::new(0.0, 2.25, -2.35), -25.0_f32),
            ModelGallery::Structures => (Vec3::new(0.0, 3.3, -5.0), -19.0_f32),
            ModelGallery::Utilities => (Vec3::new(0.0, 1.65, -2.5), -18.0_f32),
            ModelGallery::Tools | ModelGallery::Variants => (Vec3::new(0.0, 2.2, -3.0), -15.0_f32),
        };
        return Camera {
            position: position + Vec3::new(options.offset_x, 0.0, options.offset_z),
            yaw: 0.0,
            pitch: pitch.to_radians(),
        };
    }
    let eye = Vec3::from(scene.spawn_eye());
    if options.play {
        return Camera {
            position: eye,
            yaw: options.yaw_degrees.to_radians(),
            pitch: options.pitch_degrees.to_radians(),
        };
    }
    Camera {
        position: eye + Vec3::new(options.offset_x, options.rise, options.offset_z),
        yaw: options.yaw_degrees.to_radians(),
        pitch: options.pitch_degrees.to_radians(),
    }
}
