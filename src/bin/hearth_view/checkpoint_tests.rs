//! In-session saves use the actual graphical control and trusted-load paths.

use super::*;
use deep_hearth::persistence::SaveEnvelope;

struct CheckpointDirectory(std::path::PathBuf);

impl CheckpointDirectory {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "deep-hearth-checkpoint-{label}-{}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for CheckpointDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

#[test]
fn graphical_checkpoint_preserves_active_work_and_never_replaces_a_save() {
    let directory = CheckpointDirectory::new("work");
    let mut scene = opening_scene("checkpoint-work");
    let mut live = Live::default();
    assert!(live.request_checkpoint_restore().is_none());
    assert!(live.notice.contains("No checkpoint saved"));
    assert!(!live.cancel_checkpoint_restore());
    walk_cell(&mut scene, 1_000_000, 0);
    choose(&mut live, &mut scene, KeyCode::KeyH, "berries | 500 g");
    step(&mut scene, 0, 0);
    assert!(scene.state.player_work().active().is_some());
    let before = snapshot(&scene);
    let tick = scene.state.control_tick().value();
    let slot = |suffix| directory.0.join(format!("checkpoint-{tick}-{suffix}.sav"));
    std::fs::write(slot(1), b"existing campaign").unwrap();

    // A checkpoint discards an unsampled direct input, not committed labor.
    live.mouse(MouseButton::Right, true);
    live.key(&mut scene, KeyCode::KeyQ);
    live.checkpoint(&scene, &directory.0);
    assert!(live.notice.starts_with("Saved "), "{}", live.notice);
    assert_eq!(std::fs::read(slot(1)).unwrap(), b"existing campaign");
    assert_eq!(std::fs::read(slot(2)).unwrap(), before);
    assert_eq!(snapshot(&scene), before);

    // Saving again while a menu is open leaves the simulation untouched,
    // closes the menu and reports the newly published immutable slot.
    live.key(&mut scene, KeyCode::KeyE);
    assert!(live.menu_open());
    live.checkpoint(&scene, &directory.0);
    assert!(!live.menu_open());
    assert_eq!(std::fs::read(slot(3)).unwrap(), before);
    assert_eq!(std::fs::read(slot(2)).unwrap(), before);
    assert_eq!(std::fs::read_dir(&directory.0).unwrap().count(), 3);

    let mut replay = crate::save_loading::load_save(&scene.registries, &slot(3)).unwrap();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.25, false)
        .unwrap();
    assert_eq!(
        snapshot(&scene),
        before,
        "paused checkpoint must not run time"
    );
    // Resume the real saved work via ordinary neutral samples in each branch.
    for _ in 0..10 {
        live.advance(&mut scene, &mut camera, &HashSet::new(), 0.05, true)
            .unwrap();
        let _ = advance_control_tick_with_direct_input(
            &scene.registries,
            &mut replay,
            PlayerDirectControlInput::NEUTRAL,
        )
        .unwrap();
    }
    assert_eq!(
        snapshot(&scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &replay)).unwrap()
    );
    finish_work(&mut scene);
    assert!(
        inventory_rows(&scene)
            .iter()
            .any(|row| row.label.starts_with("berries"))
    );
    // A blocked directory is recoverable; it must not mutate or replace anything.
    let completed = snapshot(&scene);
    live.checkpoint(&scene, &slot(1));
    assert!(live.notice.starts_with("Save failed: "), "{}", live.notice);
    assert_eq!(snapshot(&scene), completed);
    assert_eq!(std::fs::read(slot(1)).unwrap(), b"existing campaign");
    assert_eq!(std::fs::read_dir(&directory.0).unwrap().count(), 3);

    exercise_restore(&mut live, &mut scene, slot(3), slot(1), &before, &completed);
}

