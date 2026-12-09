//! Built-in axial structural response profiles.

use super::{FORM_BOARD, FORM_HANDLE, FORM_LOG, MATERIAL_WOOD};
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

/// The authored one-cell members constructible through ordinary timber placement.
/// Both admission and definition-level discovery use these same physical specifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BasicTimberMember {
    Post,
    Panel,
    Roller,
}

impl BasicTimberMember {
    pub const ALL: [Self; 3] = [Self::Post, Self::Panel, Self::Roller];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Post => "timber shelter post and framing",
            Self::Panel => "timber shelter panel",
            Self::Roller => "timber mechanical transmission roller",
        }
    }

    #[must_use]
    pub const fn commodity(self) -> CommodityKey {
        CommodityKey::new(
            MATERIAL_WOOD,
            match self {
                Self::Post => FORM_LOG,
                Self::Panel => FORM_BOARD,
                Self::Roller => FORM_HANDLE,
            },
        )
    }

    #[must_use]
    pub fn from_commodity(commodity: CommodityKey) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.commodity() == commodity)
    }

    #[must_use]
    pub const fn dimensions(self) -> (Length, Area) {
        match self {
            Self::Post => (BASIC_TIMBER_POST_LENGTH, BASIC_TIMBER_POST_CROSS_SECTION),
            Self::Panel => (
                BASIC_TIMBER_COVER_PANEL_THICKNESS,
                BASIC_TIMBER_COVER_PANEL_AREA,
            ),
            Self::Roller => (
                BASIC_TIMBER_DRIVE_COUPLING_LENGTH,
                BASIC_TIMBER_DRIVE_COUPLING_CROSS_SECTION,
            ),
        }
    }

    #[must_use]
    pub const fn profile(self) -> StructuralProfileId {
        match self {
            Self::Post | Self::Panel => STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            Self::Roller => STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING,
        }
    }

    pub fn required_mass(
        self,
        materials: &MaterialRegistry,
    ) -> Result<Mass, StructuralGeometryError> {
        let (length, area) = self.dimensions();
        calculate_prismatic_material_mass_ceiling(materials, MATERIAL_WOOD, area, length)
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
    ])
}
