//! Live first-person input adapter. Only canonical control samples and owner operations change state.

use crate::camera::Camera;
use crate::crafting::{self, Menu};
use crate::scene::{Scene, SceneChanges};
use deep_hearth::core::quantity::{Energy, Volume};
use deep_hearth::core::time::{CONTROL_TICK_DURATION, ControlTick, DayPhase};
use deep_hearth::energy::{
    EnergyStoreId, NearbyWarmthSource, passive_dissipation_ticks_until_empty,
    player_nearby_warmth_source_lost, project_player_nearby_warmth_sources,
};
use deep_hearth::fluid::{FluidStoreId, player_water_collection_status};
use deep_hearth::inventory::{StockpileId, project_player_ambient_solid_cooling};
use deep_hearth::kobolds::available_nearby_kobold_scouts;
use deep_hearth::labor::PlayerWork;
use deep_hearth::logistics::{
    HorizontalControlInput, PlayerActiveSelection, PlayerControlInput, PlayerQuickAccessSlot,
    player_body_is_grounded, project_player_inventory, validate_pickup_equipment,
    validate_set_active_selection,
};
use deep_hearth::production::{ProductionOccupancyRelease, project_player_local_production_jobs};
use deep_hearth::simulation::{
    PlayerDirectControlInput, PrimaryControlIntent, SecondaryControlIntent,
    advance_control_tick_with_direct_input,
};
use deep_hearth::spatial::{HorizontalVelocity, ViewDirection, VoxelCoord};
use deep_hearth::surface::{SurfaceResourceId, player_shrub_plot};
use deep_hearth::survival::{
    HungerState, HydrationState, ThermalComfortState, Vitality, assess_survival,
};
use glam::Vec3;
use std::collections::HashSet;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

pub(crate) const REFERENCE_QUERY_MAX_LEN: usize = 48;
const CONTROL_SECONDS: f64 = 0.05;
const MAX_FRAME_SECONDS: f64 = 0.25;
const WORK_SPEED: f64 = 20.0;
const LOCAL_WATCH_TICKS: u64 = 3_600_000_000 / CONTROL_TICK_DURATION.microseconds();

/// Ephemeral adapter attention. Custody and the clock remain entirely
/// production-owned; arming a watch does not modify or persist them.
enum WatchTarget {
    Water {
        store: FluidStoreId,
        target: Volume,
    },
    EnergyEmpty(EnergyStoreId),
    LineCharge {
        store: EnergyStoreId,
        target: Energy,
    },
    Cooling(StockpileId),
    Daylight(DayPhase),
    Crop(SurfaceResourceId, VoxelCoord),
}

struct LocalWatch {
    target: WatchTarget,
    deadline: ControlTick,
    fires: Vec<NearbyWarmthSource>,
}

fn local_energy_store(
    scene: &Scene,
    store: EnergyStoreId,
) -> Option<&deep_hearth::energy::EnergyStoreRecord> {
    scene
        .state
        .available_local_energy_stores()
        .find(|record| record.id() == store)
}

impl WatchTarget {
    fn stop_reason(&self, scene: &Scene) -> Option<&'static str> {
        match *self {
            Self::Crop(resource, position) => {
                let Some(plot) =
                    player_shrub_plot(&scene.registries, &scene.state, resource, position)
                else {
                    return Some("Crop no longer locally observable");
                };
                if plot.ripe {
                    return Some("Crop ripe; stand on the patch and gather");
                }
                (!plot.can_watch()).then_some("Crop growth blocked; inspect J")
            }
            Self::Daylight(phase) => (scene
                .registries
                .core()
                .calendar()
                .day_phase_at(scene.state.tick())
                == phase)
                .then_some("Daylight target reached"),
            Self::Water { store, target } => {
                let Some(status) =
                    player_water_collection_status(&scene.registries, &scene.state, store)
                else {
                    return Some("Water store no longer local");
                };
                if status.stored >= target {
                    return Some("Water target reached");
                }
                (!status.can_watch()).then_some("Water supply interrupted")
            }
            Self::EnergyEmpty(store) => {
                let Some(record) = local_energy_store(scene, store) else {
                    return Some("Energy store no longer local");
                };
                record.stored().is_zero().then_some("Energy store empty")
            }
            Self::LineCharge { store, target } => {
                let Some(status) = deep_hearth::energy::player_passive_charge_status(
                    &scene.registries,
                    &scene.state,
                    store,
                ) else {
                    return Some("Energy store no longer local");
                };
                if status.stored >= target {
                    return Some("Passive charge target reached");
                }
                (!status.can_watch()).then_some("Passive charge supply stopped")
            }
            Self::Cooling(pile) => {
                let Some(projection) =
                    project_player_ambient_solid_cooling(&scene.registries, &scene.state, pile)
                else {
                    return Some("Cooling material no longer local");
                };
                match projection.ready_horizon() {
                    Some(ticks) if ticks.is_zero() && projection.contains_food() => {
                        Some("Ground solids within handling and food intake limits")
                    }
                    Some(ticks) if ticks.is_zero() => Some("Ground solids hand-safe"),
                    Some(_) => None,
                    None => Some("Ambient air too hot for safe cooling"),
                }
            }
        }
    }

    fn label(&self, scene: &Scene) -> String {
        match *self {
            Self::Crop(resource, position) => {
                player_shrub_plot(&scene.registries, &scene.state, resource, position).map_or_else(
                    || "Selected crop unavailable".to_owned(),
                    |plot| {
                        let name = scene
                            .registries
                            .materials()
                            .commodity_name(plot.commodity)
                            .unwrap_or("crop");
                        let status = if plot.ripe {
                            "ripe".to_owned()
                        } else {
                            match plot.growth {
                                Some(deep_hearth::world::ForageGrowthBlocker::Recovery {
                                    remaining_ticks,
                                }) => format!(
                                    "recover at least {} min",
                                    remaining_ticks.saturating_mul(36).div_ceil(600)
                                ),
                                None => "await ripening".to_owned(),
                                _ => "growth blocked; inspect J".to_owned(),
                            }
                        };
                        format!("{name} | {status}")
                    },
                )
            }
            Self::Daylight(phase) => {
                let current = scene
                    .registries
                    .core()
                    .calendar()
                    .day_phase_at(scene.state.tick());
                format!("{current:?} > {phase:?} (awake)")
            }
            Self::Water { store, target } => {
                let ml = |v: Volume| {
                    let ul = v.microliters();
                    if ul % 1000 == 0 {
                        (ul / 1000).to_string()
                    } else {
                        format!("{}.{:03}", ul / 1000, ul % 1000)
                    }
                };
                let status = player_water_collection_status(&scene.registries, &scene.state, store);
                let stored = status.map_or_else(|| "?".to_owned(), |s| ml(s.stored));
                let name = if status.is_some_and(|s| s.natural_basin) {
                    "Spring"
                } else {
                    "Jar"
                };
                format!("{name} #{} {stored}/{} mL", store.value(), ml(target))
            }
            Self::EnergyEmpty(store) => {
                let remaining = local_energy_store(scene, store).map_or_else(
                    || "?".to_owned(),
                    |r| r.stored().nanojoules().div_ceil(1_000_000_000).to_string(),
                );
                format!("H{} est. {remaining} J remaining", store.value())
            }
            Self::LineCharge { store, target } => {
                let stored = local_energy_store(scene, store)
                    .map_or_else(|| "?".to_owned(), |r| crafting::power_joules(r.stored()));
                format!(
                    "H{} {stored}/{} line charge",
                    store.value(),
                    crafting::power_joules(target)
                )
            }
            Self::Cooling(pile) => {
                let hottest =
                    project_player_ambient_solid_cooling(&scene.registries, &scene.state, pile)
                        .map_or_else(
                            || "?".to_owned(),
                            |p| {
                                format!(
                                    "{:.3}",
                                    f64::from(p.hottest().millikelvin()) / 1000.0 - 273.15
                                )
                            },
                        );
                format!("Ground #{} hottest {hottest} C", pile.value())
            }
        }
    }
}

