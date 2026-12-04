//! Seed-derived tree identity, transplant provenance, and exact biomass receipts.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::time::SimulationTick;
use crate::spatial::VoxelCoord;

use super::super::trees::{FelledTreeRecord, SiteGrowth, TreeIdentity, seeded_tree_identity};
use super::super::woodland_population::{
    death_is_due, is_recruitment_front, reproductive_parent, valid_birth_site,
};
use super::super::{BlockStateId, ChunkCoord, TreeRecord, WorldRegistry, WorldState};
use super::WorldValidationError;
use super::growth_history::GrowthHistory;
use super::soil_history::SoilHistory;

type TransplantPaths = BTreeMap<TreeIdentity, Vec<(TreeRecord, SimulationTick)>>;

fn original_tree(state: &WorldState, identity: TreeIdentity) -> Option<TreeRecord> {
    let profile = state.generation_profile()?;
    if identity.born == SimulationTick::ZERO {
        seeded_tree_identity(profile, ChunkCoord::containing(identity.origin))
            .filter(|tree| tree.root() == identity.origin)
    } else {
        state
            .birth_at(identity)
            .map(|birth| birth.initial_tree(profile.seed()))
    }
}

fn last_transplant(
    paths: &TransplantPaths,
    origin: TreeIdentity,
) -> Option<(TreeRecord, SimulationTick)> {
    paths
        .get(&origin)
        .and_then(|history| history.last())
        .copied()
}

/// Recover the tree's residence before direct actions on a slow tick.
/// Growth pulses at that tick have already settled when crown light is sampled.
fn tree_at_front(
    state: &WorldState,
    paths: &TransplantPaths,
    growth: &GrowthHistory<'_>,
    soil: &SoilHistory<'_>,
    identity: TreeIdentity,
    at: SimulationTick,
) -> Result<Option<TreeRecord>, WorldValidationError> {
    let initial = original_tree(state, identity);
    let resident = paths
        .get(&identity)
        .and_then(|history| {
            let end = history.partition_point(|(_, time)| *time < at);
            end.checked_sub(1).map(|index| history[index].0)
        })
        .or(initial);
    resident
        .map(|tree| growth.replay(tree, soil, at))
        .transpose()
}

/// Crown witnesses must refer to real historical trees with the sampled
/// residence, species and biomass-derived radius. Roof geometry is recorded
/// as a historical observation rather than inferred from present structures.
fn validate_light_witnesses(
    state: &WorldState,
    soil: &SoilHistory<'_>,
    growth: &GrowthHistory<'_>,
    paths: &TransplantPaths,
    occupied: &BTreeSet<TreeIdentity>,
) -> Result<(), WorldValidationError> {
    let felled = state
        .felled_trees()
        .map(|record| (record.identity(), record))
        .collect::<BTreeMap<_, _>>();
    for receipt in state.woodland_light() {
        for witness in &receipt.neighbors {
            if !occupied.contains(&witness.identity)
                || felled.get(&witness.identity).is_some_and(|record| {
                    record.felled_at() < receipt.at
                        || (record.felled_at() == receipt.at && record.natural_death().is_some())
                })
                || !tree_at_front(state, paths, growth, soil, witness.identity, receipt.at)?
                    .is_some_and(|tree| witness.matches(tree, receipt.at))
            {
                return Err(receipt.error());
            }
        }
    }
    Ok(())
}

