//! Persistent standing woodland and lazy calendar-time growth.
//!
//! A tree is one physical trunk with a compact biological record, not one scheduled update
//! per leaf. Biomass is derived from elapsed world time, even across saves or distant chunks.

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Mass, Volume};
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::{BlockStateId, CHUNK_SIDE, WorldChunk, WorldGenerationProfile};

/// Authored annual biomass rates are expressed per 365 physical days.
/// Seasonal activity follows the shared 360-day built-in calendar instead.
pub const BIOLOGICAL_YEAR_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY * 365;
pub(super) const WOODLAND_SEASON_TICKS: u64 = crate::content::DEFAULT_SEASON_TICKS;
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
const ROOT_SOIL_PPM: u128 = 1_000_000;
/// One mg of released mineral nutrients funds 100 effective sixteenth-ticks.
const NUTRIENT_CREDIT_PER_MG: u128 = 100;
/// One daily pulse, aligned to the built-in calendar. One microliter of
/// temporarily withdrawn water buys one million effective sixteenth-ticks.
/// This bounds additional dry-wood growth to less than one mg per microliter.
pub(super) const WOODLAND_WATER_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY;

/// The top rooting cell's remaining represented soil fraction. No rounding
/// may improve the actual remaining support. A tiny remnant may be dormant.
pub(super) fn root_soil_fraction(remaining: Mass, full: Mass) -> u32 {
    if full.is_zero() {
        return 0;
    }
    u32::try_from(
        u128::from(remaining.min(full).milligrams()) * ROOT_SOIL_PPM
            / u128::from(full.milligrams()),
    )
    .expect("bounded soil fraction")
}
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

/// Observable woodland species, inherited by recruits and stable after transplant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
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

    /// Relative seasonal photosynthetic activity in quarters of the annual
    /// average. Both profiles sum to 16, preserving average rates across
    /// complete calendar cycles. Deciduous wood is dormant in winter.
    const fn seasonal_weights(self) -> [u64; 4] {
        if self.evergreen() {
            [5, 5, 4, 2]
        } else {
            [6, 6, 4, 0]
        }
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

/// Exact integral of a species' seasonal weights since world origin. The
/// number of visited years never affects cost or fractional precision.
fn seasonal_growth_ticks(species: TreeSpecies, at: SimulationTick) -> u128 {
    let season = WOODLAND_SEASON_TICKS;
    let year = season * 4;
    let mut total = u128::from(at.value() / year) * u128::from(season) * 16;
    let mut remainder = at.value() % year;
    for weight in species.seasonal_weights() {
        let duration = remainder.min(season);
        total += u128::from(duration) * u128::from(weight);
        remainder -= duration;
    }
    total
}

/// Local standing-tree evidence, not a remote vegetation registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisibleTree {
    root: VoxelCoord,
    species: TreeSpecies,
    juvenile: bool,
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

    /// A visible size class, not a remote biomass measurement.
    #[must_use]
    pub const fn is_juvenile(self) -> bool {
        self.juvenile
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
                    juvenile: tree.is_juvenile_at(state.tick()),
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

/// A biological identity includes the birth date, not just a planting site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TreeIdentity {
    pub(crate) origin: VoxelCoord,
    pub(crate) born: SimulationTick,
}

impl TreeIdentity {
    pub(crate) const fn new(origin: VoxelCoord, born: SimulationTick) -> Self {
        Self { origin, born }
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
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    inherited_species: Option<TreeSpecies>,
    growth_site: SiteGrowth,
    growth_checkpoint: SimulationTick,
    root_soil_ppm: u32,
    // Root damage duration must not be restarted by a light checkpoint.
    root_changed_at: SimulationTick,
    light_ppm: u32,
    last_light_at: SimulationTick,
    hydric: super::woodland_drought::HydricState,
    last_hydric_at: SimulationTick,
    /// Effective sixteenth-ticks in millionths, retaining fractional soil
    /// support and seasonal activity without rounding at checkpoints.
    growth_credit: u128,
    /// Cumulative paid water credit, independent of the ordinary soil clock.
    water_uptake_ul: u64,
    last_water_at: SimulationTick,
    /// Physical mineral mass incorporated in wood, with separate carbon input.
    mineral_uptake_mg: u64,
    last_nutrient_at: SimulationTick,
}

/// One settled felling event. Seed-derived identity makes its biomass receipt auditable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FelledTreeRecord {
    root: VoxelCoord,
    origin: VoxelCoord,
    born: SimulationTick,
    felled_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    natural_death: Option<super::woodland_population::NaturalDeath>,
}

/// Immutable relocation evidence. Each original seed identity has one ordered
/// path from its natural root through every subsequent juvenile transplant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TransplantedTreeRecord {
    origin: VoxelCoord,
    born: SimulationTick,
    from: VoxelCoord,
    to: VoxelCoord,
    transplanted_at: SimulationTick,
}

