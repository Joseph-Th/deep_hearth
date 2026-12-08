//! Owns built-in renderer-neutral texture content and appearance bindings.

use crate::texture::{
    BlockAppearanceDefinition, BlockAppearanceId, ColorRgba8, ObjectAppearanceId, PackedTexel,
    PaletteRampDefinition, PaletteRampId, TEXTURE_TEXEL_COUNT, TextureAlphaMode, TextureDefinition,
    TextureId, TexturePalette, TextureRegistry,
};

mod appearances;
mod bindings;
mod patterns;

use patterns::{
    aggregate_pattern, birch_bark_pattern, foliage_pattern, host_rock_pattern, molten_pattern,
    needle_pattern, ore_pattern, panel_pattern, refractory_pattern, screen_pattern, slag_pattern,
    soil_pattern, wood_end_pattern, wood_side_pattern, working_metal_pattern,
};

const RAMP_WOOD: PaletteRampId = PaletteRampId::new(1);
const RAMP_BARK: PaletteRampId = PaletteRampId::new(2);
const RAMP_DARK_MINERAL: PaletteRampId = PaletteRampId::new(3);
const RAMP_STONE: PaletteRampId = PaletteRampId::new(5);
const RAMP_COPPER_MINERAL: PaletteRampId = PaletteRampId::new(6);
const RAMP_COPPER_METAL: PaletteRampId = PaletteRampId::new(7);
const RAMP_COPPER_DARK: PaletteRampId = PaletteRampId::new(8);
const RAMP_SLAG: PaletteRampId = PaletteRampId::new(9);
const RAMP_MOLTEN: PaletteRampId = PaletteRampId::new(10);
const RAMP_STEEL: PaletteRampId = PaletteRampId::new(11);
const RAMP_RUST: PaletteRampId = PaletteRampId::new(12);
const RAMP_REFRACTORY: PaletteRampId = PaletteRampId::new(13);
const RAMP_SOOT: PaletteRampId = PaletteRampId::new(14);
const RAMP_TRANSPARENT: PaletteRampId = PaletteRampId::new(15);
const RAMP_CLAY_EARTH: PaletteRampId = PaletteRampId::new(16);
const RAMP_FOLIAGE: PaletteRampId = PaletteRampId::new(17);
const RAMP_LIVING_BARK: PaletteRampId = PaletteRampId::new(18);
const RAMP_BIRCH_BARK: PaletteRampId = PaletteRampId::new(19);

pub const TEXTURE_WOOD_SIDE: TextureId = TextureId::new(1);
pub const TEXTURE_WOOD_END: TextureId = TextureId::new(2);
pub const TEXTURE_COPPER_ORE: TextureId = TextureId::new(4);
pub const TEXTURE_COPPER_HAMMERED: TextureId = TextureId::new(5);
pub const TEXTURE_SLAG: TextureId = TextureId::new(6);
pub const TEXTURE_MOLTEN_COPPER: TextureId = TextureId::new(7);
pub const TEXTURE_CRUSHED_ORE: TextureId = TextureId::new(8);
pub const TEXTURE_MACHINE_PANEL: TextureId = TextureId::new(9);
pub const TEXTURE_WORKING_METAL: TextureId = TextureId::new(10);
pub const TEXTURE_REFRACTORY: TextureId = TextureId::new(11);
pub const TEXTURE_SCREEN_MESH: TextureId = TextureId::new(12);
pub const TEXTURE_STONE: TextureId = TextureId::new(13);
pub const TEXTURE_CLAY_EARTH: TextureId = TextureId::new(14);
pub const TEXTURE_TEMPLE_DATA_PLATE: TextureId = TextureId::new(15);
pub const TEXTURE_TEMPLE_BEARING_HOUSING: TextureId = TextureId::new(16);
pub const TEXTURE_TEMPLE_REFRACTORY_FIXTURE: TextureId = TextureId::new(17);
pub const TEXTURE_TEMPLE_CORROSION_PANEL: TextureId = TextureId::new(18);
pub const TEXTURE_HEMATITE_ORE: TextureId = TextureId::new(19);
pub const TEXTURE_CASSITERITE_ORE: TextureId = TextureId::new(20);
pub const TEXTURE_SPHALERITE_ORE: TextureId = TextureId::new(21);
pub const TEXTURE_MOLTEN_IRON: TextureId = TextureId::new(22);
pub const TEXTURE_MOLTEN_TIN: TextureId = TextureId::new(23);
pub const TEXTURE_MOLTEN_ZINC: TextureId = TextureId::new(24);
pub const TEXTURE_MAGNETITE_ORE: TextureId = TextureId::new(25);
pub const TEXTURE_GALENA_ORE: TextureId = TextureId::new(26);
pub const TEXTURE_PYRITE_ORE: TextureId = TextureId::new(27);
pub const TEXTURE_GRAPHITE_ORE: TextureId = TextureId::new(28);
pub const TEXTURE_QUARTZ_ORE: TextureId = TextureId::new(29);
pub const TEXTURE_HOST_ROCK: TextureId = TextureId::new(30);
pub const TEXTURE_FOLIAGE: TextureId = TextureId::new(31);
pub const TEXTURE_BARK: TextureId = TextureId::new(32);
pub const TEXTURE_NEEDLES: TextureId = TextureId::new(33);
pub const TEXTURE_BIRCH_BARK: TextureId = TextureId::new(34);

