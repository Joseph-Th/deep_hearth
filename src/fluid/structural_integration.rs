//! Derives structure-owned loads from supported fluid stores.

use std::collections::BTreeMap;

#[cfg(test)]
use crate::core::quantity::Force;
use crate::core::state::AppState;
use crate::logistics::validate_player_fluid_store_access;
use crate::player::{PlayerActionGuard, validate_optional_player_action};
use crate::registry::Registries;
use crate::structural::{
    StructuralAnalysis, StructuralElementId, StructuralLifecycle, StructuralMutationError,
    StructuralMutationOutcome,
};

use super::FluidStoreId;

mod errors;
mod load;

pub use errors::{FluidStructuralLoadError, FluidSupportCommitError, FluidSupportError};
pub(crate) use load::{
    FluidContentsChange, ValidatedFluidStructuralLoad, validate_existing_fluid_load,
    validate_fluid_contents_changes, validate_unreserved_fluid_structural_load_headroom,
};
use load::{
    contents_mass_micrograms, support_force, supported_mass_micrograms, validate_existing_load,
    validate_structural_load_plan,
};

/// Successful fluid-store support change plus any resulting structural damage.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct FluidSupportOutcome {
    structural: Option<StructuralMutationOutcome>,
}

impl FluidSupportOutcome {
    #[must_use]
    pub fn structural_analysis(&self) -> Option<&StructuralAnalysis> {
        self.structural
            .as_ref()
            .map(StructuralMutationOutcome::analysis)
    }
}

/// Consumed proof that fluid ownership and the corresponding aggregate structural load agree.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct ValidatedFluidSupportChange {
    player_action: PlayerActionGuard,
    store: FluidStoreId,
    before: Option<StructuralElementId>,
    after: Option<StructuralElementId>,
    expected_fluid_revision: u64,
    next_fluid_revision: u64,
    expected_logistics_revision: u64,
    expected_player_work_revision: u64,
    expected_combat_revision: u64,
    structural: ValidatedFluidStructuralLoad,
}

impl ValidatedFluidSupportChange {
    /// Returns the precomputed structural consequence of this support change when load changes.
    #[must_use]
    pub fn structural_analysis(&self) -> Option<&StructuralAnalysis> {
        self.structural.analysis()
    }

    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<FluidSupportOutcome, FluidSupportCommitError> {
        let actual_logistics_revision = state.logistics().revision();
        if actual_logistics_revision != self.expected_logistics_revision {
            return Err(FluidSupportCommitError::StaleLogisticsRevision {
                expected: self.expected_logistics_revision,
                actual: actual_logistics_revision,
            });
        }
        self.player_action.precheck(state).map_err(|stale| {
            FluidSupportCommitError::StaleSurvivalRevision {
                expected: stale.expected,
                actual: stale.actual,
            }
        })?;
        let actual_player_work = state.player_work().revision();
        if actual_player_work != self.expected_player_work_revision {
            return Err(FluidSupportCommitError::StalePlayerWorkRevision {
                expected: self.expected_player_work_revision,
                actual: actual_player_work,
            });
        }
        let actual_combat = state.combat().revision();
        if actual_combat != self.expected_combat_revision {
            return Err(FluidSupportCommitError::StaleCombatRevision {
                expected: self.expected_combat_revision,
                actual: actual_combat,
            });
        }
        let actual_revision = state.fluid().revision();
        if actual_revision != self.expected_fluid_revision {
            return Err(FluidSupportCommitError::StaleFluidRevision {
                expected: self.expected_fluid_revision,
                actual: actual_revision,
            });
        }
        let Some(record) = state.fluid().get_store(self.store) else {
            return Err(FluidSupportCommitError::UnknownStore { store: self.store });
        };
        if record.supported_by() != self.before {
            return Err(FluidSupportCommitError::SupportChanged {
                store: self.store,
                expected: self.before,
                actual: record.supported_by(),
            });
        }
        state.fluid().assert_support_change_available(
            self.store,
            self.before,
            self.after,
            self.next_fluid_revision,
        );
        let structural = self
            .structural
            .commit_unreserved(state)
            .map_err(FluidSupportCommitError::Structure)?;
        state.fluid_state_mut().apply_support_change(
            self.store,
            self.before,
            self.after,
            self.next_fluid_revision,
        );
        Ok(FluidSupportOutcome { structural })
    }
}

fn validate_direct_action(state: &AppState) -> Result<PlayerActionGuard, FluidSupportError> {
    let action =
        validate_optional_player_action(state).map_err(|_| FluidSupportError::PlayerDead)?;
    // Eating and drinking occupy the actor's hands. Other active work may
    // legitimately coexist with changes to independent structural support.
    if state.logistics().player().is_some()
        && state
            .player_work()
            .active()
            .is_some_and(crate::labor::PlayerWork::is_direct_consumption)
    {
        return Err(FluidSupportError::PlayerBusy);
    }
    if state.logistics().player().is_some() && state.combat().has_prepared_strike() {
        return Err(FluidSupportError::PreparedStrikeActive);
    }
    Ok(action)
}

