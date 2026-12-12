//! Small adapter-owned first-person HUD. It displays canonical actor projections, not inventory copies.

use crate::camera::Camera;
use crate::crafting::Menu;
use crate::feedback::{self, Target, Work};
use crate::icons::{Icon, SIDE, Thumbnail};
use crate::live::{Live, selection_available, selection_name};
use crate::scene::Scene;
use deep_hearth::core::time::{DayPhase, Season};
use deep_hearth::world::{Precipitation, WindCondition, WindDirection, assess_player_weather};
use std::rc::Rc;

struct Entry {
    label: String,
    icon: Option<Rc<Thumbnail>>,
    outputs: Vec<Rc<Thumbnail>>,
    depleted: bool,
}

impl Entry {
    fn new(scene: &Scene, label: String, icon: Option<Icon>) -> Self {
        let outputs = match icon {
            Some(Icon::Recipe(process)) => scene
                .registries
                .crafting()
                .get_manual(process)
                .map(|definition| {
                    definition
                        .outputs()
                        .iter()
                        .map(|out| scene.icons.get(scene, Icon::Material(out.commodity())))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        Self {
            label,
            icon: icon.map(|i| scene.icons.get(scene, i)),
            outputs,
            depleted: false,
        }
    }
}

pub struct Hud {
    slots: Vec<Entry>,
    active: usize,
    reserves: [u8; 4],
    wetness_ppm: u32,
    environment: Environment,
    load: String,
    inventory: Option<(Menu, usize, Vec<Entry>)>,
    local_filter: Option<String>,
    save_browser: Option<crate::save_browser::BrowserView>,
    message: String,
    paused: bool,
    target: Option<Target>,
    highlight: Option<deep_hearth::meshing::SurfaceMesh>,
    work: Option<Work>,
    work_heat_warning: Option<String>,
    work_can_cancel: bool,
    accelerated_work: bool,
    completion: Option<String>,
    melee: Option<String>,
}

impl Hud {
    pub fn highlight(&self) -> Option<&deep_hearth::meshing::SurfaceMesh> {
        self.highlight.as_ref()
    }

    pub fn project(scene: &Scene, camera: &Camera, live: &Live, captured: bool) -> Self {
        let reserves = deep_hearth::survival::assess_survival(&scene.registries, &scene.state)
            .map_or([0; 4], |s| {
                let (food, water) = s.reserve_percentages(&scene.registries);
                [
                    (s.vitality().parts_per_million() / 10_000) as u8,
                    food,
                    water,
                    (s.thermal_comfort_ppm() / 10_000) as u8,
                ]
            });
        let load = deep_hearth::logistics::assess_player_carrying(&scene.state).map_or_else(
            String::new,
            |c| {
                format!(
                    "LOAD {:.1}/{:.1} KG",
                    c.stored().milligrams() as f64 / 1_000_000.0,
                    c.capacity().milligrams() as f64 / 1_000_000.0
                )
            },
        );
        let inventory = live.menu().map(|menu| {
            let rows = if menu == Menu::Inventory {
                live.visible_inventory_rows(scene)
                    .into_iter()
                    .map(|row| Entry::new(scene, row.label, Icon::selection(scene, row.selection)))
                    .collect()
            } else {
                live.craft_rows(scene, menu)
                    .into_iter()
                    .enumerate()
                    .map(|(index, row)| {
                        // Only visible catalog rows need thumbnails; the full definition
                        // list can be considerably larger than the local action list.
                        let start = live.cursor().saturating_sub(8);
                        let icon = (!menu.is_reference() || (start..start + 10).contains(&index))
                            .then_some(row.icon);
                        Entry::new(scene, row.label, icon)
                    })
                    .collect()
            };
            (menu, live.cursor(), rows)
        });
        let slots = scene
            .state
            .logistics()
            .quick_access_slots()
            .map(|(_, selection)| {
                selection.map_or_else(
                    || Entry::new(scene, "Empty".to_owned(), None),
                    |s| {
                        let mut entry =
                            Entry::new(scene, selection_name(scene, s), Icon::selection(scene, s));
                        entry.depleted = !selection_available(scene, s);
                        if entry.depleted {
                            entry.label = format!("{} (DEPLETED)", entry.label);
                        }
                        entry
                    },
                )
            })
            .collect();
        let target = if live.menu_open() {
            None
        } else {
            feedback::target(scene, camera)
        };
        let highlight = target.as_ref().and_then(|t| feedback::highlight(scene, t));
        let work = feedback::work(scene);
        let work_heat_warning = work
            .as_ref()
            .and_then(|work| feedback::work_heat_warning(scene, work));
        Self {
            slots,
            active: scene.state.logistics().active_quick_access_slot().index(),
            reserves,
            wetness_ppm: scene
                .state
                .survival()
                .player()
                .map_or(0, |player| player.wetness_ppm()),
            environment: Environment::project(scene, camera),
            load,
            inventory,
            local_filter: live.local_filter().map(str::to_owned),
            save_browser: live.save_browser_view(),
            message: live
                .watch_label(scene)
                .unwrap_or_else(|| live.notice.clone()),
            paused: !captured,
            target,
            highlight,
            work,
            work_heat_warning,
            work_can_cancel: scene
                .state
                .player_work()
                .active()
                .is_some_and(deep_hearth::labor::player_work_can_cancel),
            accelerated_work: live.accelerated_work(),
            completion: live.completion(scene).map(str::to_owned),
            melee: feedback::melee_status(scene),
        }
    }
}

struct Environment {
    date: String,
    phase: DayPhase,
    clock: String,
    weather: Option<(i32, WindCondition, Option<WindDirection>, Precipitation)>,
    bearing: u16,
    traction_percent: Option<u32>,
}

impl Environment {
    fn project(scene: &Scene, camera: &Camera) -> Self {
        let calendar = scene.registries.core().calendar();
        let tick = scene.state.tick();
        let date = calendar.date_at(tick);
        let minutes =
            (u128::from(date.day_tick()) * 1440 / u128::from(calendar.ticks_per_day())) as u16;
        let season = match date.season() {
            Season::Spring => "SPRING",
            Season::Summer => "SUMMER",
            Season::Autumn => "AUTUMN",
            Season::Winter => "WINTER",
        };
        Self {
            date: format!("{season} {}/{} Y{}", date.month(), date.day(), date.year()),
            phase: calendar.day_phase_at(tick),
            clock: format!("{:02}:{:02} SINCE DAWN", minutes / 60, minutes % 60),
            weather: assess_player_weather(&scene.registries, &scene.state).map(|weather| {
                let celsius = (i64::from(weather.ambient_temperature().millikelvin()) - 273_150)
                    as f32
                    / 1000.0;
                (
                    celsius.round() as i32,
                    weather.wind(),
                    weather.wind_direction(),
                    weather.precipitation(),
                )
            }),
            bearing: compass_bearing(camera.yaw),
            traction_percent: deep_hearth::logistics::assess_player_ground_traction(
                &scene.registries,
                &scene.state,
            )
            .filter(|traction| *traction != deep_hearth::logistics::GroundTraction::Firm)
            .map(|traction| traction.acceleration_ppm() / 10_000),
        }
    }
}

// +Z is south and +X is east in the world coordinate convention.
fn compass_bearing(yaw: f32) -> u16 {
    ((180.0 - yaw.to_degrees()).rem_euclid(360.0).round() as u16) % 360
}

const HEALTH_MARK: [u8; 7] = [0, 54, 127, 127, 62, 28, 8];
const FOOD_MARK: [u8; 7] = [8, 20, 34, 65, 65, 62, 28];
const WATER_MARK: [u8; 7] = [8, 8, 20, 34, 65, 65, 62];
const WARMTH_MARK: [u8; 7] = [8, 12, 28, 58, 51, 119, 62];
const SUN_MARK: [u8; 7] = [8, 42, 28, 119, 28, 42, 8];
const MOON_MARK: [u8; 7] = [28, 56, 48, 48, 49, 63, 30];
const WIND_MARK: [u8; 7] = [6, 9, 126, 0, 124, 2, 12];

const INK: [f32; 4] = [0.92, 0.90, 0.82, 1.0];
const MUTED: [f32; 4] = [0.67, 0.68, 0.62, 1.0];
const GOLD: [f32; 4] = [0.96, 0.76, 0.39, 1.0];
const PANEL: [f32; 4] = [0.038, 0.047, 0.043, 0.88];
const LINE: [f32; 4] = [0.32, 0.35, 0.29, 0.94];

fn glyph(c: char) -> [u8; 7] {
    match c.to_ascii_uppercase() {
        'A' => [14, 17, 17, 31, 17, 17, 17],
        'B' => [30, 17, 17, 30, 17, 17, 30],
        'C' => [14, 17, 16, 16, 16, 17, 14],
        'D' => [30, 17, 17, 17, 17, 17, 30],
        'E' => [31, 16, 16, 30, 16, 16, 31],
        'F' => [31, 16, 16, 30, 16, 16, 16],
        'G' => [14, 17, 16, 23, 17, 17, 15],
        'H' => [17, 17, 17, 31, 17, 17, 17],
        'I' => [14, 4, 4, 4, 4, 4, 14],
        'J' => [7, 2, 2, 2, 18, 18, 12],
        'K' => [17, 18, 20, 24, 20, 18, 17],
        'L' => [16, 16, 16, 16, 16, 16, 31],
        'M' => [17, 27, 21, 21, 17, 17, 17],
        'N' => [17, 25, 21, 19, 17, 17, 17],
        'O' => [14, 17, 17, 17, 17, 17, 14],
        'P' => [30, 17, 17, 30, 16, 16, 16],
        'Q' => [14, 17, 17, 17, 21, 18, 13],
        'R' => [30, 17, 17, 30, 20, 18, 17],
        'S' => [15, 16, 16, 14, 1, 1, 30],
        'T' => [31, 4, 4, 4, 4, 4, 4],
        'U' => [17, 17, 17, 17, 17, 17, 14],
        'V' => [17, 17, 17, 17, 17, 10, 4],
        'W' => [17, 17, 17, 21, 21, 27, 17],
        'X' => [17, 17, 10, 4, 10, 17, 17],
        'Y' => [17, 17, 10, 4, 4, 4, 4],
        'Z' => [31, 1, 2, 4, 8, 16, 31],
        '0' => [14, 17, 19, 21, 25, 17, 14],
        '1' => [4, 12, 4, 4, 4, 4, 14],
        '2' => [14, 17, 1, 2, 4, 8, 31],
        '3' => [30, 1, 1, 14, 1, 1, 30],
        '4' => [2, 6, 10, 18, 31, 2, 2],
        '5' => [31, 16, 16, 30, 1, 1, 30],
        '6' => [14, 16, 16, 30, 17, 17, 14],
        '7' => [31, 1, 2, 4, 8, 8, 8],
        '8' => [14, 17, 17, 14, 17, 17, 14],
        '9' => [14, 17, 17, 15, 1, 1, 14],
        '-' => [0, 0, 0, 31, 0, 0, 0],
        '.' => [0, 0, 0, 0, 0, 12, 12],
        ':' => [0, 12, 12, 0, 12, 12, 0],
        '/' => [1, 2, 2, 4, 8, 8, 16],
        '%' => [25, 25, 2, 4, 8, 19, 19],
        '!' => [4, 4, 4, 4, 4, 0, 4],
        '+' => [0, 4, 4, 31, 4, 4, 0],
        '>' => [16, 8, 4, 2, 4, 8, 16],
        '<' => [1, 2, 4, 8, 4, 2, 1],
        '(' => [2, 4, 8, 8, 8, 4, 2],
        ')' => [8, 4, 2, 2, 2, 4, 8],
        '_' => [0, 0, 0, 0, 0, 0, 31],
        ',' => [0, 0, 0, 0, 4, 4, 8],
        '=' => [0, 0, 31, 0, 31, 0, 0],
        '[' => [14, 8, 8, 8, 8, 8, 14],
        ']' => [14, 2, 2, 2, 2, 2, 14],
        '#' => [10, 31, 10, 10, 31, 10, 0],
        '|' => [4; 7],
        '"' => [10, 10, 0, 0, 0, 0, 0],
        '$' => [4, 15, 20, 14, 5, 30, 4],
        '&' => [12, 18, 20, 8, 21, 18, 13],
        '\'' => [4, 4, 8, 0, 0, 0, 0],
        '*' => [0, 21, 14, 31, 14, 21, 0],
        ';' => [0, 12, 12, 0, 4, 4, 8],
        '@' => [14, 17, 23, 21, 23, 16, 14],
        '\\' => [16, 8, 8, 4, 2, 2, 1],
        '^' => [4, 10, 17, 0, 0, 0, 0],
        '`' => [8, 4, 0, 0, 0, 0, 0],
        '{' => [6, 8, 8, 16, 8, 8, 6],
        '}' => [12, 2, 2, 1, 2, 2, 12],
        '~' => [0, 0, 9, 22, 0, 0, 0],
        ' ' => [0; 7],
        // Question mark is also the fallback for unsupported non-ASCII input.
        _ => [14, 17, 1, 2, 4, 0, 4],
    }
}

// The row width is 810 logical pixels at six pixels per glyph cell.
const MENU_ROW_WIDTH: f32 = 810.0;
const MENU_ROW_MIN_SCALE: f32 = 1.4;
const MENU_ROW_MAX_CHARS: usize = 96;

fn menu_row_scale(count: usize) -> f32 {
    (MENU_ROW_WIDTH / (6.0 * count.max(1) as f32)).clamp(MENU_ROW_MIN_SCALE, 1.8)
}

fn abbreviated_line(label: &str, limit: usize) -> std::borrow::Cow<'_, str> {
    if label.chars().count() <= limit {
        return std::borrow::Cow::Borrowed(label);
    }
    std::borrow::Cow::Owned(label.chars().take(limit - 3).chain("...".chars()).collect())
}

/// Keep ordinary rows compact; selecting an overlong row reveals its continuation
/// in the same row height. Split on a nearby word boundary when possible.
fn menu_row_lines(label: &str, selected: bool) -> Vec<std::borrow::Cow<'_, str>> {
    fitted_lines(label, MENU_ROW_MAX_CHARS, selected)
}

fn fitted_lines(label: &str, limit: usize, expand: bool) -> Vec<std::borrow::Cow<'_, str>> {
    if expand && let Some((cut, _)) = label.char_indices().nth(limit) {
        let split = label[..cut]
            .rfind(' ')
            .filter(|index| *index > cut / 2)
            .unwrap_or(cut);
        let (first, rest) = label.split_at(split);
        return vec![
            std::borrow::Cow::Borrowed(first.trim_end()),
            abbreviated_line(rest.trim_start(), limit),
        ];
    }
    vec![abbreviated_line(label, limit)]
}

