//! Built-in player-labor methods for primitive power generation and geological observation.

use crate::core::quantity::{Energy, Mass, Pressure, Volume};
use crate::core::time::TickSpan;
use crate::energy::EnergyCarrier;
use crate::geology::GeologicalEvidenceKind;
use crate::labor::{
    LaborRegistry, ManualPowerDefinition, ManualPowerMethodId, ProspectingDefinition,
    ProspectingEquipmentProfile, ProspectingMethodId, ProspectingSpatialResolution,
    StructuralConstructionDefinition, StructuralConstructionMethodId, SurfaceGatheringDefinition,
    SurfaceGatheringMethodId,
};
use crate::material::CommodityKey;
use crate::survival::SurvivalExertion;

use super::capabilities::{
    CAPABILITY_MANUAL_POWER_OUTPUT, CAPABILITY_TREADLE_DYNAMO_OUTPUT,
    CAPABILITY_TREADLE_POWER_OUTPUT, CAPABILITY_WALKING_WHEEL_POWER_OUTPUT,
};
use super::equipment::{
    EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER, EQUIPMENT_STONE_GEOLOGICAL_HAMMER,
    EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME, EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL,
};
use super::{
    FORM_CHIP, FORM_FOOD, FORM_LOG, FORM_LUMP, FORM_NATIVE_METAL, FORM_ORE, FORM_SCRAP,
    MATERIAL_BERRIES, MATERIAL_CASSITERITE, MATERIAL_CLAY, MATERIAL_COPPER, MATERIAL_EDIBLE_FUNGI,
    MATERIAL_FLINT, MATERIAL_GALENA, MATERIAL_GRAIN, MATERIAL_GRAPHITE, MATERIAL_HEMATITE,
    MATERIAL_HUMUS, MATERIAL_IRON, MATERIAL_LEGUMES, MATERIAL_MAGNETITE, MATERIAL_PYRITE,
    MATERIAL_QUARTZ, MATERIAL_SOIL, MATERIAL_SPENT_HUMUS, MATERIAL_SPHALERITE, MATERIAL_STONE,
    MATERIAL_TIN, MATERIAL_WILD_NUTS, MATERIAL_WILD_TUBERS, MATERIAL_WOOD, MATERIAL_ZINC,
};

pub const MANUAL_POWER_HAND_CRANK: ManualPowerMethodId = ManualPowerMethodId::new(1);
pub const SURFACE_GATHERING_HAND_COLLECT_STONE: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(1);
pub const SURFACE_GATHERING_HAND_COLLECT_TIMBER: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(2);
pub const SURFACE_GATHERING_HAND_FORAGE_BERRIES: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(3);
pub const SURFACE_GATHERING_HAND_COLLECT_CLAY: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(4);
pub const SURFACE_GATHERING_HAND_COLLECT_STONE_CHIPS: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(5);
pub const SURFACE_GATHERING_HAND_FORAGE_NUTS: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(6);
pub const SURFACE_GATHERING_HAND_COLLECT_NATIVE_COPPER: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(7);
pub const SURFACE_GATHERING_HAND_COLLECT_FLINT: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(8);
pub const SURFACE_GATHERING_HAND_DIG_TUBERS: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(9);
pub const SURFACE_GATHERING_HAND_PICK_FUNGI: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(10);
pub const SURFACE_GATHERING_HAND_COLLECT_HUMUS: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(11);
pub const SURFACE_GATHERING_HAND_COLLECT_SPENT_HUMUS: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(12);
pub const SURFACE_GATHERING_HAND_STRIP_GRAIN: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(13);
pub const SURFACE_GATHERING_HAND_PICK_LEGUMES: SurfaceGatheringMethodId =
    SurfaceGatheringMethodId::new(14);
