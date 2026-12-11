//! Built-in axial structural response profiles.

use super::{
    FORM_BOARD, FORM_ELECTRICAL_WINDING, FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG, FORM_LUMP,
    FORM_REINFORCEMENT, MATERIAL_COPPER, MATERIAL_STONE, MATERIAL_WOOD,
};
use crate::core::quantity::{Area, Length, Mass};
use crate::material::{CommodityKey, MaterialRegistry};
use crate::structural::{
    StructuralGeometryError, StructuralLoadMode, StructuralProfileDefinition, StructuralProfileId,
    StructuralRegistry, calculate_prismatic_material_mass_ceiling,
};

pub const STRUCTURAL_PROFILE_AXIAL_COMPRESSION: StructuralProfileId = StructuralProfileId::new(1);
pub const STRUCTURAL_PROFILE_AXIAL_TENSION: StructuralProfileId = StructuralProfileId::new(2);
/// A wooden coupling roller supported on a single stone footing, connecting
/// opposed one-voxel mechanical ports. Unlike framing, it transmits shaft work.
pub const STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING: StructuralProfileId =
    StructuralProfileId::new(3);
/// A grounded pair of copper conductors represented by one cell's material stock.
pub const STRUCTURAL_PROFILE_COPPER_CONDUCTOR: StructuralProfileId = StructuralProfileId::new(4);
/// A timber 1:1 geared coupling redirects mechanical work between axes.
pub const STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION: StructuralProfileId =
    StructuralProfileId::new(5);
/// A shallow copper gravity channel folded from hammered plate stock.
pub const STRUCTURAL_PROFILE_COPPER_CHANNEL: StructuralProfileId = StructuralProfileId::new(6);
/// Authored vertical board sections spanning the X or Z axis of one cell.
pub const STRUCTURAL_PROFILE_TIMBER_WALL_X: StructuralProfileId = StructuralProfileId::new(7);
pub const STRUCTURAL_PROFILE_TIMBER_WALL_Z: StructuralProfileId = StructuralProfileId::new(8);
/// A one-cell board deck wedged between opposite natural terrain faces.
pub const STRUCTURAL_PROFILE_TIMBER_SPAN_X: StructuralProfileId = StructuralProfileId::new(9);
pub const STRUCTURAL_PROFILE_TIMBER_SPAN_Z: StructuralProfileId = StructuralProfileId::new(10);
const STRUCTURAL_PROFILE_TIMBER_GATE_X: StructuralProfileId = StructuralProfileId::new(11);
const STRUCTURAL_PROFILE_TIMBER_GATE_Z: StructuralProfileId = StructuralProfileId::new(12);
/// One metre tall and wide, ten millimetres thick: 6.5 kg of boards.
const BASIC_TIMBER_WALL_CROSS_SECTION: Area = Area::from_square_millimeters(10_000);
/// Familiar one-voxel timber post used by the first direct pointed-face build gesture.
pub const BASIC_TIMBER_POST_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_TIMBER_POST_CROSS_SECTION: Area = Area::from_square_millimeters(5_000);
/// One square metre of 10 mm solid timber boarding used by the first overhead-cover gesture.
/// At the authored 650 kg/m3 wood density this embodies exactly 6.5 kg of material.
pub const BASIC_TIMBER_COVER_PANEL_THICKNESS: Length = Length::from_micrometers(10_000);
pub const BASIC_TIMBER_COVER_PANEL_AREA: Area = Area::from_square_millimeters(1_000_000);
/// A one-metre, ~195 g rough wood roller, fabricated from the ordinary 200 g handle form.
pub const BASIC_TIMBER_DRIVE_COUPLING_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_TIMBER_DRIVE_COUPLING_CROSS_SECTION: Area = Area::from_square_millimeters(300);
/// One metre of conductor stock: 53.76 g at the authored copper density.
pub const BASIC_COPPER_CONDUCTOR_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_COPPER_CONDUCTOR_CROSS_SECTION: Area = Area::from_square_millimeters(6);
/// Equivalent timber prism for a 1.95 kg geared coupling shaped from wheel stock.
pub const BASIC_TIMBER_GEARED_JUNCTION_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_TIMBER_GEARED_JUNCTION_CROSS_SECTION: Area = Area::from_square_millimeters(3_000);
/// One metre of narrow folded copper sheet, representing 448 g of copper.
pub const BASIC_COPPER_CHANNEL_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_COPPER_CHANNEL_CROSS_SECTION: Area = Area::from_square_millimeters(50);
/// A one-metre stone compression column with a 3000 mm2 section.
/// It is a narrow structural prism, not a cubic metre of terrain.
pub const BASIC_STONE_COLUMN_LENGTH: Length = Length::from_micrometers(1_000_000);
pub const BASIC_STONE_COLUMN_CROSS_SECTION: Area = Area::from_square_millimeters(3_000);

