//! First-person pose and selection presentation contracts.

use super::*;
use crate::args::Options;

#[test]
fn camera_relative_pose_is_invariant_under_look_and_rebase() {
    let pose = Pose {
        walk: 0.7,
        phase: 1.2,
        stroke: 0.3,
        breath: 0.001,
    };
    let p = Vec3::new(0.1, 0.2, 0.0);
    let projection = |camera: Camera| {
        let m = pose.matrix(&camera, 16.0 / 9.0, false);
        let clip = camera.view_projection(16.0 / 9.0) * m.transform_point3(p).extend(1.0);
        assert!(clip.w > 0.4);
        clip.truncate() / clip.w
    };
    let first = projection(Camera {
        position: Vec3::ZERO,
        yaw: 0.0,
        pitch: 0.0,
    });
    for (yaw, pitch) in [(1.7, -1.55), (-2.3, 1.55), (0.5, 0.4)] {
        let second = projection(Camera {
            position: Vec3::new(12.0, -7.0, 15.0),
            yaw,
            pitch,
        });
        assert!((first - second).length() < 0.0001, "{first:?} {second:?}");
    }
}

#[test]
fn empty_inventory_and_paused_pose_do_not_invent_held_matter_or_motion() {
    let scene = Scene::generate(&Options {
        play: true,
        radius: 1,
        ..Options::default()
    })
    .unwrap();
    assert_eq!(active_appearance(&scene), HeldAppearance::Empty);
    let live = Live::default();
    let pose = Pose::at(&ViewModelInput::new(&scene, &live, false), 9.0);
    assert_eq!((pose.walk, pose.stroke, pose.breath), (0.0, 0.0, 0.0));
}
