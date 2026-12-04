//! Persistent standing woodland and lazy calendar-time growth.
//!
//! A tree is one physical trunk with a compact biological record, not one scheduled update
//! per leaf. Biomass is derived from elapsed world time, even across saves or distant chunks.

use serde::{Deserialize, Serialize};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::{BlockStateId, CHUNK_SIDE, WorldChunk, WorldGenerationProfile};

/// Biological time is independent of the abbreviated four-season game calendar.
/// 24,000 slow ticks represent 24 hours, and one biological year is 365 such days.
pub const BIOLOGICAL_YEAR_TICKS: u64 = 24_000 * 365;
const MAX_WOOD_MASS_MG: u64 = 1_600_000_000;
/// Dry-wood accumulation across juvenile, sapling, pole and mature phases.
/// Larger crowns assimilate more carbon until mature growth slows.
const GROWTH_STAGES: [(u64, u64); 4] = [
    (10_000_000, 4_000_000),
    (150_000_000, 18_000_000),
    (600_000_000, 40_000_000),
    (MAX_WOOD_MASS_MG, 22_000_000),
];
/// Common multiple of all four annual growth rates. One scaled time unit is a
/// fractional simulation tick, so each phase transition can be represented
/// exactly without rounding a fraction of a tick away.
const GROWTH_TIME_UNITS_PER_TICK: u128 = 3_960_000_000;
const _: () = {
    let mut index = 0;
    while index < GROWTH_STAGES.len() {
        assert!(
            GROWTH_TIME_UNITS_PER_TICK.is_multiple_of(GROWTH_STAGES[index].1 as u128),
            "every growth stage must divide the exact time scale"
        );
        index += 1;
    }
};

/// Observable seed-derived woodland form, stable after a juvenile transplant.
/// Species uses original terrain-grown biomass and original seed-selected
/// coordinates, so no extra persisted identity or save migration is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TreeSpecies {
    Alder,
    Willow,
    Oak,
    Birch,
    Pinyon,
    Juniper,
    Pioneer,
}

impl TreeSpecies {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Alder => "alder",
            Self::Willow => "willow",
            Self::Oak => "oak",
            Self::Birch => "birch",
            Self::Pinyon => "pinyon pine",
            Self::Juniper => "juniper",
            Self::Pioneer => "young pioneer tree",
        }
    }

    #[must_use]
    pub const fn evergreen(self) -> bool {
        matches!(self, Self::Pinyon | Self::Juniper)
    }

    /// Whole biological time-scale ratios, not changing the persisted wood
    /// budget or introducing per-tick growth events. Damp pioneer woods grow
    /// faster than slow dry-land conifers; oak matures more slowly than birch.
    #[must_use]
    const fn growth_clock_ratio(self) -> (u64, u64) {
        match self {
            Self::Alder | Self::Birch => (5, 4),
            Self::Willow => (3, 2),
            Self::Oak => (3, 4),
            Self::Pinyon => (1, 2),
            Self::Juniper => (2, 5),
            Self::Pioneer => (1, 1),
        }
    }
}

/// Local standing-tree evidence, not a remote vegetation registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleTree {
    root: VoxelCoord,
    species: TreeSpecies,
}

impl VisibleTree {
    #[must_use]
    pub const fn root(self) -> VoxelCoord {
        self.root
    }

    #[must_use]
    pub const fn species(self) -> TreeSpecies {
        self.species
    }
}

/// A bounded spatial-index query checks illuminated faces of physical trunks
/// with the actual player-eye ray, regardless of distance.
pub fn available_visible_generated_trees(
    registries: &Registries,
    state: &AppState,
) -> impl Iterator<Item = VisibleTree> {
    const LANDMARK_REACH: i64 = 12;
    let mut nearby = Vec::new();
    if let Some(from) = state.player_observation_position()
        && state.world().has_generated_terrain_at(from)
    {
        for tree in state.world().trees_near_horizontal(from, LANDMARK_REACH) {
            let root = tree.root();
            if root.y().abs_diff(from.y()) > 6 {
                continue;
            }
            if super::targeting::player_can_see_tree_trunk(registries, state, root) {
                nearby.push(VisibleTree {
                    root,
                    species: tree.species(),
                });
            }
        }
    }
    nearby.sort_unstable_by_key(|tree| tree.root);
    nearby.into_iter()
}

