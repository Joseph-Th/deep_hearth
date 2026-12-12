//! First ordinary copper foundry equipment built from the primitive workshop material vocabulary.

use crate::capability::CapabilityValue;
use crate::content::capabilities::{
    CAPABILITY_COOLING_POWER, CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER, CAPABILITY_HEATING_POWER,
    CAPABILITY_KILN_COOLING_POWER, CAPABILITY_KILN_HEATING_POWER, CAPABILITY_OXIDE_REDUCTION_FLOW,
    CAPABILITY_SEALED_EXHAUST_COOLING_POWER, CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
    CAPABILITY_THERMAL_BATCH, CAPABILITY_THERMAL_MAX_TEMPERATURE, CAPABILITY_TREADLE_DYNAMO_OUTPUT,
    CAPABILITY_TREADLE_POWER_OUTPUT,
};
use crate::content::crafted_parts::{
    CLAY_CERAMIC_CROCK_BODY_MASS, CLAY_CERAMIC_INGOT_MOLD_BODY_MASS,
    COPPER_ELECTRICAL_WINDING_MASS, TIMBER_FLYWHEEL_MASS,
};
use crate::content::materials::{
    FORM_BLOCK, FORM_BOARD, FORM_CHIP, FORM_ELECTRICAL_WINDING, FORM_FIRED_CROCK,
    FORM_FIRED_INGOT_MOLD, FORM_FLYWHEEL, FORM_HANDLE, FORM_INGOT, FORM_LUMP,
    FORM_PACKED_CLAY_BINDER, FORM_REINFORCEMENT, FORM_SCRAP, FORM_STONE_CROCK_BODY, MATERIAL_CLAY,
    MATERIAL_COPPER, MATERIAL_GRAPHITE, MATERIAL_STONE, MATERIAL_WOOD,
};
use crate::core::quantity::{Energy, Mass, Power, Temperature, Volume};
use crate::core::time::TickSpan;
use crate::equipment::{EquipmentDefinition, EquipmentMaintenanceProfile, EquipmentUpgradeProfile};
use crate::maintenance::Condition;
use crate::material::{CommodityKey, MaterialAssemblyProfile, MaterialInputSpec};
use crate::survival::SurvivalExertion;

use super::super::authoring::{
    EquipmentDefinitionAuthoringExt, assembled_definition_with_condition_curves,
    component_maintenance, power_condition_curve, profile, thresholds,
};
use super::super::{
    EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE, EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD,
    EQUIPMENT_CLAY_FACED_STONE_CASTING_BED, EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO,
    EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE, EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD,
    EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD, EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
    EQUIPMENT_FUELED_COPPER_CRUCIBLE, EQUIPMENT_GRAPHITE_ARC_FURNACE,
    EQUIPMENT_GRAPHITE_INGOT_MOLD, EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE,
    EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE, EQUIPMENT_STONE_INGOT_MOLD, EQUIPMENT_STONE_PIT_KILN,
    EQUIPMENT_TIMBER_TREADLE_DRIVE, EQUIPMENT_TIMBER_TREADLE_DYNAMO,
};

/// Primitive pit-kiln firing chamber. A fired-ceramic process must still bind
/// real wood-derived thermal energy from its separate fuel hearth; this equipment
/// only constrains batch size, reachable temperature and serviceable clay lining.
pub(super) fn stone_pit_kiln() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_STONE_PIT_KILN,
        "stone pit kiln with clay lining",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(3_000_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                Mass::from_milligrams(500_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(800_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_KILN_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(12_000_000_000)),
            ),
            (
                CAPABILITY_KILN_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(50_000_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_150_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(Mass::from_milligrams(2_400_000)),
            ),
        ]),
        thresholds(),
        vec![
            power_condition_curve(
                CAPABILITY_KILN_HEATING_POWER,
                500_000,
                Power::from_microwatts(6_000_000_000),
            ),
            power_condition_curve(
                CAPABILITY_KILN_COOLING_POWER,
                500_000,
                Power::from_microwatts(25_000_000_000),
            ),
        ],
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER))
}

const COPPER_ELECTRICAL_COMPONENT_MASS: Mass = Mass::from_milligrams(40_000);
const FIRST_FOUNDRY_BATCH: Mass = Mass::from_milligrams(20_000);
const SETTLEMENT_FOUNDRY_BATCH: Mass = Mass::from_milligrams(80_000);
const CASTING_BED_CLAY_BINDER_MASS: Mass = Mass::from_milligrams(2_000_000);

