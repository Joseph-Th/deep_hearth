//! Exact built-in process-topology coverage for resolver families, providers, and energy roles.

use std::collections::BTreeSet;

use crate::content::{
    ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_BULK_STONE_COOLING_BANK,
    ENERGY_COPPER_BANDED_STONE_THERMAL_SINK, ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER,
    ENERGY_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER,
    ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_ELECTRICAL_BUFFER,
    ENERGY_MECHANICAL_LARGE_DRIVE, ENERGY_MECHANICAL_SMALL_DRIVE,
    ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_STONE_CERAMIC_COOLING_BED,
    ENERGY_STONE_THERMAL_SINK, ENERGY_THERMAL_SINK, EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE,
    EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD, EQUIPMENT_CASTING_MOLD,
    EQUIPMENT_CLAY_FACED_STONE_CASTING_BED, EQUIPMENT_COPPER_HAND_SAW,
    EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE, EQUIPMENT_COPPER_STONE_CHISEL,
    EQUIPMENT_ELECTRIC_FURNACE, EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD,
    EQUIPMENT_FLINT_WOODWORKING_KNIFE, EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH,
    EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD, EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
    EQUIPMENT_GRAPHITE_ARC_FURNACE, EQUIPMENT_GRAPHITE_INGOT_MOLD,
    EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE, EQUIPMENT_STONE_COBBING_HAMMER,
    EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL, EQUIPMENT_STONE_INGOT_MOLD,
    EQUIPMENT_STONE_MORTAR_AND_PESTLE, EQUIPMENT_STONE_PIT_KILN, EQUIPMENT_STONE_WOODWORKING_ADZE,
    EQUIPMENT_TIMBER_DRESSING_BENCH, EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL,
    EQUIPMENT_TIMBER_FRAME_SAW_BENCH, EQUIPMENT_TIMBER_HELVE_HAMMER,
    EQUIPMENT_TIMBER_ORE_DRESSING_TABLE, EQUIPMENT_TIMBER_SASH_SAWMILL,
    EQUIPMENT_TIMBER_SPINDLE_DRILL, EQUIPMENT_TIMBER_TREADLE_HAMMER,
    EQUIPMENT_TIMBER_WIRE_DRAWBENCH, PROCESS_CAST_PURE_COPPER,
    PROCESS_CHISEL_STONE_PROVISIONS_CROCK, PROCESS_COLD_WORK_COPPER_ELECTRICAL_WINDING,
    PROCESS_COLD_WORK_COPPER_REINFORCEMENT, PROCESS_COLD_WORK_COPPER_SAW_BLADE,
    PROCESS_COLD_WORK_COPPER_SCRAP_REINFORCEMENT, PROCESS_COOL_FIRED_CLAY_CROCK, PROCESS_CRUSH_ORE,
    PROCESS_DRAW_COPPER_ELECTRICAL_WINDING, PROCESS_GRIND_CRUSHED_ORE, PROCESS_HAND_BREAK_ORE,
    PROCESS_HAND_GRIND_CRUSHED_ORE, PROCESS_HAND_SORT_NATIVE_COPPER, PROCESS_KNAP_STONE_TOOL,
    PROCESS_MELT_PURE_COPPER, PROCESS_PIERCE_COPPER_SCREEN_PLATE,
    PROCESS_POWER_DRAW_COPPER_ELECTRICAL_WINDING, PROCESS_POWER_DRILL_COPPER_SCREEN_PLATE,
    PROCESS_POWER_HAMMER_COPPER_ELECTRICAL_WINDING, PROCESS_POWER_HAMMER_COPPER_REINFORCEMENT,
    PROCESS_POWER_HAMMER_COPPER_SAW_BLADE, PROCESS_POWER_HAMMER_COPPER_SCRAP_REINFORCEMENT,
    PROCESS_POWER_SAW_WOOD_BOARDS, PROCESS_SAW_WOOD_BOARDS, PROCESS_SCREEN_CRUSHED_ORE,
    PROCESS_SEPARATE_NATIVE_COPPER, PROCESS_SHAPE_WOOD_BOARDS, build_registries,
};
use crate::energy::EnergyCarrier;