impl TransplantedTreeRecord {
    #[must_use]
    pub(crate) const fn new(
        identity: TreeIdentity,
        from: VoxelCoord,
        to: VoxelCoord,
        transplanted_at: SimulationTick,
    ) -> Self {
        Self {
            origin: identity.origin,
            born: identity.born,
            from,
            to,
            transplanted_at,
        }
    }

    #[must_use]
    pub(crate) const fn origin(self) -> VoxelCoord {
        self.origin
    }

    pub(crate) const fn identity(self) -> TreeIdentity {
        TreeIdentity::new(self.origin, self.born)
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

    pub(crate) const fn natural_death(self) -> Option<super::woodland_population::NaturalDeath> {
        self.natural_death
    }

    pub(super) const fn with_natural_death(
        mut self,
        death: super::woodland_population::NaturalDeath,
    ) -> Self {
        self.natural_death = Some(death);
        self
    }

    pub(super) const fn new(tree: TreeRecord, felled_at: SimulationTick) -> Self {
        Self {
            root: tree.root,
            origin: tree.origin,
            born: tree.sprouted_at,
            felled_at,
            natural_death: None,
        }
    }

    #[must_use]
    pub(crate) const fn origin_root(self) -> VoxelCoord {
        self.origin
    }

    pub(crate) const fn identity(self) -> TreeIdentity {
        TreeIdentity::new(self.origin_root(), self.born)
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

    pub(crate) const fn identity(self) -> TreeIdentity {
        TreeIdentity::new(self.origin, self.sprouted_at)
    }

    pub(super) fn transplanted_to(
        self,
        destination: VoxelCoord,
        site: SiteGrowth,
        soil_ppm: u32,
        at: SimulationTick,
    ) -> Self {
        Self {
            root: destination,
            growth_site: site,
            growth_checkpoint: at,
            root_soil_ppm: soil_ppm,
            root_changed_at: at,
            growth_credit: self.effective_growth_credit(at),
            ..self
        }
    }

    pub(super) fn with_root_soil(self, soil_ppm: u32, at: SimulationTick) -> Self {
        if self.root_soil_ppm == soil_ppm {
            return self;
        }
        self.transplanted_to(self.root, self.growth_site, soil_ppm, at)
    }

    pub(super) const fn growth_checkpoint(self) -> SimulationTick {
        self.growth_checkpoint
    }
    pub(super) const fn root_soil_ppm(self) -> u32 {
        self.root_soil_ppm
    }

    pub(super) const fn root_changed_at(self) -> SimulationTick {
        self.root_changed_at
    }

    pub(super) const fn light_ppm(self) -> u32 {
        self.light_ppm
    }

    pub(super) const fn last_light_at(self) -> SimulationTick {
        self.last_light_at
    }

    /// A light change is prospective: settle the elapsed interval at its
    /// old rate before installing the new one. No wood is removed.
    pub(super) fn with_light(self, at: SimulationTick, light_ppm: u32) -> Option<Self> {
        if at <= self.last_light_at
            || at < self.sprouted_at
            || at < self.growth_checkpoint
            || light_ppm > ROOT_SOIL_PPM as u32
            || light_ppm == self.light_ppm
        {
            return None;
        }
        Some(Self {
            light_ppm,
            last_light_at: at,
            growth_checkpoint: at,
            growth_credit: self.effective_growth_credit(at),
            ..self
        })
    }

    pub(super) const fn hydric(self) -> super::woodland_drought::HydricState {
        self.hydric
    }

    pub(super) const fn last_hydric_at(self) -> SimulationTick {
        self.last_hydric_at
    }

    pub(super) fn with_hydric(
        self,
        at: SimulationTick,
        next: super::woodland_drought::HydricState,
    ) -> Option<Self> {
        if at <= self.last_hydric_at
            || at < self.sprouted_at
            || at < self.growth_checkpoint
            || next == self.hydric
            || !next.valid()
        {
            return None;
        }
        Some(Self {
            hydric: next,
            last_hydric_at: at,
            growth_checkpoint: at,
            growth_credit: self.effective_growth_credit(at),
            ..self
        })
    }

    fn light_and_hydric_ppm(self) -> u128 {
        u128::from(self.light_ppm) * u128::from(self.hydric.productivity_ppm()) / ROOT_SOIL_PPM
    }

    pub(super) const fn last_water_at(self) -> SimulationTick {
        self.last_water_at
    }

    /// At most 25% of a full day's site/season potential. The pulse does
    /// not project unobserved future spring water or replay prior dry days.
    pub(super) fn daily_water_ceiling(self, at: SimulationTick) -> u64 {
        if at.value() == 0 || !at.value().is_multiple_of(WOODLAND_WATER_TICKS) {
            return 0;
        }
        let start = SimulationTick::new(at.value() - WOODLAND_WATER_TICKS);
        let seasonal = seasonal_growth_ticks(self.species(), at)
            - seasonal_growth_ticks(self.species(), start);
        u64::try_from(
            seasonal * self.growth_site.quarters_per_tick() * self.light_and_hydric_ppm()
                / (4 * ROOT_SOIL_PPM),
        )
        .expect("one day has bounded biological time")
    }

    pub(super) fn wanted_water(self, at: SimulationTick, moisture_ppm: u32) -> Volume {
        if at <= self.last_water_at
            || at.value().saturating_sub(self.sprouted_at.value()) < WOODLAND_WATER_TICKS
            || self.wood_at(at).milligrams() == MAX_WOOD_MASS_MG
        {
            return Volume::ZERO;
        }
        let upper = u64::try_from(
            u128::from(self.daily_water_ceiling(at))
                * u128::from(self.root_soil_ppm)
                * u128::from(moisture_ppm)
                / (ROOT_SOIL_PPM * ROOT_SOIL_PPM),
        )
        .expect("bounded daily water");
        // Avoid spending more than the final whole-milligram biomass ceiling.
        let mut low = 0;
        let mut high = upper;
        let projected = |amount| {
            self.with_water_uptake(at, Volume::from_microliters(amount))
                .expect("bounded additional water credit")
                .wood_at(at)
                .milligrams()
        };
        if upper > 0 && projected(upper) == MAX_WOOD_MASS_MG {
            while low < high {
                let middle = low + (high - low) / 2;
                if projected(middle) == MAX_WOOD_MASS_MG {
                    high = middle;
                } else {
                    low = middle + 1;
                }
            }
        }
        Volume::from_microliters(high)
    }

    pub(super) fn with_water_uptake(self, at: SimulationTick, water: Volume) -> Option<Self> {
        if at <= self.last_water_at
            || at.value().saturating_sub(self.sprouted_at.value()) < WOODLAND_WATER_TICKS
            || water.microliters() > self.daily_water_ceiling(at)
        {
            return None;
        }
        Some(Self {
            water_uptake_ul: self.water_uptake_ul.checked_add(water.microliters())?,
            last_water_at: at,
            ..self
        })
    }

    pub(super) const fn last_nutrient_at(self) -> SimulationTick {
        self.last_nutrient_at
    }

    pub(crate) const fn mineral_uptake(self) -> Mass {
        Mass::from_milligrams(self.mineral_uptake_mg)
    }

    /// At most another quarter of one month's ordinary site/season clock.
    /// The credit is paid only by minerals actually removed from humus.
    pub(super) fn monthly_nutrient_ceiling(self, at: SimulationTick) -> u64 {
        use super::woodland_nutrients::WOODLAND_NUTRIENT_TICKS;
        if at.value() == 0 || !at.value().is_multiple_of(WOODLAND_NUTRIENT_TICKS) {
            return 0;
        }
        let start = SimulationTick::new(at.value() - WOODLAND_NUTRIENT_TICKS);
        let seasonal = seasonal_growth_ticks(self.species(), at)
            - seasonal_growth_ticks(self.species(), start);
        u64::try_from(
            seasonal * self.growth_site.quarters_per_tick() * self.light_and_hydric_ppm()
                / (4 * NUTRIENT_CREDIT_PER_MG * ROOT_SOIL_PPM),
        )
        .expect("bounded monthly biological time")
    }

    pub(super) fn wanted_nutrients(self, at: SimulationTick, path_ppm: u32) -> Mass {
        let room = MAX_WOOD_MASS_MG - self.wood_at(at).milligrams();
        if at <= self.last_nutrient_at
            || at.value().saturating_sub(self.sprouted_at.value())
                < super::woodland_nutrients::WOODLAND_NUTRIENT_TICKS
            || room == 0
        {
            return Mass::ZERO;
        }
        let upper = u64::try_from(
            u128::from(self.monthly_nutrient_ceiling(at))
                * u128::from(self.root_soil_ppm)
                * u128::from(path_ppm)
                / (ROOT_SOIL_PPM * ROOT_SOIL_PPM),
        )
        .expect("bounded monthly nutrient uptake")
        .min(room);
        let mut low = 0;
        let mut high = upper;
        // Do not spend nutrient mass beyond the exact whole-mg biomass cap.
        let projected = |amount| {
            Self {
                mineral_uptake_mg: self.mineral_uptake_mg + amount,
                last_nutrient_at: at,
                ..self
            }
            .wood_at(at)
            .milligrams()
        };
        if upper != 0 && projected(upper) == MAX_WOOD_MASS_MG {
            while low < high {
                let mid = low + (high - low) / 2;
                if projected(mid) == MAX_WOOD_MASS_MG {
                    high = mid;
                } else {
                    low = mid + 1;
                }
            }
        }
        Mass::from_milligrams(high)
    }

    pub(super) fn with_nutrient_uptake(self, at: SimulationTick, minerals: Mass) -> Option<Self> {
        if at <= self.last_nutrient_at
            || at.value().saturating_sub(self.sprouted_at.value())
                < super::woodland_nutrients::WOODLAND_NUTRIENT_TICKS
            || minerals.is_zero()
            || minerals.milligrams() > self.monthly_nutrient_ceiling(at)
        {
            return None;
        }
        let next = Self {
            mineral_uptake_mg: self.mineral_uptake_mg.checked_add(minerals.milligrams())?,
            last_nutrient_at: at,
            ..self
        };
        // The mineral fraction must fit within the new actual wood, never
        // be counted as extra external carbon or disappear at the cap.
        (next.wood_at(at).checked_sub(self.wood_at(at))? >= minerals).then_some(next)
    }

    fn effective_growth_credit(self, now: SimulationTick) -> u128 {
        let species = self.species();
        let elapsed = seasonal_growth_ticks(species, now)
            .saturating_sub(seasonal_growth_ticks(species, self.growth_checkpoint));
        // Round the combined site factor once, not the elapsed interval.
        // Splitting an interval at a checkpoint must not discard fractions
        // of an effective tick.
        let productive_ppm =
            u128::from(self.root_soil_ppm) * self.light_and_hydric_ppm() / ROOT_SOIL_PPM;
        self.growth_credit
            .saturating_add(elapsed * self.growth_site.quarters_per_tick() * productive_ppm)
            .min(
                seasonal_growth_ticks(species, now.max(self.growth_checkpoint)) * 4 * ROOT_SOIL_PPM,
            )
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
        if let Some(species) = self.inherited_species {
            return species;
        }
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

    /// The first biological growth stage is small enough for local transplanting.
    #[must_use]
    pub fn is_juvenile_at(self, now: SimulationTick) -> bool {
        self.wood_at(now).milligrams() < GROWTH_STAGES[0].0
    }

    /// Exact whole-milligram wood accumulation across four biological phases.
    /// Age is resolved analytically in constant time; no per-tree scheduled updates.
    /// Queries before the latest soil, transplant or water event return biomass at that checkpoint.
    #[must_use]
    pub fn wood_at(self, now: SimulationTick) -> Mass {
        let (numerator, denominator) = self.species().growth_clock_ratio();
        // The fixed point scale is divisible by every species ratio's
        // denominator. Stage-crossing fractional ticks remain exact; the
        // long-lived tree never loses or duplicates fractional growth.
        let mut remaining_time = (self
            .effective_growth_credit(now.max(self.last_water_at).max(self.last_nutrient_at))
            + (u128::from(self.water_uptake_ul)
                + u128::from(self.mineral_uptake_mg) * NUTRIENT_CREDIT_PER_MG)
                * ROOT_SOIL_PPM)
            * (GROWTH_TIME_UNITS_PER_TICK / (16 * u128::from(denominator)))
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
                * (GROWTH_TIME_UNITS_PER_TICK / annual_growth)
                * ROOT_SOIL_PPM;
            if remaining_time < time_to_ceiling {
                mass += annual_growth * remaining_time
                    / (u128::from(BIOLOGICAL_YEAR_TICKS)
                        * GROWTH_TIME_UNITS_PER_TICK
                        * ROOT_SOIL_PPM);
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

    pub(super) fn recruited(
        root: VoxelCoord,
        species: TreeSpecies,
        seed: super::WorldGenerationSeed,
        at: SimulationTick,
    ) -> Self {
        Self {
            sprouted_at: at,
            growth_checkpoint: at,
            root_changed_at: at,
            inherited_species: Some(species),
            ..Self::new(
                root,
                super::woodland_population::RECRUIT_WOOD,
                SiteGrowth::at_root(seed, root),
            )
        }
    }

    /// External assimilation excluding actual incorporated mineral mass.
    /// Seeded trees entered with initial-system matter; recruits use the
    /// separately recorded reproductive photosynthetic input.
    pub(super) fn accumulated_growth_input(self, at: SimulationTick) -> Option<u64> {
        self.wood_at(at)
            .milligrams()
            .checked_sub(self.initial_wood.milligrams())?
            .checked_sub(self.mineral_uptake().milligrams())
    }

    pub(super) const fn new(root: VoxelCoord, initial_wood: Mass, growth_site: SiteGrowth) -> Self {
        Self {
            root,
            origin: root,
            sprouted_at: SimulationTick::ZERO,
            initial_wood,
            inherited_species: None,
            growth_site,
            growth_checkpoint: SimulationTick::ZERO,
            root_soil_ppm: ROOT_SOIL_PPM as u32,
            root_changed_at: SimulationTick::ZERO,
            light_ppm: ROOT_SOIL_PPM as u32,
            last_light_at: SimulationTick::ZERO,
            hydric: super::woodland_drought::HydricState::UNOBSERVED,
            last_hydric_at: SimulationTick::ZERO,
            growth_credit: 0,
            water_uptake_ul: 0,
            last_water_at: SimulationTick::ZERO,
            mineral_uptake_mg: 0,
            last_nutrient_at: SimulationTick::ZERO,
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