impl LocalWatch {
    fn stop_reason(&self, scene: &Scene) -> Option<&'static str> {
        if let Some(reason) = self.target.stop_reason(scene) {
            return Some(reason);
        }
        if player_nearby_warmth_source_lost(&scene.registries, &scene.state, &self.fires) {
            return Some("Nearby fire stopped providing warmth");
        }
        if scene.state.control_tick() >= self.deadline {
            return Some(match self.target {
                WatchTarget::Daylight(_) => "Daylight watch reached its deadline",
                _ => "Watch reached one-hour limit",
            });
        }
        work_speed_blocker(scene)
    }
}

#[derive(Clone, Copy)]
enum CombatKey {
    Shove,
    Strike,
    Prepare,
    Release,
    Cancel,
}

impl CombatKey {
    fn from_key(code: KeyCode) -> Option<Self> {
        Some(match code {
            KeyCode::KeyZ => Self::Shove,
            KeyCode::KeyX => Self::Strike,
            KeyCode::KeyY => Self::Prepare,
            KeyCode::KeyB => Self::Release,
            KeyCode::Backspace => Self::Cancel,
            _ => return None,
        })
    }

    fn intent(self, aim: ViewDirection) -> PrimaryControlIntent {
        match self {
            Self::Shove => PrimaryControlIntent::shove(aim),
            Self::Strike => PrimaryControlIntent::strike(aim),
            Self::Prepare => PrimaryControlIntent::prepare_strike(aim),
            Self::Release => PrimaryControlIntent::release_strike(aim),
            Self::Cancel => PrimaryControlIntent::cancel_strike(),
        }
    }
}

pub fn is_combat_key(code: KeyCode) -> bool {
    CombatKey::from_key(code).is_some()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuantityPurpose {
    Execute,
    MealPortion,
}

#[derive(Default)]
pub struct Live {
    accumulator: f64,
    primary_held: bool,
    secondary_held: bool,
    primary_pressed: bool,
    secondary_pressed: bool,
    slot: Option<PlayerQuickAccessSlot>,
    drop: bool,
    combat: Option<CombatKey>,
    menu: Option<Menu>,
    cursor: usize,
    survey_width_index: u8,
    quantity_entry: Option<(crafting::CraftRow, String, QuantityPurpose)>,
    meal_draft: crafting::MealDraft,
    catalog_query: String,
    catalog_editing: bool,
    handbook_selection: Option<deep_hearth::material::CommodityKey>,
    refresh: bool,
    accelerated_work: bool,
    work_speed_interrupted: bool,
    local_watch: Option<LocalWatch>,
    last_checkpoint: Option<std::path::PathBuf>,
    compress_saves: bool,
    restore_pending: bool,
    save_browser: Option<crate::save_browser::SaveBrowser>,
    pub notice: String,
    completed: Option<(u64, String)>,
}

#[derive(Clone)]
pub struct InventoryRow {
    pub selection: PlayerActiveSelection,
    pub label: String,
    pub local: bool,
}

pub fn selection_name(scene: &Scene, selection: PlayerActiveSelection) -> String {
    match selection {
        PlayerActiveSelection::Equipment(id) => scene
            .state
            .equipment()
            .get_equipment(id)
            .and_then(|r| scene.registries.equipment().get_equipment(r.definition()))
            .map_or_else(
                || "Unavailable equipment".to_owned(),
                |d| d.name().to_owned(),
            ),
        PlayerActiveSelection::Material(key) => {
            let material = scene
                .registries
                .materials()
                .get_material(key.material())
                .map_or("Unknown", |d| d.name());
            let form = scene
                .registries
                .materials()
                .get_form(key.form())
                .map_or("material", |d| d.name());
            format!("{material} {form}")
        }
    }
}

/// Material bindings intentionally outlive depleted carried stock.
pub fn selection_available(scene: &Scene, selection: PlayerActiveSelection) -> bool {
    match selection {
        PlayerActiveSelection::Equipment(id) => scene.state.logistics().is_equipment_carried(id),
        PlayerActiveSelection::Material(key) => scene
            .state
            .logistics()
            .player()
            .and_then(|p| scene.state.inventory().get_stockpile(p.carried_stockpile()))
            .is_some_and(|stock| !stock.get_mass(key).is_zero()),
    }
}

pub fn inventory_rows(scene: &Scene) -> Vec<InventoryRow> {
    let Ok(view) = project_player_inventory(&scene.registries, &scene.state) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for stack in view.carried().stacks() {
        let selection = PlayerActiveSelection::Material(stack.commodity());
        rows.push(InventoryRow {
            selection,
            label: format!(
                "{}  {:.2} kg",
                selection_name(scene, selection),
                stack.mass().milligrams() as f64 / 1_000_000.0
            ),
            local: false,
        });
    }
    for (local, equipment) in [(false, view.equipment()), (true, view.local_equipment())] {
        for entry in equipment {
            let selection = PlayerActiveSelection::Equipment(entry.equipment());
            rows.push(InventoryRow {
                selection,
                label: format!(
                    "{}{} #{}",
                    if local { "Nearby: " } else { "" },
                    selection_name(scene, selection),
                    entry.equipment().value()
                ),
                local,
            });
        }
    }
    rows
}

fn slot_for_key(key: KeyCode) -> Option<PlayerQuickAccessSlot> {
    let index = match key {
        KeyCode::Digit1 => 0,
        KeyCode::Digit2 => 1,
        KeyCode::Digit3 => 2,
        KeyCode::Digit4 => 3,
        KeyCode::Digit5 => 4,
        KeyCode::Digit6 => 5,
        KeyCode::Digit7 => 6,
        KeyCode::Digit8 => 7,
        KeyCode::Digit9 => 8,
        _ => return None,
    };
    PlayerQuickAccessSlot::new(index)
}

fn quantity_entry_character(code: KeyCode) -> Option<char> {
    Some(match code {
        KeyCode::Digit0 | KeyCode::Numpad0 => '0',
        KeyCode::Digit1 | KeyCode::Numpad1 => '1',
        KeyCode::Digit2 | KeyCode::Numpad2 => '2',
        KeyCode::Digit3 | KeyCode::Numpad3 => '3',
        KeyCode::Digit4 | KeyCode::Numpad4 => '4',
        KeyCode::Digit5 | KeyCode::Numpad5 => '5',
        KeyCode::Digit6 | KeyCode::Numpad6 => '6',
        KeyCode::Digit7 | KeyCode::Numpad7 => '7',
        KeyCode::Digit8 | KeyCode::Numpad8 => '8',
        KeyCode::Digit9 | KeyCode::Numpad9 => '9',
        KeyCode::Period | KeyCode::NumpadDecimal => '.',
        _ => return None,
    })
}

fn parse_quantity_entry(entry: &str, kind: crafting::ExactQuantity) -> Result<u128, String> {
    if kind.precision() == 0 {
        return entry
            .parse::<u64>()
            .ok()
            .filter(|n| *n != 0 && entry.bytes().all(|b| b.is_ascii_digit()))
            .map(u128::from)
            .ok_or_else(|| "Enter a positive whole batch count".to_owned());
    }
    let (whole, fraction) = entry.split_once('.').unwrap_or((entry, ""));
    let precision = kind.precision();
    let invalid = || {
        format!(
            "Enter positive {} with at most {} decimal places",
            kind.label(),
            if precision == 3 { "three" } else { "nine" }
        )
    };
    if whole.is_empty()
        || fraction.len() > precision as usize
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err(invalid());
    }
    let whole = whole.parse::<u128>().map_err(|_| invalid())?;
    let fractional =
        fraction.parse::<u128>().unwrap_or(0) * 10_u128.pow(precision - fraction.len() as u32);
    whole
        .checked_mul(10_u128.pow(precision))
        .and_then(|n| n.checked_add(fractional))
        .filter(|n| *n != 0)
        .ok_or_else(invalid)
}

