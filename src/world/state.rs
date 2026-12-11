//! Authoritative generated-world state, compact chunks and block-space queries.

use std::collections::BTreeMap;
use std::fmt::{Debug, Formatter};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::core::quantity::Mass;
use crate::core::time::SimulationTick;
use crate::spatial::VoxelCoord;

use super::WorldRegistry;
use crate::core::state::AppState;

use super::{
    BlockCollisionShape, BlockStateId, FelledTreeRecord, TransplantedTreeRecord, TreeRecord,
    WorldGenerationProfile,
};

pub const CHUNK_SIDE: usize = 16;
pub const SECTION_SIDE: usize = 16;
pub const SECTION_CELL_COUNT: usize = SECTION_SIDE * SECTION_SIDE * SECTION_SIDE;
pub const WORLD_MIN_Y: i64 = -64;
pub const WORLD_MAX_Y_EXCLUSIVE: i64 = 320;

const CHUNK_SIDE_I64: i64 = CHUNK_SIDE as i64;
const SECTION_SIDE_I64: i64 = SECTION_SIDE as i64;

/// Horizontal identity of one generated chunk column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChunkCoord {
    x: i64,
    z: i64,
}

impl ChunkCoord {
    #[must_use]
    pub const fn new(x: i64, z: i64) -> Self {
        Self { x, z }
    }

    #[must_use]
    pub const fn x(self) -> i64 {
        self.x
    }

    #[must_use]
    pub const fn z(self) -> i64 {
        self.z
    }

    #[must_use]
    pub fn containing(voxel: VoxelCoord) -> Self {
        Self::new(
            voxel.x().div_euclid(CHUNK_SIDE_I64),
            voxel.z().div_euclid(CHUNK_SIDE_I64),
        )
    }

    /// First and last chunk intersecting nonempty half-open voxel bounds.
    fn covering_span(bounds: crate::spatial::VoxelBounds) -> (Self, Self) {
        let min = bounds.min();
        let max = bounds.max_exclusive();
        (
            Self::containing(min),
            Self::containing(VoxelCoord::new(max.x() - 1, 0, max.z() - 1)),
        )
    }

    #[must_use]
    pub fn world_min_x(self) -> Option<i64> {
        self.x.checked_mul(CHUNK_SIDE_I64)
    }

    #[must_use]
    pub fn world_min_z(self) -> Option<i64> {
        self.z.checked_mul(CHUNK_SIDE_I64)
    }

    /// Origin of a chunk whose entire 16-by-16 footprint fits physical voxel coordinates.
    /// Normal generation and trusted-load admission must accept the same coordinate range.
    pub(crate) fn bounded_world_origin(self) -> Option<(i64, i64)> {
        let min_x = self.world_min_x()?;
        let min_z = self.world_min_z()?;
        min_x.checked_add(CHUNK_SIDE_I64 - 1)?;
        min_z.checked_add(CHUNK_SIDE_I64 - 1)?;
        Some((min_x, min_z))
    }

    /// Inclusive column bounds retain even the final representable voxel.
    /// Vertical custody is not restricted to the generated terrain height.
    pub(crate) fn inclusive_column_bounds(self) -> Option<(VoxelCoord, VoxelCoord)> {
        let (x, z) = self.bounded_world_origin()?;
        let last = CHUNK_SIDE_I64 - 1;
        Some((
            VoxelCoord::new(x, i64::MIN, z),
            VoxelCoord::new(x + last, i64::MAX, z + last),
        ))
    }
}

#[cfg(test)]
pub(crate) fn set_generated_block_for_test(
    registry: &WorldRegistry,
    state: &mut AppState,
    voxel: VoxelCoord,
    block_state: BlockStateId,
) {
    let previous = state
        .world()
        .block_at(voxel)
        .unwrap_or_else(|| panic!("test block mutation requires generated in-range world truth"));
    let previous_mass = registry
        .represented_mass_for_state(previous)
        .unwrap_or_else(|| panic!("test previous block state must be registered"));
    let new_mass = registry
        .represented_mass_for_state(block_state)
        .unwrap_or_else(|| panic!("test target block state must be registered"));
    if previous == block_state {
        return;
    }
    let revision = state.world().revision();
    let next_revision = revision
        .checked_add(1)
        .unwrap_or_else(|| panic!("test block mutation exhausted world revision"));
    let coord = ChunkCoord::containing(voxel);
    let world = state.world_state_mut();
    let index = world
        .chunks
        .binary_search_by_key(&coord, WorldChunk::coord)
        .unwrap_or_else(|_| panic!("test block mutation lost generated chunk"));
    world.chunks[index].set_block(voxel, block_state, previous_mass, new_mass);
    world.chunks[index].canonicalize_section_at(voxel);
    world.revision = next_revision;
}