use super::{ProcessEnergyRole, ProcessEquipmentRole, ProcessExecutionFamily};

#[test]
fn phase_change_topology_excludes_stations_below_fusion_temperature() {
    use crate::content::{PROCESS_CAST_IRON_INGOT, PROCESS_MELT_RECYCLED_IRON};

    let registries = build_registries();
    assert_eq!(
        registries
            .process_topology(PROCESS_MELT_RECYCLED_IRON)
            .unwrap()
            .nominal_providers(),
        &[
            EQUIPMENT_ELECTRIC_FURNACE,
            EQUIPMENT_GRAPHITE_ARC_FURNACE,
            EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE
        ]
    );
    assert_eq!(
        registries
            .process_topology(PROCESS_CAST_IRON_INGOT)
            .unwrap()
            .nominal_providers(),
        &[
            EQUIPMENT_CASTING_MOLD,
            EQUIPMENT_GRAPHITE_INGOT_MOLD,
            EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD
        ]
    );
    assert!(
        registries
            .process_topology(PROCESS_MELT_PURE_COPPER)
            .unwrap()
            .nominal_providers()
            .contains(&EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE)
    );
    assert!(
        registries
            .process_topology(PROCESS_CAST_PURE_COPPER)
            .unwrap()
            .nominal_providers()
            .contains(&EQUIPMENT_STONE_INGOT_MOLD)
    );
}

#[test]
fn open_hearths_supply_only_cooking_processes() {
    use crate::content::{
        ENERGY_STONE_LINED_HEARTH, ENERGY_STONE_PIT_KILN_HEARTH, ENERGY_STONE_RING_CAMPFIRE,
        PROCESS_COOK_FUNGI, PROCESS_COOK_TRIMMED_FUNGI, PROCESS_COOK_TUBERS,
        PROCESS_FIRE_CLAY_CROCK, PROCESS_MELT_FUELED_COPPER,
    };
    let registries = build_registries();
    for process in registries.production().definitions() {
        let cooking = [
            PROCESS_COOK_FUNGI,
            PROCESS_COOK_TRIMMED_FUNGI,
            PROCESS_COOK_TUBERS,
        ]
        .contains(&process.id());
        let topology = registries.process_topology(process.id()).unwrap();
        for hearth in [ENERGY_STONE_RING_CAMPFIRE, ENERGY_STONE_LINED_HEARTH] {
            assert_eq!(
                topology.compatible_energy_stores().contains(&hearth),
                cooking
            );
        }
    }
    for process in [
        PROCESS_COOK_FUNGI,
        PROCESS_FIRE_CLAY_CROCK,
        PROCESS_MELT_FUELED_COPPER,
    ] {
        assert!(
            registries
                .process_topology(process)
                .unwrap()
                .compatible_energy_stores()
                .contains(&ENERGY_STONE_PIT_KILN_HEARTH)
        );
    }
}

#[test]
fn every_builtin_process_has_one_derived_execution_topology() {
    let registries = build_registries();
    for process in registries.production().definitions() {
        let topology = registries
            .process_topology(process.id())
            .unwrap_or_else(|| {
                panic!(
                    "built-in process {} has no physical execution topology",
                    process.id().value()
                )
            });
        match topology.equipment_role() {
            ProcessEquipmentRole::None => assert!(topology.nominal_providers().is_empty()),
            ProcessEquipmentRole::Optional | ProcessEquipmentRole::Required => {
                assert!(!topology.nominal_providers().is_empty());
            }
        }
        match topology.energy_role() {
            ProcessEnergyRole::None => assert!(topology.compatible_energy_stores().is_empty()),
            ProcessEnergyRole::Supply(_) | ProcessEnergyRole::Sink(_) => {
                assert!(!topology.compatible_energy_stores().is_empty());
            }
        }
    }
}

