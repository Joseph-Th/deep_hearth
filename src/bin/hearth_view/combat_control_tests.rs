//! Graphical melee inputs exercise ordinary acquisition and canonical control ticks.

use super::*;
use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use deep_hearth::simulation::PrimaryActionOutcome;

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

fn select_inventory(live: &mut Live, scene: &mut Scene, predicate: impl Fn(&str) -> bool) {
    live.key(scene, KeyCode::KeyE);
    let labels = menu_labels(live, scene);
    let index = labels
        .iter()
        .position(|label| predicate(label))
        .unwrap_or_else(|| panic!("{labels:?}"));
    for _ in 0..index {
        live.key(scene, KeyCode::ArrowDown);
    }
    live.key(scene, KeyCode::Enter);
    live.close_menu();
}

fn press(
    live: &mut Live,
    scene: &mut Scene,
    camera: &mut Camera,
    key: KeyCode,
    intent: PrimaryControlIntent,
) -> PrimaryActionOutcome {
    let mut expected = serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(scene))
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let receipt = advance_control_tick_with_direct_input(
        &scene.registries,
        &mut expected,
        PlayerDirectControlInput::NEUTRAL.with_primary(intent),
    )
    .unwrap()
    .primary_action()
    .unwrap()
    .clone();
    live.key(scene, key);
    live.advance(scene, camera, &HashSet::new(), 0.05, true)
        .unwrap();
    assert_eq!(
        snapshot(scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &expected)).unwrap()
    );
    assert_eq!(live.notice, crate::feedback::primary(&receipt));
    receipt
}

