//! Bounded serial follow-up of an existing ore order, one parcel at a time.
use super::{
    ProductionHandoff, ProductionHandoffError, ProductionHandoffRequest, ProductionHandoffStatus,
    RecurringPhase, Stage, validate_assign_production_handoff,
};
use crate::core::state::AppState;
use crate::production::{
    LocalOrderError, ProductionJobId, ProductionJobRecord, SingleFeedOrder, set_order_charge_resume,
};
use crate::registry::Registries;

impl crate::production::ProductionState {
    pub fn recurring_ore_handoff(&self, order: ProductionJobId) -> Option<&ProductionHandoff> {
        self.production_handoffs()
            .find(|entry| entry.recurring_order() == Some(order))
    }
}

/// A candidate is already a validated one-shot route; the extra qualification
/// binds it to the actual active upstream order, not an arbitrary job ID.
pub fn recurring_ore_handoff_candidate(
    state: &AppState,
    request: ProductionHandoffRequest,
) -> Option<ProductionJobId> {
    state
        .production()
        .powered_ore_orders()
        .find(|order| {
            order.active_job() == Some(request.parent)
                && order.completed() + 1 < order.total()
                && order.equipment() != request.equipment
                && state
                    .production()
                    .recurring_ore_handoff(order.id())
                    .is_none()
        })
        .map(SingleFeedOrder::id)
}

pub fn assign_recurring_ore_handoff(
    registries: &Registries,
    state: &mut AppState,
    order: ProductionJobId,
    request: ProductionHandoffRequest,
) -> Result<(), ProductionHandoffError> {
    use ProductionHandoffError as E;
    if recurring_ore_handoff_candidate(state, request) != Some(order) {
        return Err(E::RecurringOrderRequired);
    }
    // Validate all intent before enabling automatic upstream admission.
    let mut entry = validate_assign_production_handoff(registries, state, request)?;
    set_order_charge_resume(state, order, true).map_err(E::Admission)?;
    entry.stage = Stage::Recurring {
        order,
        phase: RecurringPhase::Armed,
    };
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let index = entries.partition_point(|other| other.request.parent < request.parent);
    entries.insert(index, entry);
    Ok(())
}

pub(in crate::production) fn check_upstream_gate(
    state: &AppState,
    order: ProductionJobId,
) -> Result<(), LocalOrderError> {
    if state
        .production()
        .recurring_ore_handoff(order)
        .is_some_and(|entry| !matches!(entry.status(), ProductionHandoffStatus::Complete(_)))
    {
        return Err(LocalOrderError::DownstreamHandoffPending);
    }
    Ok(())
}

/// Check the real next job before its canonical commit, so a change in
/// output mass/profile/route cannot silently rebind a pipeline.
pub(in crate::production) fn check_rearm(
    state: &AppState,
    order: ProductionJobId,
    job: &ProductionJobRecord,
) -> Result<(), LocalOrderError> {
    let Some(entry) = state.production().recurring_ore_handoff(order) else {
        return Ok(());
    };
    if !job
        .get_output_stream(entry.request.stream)
        .is_some_and(|stream| {
            stream.destination() == entry.source
                && stream.outputs() == std::slice::from_ref(&entry.output)
        })
    {
        return Err(LocalOrderError::HandoffOutputChanged);
    }
    Ok(())
}

/// A successful upstream commit reuses one retained link slot. The ID of
/// the link's physical parent changes, while the order ID remains stable.
pub(in crate::production) fn rearm(
    state: &mut AppState,
    order: ProductionJobId,
    parent: ProductionJobId,
) {
    let entries = &mut state.production_state_mut().local_orders.handoffs;
    let Some(index) = entries
        .iter()
        .position(|entry| entry.recurring_order() == Some(order))
    else {
        return;
    };
    let mut entry = entries.remove(index);
    entry.request.parent = parent;
    entry.settle_phase(RecurringPhase::Armed);
    let index = entries.partition_point(|other| other.request.parent < parent);
    entries.insert(index, entry);
}

pub(in crate::production) fn detach(state: &mut AppState, order: ProductionJobId) {
    if let Some(entry) = state
        .production_state_mut()
        .local_orders
        .handoffs
        .iter_mut()
        .find(|entry| entry.recurring_order() == Some(order))
    {
        entry.detach_order();
    }
}

pub(super) fn valid_link(
    registries: &Registries,
    state: &AppState,
    entry: &ProductionHandoff,
    order_id: ProductionJobId,
) -> bool {
    let Ok(order) = state.production().powered_ore_order(Some(order_id)) else {
        return false;
    };
    let r = entry.request;
    use crate::ore_processing::{
        ConstituentSeparationProcessDefinition, ScreeningProcessDefinition,
    };
    let ore = registries.ore_processing();
    let destination = if r.stream == crate::production::ProcessOutputStreamId::PRIMARY {
        order.primary
    } else if (ore.get_constituent_separation(order.process()).is_some()
        && r.stream == ConstituentSeparationProcessDefinition::RESIDUE_STREAM)
        || (ore.get_screening(order.process()).is_some()
            && r.stream == ScreeningProcessDefinition::OVERSIZE_STREAM)
    {
        order.secondary.unwrap_or(order.primary)
    } else {
        return false;
    };
    let active_matches = if entry.status() == ProductionHandoffStatus::Armed {
        order.active_job() == Some(r.parent)
    } else {
        order.active_job().is_none()
            && order.completed() > 0
            && ((order.completed() == 1) == (order.id() == r.parent))
    };
    !order.is_finished()
        && order.total() > 1
        && order.id() <= r.parent
        && order.equipment() != r.equipment
        && entry.source == destination
        && entry.output.mass() <= order.batch_mass()
        && active_matches
}
