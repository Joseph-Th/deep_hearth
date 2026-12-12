//! Familiar revision- and tick-bound stack projection over authoritative material lots.
//!
//! Lots remain the inventory owner's physical records. This read surface groups only matter that
//! the same owner already considers merge-compatible, so presentation and direct manipulation can
//! expose ordinary stacks without copying custody or leaking runtime lot identities.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::{Mass, Temperature};
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::{
    CommodityKey, MaterialComposition, ParticleSizeDistribution, ParticleSizeRange,
};
use crate::registry::Registries;

use super::coalescing::{
    LotMergePolicy, lots_are_merge_compatible, merge_compatible_storage_histories,
};
use super::{
    MaterialLotProfile, MaterialLotProvenance, MaterialLotSelection, MaterialStorageHistory,
    StockpileId,
};

/// Failure while projecting or resolving a familiar material stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialStackProjectionError {
    UnknownStockpile {
        stockpile: StockpileId,
    },
    StaleInventoryRevision {
        expected: u64,
        actual: u64,
    },
    StaleSimulationTick {
        expected: SimulationTick,
        actual: SimulationTick,
    },
    StackMembershipChanged {
        stockpile: StockpileId,
    },
    SourceMismatch {
        expected: StockpileId,
        actual: StockpileId,
    },
    ZeroMass,
    MassExceedsStack {
        requested: Mass,
        available: Mass,
    },
}

impl Display for MaterialStackProjectionError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownStockpile { stockpile } => {
                write!(
                    formatter,
                    "unknown material-stack stockpile {}",
                    stockpile.value()
                )
            }
            Self::StaleInventoryRevision { expected, actual } => write!(
                formatter,
                "material stack expected inventory revision {expected} but current revision is {actual}"
            ),
            Self::StaleSimulationTick { expected, actual } => write!(
                formatter,
                "material stack was projected at simulation tick {} but current tick is {}",
                expected.value(),
                actual.value()
            ),
            Self::StackMembershipChanged { stockpile } => write!(
                formatter,
                "material stack in stockpile {} no longer has the same physical lot membership",
                stockpile.value()
            ),
            Self::SourceMismatch { expected, actual } => write!(
                formatter,
                "material stack belongs to stockpile {} but transfer source is {}",
                actual.value(),
                expected.value()
            ),
            Self::ZeroMass => formatter.write_str("material stack transfer mass must be nonzero"),
            Self::MassExceedsStack {
                requested,
                available,
            } => write!(
                formatter,
                "material stack contains {} mg but transfer requests {} mg",
                available.milligrams(),
                requested.milligrams()
            ),
        }
    }
}

impl Error for MaterialStackProjectionError {}

/// One familiar stack projected from one inventory revision and simulation tick.
///
/// Exact lot membership is intentionally private. Callers may inspect the physical distinctions
/// that make this stack separate and pass the projection back to an owner action, but do not need
/// to persist or manipulate lot IDs themselves.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MaterialStackProjection {
    expected_inventory_revision: u64,
    expected_tick: SimulationTick,
    stockpile: StockpileId,
    index: usize,
    profile: MaterialLotProfile,
    provenance: MaterialLotProvenance,
    storage_history: MaterialStorageHistory,
    ambient_storage_age_parts: u128,
    mass: Mass,
    selections: Vec<MaterialLotSelection>,
}

/// Opaque, copyable choice of one observed physical stack at an exact inventory
/// revision and simulation tick. Its index is not a lot identity: resolving it
/// always reprojects through inventory and rejects changed custody or age.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaterialStackChoice {
    stockpile: StockpileId,
    index: usize,
    revision: u64,
    tick: SimulationTick,
}

/// Retained observation of physical lot membership, never a custody reservation or
/// authorization. An order may reobserve it across unrelated inventory revisions.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RetainedMaterialStack {
    stockpile: StockpileId,
    profile: MaterialLotProfile,
    selections: Vec<MaterialLotSelection>,
}

impl RetainedMaterialStack {
    pub(crate) fn stockpile(&self) -> StockpileId {
        self.stockpile
    }

    pub(crate) fn commodity(&self) -> CommodityKey {
        self.profile.commodity()
    }

    pub(crate) fn is_pure(&self) -> bool {
        self.profile.composition().pure_material() == Some(self.commodity().material())
    }

    pub(crate) fn mass(&self) -> Option<Mass> {
        self.selections
            .iter()
            .try_fold(Mass::ZERO, |sum, selection| {
                sum.checked_add(selection.mass())
            })
    }

