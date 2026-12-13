//! Defines built-in materials, forms, and commodities.

use crate::core::quantity::Temperature;
use crate::material::{
    CommodityKey, FormDefinition, FormId, FusionProperties, MaterialDefinition,
    MaterialFormCohesion, MaterialId, MaterialPhase, MaterialProperties, MaterialRegistry,
    ParticleSizeStatePolicy, StructuralProperties, ThermalProperties,
};

pub const MATERIAL_WOOD: MaterialId = MaterialId::new(1);
pub const MATERIAL_COPPER: MaterialId = MaterialId::new(3);
pub const MATERIAL_SLAG: MaterialId = MaterialId::new(4);
pub const MATERIAL_WATER: MaterialId = MaterialId::new(5);
pub const MATERIAL_GRAIN: MaterialId = MaterialId::new(6);
pub const MATERIAL_BERRIES: MaterialId = MaterialId::new(7);
pub const MATERIAL_MEAT: MaterialId = MaterialId::new(8);
pub const MATERIAL_STONE: MaterialId = MaterialId::new(9);
pub const MATERIAL_CLAY: MaterialId = MaterialId::new(10);
pub const MATERIAL_LEGUMES: MaterialId = MaterialId::new(11);
pub const MATERIAL_WILD_NUTS: MaterialId = MaterialId::new(12);
pub const MATERIAL_IRON: MaterialId = MaterialId::new(13);
pub const MATERIAL_TIN: MaterialId = MaterialId::new(14);
pub const MATERIAL_ZINC: MaterialId = MaterialId::new(15);
/// Iron oxide, Fe2O3; requires chemical reduction to yield iron.
pub const MATERIAL_HEMATITE: MaterialId = MaterialId::new(16);
/// Tin oxide, SnO2; not elemental tin.
pub const MATERIAL_CASSITERITE: MaterialId = MaterialId::new(17);
/// Zinc sulfide, ZnS; chemical reduction/roasting is not generic melting.
pub const MATERIAL_SPHALERITE: MaterialId = MaterialId::new(18);
pub const MATERIAL_MAGNETITE: MaterialId = MaterialId::new(19);
pub const MATERIAL_GALENA: MaterialId = MaterialId::new(20);
pub const MATERIAL_PYRITE: MaterialId = MaterialId::new(21);
pub const MATERIAL_GRAPHITE: MaterialId = MaterialId::new(22);
pub const MATERIAL_QUARTZ: MaterialId = MaterialId::new(23);
pub const MATERIAL_LEAD: MaterialId = MaterialId::new(24);
/// Iron sulfide matte (FeS), recovered from iron precipitation of galena.
pub const MATERIAL_IRON_SULFIDE: MaterialId = MaterialId::new(25);
/// Siliceous knappable nodules, distinct from undifferentiated construction stone.
pub const MATERIAL_FLINT: MaterialId = MaterialId::new(26);
/// Starchy wild underground storage organs, hand-dug from finite living crowns.
pub const MATERIAL_WILD_TUBERS: MaterialId = MaterialId::new(27);
/// Edible woodland fruiting bodies, separate from the rooted shrub crop.
pub const MATERIAL_EDIBLE_FUNGI: MaterialId = MaterialId::new(28);
/// Weathered mineral soil including its pore space, distinct from clay feedstock or bedrock.
pub const MATERIAL_SOIL: MaterialId = MaterialId::new(29);
/// Decomposed organic residue, physically distinct from mineral soil.
pub const MATERIAL_HUMUS: MaterialId = MaterialId::new(30);
/// Organic residue after its modeled available mineral fraction is removed.
pub const MATERIAL_SPENT_HUMUS: MaterialId = MaterialId::new(31);
/// Carbon monoxide retained as chemical exhaust, never as breathable air.
pub const MATERIAL_CARBON_MONOXIDE: MaterialId = MaterialId::new(32);
pub(crate) const COPPER_MELTING_POINT: Temperature = Temperature::from_millikelvin(1_357_770);
pub(crate) const IRON_MELTING_POINT: Temperature = Temperature::from_millikelvin(1_811_000);
pub(crate) const TIN_MELTING_POINT: Temperature = Temperature::from_millikelvin(505_080);
pub(crate) const ZINC_MELTING_POINT: Temperature = Temperature::from_millikelvin(692_680);
pub(crate) const WATER_MELTING_POINT: Temperature = Temperature::from_millikelvin(273_150);
pub(crate) const WATER_LATENT_HEAT_OF_FUSION_J_PER_KG: u32 = 333_550;