/// The authored one-cell members constructible through ordinary placement.
/// Both admission and definition-level discovery use these same physical specifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasicStructuralMember {
    Post,
    Panel,
    Roller,
    Conductor,
    GearedJunction,
    Channel,
    StoneColumn,
    WallX,
    WallZ,
    SpanX,
    SpanZ,
    GateX,
    GateZ,
}

impl BasicStructuralMember {
    pub const ALL: [Self; 13] = [
        Self::Post,
        Self::Panel,
        Self::Roller,
        Self::Conductor,
        Self::GearedJunction,
        Self::Channel,
        Self::StoneColumn,
        Self::WallX,
        Self::WallZ,
        Self::SpanX,
        Self::SpanZ,
        Self::GateX,
        Self::GateZ,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Post => "timber shelter post and framing",
            Self::Panel => "timber shelter panel",
            Self::Roller => "timber mechanical transmission roller",
            Self::Conductor => "copper electrical conductor",
            Self::GearedJunction => "timber geared shaft junction",
            Self::Channel => "copper gravity water channel",
            Self::StoneColumn => "stone compression column",
            Self::WallX => "timber wall east-west",
            Self::WallZ => "timber wall north-south",
            Self::SpanX => "timber terrain span east-west",
            Self::SpanZ => "timber terrain span north-south",
            Self::GateX => "timber gate east-west",
            Self::GateZ => "timber gate north-south",
        }
    }

    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        match self {
            Self::Post => CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            Self::Panel
            | Self::WallX
            | Self::WallZ
            | Self::SpanX
            | Self::SpanZ
            | Self::GateX
            | Self::GateZ => CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
            Self::Roller => CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Self::Conductor => CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
            Self::GearedJunction => CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
            Self::Channel => CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
            Self::StoneColumn => CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
        }
    }

    /// Transmission segments and unbraced stone columns require terrain grounding.
    #[must_use]
    pub const fn requires_grounding(self) -> bool {
        matches!(
            self,
            Self::Roller
                | Self::Conductor
                | Self::GearedJunction
                | Self::Channel
                | Self::StoneColumn
                | Self::SpanX
                | Self::SpanZ
                | Self::GateX
                | Self::GateZ
        )
    }

    #[must_use]
    pub fn from_commodity(commodity: CommodityKey) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.commodity() == commodity)
    }

    #[must_use]
    pub const fn is_wall(self) -> bool {
        matches!(self, Self::WallX | Self::WallZ)
    }

    #[must_use]
    pub const fn is_gate(self) -> bool {
        matches!(self, Self::GateX | Self::GateZ)
    }

    #[must_use]
    pub fn from_gate_profile(profile: StructuralProfileId) -> Option<Self> {
        match profile {
            STRUCTURAL_PROFILE_TIMBER_GATE_X => Some(Self::GateX),
            STRUCTURAL_PROFILE_TIMBER_GATE_Z => Some(Self::GateZ),
            _ => None,
        }
    }

    #[must_use]
    pub const fn terrain_span_faces(self) -> Option<[crate::spatial::CubeFace; 2]> {
        use crate::spatial::CubeFace;
        match self {
            Self::SpanX => Some([CubeFace::West, CubeFace::East]),
            Self::SpanZ => Some([CubeFace::North, CubeFace::South]),
            _ => None,
        }
    }

    #[must_use]
    pub fn from_terrain_span_profile(profile: StructuralProfileId) -> Option<Self> {
        match profile {
            STRUCTURAL_PROFILE_TIMBER_SPAN_X => Some(Self::SpanX),
            STRUCTURAL_PROFILE_TIMBER_SPAN_Z => Some(Self::SpanZ),
            _ => None,
        }
    }

    #[must_use]
    pub const fn dimensions(self) -> (Length, Area) {
        match self {
            Self::Post => (BASIC_TIMBER_POST_LENGTH, BASIC_TIMBER_POST_CROSS_SECTION),
            Self::Panel | Self::SpanX | Self::SpanZ => (
                BASIC_TIMBER_COVER_PANEL_THICKNESS,
                BASIC_TIMBER_COVER_PANEL_AREA,
            ),
            Self::Roller => (
                BASIC_TIMBER_DRIVE_COUPLING_LENGTH,
                BASIC_TIMBER_DRIVE_COUPLING_CROSS_SECTION,
            ),
            Self::Conductor => (
                BASIC_COPPER_CONDUCTOR_LENGTH,
                BASIC_COPPER_CONDUCTOR_CROSS_SECTION,
            ),
            Self::GearedJunction => (
                BASIC_TIMBER_GEARED_JUNCTION_LENGTH,
                BASIC_TIMBER_GEARED_JUNCTION_CROSS_SECTION,
            ),
            Self::Channel => (
                BASIC_COPPER_CHANNEL_LENGTH,
                BASIC_COPPER_CHANNEL_CROSS_SECTION,
            ),
            Self::StoneColumn => (BASIC_STONE_COLUMN_LENGTH, BASIC_STONE_COLUMN_CROSS_SECTION),
            Self::WallX | Self::WallZ => {
                (BASIC_TIMBER_POST_LENGTH, BASIC_TIMBER_WALL_CROSS_SECTION)
            }
            // 990 mm wide, 10 mm thick and 1 m tall. The 10 mm
            // clearance leaves the complete hinge sweep inside its cell.
            Self::GateX | Self::GateZ => (
                BASIC_TIMBER_POST_LENGTH,
                Area::from_square_millimeters(9_900),
            ),
        }
    }

    #[must_use]
    pub const fn profile(self) -> StructuralProfileId {
        match self {
            Self::Post | Self::Panel | Self::StoneColumn => STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            Self::Roller => STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
            Self::Conductor => STRUCTURAL_PROFILE_COPPER_CONDUCTOR,
            Self::GearedJunction => STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION,
            Self::Channel => STRUCTURAL_PROFILE_COPPER_CHANNEL,
            Self::WallX => STRUCTURAL_PROFILE_TIMBER_WALL_X,
            Self::WallZ => STRUCTURAL_PROFILE_TIMBER_WALL_Z,
            Self::SpanX => STRUCTURAL_PROFILE_TIMBER_SPAN_X,
            Self::SpanZ => STRUCTURAL_PROFILE_TIMBER_SPAN_Z,
            Self::GateX => STRUCTURAL_PROFILE_TIMBER_GATE_X,
            Self::GateZ => STRUCTURAL_PROFILE_TIMBER_GATE_Z,
        }
    }

    pub fn required_mass(
        self,
        materials: &MaterialRegistry,
    ) -> Result<Mass, StructuralGeometryError> {
        let (length, area) = self.dimensions();
        calculate_prismatic_material_mass_ceiling(
            materials,
            self.commodity().material(),
            area,
            length,
        )
    }
}

