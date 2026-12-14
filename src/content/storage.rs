//! Built-in low-tech material storage and preservation infrastructure.

use crate::core::quantity::{Energy, Mass, Temperature, Volume};
use crate::core::time::TickSpan;
use crate::inventory::{
    StockpileStorageProfile, StorageDefinition, StorageDefinitionId, StorageRegistry,
};
use crate::material::{CommodityKey, MaterialAssemblyProfile, MaterialInputSpec};
use crate::survival::SurvivalExertion;

use super::crafted_parts::{
    BULK_TIMBER_PROVISIONS_CRATE_BODY_MASS, CLAY_CERAMIC_CROCK_BODY_MASS,
    DOUBLE_WALL_TIMBER_PROVISIONS_CHEST_BODY_MASS, INSULATED_TIMBER_PANTRY_BODY_MASS,
    ROUGH_TIMBER_FIELD_BOX_BODY_MASS, STONE_PROVISIONS_CROCK_BODY_MASS,
    TIMBER_PROVISIONS_CHEST_BODY_MASS,
};
use super::{
    FORM_BLOCK, FORM_BULK_CRATE_BODY, FORM_CHEST_BODY, FORM_DOUBLE_WALL_CHEST_BODY,
    FORM_FIRED_CROCK, FORM_INSULATED_PANTRY_BODY, FORM_PACKED_CLAY_BINDER, FORM_REINFORCEMENT,
    FORM_ROUGH_BOX_BODY, FORM_STONE_CROCK_BODY, MATERIAL_CLAY, MATERIAL_COPPER, MATERIAL_GRAPHITE,
    MATERIAL_STONE, MATERIAL_WOOD,
};

pub const STORAGE_TIMBER_PROVISIONS_CHEST: StorageDefinitionId = StorageDefinitionId::new(1);
pub const STORAGE_DOUBLE_WALL_TIMBER_PROVISIONS_CHEST: StorageDefinitionId =
    StorageDefinitionId::new(2);
pub const STORAGE_BULK_TIMBER_PROVISIONS_CRATE: StorageDefinitionId = StorageDefinitionId::new(3);
pub const STORAGE_INSULATED_TIMBER_PANTRY: StorageDefinitionId = StorageDefinitionId::new(4);
pub const STORAGE_ROUGH_TIMBER_FIELD_BOX: StorageDefinitionId = StorageDefinitionId::new(5);
pub const STORAGE_CARVED_STONE_PROVISIONS_CROCK: StorageDefinitionId = StorageDefinitionId::new(6);
pub const STORAGE_COPPER_BANDED_STONE_PROVISIONS_CROCK: StorageDefinitionId =
    StorageDefinitionId::new(7);
pub const STORAGE_CLAY_DAUBED_TIMBER_PROVISIONS_BIN: StorageDefinitionId =
    StorageDefinitionId::new(8);
/// Material-backed dry containment for loose industrial offcuts and dressing tailings.
pub const STORAGE_CLAY_LINED_SPOIL_BAY: StorageDefinitionId = StorageDefinitionId::new(9);
pub const STORAGE_FIRED_CERAMIC_PROVISIONS_CROCK: StorageDefinitionId =
    StorageDefinitionId::new(10);
pub const STORAGE_STONE_AND_TIMBER_WINTER_CACHE: StorageDefinitionId = StorageDefinitionId::new(11);
pub const STORAGE_PRIMITIVE_FUELWOOD_RACK: StorageDefinitionId = StorageDefinitionId::new(12);
pub const STORAGE_REFRACTORY_COPPER_VESSEL: StorageDefinitionId = StorageDefinitionId::new(13);
pub const STORAGE_REFRACTORY_EXHAUST_RECEIVER: StorageDefinitionId = StorageDefinitionId::new(14);
pub const STORAGE_GRAPHITE_REFRACTORY_VESSEL: StorageDefinitionId = StorageDefinitionId::new(15);
/// Open, stone-footed staging for heavy construction stock, not provisions preservation.
pub const STORAGE_WORKSITE_STAGING_BAY: StorageDefinitionId = StorageDefinitionId::new(16);
pub const STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL: StorageDefinitionId =
    StorageDefinitionId::new(17);