mod section;
mod woodland;
pub use section::WorldSection;

/// One generated 16x16 chunk column. Missing sections inside a generated chunk are canonical air.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldChunk {
    coord: ChunkCoord,
    sections: Vec<WorldSection>,
}

impl WorldChunk {
    pub(crate) const fn new(coord: ChunkCoord) -> Self {
        Self {
            coord,
            sections: Vec::new(),
        }
    }

    #[must_use]
    pub const fn coord(&self) -> ChunkCoord {
        self.coord
    }

    pub fn sections(&self) -> impl ExactSizeIterator<Item = &WorldSection> {
        self.sections.iter()
    }

    #[must_use]
    pub(crate) fn block_at(&self, voxel: VoxelCoord) -> BlockStateId {
        let section_y = section_y(voxel.y());
        let Ok(section_index) = self
            .sections
            .binary_search_by_key(&section_y, WorldSection::y)
        else {
            return BlockStateId::AIR;
        };
        self.sections[section_index]
            .state_at_index(local_index(voxel))
            .unwrap_or_else(|| unreachable!("voxel local index is always inside section"))
    }

    /// Canonical section index for one world height. Missing entries are air.
    #[must_use]
    pub(crate) fn section_slot(&self, world_y: i64) -> Option<usize> {
        self.sections
            .binary_search_by_key(&section_y(world_y), WorldSection::y)
            .ok()
    }

    /// State at one section-local cell inside the section at `slot`.
    #[must_use]
    pub(crate) fn section_cell_at(&self, slot: usize, local: [usize; 3]) -> BlockStateId {
        let [x, y, z] = local;
        self.sections[slot]
            .state_at_index((y * SECTION_SIDE + z) * SECTION_SIDE + x)
            .unwrap_or_else(|| unreachable!("section-local cell index is always inside"))
    }

    /// Check one generated sky column without a section lookup at every height.
    ///
    /// Missing sections are canonical air. Decode only populated sections at or above
    /// the observer, retaining individual block opacity (non-air is not always opaque).
    pub(crate) fn has_opaque_block_at_or_above(
        &self,
        registry: &WorldRegistry,
        voxel: VoxelCoord,
    ) -> bool {
        self.sections.iter().any(|section| {
            // Section Y is a signed section index, not a world-space altitude.
            let bottom = section.y() * SECTION_SIDE_I64;
            let top = bottom + SECTION_SIDE_I64;
            if section.non_air_count() == 0 || top <= voxel.y() {
                return false;
            }
            let first_y = bottom.max(voxel.y());
            (first_y..top).any(|y| {
                let at = VoxelCoord::new(voxel.x(), y, voxel.z());
                let block = section
                    .state_at_index(local_index(at))
                    .expect("local section index must be valid");
                registry
                    .block_for_state(block)
                    .is_none_or(|definition| definition.is_opaque())
            })
        })
    }

    pub(crate) fn set_block(
        &mut self,
        voxel: VoxelCoord,
        state: BlockStateId,
        previous_mass: Mass,
        new_mass: Mass,
    ) {
        let target_y = section_y(voxel.y());
        match self
            .sections
            .binary_search_by_key(&target_y, WorldSection::y)
        {
            Ok(index) => {
                self.sections[index].set_state_at_index(
                    local_index(voxel),
                    state,
                    previous_mass,
                    new_mass,
                );
                if self.sections[index].non_air_count() == 0 {
                    self.sections.remove(index);
                }
            }
            Err(index) if state != BlockStateId::AIR => {
                assert_eq!(
                    previous_mass,
                    Mass::ZERO,
                    "missing section must be canonical air"
                );
                let mut section = WorldSection::uniform(target_y, BlockStateId::AIR, Mass::ZERO);
                section.set_state_at_index(local_index(voxel), state, Mass::ZERO, new_mass);
                self.sections.insert(index, section);
            }
            Err(_) => {}
        }
    }

