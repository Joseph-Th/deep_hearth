//! Portable primitive equipment and additive copper upgrade definitions.

use crate::equipment::{EquipmentDefinition, EquipmentDefinitionId, EquipmentUpgradeProfile};
use crate::material::{CommodityKey, MaterialAssemblyProfile, MaterialInputSpec};

use crate::content::crafted_parts::COPPER_REINFORCEMENT_MASS;
use crate::content::materials::{FORM_REINFORCEMENT, MATERIAL_COPPER};

mod combat;
mod dressing;
mod field_tools;
mod fieldwork;
mod foundry;
mod metalworking;
mod mining;
mod power;
mod precision;
mod processing;
mod toolroom;
mod woodworking;

pub(super) fn definitions() -> Vec<EquipmentDefinition> {
    vec![
        field_tools::flint_woodworking_knife(),
        field_tools::copper_hand_saw(),
        field_tools::copper_stone_chisel(),
        combat::wooden_club(),
        combat::stone_spear(),
        dressing::stone_cobbing_hammer(),
        dressing::stone_mortar_and_pestle(),
        dressing::timber_dressing_bench(),
        metalworking::timber_treadle_hammer(),
        metalworking::timber_helve_hammer(),
        metalworking::timber_wire_drawbench(),
        metalworking::flywheel_wire_drawbench(),
        mining::stone_pick(),
        mining::iron_pick(),
        mining::stone_digging_shovel(),
        power::stone_hand_crank(),
        mining::copper_reinforced_pick(),
        power::copper_reinforced_hand_crank(),
        mining::stone_quarry_pick(),
        mining::copper_reinforced_stone_quarry_pick(),
        mining::stone_geological_hammer(),
        mining::copper_reinforced_geological_hammer(),
        fieldwork::timber_channel_sampling_frame(),
        fieldwork::timber_tripod_core_drill(),
        precision::stone_flywheel_pump_drill(),
        precision::timber_spindle_drill(),
        power::timber_treadle_drive(),
        power::timber_walking_wheel_drive(),
        processing::stone_crusher(),
        processing::stone_separator(),
        processing::copper_wound_magnetic_separator(),
        processing::stone_rotary_quern(),
        processing::timber_riddle_sizing_screen(),
        processing::copper_plate_sizing_screen(),
        processing::copper_reinforced_stone_crusher(),
        processing::copper_reinforced_stone_separator(),
        processing::copper_reinforced_stone_rotary_quern(),
        processing::timber_frame_comminution_mill(),
        processing::timber_ore_dressing_table(),
        woodworking::stone_woodworking_adze(),
        woodworking::copper_reinforced_woodworking_adze(),
        woodworking::timber_frame_saw_bench(),
        woodworking::timber_sash_sawmill(),
        woodworking::timber_spring_pole_lathe(),
        woodworking::timber_flywheel_lathe(),
        toolroom::timber_treadle_grindstone(),
        toolroom::timber_flywheel_grinding_bench(),
        foundry::timber_treadle_dynamo(),
        foundry::double_wound_treadle_dynamo(),
        foundry::stone_arc_crucible_furnace(),
        foundry::four_pot_arc_crucible_furnace(),
        foundry::sealed_oxide_reduction_furnace(),
        foundry::graphite_arc_furnace(),
        foundry::graphite_ingot_mold(),
        foundry::banked_graphite_arc_furnace(),
        foundry::banked_graphite_ingot_mold(),
        foundry::stone_ingot_mold(),
        foundry::fired_ceramic_ingot_mold(),
        foundry::stone_pit_kiln(),
        stone_cooking_slab(),
        foundry::fueled_copper_crucible(),
        foundry::expanded_fueled_copper_crucible(),
        foundry::clay_faced_stone_casting_bed(),
        foundry::four_cavity_stone_ingot_mold(),
        copper_lift_pump(),
        shaft_dynamo(),
        shaft_motor(),
        timber_wind_drive(),
        timber_sleep_platform(),
        bedded_sleep_platform(),
    ]
}

/// Vertical-axis timber rotor with a replaceable wooden shaft and stone flywheel.
fn timber_wind_drive() -> EquipmentDefinition {
    use super::authoring::{EquipmentDefinitionAuthoringExt, assembled_definition, thresholds};
    use crate::content::{
        EQUIPMENT_TIMBER_WIND_DRIVE, FORM_BOARD, FORM_FLYWHEEL, FORM_HANDLE, MATERIAL_STONE,
        MATERIAL_WOOD,
    };
    use crate::core::quantity::Mass;
    let handle = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    assembled_definition(
        EQUIPMENT_TIMBER_WIND_DRIVE,
        "timber vertical-axis wind drive",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(2_400_000),
            ),
            MaterialInputSpec::pure(handle, Mass::from_milligrams(400_000)),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                Mass::from_milligrams(900_000),
            ),
        ]),
        crate::capability::CapabilityProfile::default(),
        thresholds(),
    )
    .with_assembly_component_maintenance(handle)
}

/// Small positive-displacement water lift with a timber frame and copper riser.
fn copper_lift_pump() -> EquipmentDefinition {
    use super::authoring::{EquipmentDefinitionAuthoringExt, assembled_definition, thresholds};
    use crate::content::{EQUIPMENT_COPPER_LIFT_PUMP, FORM_BOARD, FORM_HANDLE, MATERIAL_WOOD};
    use crate::core::quantity::Mass;
    let handle = CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE);
    assembled_definition(
        EQUIPMENT_COPPER_LIFT_PUMP,
        "copper mechanical water lift pump",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(896_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
            MaterialInputSpec::pure(handle, Mass::from_milligrams(200_000)),
        ]),
        crate::capability::CapabilityProfile::default(),
        thresholds(),
    )
    .with_assembly_component_maintenance(handle)
}

