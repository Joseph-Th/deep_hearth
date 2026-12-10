//! HUD compass and bitmap text projection contracts.

use super::*;

#[test]
fn bitmap_font_covers_every_printable_ascii_character() {
    use std::collections::BTreeMap;
    let mut patterns = BTreeMap::new();
    for c in ' '..='~' {
        if c.is_ascii_lowercase() {
            assert_eq!(glyph(c), glyph(c.to_ascii_uppercase()));
            continue;
        }
        let rows = glyph(c);
        assert!(
            rows.iter().all(|row| *row <= 31),
            "{c:?} exceeds five pixels"
        );
        assert_eq!(rows == [0; 7], c == ' ', "{c:?} has incorrect visibility");
        assert!(
            patterns.insert(rows, c).is_none(),
            "{c:?} duplicates an earlier glyph"
        );
    }
    assert_eq!(glyph('\u{FFFD}'), glyph('?'));
}

#[test]
fn compass_matches_world_axes_and_wraps() {
    for (yaw, expected) in [
        (0.0_f32, 180),
        (90.0, 90),
        (180.0, 0),
        (-90.0, 270),
        (180.1, 0),
        (540.0, 0),
    ] {
        assert_eq!(compass_bearing(yaw.to_radians()), expected);
    }
}
