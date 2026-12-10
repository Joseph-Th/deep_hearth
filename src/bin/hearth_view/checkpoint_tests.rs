//! In-session saves use the actual graphical control and trusted-load paths.

use super::*;
use deep_hearth::persistence::SaveEnvelope;

struct CheckpointDirectory(std::path::PathBuf);

impl CheckpointDirectory {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("deep-hearth-checkpoint-{}", std::process::id()));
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
    let directory = CheckpointDirectory::new();
    let mut scene = opening_scene("checkpoint-work");
    let mut live = Live::default();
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

    let mut replay = crate::save_loading::load_json_save(&scene.registries, &slot(3)).unwrap();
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
}
