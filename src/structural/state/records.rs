//! Defines persistent structural member identity, geometry, lifecycle, loads, and embodiment.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::core::quantity::{Area, Force, Length, Mass};
use crate::core::time::SimulationTick;
use crate::inventory::{ConsumedMaterialTrace, checked_consumed_material_mass};
use crate::material::MaterialId;
use crate::spatial::VoxelBounds;

use super::super::definitions::StructuralProfileId;
use super::super::geometry::StructuralGeometryError;

/// Persistent identifier for one structural member record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StructuralElementId(pub(super) u32);

impl StructuralElementId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "structural element id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Structural lifecycle separates construction configuration from load-bearing participation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StructuralLifecycle {
    Planned,
    Active,
    Failed,
}

/// Physical origin of an externally resolved load contribution.
///
/// Each owning system updates only its own contribution so unrelated causes cannot overwrite one
/// another. Structural analysis consumes the sum and does not invent these source values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StructuralLoadKind {
    SelfWeight,
    Permanent,
    StoredMatter,
    Equipment,
    Fluid,
    Snow,
    Wind,
    Occupancy,
}

/// Immutable physical geometry of one structural member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct StructuralElementGeometry {
    pub(in crate::structural) bounds: VoxelBounds,
    pub(in crate::structural) length: Length,
    pub(in crate::structural) cross_section: Area,
}

impl StructuralElementGeometry {
    /// Builds validated prismatic member geometry before it can enter authoritative state.
    pub fn new(
        bounds: VoxelBounds,
        length: Length,
        cross_section: Area,
    ) -> Result<Self, StructuralGeometryError> {
        let geometry = Self {
            bounds,
            length,
            cross_section,
        };
        geometry.validate()?;
        Ok(geometry)
    }

    /// Rechecks geometry after a serialization or internal trust boundary.
    pub fn validate(self) -> Result<(), StructuralGeometryError> {
        if self.cross_section.is_zero() {
            return Err(StructuralGeometryError::ZeroCrossSection);
        }
        if self.length.is_zero() {
            return Err(StructuralGeometryError::ZeroLength);
        }
        Ok(())
    }

    #[must_use]
    pub const fn bounds(self) -> VoxelBounds {
        self.bounds
    }

    #[must_use]
    pub const fn length(self) -> Length {
        self.length
    }

    #[must_use]
    pub const fn cross_section(self) -> Area {
        self.cross_section
    }

    /// Reports whether this solid prism spans its complete horizontal voxel footprint.
    ///
    /// Plate bending and arbitrary orientation are not modeled yet. This narrow geometric
    /// convention lets a thin plate whose cross-section covers the represented X/Z footprint act
    /// as overhead coverage while ordinary posts and beams remain far below the threshold.
    #[must_use]
    pub fn covers_horizontal_footprint(self) -> bool {
        let min = self.bounds.min();
        let max = self.bounds.max_exclusive();
        let Some(x_voxels) = u128::try_from(i128::from(max.x()) - i128::from(min.x())).ok() else {
            return false;
        };
        let Some(z_voxels) = u128::try_from(i128::from(max.z()) - i128::from(min.z())).ok() else {
            return false;
        };
        let Some(required_mm2) = x_voxels
            .checked_mul(z_voxels)
            .and_then(|area| area.checked_mul(1_000_000))
        else {
            return false;
        };
        u128::from(self.cross_section.square_millimeters()) >= required_mm2
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StructuralElementGeometryRepresentation {
    bounds: VoxelBounds,
    length: Length,
    cross_section: Area,
}

impl<'de> Deserialize<'de> for StructuralElementGeometry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let representation = StructuralElementGeometryRepresentation::deserialize(deserializer)?;
        Self::new(
            representation.bounds,
            representation.length,
            representation.cross_section,
        )
        .map_err(serde::de::Error::custom)
    }
}

/// Immutable authored/runtime specification of one structural member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::structural) struct StructuralElementConfiguration {
    pub(in crate::structural) profile: StructuralProfileId,
    pub(in crate::structural) material: MaterialId,
    pub(in crate::structural) geometry: StructuralElementGeometry,
    pub(in crate::structural) is_grounded: bool,
}

/// Persistent physical and lifecycle state for one structural member.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuralElementRecord {
    pub(in crate::structural) id: StructuralElementId,
    pub(in crate::structural) configuration: StructuralElementConfiguration,
    pub(in crate::structural) embodied_material: Vec<ConsumedMaterialTrace>,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    pub(in crate::structural) loads: BTreeMap<StructuralLoadKind, Force>,
    pub(in crate::structural) lifecycle: StructuralLifecycle,
    pub(in crate::structural) is_cracked: bool,
    pub(in crate::structural) utility_blocked: bool,
    pub(in crate::structural) created_at: SimulationTick,
}