    /// Historical references may have been consumed, moved, or merged by other
    /// operations. They are valid observations only of previously allocated IDs.
    pub(crate) fn valid_reference(&self, registries: &Registries, state: &AppState) -> bool {
        let materials = registries.materials();
        self.stockpile.value() != 0
            && self.stockpile.value() < state.inventory().next_stockpile_id()
            && !self.selections.is_empty()
            && self.selections.iter().all(|selection| {
                !selection.mass().is_zero()
                    && selection.lot().value() != 0
                    && selection.lot().value() < state.inventory().next_lot_id()
            })
            && self
                .selections
                .windows(2)
                .all(|pair| pair[0].lot() < pair[1].lot())
            && self.mass().is_some()
            && materials.has_commodity(self.commodity())
            && self.profile.composition().validate().is_ok()
            && self
                .profile
                .composition()
                .parts_per_million(self.commodity().material())
                > 0
            && crate::material::validate_material_phase_state(
                materials,
                self.commodity(),
                self.profile.composition(),
                self.profile.temperature(),
            )
            .is_ok()
            && crate::material::validate_material_particle_size_state(
                materials,
                self.commodity(),
                self.profile.particle_size_distribution(),
            )
            .is_ok()
    }

    /// Compare a retained whole cohort with the exact physical contribution
    /// promised by the producing job, not just its commodity name.
    pub(crate) fn matches_spec(&self, spec: &crate::material::MaterialLotSpec) -> bool {
        self.selections.len() == 1
            && self.profile == MaterialLotProfile::from_spec(spec)
            && self.mass() == Some(spec.mass())
    }

    /// Receipt-only capture. The entire projected stack must be exactly the
    /// one landed parcel. Merging with pre-existing or simultaneous output is
    /// not authorization to take any arbitrary share of that stack.
    pub(crate) fn from_landing(
        registries: &Registries,
        state: &AppState,
        stockpile: StockpileId,
        lot: super::MaterialLotId,
        spec: &crate::material::MaterialLotSpec,
    ) -> Option<Self> {
        let stack = project_material_stacks(registries, state, stockpile)
            .ok()?
            .into_iter()
            .find(|stack| {
                stack.profile == MaterialLotProfile::from_spec(spec)
                    && stack.selections == [MaterialLotSelection::new(lot, spec.mass())]
                    && stack.mass == spec.mass()
            })?;
        Some(Self {
            stockpile,
            profile: stack.profile,
            selections: stack.selections,
        })
    }

    pub(crate) fn reobserve(
        &self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<MaterialStackProjection, MaterialStackProjectionError> {
        project_material_stacks(registries, state, self.stockpile)?
            .into_iter()
            .find(|candidate| {
                candidate.selections == self.selections && candidate.profile == self.profile
            })
            .ok_or(MaterialStackProjectionError::StackMembershipChanged {
                stockpile: self.stockpile,
            })
    }
}

impl MaterialStackProjection {
    /// Retain one displayed stack choice across an input frame without exposing
    /// its private material-lot membership to the controller.
    pub const fn choice(&self) -> MaterialStackChoice {
        MaterialStackChoice {
            stockpile: self.stockpile,
            index: self.index,
            revision: self.expected_inventory_revision,
            tick: self.expected_tick,
        }
    }
    /// Marks a physical byproduct on the same stack used by ordinary transfer and recovery.
    /// Residue remains conserved inventory rather than an abstract trash counter.
    #[must_use]
    pub fn is_residual(&self, registries: &Registries) -> bool {
        registries
            .materials()
            .is_residual_commodity(self.profile.commodity())
    }

    #[must_use]
    pub const fn stockpile(&self) -> StockpileId {
        self.stockpile
    }

    #[must_use]
    pub const fn commodity(&self) -> CommodityKey {
        self.profile.commodity()
    }

    #[must_use]
    pub const fn mass(&self) -> Mass {
        self.mass
    }

    #[must_use]
    pub const fn temperature(&self) -> Temperature {
        self.profile.temperature()
    }

    #[must_use]
    pub const fn composition(&self) -> &MaterialComposition {
        self.profile.composition()
    }

    #[must_use]
    pub fn particle_size(&self) -> Option<ParticleSizeRange> {
        self.profile.particle_size()
    }

    #[must_use]
    pub const fn particle_size_distribution(&self) -> Option<&ParticleSizeDistribution> {
        self.profile.particle_size_distribution()
    }

    #[must_use]
    pub const fn created_at(&self) -> SimulationTick {
        self.provenance.earliest_created_at()
    }

    #[must_use]
    pub const fn latest_created_at(&self) -> SimulationTick {
        self.provenance.latest_created_at()
    }

    /// Current ambient-equivalent storage exposure used by perishability rules.
    ///
    /// One ambient simulation tick equals `STORAGE_AGE_PARTS_PER_TICK` parts. This is a read-side
    /// physical freshness fact, not a lot identity or a second storage-history owner.
    #[must_use]
    pub const fn ambient_storage_age_parts(&self) -> u128 {
        self.ambient_storage_age_parts
    }

