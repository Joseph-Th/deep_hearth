//! Built-in workshop equipment definitions.

use crate::equipment::{EquipmentDefinitionId, EquipmentRegistry};

mod authoring;
mod industrial;
mod primitive;

pub const EQUIPMENT_JAW_CRUSHER: EquipmentDefinitionId = EquipmentDefinitionId::new(1);
pub const EQUIPMENT_ELECTRIC_FURNACE: EquipmentDefinitionId = EquipmentDefinitionId::new(2);
pub const EQUIPMENT_CASTING_MOLD: EquipmentDefinitionId = EquipmentDefinitionId::new(3);
pub const EQUIPMENT_DRY_SCREEN: EquipmentDefinitionId = EquipmentDefinitionId::new(4);
pub const EQUIPMENT_GRINDING_MILL: EquipmentDefinitionId = EquipmentDefinitionId::new(5);
pub const EQUIPMENT_STONE_PICK: EquipmentDefinitionId = EquipmentDefinitionId::new(6);
pub const EQUIPMENT_STONE_HAND_CRANK: EquipmentDefinitionId = EquipmentDefinitionId::new(7);
pub const EQUIPMENT_COPPER_REINFORCED_PICK: EquipmentDefinitionId = EquipmentDefinitionId::new(8);
pub const EQUIPMENT_COPPER_REINFORCED_HAND_CRANK: EquipmentDefinitionId =
    EquipmentDefinitionId::new(9);
pub const EQUIPMENT_STONE_CRUSHER: EquipmentDefinitionId = EquipmentDefinitionId::new(10);
pub const EQUIPMENT_STONE_SEPARATOR: EquipmentDefinitionId = EquipmentDefinitionId::new(11);
pub const EQUIPMENT_GRAVITY_SEPARATOR: EquipmentDefinitionId = EquipmentDefinitionId::new(12);
pub const EQUIPMENT_COPPER_REINFORCED_STONE_CRUSHER: EquipmentDefinitionId =
    EquipmentDefinitionId::new(13);
pub const EQUIPMENT_COPPER_REINFORCED_STONE_SEPARATOR: EquipmentDefinitionId =
    EquipmentDefinitionId::new(14);
pub const EQUIPMENT_STONE_QUARRY_PICK: EquipmentDefinitionId = EquipmentDefinitionId::new(15);
pub const EQUIPMENT_COPPER_REINFORCED_STONE_QUARRY_PICK: EquipmentDefinitionId =
    EquipmentDefinitionId::new(16);
pub const EQUIPMENT_TIMBER_TREADLE_DRIVE: EquipmentDefinitionId = EquipmentDefinitionId::new(17);
pub const EQUIPMENT_STONE_ROTARY_QUERN: EquipmentDefinitionId = EquipmentDefinitionId::new(18);
pub const EQUIPMENT_COPPER_REINFORCED_STONE_ROTARY_QUERN: EquipmentDefinitionId =
    EquipmentDefinitionId::new(19);
pub const EQUIPMENT_COPPER_PLATE_SIZING_SCREEN: EquipmentDefinitionId =
    EquipmentDefinitionId::new(20);
pub const EQUIPMENT_STONE_GEOLOGICAL_HAMMER: EquipmentDefinitionId = EquipmentDefinitionId::new(21);
pub const EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER: EquipmentDefinitionId =
    EquipmentDefinitionId::new(22);
pub const EQUIPMENT_STONE_WOODWORKING_ADZE: EquipmentDefinitionId = EquipmentDefinitionId::new(23);
pub const EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(24);
pub const EQUIPMENT_TIMBER_FRAME_SAW_BENCH: EquipmentDefinitionId = EquipmentDefinitionId::new(25);
pub const EQUIPMENT_TIMBER_RIDDLE_SIZING_SCREEN: EquipmentDefinitionId =
    EquipmentDefinitionId::new(26);
pub const EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL: EquipmentDefinitionId =
    EquipmentDefinitionId::new(27);
pub const EQUIPMENT_TIMBER_ORE_DRESSING_TABLE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(28);
pub const EQUIPMENT_TIMBER_WALKING_WHEEL_DRIVE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(29);
pub const EQUIPMENT_TIMBER_TREADLE_HAMMER: EquipmentDefinitionId = EquipmentDefinitionId::new(30);
pub const EQUIPMENT_TIMBER_SASH_SAWMILL: EquipmentDefinitionId = EquipmentDefinitionId::new(31);
pub const EQUIPMENT_TIMBER_HELVE_HAMMER: EquipmentDefinitionId = EquipmentDefinitionId::new(32);
pub const EQUIPMENT_STONE_COBBING_HAMMER: EquipmentDefinitionId = EquipmentDefinitionId::new(33);
pub const EQUIPMENT_TIMBER_DRESSING_BENCH: EquipmentDefinitionId = EquipmentDefinitionId::new(34);
pub const EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL: EquipmentDefinitionId =
    EquipmentDefinitionId::new(35);