impl StructuralElementRecord {
    #[must_use]
    pub const fn id(&self) -> StructuralElementId {
        self.id
    }

    #[must_use]
    pub const fn profile(&self) -> StructuralProfileId {
        self.configuration.profile
    }

    #[must_use]
    pub const fn material(&self) -> MaterialId {
        self.configuration.material
    }

    #[must_use]
    pub const fn bounds(&self) -> VoxelBounds {
        self.configuration.geometry.bounds
    }

    #[must_use]
    pub const fn cross_section(&self) -> Area {
        self.configuration.geometry.cross_section
    }

    #[must_use]
    pub const fn length(&self) -> Length {
        self.configuration.geometry.length
    }

    #[must_use]
    pub const fn geometry(&self) -> StructuralElementGeometry {
        self.configuration.geometry
    }

    #[must_use]
    pub const fn is_grounded(&self) -> bool {
        self.configuration.is_grounded
    }

    /// Authored opposed side supports; ordinary members instead use their floor or graph.
    #[must_use]
    pub fn terrain_span_kind(&self) -> Option<crate::content::BasicStructuralMember> {
        crate::content::BasicStructuralMember::from_terrain_span_profile(self.profile())
    }

    /// Exact centered square footprint of an authored one-metre upright,
    /// expressed as local nanometre bounds [min, max). This is configuration
    /// geometry, independent of whether the member has been materialized.
    /// The integer ceiling square root preserves the represented section to
    /// within one nanometre of width.
    #[must_use]
    pub(crate) fn upright_horizontal_offsets(&self) -> Option<(i64, i64)> {
        use crate::content::BasicStructuralMember;
        if self.bounds().voxel_count() != Some(1) {
            return None;
        }
        let kind = [
            BasicStructuralMember::Post,
            BasicStructuralMember::StoneColumn,
        ]
        .into_iter()
        .find(|kind| {
            self.profile() == kind.profile()
                && self.material() == kind.commodity().material()
                && (self.length(), self.cross_section()) == kind.dimensions()
        })?;
        let (_, area) = kind.dimensions();
        let area_nm2 = u128::from(area.square_millimeters()) * 1_000_000_000_000;
        let root = area_nm2.isqrt();
        let width = i64::try_from(root + u128::from(root * root != area_nm2)).ok()?;
        let low = (crate::spatial::NANOMETERS_PER_VOXEL - width) / 2;
        Some((low, low + width))
    }

    /// Authored wall orientation, distinct from horizontal roof panels.
    #[must_use]
    pub fn wall_kind(&self) -> Option<crate::content::BasicStructuralMember> {
        use crate::content::BasicStructuralMember;
        [BasicStructuralMember::WallX, BasicStructuralMember::WallZ]
            .into_iter()
            .find(|kind| {
                self.profile() == kind.profile()
                    && self.material() == kind.commodity().material()
                    && self.bounds().voxel_count() == Some(1)
                    && (self.length(), self.cross_section()) == kind.dimensions()
            })
    }

    /// The authored closed orientation, independent of the current hinge position.
    #[must_use]
    pub fn timber_gate_kind(&self) -> Option<crate::content::BasicStructuralMember> {
        crate::content::BasicStructuralMember::from_gate_profile(self.profile())
    }

    #[must_use]
    pub fn timber_gate_open(&self) -> bool {
        self.timber_gate_kind().is_some() && self.utility_blocked
    }

    /// Both end positions occupy the same cell at the north-west hinge.
    /// The open leaf remains physical and blocks passage from its own side.
    fn gate_horizontal_offsets(&self) -> Option<[(i64, i64); 2]> {
        use crate::content::BasicStructuralMember;
        let long = (0, 990_000_000);
        let thin = (0, 10_000_000);
        match (self.timber_gate_kind()?, self.timber_gate_open()) {
            (BasicStructuralMember::GateX, false) | (BasicStructuralMember::GateZ, true) => {
                Some([long, thin])
            }
            (BasicStructuralMember::GateZ, false) | (BasicStructuralMember::GateX, true) => {
                Some([thin, long])
            }
            _ => None,
        }
    }

    /// Local airflow sees the leaf in its actual current orientation.
    #[must_use]
    pub(crate) fn wind_barrier_kind(&self) -> Option<crate::content::BasicStructuralMember> {
        use crate::content::BasicStructuralMember;
        if let Some([x, _]) = self.gate_horizontal_offsets() {
            return Some(if x.1 - x.0 == 990_000_000 {
                BasicStructuralMember::WallX
            } else {
                BasicStructuralMember::WallZ
            });
        }
        self.wall_kind()
    }

