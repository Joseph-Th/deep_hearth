//! Exact, authored two-reactant chemical transformations.

use super::PoweredOreProcessProfile;
use crate::content::{
    FORM_CAPTURED_GAS, FORM_CHIP, FORM_CRUSHED, FORM_MATTE, FORM_MOLTEN, FORM_SCRAP,
    MATERIAL_CARBON_MONOXIDE, MATERIAL_CASSITERITE, MATERIAL_GALENA, MATERIAL_GRAPHITE,
    MATERIAL_IRON, MATERIAL_IRON_SULFIDE, MATERIAL_LEAD, MATERIAL_TIN,
};
use crate::core::quantity::{Mass, Temperature};
use crate::energy::EnergyCarrier;
use crate::material::CommodityKey;
use crate::production::ProcessId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChemicalReactionKind {
    LeadPrecipitation,
    TinReduction,
}

/// Smallest exact whole-milligram charge for the authored reaction. The
/// product streams remain distinct, including captured exhaust.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChemicalCharge {
    pub ore: CommodityKey,
    pub ore_mass: Mass,
    pub reductant: CommodityKey,
    pub alternative_reductant: Option<CommodityKey>,
    pub reductant_mass: Mass,
    pub primary: CommodityKey,
    pub primary_mass: Mass,
    pub residue: CommodityKey,
    pub residue_mass: Mass,
}

impl ChemicalCharge {
    #[must_use]
    pub fn matches_reductant(self, commodity: CommodityKey) -> bool {
        self.reductant == commodity || self.alternative_reductant == Some(commodity)
    }
}

impl ChemicalReactionKind {
    #[must_use]
    pub const fn charge(self) -> ChemicalCharge {
        match self {
            // One-fifth of the balanced PbS + Fe displacement.
            Self::LeadPrecipitation => ChemicalCharge {
                ore: CommodityKey::new(MATERIAL_GALENA, FORM_CRUSHED),
                ore_mass: Mass::from_milligrams(47_852),
                reductant: CommodityKey::new(MATERIAL_IRON, FORM_SCRAP),
                alternative_reductant: Some(CommodityKey::new(MATERIAL_IRON, FORM_CHIP)),
                reductant_mass: Mass::from_milligrams(11_169),
                primary: CommodityKey::new(MATERIAL_LEAD, FORM_MOLTEN),
                primary_mass: Mass::from_milligrams(41_440),
                residue: CommodityKey::new(MATERIAL_IRON_SULFIDE, FORM_MATTE),
                residue_mass: Mass::from_milligrams(17_581),
            },
            // Half of the balanced SnO2 + 2C -> Sn + 2CO reaction.
            Self::TinReduction => ChemicalCharge {
                ore: CommodityKey::new(MATERIAL_CASSITERITE, FORM_CRUSHED),
                ore_mass: Mass::from_milligrams(75_354),
                reductant: CommodityKey::new(MATERIAL_GRAPHITE, FORM_CRUSHED),
                alternative_reductant: None,
                reductant_mass: Mass::from_milligrams(12_011),
                primary: CommodityKey::new(MATERIAL_TIN, FORM_MOLTEN),
                primary_mass: Mass::from_milligrams(59_355),
                residue: CommodityKey::new(MATERIAL_CARBON_MONOXIDE, FORM_CAPTURED_GAS),
                residue_mass: Mass::from_milligrams(28_010),
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChemicalReactionDefinition {
    process: ProcessId,
    kind: ChemicalReactionKind,
    profile: PoweredOreProcessProfile,
    operating_temperature: Temperature,
}

impl ChemicalReactionDefinition {
    #[must_use]
    pub const fn new(
        process: ProcessId,
        kind: ChemicalReactionKind,
        profile: PoweredOreProcessProfile,
        operating_temperature: Temperature,
    ) -> Self {
        Self {
            process,
            kind,
            profile,
            operating_temperature,
        }
    }
    #[must_use]
    pub const fn process(self) -> ProcessId {
        self.process
    }
    #[must_use]
    pub const fn kind(self) -> ChemicalReactionKind {
        self.kind
    }
    #[must_use]
    pub const fn charge(self) -> ChemicalCharge {
        self.kind.charge()
    }
    #[must_use]
    pub const fn operating_profile(self) -> PoweredOreProcessProfile {
        self.profile
    }
    #[must_use]
    pub const fn operating_temperature(self) -> Temperature {
        self.operating_temperature
    }
    #[must_use]
    pub const fn energy_carrier(self) -> EnergyCarrier {
        self.profile.energy_carrier()
    }
}
