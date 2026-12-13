//! Built-in ore-processing semantics for canonical workshop machinery.

use crate::core::quantity::{Energy, Length, Mass, MassFlow, MassSpecificEnergy, Volume};
use crate::energy::EnergyCarrier;
use crate::material::{
    CommodityKey, ParticleSizeClass, ParticleSizeDistribution, ParticleSizeRange,
};

const POWERED_NATIVE_COPPER_SORTING_RECOVERY_PPM: u32 = 900_000;
const MANUAL_NATIVE_COPPER_SORTING_RECOVERY_PPM: u32 = 650_000;
use crate::ore_processing::{
    ChemicalReactionDefinition, ChemicalReactionKind, ComminutionProcessDefinition,
    ConstituentRecoveryProfile, ConstituentSeparationProcessDefinition,
    ManualComminutionProcessDefinition, ManualConstituentSeparationProcessDefinition,
    ManualOreEquipmentProfile, ManualOreProcessProfile, OreProcessingRegistry,
    PoweredOreProcessProfile, ScreeningProcessDefinition,
};

use super::capabilities::{
    CAPABILITY_COBBING_FLOW, CAPABILITY_CRUSHER_BATCH, CAPABILITY_CRUSHER_FLOW,
    CAPABILITY_GRINDER_BATCH, CAPABILITY_GRINDER_FLOW, CAPABILITY_MAGNETIC_SEPARATOR_BATCH,
    CAPABILITY_MAGNETIC_SEPARATOR_FLOW, CAPABILITY_MORTAR_GRINDING_FLOW,
    CAPABILITY_ORE_PICKING_FLOW, CAPABILITY_OXIDE_REDUCTION_FLOW, CAPABILITY_SCREEN_BATCH,
    CAPABILITY_SCREEN_FLOW, CAPABILITY_SEPARATOR_BATCH, CAPABILITY_SEPARATOR_FLOW,
    CAPABILITY_SULFIDE_PRECIPITATION_FLOW, CAPABILITY_THERMAL_BATCH,
};
use super::materials::{
    FORM_CHIP, FORM_CONCENTRATE, FORM_CRUSHED, FORM_EXHAUSTED_TAILINGS, FORM_NATIVE_METAL,
    FORM_ORE, FORM_TAILINGS, MATERIAL_CASSITERITE, MATERIAL_COPPER, MATERIAL_GALENA,
    MATERIAL_HEMATITE, MATERIAL_MAGNETITE, MATERIAL_STONE,
};
use super::processes::{
    PROCESS_CLEAN_GALENA_CONCENTRATE, PROCESS_CLEAN_HEMATITE_CONCENTRATE,
    PROCESS_CLEAN_NATIVE_COPPER_CONCENTRATE, PROCESS_CONCENTRATE_CASSITERITE,
    PROCESS_CONCENTRATE_COPPER, PROCESS_CRUSH_ORE, PROCESS_FINE_GRIND_SCREEN_OVERSIZE,
    PROCESS_GRIND_CRUSHED_ORE, PROCESS_HAND_BREAK_ORE, PROCESS_HAND_CRUSH_MINERAL_CHIPS,
    PROCESS_HAND_GRIND_CRUSHED_ORE, PROCESS_HAND_PICK_CASSITERITE, PROCESS_HAND_PICK_GALENA,
    PROCESS_HAND_PICK_HEMATITE, PROCESS_HAND_SCAVENGE_COPPER_RESIDUE,
    PROCESS_HAND_SORT_NATIVE_COPPER, PROCESS_MAGNETIC_CONCENTRATE_MAGNETITE,
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA, PROCESS_REDUCE_CASSITERITE, PROCESS_REDUCE_HEMATITE,
    PROCESS_REGRIND_CASSITERITE_PICKING_TAILINGS, PROCESS_REGRIND_COPPER_TAILINGS,
    PROCESS_REGRIND_GALENA_PICKING_TAILINGS, PROCESS_REGRIND_HEMATITE_PICKING_TAILINGS,
    PROCESS_SCAVENGE_CASSITERITE_TAILINGS, PROCESS_SCAVENGE_COPPER_TAILINGS,
    PROCESS_SCAVENGE_GALENA_TAILINGS, PROCESS_SCAVENGE_HEMATITE_TAILINGS,
    PROCESS_SCREEN_CRUSHED_ORE, PROCESS_SEPARATE_NATIVE_COPPER,
};
use crate::survival::SurvivalExertion;

