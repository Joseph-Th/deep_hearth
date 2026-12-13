//! Built-in physical capability definitions used by canonical workshop equipment.

use crate::capability::{
    CapabilityDefinition, CapabilityId, CapabilityImprovement, CapabilityRegistry,
    CapabilityValueKind,
};

pub(crate) const CAPABILITY_CRUSHER_FLOW: CapabilityId = CapabilityId::new(1);
pub(crate) const CAPABILITY_CRUSHER_BATCH: CapabilityId = CapabilityId::new(2);
pub(crate) const CAPABILITY_HEATING_POWER: CapabilityId = CapabilityId::new(3);
pub(crate) const CAPABILITY_COOLING_POWER: CapabilityId = CapabilityId::new(4);
pub(crate) const CAPABILITY_THERMAL_MAX_TEMPERATURE: CapabilityId = CapabilityId::new(5);
pub(crate) const CAPABILITY_THERMAL_BATCH: CapabilityId = CapabilityId::new(6);
pub(crate) const CAPABILITY_SCREEN_FLOW: CapabilityId = CapabilityId::new(7);
pub(crate) const CAPABILITY_SCREEN_BATCH: CapabilityId = CapabilityId::new(8);
pub(crate) const CAPABILITY_GRINDER_FLOW: CapabilityId = CapabilityId::new(9);
pub(crate) const CAPABILITY_GRINDER_BATCH: CapabilityId = CapabilityId::new(10);
pub(crate) const CAPABILITY_MINING_FLOW: CapabilityId = CapabilityId::new(11);
pub(crate) const CAPABILITY_MINING_MAX_BATCH: CapabilityId = CapabilityId::new(12);
pub(crate) const CAPABILITY_MINING_MAX_HARDNESS: CapabilityId = CapabilityId::new(13);
pub(crate) const CAPABILITY_MANUAL_POWER_OUTPUT: CapabilityId = CapabilityId::new(14);
pub(crate) const CAPABILITY_SEPARATOR_FLOW: CapabilityId = CapabilityId::new(15);
pub(crate) const CAPABILITY_SEPARATOR_BATCH: CapabilityId = CapabilityId::new(16);
pub(crate) const CAPABILITY_TREADLE_POWER_OUTPUT: CapabilityId = CapabilityId::new(17);
pub(crate) const CAPABILITY_WOODWORKING_FLOW: CapabilityId = CapabilityId::new(18);
pub(crate) const CAPABILITY_SAWING_FLOW: CapabilityId = CapabilityId::new(19);
pub(crate) const CAPABILITY_WALKING_WHEEL_POWER_OUTPUT: CapabilityId = CapabilityId::new(20);
pub(crate) const CAPABILITY_COPPER_HAMMERING_FLOW: CapabilityId = CapabilityId::new(21);
pub(crate) const CAPABILITY_POWERED_SAWING_FLOW: CapabilityId = CapabilityId::new(22);
pub(crate) const CAPABILITY_POWERED_COPPER_HAMMERING_FLOW: CapabilityId = CapabilityId::new(23);
pub(crate) const CAPABILITY_COBBING_FLOW: CapabilityId = CapabilityId::new(24);
pub(crate) const CAPABILITY_ORE_PICKING_FLOW: CapabilityId = CapabilityId::new(25);
pub(crate) const CAPABILITY_COPPER_PIERCING_FLOW: CapabilityId = CapabilityId::new(26);
pub(crate) const CAPABILITY_POWERED_COPPER_PIERCING_FLOW: CapabilityId = CapabilityId::new(27);
pub(crate) const CAPABILITY_WOOD_TURNING_FLOW: CapabilityId = CapabilityId::new(28);
pub(crate) const CAPABILITY_POWERED_WOOD_TURNING_FLOW: CapabilityId = CapabilityId::new(29);
pub(crate) const CAPABILITY_STONE_GRINDING_FLOW: CapabilityId = CapabilityId::new(30);
pub(crate) const CAPABILITY_POWERED_STONE_GRINDING_FLOW: CapabilityId = CapabilityId::new(31);
pub(crate) const CAPABILITY_TREADLE_DYNAMO_OUTPUT: CapabilityId = CapabilityId::new(32);
pub(crate) const CAPABILITY_COPPER_WIRE_DRAWING_FLOW: CapabilityId = CapabilityId::new(33);
pub(crate) const CAPABILITY_POWERED_COPPER_WIRE_DRAWING_FLOW: CapabilityId = CapabilityId::new(34);
pub(crate) const CAPABILITY_EARTHWORK_FLOW: CapabilityId = CapabilityId::new(35);
pub(crate) const CAPABILITY_EARTHWORK_MAX_BATCH: CapabilityId = CapabilityId::new(36);
pub(crate) const CAPABILITY_EARTHWORK_MAX_HARDNESS: CapabilityId = CapabilityId::new(37);
pub(crate) const CAPABILITY_MORTAR_GRINDING_FLOW: CapabilityId = CapabilityId::new(38);
pub(crate) const CAPABILITY_METAL_ABRASIVE_FINISHING_FLOW: CapabilityId = CapabilityId::new(39);
pub(crate) const CAPABILITY_SULFIDE_PRECIPITATION_FLOW: CapabilityId = CapabilityId::new(40);
pub(crate) const CAPABILITY_MAGNETIC_SEPARATOR_FLOW: CapabilityId = CapabilityId::new(41);
pub(crate) const CAPABILITY_MAGNETIC_SEPARATOR_BATCH: CapabilityId = CapabilityId::new(42);
pub(crate) const CAPABILITY_STONE_CHISELING_FLOW: CapabilityId = CapabilityId::new(43);
pub(crate) const CAPABILITY_KILN_HEATING_POWER: CapabilityId = CapabilityId::new(44);
pub(crate) const CAPABILITY_KILN_COOLING_POWER: CapabilityId = CapabilityId::new(45);
pub(crate) const CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER: CapabilityId = CapabilityId::new(46);
pub(crate) const CAPABILITY_OXIDE_REDUCTION_FLOW: CapabilityId = CapabilityId::new(47);
pub(crate) const CAPABILITY_SEALED_EXHAUST_COOLING_POWER: CapabilityId = CapabilityId::new(48);
pub(crate) const CAPABILITY_COOKING_POWER: CapabilityId = CapabilityId::new(49);

