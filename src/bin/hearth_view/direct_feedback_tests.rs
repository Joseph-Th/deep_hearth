//! Direct input feedback must describe the actual simulation receipt, not a debug record.

use super::*;
use deep_hearth::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use deep_hearth::simulation::{
    ActiveSelectionDropOutcome, PrimaryActionOutcome, SecondaryActionOutcome,
};

fn snapshot(scene: &Scene) -> Vec<u8> {
    serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &scene.state)).unwrap()
}

fn compare_tick(
    live: &mut Live,
    scene: &mut Scene,
    camera: &mut Camera,
    input: PlayerDirectControlInput,
) -> deep_hearth::simulation::ControlTickOutcome {
    let mut expected = serde_json::from_slice::<LoadedSaveEnvelope>(&snapshot(scene))
        .unwrap()
        .into_state(&scene.registries)
        .unwrap();
    let receipt =
        advance_control_tick_with_direct_input(&scene.registries, &mut expected, input).unwrap();
    live.advance(scene, camera, &HashSet::new(), 0.05, true)
        .unwrap();
    assert_eq!(
        snapshot(scene),
        serde_json::to_vec(&SaveEnvelope::new(&scene.registries, &expected)).unwrap()
    );
    receipt
}

#[test]
fn structural_recovery_capacity_feedback_uses_grams_and_ground_storage() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::structural::PlayerStructuralDismantlingError;
    let error = PlayerStructuralDismantlingError::RecoveryCapacity {
        required: Mass::from_milligrams(7_950_000),
        available: Mass::from_milligrams(4_087_327),
    };
    let report = crate::feedback::primary(&PrimaryActionOutcome::StructuralDismantlingRejected(
        error.clone(),
    ));
    assert_eq!(report, crate::feedback::dismantling_blocker(&error));
    assert!(report.contains("7950g free; 4087.327g available"));
    assert!(report.contains("T ground; N choose storage"));
}

#[test]
fn graphical_direct_feedback_guides_missing_tools_and_empty_drop() {
    let mut scene = opening_scene("direct-feedback");
    let mut live = Live::default();
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: -1.5,
    };
    let aim = direction(&camera).unwrap();
    assert!(
        deep_hearth::world::raycast_player_block(&scene.registries, &scene.state, aim)
            .unwrap()
            .is_some()
    );
    live.mouse(MouseButton::Left, true);
    live.mouse(MouseButton::Left, false);
    let receipt = compare_tick(
        &mut live,
        &mut scene,
        &mut camera,
        PlayerDirectControlInput::NEUTRAL.with_primary(PrimaryControlIntent::break_target(aim)),
    );
    assert!(
        matches!(
            receipt.primary_action(),
            Some(PrimaryActionOutcome::BlockExcavationRejected(_))
        ),
        "{receipt:?}"
    );
    assert_eq!(
        live.notice,
        "Select a carried excavation tool | G gear, E equip"
    );
    if let Some(path) = std::env::var_os("DEEP_HEARTH_DIRECT_FEEDBACK_SCREENSHOT") {
        let daylight = crate::daylight::Daylight::for_scene(&scene, scene.day_fraction());
        let hud = crate::hud::Hud::project(&scene, &camera, &live, true);
        let input = crate::renderer::FrameInput {
            scene: &scene,
            camera: &camera,
            daylight: &daylight,
            time_seconds: 0.0,
            frame_index: 0,
            hud: Some(&hud),
            viewmodel: Some(crate::viewmodel::ViewModelInput::new(&scene, &live, true)),
        };
        crate::capture::render_to_file(
            &scene,
            &input,
            (1600, 900),
            std::path::Path::new(&path),
            0,
            true,
        )
        .unwrap();
    }
    live.key(&mut scene, KeyCode::KeyQ);
    let receipt = compare_tick(
        &mut live,
        &mut scene,
        &mut camera,
        PlayerDirectControlInput::NEUTRAL.with_drop_active_selection(),
    );
    assert!(matches!(
        receipt.active_selection_drop(),
        Some(ActiveSelectionDropOutcome::NoActiveSelection)
    ));
    assert_eq!(live.notice, "Nothing selected to drop | E pack");
}

