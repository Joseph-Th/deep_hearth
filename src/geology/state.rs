//! Owns persistent finite geological deposits and their lifecycle.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Mass, Pressure, Temperature};
use crate::core::time::SimulationTick;
use crate::material::{CommodityKey, MaterialComposition};
use crate::material::{CompositionError, MaterialId};
use crate::spatial::VoxelBounds;

mod spatial_index;
use spatial_index::{DepositSpatialIndex, intersects_columns};

/// Persistent identifier for one finite geological matter owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GeologicalDepositId(u32);

impl GeologicalDepositId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        assert!(value != 0, "geological deposit id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Persistent lifecycle derived from whether extractable geological matter remains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GeologicalDepositLifecycle {
    Available,
    Depleted,
}

/// Controlled creation specification for finite geological truth in generated worlds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GeneratedDepositSpec {
    bounds: VoxelBounds,
    commodity: CommodityKey,
    mass: Mass,
    temperature: Temperature,
    excavation_hardness: Pressure,
    composition: MaterialComposition,
}

impl GeneratedDepositSpec {
    pub(crate) fn new(
        bounds: VoxelBounds,
        commodity: CommodityKey,
        mass: Mass,
        temperature: Temperature,
        excavation_hardness: Pressure,
        composition: MaterialComposition,
    ) -> Result<Self, GeneratedDepositSpecError> {
        if mass.is_zero() {
            return Err(GeneratedDepositSpecError::ZeroMass);
        }
        if excavation_hardness == Pressure::ZERO {
            return Err(GeneratedDepositSpecError::ZeroExcavationHardness);
        }
        composition
            .validate()
            .map_err(GeneratedDepositSpecError::InvalidComposition)?;
        if composition.parts_per_million(commodity.material()) == 0 {
            return Err(GeneratedDepositSpecError::MissingHostMaterial {
                host: commodity.material(),
            });
        }
        Ok(Self {
            bounds,
            commodity,
            mass,
            temperature,
            excavation_hardness,
            composition,
        })
    }

    #[must_use]
    pub(crate) const fn bounds(&self) -> VoxelBounds {
        self.bounds
    }

    #[must_use]
    pub(crate) const fn commodity(&self) -> CommodityKey {
        self.commodity
    }

    #[must_use]
    pub(crate) const fn mass(&self) -> Mass {
        self.mass
    }

    #[must_use]
    pub(crate) const fn temperature(&self) -> Temperature {
        self.temperature
    }

    #[must_use]
    pub(crate) const fn excavation_hardness(&self) -> Pressure {
        self.excavation_hardness
    }

    #[must_use]
    pub(crate) const fn composition(&self) -> &MaterialComposition {
        &self.composition
    }
}

/// Invalid generated-deposit specification before registry resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum GeneratedDepositSpecError {
    ZeroMass,
    ZeroExcavationHardness,
    InvalidComposition(CompositionError),
    MissingHostMaterial { host: MaterialId },
}

impl Display for GeneratedDepositSpecError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroMass => {
                formatter.write_str("generated geological deposit mass must be nonzero")
            }
            Self::ZeroExcavationHardness => formatter
                .write_str("generated geological deposit excavation hardness must be nonzero"),
            Self::InvalidComposition(error) => {
                write!(
                    formatter,
                    "generated geological deposit has invalid composition: {error}"
                )
            }
            Self::MissingHostMaterial { host } => write!(
                formatter,
                "generated geological deposit composition omits host material {}",
                host.value()
            ),
        }
    }
}

impl Error for GeneratedDepositSpecError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidComposition(error) => Some(error),
            Self::ZeroMass | Self::ZeroExcavationHardness => None,
            Self::MissingHostMaterial { host: _host } => None,
        }
    }
}