/// Mechanically driven generator with its own winding and rotor stock.
fn shaft_dynamo() -> EquipmentDefinition {
    use super::authoring::{EquipmentDefinitionAuthoringExt, assembled_definition, thresholds};
    use crate::content::{
        EQUIPMENT_SHAFT_DYNAMO, FORM_BOARD, FORM_ELECTRICAL_WINDING, FORM_FLYWHEEL, MATERIAL_WOOD,
    };
    use crate::core::quantity::Mass;
    let winding = CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING);
    assembled_definition(
        EQUIPMENT_SHAFT_DYNAMO,
        "copper-wound shaft dynamo",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(winding, Mass::from_milligrams(216_000)),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(160_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                Mass::from_milligrams(1_950_000),
            ),
        ]),
        crate::capability::CapabilityProfile::default(),
        thresholds(),
    )
    .with_assembly_component_maintenance(winding)
}

/// Electrical motor with heavier copper windings and a serviceable rotor.
fn shaft_motor() -> EquipmentDefinition {
    use super::authoring::{EquipmentDefinitionAuthoringExt, assembled_definition, thresholds};
    use crate::content::{
        EQUIPMENT_SHAFT_MOTOR, FORM_BOARD, FORM_ELECTRICAL_WINDING, FORM_FLYWHEEL, MATERIAL_WOOD,
    };
    use crate::core::quantity::Mass;
    let winding = CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING);
    assembled_definition(
        EQUIPMENT_SHAFT_MOTOR,
        "copper-wound electric shaft motor",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(winding, Mass::from_milligrams(324_000)),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(240_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                Mass::from_milligrams(1_950_000),
            ),
        ]),
        crate::capability::CapabilityProfile::default(),
        thresholds(),
    )
    .with_assembly_component_maintenance(winding)
}

/// Raised slatted sleeping platform assembled from ordinary sawn timber.
fn timber_sleep_platform() -> EquipmentDefinition {
    use super::authoring::EquipmentDefinitionAuthoringExt;
    use crate::content::{EQUIPMENT_TIMBER_SLEEP_PLATFORM, FORM_BOARD, FORM_LOG, MATERIAL_WOOD};
    use crate::core::quantity::Mass;
    super::authoring::assembled_definition(
        EQUIPMENT_TIMBER_SLEEP_PLATFORM,
        "timber sleeping platform",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(4_800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                Mass::from_milligrams(2_000_000),
            ),
        ]),
        super::authoring::profile([]),
        super::authoring::thresholds(),
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_WOOD, FORM_BOARD))
}

/// Raised platform with a separately crafted tray holding resilient wood shavings.
fn bedded_sleep_platform() -> EquipmentDefinition {
    use super::authoring::EquipmentDefinitionAuthoringExt;
    use crate::content::{
        EQUIPMENT_BEDDED_SLEEP_PLATFORM, EQUIPMENT_TIMBER_SLEEP_PLATFORM, FORM_BEDDING_TRAY,
        FORM_BOARD, FORM_LOG, MATERIAL_WOOD,
    };
    use crate::core::quantity::Mass;
    let board = CommodityKey::new(MATERIAL_WOOD, FORM_BOARD);
    let tray = MaterialInputSpec::pure(
        CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY),
        crate::content::crafted_parts::TIMBER_BEDDING_TRAY_MASS,
    );
    super::authoring::assembled_definition(
        EQUIPMENT_BEDDED_SLEEP_PLATFORM,
        "chip-bedded sleeping platform",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(board, Mass::from_milligrams(4_800_000)),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                Mass::from_milligrams(2_000_000),
            ),
            tray.clone(),
        ]),
        super::authoring::profile([]),
        super::authoring::thresholds(),
    )
    .with_assembly_component_maintenance(board)
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_TIMBER_SLEEP_PLATFORM,
        MaterialAssemblyProfile::new(vec![tray]),
    ))
}

fn copper_reinforcement_input() -> MaterialInputSpec {
    MaterialInputSpec::pure(
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        COPPER_REINFORCEMENT_MASS,
    )
}

fn copper_upgrade(from: EquipmentDefinitionId) -> EquipmentUpgradeProfile {
    EquipmentUpgradeProfile::new(
        from,
        MaterialAssemblyProfile::new(vec![copper_reinforcement_input()]),
    )
}

/// A covered stone cooking surface uses a separate fuel hearth; it is not a kiln.
fn stone_cooking_slab() -> EquipmentDefinition {
    use super::authoring::{
        EquipmentDefinitionAuthoringExt, assembled_definition, profile, thresholds,
    };
    use crate::capability::CapabilityValue;
    use crate::content::capabilities::{
        CAPABILITY_COOKING_POWER, CAPABILITY_THERMAL_BATCH, CAPABILITY_THERMAL_MAX_TEMPERATURE,
    };
    use crate::content::{EQUIPMENT_STONE_COOKING_SLAB, FORM_LUMP, MATERIAL_STONE};
    use crate::core::quantity::{Mass, Power, Temperature};
    assembled_definition(
        EQUIPMENT_STONE_COOKING_SLAB,
        "covered stone cooking slab",
        MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_500_000),
        )]),
        profile(vec![
            (
                CAPABILITY_COOKING_POWER,
                CapabilityValue::Power(Power::from_microwatts(250_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(373_150)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(Mass::from_milligrams(500_000)),
            ),
        ]),
        thresholds(),
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_STONE, FORM_LUMP))
}
