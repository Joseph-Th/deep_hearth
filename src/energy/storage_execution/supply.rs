//! Finite-energy discharge selection, reservation, and exact consumption.

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Energy, Power};
use crate::core::state::AppState;
use crate::energy::{EnergyStoreOccupancy, energy_store_occupancy};
use crate::production::ProcessId;
use crate::registry::Registries;

use crate::energy::definitions::{EnergyCarrier, EnergyStoreDefinitionId};
use crate::energy::state::{EnergyState, EnergyStoreId};

mod errors;

pub(crate) use errors::EnergyReservationError;
pub use errors::EnergySupplyError;

/// Exact energy/provenance snapshot moved from a finite store into an operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConsumedEnergyTrace {
    source: EnergyStoreId,
    definition: EnergyStoreDefinitionId,
    carrier: EnergyCarrier,
    energy: Energy,
}

impl ConsumedEnergyTrace {
    #[must_use]
    pub const fn source(self) -> EnergyStoreId {
        self.source
    }

    #[must_use]
    pub const fn definition(self) -> EnergyStoreDefinitionId {
        self.definition
    }

    #[must_use]
    pub const fn carrier(self) -> EnergyCarrier {
        self.carrier
    }

    #[must_use]
    pub const fn energy(self) -> Energy {
        self.energy
    }
}

/// Current read-only supply envelope for one unoccupied finite energy store.
///
/// This is a planning projection, not a reservation. A later mutation may invalidate it, so
/// consequential callers must still bind an exact amount through [`validate_energy_supply`] or
/// `validate_energy_supply_request`.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct EnergySupplyAccess {
    expected_revision: u64,
    store: EnergyStoreId,
    definition: EnergyStoreDefinitionId,
    carrier: EnergyCarrier,
    capacity: Energy,
    available: Energy,
    max_output_power: Power,
}

impl EnergySupplyAccess {
    #[cfg(test)]
    #[must_use]
    pub(crate) const fn store(self) -> EnergyStoreId {
        self.store
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn definition(self) -> EnergyStoreDefinitionId {
        self.definition
    }

    #[must_use]
    pub(crate) const fn carrier(self) -> EnergyCarrier {
        self.carrier
    }

    /// Use the same immutable compatibility edge as menus and durable production admission.
    pub(crate) fn validate_process(
        self,
        registries: &Registries,
        process: ProcessId,
    ) -> Result<(), EnergySupplyError> {
        if registries
            .process_topology(process)
            .is_some_and(|topology| {
                topology
                    .compatible_energy_stores()
                    .contains(&self.definition)
            })
        {
            Ok(())
        } else {
            Err(EnergySupplyError::IncompatibleProcess {
                store: self.store,
                process,
            })
        }
    }

    #[must_use]
    pub(crate) const fn capacity(self) -> Energy {
        self.capacity
    }

    #[must_use]
    pub(crate) const fn available(self) -> Energy {
        self.available
    }

    #[must_use]
    pub(crate) const fn max_output_power(self) -> Power {
        self.max_output_power
    }
}

/// Read-only revision-bound proof that one store can supply an exact energy amount.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValidatedEnergySupply {
    expected_revision: u64,
    trace: ConsumedEnergyTrace,
    max_output_power: Power,
}

impl ValidatedEnergySupply {
    #[must_use]
    pub const fn trace(self) -> ConsumedEnergyTrace {
        self.trace
    }

    #[must_use]
    pub const fn max_output_power(self) -> Power {
        self.max_output_power
    }
}

/// Assesses whether one finite store is currently usable as a supply and exposes its exact envelope.
///
/// Empty stores return successfully with zero available energy. Occupied stores and stores without
/// an authored output direction are not currently usable supplies and return the same typed access
/// errors used by exact validation.
pub(crate) fn assess_energy_supply_access(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
) -> Result<EnergySupplyAccess, EnergySupplyError> {
    let Some(record) = state.energy().get_store(store) else {
        return Err(EnergySupplyError::UnknownStore { store });
    };
    let Some(definition) = registries.energy().get_store(record.definition()) else {
        return Err(EnergySupplyError::UnknownDefinition {
            store,
            definition: record.definition(),
        });
    };
    if definition.max_output_power().is_zero() {
        return Err(EnergySupplyError::NoOutputPower { store });
    }
    match energy_store_occupancy(state, store) {
        Some(EnergyStoreOccupancy::Production { job, release }) => {
            return Err(EnergySupplyError::StoreBusy {
                store,
                job,
                release,
            });
        }
        Some(EnergyStoreOccupancy::ManualPower) => {
            return Err(EnergySupplyError::StoreBusyManualPower { store });
        }
        None => {}
    }
    Ok(EnergySupplyAccess {
        expected_revision: state.energy().revision(),
        store,
        definition: record.definition(),
        carrier: definition.carrier(),
        capacity: definition.capacity(),
        available: record.stored(),
        max_output_power: definition.max_output_power(),
    })
}

