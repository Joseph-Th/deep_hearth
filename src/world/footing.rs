//! Local stationary custody claims on a removable fixed collision surface.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::state::AppState;
use crate::equipment::EquipmentId;
use crate::inventory::StockpileId;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::{StructuralElementId, StructuralElementRecord};
use crate::surface::SurfaceResourceId;

/// The ground voxel of an unenclosed, unmounted, stationary stockpile.
/// Carried custody and explicit supports have their own physical owners.
pub(crate) fn loose_stockpile_position(
    state: &AppState,
    stockpile: StockpileId,
) -> Option<VoxelCoord> {
    let pile = state.inventory().get_stockpile(stockpile)?;
    if pile.enclosure().is_some() || pile.supported_by().is_some() {
        return None;
    }
    state.logistics().stationary_stockpile_position(stockpile)
}

/// An empty marker can exist inside rock, but a new inbound reservation
/// makes its location physical.
pub(crate) fn solid_stockpile_position(
    state: &AppState,
    stockpile: StockpileId,
) -> Option<VoxelCoord> {
    let position = state.logistics().stationary_stockpile_position(stockpile)?;
    (state
        .world()
        .block_at(position)
        .is_some_and(|block| block != super::BlockStateId::AIR)
        || state.world().tree_trunk_at(position).is_some())
    .then_some(position)
}

/// Abstract locations have no terrain authority. In generated space, fixed
/// custody needs an exact, persistent floor rather than an actor's footprint.
pub(crate) fn generated_position_lacks_fixed_footing(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
) -> bool {
    if !state.world().has_generated_terrain_at(position) {
        return false;
    }
    !(super::WORLD_MIN_Y..super::WORLD_MAX_Y_EXCLUSIVE).contains(&position.y())
        || !position.y().checked_sub(1).is_some_and(|y| {
            let floor = VoxelCoord::new(position.x(), y, position.z());
            (super::WORLD_MIN_Y..super::WORLD_MAX_Y_EXCLUSIVE).contains(&floor.y())
                && !fixed_floor_reserved_for_removal(state, floor)
                && (state
                    .world()
                    .full_cell_collision_at(registries.world(), floor)
                    == Some(true)
                    || state.structures().blocks_full_cell(floor))
        })
}

pub(crate) fn unsupported_loose_stockpile_position(
    registries: &Registries,
    state: &AppState,
    stockpile: StockpileId,
) -> Option<VoxelCoord> {
    let position = loose_stockpile_position(state, stockpile)?;
    generated_position_lacks_fixed_footing(registries, state, position).then_some(position)
}

/// A stationary stockpile cannot receive physical matter at an invalid world site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StockpileLandingError {
    SolidTerrain {
        stockpile: StockpileId,
        position: VoxelCoord,
    },
    RequiresFixedFloor {
        stockpile: StockpileId,
        position: VoxelCoord,
    },
}

impl Display for StockpileLandingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let (stockpile, position, reason) = match *self {
            Self::SolidTerrain {
                stockpile,
                position,
            } => (stockpile, position, "occupies solid terrain"),
            Self::RequiresFixedFloor {
                stockpile,
                position,
            } => (stockpile, position, "lacks fixed footing"),
        };
        write!(
            formatter,
            "destination stockpile {} at ({},{},{}) {reason}",
            stockpile.value(),
            position.x(),
            position.y(),
            position.z()
        )
    }
}

impl Error for StockpileLandingError {}

/// Immediate matter recovery and timed reservations use the same physical
/// site rules. The inventory owner still checks identity, capacity and support load.
pub(crate) fn validate_stockpile_landing(
    registries: &Registries,
    state: &AppState,
    stockpile: StockpileId,
) -> Result<(), StockpileLandingError> {
    if let Some(position) = solid_stockpile_position(state, stockpile) {
        return Err(StockpileLandingError::SolidTerrain {
            stockpile,
            position,
        });
    }
    if let Some(position) = unsupported_loose_stockpile_position(registries, state, stockpile) {
        return Err(StockpileLandingError::RequiresFixedFloor {
            stockpile,
            position,
        });
    }
    Ok(())
}

/// A previously validated stationary landing must not outlive its physical dependencies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StockpileLandingConflict {
    World { expected: u64, actual: u64 },
    Structure { expected: u64, actual: u64 },
    PlayerWork { expected: u64, actual: u64 },
}

impl Display for StockpileLandingConflict {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        let (owner, expected, actual) = match *self {
            Self::World { expected, actual } => ("world", expected, actual),
            Self::Structure { expected, actual } => ("structure", expected, actual),
            Self::PlayerWork { expected, actual } => ("player work", expected, actual),
        };
        write!(
            formatter,
            "stockpile landing expected {owner} revision {expected} but current revision is {actual}"
        )
    }
}