pub const EQUIPMENT_TIMBER_SPINDLE_DRILL: EquipmentDefinitionId = EquipmentDefinitionId::new(36);
pub const EQUIPMENT_TIMBER_SPRING_POLE_LATHE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(37);
pub const EQUIPMENT_TIMBER_FLYWHEEL_LATHE: EquipmentDefinitionId = EquipmentDefinitionId::new(38);
pub const EQUIPMENT_TIMBER_TREADLE_GRINDSTONE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(39);
pub const EQUIPMENT_TIMBER_FLYWHEEL_GRINDING_BENCH: EquipmentDefinitionId =
    EquipmentDefinitionId::new(40);
pub const EQUIPMENT_TIMBER_TREADLE_DYNAMO: EquipmentDefinitionId = EquipmentDefinitionId::new(41);
pub const EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(42);
pub const EQUIPMENT_STONE_INGOT_MOLD: EquipmentDefinitionId = EquipmentDefinitionId::new(43);
pub const EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME: EquipmentDefinitionId =
    EquipmentDefinitionId::new(44);
pub const EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO: EquipmentDefinitionId =
    EquipmentDefinitionId::new(45);
pub const EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(46);
pub const EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD: EquipmentDefinitionId =
    EquipmentDefinitionId::new(47);
pub const EQUIPMENT_TIMBER_WIRE_DRAWBENCH: EquipmentDefinitionId = EquipmentDefinitionId::new(48);
pub const EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL: EquipmentDefinitionId =
    EquipmentDefinitionId::new(49);
pub const EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH: EquipmentDefinitionId = EquipmentDefinitionId::new(50);
pub const EQUIPMENT_CLAY_FACED_STONE_CASTING_BED: EquipmentDefinitionId =
    EquipmentDefinitionId::new(51);
pub const EQUIPMENT_STONE_DIGGING_SHOVEL: EquipmentDefinitionId = EquipmentDefinitionId::new(52);
pub const EQUIPMENT_STONE_MORTAR_AND_PESTLE: EquipmentDefinitionId = EquipmentDefinitionId::new(53);
pub const EQUIPMENT_IRON_PICK: EquipmentDefinitionId = EquipmentDefinitionId::new(54);
pub const EQUIPMENT_COPPER_WOUND_MAGNETIC_SEPARATOR: EquipmentDefinitionId =
    EquipmentDefinitionId::new(55);
/// First material-backed combat tools, assembled through normal equipment custody.
pub const EQUIPMENT_WOODEN_CLUB: EquipmentDefinitionId = EquipmentDefinitionId::new(56);
pub const EQUIPMENT_STONE_SPEAR: EquipmentDefinitionId = EquipmentDefinitionId::new(57);
pub const EQUIPMENT_FLINT_WOODWORKING_KNIFE: EquipmentDefinitionId = EquipmentDefinitionId::new(58);
pub const EQUIPMENT_COPPER_HAND_SAW: EquipmentDefinitionId = EquipmentDefinitionId::new(59);
pub const EQUIPMENT_COPPER_STONE_CHISEL: EquipmentDefinitionId = EquipmentDefinitionId::new(60);
pub const EQUIPMENT_STONE_PIT_KILN: EquipmentDefinitionId = EquipmentDefinitionId::new(61);
pub const EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD: EquipmentDefinitionId =
    EquipmentDefinitionId::new(62);
pub const EQUIPMENT_FUELED_COPPER_CRUCIBLE: EquipmentDefinitionId = EquipmentDefinitionId::new(63);
pub const EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(64);
pub const EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(65);

pub const EQUIPMENT_GRAPHITE_ARC_FURNACE: EquipmentDefinitionId = EquipmentDefinitionId::new(66);
pub const EQUIPMENT_GRAPHITE_INGOT_MOLD: EquipmentDefinitionId = EquipmentDefinitionId::new(67);

pub const EQUIPMENT_TIMBER_SLEEP_PLATFORM: EquipmentDefinitionId = EquipmentDefinitionId::new(68);
pub const EQUIPMENT_BEDDED_SLEEP_PLATFORM: EquipmentDefinitionId = EquipmentDefinitionId::new(69);
pub const EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE: EquipmentDefinitionId =
    EquipmentDefinitionId::new(70);
pub const EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD: EquipmentDefinitionId =
    EquipmentDefinitionId::new(71);

pub const EQUIPMENT_COPPER_LIFT_PUMP: EquipmentDefinitionId = EquipmentDefinitionId::new(72);
pub const EQUIPMENT_SHAFT_DYNAMO: EquipmentDefinitionId = EquipmentDefinitionId::new(73);
pub const EQUIPMENT_SHAFT_MOTOR: EquipmentDefinitionId = EquipmentDefinitionId::new(74);
pub const EQUIPMENT_STONE_COOKING_SLAB: EquipmentDefinitionId = EquipmentDefinitionId::new(75);
pub const EQUIPMENT_TIMBER_WIND_DRIVE: EquipmentDefinitionId = EquipmentDefinitionId::new(76);

pub(crate) fn build_equipment_registry() -> EquipmentRegistry {
    EquipmentRegistry::new(
        industrial::definitions()
            .into_iter()
            .chain(primitive::definitions()),
    )
}

#[cfg(test)]
#[path = "equipment_tests.rs"]
mod tests;
