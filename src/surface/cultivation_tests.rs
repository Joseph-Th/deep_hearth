//! Annual crop fertility and fallow arithmetic.

use super::*;

#[test]
fn grain_legume_rotation_and_fallow_restore_productivity() {
    let grain = CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD);
    let legumes = CommodityKey::new(MATERIAL_LEGUMES, FORM_FOOD);
    assert_eq!(harvest_fertility(FULL_FERTILITY_PPM, grain), 750_000);
    assert_eq!(harvest_fertility(750_000, legumes), 625_000);
    assert_eq!(harvest_fertility(625_000, grain), MIN_FERTILITY_PPM);
    assert_eq!(
        harvest_fertility(MIN_FERTILITY_PPM, grain),
        MIN_FERTILITY_PPM
    );
    assert_eq!(
        recover_fertility(400_000, FALLOW_RECOVERY_TICKS / 2),
        900_000
    );
    assert_eq!(
        recover_fertility(400_000, FALLOW_RECOVERY_TICKS),
        FULL_FERTILITY_PPM
    );
    assert_eq!(
        fertility_scaled_crop(ANNUAL_DRY_CROP, 750_000),
        Mass::from_milligrams(240_000)
    );
}
