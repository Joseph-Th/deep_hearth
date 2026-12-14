//! Bounded serial follow-up of an existing production order, one parcel at a time.
use super::{
    ProductionHandoff, ProductionHandoffError, ProductionHandoffRequest, ProductionHandoffStatus,
    RecurringPhase, Stage, validate_assign_production_handoff,
};
use crate::core::state::AppState;
use crate::production::local_order::OrderRecord;
use crate::production::{
    LocalOrderError, ProductionJobId, ProductionJobRecord, ProductionState, ReactionOrder,
    SingleFeedOrder, set_order_charge_resume,
};
use crate::registry::Registries;

impl crate::production::ProductionState {
    pub fn recurring_handoff(&self, order: ProductionJobId) -> Option<&ProductionHandoff> {
        self.production_handoffs()
            .find(|entry| entry.recurring_order() == Some(order))
    }
}

#[derive(Clone, Copy)]
enum Upstream<'a> {
    Ore(&'a SingleFeedOrder),
    Thermal(&'a SingleFeedOrder),
    Reaction(&'a ReactionOrder),
}

impl<'a> Upstream<'a> {
    fn record(self) -> &'a dyn OrderRecord {
        match self {
            Self::Ore(order) | Self::Thermal(order) => order,
            Self::Reaction(order) => order,
        }
    }

    fn output_matches(self, registries: &Registries, entry: &ProductionHandoff) -> bool {
        use crate::production::ProcessOutputStreamId as Stream;
        let r = entry.request;
        let [_, primary, secondary] = self.record().stationary_piles();
        match self {
            Self::Ore(order) => {
                use crate::ore_processing::{
                    ConstituentSeparationProcessDefinition as Separation,
                    ScreeningProcessDefinition as Screening,
                };
                let ore = registries.ore_processing();
                let destination = if r.stream == Stream::PRIMARY {
                    primary
                } else if (ore.get_constituent_separation(order.process()).is_some()
                    && r.stream == Separation::RESIDUE_STREAM)
                    || (ore.get_screening(order.process()).is_some()
                        && r.stream == Screening::OVERSIZE_STREAM)
                {
                    secondary
                } else {
                    return false;
                };
                entry.source == destination && entry.output.mass() <= order.batch_mass()
            }
            Self::Thermal(order) => {
                r.stream == Stream::PRIMARY
                    && entry.source == primary
                    && entry.output.mass() == order.batch_mass()
            }
            Self::Reaction(order) => {
                let Some(definition) = registries
                    .ore_processing()
                    .get_chemical_reaction(order.process())
                else {
                    return false;
                };
                let charge = definition.charge();
                let (destination, commodity, mass) = if r.stream == Stream::PRIMARY {
                    (primary, charge.primary, charge.primary_mass)
                } else if r.stream == Stream::RESIDUE {
                    (secondary, charge.residue, charge.residue_mass)
                } else {
                    return false;
                };
                entry.source == destination
                    && entry.output
                        == crate::material::MaterialLotSpec::new(
                            commodity,
                            mass,
                            definition.operating_temperature(),
                        )
            }
        }
    }
}

fn upstreams(state: &ProductionState) -> impl Iterator<Item = Upstream<'_>> {
    state
        .powered_ore_orders()
        .map(Upstream::Ore)
        .chain(state.thermal_orders().map(Upstream::Thermal))
        .chain(state.reaction_orders().map(Upstream::Reaction))
}

fn upstream(state: &ProductionState, id: ProductionJobId) -> Option<Upstream<'_>> {
    upstreams(state).find(|order| order.record().progress().id == id)
}

pub(super) fn upstream_finished(state: &ProductionState, id: ProductionJobId) -> bool {
    upstream(state, id).is_some_and(|order| order.record().progress().is_finished())
}

pub(in crate::production) fn resume_upstream(
    registries: &Registries,
    state: &mut AppState,
    id: Option<ProductionJobId>,
) -> Result<ProductionJobId, LocalOrderError> {
    match upstream(state.production(), id.ok_or(LocalOrderError::NoOrder)?) {
        Some(Upstream::Ore(_)) => {
            crate::production::powered_ore_order::resume_powered_ore_order_automatic(
                registries, state, id,
            )
        }
        Some(Upstream::Thermal(_)) => {
            crate::production::thermal_order::resume_thermal_order_automatic(registries, state, id)
        }
        Some(Upstream::Reaction(_)) => {
            crate::production::reaction_order::resume_reaction_order_automatic(
                registries, state, id,
            )
        }
        None => Err(LocalOrderError::NoOrder),
    }
}

/// A candidate is already a validated one-shot route; the extra qualification
/// binds it to the actual active upstream order, not an arbitrary job ID.
pub fn recurring_handoff_candidate(
    state: &AppState,
    request: ProductionHandoffRequest,
) -> Option<ProductionJobId> {
    upstreams(state.production())
        .map(Upstream::record)
        .find(|order| {
            let progress = order.progress();
            progress.active == Some(request.parent)
                && progress.completed + 1 < progress.total
                && state.production().recurring_handoff(progress.id).is_none()
        })
        .map(|order| order.progress().id)
}

pub fn assign_recurring_handoff(
    registries: &Registries,
    state: &mut AppState,
    order: ProductionJobId,
    request: ProductionHandoffRequest,
) -> Result<(), ProductionHandoffError> {
    use ProductionHandoffError as E;
    if recurring_handoff_candidate(state, request) != Some(order) {
        return Err(E::RecurringOrderRequired);
    }
    // Validate all intent before enabling automatic upstream admission.
    let mut entry = validate_assign_production_handoff(registries, state, request)?;
    if !upstream(state.production(), order)
        .is_some_and(|upstream| upstream.output_matches(registries, &entry))
    {
        return Err(E::UnsupportedStream);
    }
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
        .recurring_handoff(order)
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
    let Some(entry) = state.production().recurring_handoff(order) else {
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
    let Some(upstream) = upstream(state.production(), order_id) else {
        return false;
    };
    let order = upstream.record();
    let progress = order.progress();
    let r = entry.request;
    let active_matches = if entry.status() == ProductionHandoffStatus::Armed {
        progress.active == Some(r.parent)
    } else {
        progress.active.is_none()
            && progress.completed > 0
            && ((progress.completed == 1) == (progress.id == r.parent))
    };
    (!progress.is_finished()
        || !matches!(
            entry.status(),
            ProductionHandoffStatus::Armed | ProductionHandoffStatus::Complete(_)
        ))
        && progress.total > 1
        && progress.id <= r.parent
        && upstream.output_matches(registries, entry)
        && active_matches
}