/// One finite geological matter owner in persistent world space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeologicalDepositRecord {
    pub(super) id: GeologicalDepositId,
    pub(super) bounds: VoxelBounds,
    pub(super) commodity: CommodityKey,
    pub(super) initial_mass: Mass,
    pub(super) remaining_mass: Mass,
    pub(super) temperature: Temperature,
    pub(super) excavation_hardness: Pressure,
    pub(super) composition: MaterialComposition,
    pub(super) lifecycle: GeologicalDepositLifecycle,
    pub(super) generated_at: SimulationTick,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) depleted_at: Option<SimulationTick>,
}

impl GeologicalDepositRecord {
    #[must_use]
    pub(crate) const fn id(&self) -> GeologicalDepositId {
        self.id
    }

    #[must_use]
    pub(crate) const fn bounds(&self) -> VoxelBounds {
        self.bounds
    }

    #[must_use]
    pub const fn commodity(&self) -> CommodityKey {
        self.commodity
    }

    #[must_use]
    pub(crate) const fn initial_mass(&self) -> Mass {
        self.initial_mass
    }

    #[must_use]
    pub const fn remaining_mass(&self) -> Mass {
        self.remaining_mass
    }

    #[must_use]
    pub const fn temperature(&self) -> Temperature {
        self.temperature
    }

    /// Returns the deposit-scale resistance that extraction tooling must overcome.
    ///
    /// This geological property is intentionally independent of both the coarse commodity label and
    /// the assay composition. Material hardness describes constituents; excavation hardness describes
    /// the physical geological body that contains them.
    ///
    /// Excavation hardness is immutable for a deposit's lifetime: `apply_extraction` mutates only
    /// remaining mass and lifecycle, so mining start/commit prechecks that pin mass need no separate
    /// hardness re-assertion.
    #[must_use]
    pub const fn excavation_hardness(&self) -> Pressure {
        self.excavation_hardness
    }

    #[must_use]
    pub const fn composition(&self) -> &MaterialComposition {
        &self.composition
    }

    #[must_use]
    pub const fn lifecycle(&self) -> GeologicalDepositLifecycle {
        self.lifecycle
    }

    #[must_use]
    pub(crate) const fn generated_at(&self) -> SimulationTick {
        self.generated_at
    }

    /// Extraction is admitted against the settled state, after depletion at this tick.
    #[must_use]
    pub(crate) fn was_extractable_at(&self, tick: SimulationTick) -> bool {
        self.generated_at <= tick && self.depleted_at.is_none_or(|depleted| tick < depleted)
    }

    /// Returns whether this body was physically available to an observation decided on `tick`.
    ///
    /// Depletion is applied at the end of its completion tick, while observations for that tick are
    /// decided from the pre-tick snapshot. A body depleted on `tick` therefore still counts as
    /// available to evidence acquired on the same tick.
    #[must_use]
    pub(crate) fn was_available_at(&self, tick: SimulationTick) -> bool {
        self.generated_at <= tick
            && match self.depleted_at {
                Some(depleted_at) => tick <= depleted_at,
                None => true,
            }
    }
}

/// Runtime owner for finite geological deposits and their generated identities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeologyState {
    revision: u64,
    next_deposit_id: u32,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    deposits: BTreeMap<GeologicalDepositId, GeologicalDepositRecord>,
    #[serde(skip)]
    spatial_index: DepositSpatialIndex,
}

/// Resolves indexed deposit candidates in ascending identity order, choosing one
/// of two measured strategies from the candidate fraction.
///
/// Both strategies yield the same deposits in the same order; only the access
/// pattern differs, so callers cannot observe the choice.
struct CandidateResolution<'a> {
    state: &'a GeologyState,
    candidates: std::iter::Peekable<std::collections::btree_set::IntoIter<GeologicalDepositId>>,
    /// `Some` selects the single sequential sweep; `None` selects per-candidate
    /// map lookup.
    deposits:
        Option<std::collections::btree_map::Iter<'a, GeologicalDepositId, GeologicalDepositRecord>>,
    min_x: i64,
    max_x: i64,
    min_z: i64,
    max_z: i64,
}

