//! Deterministic passive loss from finite stores into unmodeled environmental energy domains.

use std::cmp::min;
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::Energy;
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::registry::Registries;

use super::definitions::{EnergyStoreDefinition, EnergyStoreDefinitionId};
use super::state::EnergyStoreId;

fn passive_dissipation_per_tick(
    registries: &Registries,
    definition: &EnergyStoreDefinition,
) -> Energy {
    registries
        .energy()
        .passive_dissipation_per_tick(definition.id())
}

/// Projects the greatest stored energy that can remain after an exact number of unavoidable
/// passive-loss ticks. The result is deterministic because registry validation requires passive
/// loss to integrate to whole nanojoules on every authoritative tick.
pub(crate) fn project_stored_energy_after_passive_dissipation(
    registries: &Registries,
    definition: &EnergyStoreDefinition,
    stored: Energy,
    ticks: TickSpan,
) -> Energy {
    if stored.is_zero() || ticks.is_zero() {
        return stored;
    }
    let per_tick = passive_dissipation_per_tick(registries, definition);
    if per_tick.is_zero() {
        return stored;
    }
    let stored_nj = stored.nanojoules();
    let per_tick_nj = per_tick.nanojoules();
    let tick_count = u128::from(ticks.value());
    let ticks_until_empty = stored_nj.div_ceil(per_tick_nj);
    if tick_count >= ticks_until_empty {
        return Energy::ZERO;
    }
    let dissipated = per_tick_nj
        .checked_mul(tick_count)
        .unwrap_or_else(|| unreachable!("sub-empty passive-loss projection fits u128"));
    Energy::from_nanojoules(
        stored_nj
            .checked_sub(dissipated)
            .unwrap_or_else(|| unreachable!("sub-empty passive-loss projection cannot underflow")),
    )
}

/// Failure to project a public passive-dissipation horizon from authored registry data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PassiveDissipationHorizonError {
    UnknownDefinition {
        definition: EnergyStoreDefinitionId,
    },
    StoredEnergyExceedsCapacity {
        definition: EnergyStoreDefinitionId,
        stored: Energy,
        capacity: Energy,
    },
    DurationOverflow {
        definition: EnergyStoreDefinitionId,
        stored: Energy,
    },
}

impl Display for PassiveDissipationHorizonError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownDefinition { definition } => write!(
                formatter,
                "unknown energy-store definition {}",
                definition.value()
            ),
            Self::StoredEnergyExceedsCapacity {
                definition,
                stored,
                capacity,
            } => write!(
                formatter,
                "energy-store definition {} cannot contain {} nJ because its capacity is {} nJ",
                definition.value(),
                stored.nanojoules(),
                capacity.nanojoules()
            ),
            Self::DurationOverflow { definition, stored } => write!(
                formatter,
                "energy-store definition {} needs more than the represented tick range to dissipate {} nJ",
                definition.value(),
                stored.nanojoules()
            ),
        }
    }
}

impl Error for PassiveDissipationHorizonError {}