#[test]
fn manual_ore_topology_exposes_cobbing_and_picking_investments_without_requiring_them() {
    let registries = build_registries();

    let breaking = registries
        .process_topology(PROCESS_HAND_BREAK_ORE)
        .unwrap_or_else(|| panic!("manual ore-breaking topology disappeared"));
    assert_eq!(
        breaking.execution_family(),
        ProcessExecutionFamily::ManualComminution
    );
    assert_eq!(breaking.equipment_role(), ProcessEquipmentRole::Optional);
    assert_eq!(
        breaking.nominal_providers(),
        &[
            EQUIPMENT_STONE_COBBING_HAMMER,
            EQUIPMENT_TIMBER_DRESSING_BENCH
        ]
    );
    assert_eq!(breaking.energy_role(), ProcessEnergyRole::None);

    let grinding = registries
        .process_topology(PROCESS_HAND_GRIND_CRUSHED_ORE)
        .unwrap_or_else(|| panic!("manual mortar-grinding topology disappeared"));
    assert_eq!(
        grinding.execution_family(),
        ProcessExecutionFamily::ManualComminution
    );
    assert_eq!(grinding.equipment_role(), ProcessEquipmentRole::Optional);
    assert_eq!(
        grinding.nominal_providers(),
        &[EQUIPMENT_STONE_MORTAR_AND_PESTLE]
    );
    assert_eq!(grinding.energy_role(), ProcessEnergyRole::None);

    let sorting = registries
        .process_topology(PROCESS_HAND_SORT_NATIVE_COPPER)
        .unwrap_or_else(|| panic!("manual native-copper sorting topology disappeared"));
    assert_eq!(
        sorting.execution_family(),
        ProcessExecutionFamily::ManualSeparation
    );
    assert_eq!(sorting.equipment_role(), ProcessEquipmentRole::Optional);
    assert_eq!(
        sorting.nominal_providers(),
        &[EQUIPMENT_TIMBER_DRESSING_BENCH]
    );
    assert_eq!(sorting.energy_role(), ProcessEnergyRole::None);
}

#[test]
fn settlement_powered_craft_has_distinct_machine_and_mechanical_work_topology() {
    let registries = build_registries();
    for (process, provider) in [
        (PROCESS_POWER_SAW_WOOD_BOARDS, EQUIPMENT_TIMBER_SASH_SAWMILL),
        (
            PROCESS_POWER_HAMMER_COPPER_REINFORCEMENT,
            EQUIPMENT_TIMBER_HELVE_HAMMER,
        ),
        (
            PROCESS_POWER_HAMMER_COPPER_SCRAP_REINFORCEMENT,
            EQUIPMENT_TIMBER_HELVE_HAMMER,
        ),
        (
            PROCESS_POWER_HAMMER_COPPER_SAW_BLADE,
            EQUIPMENT_TIMBER_HELVE_HAMMER,
        ),
        (
            PROCESS_POWER_HAMMER_COPPER_ELECTRICAL_WINDING,
            EQUIPMENT_TIMBER_HELVE_HAMMER,
        ),
        (
            PROCESS_POWER_DRAW_COPPER_ELECTRICAL_WINDING,
            EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH,
        ),
        (
            PROCESS_POWER_DRILL_COPPER_SCREEN_PLATE,
            EQUIPMENT_TIMBER_SPINDLE_DRILL,
        ),
    ] {
        let topology = registries
            .process_topology(process)
            .unwrap_or_else(|| panic!("powered craft process {} lost topology", process.value()));
        assert_eq!(
            topology.execution_family(),
            ProcessExecutionFamily::PoweredCraft
        );
        assert_eq!(topology.equipment_role(), ProcessEquipmentRole::Required);
        assert_eq!(topology.nominal_providers(), &[provider]);
        assert_eq!(
            topology.energy_role(),
            ProcessEnergyRole::Supply(EnergyCarrier::Mechanical)
        );
        assert!(
            topology
                .compatible_energy_stores()
                .contains(&ENERGY_MECHANICAL_SMALL_DRIVE)
        );
        assert!(
            topology
                .compatible_energy_stores()
                .contains(&ENERGY_MECHANICAL_LARGE_DRIVE)
        );
        assert!(
            !topology
                .compatible_energy_stores()
                .contains(&ENERGY_ELECTRICAL_BUFFER)
        );
        assert_eq!(registries.manual_process_exertion(process), None);
    }
}