pub(crate) fn direction(camera: &Camera) -> Result<ViewDirection, String> {
    let [x, y, z] = camera
        .forward()
        .normalize()
        .to_array()
        .map(|v| (v as f64 * 1_000_000.0).round() as i32);
    ViewDirection::new(x, y, z).map_err(|e| e.to_string())
}

fn movement(camera: &Camera, keys: &HashSet<KeyCode>) -> Result<PlayerControlInput, String> {
    let held = |key| keys.contains(&key);
    let (forward, right) = camera.ground_axes();
    let signed = |a, b| i32::from(held(a)) as f32 - i32::from(held(b)) as f32;
    let v = forward * signed(KeyCode::KeyW, KeyCode::KeyS)
        + right * signed(KeyCode::KeyD, KeyCode::KeyA);
    // Truncate inside the unit circle; rounding a diagonal outward would reject it.
    let v = v.normalize_or_zero() * 999_999.0;
    let horizontal =
        HorizontalControlInput::new(v.x as i32, v.z as i32).map_err(|e| e.to_string())?;
    Ok(PlayerControlInput::new(horizontal)
        .with_jump(held(KeyCode::Space))
        .with_crouch(held(KeyCode::KeyC))
        .with_sprint(held(KeyCode::ShiftLeft) || held(KeyCode::ShiftRight))
        .with_climb(held(KeyCode::ControlLeft) || held(KeyCode::ControlRight)))
}

/// Only scheduled, actor-visible work is eligible for explicit time acceleration.
fn has_scheduled_work(scene: &Scene) -> bool {
    if let Some(work) = crate::feedback::work(scene) {
        return !work.suspended;
    }
    project_player_local_production_jobs(&scene.state)
        .into_iter()
        .any(|job| matches!(job.release, ProductionOccupancyRelease::Scheduled(_)))
}

pub(crate) fn local_watch_start_blocker(scene: &Scene) -> Option<&'static str> {
    if scene.state.player_work().active().is_some()
        || scene.state.logistics().has_pending_direct_action()
    {
        return Some("Finish active or queued work before starting a watch");
    }
    work_speed_blocker(scene)
}

fn work_speed_blocker(scene: &Scene) -> Option<&'static str> {
    let Some(survival) = assess_survival(&scene.registries, &scene.state) else {
        return Some("No living player");
    };
    if survival.vitality() == Vitality::ZERO
        || survival.hunger() != HungerState::Fed
        || survival.hydration_state() != HydrationState::Hydrated
        || survival.thermal_comfort_state() != ThermalComfortState::Comfortable
    {
        return Some("Survival warning; check food, water or warmth");
    }
    let Some(player) = scene.state.logistics().player() else {
        return Some("No admitted player");
    };
    let body = player.body();
    if body.horizontal_velocity() != HorizontalVelocity::ZERO
        || body.vertical_velocity().nanometers_per_second() != 0
        || !player_body_is_grounded(&scene.registries, &scene.state)
    {
        return Some("Stand still on the ground");
    }
    let player = player.position();
    if available_nearby_kobold_scouts(&scene.registries, &scene.state).any(|resident| {
        let pos = resident.position();
        resident.is_defending()
            || (pos.x().abs_diff(player.x()) <= 2
                && pos.y().abs_diff(player.y()) <= 2
                && pos.z().abs_diff(player.z()) <= 2)
    }) {
        return Some("A visible resident is close or defensive");
    }
    None
}

impl Live {
    pub fn with_menu(menu: Option<Menu>, filter: Option<&str>) -> Self {
        let mut live = Self {
            menu,
            catalog_query: filter.unwrap_or_default().to_owned(),
            ..Self::default()
        };
        if menu.is_some_and(Menu::is_reference) {
            live.catalog_notice();
        }
        live
    }
    /// Select the adapter's encoding for subsequent checkpoints.
    pub fn set_save_compression(&mut self, compressed: bool) {
        self.compress_saves = compressed;
    }

    /// Save the current authoritative frame without sampling pending input.
    /// The file is independent of menu state and other adapter-only attention.
    pub fn checkpoint(&mut self, scene: &Scene, directory: &std::path::Path) {
        self.close_menu();
        self.restore_pending = false;
        self.notice = match crate::publish_checkpoint(scene, directory, self.compress_saves) {
            Ok(path) => {
                let format = if self.compress_saves {
                    " (compressed)"
                } else {
                    ""
                };
                let message = format!("Saved {}{format}", path.display());
                self.last_checkpoint = Some(path);
                message
            }
            Err(error) => {
                eprintln!("checkpoint failed: {error}");
                format!("Save failed: {error}")
            }
        };
    }

    /// Two distinct F9 presses are required. Confirming supplies only the
    /// path; the window validates and prepares the replacement before swapping.
    pub fn request_checkpoint_restore(&mut self) -> Option<std::path::PathBuf> {
        self.close_menu();
        let Some(path) = self.last_checkpoint.as_ref() else {
            self.notice = "No checkpoint saved this session. F5 to save first.".to_owned();
            return None;
        };
        if self.restore_pending {
            self.restore_pending = false;
            return Some(path.clone());
        }
        self.restore_pending = true;
        self.notice =
            "F9 again: restore last checkpoint; unsaved progress lost. Esc cancels.".to_owned();
        None
    }

    pub fn cancel_checkpoint_restore(&mut self) -> bool {
        if self
            .save_browser
            .as_mut()
            .is_some_and(|browser| browser.cancel_confirmation())
        {
            self.notice = "Restore cancelled.".to_owned();
            return true;
        }
        if !self.restore_pending {
            return false;
        }
        self.restore_pending = false;
        self.notice = "Restore cancelled.".to_owned();
        true
    }

    /// Reset ephemeral selections, queued inputs and animation on successful load.
    pub fn checkpoint_restored(&mut self, path: std::path::PathBuf) {
        *self = Self {
            notice: format!("Restored {}", path.display()),
            last_checkpoint: Some(path),
            compress_saves: self.compress_saves,
            ..Self::default()
        };
    }