/// Binds an exact energy amount to the current energy-state revision without mutation.
pub fn validate_energy_supply(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    requested: Energy,
) -> Result<ValidatedEnergySupply, EnergySupplyError> {
    if requested.is_zero() {
        return Err(EnergySupplyError::ZeroEnergy);
    }
    let access = assess_energy_supply_access(registries, state, store)?;
    validate_energy_supply_request(access, requested)
}

/// Binds an exact requested amount to one assessed supply envelope.
///
/// Process resolvers use this after validating process-specific properties such as carrier
/// compatibility. The resulting proof remains bound to the energy revision captured by the access
/// assessment, so callers inspect the observable envelope once without weakening stale-state
/// rejection at the eventual reservation boundary.
pub(crate) fn validate_energy_supply_request(
    access: EnergySupplyAccess,
    requested: Energy,
) -> Result<ValidatedEnergySupply, EnergySupplyError> {
    if requested.is_zero() {
        return Err(EnergySupplyError::ZeroEnergy);
    }
    if access.available < requested {
        return Err(EnergySupplyError::InsufficientEnergy {
            store: access.store,
            available: access.available,
            requested,
        });
    }
    Ok(ValidatedEnergySupply {
        expected_revision: access.expected_revision,
        trace: ConsumedEnergyTrace {
            source: access.store,
            definition: access.definition,
            carrier: access.carrier,
            energy: requested,
        },
        max_output_power: access.max_output_power,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct EnergyConsumptionReservation {
    expected_revision: u64,
    next_revision: u64,
    trace: ConsumedEnergyTrace,
}

impl EnergyConsumptionReservation {
    pub(crate) const fn expected_revision(&self) -> u64 {
        self.expected_revision
    }

    pub(crate) const fn trace(&self) -> ConsumedEnergyTrace {
        self.trace
    }

    pub(crate) fn assert_matches_state(&self, state: &EnergyState) {
        assert_eq!(
            state.revision(),
            self.expected_revision,
            "energy consumption reservation requires its validated owner revision"
        );
        assert_eq!(
            self.expected_revision.checked_add(1),
            Some(self.next_revision),
            "energy consumption reservation must advance the energy revision exactly once"
        );
        let record = state.get_store(self.trace.source).unwrap_or_else(|| {
            panic!(
                "validated energy source {} disappeared before commit",
                self.trace.source.value()
            )
        });
        assert_eq!(
            record.definition(),
            self.trace.definition,
            "validated energy source definition changed before commit"
        );
        assert!(
            record.stored() >= self.trace.energy,
            "validated energy source no longer contains reserved energy"
        );
    }
}

pub(crate) fn validate_energy_consumption_reservation(
    state: &EnergyState,
    selection: ValidatedEnergySupply,
) -> Result<EnergyConsumptionReservation, EnergyReservationError> {
    if state.revision() != selection.expected_revision {
        return Err(EnergyReservationError::StaleSelection {
            expected: selection.expected_revision,
            actual: state.revision(),
        });
    }
    let trace = selection.trace;
    let Some(record) = state.get_store(trace.source) else {
        return Err(EnergyReservationError::UnknownStore {
            store: trace.source,
        });
    };
    if record.stored() < trace.energy {
        return Err(EnergyReservationError::InsufficientEnergy {
            store: trace.source,
            available: record.stored(),
            requested: trace.energy,
        });
    }
    let next_revision = state
        .revision()
        .checked_add(1)
        .ok_or(EnergyReservationError::RevisionExhausted)?;
    Ok(EnergyConsumptionReservation {
        expected_revision: state.revision(),
        next_revision,
        trace,
    })
}

/// Applies a finite-energy reservation after a surrounding transaction has checked its revision.
///
/// Cross-owner commits use this infallible form only after all recoverable conflicts have been
/// rejected, so a prior structural mutation cannot be followed by a stale-energy error.
pub(crate) fn apply_prechecked_energy_consumption_reservation(
    state: &mut EnergyState,
    reservation: EnergyConsumptionReservation,
) -> ConsumedEnergyTrace {
    reservation.assert_matches_state(state);
    let trace = reservation.trace;
    state.subtract_stored_energy(trace.source, trace.energy);
    state.apply_revision(reservation.next_revision);
    trace
}
