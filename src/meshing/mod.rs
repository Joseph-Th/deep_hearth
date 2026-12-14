//! Renderer-neutral block-world meshing.
//!
//! Meshing derives surface-shader geometry from authoritative generated terrain and living trees.
//! It owns no simulation state: an adapter retains derived visual inputs and remeshes when they change.
//! Faces between opaque cells are culled. Natural soil and stone use shared contour corners,
//! curved edge patches and continuous material inputs; other uniformly shaded coplanar faces merge
//! greedily. Trees use tapered branches and rotated leaf sprays. Every surface carries ambient
//! occlusion plus a bounded presentation skylight sample.

mod commodities;
mod forage;
mod ground;
mod held;
mod infrastructure;
mod kobold;
mod landscape_visual;
mod machine_parts;
mod machinery;
mod model;
mod model_scene;
#[cfg(test)]
mod model_tests;
mod motion;
mod object_gallery;
mod quad;
mod section;
mod target_highlight;
mod terrain;
mod tools;
mod trees;
mod vertex;
mod volume;
mod water;
mod wind;
mod world_objects;

use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::texture::{BakedBlockAppearance, BakedTextureArray};
use crate::world::{BlockStateId, ChunkCoord, WorldRegistry, WorldState};

pub use commodities::commodity as mesh_commodity;
pub use held::{HeldAppearance, mesh_held_appearance};
pub use kobold::mesh_kobold;
pub use landscape_visual::LandscapeVisualState;
pub use machinery::mesh_machine;
pub use model_scene::{
    ModelGallery, ModelLight, WorldModelVisualState, mesh_model_gallery, mesh_world_models,
    model_lights,
};
pub use target_highlight::mesh_target_highlight;
pub use tools::mesh_tool;
pub use vertex::{
    SURFACE_VERTEX_OFFSETS, SURFACE_VERTEX_STRIDE, SectionMesh, SurfaceMesh, SurfaceVertex,
};

#[derive(Clone, Copy, Debug)]
struct StateLook {
    opaque: bool,
    appearance: Option<BakedBlockAppearance>,
}

/// Dense per-state opacity and resolved face textures.
struct StateLooks<'a> {
    registry: &'a WorldRegistry,
    looks: Vec<Option<StateLook>>,
}

impl<'a> StateLooks<'a> {
    fn new(registry: &'a WorldRegistry, textures: &BakedTextureArray) -> Self {
        let mut looks = Vec::new();
        for state in registry.states() {
            let Some(block) = registry.get_block(state.block()) else {
                continue;
            };
            let slot = usize::from(state.id().value());
            if looks.len() <= slot {
                looks.resize(slot + 1, None);
            }
            looks[slot] = Some(StateLook {
                opaque: block.is_opaque(),
                appearance: block
                    .appearance()
                    .and_then(|appearance| textures.get_block(appearance)),
            });
        }
        Self { registry, looks }
    }

    const fn registry(&self) -> &'a WorldRegistry {
        self.registry
    }

    fn look(&self, state: BlockStateId) -> Option<StateLook> {
        self.looks
            .get(usize::from(state.value()))
            .copied()
            .flatten()
    }

    /// Unregistered states hide neighbors, matching generated sky-column opacity.
    fn is_opaque(&self, state: BlockStateId) -> bool {
        self.look(state).is_none_or(|look| look.opaque)
    }
}

/// Reusable meshing context for one registry and texture bake.
pub struct SectionMesher<'a> {
    looks: StateLooks<'a>,
    registries: &'a Registries,
    trunk: Option<BakedBlockAppearance>,
    foliage: Option<BakedBlockAppearance>,
    needles: Option<u32>,
    birch_bark: Option<u32>,
}

impl<'a> SectionMesher<'a> {
    #[must_use]
    pub fn new(registries: &'a Registries, textures: &BakedTextureArray) -> Self {
        Self {
            looks: StateLooks::new(registries.world(), textures),
            registries,
            trunk: textures.get_block(crate::content::BLOCK_TREE_TRUNK),
            foliage: textures.get_block(crate::content::BLOCK_FOLIAGE),
            birch_bark: textures
                .get_descriptor(crate::content::TEXTURE_BIRCH_BARK)
                .map(|desc| desc.gpu_key()),
            needles: textures
                .get_descriptor(crate::content::TEXTURE_NEEDLES)
                .map(|desc| desc.gpu_key()),
        }
    }

    /// Terrain faces owned by one generated 16-cubed section. Missing chunks yield no geometry;
    /// faces toward ungenerated neighbors are kept so the explored edge remains closed.
    #[must_use]
    pub fn mesh_section(
        &self,
        world: &WorldState,
        chunk: ChunkCoord,
        section_y: i64,
        origin: VoxelCoord,
    ) -> SectionMesh {
        section::mesh_section(&self.looks, world, chunk, section_y, origin)
    }

    /// Terrain with seasonal ground detail and authoritative wild-food geometry,
    /// rooted in its actual surface triangles. The bare section mesh remains available.
    #[must_use]
    pub fn mesh_landscape_section(
        &self,
        state: &AppState,
        chunk: ChunkCoord,
        section_y: i64,
        origin: VoxelCoord,
        at: SimulationTick,
    ) -> SectionMesh {
        let mut mesh = self.mesh_section(state.world(), chunk, section_y, origin);
        let springs = water::springs(state, chunk, section_y);
        water::shape_basins(&mut mesh, origin, &springs);
        let sites = forage::sites(state, chunk);
        let wind = wind::Wind::for_chunk(self.registries, state.world(), chunk, at);
        let cover = ground::mesh_cover(
            &mesh,
            origin,
            self.registries,
            state,
            at,
            &springs,
            &sites,
            wind,
        );
        mesh.water = water::mesh_water(&mesh, origin, &springs);
        let forage = forage::mesh_forage(&mesh, &sites, origin, wind);
        mesh.pass_mut(false).append(cover);
        mesh.pass_mut(false).append(forage);
        mesh
    }

    /// Trunks and seasonal crowns of the living trees rooted in one chunk column.
    #[must_use]
    pub fn mesh_chunk_trees(
        &self,
        world: &WorldState,
        chunk: ChunkCoord,
        at: SimulationTick,
        origin: VoxelCoord,
    ) -> SectionMesh {
        trees::mesh_chunk_trees(self, world, chunk, at, origin)
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "volume_equivalence_tests.rs"]
mod volume_equivalence_tests;

#[cfg(test)]
#[path = "volume_propagation_tests.rs"]
mod volume_propagation_tests;