    pub fn open_save_browser(&mut self, directory: &std::path::Path) {
        self.close_menu();
        self.restore_pending = false;
        match crate::save_browser::SaveBrowser::open(directory) {
            Ok(browser) => {
                self.save_browser = Some(browser);
                self.notice = "Select a save; Enter twice restores it.".to_owned();
            }
            Err(error) => self.notice = error,
        }
    }

    pub fn save_browser_view(&self) -> Option<crate::save_browser::BrowserView> {
        self.save_browser.as_ref().map(|browser| browser.view())
    }

    pub fn save_browser_open(&self) -> bool {
        self.save_browser.is_some()
    }

    pub fn save_browser_text(&mut self, text: &str) {
        if let Some(browser) = &mut self.save_browser {
            browser.text(text);
        }
    }

    pub fn save_browser_key(&mut self, code: KeyCode) -> Option<std::path::PathBuf> {
        if matches!(code, KeyCode::Escape | KeyCode::F8) {
            self.close_menu();
            self.notice = "Save browser closed.".to_owned();
            return None;
        }
        let browser = self.save_browser.as_mut()?;
        let path = browser.key(code);
        self.notice = browser.notice();
        path
    }

    pub fn close_menu(&mut self) {
        self.save_browser = None;
        if self.menu.is_some_and(Menu::is_reference)
            || self.catalog_editing
            || self.notice.starts_with("Filter:")
        {
            self.notice.clear();
        }
        self.menu = None;
        self.cursor = 0;
        self.quantity_entry = None;
        self.meal_draft = crafting::MealDraft::default();
        self.catalog_query.clear();
        self.catalog_editing = false;
        self.handbook_selection = None;
        self.release();
    }
    pub fn menu_open(&self) -> bool {
        self.menu.is_some() || self.save_browser.is_some()
    }
    pub fn menu(&self) -> Option<Menu> {
        self.menu
    }
    pub fn completion(&self, scene: &Scene) -> Option<&str> {
        let (at, label) = self.completed.as_ref()?;
        (scene.state.control_tick().value().saturating_sub(*at) < 40).then_some(label.as_str())
    }
    pub fn animation_fraction(&self) -> f32 {
        (self.accumulator / CONTROL_SECONDS).clamp(0.0, 1.0) as f32
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn catalog_editing(&self) -> bool {
        self.catalog_editing
    }

    pub fn handbook_detail(&self) -> bool {
        self.handbook_selection.is_some()
    }
    pub fn catalog_text(&mut self, text: &str) {
        if self.catalog_editing {
            self.catalog_query.extend(
                text.chars()
                    .filter(|c| c.is_ascii_graphic() || *c == ' ')
                    .take(REFERENCE_QUERY_MAX_LEN.saturating_sub(self.catalog_query.len())),
            );
            self.cursor = 0;
            self.catalog_notice();
        }
    }
    fn catalog_notice(&mut self) {
        if self.handbook_detail() {
            self.notice = "Authored relationships | Backspace returns to material list".to_owned();
            return;
        }
        self.notice = format!(
            "{}: {}{}",
            if self.catalog_editing {
                "Find (Enter confirms)"
            } else {
                "Filter"
            },
            if self.catalog_query.is_empty() {
                "all"
            } else {
                &self.catalog_query
            },
            if self.catalog_editing { "_" } else { "" }
        );
    }

    pub fn local_filter(&self) -> Option<&str> {
        self.menu
            .filter(|menu| !menu.is_reference())
            .and_then(|_| (!self.catalog_query.is_empty()).then_some(self.catalog_query.as_str()))
    }

    pub fn visible_inventory_rows(&self, scene: &Scene) -> Vec<InventoryRow> {
        let mut rows = inventory_rows(scene);
        let query = self.catalog_query.trim().to_ascii_lowercase();
        if !query.is_empty() {
            rows.retain(|row| row.label.to_ascii_lowercase().contains(&query));
        }
        rows
    }

    pub fn craft_rows(&self, scene: &Scene, menu: Menu) -> Vec<crafting::CraftRow> {
        match menu {
            Menu::Catalog => crafting::catalog_rows(scene, &self.catalog_query),
            Menu::Handbook => {
                crafting::handbook_rows(scene, &self.catalog_query, self.handbook_selection)
            }
            _ => {
                let mut rows = if menu == Menu::Geology {
                    crafting::geology_rows(scene, 1 + i64::from(self.survey_width_index))
                } else {
                    crafting::rows(scene, menu)
                };
                let query = self.catalog_query.trim().to_ascii_lowercase();
                if !query.is_empty() {
                    rows.retain(|row| row.label.to_ascii_lowercase().contains(&query));
                }
                // The draft and its explicit serve action must stay accessible
                // even while the player searches for another food portion.
                if menu == Menu::Provisions {
                    let mut draft = self.meal_draft.rows(scene);
                    draft.extend(rows);
                    return draft;
                }
                rows
            }
        }
    }
    fn catalog_key(&mut self, scene: &Scene, code: KeyCode) -> bool {
        if self.catalog_editing {
            match code {
                KeyCode::Enter | KeyCode::NumpadEnter => self.catalog_editing = false,
                KeyCode::Backspace => {
                    self.catalog_query.pop();
                    self.cursor = 0;
                }
                _ => return true,
            }
            self.catalog_notice();
            return true;
        }
        match code {
            KeyCode::KeyE
            | KeyCode::KeyI
            | KeyCode::KeyF
            | KeyCode::KeyG
            | KeyCode::KeyJ
            | KeyCode::KeyN
            | KeyCode::KeyU
            | KeyCode::KeyP
            | KeyCode::KeyH
            | KeyCode::KeyK
            | KeyCode::KeyL
            | KeyCode::KeyM
            | KeyCode::KeyO
            | KeyCode::KeyT
            | KeyCode::F1 => {
                return false;
            }
            KeyCode::Enter | KeyCode::NumpadEnter
                if self.menu == Some(Menu::Handbook) && !self.handbook_detail() =>
            {
                self.handbook_selection =
                    crafting::handbook_selection(scene, &self.catalog_query, self.cursor);
                self.cursor = 0;
                self.catalog_notice();
            }
            KeyCode::Slash => {
                self.handbook_selection = None;
                self.cursor = 0;
                self.catalog_editing = true;
                self.catalog_notice();
            }
            KeyCode::Backspace => {
                if self.handbook_selection.take().is_none() {
                    self.catalog_query.clear();
                }
                self.cursor = 0;
                self.catalog_notice();
            }
            KeyCode::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::PageUp => self.cursor = self.cursor.saturating_sub(10),
            KeyCode::Home => self.cursor = 0,
            KeyCode::ArrowDown | KeyCode::PageDown | KeyCode::End => {
                let last = self
                    .craft_rows(scene, self.menu.expect("reference menu"))
                    .len()
                    .saturating_sub(1);
                self.cursor = match code {
                    KeyCode::ArrowDown => (self.cursor + 1).min(last),
                    KeyCode::PageDown => (self.cursor + 10).min(last),
                    _ => last,
                };
            }
            _ => {}
        }
        true
    }

    /// Action menus use the same paused search editor as reference menus,
    /// but Enter outside the editor retains its ordinary action semantics.
    fn menu_search_key(&mut self, scene: &Scene, code: KeyCode) -> bool {
        self.menu.is_some_and(|menu| {
            menu.is_reference()
                || self.catalog_editing
                || matches!(code, KeyCode::Slash | KeyCode::Backspace)
        }) && self.catalog_key(scene, code)
    }

    pub fn accelerated_work(&self) -> bool {
        self.accelerated_work
    }
    pub fn release(&mut self) {
        self.local_watch = None;
        self.accumulator = 0.0;
        self.accelerated_work = false;
        self.work_speed_interrupted = false;
        self.primary_held = false;
        self.secondary_held = false;
        self.primary_pressed = false;
        self.secondary_pressed = false;
        self.slot = None;
        self.drop = false;
        self.combat = None;
    }

    pub fn mouse(&mut self, button: MouseButton, pressed: bool) {
        match button {
            MouseButton::Left => {
                self.primary_held = pressed;
                self.primary_pressed |= pressed;
            }
            MouseButton::Right => {
                self.secondary_held = pressed;
                self.secondary_pressed |= pressed;
            }
            _ => {}
        }
    }

    pub fn key(&mut self, scene: &mut Scene, code: KeyCode) {
        if self.quantity_entry.is_some() {
            self.quantity_entry_key(scene, code);
            return;
        }
        if self.menu_search_key(scene, code) {
            return;
        }
        if !self.menu_open()
            && let Some(combat) = CombatKey::from_key(code)
        {
            self.combat = Some(combat);
            return;
        }
        if let Some(slot) = slot_for_key(code) {
            if self.menu_open() {
                let result =
                    deep_hearth::logistics::validate_select_quick_access_slot(&scene.state, slot)
                        .map_err(|e| e.to_string())
                        .and_then(|plan| plan.commit(&mut scene.state).map_err(|e| e.to_string()));
                if let Err(error) = result {
                    self.notice = error;
                }
            } else {
                self.slot = Some(slot);
            }
            return;
        }
        match code {
            KeyCode::Delete if !self.menu_open() => self.cancel_work(scene),
            KeyCode::KeyE => self.toggle_menu(Menu::Inventory),
            KeyCode::KeyF => self.toggle_menu(Menu::Recipes),
            KeyCode::KeyI => self.toggle_menu(Menu::Catalog),
            KeyCode::F1 => self.toggle_menu(Menu::Handbook),
            KeyCode::KeyG => self.toggle_menu(Menu::Assembly),
            KeyCode::KeyH => self.toggle_menu(Menu::Gather),
            KeyCode::KeyT => self.toggle_menu(Menu::Storage),
            KeyCode::KeyJ => self.toggle_menu(Menu::Garden),
            KeyCode::KeyK => self.toggle_menu(Menu::Thermal),
            KeyCode::KeyL => self.toggle_menu(Menu::Provisions),
            KeyCode::KeyM => self.toggle_menu(Menu::Geology),
            KeyCode::ArrowLeft | KeyCode::ArrowRight if self.menu == Some(Menu::Geology) => {
                self.survey_width_index = if code == KeyCode::ArrowLeft {
                    self.survey_width_index.saturating_sub(1)
                } else {
                    (self.survey_width_index + 1).min(3)
                };
                self.cursor = 0;
                let width = 1 + self.survey_width_index;
                self.notice = format!("Survey footprint {width}x{width}; mining remains local");
            }
            KeyCode::KeyP => self.toggle_menu(Menu::Power),
            KeyCode::KeyO => self.toggle_menu(Menu::PoweredOre),
            KeyCode::KeyU => self.toggle_menu(Menu::PoweredCraft),
            KeyCode::KeyN => self.toggle_menu(Menu::Structures),
            KeyCode::KeyQ if !self.menu_open() => self.drop = true,
            KeyCode::KeyB if self.menu_open() => self.align_boundary(scene),
            KeyCode::KeyR => {
                self.meal_draft = crafting::MealDraft::default();
                let result =
                    deep_hearth::player::validate_respawn_player(&scene.registries, &scene.state)
                        .map_err(|e| e.to_string())
                        .and_then(|plan| plan.commit(&mut scene.state).map_err(|e| e.to_string()));
                self.notice = result.map_or_else(
                    |e| e,
                    |_| {
                        self.refresh = true;
                        "Respawned".to_owned()
                    },
                );
            }
            _ if self.menu == Some(Menu::Inventory) => self.inventory_key(scene, code),
            _ if self.menu_open() => self.craft_key(scene, code),
            _ => {}
        }
    }

    fn cancel_work(&mut self, scene: &mut Scene) {
        let label = crate::feedback::work(scene).map(|work| work.label);
        match deep_hearth::labor::cancel_player_work(&scene.registries, &mut scene.state) {
            Ok(stopped) => {
                self.release();
                self.work_speed_interrupted = true;
                self.refresh = true;
                self.notice = match stopped {
                    PlayerWork::ManualProduction { job } => {
                        format!("Batch #{} paused; F to resume", job.value())
                    }
                    PlayerWork::StructuralConstruction { work } => format!(
                        "Member #{} remains planned; N to finish",
                        work.element().value()
                    ),
                    PlayerWork::ManualPower { .. } => {
                        "Stopped generating; no charge credited".to_owned()
                    }
                    PlayerWork::EquipmentMaintenance { .. } => {
                        "Stopped service; paid parts and earned recovery retained".to_owned()
                    }
                    _ => format!(
                        "Stopped {}; elapsed costs retained",
                        label.unwrap_or("work").to_ascii_lowercase()
                    ),
                };
            }
            Err(error) => self.notice = error.to_string(),
        }
    }

    fn toggle_menu(&mut self, menu: Menu) {
        if self.menu.is_some_and(Menu::is_reference) || self.notice.starts_with("Filter:") {
            self.notice.clear();
        }
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        self.cursor = 0;
        self.meal_draft = crafting::MealDraft::default();
        self.catalog_query.clear();
        self.catalog_editing = false;
        self.handbook_selection = None;
        if self.menu.is_some_and(Menu::is_reference) {
            self.catalog_notice();
        }
        self.release();
    }

    fn align_boundary(&mut self, scene: &mut Scene) {
        if !scene.state.control_tick().is_simulation_boundary() {
            self.meal_draft = crafting::MealDraft::default();
        }
        let result = (|| -> Result<(), String> {
            while !scene.state.control_tick().is_simulation_boundary() {
                let _ = advance_control_tick_with_direct_input(
                    &scene.registries,
                    &mut scene.state,
                    PlayerDirectControlInput::NEUTRAL,
                )
                .map_err(|e| e.to_string())?;
                self.refresh = true;
            }
            Ok(())
        })();
        self.notice = result.map_or_else(|e| e, |_| "At work boundary. Choose again.".to_owned());
        self.cursor = 0;
    }

    fn meal_draft_key(&mut self, scene: &Scene, code: KeyCode) -> bool {
        if self.menu != Some(Menu::Provisions) {
            return false;
        }
        match code {
            KeyCode::Delete => {
                self.meal_draft = crafting::MealDraft::default();
                self.cursor = 0;
                self.notice = "Mixed meal draft cleared".to_owned();
            }
            KeyCode::KeyY => {
                if !scene.state.control_tick().is_simulation_boundary() {
                    self.notice = "Press B to settle, then select food for the meal".to_owned();
                } else if let Some(row) = self
                    .craft_rows(scene, Menu::Provisions)
                    .into_iter()
                    .nth(self.cursor)
                    .filter(|row| row.meal_food().is_some())
                {
                    self.notice = "Grams: Enter sets meal portion, X cancels".to_owned();
                    self.quantity_entry = Some((row, String::new(), QuantityPurpose::MealPortion));
                } else {
                    self.notice = "Select an available food row first".to_owned();
                }
            }
            _ => return false,
        }
        true
    }

    fn craft_key(&mut self, scene: &mut Scene, code: KeyCode) {
        let Some(menu) = self.menu else {
            return;
        };
        if self.meal_draft_key(scene, code) {
            return;
        }
        let rows = self.craft_rows(scene, menu);
        let temperature_entry = code == KeyCode::Enter
            && rows.get(self.cursor).is_some_and(|row| {
                matches!(
                    row.exact_quantity(),
                    Some(crafting::ExactQuantity::TargetKelvin)
                )
            });
        if (code == KeyCode::KeyX || temperature_entry)
            && matches!(
                menu,
                Menu::Storage
                    | Menu::Power
                    | Menu::Thermal
                    | Menu::PoweredOre
                    | Menu::Recipes
                    | Menu::PoweredCraft
                    | Menu::Gather
                    | Menu::Geology
                    | Menu::Provisions
                    | Menu::Structures
            )
        {
            if let Some((row, kind)) = rows
                .into_iter()
                .nth(self.cursor)
                .and_then(|row| row.exact_quantity().map(|kind| (row, kind)))
            {
                if row.needs_boundary() && !scene.state.control_tick().is_simulation_boundary() {
                    self.notice =
                        "Press B to settle to a work boundary, then choose again".to_owned();
                    return;
                }
                self.notice = format!("{}: type amount, Enter acts, X cancels", kind.label());
                self.quantity_entry = Some((row, String::new(), QuantityPurpose::Execute));
            } else {
                self.notice = "Select a quantity-enabled action first".to_owned();
            }
            return;
        }
        match code {
            KeyCode::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1).min(rows.len().saturating_sub(1)),
            KeyCode::PageUp => self.cursor = self.cursor.saturating_sub(10),
            KeyCode::PageDown => self.cursor = (self.cursor + 10).min(rows.len().saturating_sub(1)),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = rows.len().saturating_sub(1),
            KeyCode::Enter => {
                let Some(row) = rows.get(self.cursor) else {
                    return;
                };
                if row.needs_boundary() && !scene.state.control_tick().is_simulation_boundary() {
                    self.notice =
                        "Press B to settle to a work boundary, then choose the action again"
                            .to_owned();
                    return;
                }
                match self.execute_menu_row(scene, row, None) {
                    Ok(message) => {
                        self.refresh = true;
                        self.notice = message;
                        self.meal_draft = crafting::MealDraft::default();
                        if !row.keeps_menu_open() || self.local_watch.is_some() {
                            self.menu = None;
                        }
                        self.cursor = 0;
                    }
                    Err(error) => self.notice = error,
                }
            }
            _ => {}
        }
    }

