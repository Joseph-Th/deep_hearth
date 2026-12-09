//! Deterministic horizontal network routing for copper and geared shafts.
//!
//! Copper and geared junctions permit turns. Ordinary rollers have separate
//! straight-axis contacts. Routing visits contact states rather than all
//! simple paths; the shared arbiter grants exclusive physical segment use.

use std::collections::VecDeque;

use super::*;
use crate::energy::energy_store_occupancy;

struct Port {
    stores: Vec<EnergyStoreId>,
    can_supply: bool,
}

type Cells = BTreeMap<VoxelCoord, StructuralElementId>;
type Ports = BTreeMap<VoxelCoord, Port>;
type RouteParents = BTreeMap<Contact, Option<Contact>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Axis {
    X,
    Z,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Contact {
    cell: VoxelCoord,
    /// None denotes an authored junction with four horizontal contacts.
    axis: Option<Axis>,
}

/// The mechanical junction set is absent for copper, where every cell can
/// turn. When present, only those cells may join different shaft axes.
pub(super) struct RouteNetwork<'a> {
    medium: LineMedium,
    cells: &'a Cells,
    junctions: Option<&'a BTreeSet<VoxelCoord>>,
}

impl<'a> RouteNetwork<'a> {
    pub(super) fn copper(cells: &'a Cells) -> Self {
        Self {
            medium: LineMedium::Copper,
            cells,
            junctions: None,
        }
    }

    pub(super) fn geared(cells: &'a Cells, junctions: &'a BTreeSet<VoxelCoord>) -> Self {
        Self {
            medium: LineMedium::Timber,
            cells,
            junctions: Some(junctions),
        }
    }

    fn contact(&self, cell: VoxelCoord, axis: Axis) -> Option<Contact> {
        self.cells.contains_key(&cell).then(|| Contact {
            cell,
            axis: self
                .junctions
                .is_some_and(|junctions| !junctions.contains(&cell))
                .then_some(axis),
        })
    }

    /// For mechanical routes, only traverse contact components that reach an
    /// actual junction. A distant new gear cannot force a full per-port
    /// graph search of unrelated ordinary straight shafts.
    fn geared_contacts(&self) -> Option<BTreeSet<Contact>> {
        let junctions = self.junctions?;
        let mut seen = junctions
            .iter()
            .map(|&cell| Contact { cell, axis: None })
            .collect::<BTreeSet<_>>();
        let mut frontier: VecDeque<_> = seen.iter().copied().collect();
        while let Some(contact) = frontier.pop_front() {
            for (cell, axis) in neighbors(contact.cell, contact.axis) {
                if let Some(next) = self.contact(cell, axis)
                    && seen.insert(next)
                {
                    frontier.push_back(next);
                }
            }
        }
        Some(seen)
    }
}

/// Horizontal face contacts only. Plain rollers preserve their incoming axis.
fn neighbors(cell: VoxelCoord, axis: Option<Axis>) -> impl Iterator<Item = (VoxelCoord, Axis)> {
    [
        (Axis::X, 1, 0, false),
        (Axis::X, 1, 0, true),
        (Axis::Z, 0, 1, false),
        (Axis::Z, 0, 1, true),
    ]
    .into_iter()
    .filter(move |(step, ..)| axis.is_none_or(|axis| axis == *step))
    .filter_map(move |(step, dx, dz, forward)| {
        shaft_neighbor(cell, dx, dz, forward).map(|neighbor| (neighbor, step))
    })
}

fn contact_ports(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    network: &RouteNetwork<'_>,
    geared: Option<&BTreeSet<Contact>>,
) -> Ports {
    let exterior: BTreeSet<_> = network
        .cells
        .keys()
        .copied()
        .flat_map(|cell| neighbors(cell, None))
        .filter(|(cell, _)| !network.cells.contains_key(cell))
        .map(|(cell, _)| cell)
        .collect();
    exterior
        .into_iter()
        .filter(|&cell| {
            neighbors(cell, None).any(|(next, axis)| {
                network
                    .contact(next, axis)
                    .is_some_and(|contact| geared.is_none_or(|allowed| allowed.contains(&contact)))
            })
        })
        .filter_map(|cell| {
            let mut stores = Vec::new();
            let mut can_supply = false;
            for id in state.logistics().energy_stores_at(cell) {
                let store = state.energy().get_store(id)?;
                let definition = registries.energy().get_store(store.definition())?;
                if definition.carrier() != network.medium.carrier()
                    || energy_store_occupancy(state, id).is_some()
                {
                    continue;
                }
                can_supply |= !definition.max_output_power().is_zero()
                    && store.stored() > passive.dissipated_for_store(id);
                stores.push(id);
            }
            (!stores.is_empty()).then_some((cell, Port { stores, can_supply }))
        })
        .collect()
}

