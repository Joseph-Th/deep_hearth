//! Built-in workshop material transformations with physical resolver ownership.

use crate::capability::{
    CapabilityComparison, CapabilityId, CapabilityRequirement, CapabilityValue,
};
use crate::core::quantity::{Mass, MassFlow, Power, Temperature};
use crate::production::{ProcessId, ProductionRegistry};

use super::capabilities::{CAPABILITY_THERMAL_BATCH, CAPABILITY_THERMAL_MAX_TEMPERATURE};

pub const PROCESS_CRUSH_ORE: ProcessId = ProcessId::new(1);
pub const PROCESS_MELT_PURE_COPPER: ProcessId = ProcessId::new(2);
pub const PROCESS_CAST_PURE_COPPER: ProcessId = ProcessId::new(3);
pub const PROCESS_SCREEN_CRUSHED_ORE: ProcessId = ProcessId::new(4);
pub const PROCESS_GRIND_CRUSHED_ORE: ProcessId = ProcessId::new(5);
pub const PROCESS_FINE_GRIND_SCREEN_OVERSIZE: ProcessId = ProcessId::new(6);
pub const PROCESS_KNAP_STONE_TOOL: ProcessId = ProcessId::new(7);
pub const PROCESS_SHAPE_WOOD_HANDLE: ProcessId = ProcessId::new(8);
pub const PROCESS_SHAPE_STONE_FLYWHEEL: ProcessId = ProcessId::new(9);
pub const PROCESS_COLD_WORK_COPPER_REINFORCEMENT: ProcessId = ProcessId::new(10);
pub const PROCESS_SEPARATE_NATIVE_COPPER: ProcessId = ProcessId::new(11);
pub const PROCESS_CONCENTRATE_COPPER: ProcessId = ProcessId::new(12);
pub const PROCESS_HAND_SORT_NATIVE_COPPER: ProcessId = ProcessId::new(13);
pub const PROCESS_SHAPE_WOOD_BOARDS: ProcessId = ProcessId::new(14);
pub const PROCESS_HAND_BREAK_ORE: ProcessId = ProcessId::new(15);
pub const PROCESS_ASSEMBLE_TIMBER_CHEST: ProcessId = ProcessId::new(16);
pub const PROCESS_HEAT_MATERIAL_BATCH: ProcessId = ProcessId::new(17);
pub const PROCESS_COLD_WORK_COPPER_SCRAP_REINFORCEMENT: ProcessId = ProcessId::new(18);
pub const PROCESS_ASSEMBLE_DOUBLE_WALL_TIMBER_CHEST: ProcessId = ProcessId::new(19);
pub const PROCESS_SALVAGE_TIMBER_CHEST_BODY: ProcessId = ProcessId::new(20);
pub const PROCESS_SALVAGE_DOUBLE_WALL_TIMBER_CHEST_BODY: ProcessId = ProcessId::new(21);
pub const PROCESS_REKNAP_STONE_SCRAP_TOOL: ProcessId = ProcessId::new(22);
pub const PROCESS_ASSEMBLE_BULK_TIMBER_CRATE: ProcessId = ProcessId::new(23);
pub const PROCESS_SALVAGE_BULK_TIMBER_CRATE_BODY: ProcessId = ProcessId::new(24);
pub const PROCESS_ASSEMBLE_INSULATED_TIMBER_PANTRY: ProcessId = ProcessId::new(25);
pub const PROCESS_SALVAGE_INSULATED_TIMBER_PANTRY_BODY: ProcessId = ProcessId::new(26);
pub const PROCESS_ASSEMBLE_ROUGH_TIMBER_FIELD_BOX: ProcessId = ProcessId::new(27);
pub const PROCESS_SALVAGE_ROUGH_TIMBER_FIELD_BOX_BODY: ProcessId = ProcessId::new(28);
pub const PROCESS_SHAPE_STONE_PROVISIONS_CROCK: ProcessId = ProcessId::new(29);
pub const PROCESS_SALVAGE_STONE_PROVISIONS_CROCK_BODY: ProcessId = ProcessId::new(30);
pub const PROCESS_PIERCE_COPPER_SCREEN_PLATE: ProcessId = ProcessId::new(31);
pub const PROCESS_COLD_WORK_COPPER_SAW_BLADE: ProcessId = ProcessId::new(32);
pub const PROCESS_SAW_WOOD_BOARDS: ProcessId = ProcessId::new(33);
pub const PROCESS_SHAPE_TIMBER_RIDDLE_PANEL: ProcessId = ProcessId::new(34);
pub const PROCESS_SHAPE_TIMBER_FLYWHEEL: ProcessId = ProcessId::new(35);
pub const PROCESS_REWORK_WOOD_SCRAP_HANDLE: ProcessId = ProcessId::new(36);
pub const PROCESS_RECOVER_WOOD_SCRAP_BOARDS: ProcessId = ProcessId::new(37);
pub const PROCESS_REGRIND_COPPER_TAILINGS: ProcessId = ProcessId::new(38);
pub const PROCESS_SCAVENGE_COPPER_TAILINGS: ProcessId = ProcessId::new(39);
pub const PROCESS_CLEAN_NATIVE_COPPER_CONCENTRATE: ProcessId = ProcessId::new(40);
pub const PROCESS_POWER_SAW_WOOD_BOARDS: ProcessId = ProcessId::new(41);
pub const PROCESS_POWER_HAMMER_COPPER_REINFORCEMENT: ProcessId = ProcessId::new(42);
pub const PROCESS_POWER_HAMMER_COPPER_SCRAP_REINFORCEMENT: ProcessId = ProcessId::new(43);
pub const PROCESS_POWER_HAMMER_COPPER_SAW_BLADE: ProcessId = ProcessId::new(44);
pub const PROCESS_KNAP_STONE_DRILL_BIT: ProcessId = ProcessId::new(45);
pub const PROCESS_DRESS_STONE_CHIP_DRILL_BIT: ProcessId = ProcessId::new(46);
pub const PROCESS_POWER_DRILL_COPPER_SCREEN_PLATE: ProcessId = ProcessId::new(47);
pub const PROCESS_POWER_TURN_WOOD_HANDLE: ProcessId = ProcessId::new(48);
pub const PROCESS_POWER_TURN_TIMBER_FLYWHEEL: ProcessId = ProcessId::new(49);
pub const PROCESS_SHAPE_STONE_GRINDSTONE_WHEEL: ProcessId = ProcessId::new(50);
pub const PROCESS_GRIND_STONE_SCRAP_TOOL: ProcessId = ProcessId::new(51);
pub const PROCESS_GRIND_STONE_SCRAP_DRILL_BIT: ProcessId = ProcessId::new(52);
pub const PROCESS_POWER_GRIND_STONE_SCRAP_TOOL: ProcessId = ProcessId::new(53);
pub const PROCESS_POWER_GRIND_STONE_SCRAP_DRILL_BIT: ProcessId = ProcessId::new(54);
pub const PROCESS_COLD_WORK_COPPER_INGOT_REINFORCEMENT: ProcessId = ProcessId::new(55);
pub const PROCESS_COLD_WORK_COPPER_ELECTRICAL_WINDING: ProcessId = ProcessId::new(56);
pub const PROCESS_POWER_HAMMER_COPPER_ELECTRICAL_WINDING: ProcessId = ProcessId::new(57);
pub const PROCESS_SHAPE_STONE_DRAWPLATE: ProcessId = ProcessId::new(58);
pub const PROCESS_DRAW_COPPER_ELECTRICAL_WINDING: ProcessId = ProcessId::new(59);
pub const PROCESS_POWER_DRAW_COPPER_ELECTRICAL_WINDING: ProcessId = ProcessId::new(60);
pub const PROCESS_PACK_CLAY_BINDER: ProcessId = ProcessId::new(61);
pub const PROCESS_RECONDITION_CLAY_BINDER: ProcessId = ProcessId::new(62);
pub const PROCESS_HAND_GRIND_CRUSHED_ORE: ProcessId = ProcessId::new(63);
pub const PROCESS_KNAP_STONE_CRUSHER_JAW_FACE: ProcessId = ProcessId::new(64);
pub const PROCESS_SHAPE_STONE_CRUSHER_BLOCK: ProcessId = ProcessId::new(65);
pub const PROCESS_SORT_AND_KNAP_STONE_CHIP_TOOL: ProcessId = ProcessId::new(66);
/// Cast stock feeds higher-value metalwork without first being converted into native copper.
pub const PROCESS_COLD_WORK_CAST_COPPER_SAW_BLADE: ProcessId = ProcessId::new(67);
pub const PROCESS_COLD_WORK_CAST_COPPER_WINDING: ProcessId = ProcessId::new(68);
pub const PROCESS_PIERCE_CAST_COPPER_SCREEN_PLATE: ProcessId = ProcessId::new(69);
/// The established settlement machines can repeat cast-stock finishing with finite stored work.
pub const PROCESS_POWER_HAMMER_CAST_COPPER_SAW_BLADE: ProcessId = ProcessId::new(70);
pub const PROCESS_POWER_HAMMER_CAST_COPPER_WINDING: ProcessId = ProcessId::new(71);
pub const PROCESS_POWER_DRILL_CAST_COPPER_SCREEN_PLATE: ProcessId = ProcessId::new(72);
/// Rip prepared board stock into short handle blanks with explicit offcuts.
pub const PROCESS_CUT_BOARD_HANDLES: ProcessId = ProcessId::new(73);
pub const PROCESS_POWER_TURN_BOARD_HANDLES: ProcessId = ProcessId::new(74);
pub const PROCESS_MELT_RECYCLED_IRON: ProcessId = ProcessId::new(75);
pub const PROCESS_CAST_IRON_INGOT: ProcessId = ProcessId::new(76);
pub const PROCESS_MELT_RECYCLED_TIN: ProcessId = ProcessId::new(77);
pub const PROCESS_CAST_TIN_INGOT: ProcessId = ProcessId::new(78);
pub const PROCESS_MELT_RECYCLED_ZINC: ProcessId = ProcessId::new(79);
pub const PROCESS_CAST_ZINC_INGOT: ProcessId = ProcessId::new(80);
pub const PROCESS_FINISH_IRON_PICK_HEAD_FROM_SCRAP: ProcessId = ProcessId::new(81);
pub const PROCESS_FINISH_IRON_PICK_HEAD_FROM_INGOT: ProcessId = ProcessId::new(82);
pub const PROCESS_PRECIPITATE_LEAD_FROM_GALENA: ProcessId = ProcessId::new(83);
pub const PROCESS_CAST_LEAD_INGOT: ProcessId = ProcessId::new(84);
pub const PROCESS_CONCENTRATE_CASSITERITE: ProcessId = ProcessId::new(85);
pub const PROCESS_MAGNETIC_CONCENTRATE_MAGNETITE: ProcessId = ProcessId::new(86);
pub const PROCESS_HAND_PICK_CASSITERITE: ProcessId = ProcessId::new(87);
pub const PROCESS_REGRIND_CASSITERITE_PICKING_TAILINGS: ProcessId = ProcessId::new(88);
pub const PROCESS_SCAVENGE_CASSITERITE_TAILINGS: ProcessId = ProcessId::new(89);
pub const PROCESS_HAND_PICK_GALENA: ProcessId = ProcessId::new(90);
pub const PROCESS_REGRIND_GALENA_PICKING_TAILINGS: ProcessId = ProcessId::new(91);
pub const PROCESS_SCAVENGE_GALENA_TAILINGS: ProcessId = ProcessId::new(92);
pub const PROCESS_CLEAN_GALENA_CONCENTRATE: ProcessId = ProcessId::new(93);
/// Reclaimed lead is metal, unlike PbS galena which needs the balanced furnace reaction.
pub const PROCESS_MELT_RECYCLED_LEAD: ProcessId = ProcessId::new(94);
/// Manual visual Fe2O3 selection and mechanical recovery; no iron reduction.
pub const PROCESS_HAND_PICK_HEMATITE: ProcessId = ProcessId::new(95);
pub const PROCESS_REGRIND_HEMATITE_PICKING_TAILINGS: ProcessId = ProcessId::new(96);
pub const PROCESS_SCAVENGE_HEMATITE_TAILINGS: ProcessId = ProcessId::new(97);
pub const PROCESS_CLEAN_HEMATITE_CONCENTRATE: ProcessId = ProcessId::new(98);
pub const PROCESS_KNAP_FLINT_CUTTING_HEAD: ProcessId = ProcessId::new(99);
pub const PROCESS_CHISEL_STONE_PROVISIONS_CROCK: ProcessId = ProcessId::new(100);
pub const PROCESS_SHAPE_CLAY_GREENWARE_CROCK: ProcessId = ProcessId::new(101);
pub const PROCESS_FIRE_CLAY_CROCK: ProcessId = ProcessId::new(102);
pub const PROCESS_CRUSH_BROKEN_CERAMIC_CROCK: ProcessId = ProcessId::new(103);
pub const PROCESS_COOL_FIRED_CLAY_CROCK: ProcessId = ProcessId::new(104);
pub const PROCESS_SHAPE_CLAY_INGOT_MOLD: ProcessId = ProcessId::new(105);
pub const PROCESS_FIRE_CLAY_INGOT_MOLD: ProcessId = ProcessId::new(106);
pub const PROCESS_COOL_FIRED_CLAY_INGOT_MOLD: ProcessId = ProcessId::new(107);
pub const PROCESS_CRUSH_CERAMIC_INGOT_MOLD: ProcessId = ProcessId::new(108);
pub const PROCESS_SORT_WILD_NUTS_FOR_WINTER: ProcessId = ProcessId::new(109);
pub const PROCESS_CURE_WILD_TUBERS: ProcessId = ProcessId::new(110);
/// Pure-metal remelting before electrical generation; not ore reduction.
pub const PROCESS_MELT_FUELED_COPPER: ProcessId = ProcessId::new(111);
pub const PROCESS_SORT_SMALL_NUT_PORTION: ProcessId = ProcessId::new(112);
pub const PROCESS_CURE_SMALL_TUBER_PORTION: ProcessId = ProcessId::new(113);
pub const PROCESS_REDUCE_CASSITERITE: ProcessId = ProcessId::new(114);
pub const PROCESS_REDUCE_HEMATITE: ProcessId = ProcessId::new(115);
pub const PROCESS_COOL_IRON_BLOOM: ProcessId = ProcessId::new(116);
pub const PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK: ProcessId = ProcessId::new(117);
pub const PROCESS_SALVAGE_GRAPHITE_REFRACTORY_BLOCK: ProcessId = ProcessId::new(118);
pub const PROCESS_SHAPE_BEDDING_TRAY: ProcessId = ProcessId::new(119);
pub const PROCESS_SALVAGE_BEDDING_TRAY: ProcessId = ProcessId::new(120);
pub const PROCESS_SORT_GRAIN_FOR_WINTER: ProcessId = ProcessId::new(121);
pub const PROCESS_SORT_SMALL_GRAIN_PORTION: ProcessId = ProcessId::new(122);
pub const PROCESS_SORT_LEGUMES_FOR_WINTER: ProcessId = ProcessId::new(123);
pub const PROCESS_SORT_SMALL_LEGUME_PORTION: ProcessId = ProcessId::new(124);
pub const PROCESS_HAND_CRUSH_MINERAL_CHIPS: ProcessId = ProcessId::new(125);
pub const PROCESS_COOL_CAPTURED_EXHAUST: ProcessId = ProcessId::new(126);
pub const PROCESS_SORT_QUARRY_STONE: ProcessId = ProcessId::new(127);
pub const PROCESS_SORT_BERRIES: ProcessId = ProcessId::new(128);
pub const PROCESS_SORT_SMALL_BERRY_PORTION: ProcessId = ProcessId::new(129);
pub const PROCESS_TRIM_FUNGI: ProcessId = ProcessId::new(130);
pub const PROCESS_TRIM_SMALL_FUNGI_PORTION: ProcessId = ProcessId::new(131);
pub const PROCESS_COOK_TUBERS: ProcessId = ProcessId::new(132);
pub const PROCESS_COOK_FUNGI: ProcessId = ProcessId::new(133);
pub const PROCESS_SHAPE_TRAVEL_CROCK: ProcessId = ProcessId::new(134);
pub const PROCESS_SALVAGE_TRAVEL_CROCK: ProcessId = ProcessId::new(135);
pub const PROCESS_COOK_TRIMMED_FUNGI: ProcessId = ProcessId::new(136);
pub const PROCESS_HAND_SCAVENGE_COPPER_RESIDUE: ProcessId = ProcessId::new(137);
pub const PROCESS_SHAPE_RAIN_BASIN: ProcessId = ProcessId::new(138);
pub const PROCESS_SALVAGE_RAIN_BASIN: ProcessId = ProcessId::new(139);