    fn execute_menu_row(
        &mut self,
        scene: &mut Scene,
        row: &crafting::CraftRow,
        exact: Option<u128>,
    ) -> Result<String, String> {
        if let Some((resource, position)) = row.crop_watch_target() {
            let plot = player_shrub_plot(&scene.registries, &scene.state, resource, position)
                .ok_or("Selected crop no longer locally observable")?;
            if !plot.can_watch() {
                return Err("Select a recovering or viable dormant crop; inspect J".to_owned());
            }
            return self.arm_local_watch(scene, WatchTarget::Crop(resource, position));
        }
        if let Some(phase) = row.daylight_watch_phase() {
            return self.arm_local_watch(scene, WatchTarget::Daylight(phase));
        }
        if let Some(store) = row.water_watch_store() {
            return self.arm_water_watch(scene, store, exact);
        }
        if let Some(store) = row.charge_watch_store() {
            return self.arm_line_charge_watch(scene, store, exact);
        }
        if let Some(store) = row.energy_watch_store() {
            return self.arm_energy_watch(scene, store);
        }
        if let Some(pile) = row.cooling_watch_stockpile() {
            return self.arm_cooling_watch(scene, pile);
        }
        match exact {
            Some(value) => row.execute_exact_quantity(scene, value),
            None => row.execute(scene),
        }
    }

