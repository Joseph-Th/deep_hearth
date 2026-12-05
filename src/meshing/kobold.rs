//! Role-readable, low-poly kobolds. Geometry never owns resident state.

use super::model::{Model, P, Paint};
use super::motion::Motion;
use super::vertex::SectionMesh;
use crate::kobolds::KoboldRole;

struct Look {
    scale: P,
    skin: Paint,
    belly: Paint,
    cloth: Paint,
    crest: Paint,
}
fn look(role: KoboldRole) -> Look {
    let (scale, skin, belly, cloth, crest) = match role {
        KoboldRole::Scout => (
            [1.0, 1.0, 1.0],
            [0.31, 0.125, 0.045],
            [0.48, 0.29, 0.13],
            [0.09, 0.23, 0.19],
            [0.19, 0.065, 0.035],
        ),
        KoboldRole::Watchman => (
            [1.10, 1.04, 1.06],
            [0.28, 0.21, 0.075],
            [0.48, 0.34, 0.16],
            [0.24, 0.095, 0.055],
            [0.14, 0.075, 0.030],
        ),
        KoboldRole::TempleWarden => (
            [1.23, 1.14, 1.08],
            [0.23, 0.19, 0.12],
            [0.39, 0.29, 0.16],
            [0.13, 0.16, 0.17],
            [0.085, 0.09, 0.08],
        ),
        KoboldRole::TempleArchivist => (
            [2.05, 1.61, 1.85],
            [0.19, 0.24, 0.17],
            [0.37, 0.37, 0.22],
            [0.14, 0.11, 0.25],
            [0.095, 0.13, 0.09],
        ),
    };
    Look {
        scale,
        skin: Paint::color(skin),
        belly: Paint::color(belly),
        cloth: Paint::color(cloth),
        crest: Paint::color(crest),
    }
}
const LEATHER: Paint = Paint::color([0.14, 0.07, 0.035]);
const BRONZE: Paint = Paint::color([0.42, 0.23, 0.075]);
const DARK: Paint = Paint::color([0.018, 0.013, 0.009]);
const BONE: Paint = Paint::color([0.62, 0.48, 0.29]);
const STITCH: Paint = Paint::color([0.39, 0.27, 0.14]);

fn body(m: &mut Model, l: &Look, role: KoboldRole) {
    for side in [-1.0, 1.0] {
        let x = side * 0.145;
        m.oval([x, 0.13, -0.085], [0.096, 0.12, 0.16], l.skin);
        for toe in [-1.0, 0.0, 1.0] {
            m.taper(
                [x + toe * 0.052, 0.09, -0.19],
                [x + toe * 0.058, 0.045, -0.255],
                0.025,
                0.009,
                l.belly,
            );
        }
        m.taper([x, 0.21, 0.025], [x, 0.47, 0.06], 0.075, 0.11, l.skin);
        m.oval([x, 0.53, 0.02], [0.12, 0.17, 0.115], l.skin);
        let shoulder = [side * 0.235, 1.01, 0.015];
        let elbow = [side * 0.30, 0.81, -0.015];
        let hand = [side * 0.285, 0.66, -0.115];
        m.oval(shoulder, [0.105, 0.125, 0.115], l.skin);
        m.taper(shoulder, elbow, 0.087, 0.065, l.skin);
        m.taper(elbow, hand, 0.072, 0.055, l.skin);
        m.oval(hand, [0.067, 0.08, 0.06], l.skin);
        for finger in [-1.0, 0.0, 1.0] {
            m.taper(
                [hand[0] + finger * 0.032, 0.65, -0.15],
                [hand[0] + finger * 0.032, 0.59, -0.16],
                0.016,
                0.008,
                l.belly,
            );
        }
    }
    m.oval([0.0, 0.64, 0.015], [0.235, 0.18, 0.18], l.cloth);
    m.oval([0.0, 0.91, 0.01], [0.25, 0.27, 0.18], l.skin);
    m.oval([0.0, 0.91, -0.12], [0.16, 0.23, 0.095], l.belly);
    m.profile(
        [0.0, 0.67, 0.0],
        [0.0, 0.76, 0.0],
        &[(0.0, 0.24, 0.19), (1.0, 0.24, 0.19)],
        8,
        LEATHER,
    );
    m.box_part([0.0, 0.715, -0.19], [0.055, 0.045, 0.023], BRONZE);
    m.box_part([0.0, 0.715, -0.214], [0.027, 0.020, 0.008], LEATHER);
    for side in [-1.0, 1.0] {
        m.box_part([side * 0.11, 0.716, -0.18], [0.014, 0.05, 0.015], STITCH);
    }
    m.moving(
        [0.0, 0.61, 0.145],
        [0.0, 1.0, 0.0],
        Motion::Rock(0.22),
        0.43,
        |m| {
            m.taper([0.0, 0.61, 0.145], [0.0, 0.43, 0.275], 0.12, 0.085, l.skin);
            m.taper(
                [0.0, 0.43, 0.275],
                [0.055, 0.28, 0.37],
                0.085,
                0.045,
                l.skin,
            );
            m.taper(
                [0.055, 0.28, 0.37],
                [0.19, 0.20, 0.39],
                0.045,
                0.012,
                l.crest,
            );
        },
    );
    m.oval([0.0, 1.15, 0.02], [0.13, 0.13, 0.13], l.skin);
    attire(m, l, role);
}