impl Error for StockpileLandingConflict {}

/// Capture physical dependencies for transactions which already bind inventory
/// and logistics, but have no player-attention token. Even an ungenerated
/// stationary location must bind terrain: generation can make it physical.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StockpileLandingGuard {
    revisions: Option<(u64, u64, u64)>,
}

impl StockpileLandingGuard {
    pub(crate) fn validate(
        registries: &Registries,
        state: &AppState,
        stockpile: StockpileId,
    ) -> Result<Self, StockpileLandingError> {
        validate_stockpile_landing(registries, state, stockpile)?;
        let revisions = state
            .logistics()
            .stationary_stockpile_position(stockpile)
            .map(|_| {
                (
                    state.world().revision(),
                    state.structures().revision(),
                    state.player_work().revision(),
                )
            });
        Ok(Self { revisions })
    }

    pub(crate) fn precheck(&self, state: &AppState) -> Result<(), StockpileLandingConflict> {
        let Some((world, structure, work)) = self.revisions else {
            return Ok(());
        };
        let actual = state.world().revision();
        if world != actual {
            return Err(StockpileLandingConflict::World {
                expected: world,
                actual,
            });
        }
        let actual = state.structures().revision();
        if structure != actual {
            return Err(StockpileLandingConflict::Structure {
                expected: structure,
                actual,
            });
        }
        let actual = state.player_work().revision();
        if work != actual {
            return Err(StockpileLandingConflict::PlayerWork {
                expected: work,
                actual,
            });
        }
        Ok(())
    }
}

/// Physical custody without independent falling motion. Terrain excavation,
/// structural recovery and tree removal share this ordered local assessment.
pub(crate) enum FixedFootingOwner {
    StorageEnclosure(StockpileId),
    OccupiedGroundStockpile(StockpileId),
    SurfaceParcel(SurfaceResourceId),
    RootedForage,
    EnergyStore(crate::energy::EnergyStoreId),
    StationaryEquipment(EquipmentId),
    NaturalSpring(crate::fluid::FluidStoreId),
    OpeningResident,
    GroundedStructure(StructuralElementId),
    RetainedProductionSite(crate::production::ProductionJobId),
}

impl FixedFootingOwner {
    pub(crate) fn at(state: &AppState, floor: VoxelCoord) -> Option<Self> {
        storage_enclosure_resting_on(state, floor)
            .map(Self::StorageEnclosure)
            .or_else(|| {
                occupied_ground_stockpile_resting_on(state, floor)
                    .map(Self::OccupiedGroundStockpile)
            })
            .or_else(|| surface_parcel_resting_on(state, floor).map(Self::SurfaceParcel))
            .or_else(|| rooted_forage_resting_on(state, floor).then_some(Self::RootedForage))
            .or_else(|| stationary_energy_store_resting_on(state, floor).map(Self::EnergyStore))
            .or_else(|| {
                stationary_equipment_resting_on(state, floor).map(Self::StationaryEquipment)
            })
            .or_else(|| natural_spring_resting_on(state, floor).map(Self::NaturalSpring))
            .or_else(|| {
                crate::kobolds::opening_kobold_stands_on(state, floor)
                    .then_some(Self::OpeningResident)
            })
            .or_else(|| grounded_structure_resting_on(state, floor).map(Self::GroundedStructure))
            .or_else(|| {
                let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
                (state.logistics().player()?.position() == above).then_some(())?;
                crate::production::player_retained_production_anchor(state)
                    .map(|(job, _)| Self::RetainedProductionSite(job))
            })
    }
}

fn upper_trunk(state: &AppState, root: VoxelCoord) -> Option<VoxelCoord> {
    let tree = state.world().tree_at(root)?;
    let upper = VoxelCoord::new(root.x(), root.y().checked_add(1)?, root.z());
    tree.occupies_trunk(upper).then_some(upper)
}

/// The lower trunk is covered by the upper trunk; only the upper surface can
/// carry stationary custody outside the tree's own occupied cells.
pub(crate) fn tree_has_fixed_footing_claim(state: &AppState, root: VoxelCoord) -> bool {
    upper_trunk(state, root).is_some_and(|floor| FixedFootingOwner::at(state, floor).is_some())
}

pub(crate) fn tree_felling_floor_reserved_at(state: &AppState, floor: VoxelCoord) -> bool {
    state
        .player_work()
        .active()
        .and_then(|work| work.tree_felling())
        .is_some_and(|work| upper_trunk(state, work.root()) == Some(floor))
}

/// A pending complete removal must not acquire new dependent custody.
pub(crate) fn fixed_floor_reserved_for_removal(state: &AppState, floor: VoxelCoord) -> bool {
    super::full_block_excavation_reserved_at(state, floor)
        || crate::structural::dismantling_floor_reserved_at(state, floor)
        || tree_felling_floor_reserved_at(state, floor)
}

