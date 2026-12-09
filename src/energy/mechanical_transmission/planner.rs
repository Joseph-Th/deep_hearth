//! Tick-local selection of physical line routes and endpoint stores.
//!
//! Materialized segments and stored energy are authoritative; this planner
//! arbitrates which non-overlapping transfers execute on the next tick.

use std::cmp::Ordering;

use super::*;

mod arbitration;
mod copper;
use arbitration::select_shaft_pairs;

#[derive(Clone, Copy)]
struct ShaftPair {
    run: usize,
    transfer: LineTransmissionReceipt,
}

struct ShaftRun {
    rollers: Vec<StructuralElementId>,
}

/// Discover usable material segments once before dispatching topology discovery.
/// Candidate evaluation is read-only and shared arbitration settles both media.
fn available_line_pairs(
    medium: LineMedium,
    registries: &Registries,
    state: &AppState,
    effective_structures: &StructureState,
    passive: &PassiveEnergyDissipationPlan,
    dismantled_this_tick: Option<StructuralElementId>,
) -> (Vec<ShaftRun>, Vec<ShaftPair>) {
    // The shaft must exist and be usable both before the tick and after
    // earlier structural settlement. A newly activated roller cannot spend
    // work until the following tick, while a cracked or failed existing roller
    // disconnects immediately rather than transmitting through debris.
    // Only authored drive couplings can be rollers, so query that profile
    // instead of filtering every post and panel in the settlement.
    let rollers = unique_roller_cells(
        effective_structures
            .elements_with_profile(medium.member().profile())
            .filter(|member| {
                is_usable_segment(member, medium, dismantled_this_tick)
                    && state
                        .structures()
                        .get_element(member.id())
                        .is_some_and(|before| {
                            is_usable_segment(before, medium, dismantled_this_tick)
                        })
            })
            .map(|member| (member.bounds().min(), member.id())),
    );
    if medium == LineMedium::Copper {
        return copper::available_copper_pairs(registries, state, passive, &rollers);
    }
    let mut runs = Vec::new();
    let mut pairs = Vec::new();
    for position in rollers.keys().copied() {
        for (dx, dz) in [(1_i64, 0_i64), (0, 1)] {
            let Some((path, low, high)) = discover_shaft_run(&rollers, position, dx, dz) else {
                continue;
            };
            let Ok(segments) = u32::try_from(path.len()) else {
                continue;
            };
            let run = runs.len();
            let previous_pairs = pairs.len();
            for left in state.logistics().energy_stores_at(low) {
                for right in state.logistics().energy_stores_at(high) {
                    if let Some(transfer) = medium.plan_pair(
                        registries,
                        state,
                        passive,
                        LineSpan {
                            first: path[0],
                            segments,
                        },
                        left,
                        right,
                    ) {
                        pairs.push(ShaftPair { run, transfer });
                    }
                }
            }
            if pairs.len() > previous_pairs {
                // Retain one physical path per run, regardless of the number
                // of stores competing for its two endpoint positions.
                runs.push(ShaftRun { rollers: path });
            }
        }
    }
    (runs, pairs)
}

/// Select useful whole-nanojoule delivery before minimizing source draw.
/// Equal physics use the original deterministic shaft coordinate order, then
/// stable endpoint identity, so equal candidates do not depend on hash order.
fn compare_pairs(a: &ShaftPair, b: &ShaftPair) -> Ordering {
    b.transfer
        .delivered()
        .cmp(&a.transfer.delivered())
        .then_with(|| a.transfer.drawn().cmp(&b.transfer.drawn()))
        .then_with(|| a.run.cmp(&b.run))
        .then_with(|| a.transfer.source().cmp(&b.transfer.source()))
        .then_with(|| a.transfer.destination().cmp(&b.transfer.destination()))
}

/// Every shaft roller and store is used at most once per physical tick.
/// Candidate ranking is globally aware of intersecting runs and co-located
/// endpoints; after selecting a transfer, rejected pairs may still compete
/// through other non-overlapping paths.
fn decide_medium_transmission(
    medium: LineMedium,
    registries: &Registries,
    state: &AppState,
    effective_structures: &StructureState,
    passive: &PassiveEnergyDissipationPlan,
    dismantled_this_tick: Option<StructuralElementId>,
) -> Vec<LineTransmissionReceipt> {
    // A shaft cannot borrow same-tick ingress. If no indexed mechanical
    // source retains pre-tick work after passive loss, skip the structural
    // scan entirely, including in worlds with many unrelated buildings.
    let has_work = state
        .energy()
        .nonempty_store_groups()
        .any(|(definition, stores)| {
            registries
                .energy()
                .get_store(definition)
                .is_some_and(|definition| {
                    definition.carrier() == medium.carrier()
                        && !definition.max_output_power().is_zero()
                })
                && stores.iter().any(|store| {
                    state
                        .energy()
                        .get_store(*store)
                        .expect("indexed energy store exists")
                        .stored()
                        > passive.dissipated_for_store(*store)
                })
        });
    if !has_work {
        return Vec::new();
    }
    let (runs, mut pairs) = available_line_pairs(
        medium,
        registries,
        state,
        effective_structures,
        passive,
        dismantled_this_tick,
    );
    pairs.sort_unstable_by(compare_pairs);
    let accepted = select_shaft_pairs(&pairs, &runs);
    accepted.into_iter().map(|pair| pair.transfer).collect()
}

/// The two carriers cannot share a store or a material segment. Their
/// disjoint arbitration results settle under one prebudgeted energy revision.
pub(crate) fn decide_line_transmission(
    registries: &Registries,
    state: &AppState,
    effective_structures: &StructureState,
    passive: &PassiveEnergyDissipationPlan,
    dismantled_this_tick: Option<StructuralElementId>,
) -> LineTransmissionPlan {
    let transfers = LineMedium::ALL
        .into_iter()
        .flat_map(|medium| {
            decide_medium_transmission(
                medium,
                registries,
                state,
                effective_structures,
                passive,
                dismantled_this_tick,
            )
        })
        .collect();
    LineTransmissionPlan { transfers }
}