/// Stone-lined dry ore and concentrate containment.
pub const STORAGE_STONE_ORE_BIN: StorageDefinitionId = StorageDefinitionId::new(18);
pub const STORAGE_COOLED_EXHAUST_BANK: StorageDefinitionId = StorageDefinitionId::new(19);
/// A low timber runner tray for hand-dragging solid cargo on level ground.
pub const STORAGE_TIMBER_DRAG_TRAY: StorageDefinitionId = StorageDefinitionId::new(20);
const PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE: Temperature = Temperature::from_millikelvin(333_150);
const STORAGE_DISMANTLE_MILLIGRAMS_PER_TICK: u64 = 100_000;

const fn storage_dismantle_exertion() -> SurvivalExertion {
    SurvivalExertion::new(
        Energy::from_nanojoules(1_000_000_000_000),
        Volume::from_microliters(250),
    )
}

const fn dismantle_duration(body_mass: Mass) -> TickSpan {
    let ticks = body_mass
        .milligrams()
        .div_ceil(STORAGE_DISMANTLE_MILLIGRAMS_PER_TICK);
    TickSpan::new(if ticks == 0 { 1 } else { ticks })
}

fn storage_definition(
    id: StorageDefinitionId,
    name: &'static str,
    maximum_stockpile_capacity: Mass,
    storage_profile: StockpileStorageProfile,
    assembly_profile: MaterialAssemblyProfile,
) -> StorageDefinition {
    let duration = dismantle_duration(assembly_profile.input_mass());
    StorageDefinition::new(
        id,
        name,
        maximum_stockpile_capacity,
        storage_profile,
        assembly_profile,
        duration,
        storage_dismantle_exertion(),
    )
}