    fn arm_water_watch(
        &mut self,
        scene: &Scene,
        store: FluidStoreId,
        exact: Option<u128>,
    ) -> Result<String, String> {
        let status = player_water_collection_status(&scene.registries, &scene.state, store)
            .ok_or("Select a local spring basin or ground water jar")?;
        let target = match exact {
            Some(value) => {
                Volume::from_microliters(u64::try_from(value).map_err(|_| "Volume too large")?)
            }
            None => status.capacity,
        };
        if target.is_zero() || target > status.capacity {
            let kind = if status.natural_basin {
                "spring"
            } else {
                "jar"
            };
            return Err(format!(
                "Target must be positive and within {kind} capacity"
            ));
        }
        if status.stored >= target {
            return Err("Water store already meets target".to_owned());
        }
        if !status.can_watch() {
            if status.natural_basin {
                return Err(
                    "Covered spring needs open sky, retained snow or connected supply".to_owned(),
                );
            }
            return Err("Jar needs rain collection or connected supply".to_owned());
        }
        self.arm_local_watch(scene, WatchTarget::Water { store, target })
    }

    fn arm_line_charge_watch(
        &mut self,
        scene: &Scene,
        store: EnergyStoreId,
        exact: Option<u128>,
    ) -> Result<String, String> {
        let status = deep_hearth::energy::player_passive_charge_status(
            &scene.registries,
            &scene.state,
            store,
        )
        .ok_or("Select a local nonthermal energy store")?;
        let target = exact.map_or(status.capacity, Energy::from_nanojoules);
        if target.is_zero() || target > status.capacity {
            return Err("Target must be positive and within energy store capacity".to_owned());
        }
        if status.stored >= target {
            return Err("Energy store already meets target".to_owned());
        }
        if !status.can_watch() {
            return Err(
                "Store has no projected passive charge or exposed wind-backed route".to_owned(),
            );
        }
        self.arm_local_watch(scene, WatchTarget::LineCharge { store, target })
    }

    fn arm_energy_watch(&mut self, scene: &Scene, store: EnergyStoreId) -> Result<String, String> {
        let record = local_energy_store(scene, store).ok_or("Select a local energy store")?;
        if record.stored().is_zero() {
            return Err("Energy store already empty".to_owned());
        }
        passive_dissipation_ticks_until_empty(
            &scene.registries,
            record.definition(),
            record.stored(),
        )
        .map_err(|error| error.to_string())?
        .ok_or("Store has no passive discharge; use an authored consuming operation")?;
        self.arm_local_watch(scene, WatchTarget::EnergyEmpty(store))
    }