    pub(crate) fn canonicalize_sections(&mut self) {
        for section in &mut self.sections {
            section.canonicalize_palette();
        }
    }

    pub(crate) fn canonicalize_section_at(&mut self, voxel: VoxelCoord) {
        if let Ok(index) = self
            .sections
            .binary_search_by_key(&section_y(voxel.y()), WorldSection::y)
        {
            self.sections[index].canonicalize_palette();
        }
    }
}

// Preserve compact canonical arrays on disk, but index living trees by occupied root
// and felled trees by immutable seed origin. Different trees may occupy and later be
// felled at the same physical site; their biological histories must not collide.
trait TreeIndexRecord {
    type Key: Copy + Ord;
    fn index_key(&self) -> Self::Key;
}

/// A standing trunk is discovered by horizontal proximity. Keep X and Z
/// adjacent in its sole authoritative index so local sky and canopy probes
/// never scan distant north-south woodland with the same X coordinate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct TreeSpatialKey {
    x: i64,
    z: i64,
    y: i64,
}

impl TreeSpatialKey {
    const fn new(x: i64, z: i64, y: i64) -> Self {
        Self { x, z, y }
    }
}

impl From<VoxelCoord> for TreeSpatialKey {
    fn from(voxel: VoxelCoord) -> Self {
        Self::new(voxel.x(), voxel.z(), voxel.y())
    }
}

impl crate::spatial::OrderedVoxelKey for TreeSpatialKey {
    fn components(self) -> [i64; 3] {
        [self.x, self.z, self.y]
    }

    fn from_components([x, z, y]: [i64; 3]) -> Self {
        Self::new(x, z, y)
    }
}

impl TreeIndexRecord for TreeRecord {
    type Key = TreeSpatialKey;
    fn index_key(&self) -> Self::Key {
        TreeSpatialKey::from(self.root())
    }
}

impl TreeIndexRecord for super::woodland_population::TreeBirthRecord {
    type Key = super::trees::TreeIdentity;
    fn index_key(&self) -> Self::Key {
        self.identity()
    }
}

impl TreeIndexRecord for FelledTreeRecord {
    type Key = super::trees::TreeIdentity;
    fn index_key(&self) -> Self::Key {
        self.identity()
    }
}

fn serialize_tree_index<K: Ord, T: Serialize, S: Serializer>(
    index: &BTreeMap<K, T>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.collect_seq(index.values())
}

fn deserialize_btree_map_no_duplicates_tree_index<
    'de,
    K: Copy + Ord,
    T: Deserialize<'de> + TreeIndexRecord<Key = K>,
    D: Deserializer<'de>,
>(
    deserializer: D,
) -> Result<BTreeMap<K, T>, D::Error> {
    let records = Vec::<T>::deserialize(deserializer)?;
    let mut index = BTreeMap::new();
    let mut previous = None;
    for record in records {
        let key = record.index_key();
        if previous.is_some_and(|previous| previous >= key) {
            return Err(serde::de::Error::custom(
                "tree records must have strictly increasing identities without duplicates",
            ));
        }
        index.insert(key, record);
        previous = Some(key);
    }
    Ok(index)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SoilCutRecord {
    pub(crate) cell: VoxelCoord,
    pub(crate) at: SimulationTick,
    pub(crate) before: Mass,
    pub(crate) remaining: Mass,
}

/// Authoritative generated block-world storage. Chunk absence means not generated/loaded as world
/// truth, while section absence inside a present chunk means canonical air.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldState {
    revision: u64,
    #[serde(deserialize_with = "crate::core::serialization::deserialize_required_optional")]
    generation_profile: Option<WorldGenerationProfile>,
    chunks: Vec<WorldChunk>,
    #[serde(
        serialize_with = "serialize_tree_index",
        deserialize_with = "deserialize_btree_map_no_duplicates_tree_index"
    )]
    trees: BTreeMap<TreeSpatialKey, TreeRecord>,
    /// Dry wood synthesized from the environment and already transferred out of trees.
    assimilated_wood_milligrams: u128,
    /// Seed-origin-indexed felling receipts account for absorbed carbon after timber changes owner.
    /// A location may appear in multiple receipts when different trees are planted there.
    #[serde(
        serialize_with = "serialize_tree_index",
        deserialize_with = "deserialize_btree_map_no_duplicates_tree_index"
    )]
    felled_trees: BTreeMap<super::trees::TreeIdentity, FelledTreeRecord>,
    /// Append-only authoritative path of seed-origin-preserving sapling relocations.
    transplants: Vec<TransplantedTreeRecord>,
    /// Soil removal receipts support deterministic replay of root productivity.
    soil_cuts: Vec<SoilCutRecord>,
    woodland_water: Vec<super::woodland_water::WoodlandWaterReceipt>,
    woodland_nutrients: Vec<super::woodland_nutrients::WoodlandNutrientReceipt>,
    woodland_light: Vec<super::woodland_light::TreeLightReceipt>,
    woodland_hydric: Vec<super::woodland_drought::HydricReceipt>,
    #[serde(
        serialize_with = "serialize_tree_index",
        deserialize_with = "deserialize_btree_map_no_duplicates_tree_index"
    )]
    woodland_births:
        BTreeMap<super::trees::TreeIdentity, super::woodland_population::TreeBirthRecord>,
}