/// Natural water is a stationary hollow, not a vessel that can fall after the
/// last supporting block disappears. Ordinary placed fluid stores do not claim
/// terrain footing, because their support is owned by their installation path.
fn natural_spring_resting_on(
    state: &AppState,
    floor: VoxelCoord,
) -> Option<crate::fluid::FluidStoreId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state
        .logistics()
        .fluid_stores_at(above)
        .find(|&store| state.fluid().is_natural_spring(store))
}

/// Even an empty enclosure owns physical matter. A mounted enclosure
/// routes its body and contents through the explicit structural support.
pub(crate) fn enclosure_requires_fixed_footing(state: &AppState, stockpile: StockpileId) -> bool {
    state
        .inventory()
        .get_stockpile(stockpile)
        .is_some_and(|record| record.enclosure().is_some() && record.supported_by().is_none())
}

fn storage_enclosure_resting_on(state: &AppState, floor: VoxelCoord) -> Option<StockpileId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state
        .logistics()
        .stockpiles_at(above)
        .find(|&id| enclosure_requires_fixed_footing(state, id))
}

/// Unenclosed storage contains physical matter or an inbound material promise.
/// Empty site markers do not obstruct removal; structurally supported caches
/// depend on their member rather than the underlying terrain cell.
fn occupied_ground_stockpile_resting_on(
    state: &AppState,
    floor: VoxelCoord,
) -> Option<StockpileId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state.logistics().stockpiles_at(above).find(|&id| {
        state
            .inventory()
            .get_stockpile(id)
            .is_some_and(|stockpile| {
                stockpile.supported_by().is_none()
                    && (!stockpile.stored_mass().is_zero()
                        || !stockpile.reserved_inbound().is_zero())
            })
    })
}

/// Live non-perennial surface parcels, whether natural opportunities or drops,
/// cannot fall when their floor disappears. Depleted sites do not claim footing;
/// perennial biomass has its own claim below.
fn surface_parcel_resting_on(state: &AppState, floor: VoxelCoord) -> Option<SurfaceResourceId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state
        .surface()
        .available_resources_at(Some(above))
        .find(|resource| !resource.rooted_biomass_occupies_site())
        .map(|resource| resource.id())
}

/// A harvested perennial may retain its entire physical root reserve even
/// with no gatherable crop; unlike a depleted non-perennial parcel, it still
/// claims the terrain beneath its indexed site.
fn rooted_forage_resting_on(state: &AppState, floor: VoxelCoord) -> bool {
    floor.y().checked_add(1).is_some_and(|y| {
        state
            .surface()
            .rooted_biomass_occupies_voxel(VoxelCoord::new(floor.x(), y, floor.z()))
    })
}

/// A material-built stationary energy store has no falling motion.
/// Unembodied capability fixtures do not claim physical ground support.
pub(crate) fn energy_store_requires_fixed_footing(
    state: &AppState,
    store: crate::energy::EnergyStoreId,
) -> bool {
    state
        .energy()
        .get_store(store)
        .is_some_and(|record| !record.embodied_material().is_empty())
}

/// Unmounted, material-built stationary equipment has no falling motion.
/// Mounted equipment depends on its explicit structural support instead.
pub(crate) fn equipment_requires_fixed_footing(state: &AppState, equipment: EquipmentId) -> bool {
    state
        .equipment()
        .get_equipment(equipment)
        .is_some_and(|record| {
            record.supported_by().is_none() && !record.embodied_material().is_empty()
        })
}

fn stationary_energy_store_resting_on(
    state: &AppState,
    floor: VoxelCoord,
) -> Option<crate::energy::EnergyStoreId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state
        .logistics()
        .energy_stores_at(above)
        .find(|&id| energy_store_requires_fixed_footing(state, id))
}

fn stationary_equipment_resting_on(state: &AppState, floor: VoxelCoord) -> Option<EquipmentId> {
    let above = VoxelCoord::new(floor.x(), floor.y().checked_add(1)?, floor.z());
    state
        .logistics()
        .equipment_at(above)
        .find(|&id| equipment_requires_fixed_footing(state, id))
}

/// Embodied ground anchors remain attached to their actual terrain until
/// dismantled. An empty blueprint does not claim a foundation.
pub(crate) fn grounded_member_claims_foundation(record: &StructuralElementRecord) -> bool {
    record.is_grounded() && !record.embodied_material().is_empty()
}