    pub(crate) const fn storage_history(&self) -> MaterialStorageHistory {
        self.storage_history
    }

    fn validate_inventory_revision(
        &self,
        state: &AppState,
    ) -> Result<(), MaterialStackProjectionError> {
        let actual_revision = state.inventory().revision();
        if actual_revision != self.expected_inventory_revision {
            return Err(MaterialStackProjectionError::StaleInventoryRevision {
                expected: self.expected_inventory_revision,
                actual: actual_revision,
            });
        }
        Ok(())
    }

    /// Reobserves the same physical stack after time advances without an inventory mutation.
    ///
    /// Inventory owns the private lot membership. Public commodity, provenance, and mass alone
    /// cannot identify equal-looking food cohorts with different storage histories. Reproject
    /// through the owner and retain the exact cohort rather than guessing its replacement.
    pub fn refreshed(
        &self,
        registries: &Registries,
        state: &AppState,
    ) -> Result<Self, MaterialStackProjectionError> {
        self.validate_inventory_revision(state)?;
        project_material_stacks(registries, state, self.stockpile)?
            .into_iter()
            .find(|candidate| candidate.selections == self.selections)
            .ok_or(MaterialStackProjectionError::StackMembershipChanged {
                stockpile: self.stockpile,
            })
    }

    /// Reobserve the exact remainder after a completed action consumed a prefix
    /// of this stack via `selections_for_mass`. This is observation, not work
    /// authorization. Stop rather than substitute a different or merged cohort.
    pub fn remainder_after_consumption(
        &self,
        registries: &Registries,
        state: &AppState,
        consumed: Mass,
    ) -> Result<Option<Self>, MaterialStackProjectionError> {
        self.retained_remainder(consumed)?
            .map(|remainder| remainder.reobserve(registries, state))
            .transpose()
    }

    /// Capture the exact expected remainder without assuming future custody.
    pub(crate) fn retained_remainder(
        &self,
        consumed: Mass,
    ) -> Result<Option<RetainedMaterialStack>, MaterialStackProjectionError> {
        if consumed.is_zero() {
            return Err(MaterialStackProjectionError::ZeroMass);
        }
        if consumed > self.mass {
            return Err(MaterialStackProjectionError::MassExceedsStack {
                requested: consumed,
                available: self.mass,
            });
        }
        if consumed == self.mass {
            return Ok(None);
        }
        let mut remove = consumed;
        let mut expected = Vec::new();
        for selection in &self.selections {
            let taken = remove.min(selection.mass());
            remove = remove.checked_sub(taken).expect("bounded removal");
            let left = selection
                .mass()
                .checked_sub(taken)
                .expect("bounded removal");
            if !left.is_zero() {
                expected.push(MaterialLotSelection::new(selection.lot(), left));
            }
        }
        Ok(Some(RetainedMaterialStack {
            stockpile: self.stockpile,
            profile: self.profile.clone(),
            selections: expected,
        }))
    }

    /// Rejects snapshots retained beyond either an inventory mutation or an aging tick.
    pub(crate) fn validate_current(
        &self,
        state: &AppState,
    ) -> Result<(), MaterialStackProjectionError> {
        self.validate_inventory_revision(state)?;
        let actual_tick = state.tick();
        if actual_tick != self.expected_tick {
            return Err(MaterialStackProjectionError::StaleSimulationTick {
                expected: self.expected_tick,
                actual: actual_tick,
            });
        }
        Ok(())
    }

    /// Checks one stack portion without allocating or exposing its private lot slices.
    /// Batch consumers may validate each input then resolve merged stack requests once.
    pub(crate) fn validate_selection_mass(
        &self,
        state: &AppState,
        expected_source: StockpileId,
        requested: Mass,
    ) -> Result<(), MaterialStackProjectionError> {
        self.validate_current(state)?;
        if self.stockpile != expected_source {
            return Err(MaterialStackProjectionError::SourceMismatch {
                expected: expected_source,
                actual: self.stockpile,
            });
        }
        if requested.is_zero() {
            return Err(MaterialStackProjectionError::ZeroMass);
        }
        if requested > self.mass {
            return Err(MaterialStackProjectionError::MassExceedsStack {
                requested,
                available: self.mass,
            });
        }
        Ok(())
    }