/// Never reuse a physical roller on two axes in one transfer, even if a
/// cycle could revisit its distinct contact state. Pure straight runs are
/// already considered separately by the mechanical planner.
fn reconstruct_route(
    network: &RouteNetwork<'_>,
    parents: &RouteParents,
    mut contact: Contact,
) -> Option<(Vec<StructuralElementId>, bool)> {
    let mut route = Vec::new();
    let mut visited = BTreeSet::new();
    let mut has_junction = false;
    loop {
        if !visited.insert(contact.cell) {
            return None;
        }
        route.push(network.cells[&contact.cell]);
        has_junction |= contact.axis.is_none();
        let Some(parent) = parents[&contact] else {
            break;
        };
        contact = parent;
    }
    route.reverse();
    Some((route, has_junction))
}

/// First valid visit to another port is the shortest discovered route.
/// Fixed neighbor order resolves ties. Mechanical turns require a real gear.
fn shortest_routes(
    source: VoxelCoord,
    network: &RouteNetwork<'_>,
    ports: &Ports,
    geared: Option<&BTreeSet<Contact>>,
) -> Vec<(VoxelCoord, Vec<StructuralElementId>)> {
    let mut parents = RouteParents::new();
    let mut frontier = VecDeque::new();
    for contact in neighbors(source, None)
        .filter_map(|(cell, axis)| network.contact(cell, axis))
        .filter(|contact| geared.is_none_or(|allowed| allowed.contains(contact)))
    {
        parents.insert(contact, None);
        frontier.push_back(contact);
    }
    let mut reached = BTreeSet::from([source]);
    let mut routes = Vec::new();
    while let Some(contact) = frontier.pop_front() {
        for (cell, axis) in neighbors(contact.cell, contact.axis) {
            if let Some(next) = network.contact(cell, axis) {
                if let Entry::Vacant(entry) = parents.entry(next) {
                    entry.insert(Some(contact));
                    frontier.push_back(next);
                }
            } else if let Some(port) = ports.get(&cell)
                && !reached.contains(&cell)
                && (!port.can_supply || source < cell)
                && let Some((route, has_junction)) = reconstruct_route(network, &parents, contact)
            {
                // The lower coordinate owns an unordered pair when both ports
                // can supply. Physics determines the actual charge direction.
                reached.insert(cell);
                if has_junction {
                    routes.push((cell, route));
                }
            }
        }
    }
    routes
}

fn route_transfers(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    medium: LineMedium,
    left: &Port,
    right: &Port,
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
            if let Some(transfer) = medium.plan_pair(registries, state, passive, span, a, b) {
                transfers.push(transfer);
            }
        }
    }
    transfers
}

/// One deterministic shortest route per unordered exterior port pair.
/// Each resulting path retains its material members for contention arbitration.
pub(super) fn available_network_pairs(
    registries: &Registries,
    state: &AppState,
    passive: &PassiveEnergyDissipationPlan,
    network: RouteNetwork<'_>,
) -> (Vec<ShaftRun>, Vec<ShaftPair>) {
    let geared = network.geared_contacts();
    let ports = contact_ports(registries, state, passive, &network, geared.as_ref());
    let mut runs = Vec::new();
    let mut pairs = Vec::new();
    if ports.len() < 2 {
        return (runs, pairs);
    }
    for (&source, port) in ports.iter().filter(|(_, port)| port.can_supply) {
        for (destination, path) in shortest_routes(source, &network, &ports, geared.as_ref()) {
            let transfers = route_transfers(
                registries,
                state,
                passive,
                network.medium,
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