    fn arm_cooling_watch(&mut self, scene: &Scene, pile: StockpileId) -> Result<String, String> {
        let projection =
            project_player_ambient_solid_cooling(&scene.registries, &scene.state, pile)
                .ok_or("Select local open ground containing solid material")?;
        let horizon = projection
            .ready_horizon()
            .ok_or("Ambient air cannot cool the solids to their handling or food intake limit")?;
        if horizon.is_zero() {
            return Err(if projection.contains_food() {
                "Ground solids already within handling and food intake limits"
            } else {
                "Ground solids already hand-safe"
            }
            .to_owned());
        }
        self.arm_local_watch(scene, WatchTarget::Cooling(pile))
    }

    fn arm_local_watch(&mut self, scene: &Scene, target: WatchTarget) -> Result<String, String> {
        if let Some(reason) = local_watch_start_blocker(scene) {
            return Err(reason.to_owned());
        }
        let deadline = if let WatchTarget::Daylight(phase) = target {
            let span = scene
                .registries
                .core()
                .calendar()
                .ticks_until_day_phase(scene.state.tick(), phase)
                .ok_or("Daylight phase unavailable")?;
            if span.is_zero() {
                return Err("Already in the selected daylight phase".to_owned());
            }
            scene
                .state
                .tick()
                .checked_add_executable_span(span)
                .and_then(ControlTick::from_simulation_tick)
                .ok_or("Daylight deadline exceeds the clock range")?
        } else {
            scene
                .state
                .control_tick()
                .checked_add_steps(LOCAL_WATCH_TICKS)
                .unwrap_or(ControlTick::MAX_COMPLETE)
        };
        let watch = LocalWatch {
            target,
            deadline,
            fires: project_player_nearby_warmth_sources(&scene.registries, &scene.state),
        };
        let message = format!("Hold V: {}", watch.target.label(scene));
        self.local_watch = Some(watch);
        self.work_speed_interrupted = false;
        Ok(message)
    }

    pub fn watch_label(&self, scene: &Scene) -> Option<String> {
        self.local_watch
            .as_ref()
            .map(|watch| format!("Hold V: {}", watch.target.label(scene)))
    }

    fn stop_local_watch(&mut self, scene: &Scene, reason: &str) {
        if let Some(watch) = self.local_watch.take() {
            let label = watch.target.label(scene);
            self.stop_work_speed(reason);
            self.notice = format!("{reason} | {label}. Re-arm in menu.");
        }
    }

    fn quantity_entry_key(&mut self, scene: &mut Scene, code: KeyCode) {
        let Some((mut row, mut entry, purpose)) = self.quantity_entry.take() else {
            return;
        };
        let kind = row.exact_quantity().expect("quantity entry row");
        match code {
            KeyCode::KeyX => {
                self.notice = "Quantity entry cancelled".to_owned();
                return;
            }
            KeyCode::Enter | KeyCode::NumpadEnter
                if matches!(
                    kind,
                    crafting::ExactQuantity::TargetKelvin
                        | crafting::ExactQuantity::OrderBatchGrams
                ) =>
            {
                match parse_quantity_entry(&entry, kind).and_then(|value| {
                    if matches!(kind, crafting::ExactQuantity::TargetKelvin) {
                        row.select_temperature(value)
                    } else {
                        row.select_order_mass(scene, value)
                    }
                }) {
                    Ok(message) => {
                        self.notice = message;
                        self.quantity_entry = Some((row, String::new(), purpose));
                    }
                    Err(error) => {
                        self.notice = format!("{error}; Backspace edits, X cancels");
                        self.quantity_entry = Some((row, entry, purpose));
                    }
                }
                return;
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                if purpose == QuantityPurpose::MealPortion {
                    let result = parse_quantity_entry(&entry, kind)
                        .and_then(|value| {
                            u64::try_from(value).map_err(|_| "Mass too large".to_owned())
                        })
                        .and_then(|value| {
                            self.meal_draft.add(
                                row.meal_food().expect("food row"),
                                deep_hearth::core::quantity::Mass::from_milligrams(value),
                            )
                        });
                    match result {
                        Ok(message) => {
                            self.notice = message;
                            self.cursor = 0;
                        }
                        Err(error) => {
                            self.notice = format!("{error}; Backspace edits, X cancels");
                            self.quantity_entry = Some((row, entry, purpose));
                        }
                    }
                    return;
                }
                match parse_quantity_entry(&entry, kind)
                    .and_then(|value| self.execute_menu_row(scene, &row, Some(value)))
                {
                    Ok(message) => {
                        self.refresh = true;
                        self.notice = message;
                        self.meal_draft = crafting::MealDraft::default();
                        if !row.keeps_menu_open() || self.local_watch.is_some() {
                            self.menu = None;
                        }
                        self.cursor = 0;
                        return;
                    }
                    Err(error) => {
                        self.notice = format!("{error}; Backspace edits, X cancels");
                        self.quantity_entry = Some((row, entry, purpose));
                        return;
                    }
                }
            }
            KeyCode::Backspace => {
                entry.pop();
            }
            _ => {
                if let Some(c) = quantity_entry_character(code).filter(|_| entry.len() < 48) {
                    if c != '.' || (kind.precision() > 0 && !entry.contains('.')) {
                        entry.push(c);
                    }
                }
            }
        }
        let verb = if purpose == QuantityPurpose::MealPortion {
            "sets portion"
        } else {
            "acts"
        };
        self.notice = format!(
            "{}: {entry} | Enter {verb}, Backspace edits, X cancels",
            kind.label()
        );
        self.quantity_entry = Some((row, entry, purpose));
    }