    pub(crate) fn selections_for_mass(
        &self,
        state: &AppState,
        expected_source: StockpileId,
        requested: Mass,
    ) -> Result<Vec<MaterialLotSelection>, MaterialStackProjectionError> {
        self.validate_selection_mass(state, expected_source, requested)?;
        let mut remaining = requested;
        let mut resolved = Vec::new();
        for selection in &self.selections {
            if remaining.is_zero() {
                break;
            }
            let mass = if remaining < selection.mass() {
                remaining
            } else {
                selection.mass()
            };
            resolved.push(MaterialLotSelection::new(selection.lot(), mass));
            remaining = remaining.checked_sub(mass).unwrap_or_else(|| {
                unreachable!("selected stack slice cannot exceed remaining mass")
            });
        }
        assert!(
            remaining.is_zero(),
            "projected stack membership must cover its reported mass"
        );
        Ok(resolved)
    }
}

/// Projects one stockpile as stable familiar stacks without changing inventory ownership.
///
/// A stack boundary is exactly a boundary the inventory owner would preserve while coalescing:
/// profile differences always split, and age-sensitive materials additionally split when their
/// storage histories do not have identical current and future projections under this stockpile's
/// preservation rate.
pub fn project_material_stacks(
    registries: &Registries,
    state: &AppState,
    stockpile: StockpileId,
) -> Result<Vec<MaterialStackProjection>, MaterialStackProjectionError> {
    let record = state
        .inventory()
        .get_stockpile(stockpile)
        .ok_or(MaterialStackProjectionError::UnknownStockpile { stockpile })?;
    let preservation = record.storage_profile().preservation_multiplier_ppm();
    let at = state.tick();
    let revision = state.inventory().revision();
    let mut stacks = Vec::<MaterialStackProjection>::new();
    // Keys borrow immutable authoritative lot profiles. Keep the visible stack vector in first-lot
    // order while indexing merge-equivalent profiles and, for edible matter, exact age cohorts.
    // This avoids scanning all earlier stacks for every additional physical lot.
    let mut indices = BTreeMap::<(&MaterialLotProfile, Option<(u128, u128)>), usize>::new();

    for lot_id in state.inventory().lot_ids(stockpile) {
        let lot = state.inventory().get_lot(lot_id).unwrap_or_else(|| {
            panic!("runtime invariant broken: indexed material lot disappeared")
        });
        let merge_policy = LotMergePolicy::for_commodity(registries, lot.commodity());
        let cohort = match merge_policy {
            LotMergePolicy::OldestStorageExposure => None,
            LotMergePolicy::ExactStorageExposure => Some(
                lot.storage_history()
                    .projection_cohort(at, preservation)
                    .unwrap_or_else(|| panic!("validated edible lot has invalid storage history")),
            ),
        };
        let key = (lot.profile(), cohort);
        if let Some(&index) = indices.get(&key) {
            let stack = &mut stacks[index];
            debug_assert!(lots_are_merge_compatible(
                &stack.profile,
                stack.storage_history,
                lot.profile(),
                lot.storage_history(),
                at,
                preservation,
                merge_policy,
            ));
            (stack.storage_history, stack.ambient_storage_age_parts) =
                merge_compatible_storage_histories(
                    stack.storage_history,
                    lot.storage_history(),
                    at,
                    preservation,
                    merge_policy,
                );
            stack.mass = stack
                .mass
                .checked_add(lot.mass())
                .unwrap_or_else(|| panic!("validated stockpile stack mass overflowed"));
            stack.provenance = stack.provenance.merged(lot.provenance());
            stack
                .selections
                .push(MaterialLotSelection::new(lot.id(), lot.mass()));
            continue;
        }
        indices.insert(key, stacks.len());
        stacks.push(MaterialStackProjection {
            expected_inventory_revision: revision,
            expected_tick: at,
            stockpile,
            index: stacks.len(),
            profile: lot.profile().clone(),
            provenance: lot.provenance(),
            storage_history: lot.storage_history(),
            ambient_storage_age_parts: lot
                .storage_history()
                .project(at, preservation)
                .unwrap_or_else(|| panic!("validated material storage-age projection overflowed")),
            mass: lot.mass(),
            selections: vec![MaterialLotSelection::new(lot.id(), lot.mass())],
        });
    }
    Ok(stacks)
}

/// Resolve a deliberately selected stack only against its original physical
/// snapshot. A slow-boundary mutation cannot silently redirect the choice to
/// another same-commodity freshness or temperature cohort.
pub fn resolve_material_stack_choice(
    registries: &Registries,
    state: &AppState,
    choice: MaterialStackChoice,
) -> Result<MaterialStackProjection, MaterialStackProjectionError> {
    let actual = state.inventory().revision();
    if actual != choice.revision {
        return Err(MaterialStackProjectionError::StaleInventoryRevision {
            expected: choice.revision,
            actual,
        });
    }
    if state.tick() != choice.tick {
        return Err(MaterialStackProjectionError::StaleSimulationTick {
            expected: choice.tick,
            actual: state.tick(),
        });
    }
    project_material_stacks(registries, state, choice.stockpile)?
        .into_iter()
        .nth(choice.index)
        .ok_or(MaterialStackProjectionError::StackMembershipChanged {
            stockpile: choice.stockpile,
        })
}

#[cfg(test)]
#[path = "stack_projection_tests.rs"]
mod tests;