struct Canvas {
    width: f32,
    height: f32,
    bytes: Vec<u8>,
}

impl Canvas {
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let p = |x: f32, y: f32| [x / self.width * 2.0 - 1.0, 1.0 - y / self.height * 2.0];
        let a = p(x, y);
        let b = p(x + w, y);
        let c = p(x + w, y + h);
        let d = p(x, y + h);
        for point in [a, b, c, a, c, d] {
            for v in point.into_iter().chain(color) {
                self.bytes.extend(v.to_le_bytes());
            }
        }
    }
    fn text(&mut self, x: f32, y: f32, size: f32, text: &str, color: [f32; 4], limit: usize) {
        for (i, ch) in text.chars().take(limit).enumerate() {
            for (row, bits) in glyph(ch).into_iter().enumerate() {
                let mut col = 0;
                while col < 5 {
                    if bits & (1 << (4 - col)) == 0 {
                        col += 1;
                        continue;
                    }
                    let start = col;
                    while col < 5 && bits & (1 << (4 - col)) != 0 {
                        col += 1;
                    }
                    self.rect(
                        x + (i as f32 * 6.0 + start as f32) * size,
                        y + row as f32 * size,
                        (col - start) as f32 * size,
                        size,
                        color,
                    );
                }
            }
        }
    }
    fn thumbnail(&mut self, x: f32, y: f32, size: f32, thumbnail: &Thumbnail) {
        let scale = size / SIDE as f32;
        for (row, pixels) in thumbnail.chunks_exact(SIDE).enumerate() {
            let mut col = 0;
            while col < SIDE {
                let color = pixels[col];
                let start = col;
                col += 1;
                while col < SIDE && pixels[col] == color {
                    col += 1;
                }
                if color[3] != 0 {
                    self.rect(
                        x + start as f32 * scale,
                        y + row as f32 * scale,
                        (col - start) as f32 * scale,
                        scale,
                        color.map(|v| f32::from(v) / 255.0),
                    );
                }
            }
        }
    }
    fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, LINE);
        self.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, PANEL);
    }
    fn mark(&mut self, x: f32, y: f32, mark: [u8; 7], color: [f32; 4]) {
        for (row, bits) in mark.into_iter().enumerate() {
            for col in 0..7 {
                if bits & (1 << (6 - col)) != 0 {
                    self.rect(x + col as f32 * 2.0, y + row as f32 * 2.0, 2.0, 2.0, color);
                }
            }
        }
    }
    fn reserve(&mut self, y: f32, label: &str, value: u8, color: [f32; 4], mark: [u8; 7]) {
        let x = 28.0;
        self.mark(x, y - 1.0, mark, color);
        self.text(x + 20.0, y, 1.6, label, INK, 8);
        self.rect(x + 88.0, y + 1.0, 85.0, 10.0, [0.15, 0.18, 0.15, 1.0]);
        let fill = 85.0 * f32::from(value.min(100)) / 100.0;
        self.rect(x + 88.0, y + 1.0, fill, 10.0, color);
        self.text(x + 181.0, y, 1.6, &format!("{value}%"), INK, 4);
    }
    fn status(&mut self, hud: &Hud) {
        self.panel(16.0, 16.0, 258.0, 132.0);
        self.text(27.0, 26.0, 2.0, "DEEP HEARTH", GOLD, 22);
        let rows = [
            ("HEALTH", HEALTH_MARK, [0.87, 0.36, 0.30, 1.0]),
            ("FOOD", FOOD_MARK, [0.84, 0.64, 0.30, 1.0]),
            ("WATER", WATER_MARK, [0.36, 0.66, 0.87, 1.0]),
            ("WARMTH", WARMTH_MARK, [0.92, 0.53, 0.26, 1.0]),
        ];
        for (i, (label, mark, color)) in rows.into_iter().enumerate() {
            self.reserve(48.0 + i as f32 * 18.0, label, hud.reserves[i], color, mark);
        }
        self.text(28.0, 123.0, 1.4, &hud.load, MUTED, 24);
        let dampness = if hud.wetness_ppm > 0 && hud.wetness_ppm < 10_000 {
            "DAMP <1%".to_owned()
        } else {
            format!("DAMP {}%", hud.wetness_ppm / 10_000)
        };
        self.text(
            182.0,
            123.0,
            1.4,
            &dampness,
            if hud.wetness_ppm == 0 {
                MUTED
            } else {
                [0.55, 0.76, 0.85, 1.0]
            },
            10,
        );
    }
    fn combat(&mut self, hud: &Hud) {
        self.panel(16.0, 156.0, 380.0, 54.0);
        self.text(
            28.0,
            165.0,
            1.6,
            hud.melee.as_deref().unwrap_or("MELEE UNAVAILABLE"),
            GOLD,
            33,
        );
        self.text(
            28.0,
            186.0,
            1.3,
            "Z SHOVE X STRIKE Y PREP B RELEASE BKSP CANCEL",
            MUTED,
            45,
        );
    }
    fn environment(&mut self, env: &Environment) {
        let x = self.width - 274.0;
        self.panel(x, 16.0, 258.0, 132.0);
        self.text(x + 12.0, 26.0, 1.6, &env.date, GOLD, 24);
        let (phase, mark) = match env.phase {
            DayPhase::Morning => ("MORNING", SUN_MARK),
            DayPhase::Afternoon => ("AFTERNOON", SUN_MARK),
            DayPhase::Evening => ("EVENING", SUN_MARK),
            DayPhase::Night => ("NIGHT", MOON_MARK),
        };
        self.mark(x + 12.0, 45.0, mark, GOLD);
        self.text(x + 32.0, 45.0, 1.6, phase, INK, 10);
        self.text(x + 32.0, 60.0, 1.3, &env.clock, MUTED, 20);
        if let Some((temperature, wind, direction, precipitation)) = env.weather {
            self.text(x + 174.0, 45.0, 1.7, &format!("{temperature} C"), INK, 7);
            let wind = match wind {
                WindCondition::Calm => "CALM",
                WindCondition::Breeze => "BREEZE",
                WindCondition::Gusting => "GUSTING",
            };
            let direction = match direction {
                Some(WindDirection::East) => " TO E",
                Some(WindDirection::West) => " TO W",
                Some(WindDirection::North) => " TO N",
                Some(WindDirection::South) => " TO S",
                None => "",
            };
            self.mark(x + 12.0, 79.0, WIND_MARK, [0.55, 0.76, 0.85, 1.0]);
            self.text(x + 32.0, 80.0, 1.6, &format!("{wind}{direction}"), INK, 22);
            let footing = env.traction_percent.map_or_else(
                || precipitation.name().to_owned(),
                |percent| format!("{} | GRIP {percent}%", precipitation.name()),
            );
            self.text(
                x + 32.0,
                94.0,
                1.3,
                &footing,
                if env.traction_percent.is_some() {
                    GOLD
                } else {
                    MUTED
                },
                22,
            );
        } else {
            self.text(x + 12.0, 80.0, 1.5, "WEATHER UNKNOWN", MUTED, 22);
        }
        self.compass(x + 12.0, env.bearing);
    }
    fn compass(&mut self, x: f32, bearing: u16) {
        let center = x + 116.0;
        self.rect(x, 110.0, 234.0, 1.0, LINE);
        for offset in -4..=4 {
            let degrees = (i32::from(bearing) / 15 + offset) * 15;
            let delta = degrees - i32::from(bearing);
            if delta.abs() > 57 {
                continue;
            }
            let at = center + delta as f32 * 2.0;
            let label = match degrees.rem_euclid(360) {
                0 => "N",
                90 => "E",
                180 => "S",
                270 => "W",
                _ => "",
            };
            self.rect(
                at,
                110.0,
                1.0,
                if label.is_empty() { 4.0 } else { 8.0 },
                MUTED,
            );
            self.text(at - 3.0, 120.0, 1.4, label, INK, 1);
        }
        self.rect(center - 1.0, 104.0, 3.0, 13.0, GOLD);
        self.rect(center - 23.0, 132.0, 46.0, 13.0, PANEL);
        self.text(center - 12.0, 133.0, 1.3, &format!("{bearing:03}"), GOLD, 3);
    }
    fn hotbar(&mut self, hud: &Hud) {
        let w = 77.0;
        let left = (self.width - 9.0 * w) * 0.5;
        let y = self.height - 88.0;
        for (i, entry) in hud.slots.iter().enumerate() {
            let x = left + i as f32 * w;
            self.panel(x, y, w - 4.0, 64.0);
            if i == hud.active {
                self.rect(x, y, w - 4.0, 3.0, GOLD);
                self.rect(x, y + 61.0, w - 4.0, 3.0, GOLD);
            }
            self.text(
                x + 7.0,
                y + 7.0,
                1.7,
                &format!("{}", i + 1),
                if i == hud.active { GOLD } else { MUTED },
                1,
            );
            if let Some(icon) = &entry.icon {
                self.thumbnail(x + 20.0, y + 5.0, 36.0, icon);
                if entry.depleted {
                    self.rect(x + 18.0, y + 4.0, 40.0, 38.0, [0.015, 0.018, 0.015, 0.62]);
                    self.text(x + 5.0, y + 47.0, 1.1, "DEPLETED", MUTED, 9);
                } else {
                    self.text(x + 5.0, y + 47.0, 1.1, &entry.label, INK, 9);
                }
            } else {
                self.text(x + 23.0, y + 30.0, 1.1, "EMPTY", MUTED, 5);
            }
        }
        if hud.inventory.is_none()
            && let Some(entry) = hud.slots.get(hud.active)
        {
            let label = &entry.label;
            let len = label.chars().count().min(50) as f32;
            self.text(
                (self.width - len * 12.0) * 0.5,
                y - 23.0,
                2.0,
                label,
                INK,
                50,
            );
        }
    }
    fn preview(&mut self, x: f32, y: f32, entry: &Entry) {
        let Some(icon) = &entry.icon else {
            return;
        };
        if entry.outputs.is_empty() {
            self.text(x + 116.0, y + 28.0, 1.4, "SELECTED", MUTED, 8);
            self.panel(x + 194.0, y, 64.0, 64.0);
            self.thumbnail(x + 198.0, y + 4.0, 56.0, icon);
            return;
        }
        self.text(x + 4.0, y, 1.3, "INPUT", MUTED, 5);
        self.text(x + 82.0, y, 1.3, "OUTPUTS", MUTED, 7);
        self.panel(x, y + 14.0, 48.0, 48.0);
        self.thumbnail(x + 2.0, y + 16.0, 44.0, icon);
        self.text(x + 57.0, y + 30.0, 1.6, "->", GOLD, 2);
        for (i, output) in entry.outputs.iter().take(3).enumerate() {
            let at = x + 82.0 + i as f32 * 51.0;
            self.panel(at, y + 14.0, 48.0, 48.0);
            self.thumbnail(at + 2.0, y + 16.0, 44.0, output);
        }
        if entry.outputs.len() > 3 {
            self.text(
                x + 237.0,
                y + 32.0,
                1.2,
                &format!("+{}", entry.outputs.len() - 3),
                MUTED,
                3,
            );
        }
    }
    fn inventory_instructions(menu: Menu, active: usize, filter: Option<&str>) -> String {
        if let Some(filter) = filter {
            let visible: String = filter.chars().take(28).collect();
            let suffix = if filter.len() > 28 { "..." } else { "" };
            format!("FIND: {visible}{suffix} | BKSP CLEAR")
        } else {
            match menu {
                Menu::Inventory => format!("SLOT {}  ARROWS  ENTER BIND/TAKE  / FIND", active + 1),
                Menu::Storage => "ARROWS  ENTER MAX  X EXACT  B SETTLE  / FIND".to_owned(),
                Menu::Catalog => "UP/DOWN PGUP/PGDN  / FIND  BACKSPACE CLEAR".to_owned(),
                Menu::Handbook => "UP/DOWN  ENTER DETAILS  / FIND  BKSP BACK/CLEAR".to_owned(),
                Menu::Power => "ARROWS  ENTER ACT  X TARGET J  B SETTLE  / FIND".to_owned(),
                Menu::Thermal => "ARROWS  ENTER ACT  X EXACT  B SETTLE  / FIND".to_owned(),
                Menu::Geology => "LEFT/RIGHT AREA  ENTER ACT  X GRAMS  B SETTLE  / FIND".to_owned(),
                Menu::Gather | Menu::Structures => {
                    "ARROWS  ENTER ACT  X GRAMS  B SETTLE  / FIND".to_owned()
                }
                Menu::Recipes | Menu::PoweredCraft => {
                    "ARROWS  ENTER ACT  X BATCHES  B SETTLE  / FIND".to_owned()
                }
                Menu::PoweredOre => "ARROWS  ENTER MAX  X GRAMS  B SETTLE  / FIND".to_owned(),
                Menu::Provisions => "ENTER ACT  Y MEAL  X EXACT  B SETTLE  / FIND".to_owned(),
                _ => "ARROWS  ENTER ACT  B SETTLE  / FIND".to_owned(),
            }
        }
    }
    fn inventory(
        &mut self,
        menu: Menu,
        selected: usize,
        rows: &[Entry],
        active: usize,
        message: &str,
        filter: Option<&str>,
    ) {
        let width = 880.0;
        let x = (self.width - width) * 0.5;
        let y = ((self.height - 420.0) * 0.5).max(152.0);
        self.panel(x, y, width, 420.0);
        self.text(x + 24.0, y + 20.0, 3.0, menu.title(), GOLD, 28);
        let instructions = Self::inventory_instructions(menu, active, filter);
        self.text(x + 24.0, y + 54.0, 1.6, &instructions, MUTED, 53);
        if let Some(entry) = rows.get(selected) {
            self.preview(x + 598.0, y + 10.0, entry);
        }
        if rows.is_empty() {
            self.text(
                x + 24.0,
                y + 95.0,
                2.0,
                if filter.is_some() {
                    "NO MATCHING LOCAL ROWS; BACKSPACE CLEARS FILTER"
                } else if menu == Menu::Inventory {
                    "NO CARRIED ITEMS OR LOCAL EQUIPMENT"
                } else {
                    match menu {
                        Menu::Gather => "NO LOCAL GATHERING OPTIONS",
                        Menu::Catalog => "NO AUTHORED RECIPE OR EQUIPMENT MATCHES",
                        Menu::Handbook => "NO AUTHORED MATERIAL MATCHES",
                        Menu::Storage => "NO LOCAL STORAGE OR MATCHING BODY MATERIAL",
                        Menu::Garden => "NO LOCAL SHRUBS OR JUVENILE TREES",
                        Menu::Thermal => "NO LOCAL THERMAL WORKSHOP OPTIONS",
                        Menu::Provisions => "NO LOCAL PROVISIONS",
                        Menu::Geology => "NO VISIBLE CLUES, LOCAL SAMPLES OR CARRIED ORE",
                        Menu::Power => "NO LOCAL POWER OPTIONS",
                        Menu::PoweredOre => "NO POWERED BATCHES; CHECK P POWER AND G GEAR",
                        Menu::PoweredCraft => "NO FABRICATION OPTIONS; CHECK P POWER / G GEAR",
                        Menu::Structures => "NO LOCAL STRUCTURAL WORK OPTIONS",
                        _ => "NO RECIPES MATCH CARRIED MATERIALS",
                    }
                },
                INK,
                44,
            );
        }
        let start = selected.saturating_sub(8);
        for (i, entry) in rows.iter().enumerate().skip(start).take(10) {
            let row_y = y + 86.0 + (i - start) as f32 * 27.0;
            if i == selected {
                self.rect(
                    x + 16.0,
                    row_y - 5.0,
                    width - 32.0,
                    24.0,
                    [0.12, 0.16, 0.10, 1.0],
                );
                self.rect(x + 16.0, row_y - 5.0, 3.0, 24.0, GOLD);
            }
            if let Some(icon) = &entry.icon {
                self.rect(
                    x + 21.0,
                    row_y - 5.0,
                    25.0,
                    24.0,
                    [0.025, 0.031, 0.027, 1.0],
                );
                self.thumbnail(x + 22.0, row_y - 5.0, 24.0, icon);
            }
            let lines = menu_row_lines(&entry.label, i == selected);
            let wrapped = lines.len() > 1;
            for (line_index, line) in lines.iter().enumerate() {
                let count = line.chars().count();
                let (line_y, scale) = if wrapped {
                    (row_y - 4.0 + line_index as f32 * 11.0, MENU_ROW_MIN_SCALE)
                } else {
                    (row_y, menu_row_scale(count))
                };
                self.text(
                    x + 53.0,
                    line_y,
                    scale,
                    line,
                    if i == selected { GOLD } else { INK },
                    count,
                );
            }
        }
        self.inventory_notice(x, y, message);
        self.text(
            x + 24.0,
            y + 389.0,
            1.3,
            "E PACK F CRAFT G GEAR I BOOK F1 MAT H GET T STORE J GARDEN K HEAT L FOOD/DEN M ORE N BUILD P PWR O MILL U FAB",
            MUTED,
            105,
        );
    }
    fn inventory_notice(&mut self, x: f32, y: f32, message: &str) {
        if message.is_empty() {
            return;
        }
        for (line_index, line) in fitted_lines(message, 86, true).iter().enumerate() {
            self.text(
                x + 24.0,
                y + 361.0 + line_index as f32 * 12.0,
                1.5,
                line,
                GOLD,
                line.chars().count(),
            );
        }
    }

    fn interaction(&mut self, hud: &Hud) {
        let x = self.width * 0.5;
        let y = self.height * 0.5;
        let tint = if hud.target.as_ref().is_some_and(|t| t.ambiguous) {
            [0.94, 0.48, 0.22, 1.0]
        } else if hud.target.is_some() || hud.work.is_some() {
            GOLD
        } else {
            INK
        };
        // Hollow brackets preserve the aim point and signal an actual resolved target.
        for side in [-1.0, 1.0] {
            let px = x + side * 9.0;
            let py = y + side * 9.0;
            self.rect(px - 3.5, y - 1.5, 7.0, 3.0, [0.02, 0.025, 0.02, 0.9]);
            self.rect(x - 1.5, py - 3.5, 3.0, 7.0, [0.02, 0.025, 0.02, 0.9]);
            self.rect(px - 2.5, y - 0.5, 5.0, 1.0, tint);
            self.rect(x - 0.5, py - 2.5, 1.0, 5.0, tint);
        }
        if let Some(target) = &hud.target {
            let count = target.label.chars().count().min(40);
            let w = count as f32 * 9.6 + 20.0;
            self.panel(x - w * 0.5, y + 20.0, w, 24.0);
            self.text(
                x - w * 0.5 + 10.0,
                y + 26.0,
                1.6,
                &target.label,
                tint,
                count,
            );
        }
        let mut speed_top = y + 101.0;
        if let Some(work) = &hud.work {
            let w = 236.0;
            let top = y + 51.0;
            let extra = 16.0
                * (u8::from(hud.work_heat_warning.is_some()) + u8::from(hud.work_can_cancel))
                    as f32;
            let height = 42.0 + extra;
            self.panel(x - w * 0.5, top, w, height);
            let text = format!(
                "{} {}%",
                if work.suspended {
                    "Paused work"
                } else {
                    work.label
                },
                (work.fraction * 100.0).floor() as u32
            );
            self.text(
                x - w * 0.5 + 10.0,
                top + 7.0,
                1.5,
                &text,
                if work.suspended { MUTED } else { GOLD },
                25,
            );
            self.rect(
                x - w * 0.5 + 10.0,
                top + 25.0,
                w - 20.0,
                7.0,
                [0.15, 0.18, 0.15, 1.0],
            );
            self.rect(
                x - w * 0.5 + 10.0,
                top + 25.0,
                (w - 20.0) * work.fraction,
                7.0,
                if work.suspended { MUTED } else { GOLD },
            );
            let mut detail_top = top + 39.0;
            if let Some(warning) = &hud.work_heat_warning {
                self.text(
                    x - w * 0.5 + 10.0,
                    detail_top,
                    1.3,
                    warning,
                    [0.94, 0.60, 0.28, 1.0],
                    27,
                );
                detail_top += 16.0;
            }
            if hud.work_can_cancel {
                self.text(
                    x - w * 0.5 + 10.0,
                    detail_top,
                    1.3,
                    if work.label == "Crafting" {
                        "DEL PAUSE BATCH"
                    } else {
                        "DEL STOP WORK"
                    },
                    MUTED,
                    27,
                );
            }
            speed_top += extra;
        }
        if hud.accelerated_work {
            self.panel(x - 132.0, speed_top, 264.0, 26.0);
            self.text(
                x - 120.0,
                speed_top + 9.0,
                1.5,
                "20X TIME - RELEASE V TO STOP",
                GOLD,
                28,
            );
        }
        if let Some(label) = &hud.completion {
            let n = label.chars().count().min(48);
            let w = n as f32 * 9.0 + 26.0;
            self.panel(x - w * 0.5, y - 94.0, w, 26.0);
            self.rect(x - w * 0.5, y - 94.0, 3.0, 26.0, [0.42, 0.72, 0.36, 1.0]);
            self.text(
                x - w * 0.5 + 12.0,
                y - 87.0,
                1.5,
                label,
                [0.72, 0.90, 0.58, 1.0],
                n,
            );
        }
    }
    fn save_browser(&mut self, browser: &crate::save_browser::BrowserView, message: &str) {
        let x = (self.width - 880.0) * 0.5;
        let y = ((self.height - 420.0) * 0.5).max(152.0);
        self.panel(x, y, 880.0, 420.0);
        self.text(x + 24.0, y + 20.0, 3.0, "SAVED WORLDS", GOLD, 28);
        self.text(
            x + 24.0,
            y + 54.0,
            1.6,
            "UP/DOWN PGUP/PGDN | / FIND | BKSP CLEAR | ENTER LOAD",
            MUTED,
            55,
        );
        let count = if browser.total == 0 {
            if browser.query.is_empty() {
                "No .sav files found in saves".to_owned()
            } else {
                format!("No matches | {}", browser.query)
            }
        } else {
            format!(
                "{} / {} | {}",
                browser.selected + 1,
                browser.total,
                if browser.query.is_empty() {
                    "all saves | validated on restore"
                } else {
                    &browser.query
                }
            )
        };
        self.text(x + 24.0, y + 80.0, 1.6, &count, MUTED, 80);
        for (index, row) in browser.rows.iter().enumerate() {
            let row_y = y + 112.0 + index as f32 * 23.0;
            let selected = browser.start + index == browser.selected;
            if selected {
                self.rect(x + 12.0, row_y - 5.0, 856.0, 22.0, [0.15, 0.18, 0.15, 1.0]);
            }
            for (line_index, line) in fitted_lines(row, 96, selected).iter().enumerate() {
                self.text(
                    x + 24.0,
                    row_y - if selected { 4.0 } else { 0.0 } + line_index as f32 * 11.0,
                    1.4,
                    line,
                    if selected { GOLD } else { INK },
                    line.chars().count(),
                );
            }
        }
        self.inventory_notice(x, y, message);
        self.text(
            x + 24.0,
            y + 389.0,
            1.3,
            if browser.confirming {
                "ENTER AGAIN TO RESTORE | ESC CLOSES BROWSER"
            } else {
                "FILES ARE NEVER OVERWRITTEN | ESC CLOSES BROWSER"
            },
            if browser.confirming { GOLD } else { MUTED },
            80,
        );
    }

    fn paint(mut self, hud: &Hud) -> Vec<u8> {
        self.status(hud);
        self.environment(&hud.environment);
        self.hotbar(hud);
        let x = self.width * 0.5;
        let y = self.height * 0.5;
        if let Some(browser) = &hud.save_browser {
            self.save_browser(browser, &hud.message);
        } else if let Some((menu, selected, rows)) = &hud.inventory {
            self.inventory(
                *menu,
                *selected,
                rows,
                hud.active,
                &hud.message,
                hud.local_filter.as_deref(),
            );
        } else {
            self.combat(hud);
            self.interaction(hud);
            if hud.paused {
                self.panel(x - 169.0, y - 59.0, 338.0, 56.0);
                self.text(x - 153.0, y - 49.0, 2.2, "CLICK TO RESUME PLAY", INK, 23);
                self.text(
                    x - 153.0,
                    y - 26.0,
                    1.5,
                    "F5 SAVE / F8 BROWSE / F9 LAST",
                    MUTED,
                    30,
                );
            }
        }
        if hud.inventory.is_none() && hud.save_browser.is_none() && !hud.message.is_empty() {
            let limit = (((self.width - 52.0) / 9.0).floor() as usize).clamp(3, 96);
            let lines = fitted_lines(&hud.message, limit, true);
            let width = lines
                .iter()
                .map(|line| line.chars().count())
                .max()
                .unwrap_or(0) as f32
                * 9.0
                + 20.0;
            let height = if lines.len() > 1 { 42.0 } else { 29.0 };
            let top = self.height - 120.0 - height;
            self.panel(16.0, top, width, height);
            for (index, line) in lines.iter().enumerate() {
                self.text(
                    26.0,
                    top + 9.0 + index as f32 * 13.0,
                    1.5,
                    line,
                    INK,
                    line.chars().count(),
                );
            }
        }
        self.text(
            16.0,
            self.height - 17.0,
            1.4,
            "E PACK F CRAFT G GEAR I BOOK F1 MAT H GET T STORE J GARDEN K HEAT L FOOD/DEN M ORE N BUILD P PWR O MILL U FAB Q DROP R SPAWN V TIME ESC",
            MUTED,
            140,
        );
        self.bytes
    }
}