/// Long-term growth potential from the seeded climate and soil horizon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum SiteGrowth {
    Poor,
    Moderate,
    Favorable,
}

impl SiteGrowth {
    pub(super) fn at_root(seed: super::WorldGenerationSeed, root: VoxelCoord) -> Self {
        use super::generation::{
            HabitatKind, RootingSoil, habitat_at, rooting_soil, terrain_height,
        };
        let deep = root.y() == terrain_height(seed, root.x(), root.z()).saturating_add(1)
            && rooting_soil(seed, root.x(), root.z()) == Some(RootingSoil::Deep);
        match (habitat_at(seed, root.x(), root.z()), deep) {
            (HabitatKind::DampGrove, true) => Self::Favorable,
            (HabitatKind::DampGrove, false) | (HabitatKind::MixedWoodland, true) => Self::Moderate,
            _ => Self::Poor,
        }
    }

    const fn quarters_per_tick(self) -> u128 {
        match self {
            Self::Poor => 2,
            Self::Moderate => 3,
            Self::Favorable => 4,
        }
    }
}

/// One rooted, living tree. Standing wood remains owned by the world until felled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeRecord {
    root: VoxelCoord,
    /// The generated seed site remains the tree's auditable biological identity after relocation.
    origin: VoxelCoord,
    sprouted_at: SimulationTick,
    initial_wood: Mass,
    growth_site: SiteGrowth,
    growth_checkpoint: SimulationTick,
    growth_quarters: u128,
}

/// One settled felling event. Seed-derived identity makes its biomass receipt auditable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FelledTreeRecord {
    root: VoxelCoord,
    origin: VoxelCoord,
    felled_at: SimulationTick,
}

/// Immutable relocation evidence. Each original seed identity has one ordered
/// path from its natural root through every subsequent juvenile transplant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TransplantedTreeRecord {
    origin: VoxelCoord,
    from: VoxelCoord,
    to: VoxelCoord,
    transplanted_at: SimulationTick,
}

impl TransplantedTreeRecord {
    #[must_use]
    pub(crate) const fn new(
        origin: VoxelCoord,
        from: VoxelCoord,
        to: VoxelCoord,
        transplanted_at: SimulationTick,
    ) -> Self {
        Self {
            origin,
            from,
            to,
            transplanted_at,
        }
    }

    #[must_use]
    pub(crate) const fn origin(self) -> VoxelCoord {
        self.origin
    }
    #[must_use]
    pub(crate) const fn from(self) -> VoxelCoord {
        self.from
    }
    #[must_use]
    pub(crate) const fn to(self) -> VoxelCoord {
        self.to
    }
    #[must_use]
    pub(crate) const fn transplanted_at(self) -> SimulationTick {
        self.transplanted_at
    }
}

impl FelledTreeRecord {
    #[must_use]
    pub(crate) const fn root(self) -> VoxelCoord {
        self.root
    }

    #[must_use]
    pub(crate) const fn felled_at(self) -> SimulationTick {
        self.felled_at
    }

    pub(super) const fn new(tree: TreeRecord, felled_at: SimulationTick) -> Self {
        Self {
            root: tree.root,
            origin: tree.origin,
            felled_at,
        }
    }

    #[must_use]
    pub(crate) const fn origin_root(self) -> VoxelCoord {
        self.origin
    }
}

impl TreeRecord {
    #[must_use]
    pub const fn root(self) -> VoxelCoord {
        self.root
    }

    /// Seed-verified natural origin, unchanged by transplanting the young tree.
    #[must_use]
    pub const fn origin_root(self) -> VoxelCoord {
        self.origin
    }

    pub(super) fn transplanted_to(
        self,
        destination: VoxelCoord,
        site: SiteGrowth,
        at: SimulationTick,
    ) -> Self {
        Self {
            root: destination,
            growth_site: site,
            growth_checkpoint: at,
            growth_quarters: self.effective_growth_quarters(at),
            ..self
        }
    }

    fn effective_growth_quarters(self, now: SimulationTick) -> u128 {
        let elapsed = u128::from(now.value().saturating_sub(self.growth_checkpoint.value()));
        self.growth_quarters
            .saturating_add(elapsed * self.growth_site.quarters_per_tick())
            .min(u128::from(now.value().max(self.growth_checkpoint.value())) * 4)
    }

