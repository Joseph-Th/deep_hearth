//! Exact, disposable appearance dependencies for a resident landscape window.
//!
//! The adapter owns the result. Nothing here changes gameplay, persistence,
//! or the renderer's authoritative sources. Compare the inputs that actually
//! affect geometry rather than treating every simulation tick as a mesh edit.

use crate::core::state::AppState;
use crate::core::time::{Season, SimulationTick};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::world::{CHUNK_SIDE, ChunkCoord, MAX_CANOPY_RADIUS, WEATHER_FRONT_TICKS};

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

/// Include the neighbor canopy apron, not just the trees whose meshes
/// belong to this column. Growth can change shade without a world edit.
fn canopy_at(
    state: &AppState,
    chunk: ChunkCoord,
    at: SimulationTick,
) -> impl Iterator<Item = (VoxelCoord, u8)> + '_ {
    let half = CHUNK_SIDE as i64 / 2;
    chunk
        .world_min_x()
        .zip(chunk.world_min_z())
        .into_iter()
        .flat_map(move |(x, z)| {
            state.world().trees_near_horizontal(
                VoxelCoord::new(x.saturating_add(half), 0, z.saturating_add(half)),
                half + MAX_CANOPY_RADIUS,
            )
        })
        .map(move |tree| (tree.root(), tree.canopy_radius_voxels(at)))
}

fn springs_at(state: &AppState, chunk: ChunkCoord) -> Vec<(i64, water::Springs)> {
    state
        .world()
        .get_chunk(chunk)
        .into_iter()
        .flat_map(|column| column.sections())
        .filter_map(|section| {
            let y = section.y();
            let springs = water::springs(state, chunk, y);
            (!springs.is_empty()).then_some((y, springs))
        })
        .collect()
}

fn replace_changed<T: PartialEq>(current: &mut T, next: T) -> bool {
    if *current == next {
        return false;
    }
    *current = next;
    true
}

impl ColumnAppearance {
    fn observe(
        registries: &Registries,
        state: &AppState,
        chunk: ChunkCoord,
        at: SimulationTick,
    ) -> Self {
        Self {
            wind: Wind::for_chunk(registries, state.world(), chunk, at),
            canopy: canopy_at(state, chunk, at).collect(),
            forage: forage::sites(state, chunk),
            springs: springs_at(state, chunk),
        }
    }

    /// The caller already handled terrain and window changes. Each remaining
    /// observation is invalidated only by its own authoritative inputs.
    fn refresh(
        &mut self,
        registries: &Registries,
        state: &AppState,
        chunk: ChunkCoord,
        before: &Stamp,
        after: &Stamp,
    ) -> bool {
        let mut changed = false;
        if before.at != after.at {
            // The world weather owner hashes wind strength and direction from
            // its front index, not the day's phase or seasonal temperature.
            if before.at.value() / WEATHER_FRONT_TICKS != after.at.value() / WEATHER_FRONT_TICKS {
                changed |= replace_changed(
                    &mut self.wind,
                    Wind::for_chunk(registries, state.world(), chunk, after.at),
                );
            }
            // Most ticks retain the same quantized canopy. Compare without
            // allocating a replacement vector unless a real crown changes.
            if !self
                .canopy
                .iter()
                .copied()
                .eq(canopy_at(state, chunk, after.at))
            {
                self.canopy = canopy_at(state, chunk, after.at).collect();
                changed = true;
            }
        }
        if before.surface != after.surface {
            changed |= replace_changed(&mut self.forage, forage::sites(state, chunk));
        }
        if before.fluid != after.fluid {
            changed |= replace_changed(&mut self.springs, springs_at(state, chunk));
        }
        changed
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
        // Terrain revisions can change every visual dependency, including
        // neighboring faces; the window may acquire entirely new columns.
        if stamp.world != self.stamp.world || chunks != self.chunks {
            *self = Self::new(registries, state, chunks, at);
            return true;
        }
        let mut changed =
            replace_changed(&mut self.season, registries.core().calendar().season_at(at));
        for (&chunk, appearance) in self.chunks.iter().zip(&mut self.appearance) {
            changed |= appearance.refresh(registries, state, chunk, &self.stamp, &stamp);
        }
        self.stamp = stamp;
        changed
    }
}

#[cfg(test)]
#[path = "landscape_visual_tests.rs"]
mod tests;