pub(crate) fn build_structural_registry() -> StructuralRegistry {
    StructuralRegistry::new([
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            "axial compression",
            StructuralLoadMode::Compression,
            600_000,
            850_000,
            900_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_AXIAL_TENSION,
            "axial tension",
            StructuralLoadMode::Tension,
            550_000,
            800_000,
            850_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
            "timber mechanical transmission roller",
            StructuralLoadMode::Compression,
            550_000,
            800_000,
            850_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_COPPER_CONDUCTOR,
            "copper electrical conductor",
            StructuralLoadMode::Compression,
            550_000,
            800_000,
            850_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_TIMBER_GEARED_JUNCTION,
            "timber geared shaft junction",
            StructuralLoadMode::Compression,
            550_000,
            800_000,
            850_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_COPPER_CHANNEL,
            "copper gravity water channel",
            StructuralLoadMode::Compression,
            550_000,
            800_000,
            850_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_TIMBER_WALL_X,
            "timber wall east-west",
            StructuralLoadMode::Compression,
            600_000,
            850_000,
            900_000,
        ),
        StructuralProfileDefinition::new(
            STRUCTURAL_PROFILE_TIMBER_WALL_Z,
            "timber wall north-south",
            StructuralLoadMode::Compression,
            600_000,
            850_000,
            900_000,
        ),
        terrain_span_profile(
            STRUCTURAL_PROFILE_TIMBER_SPAN_X,
            "timber terrain span east-west",
        ),
        terrain_span_profile(
            STRUCTURAL_PROFILE_TIMBER_SPAN_Z,
            "timber terrain span north-south",
        ),
        terrain_span_profile(STRUCTURAL_PROFILE_TIMBER_GATE_X, "timber gate east-west"),
        terrain_span_profile(STRUCTURAL_PROFILE_TIMBER_GATE_Z, "timber gate north-south"),
    ])
}

/// Explicit conservative bearing limit for the authored one-metre board span;
/// the axial material strength alone cannot establish a plate's bending strength.
fn terrain_span_profile(id: StructuralProfileId, name: &str) -> StructuralProfileDefinition {
    StructuralProfileDefinition::new(
        id,
        name,
        StructuralLoadMode::Compression,
        600_000,
        850_000,
        900_000,
    )
    .with_capacity_ceiling(crate::core::quantity::Force::from_millinewtons(1_500_000))
}