pub const BLOCK_TIMBER: BlockAppearanceId = BlockAppearanceId::new(1);
pub const BLOCK_STONE: BlockAppearanceId = BlockAppearanceId::new(2);
pub const BLOCK_COPPER_ORE: BlockAppearanceId = BlockAppearanceId::new(3);
pub const BLOCK_COPPER: BlockAppearanceId = BlockAppearanceId::new(4);
pub const BLOCK_TEMPLE_DATA_PLATE: BlockAppearanceId = BlockAppearanceId::new(5);
pub const BLOCK_TEMPLE_BEARING_HOUSING: BlockAppearanceId = BlockAppearanceId::new(6);
pub const BLOCK_TEMPLE_REFRACTORY_FIXTURE: BlockAppearanceId = BlockAppearanceId::new(7);
pub const BLOCK_TEMPLE_CORROSION_PANEL: BlockAppearanceId = BlockAppearanceId::new(8);
pub const BLOCK_HEMATITE_ORE: BlockAppearanceId = BlockAppearanceId::new(9);
pub const BLOCK_CASSITERITE_ORE: BlockAppearanceId = BlockAppearanceId::new(10);
pub const BLOCK_SPHALERITE_ORE: BlockAppearanceId = BlockAppearanceId::new(11);
pub const BLOCK_MAGNETITE_ORE: BlockAppearanceId = BlockAppearanceId::new(12);
pub const BLOCK_GALENA_ORE: BlockAppearanceId = BlockAppearanceId::new(13);
pub const BLOCK_PYRITE_ORE: BlockAppearanceId = BlockAppearanceId::new(14);
pub const BLOCK_GRAPHITE_ORE: BlockAppearanceId = BlockAppearanceId::new(15);
pub const BLOCK_QUARTZ_ORE: BlockAppearanceId = BlockAppearanceId::new(16);
/// Undressed in-situ terrain rock, distinct from the dressed stone block commodity.
pub const BLOCK_HOST_ROCK: BlockAppearanceId = BlockAppearanceId::new(17);
/// Living tree canopy presentation; crowns are not world blocks.
pub const BLOCK_FOLIAGE: BlockAppearanceId = BlockAppearanceId::new(18);
/// Living trunk presentation: bark sides around cut-ring ends.
pub const BLOCK_TREE_TRUNK: BlockAppearanceId = BlockAppearanceId::new(19);
pub const BLOCK_SOIL: BlockAppearanceId = BlockAppearanceId::new(20);

pub const OBJECT_LOG: ObjectAppearanceId = ObjectAppearanceId::new(1);
pub const OBJECT_COPPER_ORE: ObjectAppearanceId = ObjectAppearanceId::new(3);
pub const OBJECT_CRUSHED_ORE: ObjectAppearanceId = ObjectAppearanceId::new(4);
pub const OBJECT_COPPER_INGOT: ObjectAppearanceId = ObjectAppearanceId::new(5);
pub const OBJECT_MOLTEN_COPPER: ObjectAppearanceId = ObjectAppearanceId::new(6);
pub const OBJECT_STONE_LUMP: ObjectAppearanceId = ObjectAppearanceId::new(8);
pub const OBJECT_WOOD_HANDLE: ObjectAppearanceId = ObjectAppearanceId::new(9);
pub const OBJECT_JAW_CRUSHER: ObjectAppearanceId = ObjectAppearanceId::new(10);
pub const OBJECT_ELECTRIC_FURNACE: ObjectAppearanceId = ObjectAppearanceId::new(11);
pub const OBJECT_CASTING_MOLD: ObjectAppearanceId = ObjectAppearanceId::new(12);
pub const OBJECT_DRY_SCREEN: ObjectAppearanceId = ObjectAppearanceId::new(13);
pub const OBJECT_GRINDING_MILL: ObjectAppearanceId = ObjectAppearanceId::new(14);
pub const OBJECT_STONE_TOOL: ObjectAppearanceId = ObjectAppearanceId::new(15);
pub const OBJECT_STONE_CHIP: ObjectAppearanceId = ObjectAppearanceId::new(16);
pub const OBJECT_WOOD_CHIP: ObjectAppearanceId = ObjectAppearanceId::new(17);
pub const OBJECT_STONE_FLYWHEEL: ObjectAppearanceId = ObjectAppearanceId::new(18);
pub const OBJECT_STONE_PICK: ObjectAppearanceId = ObjectAppearanceId::new(19);
pub const OBJECT_STONE_HAND_CRANK: ObjectAppearanceId = ObjectAppearanceId::new(20);
pub const OBJECT_COPPER_REINFORCED_PICK: ObjectAppearanceId = ObjectAppearanceId::new(21);
pub const OBJECT_COPPER_REINFORCED_HAND_CRANK: ObjectAppearanceId = ObjectAppearanceId::new(22);
pub const OBJECT_STONE_CRUSHER: ObjectAppearanceId = ObjectAppearanceId::new(23);
pub const OBJECT_COPPER_REINFORCEMENT: ObjectAppearanceId = ObjectAppearanceId::new(24);
pub const OBJECT_NATIVE_COPPER: ObjectAppearanceId = ObjectAppearanceId::new(25);
pub const OBJECT_COPPER_SCRAP: ObjectAppearanceId = ObjectAppearanceId::new(26);
pub const OBJECT_STONE_SEPARATOR: ObjectAppearanceId = ObjectAppearanceId::new(27);
pub const OBJECT_GRAVITY_SEPARATOR: ObjectAppearanceId = ObjectAppearanceId::new(28);
pub const OBJECT_TAILINGS: ObjectAppearanceId = ObjectAppearanceId::new(29);
pub const OBJECT_WOOD_BOARD: ObjectAppearanceId = ObjectAppearanceId::new(30);
pub const OBJECT_TIMBER_CHEST_BODY: ObjectAppearanceId = ObjectAppearanceId::new(31);
pub const OBJECT_COPPER_REINFORCED_STONE_CRUSHER: ObjectAppearanceId = ObjectAppearanceId::new(32);
pub const OBJECT_COPPER_REINFORCED_STONE_SEPARATOR: ObjectAppearanceId =
    ObjectAppearanceId::new(33);