#[test]
fn manual_process_exertion_follows_the_canonical_execution_family() {
    let registries = build_registries();

    for process in registries.production().definitions() {
        let topology = registries
            .process_topology(process.id())
            .unwrap_or_else(|| panic!("process {} lost its topology", process.id().value()));
        let has_manual_exertion = registries.manual_process_exertion(process.id()).is_some();
        assert_eq!(
            has_manual_exertion,
            matches!(
                topology.execution_family(),
                ProcessExecutionFamily::ManualCraft
                    | ProcessExecutionFamily::ManualComminution
                    | ProcessExecutionFamily::ManualSeparation
            ),
            "process {} manual-labor classification drifted from canonical topology",
            process.id().value()
        );
    }
}

#[test]
fn mining_providers_do_not_overlap_autonomous_production_or_manual_power_roles() {
    let registries = build_registries();
    let mining_providers = registries
        .equipment()
        .definitions()
        .filter(|equipment| {
            registries.mining().definitions().any(|method| {
                [
                    method.mass_flow_capability(),
                    method.max_batch_mass_capability(),
                    method.max_hardness_capability(),
                ]
                .into_iter()
                .all(|capability| {
                    equipment
                        .capabilities()
                        .get_capability(capability)
                        .is_some()
                })
            })
        })
        .map(|equipment| equipment.id())
        .collect::<BTreeSet<_>>();

    assert!(!mining_providers.is_empty());
    for process in registries.production().definitions() {
        let topology = registries
            .process_topology(process.id())
            .unwrap_or_else(|| panic!("process {} lost its topology", process.id().value()));
        assert!(
            topology
                .nominal_providers()
                .iter()
                .all(|provider| !mining_providers.contains(provider)),
            "process {} must not autonomously occupy current mining equipment",
            process.id().value()
        );
    }

    for provider in mining_providers {
        let equipment = registries
            .equipment()
            .get_equipment(provider)
            .unwrap_or_else(|| panic!("mining provider {} disappeared", provider.value()));
        for manual_power in registries.labor().manual_power_definitions() {
            assert!(
                equipment
                    .capabilities()
                    .get_capability(manual_power.power_capability())
                    .is_none(),
                "mining provider {} must not also provide manual-power capability {}",
                provider.value(),
                manual_power.power_capability().value()
            );
        }
    }
}

