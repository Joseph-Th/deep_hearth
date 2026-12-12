//! Exact, disposable appearance dependencies for a resident landscape window.
//!
//! The adapter owns the result. Nothing here changes gameplay, persistence,
//! or the renderer's authoritative sources. Compare the inputs that actually
//! affect geometry rather than treating every simulation tick as a mesh edit.

use crate::core::state::AppState;
use crate::core::time::{Season, SimulationTick};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::world::{CHUNK_SIDE, ChunkCoord, MAX_CANOPY_RADIUS};

use super::{forage, water, wind::Wind};

#[derive(PartialEq, Eq)]
struct Stamp {
    at: SimulationTick,
    world: u64,
    surface: u64,
    fluid: u64,
}

impl Stamp {
    fn observe(state: &AppState, at: SimulationTick) -> Self {
        Self {
            at,
            world: state.world().revision(),
            surface: state.surface().revision(),
            fluid: state.fluid().revision(),
        }
    }
}

#[derive(PartialEq)]
struct ColumnAppearance {
    wind: Wind,
    canopy: Vec<(VoxelCoord, u8)>,
    forage: forage::ForageSites,
    springs: Vec<(i64, water::Springs)>,
}

impl ColumnAppearance {
    fn observe(
        registries: &Registries,
        state: &AppState,
        chunk: ChunkCoord,
        at: SimulationTick,
    ) -> Self {
        // Include the neighbor canopy apron, not just the trees whose meshes
        // belong to this column. Growth can change shade without a world edit.
        let half = CHUNK_SIDE as i64 / 2;
        let canopy =
            chunk
                .world_min_x()
                .zip(chunk.world_min_z())
                .map_or_else(Vec::new, |(x, z)| {
                    state
                        .world()
                        .trees_near_horizontal(
                            VoxelCoord::new(x.saturating_add(half), 0, z.saturating_add(half)),
                            half + MAX_CANOPY_RADIUS,
                        )
                        .map(|tree| (tree.root(), tree.canopy_radius_voxels(at)))
                        .collect()
                });
        let springs = state
            .world()
            .get_chunk(chunk)
            .into_iter()
            .flat_map(|column| column.sections())
            .filter_map(|section| {
                let y = section.y();
                let springs = water::springs(state, chunk, y);
                (!springs.is_empty()).then_some((y, springs))
            })
            .collect();
        Self {
            wind: Wind::for_chunk(registries, state.world(), chunk, at),
            canopy,
            forage: forage::sites(state, chunk),
            springs,
        }
    }
}

/// Geometry change detector for a fixed render origin and set of drawable
/// columns. Rebuild meshes on rebasing; recreate the detector when replacing
/// the underlying save.
/// A world revision conservatively invalidates terrain and adjacent faces.
/// Other changes compare the exact seasonal, wind, canopy, spring and forage
/// inputs used by the mesher. Current lighting and animation remain independent.
///
/// Natural springs have permanent terrain-bound positions. Portable jars and
/// arbitrary loose matter are model-layer inputs, not landscape geometry.
/// Their custody changes must not force terrain regeneration.
pub struct LandscapeVisualState {
    stamp: Stamp,
    chunks: Vec<ChunkCoord>,
    season: Season,
    appearance: Vec<ColumnAppearance>,
}

impl LandscapeVisualState {
    #[must_use]
    pub fn new(
        registries: &Registries,
        state: &AppState,
        chunks: &[ChunkCoord],
        at: SimulationTick,
    ) -> Self {
        Self {
            stamp: Stamp::observe(state, at),
            chunks: chunks.to_vec(),
            season: registries.core().calendar().season_at(at),
            appearance: chunks
                .iter()
                .map(|&chunk| ColumnAppearance::observe(registries, state, chunk, at))
                .collect(),
        }
    }

    /// Return whether the mesh window needs rebuilding, and retain only the
    /// newly observed window inputs. Identical control-only samples are cheap;
    /// ordinary simulation ticks with unchanged appearance keep their meshes.
    pub fn refresh(
        &mut self,
        registries: &Registries,
        state: &AppState,
        chunks: &[ChunkCoord],
        at: SimulationTick,
    ) -> bool {
        let stamp = Stamp::observe(state, at);
        if stamp == self.stamp && chunks == self.chunks {
            return false;
        }
        let next = Self::new(registries, state, chunks, at);
        let changed = next.stamp.world != self.stamp.world
            || next.chunks != self.chunks
            || next.season != self.season
            || next.appearance != self.appearance;
        *self = next;
        changed
    }
}