impl<'a> Iterator for CandidateResolution<'a> {
    type Item = &'a GeologicalDepositRecord;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(deposit) = self.next_candidate() {
            if intersects_columns(
                deposit.bounds(),
                self.min_x,
                self.max_x,
                self.min_z,
                self.max_z,
            ) {
                return Some(deposit);
            }
        }
        None
    }
}

impl<'a> CandidateResolution<'a> {
    fn next_candidate(&mut self) -> Option<&'a GeologicalDepositRecord> {
        if self.deposits.is_some() {
            return self.next_by_sweep();
        }
        let id = self.candidates.next()?;
        Some(
            self.state
                .deposits
                .get(&id)
                .expect("geological spatial index references missing deposit"),
        )
    }

    /// Advances both ordered streams together, yielding the deposits whose ids the
    /// spatial index reported. Returns `None` once either stream is exhausted,
    /// since no further id can then be matched.
    fn next_by_sweep(&mut self) -> Option<&'a GeologicalDepositRecord> {
        let deposits = self.deposits.as_mut()?;
        for (&id, deposit) in deposits.by_ref() {
            while self
                .candidates
                .peek()
                .is_some_and(|candidate| *candidate < id)
            {
                self.candidates.next();
            }
            if self
                .candidates
                .peek()
                .is_some_and(|candidate| *candidate == id)
            {
                return Some(deposit);
            }
        }
        None
    }
}

impl GeologyState {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            next_deposit_id: 1,
            deposits: BTreeMap::new(),
            spatial_index: DepositSpatialIndex::new(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub(crate) const fn next_deposit_id(&self) -> u32 {
        self.next_deposit_id
    }

    #[must_use]
    pub fn get_deposit(&self, id: GeologicalDepositId) -> Option<&GeologicalDepositRecord> {
        self.deposits.get(&id)
    }

    /// Iterates deposits deterministically by persistent identity.
    pub fn deposits(&self) -> impl Iterator<Item = &GeologicalDepositRecord> {
        self.deposits.values()
    }

    /// All intersecting bodies, including depleted historical custody, in
    /// the same persistent identity order as a complete owner scan.
    pub(crate) fn deposits_intersecting(
        &self,
        region: VoxelBounds,
    ) -> impl Iterator<Item = &GeologicalDepositRecord> {
        let min = region.min();
        let max = region.max_exclusive();
        self.deposits_intersecting_columns(min.x(), max.x() - 1, min.z(), max.z() - 1)
            .filter(move |deposit| deposit.bounds().has_intersection(region))
    }

    /// Inclusive horizontal limits also support the final representable
    /// world column, which cannot be expressed by an exclusive i64 bound.
    ///
    /// Two resolution strategies were measured. One map lookup per indexed
    /// candidate costs about 27 ns per candidate while the candidate set is small
    /// and rises sharply once the set is large enough to miss cache. A single merge
    /// over the id-ordered candidates and the id-ordered `deposits` map is linear in
    /// total deposits: it wins when most deposits are inside the region (1,024 hits:
    /// 46 ns per hit against 138) and loses badly when few are (4 hits of 1,024:
    /// 1.47 µs against a handful of lookups).
    ///
    /// Candidate fraction decides which shape applies. The crossover was measured
    /// between a candidate fraction of 0.50 (lookup 16.0 µs against merge 45.3 µs)
    /// and 0.62 (merge 35.8 µs against lookup 79.2 µs), so the switch sits at 0.6:
    /// below it the candidate set is sparse and per-candidate lookup wins, at or
    /// above it the merge's single sequential sweep replaces enough random map
    /// probes to pay for its walk over every deposit.
    pub(crate) fn deposits_intersecting_columns(
        &self,
        min_x: i64,
        max_x: i64,
        min_z: i64,
        max_z: i64,
    ) -> impl Iterator<Item = &GeologicalDepositRecord> {
        let candidates = self.spatial_index.candidates(min_x, max_x, min_z, max_z);
        // Sparse regions are the ordinary shape, so lookup is the default. It is
        // lazy and allocates nothing.
        let sweep = candidates.len().saturating_mul(5) >= self.deposits.len().saturating_mul(3);
        CandidateResolution {
            state: self,
            candidates: candidates.into_iter().peekable(),
            deposits: sweep.then(|| self.deposits.iter()),
            min_x,
            max_x,
            min_z,
            max_z,
        }
    }

    fn derived_spatial_index(&self) -> DepositSpatialIndex {
        let mut index = DepositSpatialIndex::new();
        for (&id, record) in &self.deposits {
            index.insert(id, record.bounds());
        }
        index
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        self.spatial_index = self.derived_spatial_index();
    }

    pub(super) fn has_valid_spatial_index(&self) -> bool {
        self.spatial_index == self.derived_spatial_index()
    }

    pub(crate) fn insert_deposit(
        &mut self,
        record: GeologicalDepositRecord,
        next_deposit_id: u32,
        next_revision: u64,
    ) {
        assert_eq!(
            record.id.value(),
            self.next_deposit_id,
            "geological deposit allocation must consume the current identity cursor"
        );
        assert_eq!(
            self.next_deposit_id.checked_add(1),
            Some(next_deposit_id),
            "geological deposit allocation must advance the identity cursor exactly once"
        );
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "geological deposit allocation must advance the owner revision exactly once"
        );
        assert!(
            !self.deposits.contains_key(&record.id),
            "geological deposit ID allocation must be unique"
        );
        self.spatial_index.insert(record.id, record.bounds());
        let previous = self.deposits.insert(record.id, record);
        assert!(
            previous.is_none(),
            "prechecked geological deposit insertion unexpectedly replaced a record"
        );
        self.next_deposit_id = next_deposit_id;
        self.revision = next_revision;
    }