    #[must_use]
    pub const fn sprouted_at(self) -> SimulationTick {
        self.sprouted_at
    }

    #[must_use]
    pub const fn initial_wood(self) -> Mass {
        self.initial_wood
    }

    /// Initial mature-wood classes identify the wet, mixed, and dry seed
    /// forests. Entropy tied to the immutable origin splits each class into
    /// two species; juvenile pioneer trees retain a common early growth form.
    #[must_use]
    pub fn species(self) -> TreeSpecies {
        let entropy = super::generation::terrain::mix64(
            (self.origin.x() as u64).wrapping_mul(0xEA4F_3AF5_C71E_169B)
                ^ (self.origin.z() as u64).wrapping_mul(0xB1DB_2B4E_C5AB_2F39),
        );
        match (self.initial_wood.milligrams(), entropy & 1 == 0) {
            (480_000_000.., true) => TreeSpecies::Alder,
            (480_000_000.., false) => TreeSpecies::Willow,
            (280_000_000.., true) => TreeSpecies::Oak,
            (280_000_000.., false) => TreeSpecies::Birch,
            (150_000_000.., true) => TreeSpecies::Pinyon,
            (150_000_000.., false) => TreeSpecies::Juniper,
            _ => TreeSpecies::Pioneer,
        }
    }

    /// Exact whole-milligram wood accumulation across four biological phases.
    /// Age is resolved analytically in constant time; no per-tree scheduled updates.
    /// Queries before the latest transplant return the biomass at that checkpoint.
    #[must_use]
    pub fn wood_at(self, now: SimulationTick) -> Mass {
        let (numerator, denominator) = self.species().growth_clock_ratio();
        // The fixed point scale is divisible by every species ratio's
        // denominator. Stage-crossing fractional ticks remain exact; the
        // long-lived tree never loses or duplicates fractional growth.
        let mut remaining_time = self.effective_growth_quarters(now)
            * (GROWTH_TIME_UNITS_PER_TICK / (4 * u128::from(denominator)))
            * u128::from(numerator);
        let mut mass = u128::from(self.initial_wood.milligrams());
        for (ceiling, annual_growth) in GROWTH_STAGES {
            let ceiling = u128::from(ceiling);
            if mass >= ceiling {
                continue;
            }
            let annual_growth = u128::from(annual_growth);
            let required = ceiling - mass;
            // This scale is divisible by every authored stage's annual rate:
            // the elapsed time to each exact biomass threshold is integral
            // in scaled ticks, even when it falls between simulation ticks.
            let time_to_ceiling = required
                * u128::from(BIOLOGICAL_YEAR_TICKS)
                * (GROWTH_TIME_UNITS_PER_TICK / annual_growth);
            if remaining_time < time_to_ceiling {
                mass += annual_growth * remaining_time
                    / (u128::from(BIOLOGICAL_YEAR_TICKS) * GROWTH_TIME_UNITS_PER_TICK);
                break;
            }
            mass = ceiling;
            remaining_time -= time_to_ceiling;
        }
        Mass::from_milligrams(mass.min(u128::from(MAX_WOOD_MASS_MG)) as u64)
    }

    /// Physical trunk occupies two vertically adjacent cells. Crown now
    /// attenuates direct daylight, but is not a collision or gas-volume body.
    /// Root occupancy does not depend on calendar tick.
    #[must_use]
    pub fn occupies_trunk(self, voxel: VoxelCoord) -> bool {
        voxel.x() == self.root.x()
            && voxel.z() == self.root.z()
            && (voxel.y() == self.root.y() || self.root.y().checked_add(1) == Some(voxel.y()))
    }

    #[must_use]
    pub fn canopy_radius_voxels(self, now: SimulationTick) -> u8 {
        let radius: u8 = match self.wood_at(now).milligrams() {
            0..10_000_000 => 0,
            10_000_000..150_000_000 => 1,
            150_000_000..600_000_000 => 2,
            _ => 3,
        };
        match self.species() {
            TreeSpecies::Willow => radius.saturating_add(1).min(3),
            TreeSpecies::Birch | TreeSpecies::Juniper => radius.saturating_sub(1),
            TreeSpecies::Alder | TreeSpecies::Oak | TreeSpecies::Pinyon | TreeSpecies::Pioneer => {
                radius
            }
        }
    }