pub const OBJECT_DOUBLE_WALL_TIMBER_CHEST_BODY: ObjectAppearanceId = ObjectAppearanceId::new(34);
pub const OBJECT_STONE_QUARRY_PICK: ObjectAppearanceId = ObjectAppearanceId::new(35);
pub const OBJECT_COPPER_REINFORCED_STONE_QUARRY_PICK: ObjectAppearanceId =
    ObjectAppearanceId::new(36);
pub const OBJECT_TIMBER_TREADLE_DRIVE: ObjectAppearanceId = ObjectAppearanceId::new(37);
pub const OBJECT_BULK_TIMBER_CRATE_BODY: ObjectAppearanceId = ObjectAppearanceId::new(38);
pub const OBJECT_INSULATED_TIMBER_PANTRY_BODY: ObjectAppearanceId = ObjectAppearanceId::new(39);
pub const OBJECT_ROUGH_TIMBER_FIELD_BOX_BODY: ObjectAppearanceId = ObjectAppearanceId::new(40);
pub const OBJECT_STONE_PROVISIONS_CROCK_BODY: ObjectAppearanceId = ObjectAppearanceId::new(41);
pub const OBJECT_COPPER_SCREEN_PLATE: ObjectAppearanceId = ObjectAppearanceId::new(42);
pub const OBJECT_STONE_ROTARY_QUERN: ObjectAppearanceId = ObjectAppearanceId::new(43);
pub const OBJECT_COPPER_REINFORCED_STONE_ROTARY_QUERN: ObjectAppearanceId =
    ObjectAppearanceId::new(44);
pub const OBJECT_COPPER_PLATE_SIZING_SCREEN: ObjectAppearanceId = ObjectAppearanceId::new(45);
pub const OBJECT_STONE_GEOLOGICAL_HAMMER: ObjectAppearanceId = ObjectAppearanceId::new(46);
pub const OBJECT_COPPER_REINFORCED_GEOLOGICAL_HAMMER: ObjectAppearanceId =
    ObjectAppearanceId::new(47);
pub const OBJECT_STONE_WOODWORKING_ADZE: ObjectAppearanceId = ObjectAppearanceId::new(48);
pub const OBJECT_COPPER_REINFORCED_WOODWORKING_ADZE: ObjectAppearanceId =
    ObjectAppearanceId::new(49);