    pub(crate) fn apply_extraction(
        &mut self,
        deposit: GeologicalDepositId,
        extracted: Mass,
        extracted_at: SimulationTick,
        next_revision: u64,
    ) {
        assert_eq!(
            self.revision.checked_add(1),
            Some(next_revision),
            "geological extraction must advance the owner revision exactly once"
        );
        let record = self.deposits.get_mut(&deposit).unwrap_or_else(|| {
            panic!("validated geological deposit disappeared without revision change")
        });
        assert_eq!(
            record.lifecycle,
            GeologicalDepositLifecycle::Available,
            "geological extraction cannot mutate an already depleted deposit"
        );
        assert!(
            extracted_at >= record.generated_at,
            "geological extraction cannot precede deposit generation"
        );
        assert!(
            record.depleted_at.is_none(),
            "available geological deposit cannot already carry a depletion tick"
        );
        assert!(
            !extracted.is_zero(),
            "geological extraction must transfer nonzero finite deposit mass"
        );
        let remaining_after = record
            .remaining_mass
            .checked_sub(extracted)
            .unwrap_or_else(|| {
                panic!(
                    "geological extraction of {} mg exceeds deposit {} remaining mass {} mg",
                    extracted.milligrams(),
                    deposit.value(),
                    record.remaining_mass.milligrams()
                )
            });
        record.remaining_mass = remaining_after;
        if remaining_after.is_zero() {
            record.lifecycle = GeologicalDepositLifecycle::Depleted;
            record.depleted_at = Some(extracted_at);
        }
        self.revision = next_revision;
    }

    pub(crate) fn has_valid_id_cursor(&self) -> bool {
        self.next_deposit_id != 0
            && self
                .deposits
                .keys()
                .next_back()
                .is_none_or(|highest| highest.value() < self.next_deposit_id)
    }
}

mod validation;

pub use validation::GeologyValidationError;
pub(crate) use validation::validate_loaded_geology;

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