pub const MANUAL_POWER_FOOT_TREADLE: ManualPowerMethodId = ManualPowerMethodId::new(2);
pub const MANUAL_POWER_WALKING_WHEEL: ManualPowerMethodId = ManualPowerMethodId::new(3);
pub const MANUAL_POWER_TREADLE_DYNAMO: ManualPowerMethodId = ManualPowerMethodId::new(4);
pub const PROSPECTING_FIELD_INSPECTION: ProspectingMethodId = ProspectingMethodId::new(1);
pub const PROSPECTING_DETAILED_FIELD_SURVEY: ProspectingMethodId = ProspectingMethodId::new(2);
pub const PROSPECTING_REGIONAL_RECONNAISSANCE: ProspectingMethodId = ProspectingMethodId::new(3);
pub const PROSPECTING_LOCAL_TRANSECT: ProspectingMethodId = ProspectingMethodId::new(4);
pub const PROSPECTING_INDEXED_CHANNEL_SURVEY: ProspectingMethodId = ProspectingMethodId::new(5);
pub const PROSPECTING_CHANNEL_COMPOSITE_SURVEY: ProspectingMethodId = ProspectingMethodId::new(6);
pub const PROSPECTING_SHALLOW_CORE_SURVEY: ProspectingMethodId = ProspectingMethodId::new(7);
pub const PROSPECTING_EXTENDED_CHIP_ASSAY: ProspectingMethodId = ProspectingMethodId::new(8);
pub const STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER: StructuralConstructionMethodId =
    StructuralConstructionMethodId::new(1);

/// Load material that has already been excavated, without changing its grade or form.
/// Stable method IDs are explicit because active gathering work persists them.
fn excavation_recovery_methods() -> impl Iterator<Item = SurfaceGatheringDefinition> {
    [
        (15, MATERIAL_SOIL, FORM_CHIP),
        (16, MATERIAL_COPPER, FORM_ORE),
        (17, MATERIAL_HEMATITE, FORM_ORE),
        (18, MATERIAL_CASSITERITE, FORM_ORE),
        (19, MATERIAL_SPHALERITE, FORM_ORE),
        (20, MATERIAL_MAGNETITE, FORM_ORE),
        (21, MATERIAL_GALENA, FORM_ORE),
        (22, MATERIAL_PYRITE, FORM_ORE),
        (23, MATERIAL_GRAPHITE, FORM_ORE),
        (24, MATERIAL_QUARTZ, FORM_ORE),
        (25, MATERIAL_COPPER, FORM_SCRAP),
        (26, MATERIAL_TIN, FORM_SCRAP),
        (27, MATERIAL_IRON, FORM_SCRAP),
        (28, MATERIAL_ZINC, FORM_SCRAP),
    ]
    .into_iter()
    .map(|(id, material, form)| {
        SurfaceGatheringDefinition::new(
            SurfaceGatheringMethodId::new(id),
            CommodityKey::new(material, form),
            Mass::from_milligrams(5_000_000),
            Mass::from_milligrams(1_000_000),
            TickSpan::new(20),
            SurvivalExertion::new(
                Energy::from_nanojoules(1_000_000_000_000),
                Volume::from_microliters(250),
            ),
        )
    })
}