pub(crate) fn build_storage_registry() -> StorageRegistry {
    let lidded_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        2_000_000,
    )
    .unwrap_or_else(|error| panic!("timber provisions chest storage profile failed: {error}"));
    let double_wall_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        3_000_000,
    )
    .unwrap_or_else(|error| {
        panic!("double-wall timber provisions chest storage profile failed: {error}")
    });
    let bulk_crate_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        1_500_000,
    )
    .unwrap_or_else(|error| panic!("bulk timber provisions crate storage profile failed: {error}"));
    let insulated_pantry_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        4_000_000,
    )
    .unwrap_or_else(|error| panic!("insulated timber pantry storage profile failed: {error}"));
    let rough_box_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        1_750_000,
    )
    .unwrap_or_else(|error| panic!("rough timber field box storage profile failed: {error}"));
    let stone_crock_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        2_500_000,
    )
    .unwrap_or_else(|error| {
        panic!("carved stone provisions crock storage profile failed: {error}")
    });
    let ceramic_crock_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        3_500_000,
    )
    .unwrap_or_else(|error| panic!("fired ceramic crock storage profile failed: {error}"));
    let copper_banded_crock_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        5_000_000,
    )
    .unwrap_or_else(|error| {
        panic!("copper-banded stone provisions crock storage profile failed: {error}")
    });
    let clay_daubed_bin_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        2_500_000,
    )
    .unwrap_or_else(|error| panic!("clay-daubed provisions bin storage profile failed: {error}"));
    let winter_cache_preservation = StockpileStorageProfile::with_preservation(
        true,
        false,
        PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE,
        4_000_000,
    )
    .unwrap_or_else(|error| panic!("winter cache storage profile failed: {error}"));
    // An airy rack keeps fuelwood off the ground but is not a food-preserving
    // enclosure. A shelf-life bonus on 150 kg of exposed provisions would
    // make it an implausibly efficient alternative to joined chests.
    let fuelwood_rack_storage =
        StockpileStorageProfile::new(true, false, PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE)
            .unwrap_or_else(|error| panic!("fuelwood rack storage profile failed: {error}"));
    StorageRegistry::new([
        storage_definition(
            STORAGE_TIMBER_DRAG_TRAY,
            "timber drag tray",
            Mass::from_milligrams(60_000_000),
            StockpileStorageProfile::new(true, false, PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE)
                .expect("drag tray profile"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, super::FORM_BOARD),
                    Mass::from_milligrams(4_800_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, super::FORM_HANDLE),
                    Mass::from_milligrams(800_000),
                ),
            ]),
        ),
        storage_definition(
            STORAGE_STONE_ORE_BIN,
            "stone-lined ore bin",
            Mass::from_milligrams(300_000_000),
            // Mining cannot pre-disclose the deposit temperature. Use the
            // existing unbounded solid containment profile, like a spoil bay.
            StockpileStorageProfile::unbounded_solid_only(),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, super::FORM_BOARD),
                    Mass::from_milligrams(3_200_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, super::FORM_LUMP),
                    Mass::from_milligrams(6_000_000),
                ),
            ]),
        )
        .with_ore_only(),
        storage_definition(
            STORAGE_WORKSITE_STAGING_BAY,
            "stone-footed worksite staging bay",
            Mass::from_milligrams(250_000_000),
            StockpileStorageProfile::new(true, false, PROVISIONS_STORAGE_MAXIMUM_TEMPERATURE)
                .expect("worksite staging storage profile"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, super::FORM_BOARD),
                    Mass::from_milligrams(6_400_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, super::FORM_LUMP),
                    Mass::from_milligrams(8_000_000),
                ),
            ]),
        ),
        // Graphite refractory inner wall, with the fired crock as an outer
        // insulating shell. No increase in liquid capacity over the copper vessel.
        storage_definition(
            STORAGE_GRAPHITE_REFRACTORY_VESSEL,
            "graphite refractory molten metal vessel",
            Mass::from_milligrams(80_000),
            StockpileStorageProfile::new(false, true, Temperature::from_millikelvin(1_950_000))
                .expect("graphite refractory vessel storage profile"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                    CLAY_CERAMIC_CROCK_BODY_MASS,
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
                    Mass::from_milligrams(400_000),
                ),
            ]),
        ),
        // A fourfold graphite liner and fired shell retain a larger finite
        // high-temperature charge. Ordinary hand transfers remain forbidden.
        storage_definition(
            STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL,
            "banked graphite refractory molten metal vessel",
            Mass::from_milligrams(320_000),
            StockpileStorageProfile::new(false, true, Temperature::from_millikelvin(1_950_000))
                .expect("banked graphite refractory vessel storage profile"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                    Mass::from_milligrams(4 * CLAY_CERAMIC_CROCK_BODY_MASS.milligrams()),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK),
                    Mass::from_milligrams(1_600_000),
                ),
            ]),
        ),
        // A dedicated, bounded chemical exhaust sink. No ordinary handling,
        // open venting or pressure network is modeled by this storage edge.
        storage_definition(
            STORAGE_REFRACTORY_EXHAUST_RECEIVER,
            "sealed refractory exhaust receiver",
            Mass::from_milligrams(60_000),
            StockpileStorageProfile::gas_only(Temperature::from_millikelvin(1_450_000))
                .expect("exhaust containment"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                    Mass::from_milligrams(6_400_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                    Mass::from_milligrams(160_000),
                ),
            ]),
        ),
        // A finite cold exhaust bank, not an atmosphere or pressure simulation.
        storage_definition(
            STORAGE_COOLED_EXHAUST_BANK,
            "sealed cooled exhaust bank",
            Mass::from_milligrams(240_000),
            StockpileStorageProfile::gas_only(Temperature::from_millikelvin(333_150))
                .expect("cooled exhaust containment"),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                    Mass::from_milligrams(6_400_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                    Mass::from_milligrams(160_000),
                ),
            ]),
        ),
        // Stationary liquid-only custody: a fired vessel is not a backpack,
        // a provisions crock, or an unbounded source of heat.
        storage_definition(
            STORAGE_REFRACTORY_COPPER_VESSEL,
            "refractory molten metal vessel",
            Mass::from_milligrams(80_000),
            StockpileStorageProfile::new(false, true, Temperature::from_millikelvin(1_450_000))
                .expect("refractory vessel storage profile"),
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                CLAY_CERAMIC_CROCK_BODY_MASS,
            )]),
        ),
        // An insulated, joined timber enclosure faced with local stone provides
        // the physical seal behind this bulk cache's fourfold preservation.
        // Loose boards alone cannot provide the same protection.
        storage_definition(
            STORAGE_STONE_AND_TIMBER_WINTER_CACHE,
            "stone-and-timber winter provisions cache",
            Mass::from_milligrams(75_000_000),
            winter_cache_preservation,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, super::FORM_LUMP),
                    Mass::from_milligrams(6_000_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_INSULATED_PANTRY_BODY),
                    INSULATED_TIMBER_PANTRY_BODY_MASS,
                ),
            ]),
        ),
        // A covered bulk fuel store, not a sealed provisions container.
        storage_definition(
            STORAGE_PRIMITIVE_FUELWOOD_RACK,
            "covered timber fuelwood rack",
            Mass::from_milligrams(150_000_000),
            fuelwood_rack_storage,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, super::FORM_BOARD),
                Mass::from_milligrams(2_400_000),
            )]),
        ),
        // Smaller than a heavy stone crock, but an actual sealed fired vessel:
        // wood fuel and kiln labor purchase improved food-age protection.
        storage_definition(
            STORAGE_FIRED_CERAMIC_PROVISIONS_CROCK,
            "fired ceramic provisions crock",
            Mass::from_milligrams(6_000_000),
            ceramic_crock_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
                CLAY_CERAMIC_CROCK_BODY_MASS,
            )]),
        ),
        storage_definition(
            STORAGE_CLAY_LINED_SPOIL_BAY,
            "clay-lined spoil bay",
            Mass::from_milligrams(80_000_000),
            StockpileStorageProfile::unbounded_solid_only(),
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
                    BULK_TIMBER_PROVISIONS_CRATE_BODY_MASS,
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                    Mass::from_milligrams(4_000_000),
                ),
            ]),
        )
        .with_residual_only(),
        storage_definition(
            STORAGE_ROUGH_TIMBER_FIELD_BOX,
            "rough timber field box",
            Mass::from_milligrams(10_000_000),
            rough_box_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
                ROUGH_TIMBER_FIELD_BOX_BODY_MASS,
            )]),
        ),
        storage_definition(
            STORAGE_TIMBER_PROVISIONS_CHEST,
            "lidded timber provisions chest",
            Mass::from_milligrams(20_000_000),
            lidded_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_CHEST_BODY),
                TIMBER_PROVISIONS_CHEST_BODY_MASS,
            )]),
        ),
        storage_definition(
            STORAGE_DOUBLE_WALL_TIMBER_PROVISIONS_CHEST,
            "double-wall timber provisions chest",
            Mass::from_milligrams(20_000_000),
            double_wall_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_DOUBLE_WALL_CHEST_BODY),
                DOUBLE_WALL_TIMBER_PROVISIONS_CHEST_BODY_MASS,
            )]),
        ),
        storage_definition(
            STORAGE_BULK_TIMBER_PROVISIONS_CRATE,
            "slatted timber bulk provisions crate",
            Mass::from_milligrams(50_000_000),
            bulk_crate_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
                BULK_TIMBER_PROVISIONS_CRATE_BODY_MASS,
            )]),
        ),
        // Clay daub seals the gaps of the slatted bulk crate without pretending unfired clay is
        // ceramic. It gives staple-scale stores a middle preservation option: less capacity than
        // the open crate and less shelf-life extension than a double-wall chest, but it converts a
        // locally dug earth material into settlement infrastructure instead of demanding more
        // finished timber or scarce copper.
        storage_definition(
            STORAGE_CLAY_DAUBED_TIMBER_PROVISIONS_BIN,
            "clay-daubed timber provisions bin",
            Mass::from_milligrams(40_000_000),
            clay_daubed_bin_preservation,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_BULK_CRATE_BODY),
                    BULK_TIMBER_PROVISIONS_CRATE_BODY_MASS,
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                    Mass::from_milligrams(4_000_000),
                ),
            ]),
        ),
        storage_definition(
            STORAGE_INSULATED_TIMBER_PANTRY,
            "compact insulated timber pantry",
            Mass::from_milligrams(8_000_000),
            insulated_pantry_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_INSULATED_PANTRY_BODY),
                INSULATED_TIMBER_PANTRY_BODY_MASS,
            )]),
        ),
        storage_definition(
            STORAGE_CARVED_STONE_PROVISIONS_CROCK,
            "carved stone provisions crock",
            Mass::from_milligrams(6_000_000),
            stone_crock_preservation,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                STONE_PROVISIONS_CROCK_BODY_MASS,
            )]),
        ),
        // Copper banding turns the small carved crock into the best long-horizon provisions store,
        // but does not increase its capacity. The insulated timber pantry remains better for larger
        // batches, while the crock asks the player to spend scarce worked copper on perishability.
        storage_definition(
            STORAGE_COPPER_BANDED_STONE_PROVISIONS_CROCK,
            "copper-banded sealed stone provisions crock",
            Mass::from_milligrams(6_000_000),
            copper_banded_crock_preservation,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, FORM_STONE_CROCK_BODY),
                    STONE_PROVISIONS_CROCK_BODY_MASS,
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                    Mass::from_milligrams(40_000),
                ),
            ]),
        ),
    ])
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;