#[test]
fn manual_craft_topology_exposes_optional_and_required_tool_providers() {
    let registries = build_registries();
    let knapping = registries
        .process_topology(PROCESS_KNAP_STONE_TOOL)
        .unwrap_or_else(|| panic!("stone-knapping process topology disappeared"));
    assert_eq!(
        knapping.execution_family(),
        ProcessExecutionFamily::ManualCraft
    );
    assert_eq!(knapping.equipment_role(), ProcessEquipmentRole::None);
    assert!(knapping.nominal_providers().is_empty());

    let hewing = registries
        .process_topology(PROCESS_SHAPE_WOOD_BOARDS)
        .unwrap_or_else(|| panic!("board-hewing process topology disappeared"));
    assert_eq!(
        hewing.execution_family(),
        ProcessExecutionFamily::ManualCraft
    );
    assert_eq!(hewing.equipment_role(), ProcessEquipmentRole::Optional);
    assert_eq!(
        hewing.nominal_providers(),
        &[
            EQUIPMENT_STONE_WOODWORKING_ADZE,
            EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE,
            EQUIPMENT_FLINT_WOODWORKING_KNIFE,
        ]
    );

    let sawing = registries
        .process_topology(PROCESS_SAW_WOOD_BOARDS)
        .unwrap_or_else(|| panic!("board-sawing process topology disappeared"));
    assert_eq!(
        sawing.execution_family(),
        ProcessExecutionFamily::ManualCraft
    );
    assert_eq!(sawing.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        sawing.nominal_providers(),
        &[
            EQUIPMENT_TIMBER_FRAME_SAW_BENCH,
            EQUIPMENT_TIMBER_SASH_SAWMILL,
            EQUIPMENT_COPPER_HAND_SAW,
        ]
    );

    let chiseling = registries
        .process_topology(PROCESS_CHISEL_STONE_PROVISIONS_CROCK)
        .unwrap_or_else(|| panic!("stone chisel specialist process topology disappeared"));
    assert_eq!(chiseling.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        chiseling.nominal_providers(),
        &[EQUIPMENT_COPPER_STONE_CHISEL],
        "specialist stone working must not silently accept a generic woodworking tool"
    );

    for process in [
        PROCESS_COLD_WORK_COPPER_REINFORCEMENT,
        PROCESS_COLD_WORK_COPPER_SCRAP_REINFORCEMENT,
        PROCESS_COLD_WORK_COPPER_SAW_BLADE,
        PROCESS_COLD_WORK_COPPER_ELECTRICAL_WINDING,
    ] {
        let hammering = registries
            .process_topology(process)
            .unwrap_or_else(|| panic!("copper hammering process {} disappeared", process.value()));
        assert_eq!(
            hammering.execution_family(),
            ProcessExecutionFamily::ManualCraft
        );
        assert_eq!(hammering.equipment_role(), ProcessEquipmentRole::Optional);
        assert_eq!(
            hammering.nominal_providers(),
            &[
                EQUIPMENT_TIMBER_TREADLE_HAMMER,
                EQUIPMENT_TIMBER_HELVE_HAMMER,
            ]
        );
        assert_eq!(hammering.energy_role(), ProcessEnergyRole::None);
    }

    let piercing = registries
        .process_topology(PROCESS_PIERCE_COPPER_SCREEN_PLATE)
        .unwrap_or_else(|| panic!("copper screen piercing topology disappeared"));
    assert_eq!(piercing.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        piercing.nominal_providers(),
        &[
            EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL,
            EQUIPMENT_TIMBER_SPINDLE_DRILL,
        ]
    );
    assert_eq!(piercing.energy_role(), ProcessEnergyRole::None);

    let drawing = registries
        .process_topology(PROCESS_DRAW_COPPER_ELECTRICAL_WINDING)
        .unwrap_or_else(|| panic!("copper wire-drawing topology disappeared"));
    assert_eq!(
        drawing.execution_family(),
        ProcessExecutionFamily::ManualCraft
    );
    assert_eq!(drawing.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        drawing.nominal_providers(),
        &[
            EQUIPMENT_TIMBER_WIRE_DRAWBENCH,
            EQUIPMENT_FLYWHEEL_WIRE_DRAWBENCH,
        ]
    );
    assert_eq!(drawing.energy_role(), ProcessEnergyRole::None);
}

#[test]
fn settlement_ore_dressing_equipment_is_discovered_for_each_authored_role() {
    let registries = build_registries();

    for (process, equipment) in [
        (PROCESS_CRUSH_ORE, EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL),
        (
            PROCESS_GRIND_CRUSHED_ORE,
            EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL,
        ),
        (
            PROCESS_SCREEN_CRUSHED_ORE,
            EQUIPMENT_TIMBER_ORE_DRESSING_TABLE,
        ),
        (
            PROCESS_SEPARATE_NATIVE_COPPER,
            EQUIPMENT_TIMBER_ORE_DRESSING_TABLE,
        ),
    ] {
        let topology = registries
            .process_topology(process)
            .unwrap_or_else(|| panic!("settlement ore process {} disappeared", process.value()));
        assert_eq!(topology.equipment_role(), ProcessEquipmentRole::Required);
        assert!(
            topology.nominal_providers().contains(&equipment),
            "process {} must discover settlement equipment {} through its authored capabilities",
            process.value(),
            equipment.value()
        );
    }

    let screening = registries
        .process_topology(PROCESS_SCREEN_CRUSHED_ORE)
        .unwrap_or_else(|| panic!("screening topology disappeared"));
    assert!(
        !screening
            .nominal_providers()
            .contains(&EQUIPMENT_TIMBER_FRAME_COMMINUTION_MILL),
        "the comminution mill must not silently acquire an ore-dressing role"
    );
    let crushing = registries
        .process_topology(PROCESS_CRUSH_ORE)
        .unwrap_or_else(|| panic!("crushing topology disappeared"));
    assert!(
        !crushing
            .nominal_providers()
            .contains(&EQUIPMENT_TIMBER_ORE_DRESSING_TABLE),
        "the ore-dressing table must not silently acquire a comminution role"
    );
}