    /// Physical local X and Z intervals for authored full-height partial
    /// prisms. Full-cell and other structural conventions are separate.
    #[must_use]
    pub(crate) fn partial_horizontal_offsets(&self) -> Option<[(i64, i64); 2]> {
        use crate::content::BasicStructuralMember;
        use crate::spatial::NANOMETERS_PER_VOXEL;
        if let Some(offsets) = self.upright_horizontal_offsets() {
            return Some([offsets; 2]);
        }
        if let Some(offsets) = self.gate_horizontal_offsets() {
            return Some(offsets);
        }
        let full = (0, NANOMETERS_PER_VOXEL);
        let thin = (495_000_000, 505_000_000);
        match self.wall_kind()? {
            BasicStructuralMember::WallX => Some([full, thin]),
            BasicStructuralMember::WallZ => Some([thin, full]),
            _ => None,
        }
    }

    /// Copper channel segments include an integral folded sluice flap.
    /// The flap shares the channel's existing material stock.
    #[must_use]
    pub fn has_channel_gate(&self) -> bool {
        self.matches_utility_member(crate::content::BasicStructuralMember::Channel)
    }

    /// Copper conductor terminals include a movable isolation contact
    /// accounted for in the existing conductor's winding stock.
    #[must_use]
    pub fn has_conductor_switch(&self) -> bool {
        self.matches_utility_member(crate::content::BasicStructuralMember::Conductor)
    }

    /// A crafted roller or geared junction can slide its existing coupling
    /// out of engagement without changing the material custody or footing.
    #[must_use]
    pub fn has_shaft_coupling(&self) -> bool {
        self.matches_utility_member(crate::content::BasicStructuralMember::Roller)
            || self.matches_utility_member(crate::content::BasicStructuralMember::GearedJunction)
    }

    #[must_use]
    pub fn shaft_coupling_disengaged(&self) -> bool {
        self.has_shaft_coupling() && self.utility_blocked
    }

    pub(super) fn has_utility_control(&self) -> bool {
        self.has_channel_gate()
            || self.has_conductor_switch()
            || self.has_shaft_coupling()
            || self.has_timber_gate()
    }

    #[must_use]
    pub fn has_timber_gate(&self) -> bool {
        self.timber_gate_kind()
            .is_some_and(|kind| self.matches_utility_member(kind))
    }

    fn matches_utility_member(&self, kind: crate::content::BasicStructuralMember) -> bool {
        let (length, area) = kind.dimensions();
        self.profile() == kind.profile()
            && self.material() == kind.commodity().material()
            && self.is_grounded()
            && self.length() == length
            && self.cross_section() == area
            && self.bounds().voxel_count() == Some(1)
            && !self.embodied_material.is_empty()
            && self
                .embodied_material
                .iter()
                .all(|trace| trace.profile().commodity() == kind.commodity())
    }

    /// Closed gates obstruct both passive delivery and manual pouring.
    #[must_use]
    pub fn channel_gate_closed(&self) -> bool {
        self.has_channel_gate() && self.utility_blocked
    }

    /// An open electrical contact isolates all four horizontal faces.
    #[must_use]
    pub fn conductor_switch_open(&self) -> bool {
        self.has_conductor_switch() && self.utility_blocked
    }

    /// Exact matter currently owned by this structural member.
    #[must_use]
    pub fn embodied_mass(&self) -> Mass {
        checked_consumed_material_mass(&self.embodied_material).unwrap_or_else(|| {
            panic!(
                "validated structural element {} embodied trace mass overflowed",
                self.id.value()
            )
        })
    }

    /// Physical/provenance traces transferred into this member at construction.
    #[must_use]
    pub fn embodied_material(&self) -> &[ConsumedMaterialTrace] {
        &self.embodied_material
    }

    #[must_use]
    pub fn load(&self, kind: StructuralLoadKind) -> Force {
        self.loads.get(&kind).copied().unwrap_or(Force::ZERO)
    }

    pub fn loads(&self) -> impl Iterator<Item = (StructuralLoadKind, Force)> + '_ {
        self.loads.iter().map(|(kind, force)| (*kind, *force))
    }

    #[must_use]
    pub const fn lifecycle(&self) -> StructuralLifecycle {
        self.lifecycle
    }

    #[must_use]
    pub const fn is_cracked(&self) -> bool {
        self.is_cracked
    }

    #[must_use]
    pub const fn created_at(&self) -> SimulationTick {
        self.created_at
    }
}