/// Each recorded birth has a living adult parent at that point in its
/// residence history, and cannot impersonate a seeded or earlier origin.
fn validate_births(
    registry: &WorldRegistry,
    state: &WorldState,
    soil: &SoilHistory<'_>,
    growth: &GrowthHistory<'_>,
    paths: &TransplantPaths,
    occupied: &BTreeSet<TreeIdentity>,
) -> Result<(), WorldValidationError> {
    let felled = state
        .felled_trees()
        .map(|record| (record.identity(), record))
        .collect::<BTreeMap<_, _>>();
    let mut parents = BTreeSet::new();
    for birth in state.woodland_births() {
        let error = birth.error();
        let profile = state.generation_profile().ok_or_else(|| error.clone())?;
        if !is_recruitment_front(birth.at)
            || !valid_birth_site(profile, *birth)
            || !occupied.contains(&birth.identity())
            || !occupied.contains(&birth.parent_identity())
            || !parents.insert((birth.at, birth.parent_identity()))
            || state
                .get_chunk(ChunkCoord::containing(birth.origin))
                .is_none()
            || felled.get(&birth.parent_identity()).is_some_and(|record| {
                record.felled_at() < birth.at
                    || (record.felled_at() == birth.at && record.natural_death().is_some())
            })
        {
            return Err(error);
        }
        let before = SimulationTick::new(birth.at.value() - 1);
        let floor = VoxelCoord::new(
            birth.origin.x(),
            birth
                .origin
                .y()
                .checked_sub(1)
                .ok_or_else(|| error.clone())?,
            birth.origin.z(),
        );
        if soil.historical_resistance(registry, state, floor, before) != Some(1) {
            return Err(error);
        }
        let parent = tree_at_front(
            state,
            paths,
            growth,
            soil,
            birth.parent_identity(),
            birth.at,
        )?
        .ok_or_else(|| error.clone())?;
        if parent.root() != birth.parent_root
            || parent.species() != birth.species
            || !reproductive_parent(parent, birth.at, soil.fraction_at(parent.root(), before))
        {
            return Err(error);
        }
    }
    Ok(())
}

/// Natural death follows the hydric observation and precedes the light sample.
fn validate_natural_death(
    record: FelledTreeRecord,
    current: TreeRecord,
    settled: TreeRecord,
    last_at: SimulationTick,
    growth: &GrowthHistory<'_>,
    soil: &SoilHistory<'_>,
) -> Result<(), WorldValidationError> {
    let Some(death) = record.natural_death() else {
        return Ok(());
    };
    let at = record.felled_at();
    let error = WorldValidationError::InvalidNaturalTreeDeath {
        root: record.root(),
    };
    if last_at >= at || settled.last_light_at() == at || death.wood != settled.wood_at(at) {
        return Err(error);
    }
    let evidence = if death.cause == super::super::woodland_population::MortalityCause::Drought {
        settled
    } else {
        let before = SimulationTick::new(at.value().checked_sub(1).ok_or_else(|| error.clone())?);
        growth.replay(current, soil, before)?
    };
    if !death_is_due(evidence, at, death.cause) {
        return Err(error);
    }
    Ok(())
}

