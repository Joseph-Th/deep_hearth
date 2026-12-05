//! Adapter time-of-day tests use explicit frame intervals, not wall time.

use super::*;

#[test]
fn fractional_frames_accumulate_and_match_one_whole_interval() {
    let mut frames = DisplayClock::new(0.25);
    let mut whole = DisplayClock::new(0.25);
    for _ in 0..144 {
        frames.shift_hours(0.5 / 144.0);
    }
    whole.shift_hours(0.5);
    assert!((frames.day_fraction() - whole.day_fraction()).abs() < 1e-7);
    assert_ne!(
        Daylight::at(frames.day_fraction()).to_sun,
        Daylight::at(0.25).to_sun
    );
}

#[test]
fn display_clock_wraps_in_both_directions() {
    let mut clock = DisplayClock::new(0.0);
    clock.shift_hours(-0.5);
    assert!((clock.day_fraction() - 23.5 / 24.0).abs() < 1e-7);
    clock.shift_hours(0.5);
    assert_eq!(clock.day_fraction(), 0.0);
}

#[test]
fn twilight_outlasts_direct_sun_and_night_has_no_solar_radiance() {
    let noon = Daylight::at(0.375);
    assert!(noon.sun_intensity > 0.6);
    assert_eq!(noon.night, 0.0);
    let twilight = Daylight::at(0.765);
    assert_eq!(twilight.sun_intensity, 0.0);
    assert!(twilight.night > 0.0 && twilight.night < 1.0);
    // The warm shift is relative to the blue daytime palette, not a requirement
    // for every point around the horizon to turn orange.
    assert!(twilight.horizon.x * noon.horizon.z > noon.horizon.x * twilight.horizon.z);
    let midnight = Daylight::at(0.875);
    assert_eq!(midnight.night, 1.0);
    assert_eq!(midnight.sun_intensity, 0.0);
    assert_eq!(midnight.sun_color, Vec3::ZERO);
    assert!(midnight.zenith.z > midnight.zenith.x);
    assert!(midnight.exposure > noon.exposure);
    for i in 0..=96 {
        let day = Daylight::at(i as f32 / 96.0);
        assert!((day.to_sun.length() - 1.0).abs() < 1e-5);
        assert!((0.0..=1.0).contains(&day.night));
        assert!(day.zenith.is_finite() && day.horizon.is_finite() && day.exposure.is_finite());
    }
}