pub const OBJECT_COPPER_SAW_BLADE: ObjectAppearanceId = ObjectAppearanceId::new(50);
pub const OBJECT_TIMBER_FRAME_SAW_BENCH: ObjectAppearanceId = ObjectAppearanceId::new(51);
pub const OBJECT_TIMBER_RIDDLE_PANEL: ObjectAppearanceId = ObjectAppearanceId::new(52);
pub const OBJECT_TIMBER_RIDDLE_SIZING_SCREEN: ObjectAppearanceId = ObjectAppearanceId::new(53);
pub const OBJECT_TIMBER_FLYWHEEL: ObjectAppearanceId = ObjectAppearanceId::new(54);
pub const OBJECT_TIMBER_FRAME_COMMINUTION_MILL: ObjectAppearanceId = ObjectAppearanceId::new(55);
pub const OBJECT_TIMBER_ORE_DRESSING_TABLE: ObjectAppearanceId = ObjectAppearanceId::new(56);
pub const OBJECT_TIMBER_WALKING_WHEEL_DRIVE: ObjectAppearanceId = ObjectAppearanceId::new(57);
pub const OBJECT_TIMBER_TREADLE_HAMMER: ObjectAppearanceId = ObjectAppearanceId::new(58);
pub const OBJECT_TIMBER_SASH_SAWMILL: ObjectAppearanceId = ObjectAppearanceId::new(59);
pub const OBJECT_TIMBER_HELVE_HAMMER: ObjectAppearanceId = ObjectAppearanceId::new(60);
pub const OBJECT_STONE_COBBING_HAMMER: ObjectAppearanceId = ObjectAppearanceId::new(61);
pub const OBJECT_TIMBER_DRESSING_BENCH: ObjectAppearanceId = ObjectAppearanceId::new(62);
pub const OBJECT_STONE_FLYWHEEL_PUMP_DRILL: ObjectAppearanceId = ObjectAppearanceId::new(63);
pub const OBJECT_STONE_DRILL_BIT: ObjectAppearanceId = ObjectAppearanceId::new(64);
pub const OBJECT_TIMBER_SPINDLE_DRILL: ObjectAppearanceId = ObjectAppearanceId::new(65);
pub const OBJECT_TIMBER_SPRING_POLE_LATHE: ObjectAppearanceId = ObjectAppearanceId::new(66);
pub const OBJECT_TIMBER_FLYWHEEL_LATHE: ObjectAppearanceId = ObjectAppearanceId::new(67);
pub const OBJECT_STONE_GRINDSTONE_WHEEL: ObjectAppearanceId = ObjectAppearanceId::new(68);
pub const OBJECT_TIMBER_TREADLE_GRINDSTONE: ObjectAppearanceId = ObjectAppearanceId::new(69);
pub const OBJECT_TIMBER_FLYWHEEL_GRINDING_BENCH: ObjectAppearanceId = ObjectAppearanceId::new(70);
pub const OBJECT_TIMBER_TREADLE_DYNAMO: ObjectAppearanceId = ObjectAppearanceId::new(71);
pub const OBJECT_STONE_ARC_CRUCIBLE_FURNACE: ObjectAppearanceId = ObjectAppearanceId::new(72);
pub const OBJECT_STONE_INGOT_MOLD: ObjectAppearanceId = ObjectAppearanceId::new(73);
pub const OBJECT_COPPER_ELECTRICAL_WINDING: ObjectAppearanceId = ObjectAppearanceId::new(74);
pub const OBJECT_TIMBER_CHANNEL_SAMPLING_FRAME: ObjectAppearanceId = ObjectAppearanceId::new(75);
pub const OBJECT_DOUBLE_WOUND_TREADLE_DYNAMO: ObjectAppearanceId = ObjectAppearanceId::new(76);
pub const OBJECT_FOUR_POT_ARC_CRUCIBLE_FURNACE: ObjectAppearanceId = ObjectAppearanceId::new(77);
pub const OBJECT_FOUR_CAVITY_STONE_INGOT_MOLD: ObjectAppearanceId = ObjectAppearanceId::new(78);
pub const OBJECT_STONE_DRAWPLATE: ObjectAppearanceId = ObjectAppearanceId::new(79);
pub const OBJECT_TIMBER_WIRE_DRAWBENCH: ObjectAppearanceId = ObjectAppearanceId::new(80);
pub const OBJECT_TIMBER_TRIPOD_CORE_DRILL: ObjectAppearanceId = ObjectAppearanceId::new(81);
pub const OBJECT_FLYWHEEL_WIRE_DRAWBENCH: ObjectAppearanceId = ObjectAppearanceId::new(82);
pub const OBJECT_CLAY_FACED_STONE_CASTING_BED: ObjectAppearanceId = ObjectAppearanceId::new(83);
pub const OBJECT_PACKED_CLAY_BINDER: ObjectAppearanceId = ObjectAppearanceId::new(84);
pub const OBJECT_CLAY_EARTH_LUMP: ObjectAppearanceId = ObjectAppearanceId::new(85);
pub const OBJECT_STONE_DIGGING_SHOVEL: ObjectAppearanceId = ObjectAppearanceId::new(86);
pub const OBJECT_STONE_MORTAR_AND_PESTLE: ObjectAppearanceId = ObjectAppearanceId::new(87);
pub const OBJECT_IRON_STOCK: ObjectAppearanceId = ObjectAppearanceId::new(88);
pub const OBJECT_TIN_STOCK: ObjectAppearanceId = ObjectAppearanceId::new(89);
pub const OBJECT_ZINC_STOCK: ObjectAppearanceId = ObjectAppearanceId::new(90);
pub const OBJECT_IRON_SCRAP: ObjectAppearanceId = ObjectAppearanceId::new(91);
pub const OBJECT_TIN_SCRAP: ObjectAppearanceId = ObjectAppearanceId::new(92);
pub const OBJECT_ZINC_SCRAP: ObjectAppearanceId = ObjectAppearanceId::new(93);
pub const OBJECT_HEMATITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(94);
pub const OBJECT_CASSITERITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(95);
pub const OBJECT_SPHALERITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(96);
pub const OBJECT_CRUSHED_HEMATITE: ObjectAppearanceId = ObjectAppearanceId::new(97);
pub const OBJECT_CRUSHED_CASSITERITE: ObjectAppearanceId = ObjectAppearanceId::new(98);
pub const OBJECT_CRUSHED_SPHALERITE: ObjectAppearanceId = ObjectAppearanceId::new(99);
pub const OBJECT_MOLTEN_IRON: ObjectAppearanceId = ObjectAppearanceId::new(100);
pub const OBJECT_MOLTEN_TIN: ObjectAppearanceId = ObjectAppearanceId::new(101);
pub const OBJECT_MOLTEN_ZINC: ObjectAppearanceId = ObjectAppearanceId::new(102);
pub const OBJECT_IRON_PICK_HEAD: ObjectAppearanceId = ObjectAppearanceId::new(103);
pub const OBJECT_IRON_PICK: ObjectAppearanceId = ObjectAppearanceId::new(104);
pub const OBJECT_MAGNETITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(105);
pub const OBJECT_GALENA_ORE: ObjectAppearanceId = ObjectAppearanceId::new(106);
pub const OBJECT_PYRITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(107);
pub const OBJECT_GRAPHITE_ORE: ObjectAppearanceId = ObjectAppearanceId::new(108);
pub const OBJECT_QUARTZ_ORE: ObjectAppearanceId = ObjectAppearanceId::new(109);
pub const OBJECT_CRUSHED_MAGNETITE: ObjectAppearanceId = ObjectAppearanceId::new(110);
pub const OBJECT_CRUSHED_GALENA: ObjectAppearanceId = ObjectAppearanceId::new(111);
pub const OBJECT_CRUSHED_PYRITE: ObjectAppearanceId = ObjectAppearanceId::new(112);
pub const OBJECT_CRUSHED_GRAPHITE: ObjectAppearanceId = ObjectAppearanceId::new(113);
pub const OBJECT_CRUSHED_QUARTZ: ObjectAppearanceId = ObjectAppearanceId::new(114);
pub const OBJECT_LEAD_INGOT: ObjectAppearanceId = ObjectAppearanceId::new(115);
pub const OBJECT_MOLTEN_LEAD: ObjectAppearanceId = ObjectAppearanceId::new(116);
pub const OBJECT_LEAD_SCRAP: ObjectAppearanceId = ObjectAppearanceId::new(117);
pub const OBJECT_IRON_SULFIDE_MATTE: ObjectAppearanceId = ObjectAppearanceId::new(118);
pub const OBJECT_COPPER_WOUND_MAGNETIC_SEPARATOR: ObjectAppearanceId = ObjectAppearanceId::new(119);
pub const OBJECT_WOODEN_CLUB: ObjectAppearanceId = ObjectAppearanceId::new(120);
pub const OBJECT_STONE_SPEAR: ObjectAppearanceId = ObjectAppearanceId::new(121);
pub const OBJECT_FLINT_NODULE: ObjectAppearanceId = ObjectAppearanceId::new(122);
pub const OBJECT_FLINT_CUTTING_HEAD: ObjectAppearanceId = ObjectAppearanceId::new(123);
pub const OBJECT_FLINT_FLAKES: ObjectAppearanceId = ObjectAppearanceId::new(124);
pub const OBJECT_FLINT_WOODWORKING_KNIFE: ObjectAppearanceId = ObjectAppearanceId::new(125);
pub const OBJECT_COPPER_HAND_SAW: ObjectAppearanceId = ObjectAppearanceId::new(126);
pub const OBJECT_COPPER_STONE_CHISEL: ObjectAppearanceId = ObjectAppearanceId::new(127);
pub const OBJECT_CLAY_GREENWARE_CROCK: ObjectAppearanceId = ObjectAppearanceId::new(128);
pub const OBJECT_FIRED_CERAMIC_CROCK: ObjectAppearanceId = ObjectAppearanceId::new(129);
pub const OBJECT_STONE_PIT_KILN: ObjectAppearanceId = ObjectAppearanceId::new(130);
pub const OBJECT_GREENWARE_INGOT_MOLD: ObjectAppearanceId = ObjectAppearanceId::new(131);
pub const OBJECT_FIRED_CERAMIC_INGOT_MOLD: ObjectAppearanceId = ObjectAppearanceId::new(132);
pub const OBJECT_FUELED_COPPER_CRUCIBLE: ObjectAppearanceId = ObjectAppearanceId::new(133);
pub const OBJECT_EXPANDED_FUELED_COPPER_CRUCIBLE: ObjectAppearanceId = ObjectAppearanceId::new(134);