#[test]
fn process_topology_preserves_manual_machine_and_energy_direction_semantics() {
    let registries = build_registries();

    let manual = registries
        .process_topology(PROCESS_HAND_SORT_NATIVE_COPPER)
        .unwrap_or_else(|| panic!("hand-sort process topology disappeared"));
    assert_eq!(
        manual.execution_family(),
        ProcessExecutionFamily::ManualSeparation
    );
    assert_eq!(manual.equipment_role(), ProcessEquipmentRole::Optional);
    assert_eq!(manual.energy_role(), ProcessEnergyRole::None);
    assert_eq!(
        manual.nominal_providers(),
        &[EQUIPMENT_TIMBER_DRESSING_BENCH]
    );
    assert!(manual.compatible_energy_stores().is_empty());

    let melting = registries
        .process_topology(PROCESS_MELT_PURE_COPPER)
        .unwrap_or_else(|| panic!("copper-melting process topology disappeared"));
    assert_eq!(melting.execution_family(), ProcessExecutionFamily::Melting);
    assert_eq!(
        melting.energy_role(),
        ProcessEnergyRole::Supply(EnergyCarrier::Electrical)
    );
    assert_eq!(melting.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        melting.nominal_providers(),
        &[
            EQUIPMENT_ELECTRIC_FURNACE,
            EQUIPMENT_STONE_ARC_CRUCIBLE_FURNACE,
            EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
            EQUIPMENT_GRAPHITE_ARC_FURNACE,
            EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE,
        ]
    );
    assert_eq!(
        melting.compatible_energy_stores(),
        &[
            ENERGY_ELECTRICAL_BUFFER,
            ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER,
            ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
            ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER,
            ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
            ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
            ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER,
        ]
    );

    let casting = registries
        .process_topology(PROCESS_CAST_PURE_COPPER)
        .unwrap_or_else(|| panic!("copper-casting process topology disappeared"));
    assert_eq!(casting.execution_family(), ProcessExecutionFamily::Casting);
    assert_eq!(
        casting.energy_role(),
        ProcessEnergyRole::Sink(EnergyCarrier::Thermal)
    );
    assert_eq!(
        casting.nominal_providers(),
        &[
            EQUIPMENT_CASTING_MOLD,
            EQUIPMENT_STONE_INGOT_MOLD,
            EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD,
            EQUIPMENT_CLAY_FACED_STONE_CASTING_BED,
            EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD,
            EQUIPMENT_GRAPHITE_INGOT_MOLD,
            EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD,
        ]
    );
    assert_eq!(
        casting.compatible_energy_stores(),
        &[
            ENERGY_THERMAL_SINK,
            ENERGY_STONE_THERMAL_SINK,
            ENERGY_COPPER_BANDED_STONE_THERMAL_SINK,
            ENERGY_STONE_CERAMIC_COOLING_BED,
            ENERGY_BULK_STONE_COOLING_BANK,
        ]
    );

    let cooling = registries
        .process_topology(PROCESS_COOL_FIRED_CLAY_CROCK)
        .unwrap();
    assert_eq!(
        cooling.execution_family(),
        ProcessExecutionFamily::SensibleCooling
    );
    assert_eq!(cooling.equipment_role(), ProcessEquipmentRole::Required);
    assert_eq!(
        cooling.energy_role(),
        ProcessEnergyRole::Sink(EnergyCarrier::Thermal)
    );
    assert_eq!(cooling.nominal_providers(), &[EQUIPMENT_STONE_PIT_KILN]);
    assert!(
        cooling
            .compatible_energy_stores()
            .contains(&ENERGY_STONE_CERAMIC_COOLING_BED)
    );
}
