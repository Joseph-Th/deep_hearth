//! Stone hand-processing definitions.

use crate::core::quantity::{Energy, Mass, Volume};
use crate::core::time::TickSpan;
use crate::crafting::{ManualCraftDefinition, ManualCraftEquipmentProfile, ManualCraftOutput};
use crate::material::CommodityKey;
use crate::survival::SurvivalExertion;

use crate::content::capabilities::{
    CAPABILITY_STONE_CHISELING_FLOW, CAPABILITY_STONE_GRINDING_FLOW,
};
use crate::content::crafted_parts::{
    STONE_CRUSHER_BLOCK_MASS, STONE_CRUSHER_JAW_FACE_MASS, STONE_DRAWPLATE_MASS,
    STONE_DRILL_BIT_MASS, STONE_FLYWHEEL_MASS, STONE_GRINDSTONE_WHEEL_MASS,
    STONE_PROVISIONS_CROCK_BODY_MASS,
};
use crate::content::materials::{
    FORM_BLOCK, FORM_CHIP, FORM_CRUSHER_BLOCK, FORM_CRUSHER_JAW_FACE, FORM_DRAWPLATE,
    FORM_DRILL_BIT, FORM_FLYWHEEL, FORM_GRINDSTONE_WHEEL, FORM_LUMP, FORM_ORE,
    FORM_RAIN_BASIN_BODY, FORM_SCRAP, FORM_STONE_CROCK_BODY, FORM_TOOL, FORM_TRAVEL_CROCK_BODY,
    MATERIAL_FLINT, MATERIAL_GRAPHITE, MATERIAL_STONE,
};
use crate::content::processes::{
    PROCESS_CHISEL_STONE_PROVISIONS_CROCK, PROCESS_DRESS_STONE_CHIP_DRILL_BIT,
    PROCESS_GRIND_STONE_SCRAP_DRILL_BIT, PROCESS_GRIND_STONE_SCRAP_TOOL,
    PROCESS_KNAP_FLINT_CUTTING_HEAD, PROCESS_KNAP_STONE_CRUSHER_JAW_FACE,
    PROCESS_KNAP_STONE_DRILL_BIT, PROCESS_KNAP_STONE_TOOL, PROCESS_REKNAP_STONE_SCRAP_TOOL,
    PROCESS_SALVAGE_GRAPHITE_REFRACTORY_BLOCK, PROCESS_SALVAGE_RAIN_BASIN,
    PROCESS_SALVAGE_STONE_PROVISIONS_CROCK_BODY, PROCESS_SALVAGE_TRAVEL_CROCK,
    PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK, PROCESS_SHAPE_RAIN_BASIN,
    PROCESS_SHAPE_STONE_CRUSHER_BLOCK, PROCESS_SHAPE_STONE_DRAWPLATE, PROCESS_SHAPE_STONE_FLYWHEEL,
    PROCESS_SHAPE_STONE_GRINDSTONE_WHEEL, PROCESS_SHAPE_STONE_PROVISIONS_CROCK,
    PROCESS_SHAPE_TRAVEL_CROCK, PROCESS_SORT_AND_KNAP_STONE_CHIP_TOOL, PROCESS_SORT_QUARRY_STONE,
};

pub(super) fn definitions() -> [ManualCraftDefinition; 23] {
    [
        shape_rain_basin(),
        salvage_rain_basin(),
        shape_travel_crock(),
        salvage_travel_crock(),
        knap_stone_tool(),
        sort_and_knap_stone_chip_tool(),
        sort_quarry_stone(),
        shape_stone_crusher_block(),
        knap_stone_crusher_jaw_face(),
        knap_stone_drill_bit(),
        dress_stone_chip_drill_bit(),
        reknap_stone_scrap_tool(),
        grind_stone_scrap_tool(),
        grind_stone_scrap_drill_bit(),
        shape_stone_flywheel(),
        shape_stone_grindstone_wheel(),
        shape_stone_drawplate(),
        shape_stone_provisions_crock(),
        salvage_stone_provisions_crock_body(),
        knap_flint_cutting_head(),
        chisel_stone_provisions_crock(),
        shape_graphite_refractory_block(),
        salvage_graphite_refractory_block(),
    ]
}