fn particle_size_class(minimum_micrometers: u64, maximum_micrometers: u64) -> ParticleSizeClass {
    let range = ParticleSizeRange::new(
        Length::from_micrometers(minimum_micrometers),
        Length::from_micrometers(maximum_micrometers),
    )
    .unwrap_or_else(|error| panic!("built-in particle-size class is invalid: {error}"));
    ParticleSizeClass::new(range, 1)
        .unwrap_or_else(|error| panic!("built-in particle-size weight is invalid: {error}"))
}

pub(crate) fn build_ore_processing_registry() -> OreProcessingRegistry {
    let particle_size = match ParticleSizeRange::new(
        Length::from_micrometers(500),
        Length::from_micrometers(10_000),
    ) {
        Ok(range) => range,
        Err(error) => panic!("built-in crushed particle range is invalid: {error}"),
    };
    let hand_sortable_particle_size = match ParticleSizeRange::new(
        Length::from_micrometers(2_000),
        Length::from_micrometers(10_000),
    ) {
        Ok(range) => range,
        Err(error) => panic!("built-in hand-sortable particle range is invalid: {error}"),
    };
    let ground_particle_size = ParticleSizeDistribution::new(vec![
        particle_size_class(500, 2_000),
        particle_size_class(2_001, 4_000),
    ])
    .unwrap_or_else(|error| panic!("built-in ground particle distribution is invalid: {error}"));
    let screen_oversize_range = ParticleSizeRange::new(
        Length::from_micrometers(2_001),
        Length::from_micrometers(4_000),
    )
    .unwrap_or_else(|error| panic!("built-in screen oversize range is invalid: {error}"));
    let fine_particle_size = ParticleSizeDistribution::new(vec![particle_size_class(500, 2_000)])
        .unwrap_or_else(|error| panic!("built-in fine particle distribution is invalid: {error}"));
    let liberated_concentration_range = fine_particle_size.envelope();
    let scavenger_particle_size =
        ParticleSizeDistribution::new(vec![particle_size_class(100, 499)]).unwrap_or_else(
            |error| panic!("built-in tailings scavenger particle distribution is invalid: {error}"),
        );
    let scavenger_concentration_range = scavenger_particle_size.envelope();
    OreProcessingRegistry::new_with_manual_processes(
        [
            ComminutionProcessDefinition::new(
                PROCESS_CRUSH_ORE,
                FORM_ORE,
                FORM_CRUSHED,
                particle_size,
                PoweredOreProcessProfile::new(
                    CAPABILITY_CRUSHER_FLOW,
                    CAPABILITY_CRUSHER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(1_000_000),
                    250,
                ),
            ),
            ComminutionProcessDefinition::new(
                PROCESS_GRIND_CRUSHED_ORE,
                FORM_CRUSHED,
                FORM_CRUSHED,
                ground_particle_size,
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(3_000_000),
                    300,
                ),
            ),
            ComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_FINE_GRIND_SCREEN_OVERSIZE,
                FORM_CRUSHED,
                FORM_CRUSHED,
                screen_oversize_range,
                fine_particle_size.clone(),
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(4_000_000),
                    400,
                ),
            ),
            ComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_REGRIND_COPPER_TAILINGS,
                FORM_TAILINGS,
                FORM_TAILINGS,
                liberated_concentration_range,
                scavenger_particle_size,
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(5_000_000),
                    500,
                ),
            ),
            // Grinds hand-picked coarse residues to the liberated gravity-feed size.
            ComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_REGRIND_CASSITERITE_PICKING_TAILINGS,
                FORM_TAILINGS,
                FORM_TAILINGS,
                hand_sortable_particle_size,
                fine_particle_size.clone(),
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(4_000_000),
                    400,
                ),
            ),
            ComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_REGRIND_GALENA_PICKING_TAILINGS,
                FORM_TAILINGS,
                FORM_TAILINGS,
                hand_sortable_particle_size,
                fine_particle_size.clone(),
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(4_000_000),
                    400,
                ),
            ),
            // Dense Fe2O3 grains can be liberated from coarse picking refuse
            // without inventing an iron-reduction reaction.
            ComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_REGRIND_HEMATITE_PICKING_TAILINGS,
                FORM_TAILINGS,
                FORM_TAILINGS,
                hand_sortable_particle_size,
                fine_particle_size.clone(),
                PoweredOreProcessProfile::new(
                    CAPABILITY_GRINDER_FLOW,
                    CAPABILITY_GRINDER_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(4_000_000),
                    400,
                ),
            ),
        ],
        [ScreeningProcessDefinition::new(
            PROCESS_SCREEN_CRUSHED_ORE,
            FORM_CRUSHED,
            FORM_CRUSHED,
            Length::from_micrometers(2_000),
            PoweredOreProcessProfile::new(
                CAPABILITY_SCREEN_FLOW,
                CAPABILITY_SCREEN_BATCH,
                EnergyCarrier::Mechanical,
                MassSpecificEnergy::from_nanojoules_per_milligram(100_000),
                100,
            ),
        )],
        [
            ConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_SEPARATE_NATIVE_COPPER,
                FORM_CRUSHED,
                MATERIAL_COPPER,
                FORM_NATIVE_METAL,
                FORM_CRUSHED,
                POWERED_NATIVE_COPPER_SORTING_RECOVERY_PPM,
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(250_000),
                    150,
                ),
            ),
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_CONCENTRATE_COPPER,
                FORM_CRUSHED,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_COPPER, FORM_CONCENTRATE),
                FORM_TAILINGS,
                ConstituentRecoveryProfile::new(900_000, 200_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(250_000),
                    150,
                ),
            ),
            // The material model represents liberated copper as the copper constituent itself, not
            // as an oxide/sulfide compound. Rich concentrate therefore has an ordinary mechanical
            // cleanup route instead of waiting for unmodeled chemical reduction. Finite recovery
            // keeps the last dressing pass costly and leaves unrecovered copper in terminal tailings.
            ConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_CLEAN_NATIVE_COPPER_CONCENTRATE,
                FORM_CONCENTRATE,
                MATERIAL_COPPER,
                FORM_NATIVE_METAL,
                FORM_EXHAUSTED_TAILINGS,
                900_000,
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(300_000),
                    175,
                ),
            ),
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_SCAVENGE_COPPER_TAILINGS,
                FORM_TAILINGS,
                scavenger_concentration_range,
                CommodityKey::new(MATERIAL_COPPER, FORM_CONCENTRATE),
                FORM_EXHAUSTED_TAILINGS,
                ConstituentRecoveryProfile::new(700_000, 100_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(350_000),
                    200,
                ),
            ),
            // Dense SnO2 grains can be enriched by gravity; this never creates elemental tin.
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_CONCENTRATE_CASSITERITE,
                FORM_CRUSHED,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_CASSITERITE, FORM_CONCENTRATE),
                FORM_TAILINGS,
                ConstituentRecoveryProfile::new(850_000, 150_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(300_000),
                    170,
                ),
            ),
            // A second, lower-recovery pass captures more SnO2 from hand-picked
            // tailings but still leaves measurable oxide in exhausted residue.
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_SCAVENGE_CASSITERITE_TAILINGS,
                FORM_TAILINGS,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_CASSITERITE, FORM_CONCENTRATE),
                FORM_EXHAUSTED_TAILINGS,
                ConstituentRecoveryProfile::new(700_000, 100_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(375_000),
                    210,
                ),
            ),
            // Heavy PbS prills remain recoverable after coarse hand selection. The
            // gravity concentrate still contains rock and is not furnace-ready.
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_SCAVENGE_GALENA_TAILINGS,
                FORM_TAILINGS,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_GALENA, FORM_CONCENTRATE),
                FORM_EXHAUSTED_TAILINGS,
                ConstituentRecoveryProfile::new(800_000, 100_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(375_000),
                    210,
                ),
            ),
            // Follow gravity separation with a deliberate gangue-free dressing
            // pass; unrecovered PbS remains conserved in finite solid tailings.
            ConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_CLEAN_GALENA_CONCENTRATE,
                FORM_CONCENTRATE,
                MATERIAL_GALENA,
                FORM_CRUSHED,
                FORM_EXHAUSTED_TAILINGS,
                900_000,
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(450_000),
                    230,
                ),
            ),
            // Dry density separation recovers Fe2O3, not elemental Fe. Rock
            // entrainment and remaining oxide report to explicit tailings.
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_SCAVENGE_HEMATITE_TAILINGS,
                FORM_TAILINGS,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_HEMATITE, FORM_CONCENTRATE),
                FORM_EXHAUSTED_TAILINGS,
                ConstituentRecoveryProfile::new(800_000, 120_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(375_000),
                    210,
                ),
            ),
            ConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_CLEAN_HEMATITE_CONCENTRATE,
                FORM_CONCENTRATE,
                MATERIAL_HEMATITE,
                FORM_CRUSHED,
                FORM_EXHAUSTED_TAILINGS,
                920_000,
                PoweredOreProcessProfile::new(
                    CAPABILITY_SEPARATOR_FLOW,
                    CAPABILITY_SEPARATOR_BATCH,
                    EnergyCarrier::Mechanical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(450_000),
                    230,
                ),
            ),
            // Fe3O4 is magnetically separable, but never silently reduced to elemental Fe.
            ConstituentSeparationProcessDefinition::new_concentration(
                PROCESS_MAGNETIC_CONCENTRATE_MAGNETITE,
                FORM_CRUSHED,
                liberated_concentration_range,
                CommodityKey::new(MATERIAL_MAGNETITE, FORM_CONCENTRATE),
                FORM_TAILINGS,
                ConstituentRecoveryProfile::new(950_000, 50_000),
                PoweredOreProcessProfile::new(
                    CAPABILITY_MAGNETIC_SEPARATOR_FLOW,
                    CAPABILITY_MAGNETIC_SEPARATOR_BATCH,
                    EnergyCarrier::Electrical,
                    MassSpecificEnergy::from_nanojoules_per_milligram(2_000_000),
                    120,
                ),
            ),
        ],
        [
            ManualComminutionProcessDefinition::new(
                PROCESS_HAND_BREAK_ORE,
                FORM_ORE,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(1_000_000_000_000),
                        Volume::from_microliters(250),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_COBBING_FLOW,
                    750,
                )),
            ),
            // Recover suitable mineral offcuts through the same mass- and
            // composition-preserving particulate transformation as ore.
            ManualComminutionProcessDefinition::new(
                PROCESS_HAND_CRUSH_MINERAL_CHIPS,
                FORM_CHIP,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(1_000_000_000_000),
                        Volume::from_microliters(250),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_COBBING_FLOW,
                    750,
                )),
            ),
            ManualComminutionProcessDefinition::new_with_input_particle_size_range(
                PROCESS_HAND_GRIND_CRUSHED_ORE,
                FORM_CRUSHED,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                fine_particle_size,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(100),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(1_000_000_000_000),
                        Volume::from_microliters(250),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_MORTAR_GRINDING_FLOW,
                    600,
                )),
            ),
        ],
        [
            ManualConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_HAND_SORT_NATIVE_COPPER,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL),
                FORM_CRUSHED,
                MANUAL_NATIVE_COPPER_SORTING_RECOVERY_PPM,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(500),
                    Mass::from_milligrams(200_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(750_000_000_000),
                        Volume::from_microliters(180),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_ORE_PICKING_FLOW,
                    300,
                )),
            ),
            // A slower final pass through copper-bearing coarse gangue. The
            // explicit stone host and terminal form prevent repeating the
            // first picking pass or repeatedly scavenging its own residue.
            ManualConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_HAND_SCAVENGE_COPPER_RESIDUE,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL),
                FORM_EXHAUSTED_TAILINGS,
                350_000,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(900_000_000_000),
                        Volume::from_microliters(220),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_ORE_PICKING_FLOW,
                    300,
                )),
            )
            .with_sorting_input_host(MATERIAL_STONE),
            // A slow primitive alternative: visually pick liberated SnO2 crystals from
            // coarse rock. Whole-milligram losses stay in finite tailings. This
            // cannot yield metallic tin or handle fines as a powered separator can.
            ManualConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_HAND_PICK_CASSITERITE,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                CommodityKey::new(MATERIAL_CASSITERITE, FORM_CRUSHED),
                FORM_TAILINGS,
                550_000,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(900_000_000_000),
                        Volume::from_microliters(220),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_ORE_PICKING_FLOW,
                    300,
                )),
            ),
            // High-density galena prills are picked at coarse size before smelting.
            // The product remains pure PbS; unrecovered PbS and stone stay in tailings.
            ManualConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_HAND_PICK_GALENA,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                CommodityKey::new(MATERIAL_GALENA, FORM_CRUSHED),
                FORM_TAILINGS,
                650_000,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(850_000_000_000),
                        Volume::from_microliters(220),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_ORE_PICKING_FLOW,
                    300,
                )),
            ),
            // Coarse specular Fe2O3 can be visually picked without machinery.
            // Both useful mineral and residue remain oxide-bearing solids.
            ManualConstituentSeparationProcessDefinition::new_sorting(
                PROCESS_HAND_PICK_HEMATITE,
                FORM_CRUSHED,
                hand_sortable_particle_size,
                CommodityKey::new(MATERIAL_HEMATITE, FORM_CRUSHED),
                FORM_TAILINGS,
                600_000,
                ManualOreProcessProfile::new(
                    MassFlow::from_milligrams_per_second(250),
                    Mass::from_milligrams(100_000),
                    SurvivalExertion::new(
                        Energy::from_nanojoules(850_000_000_000),
                        Volume::from_microliters(220),
                    ),
                )
                .with_equipment_profile(ManualOreEquipmentProfile::new(
                    CAPABILITY_ORE_PICKING_FLOW,
                    300,
                )),
            ),
        ],
    )
    .with_chemical_reactions([
        ChemicalReactionDefinition::new(
            PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
            ChemicalReactionKind::LeadPrecipitation,
            PoweredOreProcessProfile::new(
                CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
                CAPABILITY_THERMAL_BATCH,
                EnergyCarrier::Electrical,
                // Input charge heating and reaction work are currently one
                // conservative powered budget; ambient heat/offgas remains a
                // separate future physics layer.
                MassSpecificEnergy::from_nanojoules_per_milligram(1_800_000_000),
                40,
            ),
            crate::core::quantity::Temperature::from_millikelvin(1_325_000),
        ),
        ChemicalReactionDefinition::new(
            PROCESS_REDUCE_HEMATITE,
            ChemicalReactionKind::HematiteReduction,
            PoweredOreProcessProfile::new(
                CAPABILITY_OXIDE_REDUCTION_FLOW,
                CAPABILITY_THERMAL_BATCH,
                EnergyCarrier::Electrical,
                // Authored game budget including charge heating and reduction work.
                MassSpecificEnergy::from_nanojoules_per_milligram(2_700_000_000),
                40,
            ),
            crate::core::quantity::Temperature::from_millikelvin(1_325_000),
        ),
        ChemicalReactionDefinition::new(
            PROCESS_REDUCE_CASSITERITE,
            ChemicalReactionKind::TinReduction,
            PoweredOreProcessProfile::new(
                CAPABILITY_OXIDE_REDUCTION_FLOW,
                CAPABILITY_THERMAL_BATCH,
                EnergyCarrier::Electrical,
                // Conservative game work budget including charge heating and reaction work.
                MassSpecificEnergy::from_nanojoules_per_milligram(2_700_000_000),
                40,
            ),
            crate::core::quantity::Temperature::from_millikelvin(1_325_000),
        ),
    ])
}