fn attire(m: &mut Model, l: &Look, role: KoboldRole) {
    match role {
        KoboldRole::Scout => {
            m.taper(
                [-0.20, 1.06, -0.12],
                [0.17, 0.74, -0.17],
                0.042,
                0.035,
                l.cloth,
            );
            m.oval([0.19, 0.73, 0.12], [0.11, 0.14, 0.095], LEATHER);
            m.box_part([0.19, 0.79, 0.18], [0.07, 0.04, 0.035], l.cloth);
            m.oval(
                [0.19, 0.69, 0.205],
                [0.071, 0.085, 0.028],
                LEATHER.tint(1.4),
            );
            m.box_part([0.19, 0.76, 0.224], [0.022, 0.026, 0.013], BRONZE);
            for i in 0..4 {
                let t = i as f32 / 4.0;
                m.oval(
                    [-0.17 + t * 0.32, 1.035 - t * 0.28, -0.16 - t * 0.035],
                    [0.017, 0.017, 0.013],
                    STITCH,
                );
            }
        }
        KoboldRole::Watchman => {
            m.oval([0.0, 1.04, -0.115], [0.22, 0.11, 0.09], l.cloth);
            m.profile(
                [0.0, 1.075, 0.015],
                [0.0, 1.16, 0.015],
                &[(0.0, 0.17, 0.15), (1.0, 0.13, 0.12)],
                8,
                l.cloth.tint(1.25),
            );
            m.oval([0.13, 1.05, -0.188], [0.034, 0.034, 0.015], BRONZE);
            for side in [-1.0, 1.0] {
                m.profile(
                    [side * 0.285, 0.72, -0.08],
                    [side * 0.30, 0.80, -0.055],
                    &[(0.0, 0.076, 0.076), (1.0, 0.08, 0.08)],
                    6,
                    LEATHER,
                );
            }
        }
        KoboldRole::TempleWarden => {
            let armor = Paint::color([0.15, 0.20, 0.21]);
            m.oval([0.0, 0.95, -0.13], [0.245, 0.22, 0.11], armor);
            for side in [-1.0, 1.0] {
                m.oval([side * 0.25, 1.07, 0.01], [0.135, 0.09, 0.16], armor);
                m.box_part([side * 0.28, 0.77, -0.07], [0.073, 0.10, 0.07], armor);
                m.box_part([side * 0.145, 0.32, -0.055], [0.082, 0.115, 0.07], armor);
            }
            m.box_part([0.0, 0.97, -0.245], [0.035, 0.15, 0.015], BRONZE);
            for side in [-1.0, 1.0] {
                for y in [0.87, 0.96, 1.05] {
                    m.oval([side * 0.13, y, -0.218], [0.024, 0.024, 0.018], BRONZE);
                }
                m.box_part([side * 0.28, 1.07, -0.14], [0.065, 0.026, 0.024], BRONZE);
            }
        }
        KoboldRole::TempleArchivist => {
            m.profile(
                [0.0, 0.24, 0.015],
                [0.0, 1.06, 0.015],
                &[(0.0, 0.29, 0.22), (0.52, 0.25, 0.19), (1.0, 0.23, 0.17)],
                8,
                l.cloth,
            );
            m.oval([0.0, 1.02, 0.035], [0.27, 0.13, 0.20], l.cloth.tint(1.25));
            for x in [-0.07, 0.07] {
                m.box_part([x, 0.70, -0.19], [0.032, 0.31, 0.022], BRONZE);
            }
            m.oval([0.0, 0.98, -0.21], [0.065, 0.065, 0.027], BRONZE);
            m.oval([0.0, 0.98, -0.237], [0.030, 0.030, 0.014], l.crest);
            m.profile(
                [0.0, 0.25, 0.015],
                [0.0, 0.31, 0.015],
                &[(0.0, 0.293, 0.223), (1.0, 0.287, 0.219)],
                8,
                BRONZE,
            );
            for side in [-1.0, 1.0] {
                for y in [0.49, 0.63, 0.77, 0.91] {
                    m.box_part([side * 0.07, y, -0.216], [0.016, 0.024, 0.008], l.crest);
                }
            }
        }
    }
}