fn next_fluid_revision(state: &AppState) -> Result<(u64, u64), FluidSupportError> {
    let current = state.fluid().revision();
    let next = current
        .checked_add(1)
        .ok_or(FluidSupportError::FluidRevisionExhausted)?;
    Ok((current, next))
}

/// Validates placing one finite fluid store on an active structural member.
pub fn validate_mount_fluid_store(
    registries: &Registries,
    state: &AppState,
    store: FluidStoreId,
    element: StructuralElementId,
) -> Result<ValidatedFluidSupportChange, FluidSupportError> {
    let player_action = validate_direct_action(state)?;
    let record = state
        .fluid()
        .get_store(store)
        .ok_or(FluidSupportError::UnknownStore { store })?;
    validate_player_fluid_store_access(state, store).map_err(FluidSupportError::Access)?;
    if record.is_water_jar() {
        return Err(FluidSupportError::PortableWaterJar { store });
    }
    if state.fluid().is_natural_spring(store) {
        return Err(FluidSupportError::NaturalPoolIsNotAVessel { store });
    }
    if let Some(existing) = record.supported_by() {
        return Err(FluidSupportError::AlreadyMounted {
            store,
            element: existing,
        });
    }
    let target = state
        .structures()
        .get_element(element)
        .ok_or(FluidSupportError::Load(
            FluidStructuralLoadError::Structure(StructuralMutationError::UnknownElement {
                element,
            }),
        ))?;
    if target.lifecycle() != StructuralLifecycle::Active {
        return Err(FluidSupportError::TargetNotActive {
            element,
            lifecycle: target.lifecycle(),
        });
    }
    if let Some(position) = state.logistics().fluid_store_position(store)
        && !target.bounds().has_voxel(position)
    {
        return Err(FluidSupportError::KnownStoreOutsideTarget {
            store,
            position,
            element,
        });
    }
    let current =
        validate_existing_load(registries, state, element).map_err(FluidSupportError::Load)?;
    let added = contents_mass_micrograms(registries, store, record.contents())
        .map_err(FluidSupportError::Load)?;
    let next = current.checked_add(added).ok_or(FluidSupportError::Load(
        FluidStructuralLoadError::AggregateMassOverflow { element },
    ))?;
    let load = support_force(registries, element, next).map_err(FluidSupportError::Load)?;
    let structural =
        validate_structural_load_plan(registries, state, BTreeMap::from([(element, load)]))
            .map_err(FluidSupportError::Load)?;
    validate_unreserved_fluid_structural_load_headroom(state, Some(&structural))
        .map_err(FluidSupportError::Load)?;
    let (expected_fluid_revision, next_fluid_revision) = next_fluid_revision(state)?;
    Ok(ValidatedFluidSupportChange {
        player_action,
        store,
        before: None,
        after: Some(element),
        expected_fluid_revision,
        next_fluid_revision,
        expected_logistics_revision: state.logistics().revision(),
        expected_player_work_revision: state.player_work().revision(),
        expected_combat_revision: state.combat().revision(),
        structural,
    })
}

/// Validates removing one fluid store from structural support. Failed debris may be drained and unloaded.
pub fn validate_unmount_fluid_store(
    registries: &Registries,
    state: &AppState,
    store: FluidStoreId,
) -> Result<ValidatedFluidSupportChange, FluidSupportError> {
    let player_action = validate_direct_action(state)?;
    let record = state
        .fluid()
        .get_store(store)
        .ok_or(FluidSupportError::UnknownStore { store })?;
    validate_player_fluid_store_access(state, store).map_err(FluidSupportError::Access)?;
    let element = record
        .supported_by()
        .ok_or(FluidSupportError::NotMounted { store })?;
    if state.structures().get_element(element).is_none() {
        return Err(FluidSupportError::Load(
            FluidStructuralLoadError::UnknownSupport { store, element },
        ));
    }
    validate_existing_load(registries, state, element).map_err(FluidSupportError::Load)?;
    let remaining =
        supported_mass_micrograms(registries, state, element, &BTreeMap::new(), Some(store))
            .map_err(FluidSupportError::Load)?;
    let load = support_force(registries, element, remaining).map_err(FluidSupportError::Load)?;
    let structural =
        validate_structural_load_plan(registries, state, BTreeMap::from([(element, load)]))
            .map_err(FluidSupportError::Load)?;
    validate_unreserved_fluid_structural_load_headroom(state, Some(&structural))
        .map_err(FluidSupportError::Load)?;
    let (expected_fluid_revision, next_fluid_revision) = next_fluid_revision(state)?;
    Ok(ValidatedFluidSupportChange {
        player_action,
        store,
        before: Some(element),
        after: None,
        expected_fluid_revision,
        next_fluid_revision,
        expected_logistics_revision: state.logistics().revision(),
        expected_player_work_revision: state.player_work().revision(),
        expected_combat_revision: state.combat().revision(),
        structural,
    })
}

#[cfg(test)]
#[path = "structural_integration_tests.rs"]
mod tests;