/// Public diagnostics must not reveal the deterministic generation seed. It
/// determines undiscovered resource placements and belongs to world-generation
/// authority, not to an actor-readable observation or incidental debug log.
impl Debug for WorldState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WorldState")
            .field("revision", &self.revision)
            .field("generated_chunk_count", &self.chunks.len())
            .finish_non_exhaustive()
    }
}

impl WorldState {
    #[must_use]
    pub(crate) const fn new() -> Self {
        Self {
            revision: 0,
            generation_profile: None,
            chunks: Vec::new(),
            trees: BTreeMap::new(),
            assimilated_wood_milligrams: 0,
            felled_trees: BTreeMap::new(),
            transplants: Vec::new(),
            soil_cuts: Vec::new(),
            woodland_water: Vec::new(),
            woodland_nutrients: Vec::new(),
            woodland_light: Vec::new(),
            woodland_hydric: Vec::new(),
            woodland_births: BTreeMap::new(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub(crate) const fn generation_profile(&self) -> Option<WorldGenerationProfile> {
        self.generation_profile
    }

    pub fn chunks(&self) -> impl ExactSizeIterator<Item = &WorldChunk> {
        self.chunks.iter()
    }

    /// Generated columns intersecting a physical horizontal footprint, in canonical order.
    /// Bound both axes in the canonical sorted chunk vector. Seek past excluded
    /// runs within an X row rather than visiting remote columns or enumerating gaps.
    pub(crate) fn chunks_intersecting_horizontal_bounds(
        &self,
        bounds: crate::spatial::VoxelBounds,
    ) -> impl Iterator<Item = &WorldChunk> {
        let (first, last) = ChunkCoord::covering_span(bounds);
        let from = self.chunks.partition_point(|chunk| chunk.coord() < first);
        let to = self.chunks.partition_point(|chunk| chunk.coord() <= last);
        let mut remaining = &self.chunks[from..to];
        std::iter::from_fn(move || {
            loop {
                let (chunk, tail) = remaining.split_first()?;
                remaining = tail;
                let coord = chunk.coord();
                if coord.z() < first.z() {
                    let next = ChunkCoord::new(coord.x(), first.z());
                    remaining =
                        &remaining[remaining.partition_point(|chunk| chunk.coord() < next)..];
                } else if coord.z() > last.z() {
                    remaining = &remaining
                        [remaining.partition_point(|chunk| chunk.coord().x() == coord.x())..];
                } else {
                    return Some(chunk);
                }
            }
        })
    }

    #[must_use]
    pub fn get_chunk(&self, coord: ChunkCoord) -> Option<&WorldChunk> {
        self.chunks
            .binary_search_by_key(&coord, WorldChunk::coord)
            .ok()
            .map(|index| &self.chunks[index])
    }

    /// Whether terrain has actually been generated for this horizontal
    /// location. The persisted generation profile identifies the world; it
    /// does not grant physical terrain authority to distant missing chunks.
    #[must_use]
    pub(crate) fn has_generated_terrain_at(&self, position: VoxelCoord) -> bool {
        self.get_chunk(ChunkCoord::containing(position)).is_some()
    }

    /// Every voxel of the bounded region has generated terrain authority.
    /// Count existing columns rather than enumerating potentially huge missing spans.
    pub(crate) fn has_generated_bounds(&self, bounds: crate::spatial::VoxelBounds) -> bool {
        let min = bounds.min();
        let max = bounds.max_exclusive();
        if min.y() < WORLD_MIN_Y || max.y() > WORLD_MAX_Y_EXCLUSIVE {
            return false;
        }
        let (first, last) = ChunkCoord::covering_span(bounds);
        let required = (u128::from(last.x().abs_diff(first.x())) + 1)
            * (u128::from(last.z().abs_diff(first.z())) + 1);
        required <= self.chunks.len() as u128
            && self.chunks_intersecting_horizontal_bounds(bounds).count() as u128 == required
    }

    /// Returns a block state only when the containing chunk is generated and the coordinate lies
    /// within the supported vertical world range.
    #[must_use]
    pub fn block_at(&self, voxel: VoxelCoord) -> Option<BlockStateId> {
        if !(WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE).contains(&voxel.y()) {
            return None;
        }
        self.get_chunk(ChunkCoord::containing(voxel))
            .map(|chunk| chunk.block_at(voxel))
    }

    /// Physical full-cell collision owned by the generated world. Living tree
    /// trunks are solid even though their terrain block is air. None preserves
    /// the distinction between unknown world truth and a known clear voxel:
    /// callers decide whether an ungenerated cell may admit custody or movement.
    #[must_use]
    pub fn full_cell_collision_at(
        &self,
        registry: &WorldRegistry,
        voxel: VoxelCoord,
    ) -> Option<bool> {
        let block = registry.block_for_state(self.block_at(voxel)?)?;
        Some(
            block.collision() == BlockCollisionShape::FullCube
                || self.tree_trunk_at(voxel).is_some(),
        )
    }

    /// A collision-supported, two-block-high standing column in generated terrain.
    /// Solid living trunks provide floor contact just like full terrain blocks.
    /// Missing chunks and out-of-range floor/head cells are never traversable ground.
    #[must_use]
    pub(crate) fn has_standing_clearance(
        &self,
        registry: &WorldRegistry,
        position: VoxelCoord,
    ) -> bool {
        let (Some(floor_y), Some(head_y)) =
            (position.y().checked_sub(1), position.y().checked_add(1))
        else {
            return false;
        };
        let floor = VoxelCoord::new(position.x(), floor_y, position.z());
        let head = VoxelCoord::new(position.x(), head_y, position.z());
        self.full_cell_collision_at(registry, floor) == Some(true)
            && self.block_at(position) == Some(BlockStateId::AIR)
            && self.block_at(head) == Some(BlockStateId::AIR)
            && self.tree_trunk_at(position).is_none()
            && self.tree_trunk_at(head).is_none()
    }

    /// The actual remaining rootable terrain, including newly exposed subsoil.
    pub(crate) fn rooting_soil_at(&self, floor: VoxelCoord) -> Option<super::RootingSoil> {
        if self.block_at(floor) != Some(crate::content::BLOCK_STATE_SOIL) {
            return None;
        }
        let below = VoxelCoord::new(floor.x(), floor.y().checked_sub(1)?, floor.z());
        Some(
            if self.block_at(below) == Some(crate::content::BLOCK_STATE_SOIL) {
                super::RootingSoil::Deep
            } else {
                super::RootingSoil::Thin
            },
        )
    }

    /// Living rooted vegetation needs actual soil, not just collision support.
    pub(crate) fn has_rootable_soil_floor(&self, root: VoxelCoord) -> bool {
        root.y().checked_sub(1).is_some_and(|floor_y| {
            self.rooting_soil_at(VoxelCoord::new(root.x(), floor_y, root.z()))
                .is_some()
        })
    }

    pub(crate) fn represented_mass_at(
        &self,
        registry: &WorldRegistry,
        voxel: VoxelCoord,
    ) -> Option<Mass> {
        let state = self.block_at(voxel)?;
        let default_mass = registry.represented_mass_for_state(state)?;
        if state == BlockStateId::AIR {
            return Some(Mass::ZERO);
        }
        let chunk = self.get_chunk(ChunkCoord::containing(voxel))?;
        let target_section_y = section_y(voxel.y());
        let Ok(section_index) = chunk
            .sections
            .binary_search_by_key(&target_section_y, WorldSection::y)
        else {
            return Some(default_mass);
        };
        Some(
            chunk.sections[section_index]
                .mass_override_at_index(local_index(voxel))
                .unwrap_or(default_mass),
        )
    }

    pub(crate) fn insert_generated_chunks(
        &mut self,
        expected_revision: u64,
        next_revision: u64,
        profile: WorldGenerationProfile,
        chunks: Vec<WorldChunk>,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        assert!(
            self.generation_profile
                .is_none_or(|existing| existing == profile),
            "generated chunk insertion cannot change persistent world generation identity"
        );
        self.generation_profile = Some(profile);
        for chunk in chunks {
            let tree = super::generated_tree(profile, &chunk);
            let coord = chunk.coord();
            let index = self
                .chunks
                .binary_search_by_key(&coord, WorldChunk::coord)
                .unwrap_or_else(|index| index);
            assert!(
                self.chunks
                    .get(index)
                    .is_none_or(|existing| existing.coord() != coord),
                "generated chunk insertion cannot replace existing world truth"
            );
            self.chunks.insert(index, chunk);
            if let Some(tree) = tree {
                assert!(
                    self.trees
                        .insert(TreeSpatialKey::from(tree.root()), tree)
                        .is_none(),
                    "generated chunk cannot replace an existing tree"
                );
            }
        }
        self.revision = next_revision;
    }

    #[cfg(test)]
    pub(crate) fn apply_excavated_cell_mass(
        &mut self,
        expected_revision: u64,
        next_revision: u64,
        voxel: VoxelCoord,
        expected_state: BlockStateId,
        default_mass: Mass,
        remaining_mass: Mass,
    ) {
        self.apply_timed_excavated_cell_mass(
            expected_revision,
            next_revision,
            voxel,
            expected_state,
            default_mass,
            remaining_mass,
            SimulationTick::ZERO,
        );
    }

    pub(crate) fn apply_timed_excavated_cell_mass(
        &mut self,
        expected_revision: u64,
        next_revision: u64,
        voxel: VoxelCoord,
        expected_state: BlockStateId,
        default_mass: Mass,
        remaining_mass: Mass,
        at: SimulationTick,
    ) {
        self.apply_timed_cell_mass_change(
            expected_revision,
            next_revision,
            voxel,
            expected_state,
            default_mass,
            remaining_mass,
            at,
        );
    }

    pub(super) fn apply_timed_cell_mass_change(
        &mut self,
        expected_revision: u64,
        next_revision: u64,
        voxel: VoxelCoord,
        expected_state: BlockStateId,
        default_mass: Mass,
        remaining_mass: Mass,
        at: SimulationTick,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        let coord = ChunkCoord::containing(voxel);
        let chunk_index = self
            .chunks
            .binary_search_by_key(&coord, WorldChunk::coord)
            .unwrap_or_else(|_| panic!("mass override requires generated world truth"));
        let target_section_y = section_y(voxel.y());
        let section_index = self.chunks[chunk_index]
            .sections
            .binary_search_by_key(&target_section_y, WorldSection::y)
            .unwrap_or_else(|_| panic!("mass override requires occupied section truth"));
        assert_eq!(
            self.chunks[chunk_index].sections[section_index].state_at_index(local_index(voxel)),
            Some(expected_state),
            "excavation target state changed after validation"
        );
        if expected_state == crate::content::BLOCK_STATE_SOIL {
            let before = self.chunks[chunk_index].sections[section_index]
                .mass_override_at_index(local_index(voxel))
                .unwrap_or(default_mass);
            self.record_soil_cut(
                SoilCutRecord {
                    cell: voxel,
                    at,
                    before,
                    remaining: remaining_mass,
                },
                default_mass,
            );
        }
        if remaining_mass.is_zero() {
            self.chunks[chunk_index].set_block(voxel, BlockStateId::AIR, default_mass, Mass::ZERO);
            self.chunks[chunk_index].canonicalize_section_at(voxel);
        } else {
            self.chunks[chunk_index].sections[section_index].set_mass_override_at_index(
                local_index(voxel),
                default_mass,
                remaining_mass,
            );
        }
        self.revision = next_revision;
    }
}

/// A manually re-seated copper patch in an existing temple housing.
/// This restores represented shell material, not machine function or power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TempleDriveService {
    target: VoxelCoord,
    source: crate::surface::SurfaceResourceId,
    mass: Mass,
}

impl TempleDriveService {
    #[must_use]
    pub const fn target(self) -> VoxelCoord {
        self.target
    }

    #[must_use]
    pub const fn source(self) -> crate::surface::SurfaceResourceId {
        self.source
    }

    #[must_use]
    pub const fn mass(self) -> Mass {
        self.mass
    }
}

/// One resident work slot can seat at most 100 g of recoverable copper scrap
/// against the surviving housing. A destroyed shell cannot be reconstructed
/// by this operation. The caller owns the resident's real stance and labor slot.
pub(crate) fn reseat_temple_drive_scrap(
    registries: &crate::Registries,
    state: &mut AppState,
    worker: VoxelCoord,
    at: SimulationTick,
) -> Option<TempleDriveService> {
    use crate::content::{BLOCK_STATE_TEMPLE_DRIVE, FORM_SCRAP, MATERIAL_COPPER};
    use crate::material::CommodityKey;
    use crate::surface::{SurfaceResourceKind, resource_reserved_for_player_gathering};

    let route = super::temple_warden_route_at(registries, state, worker)?;
    let center = route[2];
    if worker != VoxelCoord::new(center.x().checked_add(4)?, center.y(), center.z()) {
        return None;
    }
    let target = VoxelCoord::new(worker.x().checked_add(1)?, worker.y(), worker.z());
    if state.world().block_at(target) != Some(BLOCK_STATE_TEMPLE_DRIVE)
        || state.structures().blocks_full_cell(target)
        || state
            .player_work()
            .active()
            .and_then(|work| work.block_excavation())
            .is_some_and(|work| work.target() == target)
        || !state.can_spend_world_revisions(1)
        || !state.can_spend_surface_revisions(1)
    {
        return None;
    }
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_TEMPLE_DRIVE)?;
    let before = state
        .world()
        .represented_mass_at(registries.world(), target)?;
    let missing = full.checked_sub(before)?;
    let maximum = missing.min(Mass::from_milligrams(100_000));
    if maximum.is_zero() || before.is_zero() {
        return None;
    }
    let (source, mass) = state
        .surface()
        .available_resources_at(Some(worker))
        .filter(|drop| {
            drop.kind() == SurfaceResourceKind::Drop
                && drop.commodity() == CommodityKey::new(MATERIAL_COPPER, FORM_SCRAP)
                && drop.composition().pure_material() == Some(MATERIAL_COPPER)
                && drop.temperature()
                    <= crate::core::quantity::Temperature::from_millikelvin(333_150)
                && !resource_reserved_for_player_gathering(state, drop.id())
        })
        .map(|drop| (drop.id(), maximum.min(drop.remaining_mass())))
        .min_by_key(|(source, _)| *source)?;
    let after = before.checked_add(mass)?;
    let surface_revision = state.surface().revision() + 1;
    let world_revision = state.world().revision();
    // Both revisions, the exact source and the housing deficit were checked
    // against the same snapshot. Neither write can fail after this boundary.
    state
        .surface_state_mut()
        .apply_gathering(source, mass, at, surface_revision);
    state.world_state_mut().apply_timed_cell_mass_change(
        world_revision,
        world_revision + 1,
        target,
        BLOCK_STATE_TEMPLE_DRIVE,
        full,
        after,
        at,
    );
    Some(TempleDriveService {
        target,
        source,
        mass,
    })
}

fn section_y(y: i64) -> i64 {
    y.div_euclid(SECTION_SIDE_I64)
}

fn local_index(voxel: VoxelCoord) -> usize {
    let x = voxel.x().rem_euclid(SECTION_SIDE_I64) as usize;
    let y = voxel.y().rem_euclid(SECTION_SIDE_I64) as usize;
    let z = voxel.z().rem_euclid(SECTION_SIDE_I64) as usize;
    (y * SECTION_SIDE + z) * SECTION_SIDE + x
}

#[cfg(test)]
#[path = "state/chunk_range_tests.rs"]
mod chunk_range_tests;
