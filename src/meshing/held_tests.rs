//! Catalog-wide held-model geometry contracts.

use super::*;

#[test]
fn all_held_appearances_have_finite_bounded_geometry_and_real_materials() {
    let reg = crate::build_registries();
    let tex = reg.textures().bake_texture_array();
    let empty = mesh_held_appearance(&reg, &tex, HeldAppearance::Empty).unwrap();
    let identities = reg
        .materials()
        .commodities()
        .map(HeldAppearance::Material)
        .chain(
            reg.equipment()
                .definitions()
                .map(|d| HeldAppearance::Equipment(d.id())),
        );
    for appearance in identities.chain([HeldAppearance::Empty]) {
        let mesh = mesh_held_appearance(&reg, &tex, appearance).unwrap();
        let (lo, hi) = bounds(mesh.opaque());
        assert!(
            lo.iter().chain(&hi).all(|v| v.is_finite()),
            "{appearance:?}"
        );
        assert!(span(lo, hi) < 1.4, "{appearance:?}: {lo:?} {hi:?}");
        assert!(
            lo[1] < -0.20 && hi[1] > -0.05,
            "{appearance:?}: {lo:?} {hi:?}"
        );
        assert!(hi[2] < 0.50, "{appearance:?}: {hi:?}");
        assert!(mesh.cutout().is_empty() && mesh.water().is_empty());
        assert!(mesh.opaque().vertices().iter().all(|v| {
            let n = v.normal();
            (n.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 0.001
        }));
        if appearance != HeldAppearance::Empty {
            assert_ne!(mesh, empty, "{appearance:?}");
        }
        assert_eq!(mesh, mesh_held_appearance(&reg, &tex, appearance).unwrap());
    }
}