pub(crate) fn build_labor_registry() -> LaborRegistry {
    LaborRegistry::new(
        [
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_STONE,
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(5_000_000),
                Mass::from_milligrams(1_000_000),
                TickSpan::new(30),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_200_000_000_000),
                    Volume::from_microliters(300),
                ),
            ),
            // Fallen timber still takes longer to load than loose stone, but a short first-session
            // camp haul should not monopolize the player's attention for most of an in-game hour.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_TIMBER,
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                Mass::from_milligrams(5_000_000),
                Mass::from_milligrams(1_000_000),
                TickSpan::new(40),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_200_000_000_000),
                    Volume::from_microliters(300),
                ),
            ),
            // Foraging is deliberate search-and-pick work, but an ordinary half-kilogram ration
            // should be a short opening action rather than several minutes of exclusive waiting.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_FORAGE_BERRIES,
                CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD),
                Mass::from_milligrams(1_000_000),
                Mass::from_milligrams(500_000),
                TickSpan::new(40),
                SurvivalExertion::new(
                    Energy::from_nanojoules(900_000_000_000),
                    Volume::from_microliters(220),
                ),
            ),
            // Exposed clay-rich earth remains a low-tech hand-collected root for later pottery and
            // binder work. Keep it distinct from stone so authored loose-earth sources cannot be
            // collected accidentally through a rock-scavenging action.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_CLAY,
                CommodityKey::new(MATERIAL_CLAY, FORM_LUMP),
                Mass::from_milligrams(5_000_000),
                Mass::from_milligrams(1_000_000),
                TickSpan::new(35),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_000_000_000_000),
                    Volume::from_microliters(260),
                ),
            ),
            // Excavation already performed the hard fragmentation work. Recovering a local chip
            // pile is faster than collecting intact loose stone, but remains explicit player
            // attention and preserves the fragmented commodity instead of reforming it into lumps.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_STONE_CHIPS,
                CommodityKey::new(MATERIAL_STONE, FORM_CHIP),
                Mass::from_milligrams(5_000_000),
                Mass::from_milligrams(1_000_000),
                TickSpan::new(20),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_000_000_000_000),
                    Volume::from_microliters(250),
                ),
            ),
            // Protein-rich nuts ask for slightly more foraging attention than berries and
            // can be deliberately secured for later trips instead of harvested by default.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_FORAGE_NUTS,
                CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
                Mass::from_milligrams(500_000),
                Mass::from_milligrams(250_000),
                TickSpan::new(55),
                SurvivalExertion::new(
                    Energy::from_nanojoules(850_000_000_000),
                    Volume::from_microliters(230),
                ),
            ),
            // Exposed native-metal float is a bounded cold-working foothold,
            // not a multi-kilogram smelting reserve. Hand picking is timed.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_NATIVE_COPPER,
                CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL),
                Mass::from_milligrams(100_000),
                Mass::from_milligrams(20_000),
                TickSpan::new(12),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_200_000_000_000),
                    Volume::from_microliters(300),
                ),
            ),
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_FLINT,
                CommodityKey::new(MATERIAL_FLINT, FORM_LUMP),
                Mass::from_milligrams(1_000_000),
                Mass::from_milligrams(300_000),
                TickSpan::new(24),
                SurvivalExertion::new(
                    Energy::from_nanojoules(900_000_000_000),
                    Volume::from_microliters(220),
                ),
            ),
            // Tubers have to be dug out of their rooted pockets: slow,
            // strenuous harvest, but much more durable food than fungi.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_DIG_TUBERS,
                CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_FOOD),
                Mass::from_milligrams(750_000),
                Mass::from_milligrams(250_000),
                TickSpan::new(80),
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_500_000_000_000),
                    Volume::from_microliters(380),
                ),
            ),
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_PICK_FUNGI,
                CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_FOOD),
                Mass::from_milligrams(500_000),
                Mass::from_milligrams(200_000),
                TickSpan::new(32),
                SurvivalExertion::new(
                    Energy::from_nanojoules(700_000_000_000),
                    Volume::from_microliters(180),
                ),
            ),
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_HUMUS,
                CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP),
                Mass::from_milligrams(1_000_000),
                Mass::from_milligrams(250_000),
                TickSpan::new(35),
                SurvivalExertion::new(
                    Energy::from_nanojoules(700_000_000_000),
                    Volume::from_microliters(180),
                ),
            ),
            // Dry seed heads and pods are finite harvested food. Stripping and
            // shelling trade more attention for portable, low-moisture staples.
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_STRIP_GRAIN,
                CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD),
                Mass::from_milligrams(500_000),
                Mass::from_milligrams(100_000),
                TickSpan::new(45),
                SurvivalExertion::new(
                    Energy::from_nanojoules(700_000_000_000),
                    Volume::from_microliters(180),
                ),
            ),
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_PICK_LEGUMES,
                CommodityKey::new(MATERIAL_LEGUMES, FORM_FOOD),
                Mass::from_milligrams(500_000),
                Mass::from_milligrams(100_000),
                TickSpan::new(55),
                SurvivalExertion::new(
                    Energy::from_nanojoules(750_000_000_000),
                    Volume::from_microliters(200),
                ),
            ),
            SurfaceGatheringDefinition::new(
                SURFACE_GATHERING_HAND_COLLECT_SPENT_HUMUS,
                CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP),
                Mass::from_milligrams(1_000_000),
                Mass::from_milligrams(250_000),
                TickSpan::new(35),
                SurvivalExertion::new(
                    Energy::from_nanojoules(700_000_000_000),
                    Volume::from_microliters(180),
                ),
            ),
        ]
        .into_iter()
        .chain(excavation_recovery_methods()),
        [
            ManualPowerDefinition::new(
                MANUAL_POWER_HAND_CRANK,
                CAPABILITY_MANUAL_POWER_OUTPUT,
                EnergyCarrier::Mechanical,
                200_000,
                25,
                SurvivalExertion::new(
                    Energy::from_nanojoules(3_000_000_000_000),
                    Volume::from_microliters(350),
                ),
            ),
            // The first ordinary electrical route stays direct player work. The equipment's
            // capability is electrical output after generator losses; the lower metabolic
            // efficiency captures the additional conversion penalty relative to a direct treadle.
            ManualPowerDefinition::new(
                MANUAL_POWER_TREADLE_DYNAMO,
                CAPABILITY_TREADLE_DYNAMO_OUTPUT,
                EnergyCarrier::Electrical,
                180_000,
                20,
                SurvivalExertion::new(
                    Energy::from_nanojoules(3_000_000_000_000),
                    Volume::from_microliters(420),
                ),
            ),
            ManualPowerDefinition::new(
                MANUAL_POWER_FOOT_TREADLE,
                CAPABILITY_TREADLE_POWER_OUTPUT,
                EnergyCarrier::Mechanical,
                230_000,
                15,
                SurvivalExertion::new(
                    Energy::from_nanojoules(3_000_000_000_000),
                    Volume::from_microliters(400),
                ),
            ),
            ManualPowerDefinition::new(
                MANUAL_POWER_WALKING_WHEEL,
                CAPABILITY_WALKING_WHEEL_POWER_OUTPUT,
                EnergyCarrier::Mechanical,
                260_000,
                10,
                SurvivalExertion::new(
                    Energy::from_nanojoules(3_000_000_000_000),
                    Volume::from_microliters(400),
                ),
            ),
        ],
        [
            // Prospecting is active player attention. Broad reconnaissance and transects are
            // compressed so repeated localization does not dominate the extraction they unlock;
            // their higher per-tick exertion preserves the same total physical work. Hand and
            // channel sampling retain deliberate timing/wear costs, while specialist machinery
            // can trade capital and service obligations for faster, tighter local evidence.
            ProspectingDefinition::new(
                PROSPECTING_FIELD_INSPECTION,
                GeologicalEvidenceKind::SurfaceExposure,
                // One-point visual inspection is the quick local check. A four-voxel transect
                // takes longer in exchange for broader coverage and tighter abundance evidence,
                // while repeated point work can still justify an indexed-channel investment.
                TickSpan::new(10),
                1,
                150_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_000_000_000_000),
                    Volume::from_microliters(250),
                ),
            ),
            ProspectingDefinition::new_with_equipment(
                PROSPECTING_DETAILED_FIELD_SURVEY,
                GeologicalEvidenceKind::ExcavationSample,
                TickSpan::new(24),
                1,
                25_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_300_000_000_000),
                    Volume::from_microliters(320),
                ),
                ProspectingEquipmentProfile::new(EQUIPMENT_STONE_GEOLOGICAL_HAMMER, 240)
                    .with_alternative(EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER, 120),
            )
            .with_excavation_hardness_resolution(Pressure::from_pascals(50_000_000))
            // Hand sampling gives a useful local scale but cannot resolve a capital-investment
            // crossover hidden inside a five-kilogram band. Drilling remains the precision route.
            .with_resource_mass_resolution(Mass::from_milligrams(5_000_000)),
            // When a coarse sample suggests a marginal seam, the actor can spend more labor
            // and consumable hammer life on a focused local assay before fabricating a heavy
            // extraction tool. Unlike an indexed channel pass it studies only one location;
            // unlike the tripod core, it requires no new machine capital.
            ProspectingDefinition::new_with_equipment(
                PROSPECTING_EXTENDED_CHIP_ASSAY,
                GeologicalEvidenceKind::ExcavationSample,
                TickSpan::new(60),
                1,
                25_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_500_000_000_000),
                    Volume::from_microliters(380),
                ),
                ProspectingEquipmentProfile::new(EQUIPMENT_STONE_GEOLOGICAL_HAMMER, 300)
                    .with_alternative(EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER, 180),
            )
            .with_excavation_hardness_resolution(Pressure::from_pascals(50_000_000))
            .with_resource_mass_resolution(Mass::from_milligrams(1_000_000)),
            ProspectingDefinition::new(
                PROSPECTING_REGIONAL_RECONNAISSANCE,
                GeologicalEvidenceKind::LooseIndicator,
                TickSpan::new(48),
                16,
                250_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(800_000_000_000),
                    Volume::from_microliters(200),
                ),
            ),
            ProspectingDefinition::new(
                PROSPECTING_LOCAL_TRANSECT,
                GeologicalEvidenceKind::SurfaceExposure,
                TickSpan::new(12),
                4,
                75_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(2_200_000_000_000),
                    Volume::from_microliters(600),
                ),
            ),
            ProspectingDefinition::new_with_equipment(
                PROSPECTING_INDEXED_CHANNEL_SURVEY,
                GeologicalEvidenceKind::ExcavationSample,
                // Copper reinforcement turns repeated point-by-point sampling into an indexed
                // channel pass. Keep it slower than one detailed point sample, but fast enough
                // that a multi-site campaign can repay the reinforcement in player attention.
                TickSpan::new(30),
                4,
                25_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_560_000_000_000),
                    Volume::from_microliters(420),
                ),
                ProspectingEquipmentProfile::new(
                    EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER,
                    360,
                ),
            )
            .with_spatial_resolution(ProspectingSpatialResolution::PerVoxel)
            .with_excavation_hardness_resolution(Pressure::from_pascals(50_000_000))
            // Indexed copper tooling earns more than fewer separate point visits: it also
            // reveals trace seams that a coarse hand sample reports only as 0..5 kg. The
            // quarter-kilogram core result remains the highest-fidelity local evidence.
            .with_resource_mass_resolution(Mass::from_milligrams(1_000_000)),
            // A gridded sampling frame buys a different information product rather than replacing
            // the geological hammer. It screens a broader exposure with tighter abundance
            // uncertainty but produces one composite observation with no hardness or resource-scale
            // estimate. Promising regions still need localized work before extraction planning.
            ProspectingDefinition::new_with_equipment(
                PROSPECTING_CHANNEL_COMPOSITE_SURVEY,
                GeologicalEvidenceKind::ChannelComposite,
                TickSpan::new(36),
                16,
                12_500,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_600_000_000_000),
                    Volume::from_microliters(450),
                ),
                ProspectingEquipmentProfile::new(EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME, 160),
            ),
            // The tripod core drill is a capital-gated local confirmation tool. Its flywheel makes
            // one prepared sample faster than hand excavation, while one-voxel coverage prevents
            // it from replacing broad reconnaissance or channel screening. High per-tick bit wear
            // preserves a real service cost across repeated precision work.
            ProspectingDefinition::new_with_equipment(
                PROSPECTING_SHALLOW_CORE_SURVEY,
                GeologicalEvidenceKind::CoreSample,
                TickSpan::new(12),
                1,
                8_000,
                SurvivalExertion::new(
                    Energy::from_nanojoules(1_800_000_000_000),
                    Volume::from_microliters(520),
                ),
                ProspectingEquipmentProfile::new(EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL, 1_500),
            )
            .with_excavation_hardness_resolution(Pressure::from_pascals(20_000_000))
            .with_resource_mass_resolution(Mass::from_milligrams(250_000)),
        ],
        [StructuralConstructionDefinition::new(
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
            Mass::from_milligrams(10_000_000),
            TickSpan::new(100),
            SurvivalExertion::new(
                Energy::from_nanojoules(1_500_000_000_000),
                Volume::from_microliters(350),
            ),
        )],
    )
}

#[cfg(test)]
pub(super) fn empty_labor_registry() -> LaborRegistry {
    LaborRegistry::new(
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
        std::iter::empty(),
    )
}