#[test]
fn compressed_graphical_checkpoint_restores_active_work_and_retains_save_mode() {
    let directory = CheckpointDirectory::new("compressed");
    let mut scene = opening_scene("compressed-checkpoint");
    let mut live = Live::default();
    live.set_save_compression(true);
    walk_cell(&mut scene, 1_000_000, 0);
    choose(&mut live, &mut scene, KeyCode::KeyH, "berries | 500 g");
    step(&mut scene, 0, 0);
    assert!(scene.state.player_work().active().is_some());
    let before = snapshot(&scene);
    let tick = scene.state.control_tick().value();
    let first = directory.0.join(format!("checkpoint-{tick}-1.sav"));
    live.checkpoint(&scene, &directory.0);
    assert!(live.notice.contains("(compressed)"), "{}", live.notice);
    let bytes = std::fs::read(&first).unwrap();
    assert!(bytes.starts_with(&[0x1f, 0x8b]));
    assert!(bytes.len() < before.len() / 2);
    assert_eq!(snapshot(&scene), before);

    finish_work(&mut scene);
    let completed = snapshot(&scene);
    live.open_save_browser(&directory.0);
    assert_eq!(live.save_browser_view().unwrap().total, 1);
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    let selected = live.save_browser_key(KeyCode::Enter).unwrap();
    assert_eq!(selected, first);
    let mut replacement = scene.restore_checkpoint(&selected).unwrap();
    assert_eq!(snapshot(&replacement), before);
    assert_eq!(snapshot(&scene), completed);
    live.checkpoint_restored(selected);
    live.checkpoint(&replacement, &directory.0);
    let second = directory.0.join(format!("checkpoint-{tick}-2.sav"));
    assert_eq!(std::fs::read(&second).unwrap(), bytes);
    assert_eq!(std::fs::read(&first).unwrap(), bytes);
    finish_work(&mut replacement);
    assert_eq!(snapshot(&replacement), completed);
}

#[test]
fn graphical_save_browser_selects_prior_campaigns_without_advancing_or_overwriting() {
    let directory = CheckpointDirectory::new("browser");
    let mut scene = opening_scene("browser");
    let mut live = Live::default();
    let original = snapshot(&scene);
    live.open_save_browser(&directory.0.join("missing"));
    assert_eq!(live.save_browser_view().unwrap().total, 0);
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(!live.save_browser_view().unwrap().confirming);
    live.save_browser_key(KeyCode::Escape);
    assert!(!live.menu_open());

    let valid = directory.0.join("old-campaign.sav");
    let invalid = directory.0.join("broken.sav");
    std::fs::write(&valid, &original).unwrap();
    std::fs::write(&invalid, b"broken campaign").unwrap();
    std::fs::write(directory.0.join("notes.txt"), b"not a save").unwrap();
    std::fs::create_dir(directory.0.join("folder.sav")).unwrap();
    for i in 0..12 {
        std::fs::write(directory.0.join(format!("other-{i:02}.sav")), b"other").unwrap();
    }
    walk_cell(&mut scene, 1_000_000, 0);
    let changed = snapshot(&scene);
    assert_ne!(original, changed);

    live.open_save_browser(&directory.0);
    assert!(live.menu_open());
    let view = live.save_browser_view().unwrap();
    assert_eq!(view.total, 14);
    assert_eq!(view.rows.len(), 10);
    live.save_browser_key(KeyCode::End);
    assert_eq!(live.save_browser_view().unwrap().selected, 13);
    live.save_browser_key(KeyCode::PageUp);
    assert_eq!(live.save_browser_view().unwrap().selected, 3);
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    live.advance(
        &mut scene,
        &mut camera,
        &HashSet::from([KeyCode::KeyW]),
        0.25,
        true,
    )
    .unwrap();
    assert_eq!(snapshot(&scene), changed);

    live.save_browser_key(KeyCode::Slash);
    live.save_browser_text("no-match");
    assert_eq!(live.save_browser_view().unwrap().total, 0);
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(!live.save_browser_view().unwrap().confirming);
    live.save_browser_key(KeyCode::Backspace);
    assert_eq!(live.save_browser_view().unwrap().total, 14);

    select_save(&mut live, "broken.sav");
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(live.save_browser_view().unwrap().confirming);
    assert!(live.cancel_checkpoint_restore());
    assert!(!live.save_browser_view().unwrap().confirming);
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    let selected = live.save_browser_key(KeyCode::Enter).unwrap();
    assert_eq!(selected, invalid);
    assert!(scene.restore_checkpoint(&selected).is_err());
    assert_eq!(snapshot(&scene), changed);
    assert!(live.save_browser_open());

    live.save_browser_key(KeyCode::Slash);
    live.save_browser_text("OLD-CAMPAIGN");
    assert_eq!(live.save_browser_view().unwrap().total, 1);
    assert!(live.save_browser_view().unwrap().rows[0].starts_with("old-campaign.sav"));
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(!live.save_browser_view().unwrap().confirming);
    assert!(live.save_browser_key(KeyCode::Enter).is_none());
    assert!(live.notice.contains("unsaved progress lost"));
    let selected = live.save_browser_key(KeyCode::Enter).unwrap();
    assert_eq!(selected, valid);
    let replacement = scene.restore_checkpoint(&selected).unwrap();
    assert_eq!(snapshot(&replacement), original);
    assert_eq!(snapshot(&scene), changed);
    scene = replacement;
    live.checkpoint_restored(selected);
    assert!(!live.menu_open());
    assert_eq!(snapshot(&scene), original);
    assert_eq!(std::fs::read(&valid).unwrap(), original);
    assert_eq!(std::fs::read(&invalid).unwrap(), b"broken campaign");
    assert!(live.request_checkpoint_restore().is_none());
    assert_eq!(live.request_checkpoint_restore(), Some(valid));
}