/// Shape selected pure graphite ore into consolidated refractory stock.
fn shape_graphite_refractory_block() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK,
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_ORE),
        Mass::from_milligrams(500_000),
        TickSpan::new(60),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
                Mass::from_milligrams(400_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
}

/// Return damaged refractory stock as chips, not fresh unshaped ore.
fn salvage_graphite_refractory_block() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SALVAGE_GRAPHITE_REFRACTORY_BLOCK,
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
        Mass::from_milligrams(400_000),
        TickSpan::new(30),
        stone_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP),
            Mass::from_milligrams(400_000),
        )],
    )
}

/// Produces a compact working edge and real flake residue from a finite nodule.
fn knap_flint_cutting_head() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_KNAP_FLINT_CUTTING_HEAD,
        CommodityKey::new(MATERIAL_FLINT, FORM_LUMP),
        Mass::from_milligrams(300_000),
        TickSpan::new(30),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_FLINT, FORM_TOOL),
                Mass::from_milligrams(220_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_FLINT, FORM_CHIP),
                Mass::from_milligrams(80_000),
            ),
        ],
    )
}

/// A copper chisel expedites an existing stone-crock project without free material
/// recovery; a player still has to collect three kilograms of stone.
fn chisel_stone_provisions_crock() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_CHISEL_STONE_PROVISIONS_CROCK,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(3_000_000),
        TickSpan::new(110),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                STONE_PROVISIONS_CROCK_BODY_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(600_000),
            ),
        ],
    )
    .with_equipment_profile(ManualCraftEquipmentProfile::new_required(
        CAPABILITY_STONE_CHISELING_FLOW,
        5_000,
    ))
}

/// Salvages useful large flakes from excavation debris. Intact stone remains quicker to work,
/// but a player can make a new basic head from material they already broke out of terrain.
fn sort_and_knap_stone_chip_tool() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SORT_AND_KNAP_STONE_CHIP_TOOL,
        CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(65),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
                Mass::from_milligrams(800_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
}

/// Sort usable large fragments from the ungraded chip stock, retaining rejects as scrap.
fn sort_quarry_stone() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SORT_QUARRY_STONE,
        CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
        Mass::from_milligrams(1_250_000),
        TickSpan::new(15),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(1_000_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
                Mass::from_milligrams(250_000),
            ),
        ],
    )
}

fn knap_stone_crusher_jaw_face() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_KNAP_STONE_CRUSHER_JAW_FACE,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(500_000),
        TickSpan::new(20),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_JAW_FACE),
                STONE_CRUSHER_JAW_FACE_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
}

fn shape_stone_crusher_block() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_STONE_CRUSHER_BLOCK,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_500_000),
        TickSpan::new(60),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_BLOCK),
                STONE_CRUSHER_BLOCK_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(300_000),
            ),
        ],
    )
}

fn grinding_profile() -> ManualCraftEquipmentProfile {
    ManualCraftEquipmentProfile::new_required(CAPABILITY_STONE_GRINDING_FLOW, 1_000)
}

/// Polishes and perforates a hard stone plate for repeated cold drawing of copper strip and rod.
///
/// The die is deliberately a durable service part rather than a consumed recipe catalyst. Building
/// it asks for real stone-shaping attention up front, while the drawbench later repays that cost by
/// eliminating the trimming loss of the general-purpose hammer route.
fn shape_stone_drawplate() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_STONE_DRAWPLATE,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(500_000),
        TickSpan::new(70),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_DRAWPLATE),
                STONE_DRAWPLATE_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
}

/// Abrasively reworks worn service stone with less mass loss than percussion reknapping.
fn grind_stone_scrap_tool() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_GRIND_STONE_SCRAP_TOOL,
        CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
        Mass::from_milligrams(900_000),
        TickSpan::new(60),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
                Mass::from_milligrams(800_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
    .with_equipment_profile(grinding_profile())
}

