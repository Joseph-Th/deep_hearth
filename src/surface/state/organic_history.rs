//! Shared surface custody audit for finite organic transfers.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::quantity::Mass;
use crate::core::time::SimulationTick;

use super::{SurfaceResourceId, SurfaceResourceRecord};

/// An observed transfer of real surface matter to a new output, with any
/// other owner-specific transformation validated separately by its caller.
pub(crate) struct OrganicTransfer {
    pub(crate) at: SimulationTick,
    pub(crate) observed_revision: u64,
    pub(crate) output: SurfaceResourceId,
    pub(crate) source_before: Mass,
    pub(crate) consumed: Mass,
}

#[derive(Default)]
pub(crate) struct OrganicTransferAudit {
    remaining: BTreeMap<SurfaceResourceId, Mass>,
    outputs: BTreeSet<SurfaceResourceId>,
    donors_this_front: BTreeSet<SurfaceResourceId>,
    previous_front: Option<(SimulationTick, u64)>,
    last_output: Option<SurfaceResourceId>,
}

impl OrganicTransferAudit {
    /// Two surface mutations settle a front: new output IDs and donor loss.
    /// Every donor is used at most once in that immutable observed batch.
    fn admit_front(&mut self, transfer: &OrganicTransfer) -> bool {
        let front = (transfer.at, transfer.observed_revision);
        if let Some((at, revision)) = self.previous_front {
            if at == transfer.at {
                return revision == transfer.observed_revision;
            }
            if at > transfer.at || revision.saturating_add(2) > transfer.observed_revision {
                return false;
            }
        }
        self.donors_this_front.clear();
        self.previous_front = Some(front);
        true
    }

    pub(crate) fn observe(
        &mut self,
        source: &SurfaceResourceRecord,
        transfer: OrganicTransfer,
        current: SimulationTick,
        current_revision: u64,
    ) -> bool {
        if transfer.at > current
            || transfer.at < source.created_at()
            || source.depleted_at().is_some_and(|at| at < transfer.at)
            || transfer.observed_revision == 0
            || transfer
                .observed_revision
                .checked_add(2)
                .is_none_or(|settled| settled > current_revision)
            || transfer.consumed.is_zero()
            || transfer.output <= source.id()
            || self.last_output.is_some_and(|last| last >= transfer.output)
            || !self.admit_front(&transfer)
            || !self.donors_this_front.insert(source.id())
            || !self.outputs.insert(transfer.output)
        {
            return false;
        }
        let prior = self
            .remaining
            .entry(source.id())
            .or_insert(source.initial_mass());
        let Some(after) = transfer.source_before.checked_sub(transfer.consumed) else {
            return false;
        };
        if transfer.source_before > *prior || after < source.remaining_mass() {
            return false;
        }
        *prior = after;
        self.last_output = Some(transfer.output);
        true
    }

    pub(crate) fn contains_output(&self, id: SurfaceResourceId) -> bool {
        self.outputs.contains(&id)
    }
}