/// Small insulated natural-draft chamber for remelting already recovered pure copper.
/// Its distinct capability and temperature limit do not make the lower-temperature
/// pottery kiln or an electric furnace eligible for wood-fueled metal melting.
/// Heat comes from a separate finite combustion store, not from the equipment.
pub(super) fn fueled_copper_crucible() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_FUELED_COPPER_CRUCIBLE,
        "drafted ceramic copper crucible furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                CLAY_CERAMIC_CROCK_BODY_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                Mass::from_milligrams(500_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(100_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(FIRST_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
            500_000,
            Power::from_microwatts(50_000_000),
        )],
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER))
}

/// An insulated twin-chamber expansion of the first wood-fired furnace.
/// A second refractory chamber shares the original base and serviceable liner.
/// Together they permit the existing 80 g
/// settlement vessel to be filled in one job. Transfer power grows more slowly
/// than capacity; the separately fueled hearth still pays the exact melt energy.
pub(super) fn expanded_fueled_copper_crucible() -> EquipmentDefinition {
    let crock = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    let binder = CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER);
    assembled_definition_with_condition_curves(
        EQUIPMENT_EXPANDED_FUELED_COPPER_CRUCIBLE,
        "expanded drafted ceramic copper crucible furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(crock, Mass::from_milligrams(3_200_000)),
            MaterialInputSpec::pure(stone, Mass::from_milligrams(800_000)),
            MaterialInputSpec::pure(binder, Mass::from_milligrams(500_000)),
        ]),
        profile([
            (
                CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(250_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_FUELED_CRUCIBLE_HEATING_POWER,
            500_000,
            Power::from_microwatts(125_000_000),
        )],
    )
    .with_assembly_component_maintenance(binder)
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_FUELED_COPPER_CRUCIBLE,
        MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            crock,
            CLAY_CERAMIC_CROCK_BODY_MASS,
        )]),
    ))
}

fn casting_bed_binder_maintenance() -> EquipmentMaintenanceProfile {
    EquipmentMaintenanceProfile::new_component_replacement(
        CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
        CASTING_BED_CLAY_BINDER_MASS,
        CommodityKey::new(MATERIAL_CLAY, FORM_SCRAP),
        Condition::PRISTINE,
        TickSpan::new(100),
        SurvivalExertion::new(
            Energy::from_nanojoules(1_000_000_000_000),
            Volume::from_microliters(250),
        ),
    )
}

/// A timber treadle and flywheel driving a copper-wound low-voltage dynamo.
///
/// This is an explicit additive conversion of the ordinary mechanical treadle rather than a
/// second nearly identical frame. The converted machine retains its mechanical output and gains a
/// dedicated electrical provider, so earlier infrastructure remains useful while copper winding
/// still creates a real material investment before electrical thermal work becomes possible.
pub(super) fn timber_treadle_dynamo() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_TIMBER_TREADLE_DYNAMO,
        "copper-wound treadle dynamo",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                TIMBER_FLYWHEEL_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_ELECTRICAL_COMPONENT_MASS,
            ),
        ]),
        profile([
            (
                CAPABILITY_TREADLE_POWER_OUTPUT,
                CapabilityValue::Power(Power::from_microwatts(100_000_000)),
            ),
            (
                CAPABILITY_TREADLE_DYNAMO_OUTPUT,
                CapabilityValue::Power(Power::from_microwatts(100_000_000)),
            ),
        ]),
        thresholds(),
        vec![
            power_condition_curve(
                CAPABILITY_TREADLE_POWER_OUTPUT,
                500_000,
                Power::from_microwatts(50_000_000),
            ),
            power_condition_curve(
                CAPABILITY_TREADLE_DYNAMO_OUTPUT,
                500_000,
                Power::from_microwatts(50_000_000),
            ),
        ],
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE))
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_TIMBER_TREADLE_DRIVE,
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_ELECTRICAL_COMPONENT_MASS,
            ),
        ]),
    ))
}

/// Geared treadle generator wound with purpose-made conductor stock.
///
/// This additive conversion makes repeated electrical charging a copper-backed investment. It
/// raises useful mechanical transfer and electrical output to the authored human-power ceiling
/// instead of inventing free power.
pub(super) fn double_wound_treadle_dynamo() -> EquipmentDefinition {
    let winding_mass = Mass::from_milligrams(
        COPPER_ELECTRICAL_WINDING_MASS
            .milligrams()
            .checked_mul(2)
            .unwrap_or_else(|| panic!("double-wound dynamo copper mass overflows")),
    );
    assembled_definition_with_condition_curves(
        EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO,
        "geared double-wound treadle dynamo",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                TIMBER_FLYWHEEL_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(2_400_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_ELECTRICAL_COMPONENT_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                winding_mass,
            ),
        ]),
        profile([
            (
                CAPABILITY_TREADLE_POWER_OUTPUT,
                CapabilityValue::Power(Power::from_microwatts(150_000_000)),
            ),
            (
                CAPABILITY_TREADLE_DYNAMO_OUTPUT,
                CapabilityValue::Power(Power::from_microwatts(150_000_000)),
            ),
        ]),
        thresholds(),
        vec![
            power_condition_curve(
                CAPABILITY_TREADLE_POWER_OUTPUT,
                500_000,
                Power::from_microwatts(75_000_000),
            ),
            power_condition_curve(
                CAPABILITY_TREADLE_DYNAMO_OUTPUT,
                500_000,
                Power::from_microwatts(75_000_000),
            ),
        ],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
        Mass::from_milligrams(200_000),
    ))
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_TIMBER_TREADLE_DYNAMO,
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                winding_mass,
            ),
        ]),
    ))
}