pub const OBJECT_TIMBER_SLEEP_PLATFORM: ObjectAppearanceId = ObjectAppearanceId::new(135);

pub(crate) fn build_texture_registry() -> TextureRegistry {
    TextureRegistry::new(
        build_palette_ramps(),
        build_textures(),
        build_block_appearances(),
        appearances::build_object_appearances(),
        bindings::build_commodity_bindings(),
        bindings::build_equipment_bindings(),
    )
}

fn build_palette_ramps() -> Vec<PaletteRampDefinition> {
    vec![
        ramp(
            RAMP_WOOD,
            "warm cut wood",
            [(31, 21, 35), (86, 47, 35), (164, 101, 48), (242, 204, 126)],
        ),
        ramp(
            RAMP_BARK,
            "weathered bark",
            [(19, 19, 26), (54, 36, 31), (104, 66, 40), (181, 133, 77)],
        ),
        ramp(
            RAMP_DARK_MINERAL,
            "dark mineral",
            [(8, 10, 17), (22, 26, 35), (51, 54, 61), (112, 104, 96)],
        ),
        ramp(
            RAMP_STONE,
            "cool host stone",
            [(17, 22, 31), (48, 59, 67), (95, 105, 105), (182, 178, 157)],
        ),
        ramp(
            RAMP_COPPER_MINERAL,
            "copper mineral",
            [(42, 24, 40), (101, 47, 38), (185, 91, 44), (247, 184, 83)],
        ),
        ramp(
            RAMP_COPPER_METAL,
            "polished copper",
            [(45, 22, 37), (119, 49, 39), (205, 101, 51), (255, 209, 118)],
        ),
        ramp(
            RAMP_COPPER_DARK,
            "oxidized copper",
            [(18, 31, 35), (31, 72, 68), (77, 119, 91), (177, 171, 101)],
        ),
        ramp(
            RAMP_SLAG,
            "glassy slag",
            [(12, 16, 24), (37, 44, 51), (75, 78, 75), (146, 137, 111)],
        ),
        ramp(
            RAMP_MOLTEN,
            "molten copper",
            [(91, 17, 25), (194, 48, 24), (255, 126, 21), (255, 244, 142)],
        ),
        ramp(
            RAMP_STEEL,
            "workshop steel",
            [(15, 21, 31), (48, 62, 74), (105, 121, 128), (215, 220, 205)],
        ),
        ramp(
            RAMP_RUST,
            "workshop rust",
            [(37, 23, 27), (91, 43, 31), (161, 76, 40), (222, 145, 74)],
        ),
        ramp(
            RAMP_REFRACTORY,
            "fired refractory",
            [(35, 25, 31), (91, 53, 43), (161, 94, 61), (224, 171, 112)],
        ),
        ramp(
            RAMP_SOOT,
            "furnace soot",
            [(5, 7, 12), (17, 20, 25), (41, 42, 43), (91, 83, 72)],
        ),
        ramp(
            RAMP_CLAY_EARTH,
            "moist clay earth",
            [(36, 25, 25), (92, 58, 44), (157, 100, 68), (222, 176, 119)],
        ),
        ramp(
            RAMP_LIVING_BARK,
            "living gray-brown bark",
            [(13, 12, 13), (38, 33, 30), (74, 64, 54), (124, 112, 94)],
        ),
        ramp(
            RAMP_BIRCH_BARK,
            "papery birch bark",
            [
                (56, 52, 46),
                (111, 109, 94),
                (180, 180, 161),
                (238, 231, 201),
            ],
        ),
        ramp(
            RAMP_FOLIAGE,
            "living foliage",
            [(24, 39, 21), (45, 83, 33), (87, 132, 53), (151, 186, 87)],
        ),
        PaletteRampDefinition::new(
            RAMP_TRANSPARENT,
            "transparent cutout",
            [ColorRgba8::new(0, 0, 0, 0); 16],
        ),
    ]
}

