//! Direct-labor fabrication, shaping, and material-recovery process definitions.

use crate::production::ProcessDefinition;

use super::{
    PROCESS_COLD_WORK_CAST_COPPER_SAW_BLADE, PROCESS_COLD_WORK_CAST_COPPER_WINDING,
    PROCESS_COLD_WORK_COPPER_ELECTRICAL_WINDING, PROCESS_COLD_WORK_COPPER_INGOT_REINFORCEMENT,
    PROCESS_COLD_WORK_COPPER_REINFORCEMENT, PROCESS_COLD_WORK_COPPER_SAW_BLADE,
    PROCESS_COLD_WORK_COPPER_SCRAP_REINFORCEMENT, PROCESS_CRUSH_BROKEN_CERAMIC_CROCK,
    PROCESS_CRUSH_CERAMIC_INGOT_MOLD, PROCESS_CUT_BOARD_HANDLES,
    PROCESS_DRAW_COPPER_ELECTRICAL_WINDING, PROCESS_DRESS_STONE_CHIP_DRILL_BIT,
    PROCESS_FINISH_IRON_PICK_HEAD_FROM_INGOT, PROCESS_FINISH_IRON_PICK_HEAD_FROM_SCRAP,
    PROCESS_GRIND_STONE_SCRAP_DRILL_BIT, PROCESS_GRIND_STONE_SCRAP_TOOL,
    PROCESS_KNAP_FLINT_CUTTING_HEAD, PROCESS_KNAP_STONE_CRUSHER_JAW_FACE,
    PROCESS_KNAP_STONE_DRILL_BIT, PROCESS_KNAP_STONE_TOOL, PROCESS_PACK_CLAY_BINDER,
    PROCESS_PIERCE_CAST_COPPER_SCREEN_PLATE, PROCESS_PIERCE_COPPER_SCREEN_PLATE,
    PROCESS_RECONDITION_CLAY_BINDER, PROCESS_RECOVER_WOOD_SCRAP_BOARDS,
    PROCESS_REKNAP_STONE_SCRAP_TOOL, PROCESS_REWORK_WOOD_SCRAP_HANDLE,
    PROCESS_SALVAGE_BEDDING_TRAY, PROCESS_SALVAGE_GRAPHITE_REFRACTORY_BLOCK,
    PROCESS_SAW_WOOD_BOARDS, PROCESS_SHAPE_BEDDING_TRAY, PROCESS_SHAPE_CLAY_GREENWARE_CROCK,
    PROCESS_SHAPE_CLAY_INGOT_MOLD, PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK,
    PROCESS_SHAPE_STONE_CRUSHER_BLOCK, PROCESS_SHAPE_STONE_DRAWPLATE, PROCESS_SHAPE_STONE_FLYWHEEL,
    PROCESS_SHAPE_STONE_GRINDSTONE_WHEEL, PROCESS_SHAPE_TIMBER_FLYWHEEL,
    PROCESS_SHAPE_TIMBER_RIDDLE_PANEL, PROCESS_SHAPE_WOOD_BOARDS, PROCESS_SHAPE_WOOD_HANDLE,
    PROCESS_SORT_AND_KNAP_STONE_CHIP_TOOL, PROCESS_SORT_QUARRY_STONE,
};

