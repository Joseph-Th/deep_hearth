//! Falling weather follows world truth and the visual clock without modifying gameplay.

use super::*;
use crate::{args::Options, camera::Camera, daylight::Daylight, scene::Scene};

#[test]
fn particles_are_bounded_world_anchored_and_deterministic() {
    let scene = Scene::generate(&Options {
        seed: 4,
        play: true,
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    let position = Vec3::from_array(scene.spawn_eye());
    let camera = Camera {
        position,
        yaw: 0.0,
        pitch: 0.0,
    };
    let daylight = Daylight::at(scene.day_fraction());
    let frame = FrameInput {
        scene: &scene,
        camera: &camera,
        daylight: &daylight,
        time_seconds: 1.0,
        frame_index: 0,
        hud: None,
        viewmodel: None,
    };
    let rain = FallStyle::for_weather(Precipitation::Rain).unwrap();
    let downpour = FallStyle::for_weather(Precipitation::Downpour).unwrap();
    let snow = FallStyle::for_weather(Precipitation::Snow).unwrap();
    assert!(FallStyle::for_weather(Precipitation::Dry).is_none());
    let snapshot = || {
        serde_json::to_vec(&deep_hearth::persistence::SaveEnvelope::new(
            &scene.registries,
            &scene.state,
        ))
        .unwrap()
    };
    let before = snapshot();
    let first = falling_particles(&frame, rain, Vec3::ZERO);
    assert!(!first.is_empty());
    assert_eq!(first, falling_particles(&frame, rain, Vec3::ZERO));
    let next = FrameInput {
        time_seconds: 1.05,
        ..frame
    };
    assert_ne!(first, falling_particles(&next, rain, Vec3::ZERO));
    let turned = Camera {
        position,
        yaw: 1.4,
        pitch: 0.6,
    };
    let a = falling_particles(&next, rain, Vec3::ZERO);
    let rotated = FrameInput {
        camera: &turned,
        ..next
    };
    let b = falling_particles(&rotated, rain, Vec3::ZERO);
    assert_eq!(
        a.iter().map(|p| p.center_age).collect::<Vec<_>>(),
        b.iter().map(|p| p.center_age).collect::<Vec<_>>()
    );
    let heavy = falling_particles(&rotated, downpour, Vec3::ZERO);
    assert!(heavy.len() > a.len() && heavy.len() <= MAX_PARTICLES);
    let flakes = falling_particles(&rotated, snow, Vec3::ZERO);
    assert!(!flakes.is_empty() && flakes.iter().all(|p| p.center_age[3] == -2.0));
    assert!(
        flakes
            .iter()
            .all(|p| p.size_rotation_seed[0] == p.size_rotation_seed[1])
    );
    assert!(a.iter().all(|p| p.center_age[3] == -1.0));
    let windy = falling_particles(
        &rotated,
        rain,
        wind_vector(WindCondition::Gusting, Some(WindDirection::East)),
    );
    assert_ne!(a, windy);
    for p in a.iter().chain(&heavy).chain(&flakes).chain(&windy) {
        let center = Vec3::from_slice(&p.center_age[..3]);
        assert!(
            center.is_finite()
                && has_open_sky(
                    &scene.registries,
                    &scene.state,
                    world_cell(scene.origin, center).unwrap()
                )
        );
    }
    let absent = Camera {
        position: position + Vec3::X * 1000.0,
        ..turned
    };
    let outside = FrameInput {
        camera: &absent,
        ..rotated
    };
    assert!(falling_particles(&outside, downpour, Vec3::ZERO).is_empty());
    assert_eq!(snapshot(), before);
}