fn ramp(
    id: PaletteRampId,
    name: &'static str,
    anchors: [(u8, u8, u8); 4],
) -> PaletteRampDefinition {
    PaletteRampDefinition::from_anchors(
        id,
        name,
        anchors.map(|(red, green, blue)| ColorRgba8::opaque(red, green, blue)),
    )
}

fn build_textures() -> Vec<TextureDefinition> {
    // Shared texel patterns bake to one shared GPU layer and differ only by palette row, which is
    // intentional: hammered copper and workshop panel share panel geometry, refractory and worked
    // stone share masonry geometry.
    let panel_pattern = panel_pattern();
    vec![
        texture(
            TEXTURE_WOOD_SIDE,
            "wood grain side",
            &[RAMP_WOOD, RAMP_BARK],
            TextureAlphaMode::Opaque,
            wood_side_pattern(),
        ),
        texture(
            TEXTURE_WOOD_END,
            "wood growth rings",
            &[RAMP_WOOD, RAMP_BARK],
            TextureAlphaMode::Opaque,
            wood_end_pattern(),
        ),
        texture(
            TEXTURE_COPPER_ORE,
            "copper mineral in host stone",
            &[RAMP_STONE, RAMP_COPPER_MINERAL],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_COPPER_HAMMERED,
            "hammered copper",
            &[RAMP_COPPER_METAL, RAMP_COPPER_DARK],
            TextureAlphaMode::Opaque,
            panel_pattern,
        ),
        texture(
            TEXTURE_SLAG,
            "porous slag",
            &[RAMP_SLAG, RAMP_DARK_MINERAL],
            TextureAlphaMode::Opaque,
            slag_pattern(),
        ),
        texture(
            TEXTURE_MOLTEN_COPPER,
            "molten copper surface",
            &[RAMP_MOLTEN, RAMP_SLAG],
            TextureAlphaMode::Opaque,
            molten_pattern(),
        ),
        texture(
            TEXTURE_CRUSHED_ORE,
            "crushed copper ore",
            &[RAMP_STONE, RAMP_COPPER_MINERAL],
            TextureAlphaMode::Opaque,
            aggregate_pattern(),
        ),
        texture(
            TEXTURE_MACHINE_PANEL,
            "riveted workshop panel",
            &[RAMP_STEEL, RAMP_RUST],
            TextureAlphaMode::Opaque,
            panel_pattern,
        ),
        texture(
            TEXTURE_WORKING_METAL,
            "worn working metal",
            &[RAMP_STEEL, RAMP_RUST],
            TextureAlphaMode::Opaque,
            working_metal_pattern(),
        ),
        texture(
            TEXTURE_REFRACTORY,
            "sooted refractory brick",
            &[RAMP_REFRACTORY, RAMP_SOOT],
            TextureAlphaMode::Opaque,
            refractory_pattern(),
        ),
        texture(
            TEXTURE_CLAY_EARTH,
            "weathered earth",
            &[RAMP_CLAY_EARTH, RAMP_STONE],
            TextureAlphaMode::Opaque,
            soil_pattern(),
        ),
        texture(
            TEXTURE_SCREEN_MESH,
            "steel screen mesh",
            &[RAMP_TRANSPARENT, RAMP_STEEL],
            TextureAlphaMode::Cutout,
            screen_pattern(),
        ),
        texture(
            TEXTURE_STONE,
            "worked stone",
            &[RAMP_STONE, RAMP_SOOT],
            TextureAlphaMode::Opaque,
            refractory_pattern(),
        ),
        // These separate authored archaeological appearances reuse existing
        // indexed engraving and masonry GPU layers with different palettes.
        texture(
            TEXTURE_TEMPLE_DATA_PLATE,
            "tin identification plate surface",
            &[RAMP_STEEL, RAMP_DARK_MINERAL],
            TextureAlphaMode::Opaque,
            panel_pattern,
        ),
        texture(
            TEXTURE_TEMPLE_BEARING_HOUSING,
            "machined iron bearing housing",
            &[RAMP_STEEL, RAMP_RUST],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_TEMPLE_REFRACTORY_FIXTURE,
            "refractory heat-treatment lining",
            &[RAMP_REFRACTORY, RAMP_SOOT],
            TextureAlphaMode::Opaque,
            refractory_pattern(),
        ),
        texture(
            TEXTURE_TEMPLE_CORROSION_PANEL,
            "zinc corrosion protection plate",
            &[RAMP_STEEL, RAMP_SOOT],
            TextureAlphaMode::Opaque,
            working_metal_pattern(),
        ),
        texture(
            TEXTURE_HEMATITE_ORE,
            "hematite ore surface",
            &[RAMP_RUST, RAMP_STONE],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_CASSITERITE_ORE,
            "cassiterite ore surface",
            &[RAMP_STEEL, RAMP_STONE],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_SPHALERITE_ORE,
            "sphalerite ore surface",
            &[RAMP_DARK_MINERAL, RAMP_RUST],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_MAGNETITE_ORE,
            "magnetite ore surface",
            &[RAMP_DARK_MINERAL, RAMP_STEEL],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_GALENA_ORE,
            "galena ore surface",
            &[RAMP_STEEL, RAMP_DARK_MINERAL],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_PYRITE_ORE,
            "pyrite ore surface",
            &[RAMP_RUST, RAMP_COPPER_MINERAL],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_GRAPHITE_ORE,
            "graphite ore surface",
            &[RAMP_SOOT, RAMP_STEEL],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_QUARTZ_ORE,
            "quartz ore surface",
            &[RAMP_STONE, RAMP_REFRACTORY],
            TextureAlphaMode::Opaque,
            ore_pattern(),
        ),
        texture(
            TEXTURE_MOLTEN_IRON,
            "molten iron surface",
            &[RAMP_MOLTEN, RAMP_RUST],
            TextureAlphaMode::Opaque,
            molten_pattern(),
        ),
        texture(
            TEXTURE_MOLTEN_TIN,
            "molten tin surface",
            &[RAMP_MOLTEN, RAMP_STEEL],
            TextureAlphaMode::Opaque,
            molten_pattern(),
        ),
        texture(
            TEXTURE_MOLTEN_ZINC,
            "molten zinc surface",
            &[RAMP_MOLTEN, RAMP_SOOT],
            TextureAlphaMode::Opaque,
            molten_pattern(),
        ),
        // Bark shares the wood-grain layer with a darker palette, so it adds no GPU layer.
        texture(
            TEXTURE_BARK,
            "living bark",
            &[RAMP_LIVING_BARK, RAMP_BARK],
            TextureAlphaMode::Opaque,
            wood_side_pattern(),
        ),
        texture(
            TEXTURE_HOST_ROCK,
            "fractured host rock",
            &[RAMP_STONE, RAMP_DARK_MINERAL],
            TextureAlphaMode::Opaque,
            host_rock_pattern(),
        ),
        texture(
            TEXTURE_FOLIAGE,
            "leaf clusters",
            &[RAMP_TRANSPARENT, RAMP_FOLIAGE],
            TextureAlphaMode::Cutout,
            foliage_pattern(),
        ),
        texture(
            TEXTURE_BIRCH_BARK,
            "birch bark and lenticels",
            &[RAMP_BIRCH_BARK, RAMP_LIVING_BARK],
            TextureAlphaMode::Opaque,
            birch_bark_pattern(),
        ),
        texture(
            TEXTURE_NEEDLES,
            "evergreen needle sprays",
            &[RAMP_TRANSPARENT, RAMP_FOLIAGE],
            TextureAlphaMode::Cutout,
            needle_pattern(),
        ),
    ]
}