pub(super) fn definitions() -> [ProcessDefinition; 44] {
    [
        ProcessDefinition::new(
            PROCESS_SORT_QUARRY_STONE,
            "sort sound stone from quarry fragments",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_BEDDING_TRAY,
            "shape chip-filled bedding tray",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SALVAGE_BEDDING_TRAY,
            "salvage chip-filled bedding tray",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SALVAGE_GRAPHITE_REFRACTORY_BLOCK,
            "salvage graphite refractory block into chips",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK,
            "shape graphite refractory block",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_CLAY_INGOT_MOLD,
            "shape dry clay ingot mold",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_CRUSH_CERAMIC_INGOT_MOLD,
            "crush retired ceramic ingot mold to mineral grit",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_CLAY_GREENWARE_CROCK,
            "shape dry-clay greenware crock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_CRUSH_BROKEN_CERAMIC_CROCK,
            "crush fired ceramic crock into clay grit",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_KNAP_FLINT_CUTTING_HEAD,
            "knap flint cutting head",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_FINISH_IRON_PICK_HEAD_FROM_SCRAP,
            "grind reclaimed iron stock into mining head",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_FINISH_IRON_PICK_HEAD_FROM_INGOT,
            "grind cast iron stock into mining head",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_CUT_BOARD_HANDLES,
            "cut handles from dressed boards",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_REKNAP_STONE_SCRAP_TOOL,
            "reknap stone scrap tool",
            Vec::new(),
        ),
        ProcessDefinition::new(PROCESS_KNAP_STONE_TOOL, "knap stone tool", Vec::new()),
        ProcessDefinition::new(
            PROCESS_SORT_AND_KNAP_STONE_CHIP_TOOL,
            "sort and knap excavated stone fragments",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_KNAP_STONE_CRUSHER_JAW_FACE,
            "knap stone crusher jaw face",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_STONE_CRUSHER_BLOCK,
            "shape stone crusher structural block",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_KNAP_STONE_DRILL_BIT,
            "knap stone rotary drill bit",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_DRESS_STONE_CHIP_DRILL_BIT,
            "dress stone chip into rotary drill bit",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_STONE_GRINDSTONE_WHEEL,
            "shape abrasive grindstone wheel",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_STONE_DRAWPLATE,
            "shape polished stone drawplate",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_GRIND_STONE_SCRAP_TOOL,
            "grind stone scrap into service tool stock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_GRIND_STONE_SCRAP_DRILL_BIT,
            "grind stone scrap into rotary drill bit",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_PACK_CLAY_BINDER,
            "pack clay-rich earth into binder stock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_RECONDITION_CLAY_BINDER,
            "recondition spent clay binder",
            Vec::new(),
        ),
        ProcessDefinition::new(PROCESS_SHAPE_WOOD_HANDLE, "shape wood handle", Vec::new()),
        ProcessDefinition::new(
            PROCESS_SHAPE_STONE_FLYWHEEL,
            "shape stone flywheel",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_COPPER_REINFORCEMENT,
            "cold-work native copper reinforcement",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_COPPER_INGOT_REINFORCEMENT,
            "cold-work cast copper ingot reinforcement",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_COPPER_SCRAP_REINFORCEMENT,
            "rework copper scrap reinforcement",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_PIERCE_COPPER_SCREEN_PLATE,
            "pierce copper sizing screen plate",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_COPPER_SAW_BLADE,
            "cold-work copper frame-saw blade",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_COPPER_ELECTRICAL_WINDING,
            "cold-work copper conductor winding",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_DRAW_COPPER_ELECTRICAL_WINDING,
            "draw copper conductor winding",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SAW_WOOD_BOARDS,
            "rip timber boards on frame saw",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_TIMBER_RIDDLE_PANEL,
            "shape timber riddle panel",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SHAPE_TIMBER_FLYWHEEL,
            "shape timber flywheel",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_REWORK_WOOD_SCRAP_HANDLE,
            "rework wood scrap into handle stock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_RECOVER_WOOD_SCRAP_BOARDS,
            "recover board stock from wood scrap",
            Vec::new(),
        ),
        ProcessDefinition::new(PROCESS_SHAPE_WOOD_BOARDS, "shape timber boards", Vec::new()),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_CAST_COPPER_SAW_BLADE,
            "form copper saw blade from cast stock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_COLD_WORK_CAST_COPPER_WINDING,
            "form copper conductor winding from cast stock",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_PIERCE_CAST_COPPER_SCREEN_PLATE,
            "pierce copper screen plate from cast stock",
            Vec::new(),
        ),
    ]
}