pub struct HudRenderer {
    pipeline: wgpu::RenderPipeline,
    vertices: wgpu::Buffer,
}

#[cfg(test)]
#[path = "hud_tests.rs"]
mod tests;

const MAX_VERTEX_BYTES: u64 = 4 * 1024 * 1024;
const SHADER: &str = r#"
struct Out { @builtin(position) position: vec4<f32>, @location(0) color:vec4<f32> }
@vertex fn vs(@location(0) position:vec2<f32>,@location(1) color:vec4<f32>)->Out {
    var output:Out; output.position=vec4<f32>(position,0.0,1.0); output.color=color; return output;
}
@fragment fn fs(input:Out)->@location(0) vec4<f32>{return input.color;}
"#;

impl HudRenderer {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("screen HUD"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let attributes = wgpu::vertex_attr_array![0=>Float32x2,1=>Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("screen HUD"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &attributes,
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let vertices = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("HUD vertices"),
            size: MAX_VERTEX_BYTES,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, vertices }
    }
    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        display: &wgpu::TextureView,
        size: (u32, u32),
        hud: &Hud,
    ) {
        let scale = (size.0 as f32 / 1000.0)
            .min(size.1 as f32 / 660.0)
            .max(0.01);
        let canvas = Canvas {
            width: size.0 as f32 / scale,
            height: size.1 as f32 / scale,
            bytes: Vec::new(),
        };
        let bytes = canvas.paint(hud);
        assert!(
            bytes.len() as u64 <= MAX_VERTEX_BYTES,
            "bounded HUD geometry exceeded buffer"
        );
        queue.write_buffer(&self.vertices, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("screen HUD"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: display,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        pass.draw(0..(bytes.len() / 24) as u32, 0..1);
    }
}