pub const FORM_LOG: FormId = FormId::new(1);
pub const FORM_LUMP: FormId = FormId::new(2);
pub const FORM_ORE: FormId = FormId::new(3);
pub const FORM_CONCENTRATE: FormId = FormId::new(4);
pub const FORM_INGOT: FormId = FormId::new(5);
pub const FORM_MOLTEN: FormId = FormId::new(6);
pub const FORM_CRUSHED: FormId = FormId::new(7);
pub const FORM_FOOD: FormId = FormId::new(8);
pub const FORM_TOOL: FormId = FormId::new(9);
pub const FORM_CHIP: FormId = FormId::new(10);
pub const FORM_HANDLE: FormId = FormId::new(11);
pub const FORM_FLYWHEEL: FormId = FormId::new(12);
pub const FORM_REINFORCEMENT: FormId = FormId::new(13);
pub const FORM_NATIVE_METAL: FormId = FormId::new(14);
pub const FORM_SCRAP: FormId = FormId::new(15);
pub const FORM_TAILINGS: FormId = FormId::new(16);
pub const FORM_BOARD: FormId = FormId::new(17);
pub const FORM_CHEST_BODY: FormId = FormId::new(18);
pub const FORM_DOUBLE_WALL_CHEST_BODY: FormId = FormId::new(19);
pub const FORM_BULK_CRATE_BODY: FormId = FormId::new(20);
pub const FORM_INSULATED_PANTRY_BODY: FormId = FormId::new(21);
pub const FORM_ROUGH_BOX_BODY: FormId = FormId::new(22);
pub const FORM_STONE_CROCK_BODY: FormId = FormId::new(23);
pub const FORM_SCREEN_PLATE: FormId = FormId::new(24);
pub const FORM_SAW_BLADE: FormId = FormId::new(25);
pub const FORM_TIMBER_RIDDLE_PANEL: FormId = FormId::new(26);
pub const FORM_EXHAUSTED_TAILINGS: FormId = FormId::new(27);
pub const FORM_DRILL_BIT: FormId = FormId::new(28);
pub const FORM_GRINDSTONE_WHEEL: FormId = FormId::new(29);
pub const FORM_ELECTRICAL_WINDING: FormId = FormId::new(30);
pub const FORM_DRAWPLATE: FormId = FormId::new(31);
pub const FORM_PACKED_CLAY_BINDER: FormId = FormId::new(32);
pub const FORM_CRUSHER_JAW_FACE: FormId = FormId::new(33);
pub const FORM_CRUSHER_BLOCK: FormId = FormId::new(34);
pub const FORM_BLOCK: FormId = FormId::new(35);
pub const FORM_MATTE: FormId = FormId::new(36);
pub const FORM_GREENWARE_CROCK: FormId = FormId::new(37);
pub const FORM_FIRED_CROCK: FormId = FormId::new(38);
pub const FORM_GREENWARE_INGOT_MOLD: FormId = FormId::new(39);
pub const FORM_FIRED_INGOT_MOLD: FormId = FormId::new(40);
/// Hand-selected staples held for winter use, distinct from fresh forage.
pub const FORM_WINTER_PROVISIONS: FormId = FormId::new(41);
pub const FORM_CAPTURED_GAS: FormId = FormId::new(42);
pub const FORM_REDUCED_BLOOM: FormId = FormId::new(43);
pub const FORM_BEDDING_TRAY: FormId = FormId::new(44);
pub const FORM_SORTED_FORAGE: FormId = FormId::new(45);
pub const FORM_COOKED_FOOD: FormId = FormId::new(46);
pub const FORM_TRAVEL_CROCK_BODY: FormId = FormId::new(47);
pub const FORM_COOKED_SORTED_FORAGE: FormId = FormId::new(48);
pub const FORM_RAIN_BASIN_BODY: FormId = FormId::new(49);