/// Small stone crucible furnace heated by an electrical arc between replaceable copper electrodes.
///
/// Its deliberately small batch and primitive electrical transfer open casting while preserving
/// the industrial power and throughput frontier.
pub(super) fn stone_arc_crucible_furnace() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE,
        "stone arc crucible furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(2_400_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_ELECTRICAL_COMPONENT_MASS,
            ),
        ]),
        profile([
            (
                CAPABILITY_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(150_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(FIRST_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_HEATING_POWER,
            500_000,
            Power::from_microwatts(75_000_000),
        )],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        COPPER_ELECTRICAL_COMPONENT_MASS,
    ))
}

/// Four small stone crucibles in one copper-electrode bench frame.
///
/// Parallel pots deliberately scale batch handling before industrial infrastructure exists. The
/// design consumes four times the material per admitted melt but only doubles transfer power, so it
/// reduces repeated starts and buffer handling without erasing finite-energy pacing.
pub(super) fn four_pot_arc_crucible_furnace() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
        "four-pot arc crucible furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(9_600_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(2_400_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_ELECTRICAL_COMPONENT_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(120_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
                CapabilityValue::MassFlow(
                    crate::core::quantity::MassFlow::from_milligrams_per_second(15_000),
                ),
            ),
            (
                CAPABILITY_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(300_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_HEATING_POWER,
            500_000,
            Power::from_microwatts(150_000_000),
        )],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        COPPER_ELECTRICAL_COMPONENT_MASS,
    ))
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE,
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(7_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(120_000),
            ),
        ]),
    ))
}

/// Closed, material-backed reaction chamber, not an open crucible.
pub(super) fn sealed_oxide_reduction_furnace() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE,
        "sealed oxide reduction furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                Mass::from_milligrams(6_400_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(4_800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(3_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(160_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(216_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_OXIDE_REDUCTION_FLOW,
                CapabilityValue::MassFlow(
                    crate::core::quantity::MassFlow::from_milligrams_per_second(8_000),
                ),
            ),
            (
                CAPABILITY_SEALED_EXHAUST_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(250_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_400_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(Mass::from_milligrams(120_000)),
            ),
        ]),
        thresholds(),
        vec![],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        Mass::from_milligrams(160_000),
    ))
}

/// Insulated, graphite-refractory electric chamber for small high-temperature
/// melts. The ceramic is the outer shell, not the iron-contact surface.
/// The authored temperature envelope abstracts protected liner operation;
/// atmospheric chemistry and liner contamination are not simulated here.
pub(super) fn graphite_arc_furnace() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_GRAPHITE_ARC_FURNACE,
        "graphite refractory arc furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
                Mass::from_milligrams(800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                Mass::from_milligrams(3_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(4_800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(160_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(216_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(300_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_950_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_HEATING_POWER,
            500_000,
            Power::from_microwatts(150_000_000),
        )],
    )
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT))
}

/// A separate graphite casting cavity and supporting stone bed. Replacing
/// the lining returns its exact mass as graphite chips, not invented iron.
pub(super) fn graphite_ingot_mold() -> EquipmentDefinition {
    let liner = Mass::from_milligrams(400_000);
    assembled_definition_with_condition_curves(
        EQUIPMENT_GRAPHITE_INGOT_MOLD,
        "graphite refractory ingot mold",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK), liner),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(2_400_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(300_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_950_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(150_000_000),
        )],
    )
    .with_maintenance_profile(EquipmentMaintenanceProfile::new_component_replacement(
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
        liner,
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP),
        Condition::PRISTINE,
        TickSpan::new(20),
        SurvivalExertion::new(
            Energy::from_nanojoules(1_000_000_000_000),
            Volume::from_microliters(250),
        ),
    ))
}