#[test]
fn graphical_exact_loose_drop_retains_food_and_rejects_stale_rows() {
    use deep_hearth::core::quantity::Mass;
    use deep_hearth::matter::calculate_matter_accounting;
    let mut scene = opening_scene("exact-loose-drop");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    choose(&mut live, &mut scene, KeyCode::KeyH, "berries | 500 g");
    finish_work(&mut scene);
    scene.refresh_live(true).unwrap();
    let conserved = calculate_matter_accounting(&scene.state).unwrap().total();
    let before = snapshot(&scene);
    live.key(&mut scene, KeyCode::KeyT);
    let rows = live.craft_rows(&scene, Menu::Storage);
    let index = rows
        .iter()
        .position(|row| row.label.starts_with("Drop loose P1 berries"))
        .unwrap();
    let stale = &rows[index];
    assert_eq!(snapshot(&scene), before);
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    enter_exact_grams(&mut live, &mut scene, "500.001");
    assert!(live.notice.contains("Backspace edits"), "{}", live.notice);
    assert!(snapshot(&scene) == before, "invalid mass mutated state");
    live.key(&mut scene, KeyCode::KeyX);
    enter_exact_grams(&mut live, &mut scene, "20.125");
    assert!(
        live.notice.contains("Dropped 20.125 g berries"),
        "{}",
        live.notice
    );
    let inventory = project_player_inventory(&scene.registries, &scene.state).unwrap();
    assert_eq!(
        inventory.carried().stacks()[0].mass(),
        Mass::from_milligrams(479_875)
    );
    let drops = deep_hearth::surface::available_player_world_drops(&scene.registries, &scene.state);
    assert!(
        drops
            .into_iter()
            .any(|drop| drop.mass() == Mass::from_milligrams(20_125)
                && !drop.automatic_pickup_ready())
    );
    let after = snapshot(&scene);
    assert!(
        stale
            .execute_exact_mass(&mut scene, Mass::from_milligrams(1))
            .is_err()
    );
    assert!(snapshot(&scene) == after, "stale menu row mutated state");
    assert_eq!(
        calculate_matter_accounting(&scene.state).unwrap().total(),
        conserved
    );
    deep_hearth::persistence::validate_persistable_state(&scene.registries, &scene.state).unwrap();
}

#[test]
fn graphical_direct_feedback_reports_actual_local_gather_and_drop() {
    let mut scene = opening_scene("direct-gather-feedback");
    let mut live = Live::default();
    walk_cell(&mut scene, 1_000_000, 0);
    // Use the same boundary as the direct contextual action owner.
    while !scene.state.control_tick().is_simulation_boundary() {
        step(&mut scene, 0, 0);
    }
    let mut camera = Camera {
        position: Vec3::from_array(scene.spawn_eye()),
        yaw: 0.0,
        pitch: 0.0,
    };
    let aim = direction(&camera).unwrap();
    live.mouse(MouseButton::Right, true);
    live.mouse(MouseButton::Right, false);
    let receipt = compare_tick(
        &mut live,
        &mut scene,
        &mut camera,
        PlayerDirectControlInput::NEUTRAL
            .with_secondary(SecondaryControlIntent::UseActive { direction: aim }),
    );
    assert!(
        matches!(
            receipt.secondary_action(),
            Some(
                SecondaryActionOutcome::SurfaceGatheringStarted(_)
                    | SecondaryActionOutcome::QueuedUntilSimulationBoundary
            )
        ),
        "{receipt:?}"
    );
    if matches!(
        receipt.secondary_action(),
        Some(SecondaryActionOutcome::QueuedUntilSimulationBoundary)
    ) {
        assert_eq!(live.notice, "Action queued for next work boundary");
        for _ in 0..72 {
            live.advance(&mut scene, &mut camera, &HashSet::new(), 0.05, true)
                .unwrap();
            if scene.state.player_work().active().is_some() {
                break;
            }
        }
    }
    assert_eq!(live.notice, "Gathering started");
    finish_work(&mut scene);
    live.key(&mut scene, KeyCode::KeyE);
    let labels = menu_labels(&live, &scene);
    let index = labels
        .iter()
        .position(|label| label.contains("berries"))
        .expect("real gathered berries");
    for _ in 0..index {
        live.key(&mut scene, KeyCode::ArrowDown);
    }
    live.key(&mut scene, KeyCode::Enter);
    live.close_menu();
    live.key(&mut scene, KeyCode::KeyQ);
    let receipt = compare_tick(
        &mut live,
        &mut scene,
        &mut camera,
        PlayerDirectControlInput::NEUTRAL.with_drop_active_selection(),
    );
    let Some(ActiveSelectionDropOutcome::MaterialDropped(record)) = receipt.active_selection_drop()
    else {
        panic!("expected a real dropped stack: {receipt:?}")
    };
    assert!(
        live.notice.starts_with("Dropped ") && live.notice.ends_with(" berries"),
        "{}",
        live.notice
    );
    assert!(
        live.notice
            .contains(&(record.dropped_mass().milligrams() / 1000).to_string())
    );
}
