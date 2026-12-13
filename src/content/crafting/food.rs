//! Primitive food preparation with explicit inedible material losses.

use crate::content::materials::{
    FORM_CHIP, FORM_FOOD, FORM_SORTED_FORAGE, FORM_WINTER_PROVISIONS, MATERIAL_BERRIES,
    MATERIAL_EDIBLE_FUNGI, MATERIAL_GRAIN, MATERIAL_LEGUMES, MATERIAL_WILD_NUTS,
    MATERIAL_WILD_TUBERS,
};
use crate::content::processes::{
    PROCESS_CURE_SMALL_TUBER_PORTION, PROCESS_CURE_WILD_TUBERS, PROCESS_SORT_BERRIES,
    PROCESS_SORT_GRAIN_FOR_WINTER, PROCESS_SORT_LEGUMES_FOR_WINTER,
    PROCESS_SORT_SMALL_BERRY_PORTION, PROCESS_SORT_SMALL_GRAIN_PORTION,
    PROCESS_SORT_SMALL_LEGUME_PORTION, PROCESS_SORT_SMALL_NUT_PORTION,
    PROCESS_SORT_WILD_NUTS_FOR_WINTER, PROCESS_TRIM_FUNGI, PROCESS_TRIM_SMALL_FUNGI_PORTION,
};
use crate::core::quantity::{Energy, Mass, Volume};
use crate::core::time::TickSpan;
use crate::crafting::{ManualCraftDefinition, ManualCraftOutput};
use crate::material::{CommodityKey, MaterialId};
use crate::production::ProcessId;
use crate::survival::SurvivalExertion;

pub(super) fn definitions() -> [ManualCraftDefinition; 12] {
    [
        sort_fresh_forage(PROCESS_SORT_BERRIES, MATERIAL_BERRIES, 5, 90_000),
        sort_fresh_forage(
            PROCESS_SORT_SMALL_BERRY_PORTION,
            MATERIAL_BERRIES,
            1,
            90_000,
        ),
        sort_fresh_forage(PROCESS_TRIM_FUNGI, MATERIAL_EDIBLE_FUNGI, 5, 85_000),
        sort_fresh_forage(
            PROCESS_TRIM_SMALL_FUNGI_PORTION,
            MATERIAL_EDIBLE_FUNGI,
            1,
            85_000,
        ),
        sort_nuts(PROCESS_SORT_WILD_NUTS_FOR_WINTER, 5),
        cure_tubers(PROCESS_CURE_WILD_TUBERS, 5),
        sort_nuts(PROCESS_SORT_SMALL_NUT_PORTION, 1),
        cure_tubers(PROCESS_CURE_SMALL_TUBER_PORTION, 1),
        sort_staple(PROCESS_SORT_GRAIN_FOR_WINTER, MATERIAL_GRAIN, 5, 90_000, 60),
        sort_staple(
            PROCESS_SORT_SMALL_GRAIN_PORTION,
            MATERIAL_GRAIN,
            1,
            90_000,
            60,
        ),
        sort_staple(
            PROCESS_SORT_LEGUMES_FOR_WINTER,
            MATERIAL_LEGUMES,
            5,
            85_000,
            72,
        ),
        sort_staple(
            PROCESS_SORT_SMALL_LEGUME_PORTION,
            MATERIAL_LEGUMES,
            1,
            85_000,
            72,
        ),
    ]
}

fn preparation_exertion() -> SurvivalExertion {
    SurvivalExertion::new(
        Energy::from_nanojoules(800_000_000_000),
        Volume::from_microliters(200),
    )
}

/// Remove bruised fruit or damaged fungal tissue without drying the retained food.
fn sort_fresh_forage(
    process: ProcessId,
    material: MaterialId,
    portions: u64,
    edible_mg: u64,
) -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        process,
        CommodityKey::new(material, FORM_FOOD),
        Mass::from_milligrams(100_000 * portions),
        TickSpan::new(30 * portions),
        preparation_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(material, FORM_SORTED_FORAGE),
                Mass::from_milligrams(edible_mg * portions),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(material, FORM_CHIP),
                Mass::from_milligrams((100_000 - edible_mg) * portions),
            ),
        ],
    )
}

/// Remove cracked and damaged nuts before setting aside shell-on winter stock.
/// Rejected material remains in the world as inedible residuals.
fn sort_nuts(process: ProcessId, portions: u64) -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        process,
        CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
        Mass::from_milligrams(100_000 * portions),
        TickSpan::new(48 * portions),
        preparation_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS),
                Mass::from_milligrams(90_000 * portions),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WILD_NUTS, FORM_CHIP),
                Mass::from_milligrams(10_000 * portions),
            ),
        ],
    )
}

/// Remove chaff, damaged kernels and unsound legumes from already dry stock.
/// Only the retained edible mass receives the longer shelf life.
fn sort_staple(
    process: ProcessId,
    material: MaterialId,
    portions: u64,
    edible_mg: u64,
    ticks: u64,
) -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        process,
        CommodityKey::new(material, FORM_FOOD),
        Mass::from_milligrams(100_000 * portions),
        TickSpan::new(ticks * portions),
        preparation_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(material, FORM_WINTER_PROVISIONS),
                Mass::from_milligrams(edible_mg * portions),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(material, FORM_CHIP),
                Mass::from_milligrams((100_000 - edible_mg) * portions),
            ),
        ],
    )
}

/// Select and cure intact roots while cutting away damaged sections.
/// Preparation costs time and discards real inedible matter.
fn cure_tubers(process: ProcessId, portions: u64) -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        process,
        CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_FOOD),
        Mass::from_milligrams(100_000 * portions),
        TickSpan::new(180 * portions),
        preparation_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_WINTER_PROVISIONS),
                Mass::from_milligrams(80_000 * portions),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_CHIP),
                Mass::from_milligrams(20_000 * portions),
            ),
        ],
    )
}