fn select_save(live: &mut Live, filename: &str) {
    live.save_browser_key(KeyCode::Home);
    loop {
        let view = live.save_browser_view().unwrap();
        if view.rows[view.selected - view.start].starts_with(filename) {
            return;
        }
        assert!(view.selected + 1 < view.total, "missing {filename}");
        live.save_browser_key(KeyCode::ArrowDown);
    }
}

fn exercise_restore(
    live: &mut Live,
    scene: &mut Scene,
    checkpoint: std::path::PathBuf,
    invalid: std::path::PathBuf,
    before: &[u8],
    completed: &[u8],
) {
    // The failed F5 must not displace the last successful checkpoint.
    assert!(live.request_checkpoint_restore().is_none());
    assert!(live.notice.contains("unsaved progress lost"));
    assert_eq!(snapshot(scene), completed);
    assert!(live.cancel_checkpoint_restore());
    assert!(live.request_checkpoint_restore().is_none());
    let confirmed = live.request_checkpoint_restore().unwrap();
    assert_eq!(confirmed, checkpoint);
    assert!(!live.cancel_checkpoint_restore());

    // Preparing a replacement is read-only with respect to the running scene.
    assert!(scene.restore_checkpoint(&invalid).is_err());
    assert_eq!(snapshot(scene), completed);
    let replacement = scene.restore_checkpoint(&confirmed).unwrap();
    assert_eq!(snapshot(&replacement), before);
    assert_eq!(snapshot(scene), completed);
    assert_eq!(
        replacement.origin,
        replacement.state.logistics().player().unwrap().position()
    );
    assert!(replacement.state.player_work().active().is_some());
    *scene = replacement;
    live.checkpoint_restored(confirmed);
    assert!(live.notice.starts_with("Restored "));
    assert!(!live.menu_open());
    finish_work(scene);
    assert_eq!(snapshot(scene), completed);
    // A successful restore keeps the same checkpoint available to repeat.
    assert!(live.request_checkpoint_restore().is_none());
    assert_eq!(live.request_checkpoint_restore(), Some(checkpoint));
}