mod chemical;
mod fabrication;
mod food;
mod ore;
mod powered;
mod storage;
mod thermal;

fn single_mass_flow_requirement(capability: CapabilityId) -> Vec<CapabilityRequirement> {
    vec![CapabilityRequirement::new(
        capability,
        CapabilityComparison::AtLeast,
        CapabilityValue::MassFlow(MassFlow::from_milligrams_per_second(1)),
    )]
}

fn mass_flow_resolver_requirements(
    flow_capability: CapabilityId,
    batch_capability: CapabilityId,
) -> Vec<CapabilityRequirement> {
    vec![
        CapabilityRequirement::new(
            flow_capability,
            CapabilityComparison::AtLeast,
            CapabilityValue::MassFlow(MassFlow::from_milligrams_per_second(1)),
        ),
        CapabilityRequirement::new(
            batch_capability,
            CapabilityComparison::AtLeast,
            CapabilityValue::Mass(Mass::from_milligrams(1)),
        ),
    ]
}

fn thermal_resolver_requirements(
    transfer_power_capability: CapabilityId,
) -> Vec<CapabilityRequirement> {
    // Generic provider discovery only requires the resolver-owned capability dimensions to be
    // productive. The thermal resolver owns actual target/input temperature, batch, power-duration,
    // finite-energy, and condition-adjusted admission for each concrete operation.
    vec![
        CapabilityRequirement::new(
            transfer_power_capability,
            CapabilityComparison::AtLeast,
            CapabilityValue::Power(Power::from_picowatts(1)),
        ),
        CapabilityRequirement::new(
            CAPABILITY_THERMAL_MAX_TEMPERATURE,
            CapabilityComparison::AtLeast,
            CapabilityValue::Temperature(Temperature::from_millikelvin(1)),
        ),
        CapabilityRequirement::new(
            CAPABILITY_THERMAL_BATCH,
            CapabilityComparison::AtLeast,
            CapabilityValue::Mass(Mass::from_milligrams(1)),
        ),
    ]
}

pub(crate) fn build_production_registry() -> ProductionRegistry {
    let mut registry = ProductionRegistry::new();
    for process in ore::definitions()
        .into_iter()
        .chain(thermal::definitions())
        .chain(chemical::definitions())
        .chain(food::definitions())
        .chain(storage::definitions())
        .chain(fabrication::definitions())
        .chain(powered::definitions())
    {
        registry.register_process(process);
    }
    registry
}
