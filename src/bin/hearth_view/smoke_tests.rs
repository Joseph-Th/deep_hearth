//! Deterministic combustion particle presentation contracts.

use super::*;
fn source(level: u8, combustion: bool) -> ModelLight {
    ModelLight {
        position: [0.5, 0.29, 0.5],
        level,
        combustion,
        wind: [0.0; 2],
    }
}
#[test]
fn smoke_is_finite_deterministic_sorted_and_charge_dependent() {
    let camera = Vec3::new(0.0, 1.0, -3.0);
    let sample = |sources: &[ModelLight], time| particles(sources, time, camera, 1.0);
    assert!(sample(&[source(0, true), source(7, false)], 0.0).is_empty());
    let bright = sample(&[source(7, true)], 2.0);
    assert_eq!(bright.len(), PARTICLES_PER_SOURCE);
    assert_eq!(bright, sample(&[source(7, true)], 2.0));
    assert_ne!(bright, sample(&[source(7, true)], 2.1));
    let dim = sample(&[source(1, true)], 2.0);
    assert!(
        dim.iter().map(|p| p.color[3]).sum::<f32>()
            < bright.iter().map(|p| p.color[3]).sum::<f32>()
    );
    assert_eq!(
        instance_bytes(&bright).len(),
        PARTICLES_PER_SOURCE * INSTANCE_BYTES as usize
    );
    assert!(bright.iter().all(
        |p| p.center_age.iter().all(|v| v.is_finite()) && (0.0..1.0).contains(&p.center_age[3])
    ));
    assert!(bright.windows(2).all(|p| {
        let dist = |p: &Particle| {
            Vec3::from_array([p.center_age[0], p.center_age[1], p.center_age[2]])
                .distance_squared(camera)
        };
        dist(&p[0]) >= dist(&p[1])
    }));
    assert!(particles(&[source(7, true)], 0.0, Vec3::splat(100.0), 1.0).is_empty());
}

#[test]
fn smoke_drift_follows_the_source_wind_and_vanishes_in_calm_air() {
    let camera = Vec3::ZERO;
    let calm = source(7, true);
    let east = ModelLight {
        wind: [1.65, 0.0],
        ..calm
    };
    let west = ModelLight {
        wind: [-1.65, 0.0],
        ..calm
    };
    let center = |light: ModelLight| {
        particles(&[light], 2.0, camera, 1.0)
            .iter()
            .map(|p| p.center_age[0])
            .sum::<f32>()
            / PARTICLES_PER_SOURCE as f32
    };
    assert!(center(east) > center(calm) + 0.8);
    assert!(center(west) < center(calm) - 0.8);
}