fn consolidated_form(id: FormId, name: &'static str) -> FormDefinition {
    FormDefinition::new(
        id,
        name,
        MaterialPhase::Solid,
        ParticleSizeStatePolicy::Untracked,
        MaterialFormCohesion::Consolidated,
    )
}

fn loose_form(
    id: FormId,
    name: &'static str,
    phase: MaterialPhase,
    particle_size_policy: ParticleSizeStatePolicy,
) -> FormDefinition {
    FormDefinition::new(
        id,
        name,
        phase,
        particle_size_policy,
        MaterialFormCohesion::Loose,
    )
}

pub(crate) fn build_material_registry() -> MaterialRegistry {
    let mut registry = MaterialRegistry::new();
    register_forms(&mut registry);
    register_materials(&mut registry);
    register_commodities(&mut registry);
    registry
}

fn register_forms(registry: &mut MaterialRegistry) {
    for definition in [
        consolidated_form(FORM_LOG, "log"),
        loose_form(
            FORM_FOOD,
            "food",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_WINTER_PROVISIONS,
            "winter provisions",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_SORTED_FORAGE,
            "sorted fresh forage",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_COOKED_FOOD,
            "cooked food",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_COOKED_SORTED_FORAGE,
            "cooked sorted forage",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        consolidated_form(FORM_TOOL, "tool"),
        loose_form(
            FORM_CHIP,
            "chip",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        )
        .as_residual(),
        consolidated_form(FORM_HANDLE, "handle"),
        consolidated_form(FORM_BOARD, "board"),
        consolidated_form(FORM_BEDDING_TRAY, "chip-filled bedding tray"),
        consolidated_form(FORM_CHEST_BODY, "timber chest body"),
        consolidated_form(FORM_DOUBLE_WALL_CHEST_BODY, "double-wall timber chest body"),
        consolidated_form(FORM_BULK_CRATE_BODY, "bulk timber crate body"),
        consolidated_form(FORM_INSULATED_PANTRY_BODY, "insulated timber pantry body"),
        consolidated_form(FORM_ROUGH_BOX_BODY, "rough timber field box body"),
        consolidated_form(FORM_STONE_CROCK_BODY, "carved stone provisions crock body"),
        consolidated_form(FORM_TRAVEL_CROCK_BODY, "carved stone travel crock body"),
        consolidated_form(FORM_RAIN_BASIN_BODY, "carved stone rain basin body"),
        consolidated_form(FORM_GREENWARE_CROCK, "dry clay greenware crock"),
        consolidated_form(FORM_FIRED_CROCK, "fired ceramic crock"),
        consolidated_form(FORM_GREENWARE_INGOT_MOLD, "dry clay ingot-mold greenware"),
        consolidated_form(FORM_FIRED_INGOT_MOLD, "fired ceramic ingot mold"),
        consolidated_form(FORM_SCREEN_PLATE, "perforated sizing screen plate"),
        consolidated_form(FORM_SAW_BLADE, "toothed frame-saw blade"),
        consolidated_form(FORM_TIMBER_RIDDLE_PANEL, "timber riddle panel"),
        consolidated_form(FORM_DRILL_BIT, "knapped rotary drill bit"),
        consolidated_form(FORM_GRINDSTONE_WHEEL, "abrasive grindstone wheel"),
        consolidated_form(FORM_ELECTRICAL_WINDING, "electrical winding"),
        consolidated_form(FORM_DRAWPLATE, "polished stone drawplate"),
        consolidated_form(FORM_PACKED_CLAY_BINDER, "packed clay binder"),
        consolidated_form(FORM_CRUSHER_JAW_FACE, "crusher jaw face"),
        consolidated_form(FORM_CRUSHER_BLOCK, "crusher structural block"),
        consolidated_form(FORM_BLOCK, "solid block"),
        consolidated_form(FORM_FLYWHEEL, "flywheel"),
        consolidated_form(FORM_REINFORCEMENT, "reinforcement"),
        loose_form(
            FORM_NATIVE_METAL,
            "native metal",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_SCRAP,
            "scrap",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        )
        .as_residual(),
        consolidated_form(FORM_LUMP, "lump"),
        // Ore lumps excavated from a solid world block are loose material.
        // The block carries rock cohesion; extracted ore needs no extra
        // shaping step before canonical crushing and particle-size tracking.
        loose_form(
            FORM_ORE,
            "ore",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_CONCENTRATE,
            "concentrate",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Required,
        ),
        consolidated_form(FORM_INGOT, "ingot"),
        loose_form(
            FORM_MATTE,
            "sulfide matte",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        )
        .as_residual(),
        loose_form(
            FORM_REDUCED_BLOOM,
            "reduced bloom",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_CAPTURED_GAS,
            "captured gas",
            MaterialPhase::Gas,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_MOLTEN,
            "molten",
            MaterialPhase::Liquid,
            ParticleSizeStatePolicy::Untracked,
        ),
        loose_form(
            FORM_CRUSHED,
            "crushed",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Required,
        ),
        loose_form(
            FORM_TAILINGS,
            "tailings",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Required,
        )
        .as_residual(),
        loose_form(
            FORM_EXHAUSTED_TAILINGS,
            "exhausted tailings",
            MaterialPhase::Solid,
            ParticleSizeStatePolicy::Required,
        )
        .as_residual(),
    ] {
        registry.register_form(definition);
    }
}

fn register_materials(registry: &mut MaterialRegistry) {
    for definition in [
        MaterialDefinition::new(
            MATERIAL_WOOD,
            "wood",
            MaterialProperties::new(
                650,
                ThermalProperties::new(1_700, None),
                Some(StructuralProperties::new(40_000, 70_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_COPPER,
            "copper",
            MaterialProperties::new(
                8_960,
                ThermalProperties::new(
                    385,
                    Some(FusionProperties::new(COPPER_MELTING_POINT, 205_000)),
                ),
                Some(StructuralProperties::new(70_000, 210_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_IRON,
            "iron",
            MaterialProperties::new(
                7_870,
                ThermalProperties::new(
                    449,
                    Some(FusionProperties::new(IRON_MELTING_POINT, 247_000)),
                ),
                Some(StructuralProperties::new(250_000, 200_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_TIN,
            "tin",
            MaterialProperties::new(
                7_310,
                ThermalProperties::new(227, Some(FusionProperties::new(TIN_MELTING_POINT, 59_000))),
                Some(StructuralProperties::new(15_000, 50_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_ZINC,
            "zinc",
            MaterialProperties::new(
                7_140,
                ThermalProperties::new(
                    388,
                    Some(FusionProperties::new(ZINC_MELTING_POINT, 112_000)),
                ),
                Some(StructuralProperties::new(37_000, 108_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_HEMATITE,
            "hematite (Fe2O3)",
            MaterialProperties::new(
                5_260,
                ThermalProperties::new(650, None),
                Some(StructuralProperties::new(160_000, 15_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_CASSITERITE,
            "cassiterite (SnO2)",
            MaterialProperties::new(
                6_900,
                ThermalProperties::new(410, None),
                Some(StructuralProperties::new(250_000, 20_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_SPHALERITE,
            "sphalerite (ZnS)",
            MaterialProperties::new(
                4_100,
                ThermalProperties::new(520, None),
                Some(StructuralProperties::new(110_000, 15_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_MAGNETITE,
            "magnetite (Fe3O4)",
            MaterialProperties::new(
                5_150,
                ThermalProperties::new(670, None),
                Some(StructuralProperties::new(180_000, 14_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_GALENA,
            "galena (PbS)",
            MaterialProperties::new(
                7_600,
                ThermalProperties::new(230, None),
                Some(StructuralProperties::new(55_000, 7_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_PYRITE,
            "pyrite (FeS2)",
            MaterialProperties::new(
                5_010,
                ThermalProperties::new(520, None),
                Some(StructuralProperties::new(135_000, 15_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_GRAPHITE,
            "natural graphite (C)",
            MaterialProperties::new(
                2_260,
                ThermalProperties::new(710, None),
                Some(StructuralProperties::new(30_000, 6_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_QUARTZ,
            "quartz (SiO2)",
            MaterialProperties::new(
                2_650,
                ThermalProperties::new(740, None),
                Some(StructuralProperties::new(250_000, 18_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_LEAD,
            "lead",
            MaterialProperties::new(
                11_340,
                ThermalProperties::new(
                    128,
                    Some(FusionProperties::new(
                        Temperature::from_millikelvin(600_610),
                        24_500,
                    )),
                ),
                Some(StructuralProperties::new(18_000, 12_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_IRON_SULFIDE,
            "iron sulfide (FeS)",
            MaterialProperties::new(
                4_840,
                ThermalProperties::new(570, None),
                Some(StructuralProperties::new(65_000, 7_000)),
            ),
        )
        .as_residual(),
        // Nominal reference density only; no gas volume or pressure solver uses it.
        MaterialDefinition::new(
            MATERIAL_CARBON_MONOXIDE,
            "carbon monoxide (CO)",
            MaterialProperties::new(1, ThermalProperties::new(1_040, None), None),
        )
        .as_residual(),
        MaterialDefinition::new(
            MATERIAL_SLAG,
            "slag",
            MaterialProperties::new(2_700, ThermalProperties::new(900, None), None),
        )
        .as_residual(),
        MaterialDefinition::new(
            MATERIAL_WATER,
            "water",
            MaterialProperties::new(
                1_000,
                ThermalProperties::new(
                    4_184,
                    Some(FusionProperties::new(
                        WATER_MELTING_POINT,
                        WATER_LATENT_HEAT_OF_FUSION_J_PER_KG,
                    )),
                ),
                None,
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_GRAIN,
            "grain",
            MaterialProperties::new(750, ThermalProperties::new(1_500, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_BERRIES,
            "berries",
            MaterialProperties::new(1_000, ThermalProperties::new(3_800, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_MEAT,
            "meat",
            MaterialProperties::new(1_050, ThermalProperties::new(3_300, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_STONE,
            "stone",
            MaterialProperties::new(
                2_650,
                ThermalProperties::new(800, None),
                Some(StructuralProperties::new(100_000, 10_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_FLINT,
            "flint",
            MaterialProperties::new(
                2_600,
                ThermalProperties::new(800, None),
                Some(StructuralProperties::new(120_000, 12_000)),
            ),
        ),
        MaterialDefinition::new(
            MATERIAL_CLAY,
            "clay",
            MaterialProperties::new(1_900, ThermalProperties::new(900, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_LEGUMES,
            "dry edible legumes",
            MaterialProperties::new(800, ThermalProperties::new(1_600, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_WILD_NUTS,
            "wild nuts",
            MaterialProperties::new(650, ThermalProperties::new(1_800, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_WILD_TUBERS,
            "wild tubers",
            MaterialProperties::new(1_030, ThermalProperties::new(3_300, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_EDIBLE_FUNGI,
            "edible woodland fungi",
            MaterialProperties::new(980, ThermalProperties::new(3_700, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_SOIL,
            "weathered soil",
            MaterialProperties::new(1_450, ThermalProperties::new(900, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_HUMUS,
            "organic humus",
            MaterialProperties::new(500, ThermalProperties::new(1_500, None), None),
        ),
        MaterialDefinition::new(
            MATERIAL_SPENT_HUMUS,
            "mineral-depleted humus",
            MaterialProperties::new(500, ThermalProperties::new(1_500, None), None),
        ),
    ] {
        registry.register_material(definition);
    }
}

fn register_commodities(registry: &mut MaterialRegistry) {
    for (commodity, name) in [
        (CommodityKey::new(MATERIAL_WOOD, FORM_LOG), "timber log"),
        (CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE), "wood handle"),
        (CommodityKey::new(MATERIAL_WOOD, FORM_BOARD), "timber board"),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
            "timber chest body",
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_DOUBLE_WALL_CHEST_BODY),
            "double-wall timber chest body",
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
            "bulk timber crate body",
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_INSULATED_PANTRY_BODY),
            "insulated timber pantry body",
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
            "rough timber field box body",
        ),
        (CommodityKey::new(MATERIAL_WOOD, FORM_CHIP), "wood chips"),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_BEDDING_TRAY),
            "chip-filled bedding tray",
        ),
        (CommodityKey::new(MATERIAL_WOOD, FORM_SCRAP), "wood scrap"),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_TIMBER_RIDDLE_PANEL),
            "timber riddle panel",
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
            "timber flywheel",
        ),
        (CommodityKey::new(MATERIAL_COPPER, FORM_ORE), "copper ore"),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED),
            "crushed copper ore",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_CONCENTRATE),
            "copper concentrate",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_INGOT),
            "copper ingot",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_MOLTEN),
            "molten copper",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
            "copper reinforcement",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_SCREEN_PLATE),
            "copper sizing screen plate",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_SAW_BLADE),
            "copper frame-saw blade",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
            "copper conductor winding",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_NATIVE_METAL),
            "native copper",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_SCRAP),
            "copper scrap",
        ),
        (
            CommodityKey::new(MATERIAL_COPPER, FORM_CHIP),
            "copper chips",
        ),
        (
            CommodityKey::new(MATERIAL_IRON, FORM_REDUCED_BLOOM),
            "direct-reduced iron bloom",
        ),
        (CommodityKey::new(MATERIAL_IRON, FORM_INGOT), "iron ingot"),
        (
            CommodityKey::new(MATERIAL_IRON, FORM_BLOCK),
            "iron structural block",
        ),
        (CommodityKey::new(MATERIAL_IRON, FORM_SCRAP), "iron scrap"),
        (CommodityKey::new(MATERIAL_IRON, FORM_CHIP), "iron chips"),
        (
            CommodityKey::new(MATERIAL_IRON, FORM_TOOL),
            "finished iron pick head",
        ),
        (CommodityKey::new(MATERIAL_IRON, FORM_MOLTEN), "molten iron"),
        (CommodityKey::new(MATERIAL_TIN, FORM_INGOT), "tin ingot"),
        (
            CommodityKey::new(MATERIAL_TIN, FORM_BLOCK),
            "tin plate stock",
        ),
        (CommodityKey::new(MATERIAL_TIN, FORM_SCRAP), "tin scrap"),
        (CommodityKey::new(MATERIAL_TIN, FORM_CHIP), "tin chips"),
        (CommodityKey::new(MATERIAL_TIN, FORM_MOLTEN), "molten tin"),
        (CommodityKey::new(MATERIAL_ZINC, FORM_INGOT), "zinc ingot"),
        (
            CommodityKey::new(MATERIAL_ZINC, FORM_BLOCK),
            "zinc plate stock",
        ),
        (CommodityKey::new(MATERIAL_ZINC, FORM_SCRAP), "zinc scrap"),
        (CommodityKey::new(MATERIAL_ZINC, FORM_CHIP), "zinc chips"),
        (CommodityKey::new(MATERIAL_ZINC, FORM_MOLTEN), "molten zinc"),
        (
            CommodityKey::new(MATERIAL_HEMATITE, FORM_ORE),
            "hematite ore",
        ),
        (
            CommodityKey::new(MATERIAL_HEMATITE, FORM_CRUSHED),
            "crushed hematite",
        ),
        (
            CommodityKey::new(MATERIAL_HEMATITE, FORM_CONCENTRATE),
            "hematite dry-density concentrate",
        ),
        (
            CommodityKey::new(MATERIAL_HEMATITE, FORM_TAILINGS),
            "hematite dressing tailings",
        ),
        (
            CommodityKey::new(MATERIAL_HEMATITE, FORM_EXHAUSTED_TAILINGS),
            "exhausted hematite dressing tailings",
        ),
        (
            CommodityKey::new(MATERIAL_CASSITERITE, FORM_ORE),
            "cassiterite ore",
        ),
        (
            CommodityKey::new(MATERIAL_CASSITERITE, FORM_CRUSHED),
            "crushed cassiterite",
        ),
        (
            CommodityKey::new(MATERIAL_CASSITERITE, FORM_CONCENTRATE),
            "cassiterite gravity concentrate",
        ),
        (
            CommodityKey::new(MATERIAL_CASSITERITE, FORM_TAILINGS),
            "cassiterite dressing tailings",
        ),
        (
            CommodityKey::new(MATERIAL_SPHALERITE, FORM_ORE),
            "sphalerite ore",
        ),
        (
            CommodityKey::new(MATERIAL_SPHALERITE, FORM_CRUSHED),
            "crushed sphalerite",
        ),
        (
            CommodityKey::new(MATERIAL_MAGNETITE, FORM_ORE),
            "magnetite ore",
        ),
        (
            CommodityKey::new(MATERIAL_MAGNETITE, FORM_CRUSHED),
            "crushed magnetite",
        ),
        (
            CommodityKey::new(MATERIAL_MAGNETITE, FORM_CONCENTRATE),
            "magnetite magnetic concentrate",
        ),
        (
            CommodityKey::new(MATERIAL_MAGNETITE, FORM_TAILINGS),
            "magnetite dressing tailings",
        ),
        (CommodityKey::new(MATERIAL_GALENA, FORM_ORE), "galena ore"),
        (
            CommodityKey::new(MATERIAL_GALENA, FORM_CRUSHED),
            "crushed galena",
        ),
        (
            CommodityKey::new(MATERIAL_GALENA, FORM_CONCENTRATE),
            "galena gravity concentrate",
        ),
        (CommodityKey::new(MATERIAL_PYRITE, FORM_ORE), "pyrite ore"),
        (
            CommodityKey::new(MATERIAL_PYRITE, FORM_CRUSHED),
            "crushed pyrite",
        ),
        (
            CommodityKey::new(MATERIAL_GRAPHITE, FORM_ORE),
            "graphite ore",
        ),
        (
            CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
            "graphite refractory block",
        ),
        (
            CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP),
            "graphite chips",
        ),
        (
            CommodityKey::new(MATERIAL_GRAPHITE, FORM_CRUSHED),
            "crushed graphite",
        ),
        (CommodityKey::new(MATERIAL_LEAD, FORM_MOLTEN), "molten lead"),
        (CommodityKey::new(MATERIAL_LEAD, FORM_INGOT), "lead ingot"),
        (CommodityKey::new(MATERIAL_LEAD, FORM_SCRAP), "lead scrap"),
        (
            CommodityKey::new(MATERIAL_IRON_SULFIDE, FORM_MATTE),
            "iron sulfide matte",
        ),
        (
            CommodityKey::new(MATERIAL_CARBON_MONOXIDE, FORM_CAPTURED_GAS),
            "captured carbon monoxide",
        ),
        (CommodityKey::new(MATERIAL_QUARTZ, FORM_ORE), "quartz ore"),
        (
            CommodityKey::new(MATERIAL_QUARTZ, FORM_CRUSHED),
            "crushed quartz",
        ),
        (
            CommodityKey::new(MATERIAL_SLAG, FORM_CRUSHED),
            "crushed slag",
        ),
        (
            CommodityKey::new(MATERIAL_SLAG, FORM_TAILINGS),
            "slag tailings",
        ),
        (
            CommodityKey::new(MATERIAL_SLAG, FORM_EXHAUSTED_TAILINGS),
            "exhausted slag tailings",
        ),
        (CommodityKey::new(MATERIAL_GRAIN, FORM_FOOD), "grain"),
        (
            CommodityKey::new(MATERIAL_GRAIN, FORM_WINTER_PROVISIONS),
            "sorted winter grain",
        ),
        (
            CommodityKey::new(MATERIAL_GRAIN, FORM_CHIP),
            "grain chaff and rejects",
        ),
        (CommodityKey::new(MATERIAL_BERRIES, FORM_FOOD), "berries"),
        (
            CommodityKey::new(MATERIAL_BERRIES, FORM_SORTED_FORAGE),
            "sorted sound berries",
        ),
        (
            CommodityKey::new(MATERIAL_BERRIES, FORM_CHIP),
            "bruised berry rejects",
        ),
        (CommodityKey::new(MATERIAL_MEAT, FORM_FOOD), "meat"),
        (
            CommodityKey::new(MATERIAL_WILD_NUTS, FORM_FOOD),
            "wild nuts",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_NUTS, FORM_WINTER_PROVISIONS),
            "sorted shell-on wild nuts",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_NUTS, FORM_CHIP),
            "rejected nut fragments",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_FOOD),
            "wild tubers",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_COOKED_FOOD),
            "cooked wild tubers",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_WINTER_PROVISIONS),
            "cured wild tubers",
        ),
        (
            CommodityKey::new(MATERIAL_WILD_TUBERS, FORM_CHIP),
            "tuber trimmings",
        ),
        (
            CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_FOOD),
            "edible woodland fungi",
        ),
        (
            CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_COOKED_FOOD),
            "cooked woodland fungi",
        ),
        (
            CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_COOKED_SORTED_FORAGE),
            "cooked trimmed woodland fungi",
        ),
        (
            CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_SORTED_FORAGE),
            "trimmed sound woodland fungi",
        ),
        (
            CommodityKey::new(MATERIAL_EDIBLE_FUNGI, FORM_CHIP),
            "fungal trimmings",
        ),
        (
            CommodityKey::new(MATERIAL_LEGUMES, FORM_FOOD),
            "dry edible legumes",
        ),
        (
            CommodityKey::new(MATERIAL_LEGUMES, FORM_WINTER_PROVISIONS),
            "sorted winter legumes",
        ),
        (
            CommodityKey::new(MATERIAL_LEGUMES, FORM_CHIP),
            "rejected legume fragments",
        ),
        (CommodityKey::new(MATERIAL_STONE, FORM_LUMP), "stone"),
        (CommodityKey::new(MATERIAL_SOIL, FORM_BLOCK), "in-situ soil"),
        (CommodityKey::new(MATERIAL_SOIL, FORM_CHIP), "loose soil"),
        (
            CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP),
            "organic humus",
        ),
        (
            CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP),
            "mineral-depleted humus",
        ),
        (CommodityKey::new(MATERIAL_FLINT, FORM_LUMP), "flint nodule"),
        (
            CommodityKey::new(MATERIAL_FLINT, FORM_TOOL),
            "knapped flint cutting head",
        ),
        (CommodityKey::new(MATERIAL_FLINT, FORM_CHIP), "flint flakes"),
        (
            CommodityKey::new(MATERIAL_FLINT, FORM_SCRAP),
            "worn flint head",
        ),
        (CommodityKey::new(MATERIAL_STONE, FORM_BLOCK), "stone block"),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
            "carved stone provisions crock body",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TRAVEL_CROCK_BODY),
            "carved stone travel crock body",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_RAIN_BASIN_BODY),
            "carved stone rain basin body",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            "knapped stone tool",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_JAW_FACE),
            "knapped stone crusher jaw face",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_BLOCK),
            "shaped stone crusher block",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_DRILL_BIT),
            "knapped stone drill bit",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_GRINDSTONE_WHEEL),
            "stone grindstone wheel",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_DRAWPLATE),
            "polished stone drawplate",
        ),
        (CommodityKey::new(MATERIAL_STONE, FORM_CHIP), "stone chips"),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
            "stone flywheel",
        ),
        (CommodityKey::new(MATERIAL_STONE, FORM_SCRAP), "stone scrap"),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_CRUSHED),
            "crushed stone",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TAILINGS),
            "stone tailings",
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_EXHAUSTED_TAILINGS),
            "exhausted stone tailings",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_CRUSHED),
            "crushed clay",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_LUMP),
            "clay-rich earth lump",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_CROCK),
            "unfired clay crock greenware",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
            "fired ceramic provisions crock body",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_GREENWARE_INGOT_MOLD),
            "unfired clay ingot mold",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_INGOT_MOLD),
            "fired ceramic ingot mold body",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_TAILINGS),
            "clay tailings",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_EXHAUSTED_TAILINGS),
            "exhausted clay tailings",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
            "packed clay binder",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_SCRAP),
            "spent clay binder",
        ),
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_CHIP),
            "spent clay grit",
        ),
    ] {
        registry.register_commodity(commodity, name);
    }
}

#[cfg(test)]
#[path = "materials_tests.rs"]
mod tests;