    pub(super) const fn new(root: VoxelCoord, initial_wood: Mass, growth_site: SiteGrowth) -> Self {
        Self {
            root,
            origin: root,
            sprouted_at: SimulationTick::ZERO,
            initial_wood,
            growth_site,
            growth_checkpoint: SimulationTick::ZERO,
            growth_quarters: 0,
        }
    }
}

/// At most one deterministic, sparse, soil-supported woodland feature per stone chunk.
/// No global vegetation scan or neighbor-dependent random-stream order is needed.
pub(crate) fn generated_tree(
    profile: WorldGenerationProfile,
    chunk: &WorldChunk,
) -> Option<TreeRecord> {
    let tree = seeded_tree_identity(profile, chunk.coord())?;
    let root = tree.root();
    let floor_y = root.y().checked_sub(1)?;
    let (x, z) = (root.x(), root.z());
    if chunk.block_at(VoxelCoord::new(x, floor_y, z)) != crate::content::BLOCK_STATE_SOIL
        || chunk.block_at(root) != BlockStateId::AIR
        || chunk.block_at(VoxelCoord::new(x, root.y().checked_add(1)?, z)) != BlockStateId::AIR
    {
        return None;
    }
    Some(tree)
}

/// The immutable seed-specific identity of the sole natural tree site in this chunk.
/// An occupied site may have prevented tree generation, but a decoded tree may never
/// claim a different origin, juvenile stage, mass or sprouting timestamp.
pub(super) fn seeded_tree_identity(
    profile: WorldGenerationProfile,
    chunk: super::ChunkCoord,
) -> Option<TreeRecord> {
    let (x, z) = seeded_tree_column(profile, chunk)?;
    super::generation::rooting_soil(profile.seed(), x, z)?;
    let root_y = super::generation::terrain_height(profile.seed(), x, z).checked_add(1)?;
    let mixed = tree_entropy(profile.seed(), chunk);
    // Different ground conditions have an observable effect on how much
    // canopy and timber exists before the player arrives. A dry scrubland is
    // not an invisible mature forest, while groves shelter real larger trees.
    let initial = match super::generation::habitat_at(profile.seed(), x, z) {
        super::generation::HabitatKind::DampGrove if mixed & 7 != 0 => {
            480_000_000 + (mixed >> 24) % 240_000_000
        }
        super::generation::HabitatKind::DryScrub if mixed & 3 != 0 => 8_000_000,
        super::generation::HabitatKind::DryScrub => 150_000_000 + (mixed >> 24) % 110_000_000,
        super::generation::HabitatKind::DampGrove
        | super::generation::HabitatKind::MixedWoodland
            if mixed & 3 == 0 =>
        {
            8_000_000
        }
        super::generation::HabitatKind::DampGrove
        | super::generation::HabitatKind::MixedWoodland => {
            280_000_000 + (mixed >> 24) % 180_000_000
        }
    };
    let root = VoxelCoord::new(x, root_y, z);
    Some(TreeRecord::new(
        root,
        Mass::from_milligrams(initial),
        SiteGrowth::at_root(profile.seed(), root),
    ))
}

fn tree_entropy(seed: super::WorldGenerationSeed, chunk: super::ChunkCoord) -> u64 {
    let value = seed.value()
        ^ (chunk.x() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (chunk.z() as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let value = (value ^ (value >> 30)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 27)
}

/// Candidate position varies by seed and chunk, retaining a three-voxel border.
/// Soil and physical occupancy determine whether this candidate becomes a tree.
pub(super) fn seeded_tree_column(
    profile: WorldGenerationProfile,
    chunk: super::ChunkCoord,
) -> Option<(i64, i64)> {
    if profile.solid_state() != crate::content::BLOCK_STATE_STONE {
        return None;
    }
    let mixed = tree_entropy(profile.seed(), chunk);
    let x = chunk
        .world_min_x()?
        .checked_add(3 + (mixed % (CHUNK_SIDE as u64 - 6)) as i64)?;
    let z = chunk
        .world_min_z()?
        .checked_add(3 + ((mixed >> 12) % (CHUNK_SIDE as u64 - 6)) as i64)?;
    Some((x, z))
}

#[cfg(test)]
#[path = "trees_biodiversity_tests.rs"]
mod biodiversity_tests;