/// Exact number of authoritative passive-loss ticks required to empty `stored` energy.
///
/// Returns zero ticks for an empty store and `Ok(None)` when the authored definition has no
/// passive-loss route. Only definitions owned by `registries` are accepted, so registry validation
/// has already proved that per-tick dissipation integrates exactly.
pub fn passive_dissipation_ticks_until_empty(
    registries: &Registries,
    definition: EnergyStoreDefinitionId,
    stored: Energy,
) -> Result<Option<TickSpan>, PassiveDissipationHorizonError> {
    let definition_record = registries
        .energy()
        .get_store(definition)
        .ok_or(PassiveDissipationHorizonError::UnknownDefinition { definition })?;
    if stored > definition_record.capacity() {
        return Err(
            PassiveDissipationHorizonError::StoredEnergyExceedsCapacity {
                definition,
                stored,
                capacity: definition_record.capacity(),
            },
        );
    }
    if stored.is_zero() {
        return Ok(Some(TickSpan::ZERO));
    }
    let per_tick = passive_dissipation_per_tick(registries, definition_record);
    if per_tick.is_zero() {
        return Ok(None);
    }
    let ticks = stored.nanojoules().div_ceil(per_tick.nanojoules());
    let ticks = u64::try_from(ticks)
        .map_err(|_| PassiveDissipationHorizonError::DurationOverflow { definition, stored })?;
    Ok(Some(TickSpan::new(ticks)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PassiveEnergyDissipationEntry {
    store: EnergyStoreId,
    stored_before: Energy,
    dissipated: Energy,
}

/// Pre-tick passive-loss decisions for every finite store with authored dissipation.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PassiveEnergyDissipationPlan {
    first: Option<PassiveEnergyDissipationEntry>,
    second: Option<PassiveEnergyDissipationEntry>,
    additional: Vec<PassiveEnergyDissipationEntry>,
}

impl PassiveEnergyDissipationPlan {
    fn push(&mut self, entry: PassiveEnergyDissipationEntry) {
        if self.first.is_none() {
            self.first = Some(entry);
        } else if self.second.is_none() {
            self.second = Some(entry);
        } else {
            self.additional.push(entry);
        }
    }

    fn entries(&self) -> impl Iterator<Item = &PassiveEnergyDissipationEntry> {
        self.first
            .iter()
            .chain(self.second.iter())
            .chain(&self.additional)
    }

    fn finalize_lookup(&mut self) {
        // Entries arrive grouped by store definition, not by physical store
        // identity. Keep the two common no-allocation slots and index only
        // the uncommon larger tail for repeated shaft and warmth queries.
        self.additional.sort_unstable_by_key(|entry| entry.store);
    }

    fn is_empty(&self) -> bool {
        self.first.is_none()
    }

    pub(crate) fn energy_revision_steps(&self) -> u64 {
        u64::from(!self.is_empty())
    }

    pub(crate) fn dissipated_stores(&self) -> impl Iterator<Item = EnergyStoreId> + '_ {
        self.entries().map(|entry| entry.store)
    }

    pub(crate) fn dissipated_for_store(&self, store: EnergyStoreId) -> Energy {
        self.first
            .filter(|entry| entry.store == store)
            .or_else(|| self.second.filter(|entry| entry.store == store))
            .or_else(|| {
                self.additional
                    .binary_search_by_key(&store, |entry| entry.store)
                    .ok()
                    .map(|index| self.additional[index])
            })
            .map_or(Energy::ZERO, |entry| entry.dissipated)
    }
}

/// Decides passive losses against the pre-tick energy snapshot without mutation.
pub(crate) fn decide_passive_energy_dissipation(
    registries: &Registries,
    state: &AppState,
) -> PassiveEnergyDissipationPlan {
    let mut plan = PassiveEnergyDissipationPlan::default();
    for (definition, stores) in state.energy().nonempty_store_groups() {
        let per_tick = registries.energy().passive_dissipation_per_tick(definition);
        if per_tick.is_zero() {
            continue;
        }
        for store in stores {
            let record = state.energy().get_store(*store).unwrap_or_else(|| {
                panic!(
                    "runtime invariant broken: nonempty energy-store index references missing store {}",
                    store.value()
                )
            });
            let dissipated = min(record.stored(), per_tick);
            if dissipated.is_zero() {
                continue;
            }
            plan.push(PassiveEnergyDissipationEntry {
                store: record.id(),
                stored_before: record.stored(),
                dissipated,
            });
        }
    }
    plan.finalize_lookup();
    plan
}

/// Applies pre-tick passive losses after other same-tick energy ingress has committed.
///
/// Earlier canonical tick phases may add to a store but may not consume energy that was present in
/// the pre-tick snapshot. This keeps newly captured energy observable until the following tick.
pub(crate) fn apply_passive_energy_dissipation(
    state: &mut AppState,
    plan: PassiveEnergyDissipationPlan,
) {
    if plan.is_empty() {
        return;
    }
    for entry in plan.entries() {
        let stored = state
            .energy()
            .get_store(entry.store)
            .unwrap_or_else(|| {
                panic!(
                    "runtime invariant broken: passively dissipating energy store {} disappeared",
                    entry.store.value()
                )
            })
            .stored();
        assert!(
            stored >= entry.stored_before,
            "same-tick phases consumed pre-tick energy before passive dissipation"
        );
    }

    let current_revision = state.energy().revision();
    let next_revision = current_revision
        .checked_add(1)
        .unwrap_or_else(|| panic!("prevalidated passive energy revision exhausted"));
    let PassiveEnergyDissipationPlan {
        first,
        second,
        additional,
    } = plan;
    let energy = state.energy_state_mut();
    if let Some(entry) = first {
        energy.subtract_stored_energy(entry.store, entry.dissipated);
    }
    if let Some(entry) = second {
        energy.subtract_stored_energy(entry.store, entry.dissipated);
    }
    for entry in additional {
        energy.subtract_stored_energy(entry.store, entry.dissipated);
    }
    energy.apply_revision(next_revision);
}

#[cfg(test)]
#[path = "passive_dissipation_tests.rs"]
mod tests;