pub(super) fn validate_loaded_woodland(
    registry: &WorldRegistry,
    state: &WorldState,
) -> Result<(), WorldValidationError> {
    let soil = SoilHistory::validate(registry, state)?;
    let growth = GrowthHistory::validate(registry, state, &soil)?;
    let transplant_paths = validate_transplant_paths(state, &soil, &growth)?;
    let mut occupied_seed_origins = BTreeSet::new();
    for tree in state.trees() {
        let root = tree.root();
        let origin = tree.identity();
        let expected = last_transplant(&transplant_paths, origin)
            .map(|(tree, _)| tree)
            .or_else(|| original_tree(state, origin))
            .map(|tree| growth.replay(tree, &soil, SimulationTick::new(u64::MAX)))
            .transpose()?;
        let valid = expected == Some(*tree)
            && tree.root_soil_ppm() == soil.actual_fraction(registry, state, root)
            && state
                .get_chunk(ChunkCoord::containing(origin.origin))
                .is_some()
            && occupied_seed_origins.insert(origin)
            && tree.initial_wood().milligrams() > 0
            && tree.initial_wood().milligrams() <= 1_600_000_000
            && state.has_rootable_soil_floor(root)
            && state.block_at(root) == Some(BlockStateId::AIR)
            && root.y().checked_add(1).is_some_and(|head| {
                state.block_at(crate::spatial::VoxelCoord::new(root.x(), head, root.z()))
                    == Some(BlockStateId::AIR)
            });
        if !valid {
            return Err(WorldValidationError::InvalidStandingTree { root });
        }
    }
    // The cumulative biomass-input ledger is a cache of exactly reproducible felled-tree
    // records. Decode cannot forge atmospheric mass by tweaking an unaudited total.
    let mut previous_felled = None;
    let mut verified_input = 0u128;
    for record in state.felled_trees() {
        let root = record.root();
        let origin = record.identity();
        let Some(original) = original_tree(state, origin) else {
            return Err(WorldValidationError::InvalidFelledTree { root });
        };
        let (current, last_at) = last_transplant(&transplant_paths, origin)
            .unwrap_or((original, original.sprouted_at()));
        if original.identity() != origin
            || current.root() != root
            || last_at > record.felled_at()
            || growth.last_at(origin) > record.felled_at()
            || !occupied_seed_origins.insert(origin)
            || state.get_chunk(ChunkCoord::containing(root)).is_none()
            || previous_felled.is_some_and(|previous| previous >= origin)
        {
            return Err(WorldValidationError::InvalidFelledTree { root });
        }
        let settled = growth.replay(current, &soil, record.felled_at())?;
        validate_natural_death(*record, current, settled, last_at, &growth, &soil)?;
        let grown = settled
            .accumulated_growth_input(record.felled_at())
            .ok_or(WorldValidationError::InvalidFelledTree { root })?;
        verified_input = verified_input
            .checked_add(u128::from(grown))
            .ok_or(WorldValidationError::InvalidPhotosyntheticAccounting)?;
        previous_felled = Some(origin);
    }
    for origin in transplant_paths.keys() {
        if !occupied_seed_origins.contains(origin) {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        }
    }
    for origin in growth.origins() {
        if !occupied_seed_origins.contains(origin) {
            return Err(growth.orphan_error(*origin));
        }
    }
    if verified_input != state.committed_assimilated_wood_milligrams() {
        return Err(WorldValidationError::InvalidPhotosyntheticAccounting);
    }
    validate_births(
        registry,
        state,
        &soil,
        &growth,
        &transplant_paths,
        &occupied_seed_origins,
    )?;
    validate_light_witnesses(
        state,
        &soil,
        &growth,
        &transplant_paths,
        &occupied_seed_origins,
    )?;
    validate_tree_site_history(state)
}

/// Replay immutable transplants from each seed-derived root. Current coordinates alone
/// cannot authorize a decoded move or felling receipt.
fn validate_transplant_paths(
    state: &WorldState,
    soil: &SoilHistory<'_>,
    growth: &GrowthHistory<'_>,
) -> Result<TransplantPaths, WorldValidationError> {
    let mut paths = TransplantPaths::new();
    let mut previous_tick = None;
    for record in state.transplants() {
        let origin = record.identity();
        let from = record.from();
        let to = record.to();
        let at = record.transplanted_at();
        let Some(profile) = state.generation_profile() else {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        };
        let Some(current) = last_transplant(&paths, origin)
            .map(|(tree, _)| tree)
            .or_else(|| original_tree(state, origin))
        else {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        };
        let current = growth.replay(current, soil, at)?;
        let valid = current.identity() == origin
            && at >= current.sprouted_at()
            && current.root() == from
            && current.wood_at(at).milligrams() < 10_000_000
            && previous_tick.is_none_or(|previous| previous <= at)
            && from.y() == to.y()
            && from
                .x()
                .abs_diff(to.x())
                .checked_add(from.z().abs_diff(to.z()))
                == Some(2)
            && state
                .get_chunk(ChunkCoord::containing(origin.origin))
                .is_some()
            && state.get_chunk(ChunkCoord::containing(from)).is_some()
            && state.get_chunk(ChunkCoord::containing(to)).is_some();
        if !valid {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        }
        paths.entry(origin).or_default().push((
            current.transplanted_to(
                to,
                SiteGrowth::at_root(profile.seed(), to),
                soil.fraction_at(to, at),
                at,
            ),
            at,
        ));
        previous_tick = Some(at);
    }
    Ok(paths)
}

/// Every recorded tree initially occupied its unique seeded root. Reconstruct all
/// intermediate stays, not just the last site on a felling receipt: a forged
/// transplant path can be individually valid while passing through another
/// tree that did not leave until a later tick.
#[derive(Clone, Copy)]
struct SiteVisit {
    origin: TreeIdentity,
    arrived: SimulationTick,
    departed: Option<SimulationTick>,
    felled_here: bool,
}