#[test]
fn graphical_melee_uses_live_owner_windup_recovery_and_cancellation() {
    let mut scene = opening_scene("combat");
    let mut live = Live::default();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let aim = direction(&camera).unwrap();
    assert_eq!(
        crate::feedback::melee_status(&scene).as_deref(),
        Some("SHOVE READY")
    );
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::KeyZ,
            PrimaryControlIntent::shove(aim)
        ),
        PrimaryActionOutcome::Shove(_)
    ));
    assert!(
        crate::feedback::melee_status(&scene)
            .unwrap()
            .contains("RECOVERY")
    );
    for _ in 0..30 {
        step(&mut scene, 0, 0);
    }
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 1_000_000, 0);
    walk_cell(&mut scene, 0, 1_000_000);
    choose(&mut live, &mut scene, KeyCode::KeyH, "timber log");
    finish_work(&mut scene);
    let matter = deep_hearth::matter::calculate_matter_accounting(&scene.state)
        .unwrap()
        .total();
    choose(&mut live, &mut scene, KeyCode::KeyG, "rough wooden club");
    select_inventory(&mut live, &mut scene, |label| {
        label.starts_with("Nearby:") && label.contains("rough wooden club")
    });
    select_inventory(&mut live, &mut scene, |label| {
        !label.starts_with("Nearby:") && label.contains("rough wooden club")
    });
    let Some(PlayerActiveSelection::Equipment(club)) = scene.state.logistics().active_selection()
    else {
        panic!("club not selected")
    };
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.0, true)
        .unwrap();
    let condition = scene
        .state
        .equipment()
        .get_equipment(club)
        .unwrap()
        .condition();
    let overlap = press(
        &mut live,
        &mut scene,
        &mut camera,
        KeyCode::KeyX,
        PrimaryControlIntent::strike(aim),
    );
    assert!(
        matches!(
            overlap,
            PrimaryActionOutcome::StrikeRejected(
                deep_hearth::combat::PrimitiveAttackError::AmbiguousContact { .. }
            )
        ),
        "{overlap:?}"
    );
    assert_eq!(
        scene
            .state
            .equipment()
            .get_equipment(club)
            .unwrap()
            .condition(),
        condition
    );
    // Leave the occupied gathering cell before testing an unambiguous swing.
    walk_cell(&mut scene, -1_000_000, 0);
    walk_cell(&mut scene, -1_000_000, 0);
    // Rebuild the same visible chunk neighborhood before comparing whole saves.
    live.advance(&mut scene, &mut camera, &HashSet::new(), 0.0, true)
        .unwrap();
    // Aim into open sky: the opening's scout and watchman can share a cell,
    // and an ambiguous resident contact is correctly rejected by the owner.
    camera.pitch = 1.4;
    let aim = direction(&camera).unwrap();
    assert_eq!(
        crate::feedback::melee_status(&scene).as_deref(),
        Some("MELEE READY")
    );
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::KeyY,
            PrimaryControlIntent::prepare_strike(aim)
        ),
        PrimaryActionOutcome::Preparation(_)
    ));
    assert_eq!(
        crate::feedback::melee_status(&scene).as_deref(),
        Some("MELEE WINDUP 10 TICKS")
    );
    let pristine = scene
        .state
        .equipment()
        .get_equipment(club)
        .unwrap()
        .condition();
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::KeyB,
            PrimaryControlIntent::release_strike(aim)
        ),
        PrimaryActionOutcome::PreparedStrikeRejected(_)
    ));
    assert_eq!(
        scene
            .state
            .equipment()
            .get_equipment(club)
            .unwrap()
            .condition(),
        pristine
    );
    for _ in 0..10 {
        step(&mut scene, 0, 0);
    }
    assert_eq!(
        crate::feedback::melee_status(&scene).as_deref(),
        Some("MELEE B RELEASE READY")
    );
    let released = press(
        &mut live,
        &mut scene,
        &mut camera,
        KeyCode::KeyB,
        PrimaryControlIntent::release_strike(aim),
    );
    assert!(
        matches!(released, PrimaryActionOutcome::PreparedStrike(_)),
        "{released:?}"
    );
    assert!(
        scene
            .state
            .equipment()
            .get_equipment(club)
            .unwrap()
            .condition()
            < pristine
    );
    for _ in 0..40 {
        step(&mut scene, 0, 0);
    }
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::KeyX,
            PrimaryControlIntent::strike(aim)
        ),
        PrimaryActionOutcome::Strike(_)
    ));
    for _ in 0..30 {
        step(&mut scene, 0, 0);
    }
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::KeyY,
            PrimaryControlIntent::prepare_strike(aim)
        ),
        PrimaryActionOutcome::Preparation(_)
    ));
    assert!(matches!(
        press(
            &mut live,
            &mut scene,
            &mut camera,
            KeyCode::Backspace,
            PrimaryControlIntent::cancel_strike()
        ),
        PrimaryActionOutcome::Preparation(_)
    ));
    assert_eq!(
        crate::feedback::melee_status(&scene).as_deref(),
        Some("MELEE READY")
    );
    assert_eq!(
        deep_hearth::matter::calculate_matter_accounting(&scene.state)
            .unwrap()
            .total(),
        matter
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn combat_key_is_single_sample_and_discarded_when_paused_or_menu_opens() {
    let mut scene = opening_scene("combat-input");
    let mut live = Live::default();
    let camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let keys = HashSet::new();
    live.key(&mut scene, KeyCode::KeyZ);
    assert_eq!(
        live.sample(&camera, &keys).unwrap(),
        PlayerDirectControlInput::NEUTRAL
            .with_primary(PrimaryControlIntent::shove(direction(&camera).unwrap()))
    );
    assert_eq!(
        live.sample(&camera, &keys).unwrap(),
        PlayerDirectControlInput::NEUTRAL
    );
    live.key(&mut scene, KeyCode::KeyY);
    live.release();
    assert_eq!(
        live.sample(&camera, &keys).unwrap(),
        PlayerDirectControlInput::NEUTRAL
    );
    live.key(&mut scene, KeyCode::KeyX);
    live.key(&mut scene, KeyCode::KeyE);
    live.key(&mut scene, KeyCode::KeyX);
    live.close_menu();
    assert_eq!(
        live.sample(&camera, &keys).unwrap(),
        PlayerDirectControlInput::NEUTRAL
    );
    live.mouse(MouseButton::Left, true);
    assert_eq!(
        live.sample(&camera, &keys).unwrap(),
        PlayerDirectControlInput::NEUTRAL.with_primary(PrimaryControlIntent::break_target(
            direction(&camera).unwrap()
        ))
    );
}
