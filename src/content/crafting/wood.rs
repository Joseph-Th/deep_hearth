//! Timber shaping plus aggregation of wood-specific manual-craft families.

use crate::core::quantity::{Energy, Mass, Volume};
use crate::core::time::TickSpan;
use crate::crafting::{ManualCraftDefinition, ManualCraftEquipmentProfile, ManualCraftOutput};
use crate::material::CommodityKey;
use crate::survival::SurvivalExertion;

use crate::content::capabilities::{
    CAPABILITY_SAWING_FLOW, CAPABILITY_WOOD_TURNING_FLOW, CAPABILITY_WOODWORKING_FLOW,
};
use crate::content::crafted_parts::{
    TIMBER_BEDDING_TRAY_MASS, TIMBER_FLYWHEEL_MASS, TIMBER_RIDDLE_PANEL_MASS,
};
use crate::content::materials::{
    FORM_BEDDING_TRAY, FORM_BOARD, FORM_CHIP, FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG,
    FORM_TIMBER_RIDDLE_PANEL, MATERIAL_WOOD,
};
use crate::content::processes::{
    PROCESS_CUT_BOARD_HANDLES, PROCESS_SALVAGE_BEDDING_TRAY, PROCESS_SAW_WOOD_BOARDS,
    PROCESS_SHAPE_BEDDING_TRAY, PROCESS_SHAPE_TIMBER_FLYWHEEL, PROCESS_SHAPE_TIMBER_RIDDLE_PANEL,
    PROCESS_SHAPE_WOOD_BOARDS, PROCESS_SHAPE_WOOD_HANDLE,
};

mod recovery;
mod storage;

pub(super) fn definitions() -> Vec<ManualCraftDefinition> {
    storage::definitions()
        .into_iter()
        .chain([
            shape_wood_boards(),
            saw_wood_boards(),
            shape_wood_handle(),
            cut_board_handles(),
            shape_timber_flywheel(),
            shape_timber_riddle_panel(),
            shape_bedding_tray(),
            salvage_bedding_tray(),
        ])
        .chain(recovery::definitions())
        .collect()
}

/// Shape retaining boards and shave the remaining timber into the contained fill.
/// The whole tray is a consolidated part; loose chips are never equipment inputs.
fn shape_bedding_tray() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_BEDDING_TRAY,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        TIMBER_BEDDING_TRAY_MASS,
        TickSpan::new(120),
        wood_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY),
            TIMBER_BEDDING_TRAY_MASS,
        )],
    )
}

/// Separate the tray into its recoverable retaining boards and loose fill.
fn salvage_bedding_tray() -> ManualCraftDefinition {
    let boards = Mass::from_milligrams(800_000);
    let chips = TIMBER_BEDDING_TRAY_MASS
        .checked_sub(boards)
        .expect("tray contains fill");
    ManualCraftDefinition::new(
        PROCESS_SALVAGE_BEDDING_TRAY,
        CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY),
        TIMBER_BEDDING_TRAY_MASS,
        TickSpan::new(40),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(CommodityKey::new(MATERIAL_WOOD, FORM_BOARD), boards),
            ManualCraftOutput::new(CommodityKey::new(MATERIAL_WOOD, FORM_CHIP), chips),
        ],
    )
}

/// Turns a broad, single-piece timber wheel whose lighter rim trades material bulk for lower
/// rotational energy density. Hand shaping remains possible; a dedicated lathe accelerates it.
fn shape_timber_flywheel() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_TIMBER_FLYWHEEL,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(2_400_000),
        // The larger timber wheel remains a material commitment, but wood should buy some
        // fabrication advantage over dressed stone. This keeps the foot treadle's up-front
        // attention hurdle low enough to repay on genuine bulk work without changing its
        // throughput or erasing the later walking-wheel tier.
        TickSpan::new(90),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                TIMBER_FLYWHEEL_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(400_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new(
        CAPABILITY_WOOD_TURNING_FLOW,
        800,
    ))
}

/// Shapes closely spaced timber slats into a replaceable coarse sizing panel. The chip stream is
/// the material removed to establish a repeatable aperture instead of treating precision as free.
fn shape_timber_riddle_panel() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_TIMBER_RIDDLE_PANEL,
        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
        Mass::from_milligrams(1_600_000),
        TickSpan::new(90),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_TIMBER_RIDDLE_PANEL),
                TIMBER_RIDDLE_PANEL_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new_required(
        CAPABILITY_WOODWORKING_FLOW,
        1_000,
    ))
}

fn saw_wood_boards() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SAW_WOOD_BOARDS,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(50),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(900_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new_required(
        CAPABILITY_SAWING_FLOW,
        1_500,
    ))
}

fn wood_exertion() -> SurvivalExertion {
    SurvivalExertion::new(
        Energy::from_nanojoules(750_000_000_000),
        Volume::from_microliters(200),
    )
}

fn shape_wood_boards() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_WOOD_BOARDS,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(50),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(800_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new(
        CAPABILITY_WOODWORKING_FLOW,
        1_000,
    ))
}

/// Dressed straight-grained boards supply short handles with a small, accounted kerf. The saw
/// already paid its own conversion loss. This is an efficient follow-up for a player who owns a
/// frame saw rather than shaping every short handle from a whole log.
fn cut_board_handles() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_CUT_BOARD_HANDLES,
        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
        Mass::from_milligrams(500_000),
        TickSpan::new(55),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(400_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new(
        CAPABILITY_WOODWORKING_FLOW,
        1_000,
    ))
}

fn shape_wood_handle() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_WOOD_HANDLE,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(40),
        wood_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
                Mass::from_milligrams(800_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new(
        CAPABILITY_WOOD_TURNING_FLOW,
        800,
    ))
}
