//! Primitive workshop, mining, processing, and first-mechanization object appearances.

use crate::texture::ObjectAppearanceDefinition;

use super::super::{
    OBJECT_CLAY_GREENWARE_CROCK, OBJECT_COPPER_HAND_SAW, OBJECT_COPPER_PLATE_SIZING_SCREEN,
    OBJECT_COPPER_REINFORCED_HAND_CRANK, OBJECT_COPPER_REINFORCED_PICK,
    OBJECT_COPPER_REINFORCED_STONE_CRUSHER, OBJECT_COPPER_REINFORCED_STONE_QUARRY_PICK,
    OBJECT_COPPER_REINFORCED_STONE_ROTARY_QUERN, OBJECT_COPPER_REINFORCED_STONE_SEPARATOR,
    OBJECT_COPPER_REINFORCEMENT, OBJECT_COPPER_SAW_BLADE, OBJECT_COPPER_SCREEN_PLATE,
    OBJECT_COPPER_STONE_CHISEL, OBJECT_EXPANDED_FUELED_COPPER_CRUCIBLE, OBJECT_FIRED_CERAMIC_CROCK,
    OBJECT_FIRED_CERAMIC_INGOT_MOLD, OBJECT_FLINT_CUTTING_HEAD, OBJECT_FLINT_FLAKES,
    OBJECT_FLINT_NODULE, OBJECT_FLINT_WOODWORKING_KNIFE, OBJECT_FUELED_COPPER_CRUCIBLE,
    OBJECT_GRAVITY_SEPARATOR, OBJECT_GREENWARE_INGOT_MOLD, OBJECT_IRON_PICK, OBJECT_IRON_PICK_HEAD,
    OBJECT_STONE_COBBING_HAMMER, OBJECT_STONE_CRUSHER, OBJECT_STONE_DIGGING_SHOVEL,
    OBJECT_STONE_FLYWHEEL_PUMP_DRILL, OBJECT_STONE_GEOLOGICAL_HAMMER, OBJECT_STONE_HAND_CRANK,
    OBJECT_STONE_MORTAR_AND_PESTLE, OBJECT_STONE_PICK, OBJECT_STONE_PIT_KILN,
    OBJECT_STONE_QUARRY_PICK, OBJECT_STONE_ROTARY_QUERN, OBJECT_STONE_SEPARATOR,
    OBJECT_STONE_SPEAR, OBJECT_TIMBER_FLYWHEEL_GRINDING_BENCH, OBJECT_TIMBER_FLYWHEEL_LATHE,
    OBJECT_TIMBER_RIDDLE_PANEL, OBJECT_TIMBER_RIDDLE_SIZING_SCREEN, OBJECT_TIMBER_SPINDLE_DRILL,
    OBJECT_TIMBER_SPRING_POLE_LATHE, OBJECT_TIMBER_TREADLE_DRIVE, OBJECT_TIMBER_TREADLE_GRINDSTONE,
    OBJECT_WOODEN_CLUB, TEXTURE_CLAY_EARTH, TEXTURE_COPPER_HAMMERED, TEXTURE_MACHINE_PANEL,
    TEXTURE_REFRACTORY, TEXTURE_SCREEN_MESH, TEXTURE_STONE, TEXTURE_TEMPLE_BEARING_HOUSING,
    TEXTURE_WOOD_END, TEXTURE_WOOD_SIDE, TEXTURE_WORKING_METAL,
};
use super::object;