    fn inventory_key(&mut self, scene: &mut Scene, code: KeyCode) {
        let rows = self.visible_inventory_rows(scene);
        match code {
            KeyCode::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1).min(rows.len().saturating_sub(1)),
            KeyCode::PageUp => self.cursor = self.cursor.saturating_sub(10),
            KeyCode::PageDown => self.cursor = (self.cursor + 10).min(rows.len().saturating_sub(1)),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = rows.len().saturating_sub(1),
            KeyCode::Enter => {
                if let Some(row) = rows.get(self.cursor) {
                    let result = bind_row(scene, row);
                    self.notice = result.map_or_else(
                        |e| e,
                        |_| {
                            self.refresh = true;
                            format!(
                                "{} {}",
                                if row.local { "Took" } else { "Selected" },
                                row.label
                            )
                        },
                    );
                    self.cursor = self
                        .cursor
                        .min(self.visible_inventory_rows(scene).len().saturating_sub(1));
                }
            }
            _ => {}
        }
    }

    fn sample(
        &mut self,
        camera: &Camera,
        keys: &HashSet<KeyCode>,
    ) -> Result<PlayerDirectControlInput, String> {
        let mut input = PlayerDirectControlInput::new(movement(camera, keys)?);
        if let Some(slot) = self.slot.take() {
            input = input.with_quick_access_slot(slot);
        }
        if let Some(combat) = self.combat.take() {
            self.primary_pressed = false;
            input = input.with_primary(combat.intent(direction(camera)?));
        } else if self.primary_held || std::mem::take(&mut self.primary_pressed) {
            self.primary_pressed = false;
            input = input.with_primary(PrimaryControlIntent::break_target(direction(camera)?));
        }
        let pressed = std::mem::take(&mut self.secondary_pressed);
        if pressed || self.secondary_held {
            let direction = direction(camera)?;
            input = input.with_secondary(if pressed {
                SecondaryControlIntent::UseActive { direction }
            } else {
                SecondaryControlIntent::RepeatActive { direction }
            });
        }
        if std::mem::take(&mut self.drop) {
            input = input.with_drop_active_selection();
        }
        Ok(input)
    }

    fn stop_work_speed(&mut self, reason: &str) {
        self.accelerated_work = false;
        self.work_speed_interrupted = true;
        self.accumulator = 0.0;
        self.notice = format!("{reason}. Release V to accelerate again.");
    }

    fn update_timing(
        &mut self,
        scene: &Scene,
        keys: &HashSet<KeyCode>,
        elapsed: f64,
        captured: bool,
    ) {
        self.accelerated_work = false;
        if !keys.contains(&KeyCode::KeyV) {
            self.work_speed_interrupted = false;
        }
        if !captured || self.menu_open() {
            self.accumulator = 0.0;
            return;
        }
        let neutral = !self.primary_held
            && !self.secondary_held
            && !self.primary_pressed
            && !self.secondary_pressed
            && self.slot.is_none()
            && !self.drop
            && self.combat.is_none();
        let v_only = keys.len() == 1 && keys.contains(&KeyCode::KeyV);
        if self.local_watch.is_some() && (!neutral || (!keys.is_empty() && !v_only)) {
            self.stop_local_watch(scene, "Watch cancelled by input");
        }
        let wants_speed = v_only
            && neutral
            && !self.work_speed_interrupted
            && (self.local_watch.is_some() || has_scheduled_work(scene));
        if wants_speed {
            if let Some(reason) = work_speed_blocker(scene) {
                if self.local_watch.is_some() {
                    self.stop_local_watch(scene, reason);
                } else {
                    self.stop_work_speed(reason);
                }
            } else {
                self.accelerated_work = true;
            }
        }
        let rate = if self.accelerated_work {
            WORK_SPEED
        } else {
            1.0
        };
        self.accumulator += elapsed.clamp(0.0, MAX_FRAME_SECONDS) * rate;
    }

    fn acceleration_stop_reason(
        scene: &Scene,
        initial_work: Option<PlayerWork>,
        initial_vitality: Option<Vitality>,
        outcome: &deep_hearth::simulation::ControlTickOutcome,
        completed: bool,
        watched_fires: &[NearbyWarmthSource],
    ) -> Option<&'static str> {
        let vitality = scene.state.survival().player().map(|p| p.vitality());
        if vitality < initial_vitality {
            return Some("Vitality decreased");
        }
        if outcome.simulation().is_some()
            && player_nearby_warmth_source_lost(&scene.registries, &scene.state, watched_fires)
        {
            return Some(
                if matches!(
                    scene.state.player_work().active(),
                    Some(PlayerWork::Sleeping { .. })
                ) {
                    "Nearby fire stopped providing warmth; open L to wake"
                } else {
                    "Nearby fire stopped providing warmth; reassess before continuing"
                },
            );
        }
        if completed || scene.state.player_work().active() != initial_work {
            return Some("Work finished or changed");
        }
        if outcome.simulation().is_some() {
            if !has_scheduled_work(scene) {
                return Some("No running work remains");
            }
            return work_speed_blocker(scene);
        }
        None
    }

    fn stop_timing_after_tick(
        &mut self,
        scene: &Scene,
        initial_work: Option<PlayerWork>,
        initial_vitality: Option<Vitality>,
        outcome: &deep_hearth::simulation::ControlTickOutcome,
        completed: bool,
        watched_fires: &[NearbyWarmthSource],
    ) -> bool {
        if let Some(watch) = &self.local_watch {
            let reason = if completed || scene.state.player_work().active() != initial_work {
                Some("Other work finished or changed")
            } else if scene.state.survival().player().map(|p| p.vitality()) < initial_vitality {
                Some("Vitality decreased")
            } else if outcome.simulation().is_some() || scene.state.control_tick() >= watch.deadline
            {
                watch.stop_reason(scene)
            } else {
                None
            };
            if let Some(reason) = reason {
                self.stop_local_watch(scene, reason);
                return true;
            }
        } else if self.accelerated_work
            && let Some(reason) = Self::acceleration_stop_reason(
                scene,
                initial_work,
                initial_vitality,
                outcome,
                completed,
                watched_fires,
            )
        {
            self.stop_work_speed(reason);
            return true;
        }
        false
    }

    pub fn advance(
        &mut self,
        scene: &mut Scene,
        camera: &mut Camera,
        keys: &HashSet<KeyCode>,
        elapsed: f64,
        captured: bool,
    ) -> Result<Option<SceneChanges>, String> {
        self.update_timing(scene, keys, elapsed, captured);
        let initial_work = scene.state.player_work().active();
        let initial_vitality = scene.state.survival().player().map(|p| p.vitality());
        let watched_fires = if self.accelerated_work && self.local_watch.is_none() {
            project_player_nearby_warmth_sources(&scene.registries, &scene.state)
        } else {
            Vec::new()
        };
        let mut changed = std::mem::take(&mut self.refresh);
        while self.accumulator >= CONTROL_SECONDS {
            self.accumulator -= CONTROL_SECONDS;
            let input = self.sample(camera, keys)?;
            let outcome =
                advance_control_tick_with_direct_input(&scene.registries, &mut scene.state, input)
                    .map_err(|e| e.to_string())?;
            changed = true;
            let completion = crate::feedback::completion(scene, &outcome);
            let completed = completion.is_some();
            if let Some(label) = completion {
                self.completed = Some((outcome.control_tick().value(), label));
            }
            if let Some(action) = outcome.primary_action() {
                self.notice = crate::feedback::primary(action);
            }
            if let Some(action) = outcome.secondary_action() {
                self.notice = crate::feedback::secondary(&scene.registries, action);
                if matches!(
                    action,
                    deep_hearth::simulation::SecondaryActionOutcome::EquipmentPlaced { .. }
                        | deep_hearth::simulation::SecondaryActionOutcome::EquipmentPickedUp { .. }
                ) {
                    // Do not turn a completed discrete equipment gesture
                    // into an unrelated empty-hand use.
                    self.secondary_held = false;
                }
            }
            if let Some(action) = outcome.active_selection_drop() {
                self.notice = crate::feedback::drop(&scene.registries, action);
            }
            if self.stop_timing_after_tick(
                scene,
                initial_work,
                initial_vitality,
                &outcome,
                completed,
                &watched_fires,
            ) {
                break;
            }
        }
        if !changed {
            return Ok(None);
        }
        let changes = scene.refresh_live()?;
        camera.position = Vec3::from_array(scene.spawn_eye());
        Ok(Some(changes))
    }
}

fn bind_row(scene: &mut Scene, row: &InventoryRow) -> Result<(), String> {
    if row.local {
        let PlayerActiveSelection::Equipment(id) = row.selection else {
            return Err("not equipment".to_owned());
        };
        validate_pickup_equipment(&scene.registries, &scene.state, id)
            .map_err(|e| e.to_string())?
            .commit(&mut scene.state)
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    validate_set_active_selection(&scene.registries, &scene.state, Some(row.selection))
        .map_err(|e| e.to_string())?
        .commit(&mut scene.state)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