fn validate_tree_site_history(state: &WorldState) -> Result<(), WorldValidationError> {
    // Seed-derived trees have distinct natural roots. Only relocation can put
    // different biological identities at the same site, and all unmoved
    // felling identities have already been checked against their seed roots.
    if state.transplants().next().is_none() && state.woodland_births().next().is_none() {
        return Ok(());
    }
    let mut current_sites = BTreeMap::<TreeIdentity, (VoxelCoord, SimulationTick)>::new();
    for tree in state.trees() {
        current_sites.insert(tree.identity(), (tree.origin_root(), tree.sprouted_at()));
    }
    for felled in state.felled_trees() {
        current_sites.insert(
            felled.identity(),
            (felled.origin_root(), felled.identity().born),
        );
    }

    let mut visits = BTreeMap::<VoxelCoord, Vec<SiteVisit>>::new();
    let mut moved_origins = BTreeSet::new();
    for transplant in state.transplants() {
        let origin = transplant.identity();
        moved_origins.insert(origin);
        let Some((site, arrived)) = current_sites.get_mut(&origin) else {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        };
        if *site != transplant.from() || *arrived > transplant.transplanted_at() {
            return Err(WorldValidationError::InvalidTreeTransplant {
                origin: origin.origin,
            });
        }
        visits.entry(*site).or_default().push(SiteVisit {
            origin,
            arrived: *arrived,
            departed: Some(transplant.transplanted_at()),
            felled_here: false,
        });
        *site = transplant.to();
        *arrived = transplant.transplanted_at();
    }

    for tree in state.trees() {
        let origin = tree.identity();
        let (site, arrived) = current_sites[&origin];
        visits.entry(site).or_default().push(SiteVisit {
            origin,
            arrived,
            departed: None,
            felled_here: false,
        });
    }
    for felled in state.felled_trees() {
        let origin = felled.identity();
        let (site, arrived) = current_sites[&origin];
        visits.entry(site).or_default().push(SiteVisit {
            origin,
            arrived,
            departed: Some(felled.felled_at()),
            felled_here: true,
        });
    }

    for (site, intervals) in &mut visits {
        validate_site_visits(*site, intervals, &moved_origins)?;
    }
    Ok(())
}

/// Compare one planting site's full history. Immediate handoffs may share
/// a slow timestamp, but intervals of persistent residence cannot overlap.
fn validate_site_visits(
    site: VoxelCoord,
    intervals: &mut [SiteVisit],
    moved_origins: &BTreeSet<TreeIdentity>,
) -> Result<(), WorldValidationError> {
    // A natural tree that never moved continuously occupied its seeded
    // root from world origin. A second tree cannot even briefly pass through
    // it before the natural tree leaves or is felled.
    if let Some(natural) = intervals.iter().find(|visit| {
        visit.origin == TreeIdentity::new(site, SimulationTick::ZERO)
            && visit.arrived == SimulationTick::ZERO
            && !moved_origins.contains(&visit.origin)
    }) && let Some(other) = intervals.iter().find(|visit| {
        visit.origin != natural.origin
            && natural
                .departed
                .is_none_or(|departure| visit.arrived < departure)
    }) {
        return Err(if natural.felled_here {
            WorldValidationError::InvalidFelledTree { root: site }
        } else {
            WorldValidationError::InvalidTreeTransplant {
                origin: other.origin.origin,
            }
        });
    }

    // Completed same-tick visits sort before open-ended occupation. This
    // permits legitimate sequential felling and replanting at one tick.
    intervals.sort_unstable_by_key(|visit| {
        (
            visit.arrived,
            visit.departed.is_none(),
            visit.departed,
            visit.origin,
        )
    });
    for pair in intervals.windows(2) {
        if pair[0]
            .departed
            .is_none_or(|departed| departed > pair[1].arrived)
        {
            return Err(if pair[0].felled_here || pair[1].felled_here {
                WorldValidationError::InvalidFelledTree { root: site }
            } else {
                WorldValidationError::InvalidTreeTransplant {
                    origin: pair[1].origin.origin,
                }
            });
        }
    }
    Ok(())
}
