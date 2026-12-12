//! Owns durable production jobs, schedules, reservations, and resource-occupancy indexes.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::local_order::LocalProductionOrder;
use crate::core::time::SimulationTick;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{InventoryState, StockpileId};

mod headroom;
mod indexes;
mod job;
mod lifecycle;
mod validation;

pub(in crate::production) use indexes::ProductionAvailabilityDependencyRevisions;
use indexes::ProductionIndexes;
pub(in crate::production) use job::{
    ProductionJobEquipment, ProductionJobIdentity, ProductionJobResources, ProductionJobSchedule,
};
pub use job::{
    ProductionJobId, ProductionJobRecord, ProductionOccupancyRelease, ProductionOutputStream,
    ProductionSuspension, ProductionSuspensionReason,
};
pub use validation::ProductionValidationError;
pub(crate) use validation::{
    validate_loaded_production, validate_loaded_production_schedule_history,
};

/// Runtime owner for active process jobs and deterministic scheduling/resource indexes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProductionState {
    revision: u64,
    next_job_id: u64,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_btree_map_no_duplicates")]
    jobs: BTreeMap<ProductionJobId, ProductionJobRecord>,
    /// A single player-assigned local production order; future batches own no resources.
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    pub(super) local_order: Option<LocalProductionOrder>,
    #[serde(skip)]
    indexes: ProductionIndexes,
}

impl ProductionState {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            next_job_id: 1,
            jobs: BTreeMap::new(),
            local_order: None,
            indexes: ProductionIndexes::new(),
        }
    }

    pub(crate) const fn revision(&self) -> u64 {
        self.revision
    }

    pub(super) const fn next_job_id(&self) -> u64 {
        self.next_job_id
    }

    pub(crate) fn has_valid_id_cursor(&self) -> bool {
        self.next_job_id != 0
            && self
                .jobs
                .keys()
                .next_back()
                .is_none_or(|highest| highest.value() < self.next_job_id)
    }

    pub(crate) fn rebuild_derived_indexes(&mut self) {
        self.indexes.rebuild(self.jobs.iter());
    }

    pub(in crate::production) fn physical_availability_dependencies_changed(
        &self,
        current: ProductionAvailabilityDependencyRevisions,
    ) -> bool {
        self.indexes
            .physical_availability_dependencies_changed(current)
    }

    pub(in crate::production) fn record_physical_availability_dependencies(
        &mut self,
        current: ProductionAvailabilityDependencyRevisions,
    ) {
        self.indexes
            .record_physical_availability_dependencies(current);
    }

    /// Suspended work-in-process only; avoid surveying unrelated running jobs
    /// when checking whether an immediate recovery can complete this tick.
    pub(in crate::production) fn suspended_jobs(
        &self,
    ) -> impl Iterator<Item = &ProductionJobRecord> + '_ {
        self.indexes.suspended_jobs().map(|id| {
            self.jobs.get(&id).unwrap_or_else(|| {
                panic!(
                    "runtime invariant broken: suspended production index references missing job {}",
                    id.value()
                )
            })
        })
    }

    pub(in crate::production) fn player_labor_suspended_jobs(
        &self,
    ) -> impl Iterator<Item = ProductionJobId> + '_ {
        self.indexes.player_labor_suspended_jobs()
    }

    pub(in crate::production) fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub(in crate::production) fn physical_availability_candidate_jobs(
        &self,
        inventory: &InventoryState,
    ) -> Vec<ProductionJobId> {
        self.indexes
            .physical_availability_candidate_jobs(|stockpile| {
                inventory
                    .get_stockpile(stockpile)
                    .unwrap_or_else(|| {
                        panic!(
                            "runtime invariant broken: production output references missing stockpile {}",
                            stockpile.value()
                        )
                    })
                    .supported_by()
                    .is_some()
            })
    }

    pub(crate) fn earliest_due_tick(&self) -> Option<SimulationTick> {
        self.indexes.earliest_due_tick()
    }

    /// The indexed, active jobs completing on an exact tick, in stable identity order.
    /// No unrelated or suspended production job needs inspection.
    pub(crate) fn jobs_due_at(&self, tick: SimulationTick) -> BTreeSet<ProductionJobId> {
        self.indexes.jobs_due_at(tick)
    }

    /// Returns one active process job by stable runtime ID.
    #[must_use]
    pub fn get_job(&self, id: ProductionJobId) -> Option<&ProductionJobRecord> {
        self.jobs.get(&id)
    }

    /// Iterates active jobs deterministically by stable runtime ID.
    pub fn jobs(&self) -> impl Iterator<Item = &ProductionJobRecord> {
        self.jobs.values()
    }

    /// Only jobs with retained output at this stockpile, in stable job-ID order.
    /// Includes suspended jobs because suspension does not release site obligations.
    pub(crate) fn retained_output_jobs(
        &self,
        stockpile: StockpileId,
    ) -> impl Iterator<Item = &ProductionJobRecord> {
        self.indexes
            .output_stockpile_occupants(stockpile)
            .into_iter()
            .flatten()
            .map(|id| {
                self.jobs.get(id).unwrap_or_else(|| {
                    panic!(
                        "runtime invariant broken: production output occupancy index references missing job {}",
                        id.value()
                    )
                })
            })
    }

    /// Returns the active production job that exclusively reserves one finite energy store.
    #[must_use]
    pub(crate) fn get_energy_occupant(&self, store: EnergyStoreId) -> Option<ProductionJobId> {
        self.indexes.energy_occupant(store)
    }

    /// Returns the active production job that exclusively occupies one equipment instance.
    #[must_use]
    pub(crate) fn get_equipment_occupant(
        &self,
        equipment: EquipmentId,
    ) -> Option<&ProductionJobRecord> {
        let job = self.indexes.equipment_occupant(equipment)?;
        Some(self.jobs.get(job).unwrap_or_else(|| {
            panic!(
                "runtime invariant broken: production equipment occupancy index references missing job {}",
                job.value()
            )
        }))
    }

    /// Returns the lowest-ID running production job with in-flight output reserved for a stockpile.
    /// Suspended jobs do not block support relocation because their active-time clock is stopped.
    #[must_use]
    pub(crate) fn get_running_output_stockpile_occupant(
        &self,
        stockpile: StockpileId,
    ) -> Option<&ProductionJobRecord> {
        let jobs = self.indexes.output_stockpile_occupants(stockpile)?;
        jobs.iter().find_map(|job| {
            let record = self.jobs.get(job).unwrap_or_else(|| {
                panic!(
                    "runtime invariant broken: production output occupancy index references missing job {}",
                    job.value()
                )
            });
            (!record.is_suspended()).then_some(record)
        })
    }
}