fn head(m: &mut Model, l: &Look) {
    m.oval([0.0, 1.37, 0.025], [0.235, 0.245, 0.21], l.skin);
    // A broad tapered muzzle projects forward, with a separate pale jaw.
    m.profile(
        [0.0, 1.32, -0.11],
        [0.0, 1.29, -0.38],
        &[(0.0, 0.17, 0.105), (0.52, 0.145, 0.09), (1.0, 0.10, 0.065)],
        8,
        l.skin,
    );
    m.oval([0.0, 1.235, -0.23], [0.139, 0.058, 0.15], l.belly);
    m.box_part([0.0, 1.273, -0.365], [0.09, 0.012, 0.022], DARK);
    for side in [-1.0, 1.0] {
        m.oval([side * 0.068, 1.32, -0.369], [0.026, 0.017, 0.014], DARK);
        m.oval([side * 0.139, 1.426, -0.142], [0.079, 0.057, 0.047], DARK);
        m.oval(
            [side * 0.139, 1.426, -0.181],
            [0.057, 0.042, 0.026],
            Paint::color([0.79, 0.50, 0.105]),
        );
        m.oval([side * 0.134, 1.426, -0.205], [0.018, 0.034, 0.009], DARK);
        m.oval(
            [side * 0.149, 1.441, -0.211],
            [0.010, 0.010, 0.004],
            Paint::color([0.90, 0.82, 0.57]),
        );
        m.taper(
            [side * 0.071, 1.476, -0.171],
            [side * 0.214, 1.47, -0.125],
            0.035,
            0.028,
            l.crest,
        );
        // Long swept ears and small horns make the silhouette unlike a human.
        m.profile(
            [side * 0.17, 1.48, 0.07],
            [side * 0.34, 1.61, 0.19],
            &[
                (0.0, 0.105, 0.055),
                (0.52, 0.083, 0.036),
                (1.0, 0.007, 0.007),
            ],
            6,
            l.skin,
        );
        // Inner ear membrane follows the swept shell; its warm pigment reads
        // even in the compact world silhouette.
        m.profile(
            [side * 0.205, 1.495, 0.031],
            [side * 0.322, 1.592, 0.159],
            &[
                (0.0, 0.046, 0.018),
                (0.6, 0.038, 0.016),
                (1.0, 0.005, 0.005),
            ],
            6,
            l.belly.tint(0.78),
        );
        m.taper(
            [side * 0.11, 1.54, 0.095],
            [side * 0.15, 1.72, 0.16],
            0.061,
            0.007,
            l.belly,
        );
        m.taper(
            [side * 0.11, 1.27, -0.295],
            [side * 0.11, 1.22, -0.315],
            0.018,
            0.003,
            BONE,
        );
        // Two staggered cheek plates accent the muzzle without changing its bounds.
        for i in 0..2 {
            m.oval(
                [
                    side * (0.196 - i as f32 * 0.014),
                    1.345 - i as f32 * 0.047,
                    -0.085 - i as f32 * 0.035,
                ],
                [0.026, 0.022, 0.031],
                l.skin.tint(0.72),
            );
        }
    }
    for i in 0..3 {
        m.taper(
            [0.0, 1.50, 0.09 + i as f32 * 0.055],
            [0.0, 1.62 - i as f32 * 0.035, 0.17 + i as f32 * 0.055],
            0.042,
            0.005,
            l.crest,
        );
    }
}

/// The four roles share anatomy but differ in stature, pigmentation and attire.
/// No collision shape, inventory, or combat effect is created by this mesh.
#[must_use]
pub fn mesh_kobold(role: KoboldRole, anchor: [f32; 3], yaw: f32, light: f32) -> SectionMesh {
    let look = look(role);
    let mut m = Model::new(anchor, yaw, look.scale, light).with_motion(1.0);
    body(&mut m, &look, role);
    m.moving(
        [0.0, 1.15, 0.02],
        [0.0, 1.0, 0.0],
        Motion::Rock(0.11),
        0.31,
        |m| {
            head(m, &look);
            if role == KoboldRole::TempleWarden {
                m.oval(
                    [0.0, 1.57, 0.02],
                    [0.20, 0.11, 0.19],
                    Paint::color([0.15, 0.20, 0.21]),
                );
            }
        },
    );
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(m.mesh);
    mesh
}