pub(super) fn definitions() -> impl Iterator<Item = ObjectAppearanceDefinition> {
    [
        object(
            OBJECT_GREENWARE_INGOT_MOLD,
            "shaped unfired ingot cavity",
            &[TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_FIRED_CERAMIC_INGOT_MOLD,
            "fired ceramic ingot cavity",
            &[TEXTURE_REFRACTORY, TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_CLAY_GREENWARE_CROCK,
            "unfired clay greenware crock",
            &[TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_FIRED_CERAMIC_CROCK,
            "fired ceramic crock",
            &[TEXTURE_REFRACTORY, TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_STONE_PIT_KILN,
            "clay-lined stone pit kiln",
            &[TEXTURE_STONE, TEXTURE_REFRACTORY, TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_FUELED_COPPER_CRUCIBLE,
            "drafted ceramic copper crucible furnace",
            &[TEXTURE_STONE, TEXTURE_REFRACTORY, TEXTURE_CLAY_EARTH],
        ),
        object(
            OBJECT_EXPANDED_FUELED_COPPER_CRUCIBLE,
            "expanded drafted ceramic copper crucible furnace",
            &[TEXTURE_STONE, TEXTURE_REFRACTORY, TEXTURE_CLAY_EARTH],
        ),
        object(OBJECT_FLINT_NODULE, "flint nodule", &[TEXTURE_STONE]),
        object(
            OBJECT_FLINT_CUTTING_HEAD,
            "knapped flint blade",
            &[TEXTURE_STONE],
        ),
        object(
            OBJECT_FLINT_FLAKES,
            "flint knapping flakes",
            &[TEXTURE_STONE],
        ),
        object(
            OBJECT_FLINT_WOODWORKING_KNIFE,
            "hafted flint woodworking knife",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_COPPER_HAND_SAW,
            "handheld copper frame saw",
            &[TEXTURE_COPPER_HAMMERED, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_COPPER_STONE_CHISEL,
            "hafted copper stone chisel",
            &[TEXTURE_COPPER_HAMMERED, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_WOODEN_CLUB,
            "rough wooden club",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_STONE_SPEAR,
            "hafted stone spear",
            &[TEXTURE_WOOD_SIDE, TEXTURE_STONE],
        ),
        object(
            OBJECT_IRON_PICK_HEAD,
            "iron mining head",
            &[TEXTURE_TEMPLE_BEARING_HOUSING],
        ),
        object(
            OBJECT_IRON_PICK,
            "iron mining pick",
            &[TEXTURE_TEMPLE_BEARING_HOUSING, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_PICK,
            "knapped stone pick",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_DIGGING_SHOVEL,
            "knapped stone digging shovel",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_STONE_HAND_CRANK,
            "stone hand crank",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_COPPER_REINFORCED_PICK,
            "copper-reinforced stone pick",
            &[TEXTURE_STONE, TEXTURE_COPPER_HAMMERED, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_COPPER_REINFORCED_HAND_CRANK,
            "copper-reinforced stone hand crank",
            &[TEXTURE_STONE, TEXTURE_COPPER_HAMMERED, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_QUARRY_PICK,
            "heavy stone quarry pick",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_COPPER_REINFORCED_STONE_QUARRY_PICK,
            "copper-reinforced heavy quarry pick",
            &[
                TEXTURE_STONE,
                TEXTURE_COPPER_HAMMERED,
                TEXTURE_WOOD_SIDE,
                TEXTURE_WOOD_END,
            ],
        ),
        object(
            OBJECT_TIMBER_TREADLE_DRIVE,
            "timber foot-treadle drive",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_STONE_CRUSHER,
            "stone toggle crusher",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_SEPARATOR,
            "stone rocking separator",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_SCREEN_MESH],
        ),
        object(
            OBJECT_COPPER_REINFORCED_STONE_CRUSHER,
            "copper-reinforced stone toggle crusher",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_COPPER_HAMMERED],
        ),
        object(
            OBJECT_COPPER_REINFORCED_STONE_SEPARATOR,
            "copper-reinforced stone rocking separator",
            &[
                TEXTURE_STONE,
                TEXTURE_WOOD_SIDE,
                TEXTURE_SCREEN_MESH,
                TEXTURE_COPPER_HAMMERED,
            ],
        ),
        object(
            OBJECT_GRAVITY_SEPARATOR,
            "workshop gravity separator",
            &[
                TEXTURE_MACHINE_PANEL,
                TEXTURE_WORKING_METAL,
                TEXTURE_SCREEN_MESH,
            ],
        ),
        object(
            OBJECT_COPPER_REINFORCEMENT,
            "cold-worked copper reinforcement",
            &[TEXTURE_COPPER_HAMMERED],
        ),
        object(
            OBJECT_COPPER_SCREEN_PLATE,
            "perforated copper sizing screen plate",
            &[TEXTURE_SCREEN_MESH, TEXTURE_COPPER_HAMMERED],
        ),
        object(
            OBJECT_COPPER_SAW_BLADE,
            "toothed copper frame-saw blade",
            &[TEXTURE_COPPER_HAMMERED, TEXTURE_WORKING_METAL],
        ),
        object(
            OBJECT_STONE_ROTARY_QUERN,
            "stone rotary quern",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_COPPER_REINFORCED_STONE_ROTARY_QUERN,
            "copper-reinforced stone rotary quern",
            &[
                TEXTURE_STONE,
                TEXTURE_COPPER_HAMMERED,
                TEXTURE_WOOD_SIDE,
                TEXTURE_WOOD_END,
            ],
        ),
        object(
            OBJECT_COPPER_PLATE_SIZING_SCREEN,
            "timber-framed copper shaker screen",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END, TEXTURE_SCREEN_MESH],
        ),
        object(
            OBJECT_TIMBER_RIDDLE_PANEL,
            "slatted timber riddle panel",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_TIMBER_RIDDLE_SIZING_SCREEN,
            "timber riddle sizing screen",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_STONE_GEOLOGICAL_HAMMER,
            "stone geological sampling hammer",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_COBBING_HAMMER,
            "hafted stone cobbing hammer",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_STONE_MORTAR_AND_PESTLE,
            "stone ore mortar and pestle",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE],
        ),
        object(
            OBJECT_STONE_FLYWHEEL_PUMP_DRILL,
            "stone-flywheel pump drill",
            &[TEXTURE_STONE, TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END],
        ),
        object(
            OBJECT_TIMBER_SPINDLE_DRILL,
            "timber spindle drill",
            &[
                TEXTURE_WOOD_SIDE,
                TEXTURE_WOOD_END,
                TEXTURE_STONE,
                TEXTURE_COPPER_HAMMERED,
            ],
        ),
        object(
            OBJECT_TIMBER_SPRING_POLE_LATHE,
            "timber spring-pole lathe",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END, TEXTURE_STONE],
        ),
        object(
            OBJECT_TIMBER_FLYWHEEL_LATHE,
            "flywheel-driven timber lathe",
            &[
                TEXTURE_WOOD_SIDE,
                TEXTURE_WOOD_END,
                TEXTURE_STONE,
                TEXTURE_COPPER_HAMMERED,
            ],
        ),
        object(
            OBJECT_TIMBER_TREADLE_GRINDSTONE,
            "timber treadle grindstone",
            &[TEXTURE_WOOD_SIDE, TEXTURE_WOOD_END, TEXTURE_STONE],
        ),
        object(
            OBJECT_TIMBER_FLYWHEEL_GRINDING_BENCH,
            "flywheel-driven toolroom grindstone",
            &[
                TEXTURE_WOOD_SIDE,
                TEXTURE_WOOD_END,
                TEXTURE_STONE,
                TEXTURE_COPPER_HAMMERED,
            ],
        ),
    ]
    .into_iter()
}