fn higher_is_better(
    id: CapabilityId,
    name: &'static str,
    kind: CapabilityValueKind,
) -> CapabilityDefinition {
    CapabilityDefinition::new_with_improvement(id, name, kind, CapabilityImprovement::Higher)
}

pub(crate) fn build_capability_registry() -> CapabilityRegistry {
    let mut registry = CapabilityRegistry::new();
    for definition in [
        higher_is_better(
            CAPABILITY_CRUSHER_FLOW,
            "crusher material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_CRUSHER_BATCH,
            "crusher maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_HEATING_POWER,
            "furnace heating power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_COOLING_POWER,
            "casting cooling power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_THERMAL_MAX_TEMPERATURE,
            "thermal equipment maximum temperature",
            CapabilityValueKind::Temperature,
        ),
        higher_is_better(
            CAPABILITY_THERMAL_BATCH,
            "thermal equipment maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_SCREEN_FLOW,
            "screen material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_SCREEN_BATCH,
            "screen maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_GRINDER_FLOW,
            "grinder material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_GRINDER_BATCH,
            "grinder maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_MINING_FLOW,
            "mining material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_MINING_MAX_BATCH,
            "mining maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_MINING_MAX_HARDNESS,
            "mining maximum material hardness",
            CapabilityValueKind::Pressure,
        ),
        higher_is_better(
            CAPABILITY_MANUAL_POWER_OUTPUT,
            "direct manual mechanical power output",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_SEPARATOR_FLOW,
            "separator material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_SEPARATOR_BATCH,
            "separator maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_TREADLE_POWER_OUTPUT,
            "foot treadle mechanical power output",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_WOODWORKING_FLOW,
            "hand-tool timber shaping throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_SAWING_FLOW,
            "frame-saw timber ripping throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_WALKING_WHEEL_POWER_OUTPUT,
            "walking-wheel mechanical power output",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_COPPER_HAMMERING_FLOW,
            "human-powered copper hammering throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_SAWING_FLOW,
            "mechanically powered timber sawing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_COPPER_HAMMERING_FLOW,
            "mechanically powered copper hammering throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_COBBING_FLOW,
            "manual ore cobbing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_ORE_PICKING_FLOW,
            "manual visible-ore picking throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_COPPER_PIERCING_FLOW,
            "manual copper-sheet piercing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_COPPER_PIERCING_FLOW,
            "mechanically powered copper-sheet piercing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_WOOD_TURNING_FLOW,
            "treadle wood-turning throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_WOOD_TURNING_FLOW,
            "mechanically powered wood-turning throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_STONE_GRINDING_FLOW,
            "treadle abrasive stone-dressing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_STONE_GRINDING_FLOW,
            "mechanically powered abrasive stone-dressing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_TREADLE_DYNAMO_OUTPUT,
            "treadle dynamo electrical power output",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_COPPER_WIRE_DRAWING_FLOW,
            "manual copper wire-drawing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_POWERED_COPPER_WIRE_DRAWING_FLOW,
            "mechanically powered copper wire-drawing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_EARTHWORK_FLOW,
            "earthwork material throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_EARTHWORK_MAX_BATCH,
            "earthwork maximum batch mass",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_EARTHWORK_MAX_HARDNESS,
            "earthwork maximum excavation hardness",
            CapabilityValueKind::Pressure,
        ),
        higher_is_better(
            CAPABILITY_MORTAR_GRINDING_FLOW,
            "manual mortar grinding throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_METAL_ABRASIVE_FINISHING_FLOW,
            "abrasive metal toolhead finishing throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_OXIDE_REDUCTION_FLOW,
            "sealed oxide reduction charge throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_COOKING_POWER,
            "covered food heating power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_SEALED_EXHAUST_COOLING_POWER,
            "sealed exhaust heat transfer power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
            "heated sulfide reaction charge throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_MAGNETIC_SEPARATOR_FLOW,
            "electromagnetic mineral separation throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_MAGNETIC_SEPARATOR_BATCH,
            "electromagnetic mineral separator batch capacity",
            CapabilityValueKind::Mass,
        ),
        higher_is_better(
            CAPABILITY_STONE_CHISELING_FLOW,
            "hand chisel precision stone shaping throughput",
            CapabilityValueKind::MassFlow,
        ),
        higher_is_better(
            CAPABILITY_KILN_HEATING_POWER,
            "wood-fueled kiln heat transfer power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_KILN_COOLING_POWER,
            "pit-kiln annealing/cooling heat transfer power",
            CapabilityValueKind::Power,
        ),
        higher_is_better(
            CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
            "drafted crucible heat transfer power",
            CapabilityValueKind::Power,
        ),
    ] {
        registry.register_capability(definition);
    }
    registry
}