fn texture(
    id: TextureId,
    name: &'static str,
    ramps: &[PaletteRampId],
    alpha_mode: TextureAlphaMode,
    texels: [PackedTexel; TEXTURE_TEXEL_COUNT],
) -> TextureDefinition {
    TextureDefinition::new(
        id,
        name,
        TexturePalette::new(ramps.to_vec()),
        alpha_mode,
        texels,
    )
}

fn build_block_appearances() -> Vec<BlockAppearanceDefinition> {
    vec![
        BlockAppearanceDefinition::top_side_bottom(
            BLOCK_TIMBER,
            "timber block",
            TEXTURE_WOOD_END,
            TEXTURE_WOOD_SIDE,
            TEXTURE_WOOD_END,
        ),
        BlockAppearanceDefinition::uniform(BLOCK_STONE, "stone block", TEXTURE_STONE),
        BlockAppearanceDefinition::uniform(
            BLOCK_COPPER_ORE,
            "copper ore block",
            TEXTURE_COPPER_ORE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_COPPER,
            "hammered copper block",
            TEXTURE_COPPER_HAMMERED,
        ),
        BlockAppearanceDefinition::top_side_bottom(
            BLOCK_TEMPLE_DATA_PLATE,
            "tin identification plate array",
            TEXTURE_TEMPLE_DATA_PLATE,
            TEXTURE_TEMPLE_DATA_PLATE,
            TEXTURE_TEMPLE_DATA_PLATE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_TEMPLE_BEARING_HOUSING,
            "iron bearing housing",
            TEXTURE_TEMPLE_BEARING_HOUSING,
        ),
        BlockAppearanceDefinition::top_side_bottom(
            BLOCK_TEMPLE_REFRACTORY_FIXTURE,
            "stone refractory support fixture",
            TEXTURE_REFRACTORY,
            TEXTURE_TEMPLE_REFRACTORY_FIXTURE,
            TEXTURE_STONE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_TEMPLE_CORROSION_PANEL,
            "zinc corrosion protection panel",
            TEXTURE_TEMPLE_CORROSION_PANEL,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_HEMATITE_ORE,
            "hematite ore",
            TEXTURE_HEMATITE_ORE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_CASSITERITE_ORE,
            "cassiterite ore",
            TEXTURE_CASSITERITE_ORE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_SPHALERITE_ORE,
            "sphalerite ore",
            TEXTURE_SPHALERITE_ORE,
        ),
        BlockAppearanceDefinition::uniform(
            BLOCK_MAGNETITE_ORE,
            "magnetite ore",
            TEXTURE_MAGNETITE_ORE,
        ),
        BlockAppearanceDefinition::uniform(BLOCK_GALENA_ORE, "galena ore", TEXTURE_GALENA_ORE),
        BlockAppearanceDefinition::uniform(BLOCK_PYRITE_ORE, "pyrite ore", TEXTURE_PYRITE_ORE),
        BlockAppearanceDefinition::uniform(
            BLOCK_GRAPHITE_ORE,
            "graphite ore",
            TEXTURE_GRAPHITE_ORE,
        ),
        BlockAppearanceDefinition::uniform(BLOCK_QUARTZ_ORE, "quartz ore", TEXTURE_QUARTZ_ORE),
        BlockAppearanceDefinition::uniform(BLOCK_HOST_ROCK, "host rock", TEXTURE_HOST_ROCK),
        BlockAppearanceDefinition::uniform(BLOCK_SOIL, "weathered soil", TEXTURE_CLAY_EARTH),
        BlockAppearanceDefinition::uniform(BLOCK_FOLIAGE, "tree foliage", TEXTURE_FOLIAGE),
        BlockAppearanceDefinition::top_side_bottom(
            BLOCK_TREE_TRUNK,
            "living tree trunk",
            TEXTURE_WOOD_END,
            TEXTURE_BARK,
            TEXTURE_WOOD_END,
        ),
    ]
}

#[cfg(test)]
#[path = "textures_tests.rs"]
mod tests;
