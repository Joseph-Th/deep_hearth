//! Grounded copper networks: deterministic shortest routes between real ports.
//!
//! A conductive cell may turn or branch, unlike a timber roller. No voltage
//! or current solver is implied: the shared finite-transfer arbiter assigns
//! exclusive cell and store use on each slow tick.

use std::collections::VecDeque;

use super::*;
use crate::energy::energy_store_occupancy;

struct CopperPort {
    stores: Vec<EnergyStoreId>,
    can_supply: bool,
}

type CopperCells = BTreeMap<VoxelCoord, StructuralElementId>;
type CopperPorts = BTreeMap<VoxelCoord, CopperPort>;
type RouteParents = BTreeMap<VoxelCoord, Option<VoxelCoord>>;

/// Only horizontal face contacts join the grounded conductor cells.
fn neighbors(cell: VoxelCoord) -> impl Iterator<Item = VoxelCoord> {
    [(1, 0, false), (1, 0, true), (0, 1, false), (0, 1, true)]
        .into_iter()
        .filter_map(move |(dx, dz, forward)| shaft_neighbor(cell, dx, dz, forward))
}

fn contact_ports(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    cells: &CopperCells,
) -> CopperPorts {
    let exterior: BTreeSet<_> = cells
        .keys()
        .copied()
        .flat_map(neighbors)
        .filter(|cell| !cells.contains_key(cell))
        .collect();
    exterior
        .into_iter()
        .filter_map(|cell| {
            let mut stores = Vec::new();
            let mut can_supply = false;
            for id in state.logistics().energy_stores_at(cell) {
                let store = state.energy().get_store(id)?;
                let definition = registries.energy().get_store(store.definition())?;
                if definition.carrier() != EnergyCarrier::Electrical
                    || energy_store_occupancy(state, id).is_some()
                {
                    continue;
                }
                can_supply |= !definition.max_output_power().is_zero()
                    && store.stored() > passive.dissipated_for_store(id);
                stores.push(id);
            }
            (!stores.is_empty()).then_some((cell, CopperPort { stores, can_supply }))
        })
        .collect()
}

fn reconstruct_route(
    cells: &CopperCells,
    parents: &RouteParents,
    mut cell: VoxelCoord,
) -> Vec<StructuralElementId> {
    let mut route = vec![cells[&cell]];
    while let Some(parent) = parents[&cell] {
        cell = parent;
        route.push(cells[&cell]);
    }
    route.reverse();
    route
}

/// Explore a charged exterior port's component once, not all simple paths.
/// The first visit to another port is a shortest physical route. Fixed
/// neighbor order resolves equal-length paths; cycles cannot revisit a cell.
fn shortest_routes(
    source: VoxelCoord,
    cells: &CopperCells,
    ports: &CopperPorts,
) -> Vec<(VoxelCoord, Vec<StructuralElementId>)> {
    let mut parents = RouteParents::new();
    let mut frontier = VecDeque::new();
    for cell in neighbors(source).filter(|cell| cells.contains_key(cell)) {
        parents.insert(cell, None);
        frontier.push_back(cell);
    }
    let mut reached = BTreeSet::from([source]);
    let mut routes = Vec::new();
    while let Some(cell) = frontier.pop_front() {
        for neighbor in neighbors(cell) {
            if cells.contains_key(&neighbor) {
                if let Entry::Vacant(entry) = parents.entry(neighbor) {
                    entry.insert(Some(cell));
                    frontier.push_back(neighbor);
                }
            } else if let Some(port) = ports.get(&neighbor)
                && reached.insert(neighbor)
                && (!port.can_supply || source < neighbor)
            {
                // When both ports can supply, the lower coordinate owns the
                // unordered pair. Physics decides the actual charge direction.
                routes.push((neighbor, reconstruct_route(cells, &parents, cell)));
            }
        }
    }
    routes
}

fn route_transfers(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    left: &CopperPort,
    right: &CopperPort,
    path: &[StructuralElementId],
) -> Vec<LineTransmissionReceipt> {
    let Ok(segments) = u32::try_from(path.len()) else {
        return Vec::new();
    };
    let span = LineSpan {
        first: path[0],
        segments,
    };
    let mut transfers = Vec::new();
    for &a in &left.stores {
        for &b in &right.stores {
            if let Some(transfer) =
                LineMedium::Copper.plan_pair(registries, state, passive, span, a, b)
            {
                transfers.push(transfer);
            }
        }
    }
    transfers
}

/// Each pair of exterior port cells contributes at most one shortest route.
/// Existing arbitration then selects non-overlapping useful transfers across
/// branches and disconnected components. A losing route can compete again
/// on the next tick as charge and reservations change.
pub(super) fn available_copper_pairs(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    cells: &CopperCells,
) -> (Vec<ShaftRun>, Vec<ShaftPair>) {
    let ports = contact_ports(registries, state, passive, cells);
    let mut runs = Vec::new();
    let mut pairs = Vec::new();
    if ports.len() < 2 {
        return (runs, pairs);
    }
    for (&source, port) in ports.iter().filter(|(_, port)| port.can_supply) {
        for (destination, path) in shortest_routes(source, cells, &ports) {
            let transfers = route_transfers(
                registries,
                state,
                passive,
                port,
                &ports[&destination],
                &path,
            );
            if !transfers.is_empty() {
                let run = runs.len();
                runs.push(ShaftRun { rollers: path });
                pairs.extend(
                    transfers
                        .into_iter()
                        .map(|transfer| ShaftPair { run, transfer }),
                );
            }
        }
    }
    (runs, pairs)
}