/// Ground anchors terminate structural loads in terrain, not in another
/// member or a living trunk. Check the base of each generated column of
/// the bounds, clipping to the actual chunk rather than expanding an
/// arbitrary authored volume. The same check admits prospective terrain.
pub(crate) fn first_missing_terrain_foundation_in_chunk(
    registry: &super::WorldRegistry,
    state: &AppState,
    chunk: &super::WorldChunk,
    member: &StructuralElementRecord,
) -> Option<VoxelCoord> {
    if let Some(kind) = member.terrain_span_kind() {
        return first_missing_span_anchor(state, member.bounds().min(), kind, Some(chunk));
    }
    let bounds = member.bounds();
    let min = bounds.min();
    let max = bounds.max_exclusive();
    let chunk_x = chunk.coord().world_min_x()?;
    let chunk_z = chunk.coord().world_min_z()?;
    let x0 = min.x().max(chunk_x);
    let x1 = (max.x() - 1).min(chunk_x + (super::CHUNK_SIDE - 1) as i64);
    let z0 = min.z().max(chunk_z);
    let z1 = (max.z() - 1).min(chunk_z + (super::CHUNK_SIDE - 1) as i64);
    for z in z0..=z1 {
        for x in x0..=x1 {
            let base = VoxelCoord::new(x, min.y(), z);
            if min.y() <= super::WORLD_MIN_Y || max.y() > super::WORLD_MAX_Y_EXCLUSIVE {
                return Some(base);
            }
            let floor = VoxelCoord::new(x, min.y() - 1, z);
            if fixed_floor_reserved_for_removal(state, floor)
                || !registry
                    .block_for_state(chunk.block_at(floor))
                    .is_some_and(|block| block.collision() == super::BlockCollisionShape::FullCube)
            {
                return Some(base);
            }
        }
    }
    None
}

/// Abstract space has no terrain authority; once generated, every base
/// voxel must bear on terrain. Member-supported construction uses its
/// explicit support graph instead of this ground-anchor assessment.
pub(crate) fn first_missing_terrain_foundation(
    registries: &Registries,
    state: &AppState,
    member: &StructuralElementRecord,
) -> Option<VoxelCoord> {
    if let Some(kind) = member.terrain_span_kind() {
        return first_missing_span_anchor(state, member.bounds().min(), kind, None);
    }
    state
        .world()
        .chunks_intersecting_horizontal_bounds(member.bounds())
        .find_map(|chunk| {
            first_missing_terrain_foundation_in_chunk(registries.world(), state, chunk, member)
        })
}

/// Unlike abstract grounded members, a span requires two actual generated
/// natural terrain faces. No member, tree, temple fixture or unknown cell
/// can substitute for either retained anchor.
pub(crate) fn first_missing_span_anchor(
    state: &AppState,
    position: VoxelCoord,
    kind: crate::content::BasicStructuralMember,
    incoming: Option<&super::WorldChunk>,
) -> Option<VoxelCoord> {
    for face in kind.terrain_span_faces().expect("terrain span profile") {
        let Some(anchor) = face.adjacent_voxel(position) else {
            return Some(position);
        };
        let block = incoming
            .filter(|chunk| super::ChunkCoord::containing(anchor) == chunk.coord())
            .filter(|_| (super::WORLD_MIN_Y..super::WORLD_MAX_Y_EXCLUSIVE).contains(&anchor.y()))
            .map(|chunk| chunk.block_at(anchor))
            .or_else(|| state.world().block_at(anchor));
        if !block.is_some_and(super::BlockStateId::is_natural_ground)
            || fixed_floor_reserved_for_removal(state, anchor)
        {
            return Some(anchor);
        }
    }
    None
}

fn grounded_structure_resting_on(
    state: &AppState,
    floor: VoxelCoord,
) -> Option<StructuralElementId> {
    use crate::spatial::CubeFace;
    let below_claim = CubeFace::Top
        .adjacent_voxel(floor)
        .into_iter()
        .flat_map(|above| {
            state
                .structures()
                .elements_covering(above)
                .filter(move |member| {
                    grounded_member_claims_foundation(member)
                        && member.terrain_span_kind().is_none()
                        && member.bounds().min().y() == above.y()
                })
        });
    let side_claims = [
        CubeFace::North,
        CubeFace::South,
        CubeFace::East,
        CubeFace::West,
    ]
    .into_iter()
    .filter_map(|face| face.adjacent_voxel(floor))
    .flat_map(|cell| state.structures().elements_covering(cell))
    .filter(|member| {
        grounded_member_claims_foundation(member)
            && member
                .terrain_span_kind()
                .and_then(|kind| kind.terrain_span_faces())
                .is_some_and(|faces| {
                    faces
                        .into_iter()
                        .any(|face| face.adjacent_voxel(member.bounds().min()) == Some(floor))
                })
    });
    below_claim
        .chain(side_claims)
        .map(|member| member.id())
        .min()
}