/// Recovers precision drill-bit stock from accumulated stone-service fragments.
fn grind_stone_scrap_drill_bit() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_GRIND_STONE_SCRAP_DRILL_BIT,
        CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
        Mass::from_milligrams(120_000),
        TickSpan::new(20),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_DRILL_BIT),
                STONE_DRILL_BIT_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(20_000),
            ),
        ],
    )
    .with_equipment_profile(grinding_profile())
}

fn shape_stone_grindstone_wheel() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_STONE_GRINDSTONE_WHEEL,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_600_000),
        TickSpan::new(100),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_GRINDSTONE_WHEEL),
                STONE_GRINDSTONE_WHEEL_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
}

fn dress_stone_chip_drill_bit() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_DRESS_STONE_CHIP_DRILL_BIT,
        CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
        STONE_DRILL_BIT_MASS,
        TickSpan::new(12),
        stone_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_STONE, FORM_DRILL_BIT),
            STONE_DRILL_BIT_MASS,
        )],
    )
}

fn knap_stone_drill_bit() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_KNAP_STONE_DRILL_BIT,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(200_000),
        TickSpan::new(20),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_DRILL_BIT),
                STONE_DRILL_BIT_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
}

fn shape_stone_provisions_crock() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_STONE_PROVISIONS_CROCK,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(3_000_000),
        TickSpan::new(180),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                STONE_PROVISIONS_CROCK_BODY_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(600_000),
            ),
        ],
    )
}

fn salvage_stone_provisions_crock_body() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SALVAGE_STONE_PROVISIONS_CROCK_BODY,
        CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
        STONE_PROVISIONS_CROCK_BODY_MASS,
        TickSpan::new(70),
        stone_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
            STONE_PROVISIONS_CROCK_BODY_MASS,
        )],
    )
}

fn shape_travel_crock() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_TRAVEL_CROCK,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_500_000),
        TickSpan::new(90),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY),
                crate::fluid::TRAVEL_WATER_JAR_BODY_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(300_000),
            ),
        ],
    )
}

fn shape_rain_basin() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_RAIN_BASIN,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(6_000_000),
        TickSpan::new(360),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY),
                crate::fluid::RAIN_BASIN_BODY_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(1_200_000),
            ),
        ],
    )
}

fn salvage_rain_basin() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SALVAGE_RAIN_BASIN,
        CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY),
        crate::fluid::RAIN_BASIN_BODY_MASS,
        TickSpan::new(140),
        stone_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
            crate::fluid::RAIN_BASIN_BODY_MASS,
        )],
    )
}

fn salvage_travel_crock() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SALVAGE_TRAVEL_CROCK,
        CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY),
        crate::fluid::TRAVEL_WATER_JAR_BODY_MASS,
        TickSpan::new(35),
        stone_exertion(),
        vec![ManualCraftOutput::new(
            CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
            crate::fluid::TRAVEL_WATER_JAR_BODY_MASS,
        )],
    )
}

fn stone_exertion() -> SurvivalExertion {
    SurvivalExertion::new(
        Energy::from_nanojoules(1_000_000_000_000),
        Volume::from_microliters(250),
    )
}

fn knap_stone_tool() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_KNAP_STONE_TOOL,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(40),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
                Mass::from_milligrams(800_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
}

fn reknap_stone_scrap_tool() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_REKNAP_STONE_SCRAP_TOOL,
        CommodityKey::new(MATERIAL_STONE, FORM_SCRAP),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(60),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
                Mass::from_milligrams(800_000),
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(200_000),
            ),
        ],
    )
}

fn shape_stone_flywheel() -> ManualCraftDefinition {
    ManualCraftDefinition::new(
        PROCESS_SHAPE_STONE_FLYWHEEL,
        CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        Mass::from_milligrams(1_000_000),
        TickSpan::new(60),
        stone_exertion(),
        vec![
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                STONE_FLYWHEEL_MASS,
            ),
            ManualCraftOutput::new(
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(100_000),
            ),
        ],
    )
}
