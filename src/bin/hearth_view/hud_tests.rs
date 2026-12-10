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
fn menu_row_fitting_keeps_last_glyph_and_reveals_long_selected_labels() {
    for count in 1..=MENU_ROW_MAX_CHARS {
        let label = "X".repeat(count);
        let lines = menu_row_lines(&label, false);
        assert_eq!(lines, [label.as_str()]);
        assert!(6.0 * menu_row_scale(count) * count as f32 <= MENU_ROW_WIDTH + 0.001);
    }
    let prefix = "long input description ".repeat(6);
    let label = format!("{prefix}| ready");
    let compact = menu_row_lines(&label, false);
    assert_eq!(compact.len(), 1);
    assert!(compact[0].ends_with("..."));
    let selected = menu_row_lines(&label, true);
    assert_eq!(selected.len(), 2);
    assert!(selected[1].ends_with("| ready"));
    assert_eq!(selected.join(" "), label);
    assert!(
        selected
            .iter()
            .all(|line| line.chars().count() <= MENU_ROW_MAX_CHARS)
    );
    let long = "X".repeat(MENU_ROW_MAX_CHARS * 3);
    let selected = menu_row_lines(&long, true);
    assert_eq!(selected.len(), 2);
    assert!(selected[1].ends_with("..."));
}

#[test]
fn notices_wrap_at_the_available_width_and_keep_action_guidance() {
    let label = "Placement intersects your body; stand outside destination and select a clear supported cell";
    for width in [48, 76, 86, 96] {
        let lines = fitted_lines(label, width, true);
        assert_eq!(lines.join(" "), label);
        assert!(lines.iter().all(|line| line.chars().count() <= width));
    }
    let label = "X".repeat(250);
    let lines = fitted_lines(&label, 48, true);
    assert_eq!(lines.len(), 2);
    assert!(lines[1].ends_with("..."));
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
