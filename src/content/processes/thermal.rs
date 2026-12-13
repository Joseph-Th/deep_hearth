//! Heating, melting, and casting process definitions.

use crate::production::ProcessDefinition;

use super::super::capabilities::{
    CAPABILITY_COOKING_POWER, CAPABILITY_COOLING_POWER, CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
    CAPABILITY_HEATING_POWER, CAPABILITY_KILN_COOLING_POWER, CAPABILITY_KILN_HEATING_POWER,
    CAPABILITY_SEALED_EXHAUST_COOLING_POWER,
};

use super::{
    PROCESS_CAST_IRON_INGOT, PROCESS_CAST_LEAD_INGOT, PROCESS_CAST_PURE_COPPER,
    PROCESS_CAST_TIN_INGOT, PROCESS_CAST_ZINC_INGOT, PROCESS_COOK_FUNGI,
    PROCESS_COOK_TRIMMED_FUNGI, PROCESS_COOK_TUBERS, PROCESS_COOL_CAPTURED_EXHAUST,
    PROCESS_COOL_FIRED_CLAY_CROCK, PROCESS_COOL_FIRED_CLAY_INGOT_MOLD, PROCESS_COOL_IRON_BLOOM,
    PROCESS_FIRE_CLAY_CROCK, PROCESS_FIRE_CLAY_INGOT_MOLD, PROCESS_HEAT_MATERIAL_BATCH,
    PROCESS_MELT_FUELED_COPPER, PROCESS_MELT_PURE_COPPER, PROCESS_MELT_RECYCLED_IRON,
    PROCESS_MELT_RECYCLED_LEAD, PROCESS_MELT_RECYCLED_TIN, PROCESS_MELT_RECYCLED_ZINC,
    thermal_resolver_requirements,
};

pub(super) fn definitions() -> [ProcessDefinition; 21] {
    [
        ProcessDefinition::new(
            PROCESS_COOK_TUBERS,
            "cook wild tubers on covered stone",
            thermal_resolver_requirements(CAPABILITY_COOKING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOK_FUNGI,
            "cook woodland fungi on covered stone",
            thermal_resolver_requirements(CAPABILITY_COOKING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOK_TRIMMED_FUNGI,
            "cook trimmed woodland fungi on covered stone",
            thermal_resolver_requirements(CAPABILITY_COOKING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOL_CAPTURED_EXHAUST,
            "cool captured exhaust in sealed custody",
            thermal_resolver_requirements(CAPABILITY_SEALED_EXHAUST_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOL_IRON_BLOOM,
            "cool solid iron bloom against a finite heat sink",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOL_FIRED_CLAY_INGOT_MOLD,
            "cool fired ceramic casting mold against a finite heat sink",
            thermal_resolver_requirements(CAPABILITY_KILN_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_FIRE_CLAY_INGOT_MOLD,
            "fire shaped clay ingot mold in a fueled pit kiln",
            thermal_resolver_requirements(CAPABILITY_KILN_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_COOL_FIRED_CLAY_CROCK,
            "cool fired clay crock on stone heat bed",
            thermal_resolver_requirements(CAPABILITY_KILN_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_FIRE_CLAY_CROCK,
            "fire dry clay greenware in a fueled kiln",
            thermal_resolver_requirements(CAPABILITY_KILN_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_FUELED_COPPER,
            "melt recovered copper in a fueled crucible",
            thermal_resolver_requirements(CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_PURE_COPPER,
            "melt pure copper",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_HEAT_MATERIAL_BATCH,
            "sensible heat material batch",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_CAST_PURE_COPPER,
            "cast pure copper",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_RECYCLED_IRON,
            "remelt iron stock and reclaimed scrap",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_CAST_IRON_INGOT,
            "cast iron ingot from molten metal",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_RECYCLED_TIN,
            "remelt tin stock and reclaimed scrap",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_CAST_TIN_INGOT,
            "cast tin ingot from molten metal",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_RECYCLED_ZINC,
            "remelt zinc stock and reclaimed scrap",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_CAST_ZINC_INGOT,
            "cast zinc ingot from molten metal",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_CAST_LEAD_INGOT,
            "cast recovered molten lead into an ingot",
            thermal_resolver_requirements(CAPABILITY_COOLING_POWER),
        ),
        ProcessDefinition::new(
            PROCESS_MELT_RECYCLED_LEAD,
            "remelt lead ingots and reclaimed lead scrap",
            thermal_resolver_requirements(CAPABILITY_HEATING_POWER),
        ),
    ]
}
