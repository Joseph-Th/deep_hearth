//! Live first-person input adapter. Only canonical control samples and owner operations change state.

use crate::camera::Camera;
use crate::crafting::{self, Menu};
use crate::scene::{Scene, SceneChanges};
use deep_hearth::logistics::{
    HorizontalControlInput, PlayerActiveSelection, PlayerControlInput, PlayerQuickAccessSlot,
    project_player_inventory, validate_pickup_equipment, validate_set_active_selection,
};
use deep_hearth::simulation::{
    PlayerDirectControlInput, PrimaryControlIntent, SecondaryControlIntent,
    advance_control_tick_with_direct_input,
};
use deep_hearth::spatial::ViewDirection;
use glam::Vec3;
use std::collections::HashSet;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

const CONTROL_SECONDS: f64 = 0.05;
const MAX_FRAME_SECONDS: f64 = 0.25;

#[derive(Default)]
pub struct Live {
    accumulator: f64,
    primary_held: bool,
    secondary_held: bool,
    primary_pressed: bool,
    secondary_pressed: bool,
    slot: Option<PlayerQuickAccessSlot>,
    drop: bool,
    menu: Option<Menu>,
    cursor: usize,
    refresh: bool,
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

impl Live {
    pub fn with_menu(menu: Option<Menu>) -> Self {
        Self {
            menu,
            ..Self::default()
        }
    }
    pub fn close_menu(&mut self) {
        self.menu = None;
        self.cursor = 0;
        self.release();
    }
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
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
    pub fn release(&mut self) {
        self.accumulator = 0.0;
        self.primary_held = false;
        self.secondary_held = false;
        self.primary_pressed = false;
        self.secondary_pressed = false;
        self.slot = None;
        self.drop = false;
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
            KeyCode::KeyE => self.toggle_menu(Menu::Inventory),
            KeyCode::KeyF => self.toggle_menu(Menu::Recipes),
            KeyCode::KeyG => self.toggle_menu(Menu::Assembly),
            KeyCode::KeyH => self.toggle_menu(Menu::Gather),
            KeyCode::KeyT => self.toggle_menu(Menu::Storage),
            KeyCode::KeyJ => self.toggle_menu(Menu::Garden),
            KeyCode::KeyK => self.toggle_menu(Menu::Thermal),
            KeyCode::KeyL => self.toggle_menu(Menu::Provisions),
            KeyCode::KeyM => self.toggle_menu(Menu::Geology),
            KeyCode::KeyP => self.toggle_menu(Menu::Power),
            KeyCode::KeyO => self.toggle_menu(Menu::PoweredOre),
            KeyCode::KeyQ if !self.menu_open() => self.drop = true,
            KeyCode::KeyB if self.menu_open() => self.align_boundary(scene),
            KeyCode::KeyR => {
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

    fn toggle_menu(&mut self, menu: Menu) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        self.cursor = 0;
        self.release();
    }

    fn align_boundary(&mut self, scene: &mut Scene) {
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

    fn craft_key(&mut self, scene: &mut Scene, code: KeyCode) {
        let Some(menu) = self.menu else {
            return;
        };
        let rows = crafting::rows(scene, menu);
        match code {
            KeyCode::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1).min(rows.len().saturating_sub(1)),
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
                match row.execute(scene) {
                    Ok(message) => {
                        self.refresh = true;
                        self.notice = message;
                        if !row.keeps_menu_open() {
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

    fn inventory_key(&mut self, scene: &mut Scene, code: KeyCode) {
        let rows = inventory_rows(scene);
        match code {
            KeyCode::ArrowUp => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::ArrowDown => self.cursor = (self.cursor + 1).min(rows.len().saturating_sub(1)),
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
        if self.primary_held || std::mem::take(&mut self.primary_pressed) {
            self.primary_pressed = false;
            input = input.with_primary(PrimaryControlIntent::break_target(direction(camera)?));
        }
        if self.secondary_held || std::mem::take(&mut self.secondary_pressed) {
            self.secondary_pressed = false;
            input = input.with_secondary(SecondaryControlIntent::UseActive {
                direction: direction(camera)?,
            });
        }
        if std::mem::take(&mut self.drop) {
            input = input.with_drop_active_selection();
        }
        Ok(input)
    }

    pub fn advance(
        &mut self,
        scene: &mut Scene,
        camera: &mut Camera,
        keys: &HashSet<KeyCode>,
        elapsed: f64,
        captured: bool,
    ) -> Result<Option<SceneChanges>, String> {
        if captured && !self.menu_open() {
            self.accumulator += elapsed.clamp(0.0, MAX_FRAME_SECONDS);
        } else {
            self.accumulator = 0.0;
        }
        let mut changed = std::mem::take(&mut self.refresh);
        let mut surface_changed = false;
        while self.accumulator >= CONTROL_SECONDS {
            self.accumulator -= CONTROL_SECONDS;
            let input = self.sample(camera, keys)?;
            let outcome =
                advance_control_tick_with_direct_input(&scene.registries, &mut scene.state, input)
                    .map_err(|e| e.to_string())?;
            changed = true;
            surface_changed |= outcome.block_excavation().is_some()
                || outcome.surface_drop_pickup().is_some()
                || outcome.active_selection_drop().is_some();
            if let Some(label) = crate::feedback::completion(scene, &outcome) {
                self.completed = Some((outcome.control_tick().value(), label));
            }
            if let Some(action) = outcome.primary_action() {
                self.notice = format!("{action:?}");
            }
            if let Some(action) = outcome.secondary_action() {
                self.notice = format!("{action:?}");
            }
            if let Some(action) = outcome.active_selection_drop() {
                self.notice = format!("{action:?}");
            }
        }
        if !changed {
            return Ok(None);
        }
        let changes = scene.refresh_live(surface_changed)?;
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