/// A staged, installed fourfold refractory chamber. The larger batch remains
/// subject to the actual electrical reservoir, temperature and power budgets.
pub(super) fn banked_graphite_arc_furnace() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE,
        "banked graphite refractory arc furnace",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
                Mass::from_milligrams(3_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                Mass::from_milligrams(12_800_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(19_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(640_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(864_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_HEATING_POWER,
                CapabilityValue::Power(Power::from_microwatts(1_200_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_950_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(Mass::from_milligrams(320_000)),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_HEATING_POWER,
            500_000,
            Power::from_microwatts(600_000_000),
        )],
    )
    .with_required_structural_support()
    .with_assembly_component_maintenance(CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT))
}

/// Larger graphite cavities and backing, with a replaceable complete liner.
pub(super) fn banked_graphite_ingot_mold() -> EquipmentDefinition {
    let liner = Mass::from_milligrams(1_600_000);
    assembled_definition_with_condition_curves(
        EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD,
        "banked graphite refractory ingot mold",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK), liner),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(9_600_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(1_200_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_950_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(Mass::from_milligrams(320_000)),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(600_000_000),
        )],
    )
    .with_required_structural_support()
    .with_maintenance_profile(EquipmentMaintenanceProfile::new_component_replacement(
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
        liner,
        CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP),
        Condition::PRISTINE,
        TickSpan::new(80),
        SurvivalExertion::new(
            Energy::from_nanojoules(1_000_000_000_000),
            Volume::from_microliters(250),
        ),
    ))
}

/// Light refractory ceramic casting cavity, reusable and serviceable.
///
/// Unlike a shaped but unfired body, this actually has to pass through a
/// fueled kiln and a finite-sink cooldown before assembling the mold.
/// It handles a first-foundry 20 g pour faster than a hand-carved stone mold,
/// at the expense of clay firing time, fuel, and thermal infrastructure.
pub(super) fn fired_ceramic_ingot_mold() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD,
        "refractory ceramic ingot mold",
        MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_INGOT_MOLD),
            CLAY_CERAMIC_INGOT_MOLD_BODY_MASS,
        )]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(300_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(FIRST_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(150_000_000),
        )],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_INGOT_MOLD),
        CLAY_CERAMIC_INGOT_MOLD_BODY_MASS,
    ))
}

/// Carved stone mold sized to the same first-foundry batch as the arc crucible.
pub(super) fn stone_ingot_mold() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_STONE_INGOT_MOLD,
        "carved stone ingot mold",
        MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
            Mass::from_milligrams(2_400_000),
        )]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(200_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(FIRST_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(100_000_000),
        )],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
        Mass::from_milligrams(2_400_000),
    ))
}

/// Timber-framed stone casting bed faced with compacted local clay binder.
///
/// This is a low-copper settlement alternative to the clamped four-cavity stone mold. Its cobbled
/// stone bed and replaceable clay facing accept the same settlement batch without consuming cast
/// copper, but heat leaves the metal more slowly. Periodic service replaces the binder and returns
/// spent clay instead of deleting the mold medium, so repeated casting creates a reclaimable upkeep
/// stream rather than a free throughput upgrade.
pub(super) fn clay_faced_stone_casting_bed() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_CLAY_FACED_STONE_CASTING_BED,
        "clay-faced stone casting bed",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(6_000_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                CASTING_BED_CLAY_BINDER_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(250_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(125_000_000),
        )],
    )
    .with_maintenance_profile(casting_bed_binder_maintenance())
}

/// Four clamped stone cavities that accept one settlement-scale copper casting batch.
///
/// The copper clamps are standardized cast stock rather than ordinary hammered reinforcement.
/// Expanding casting capacity therefore requires output from the first foundry instead of another
/// cold-worked reinforcement sink.
pub(super) fn four_cavity_stone_ingot_mold() -> EquipmentDefinition {
    assembled_definition_with_condition_curves(
        EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD,
        "four-cavity stone ingot mold",
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                Mass::from_milligrams(2_400_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(7_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_INGOT),
                Mass::from_milligrams(80_000),
            ),
        ]),
        profile([
            (
                CAPABILITY_COOLING_POWER,
                CapabilityValue::Power(Power::from_microwatts(400_000_000)),
            ),
            (
                CAPABILITY_THERMAL_MAX_TEMPERATURE,
                CapabilityValue::Temperature(Temperature::from_millikelvin(1_450_000)),
            ),
            (
                CAPABILITY_THERMAL_BATCH,
                CapabilityValue::Mass(SETTLEMENT_FOUNDRY_BATCH),
            ),
        ]),
        thresholds(),
        vec![power_condition_curve(
            CAPABILITY_COOLING_POWER,
            500_000,
            Power::from_microwatts(200_000_000),
        )],
    )
    .with_maintenance_profile(component_maintenance(
        CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
        Mass::from_milligrams(2_400_000),
    ))
    .with_upgrade_profile(EquipmentUpgradeProfile::new(
        EQUIPMENT_STONE_INGOT_MOLD,
        MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(7_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_INGOT),
                Mass::from_milligrams(80_000),
            ),
        ]),
    ))
}
