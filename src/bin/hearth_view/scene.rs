//! World creation through production generation, then parallel renderer-neutral meshing.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use deep_hearth::content::BLOCK_STATE_STONE;
use deep_hearth::core::time::{Season, SimulationTick};
use deep_hearth::meshing::{
    LandscapeVisualState, ModelLight, SectionMesh, SectionMesher, WorldModelVisualState,
    mesh_model_gallery, model_lights,
};
use deep_hearth::shader::BakedShaderSet;
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::texture::BakedTextureArray;
use deep_hearth::world::{
    ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
    generate_natural_world_start, player_eye_position, validate_generate_natural_chunk,
    validate_generate_player_neighborhood,
};
use deep_hearth::{AppState, Registries, build_registries};

use crate::args::Options;

#[cfg(test)]
#[path = "scene_tests.rs"]
mod tests;

/// One drawable mesh with an origin-relative bounding box for frustum culling.
#[derive(PartialEq)]
pub struct Placed {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub mesh: Arc<SectionMesh>,
}

pub struct Scene {
    pub registries: Registries,
    pub state: AppState,
    pub textures: BakedTextureArray,
    pub shaders: BakedShaderSet,
    pub icons: crate::icons::IconCache,
    /// Integer render origin; every mesh position is relative to this cell.
    pub origin: VoxelCoord,
    pub chunks: Vec<ChunkCoord>,
    pub terrain: Vec<Placed>,
    pub trees: Vec<Placed>,
    pub models: Vec<Placed>,
    pub lights: Vec<ModelLight>,
    pub tick: SimulationTick,
    pub live: bool,
    radius: i64,
    landscape_visual: LandscapeVisualState,
    model_visual: WorldModelVisualState,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SceneChanges {
    pub landscape: bool,
    pub models: bool,
    pub lights: bool,
}

impl Scene {
    pub fn generate(options: &Options) -> Result<Self, String> {
        let started = Instant::now();
        let registries = build_registries();
        if options
            .gallery
            .is_some_and(|gallery| !gallery.valid_page(&registries))
        {
            return Err("gallery page is outside the authored catalog".to_owned());
        }
        let (mut state, spawn, mut chunks) = if let Some(path) = &options.load {
            saved_world(&registries, path, options.radius)?
        } else {
            generated_world(&registries, options)?
        };
        if options.play {
            if state.logistics().player().is_none() {
                deep_hearth::player::validate_admit_player(&registries, &state, spawn)
                    .map_err(|e| e.to_string())?
                    .commit(&mut state)
                    .map_err(|e| e.to_string())?;
            }
            expand_neighborhood(&registries, &mut state)?;
            chunks = nearby_chunks(&state, spawn, options.radius);
        }
        eprintln!(
            "prepared {} chunks around {spawn:?} in {:.2?}",
            chunks.len(),
            started.elapsed()
        );
        let textures = registries.textures().bake_texture_array();
        let shaders = registries.shaders().bake_shader_set();
        let tick = if options.play {
            state.tick()
        } else {
            preview_tick(&registries, &state, options)
        };
        let landscape_visual = LandscapeVisualState::new(&registries, &state, &chunks, tick);
        let origin = if options.gallery.is_some() {
            studio_origin(&state, spawn)?
        } else {
            spawn
        };
        let lights = model_lights(&registries, &state, &chunks, origin, options.gallery);
        let mut scene = Self {
            registries,
            state,
            textures,
            shaders,
            icons: crate::icons::IconCache::default(),
            origin,
            chunks,
            terrain: Vec::new(),
            trees: Vec::new(),
            models: Vec::new(),
            lights,
            tick,
            live: options.play,
            radius: options.radius,
            landscape_visual,
            model_visual: WorldModelVisualState::default(),
        };
        if let Some(gallery) = options.gallery {
            scene.remesh_terrain();
            scene.remesh_trees();
            scene.models = mesh_model_gallery(&scene.registries, &scene.textures, gallery)
                .into_iter()
                .map(Arc::new)
                .filter_map(place_model)
                .collect();
        } else {
            scene.remesh_terrain();
            scene.remesh_trees();
            scene.model_visual.refresh(
                &scene.registries,
                &scene.state,
                &scene.chunks,
                scene.origin,
            );
            scene.models = scene.world_models();
            eprintln!(
                "meshed {} resident and world-object models",
                scene.models.len()
            );
        }
        Ok(scene)
    }

    /// Prepare a replacement through the ordinary trusted load and meshing path.
    /// The caller retains the running scene until this and GPU preparation succeed.
    pub fn restore_checkpoint(&self, path: &Path) -> Result<Self, String> {
        Self::generate(&Options {
            play: true,
            load: Some(path.to_path_buf()),
            radius: self.radius,
            ..Options::default()
        })
    }

    /// Origin-relative eye position of a standing player at the spawn cell.
    pub fn spawn_eye(&self) -> [f32; 3] {
        if let Some(eye) = player_eye_position(&self.registries, &self.state) {
            let coords = [eye.x_nanometers(), eye.y_nanometers(), eye.z_nanometers()];
            let origin = [self.origin.x(), self.origin.y(), self.origin.z()];
            return std::array::from_fn(|i| {
                (i128::from(coords[i]) - i128::from(origin[i]) * 1_000_000_000) as f32
                    / 1_000_000_000.0
            });
        }
        let height = self
            .registries
            .survival()
            .physiology()
            .locomotion()
            .standing_eye_height();
        [0.5, height.micrometers() as f32 / 1_000_000.0, 0.5]
    }

    pub fn ticks_per_day(&self) -> u64 {
        self.registries.core().calendar().ticks_per_day()
    }

    /// Fraction of the simulation day elapsed since dawn.
    pub fn day_fraction(&self) -> f32 {
        let day = self.ticks_per_day();
        (self.tick.value() % day) as f32 / day as f32
    }

    fn world_models(&mut self) -> Vec<Placed> {
        self.model_visual
            .shared_meshes(&self.registries, &self.textures)
            .into_iter()
            .filter_map(place_model)
            .collect()
    }

    /// Refresh the preview of the authoritative live state after a batch of control steps.
    /// Rebase at chunk boundaries and retain only nearby drawable columns; the world owner
    /// retains its complete generated state and generation profile.
    pub fn refresh_live(&mut self) -> Result<SceneChanges, String> {
        let position = self
            .state
            .logistics()
            .player()
            .ok_or("live player disappeared")?
            .position();
        let moved_chunk = ChunkCoord::containing(position) != ChunkCoord::containing(self.origin);
        if moved_chunk {
            expand_neighborhood(&self.registries, &mut self.state)?;
            self.origin = position;
        }
        // Observe the bounded window even if owner-generated chunks appeared
        // without a camera crossing. Do not scan the full exploration history.
        self.chunks = nearby_chunks(&self.state, position, self.radius);
        self.tick = self.state.tick();
        let visual_changed =
            self.landscape_visual
                .refresh(&self.registries, &self.state, &self.chunks, self.tick);
        let landscape = moved_chunk || visual_changed;
        if landscape {
            self.remesh_terrain();
            self.remesh_trees();
        }
        let mut models_changed = false;
        if self
            .model_visual
            .refresh(&self.registries, &self.state, &self.chunks, self.origin)
        {
            let models = self.world_models();
            if models.len() != self.models.len()
                || models
                    .iter()
                    .zip(&self.models)
                    .any(|(a, b)| !Arc::ptr_eq(&a.mesh, &b.mesh))
            {
                self.models = models;
                models_changed = true;
            }
        }
        let lights = model_lights(
            &self.registries,
            &self.state,
            &self.chunks,
            self.origin,
            None,
        );
        let lights_changed = landscape || lights != self.lights;
        if lights_changed {
            self.lights = lights;
        }
        Ok(SceneChanges {
            landscape,
            models: models_changed,
            lights: lights_changed,
        })
    }

    fn remesh_terrain(&mut self) {
        let started = Instant::now();
        let jobs: Vec<(ChunkCoord, i64)> = self
            .chunks
            .iter()
            .filter_map(|&chunk| self.state.world().get_chunk(chunk))
            .flat_map(|column| {
                let chunk = column.coord();
                column.sections().map(move |section| (chunk, section.y()))
            })
            .collect();
        let mesher = SectionMesher::new(&self.registries, &self.textures);
        let state = &self.state;
        let origin = self.origin;
        let tick = self.tick;
        self.terrain = parallel_map(&jobs, |&(chunk, y)| {
            let mesh = mesher.mesh_landscape_section(state, chunk, y, origin, tick);
            let (min, max) = mesh_bounds(&mesh)?;
            Some(Placed {
                min,
                max,
                mesh: Arc::new(mesh),
            })
        });
        let triangles: usize = self
            .terrain
            .iter()
            .map(|placed| {
                (placed.mesh.opaque().indices().len()
                    + placed.mesh.cutout().indices().len()
                    + placed.mesh.water().indices().len())
                    / 3
            })
            .sum();
        eprintln!(
            "meshed {} sections into {} visible ({triangles} triangles) in {:.2?}",
            jobs.len(),
            self.terrain.len(),
            started.elapsed()
        );
    }

    fn remesh_trees(&mut self) {
        let mesher = SectionMesher::new(&self.registries, &self.textures);
        let world = self.state.world();
        let (origin, tick) = (self.origin, self.tick);
        self.trees = parallel_map(&self.chunks, |&chunk| {
            let mesh = mesher.mesh_chunk_trees(world, chunk, tick, origin);
            // Use the actual rendered extent, including overhanging crowns.
            let (min, max) = mesh_bounds(&mesh)?;
            Some(Placed {
                min,
                max,
                mesh: Arc::new(mesh),
            })
        });
    }
}

fn generated_world(
    registries: &Registries,
    options: &Options,
) -> Result<(AppState, VoxelCoord, Vec<ChunkCoord>), String> {
    let seed = WorldGenerationSeed::new(options.seed);
    let (mut state, spawn) = generate_natural_world_start(registries, seed, options.habitat)
        .map_err(|error| error.to_string())?;
    let center = ChunkCoord::containing(spawn);
    let radius = if options.gallery.is_some() {
        2
    } else if options.play {
        0
    } else {
        options.radius
    };
    let mut chunks = Vec::new();
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            let chunk = ChunkCoord::new(center.x() + dx, center.z() + dz);
            generate_chunk(registries, &mut state, seed, chunk)?;
            chunks.push(chunk);
        }
    }
    Ok((state, spawn, chunks))
}

/// Find a sheltered-looking but unobstructed terrace site using only generated
/// terrain and living tree positions. The studio is not placed in world state.
fn studio_origin(state: &AppState, spawn: VoxelCoord) -> Result<VoxelCoord, String> {
    let mut best = None;
    for dx in [-16, -8, 0, 8, 16] {
        for dz in [-16, -8, 0, 8, 16] {
            let x = spawn.x() + dx;
            let z = spawn.z() + dz;
            let Some((low, high)) = studio_ground(state, x, z) else {
                continue;
            };
            let trees = state
                .world()
                .trees()
                .filter(|tree| {
                    let root = tree.root();
                    root.x().abs_diff(x) <= 7 && root.z().abs_diff(z) <= 7
                })
                .count();
            let relief = high - low;
            let score = (relief > 6, trees, relief, dx.abs() + dz.abs());
            if best.as_ref().is_none_or(|(previous, _)| score < *previous) {
                best = Some((score, VoxelCoord::new(x, high + 2, z)));
            }
        }
    }
    best.map(|(_, origin)| origin)
        .ok_or_else(|| "no generated terrain for asset studio".to_owned())
}

/// Include the terrace and the preset camera apron in the sampled footprint.
fn studio_ground(state: &AppState, x: i64, z: i64) -> Option<(i64, i64)> {
    let mut low = i64::MAX;
    let mut high = i64::MIN;
    for ox in -5..=5 {
        for oz in -5..=5 {
            let y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE).rev().find(|&y| {
                state
                    .world()
                    .block_at(VoxelCoord::new(x + ox, y, z + oz))
                    .is_some_and(|block| block.is_natural_ground())
            })?;
            low = low.min(y);
            high = high.max(y);
        }
    }
    Some((low, high))
}

fn expand_neighborhood(registries: &Registries, state: &mut AppState) -> Result<(), String> {
    if let Some(plan) =
        validate_generate_player_neighborhood(registries, state).map_err(|e| e.to_string())?
    {
        plan.commit(state).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn nearby_chunks(state: &AppState, origin: VoxelCoord, radius: i64) -> Vec<ChunkCoord> {
    let center = ChunkCoord::containing(origin);
    let mut chunks = Vec::new();
    for x in center.x().saturating_sub(radius)..=center.x().saturating_add(radius) {
        for z in center.z().saturating_sub(radius)..=center.z().saturating_add(radius) {
            let coord = ChunkCoord::new(x, z);
            if state.world().get_chunk(coord).is_some() {
                chunks.push(coord);
            }
        }
    }
    chunks
}

fn saved_world(
    registries: &Registries,
    path: &Path,
    radius: i64,
) -> Result<(AppState, VoxelCoord, Vec<ChunkCoord>), String> {
    let state = crate::save_loading::load_save(registries, path)?;
    let player = state
        .logistics()
        .player()
        .ok_or("save has no admitted player to anchor the preview")?;
    let origin = player.position();
    let chunks = nearby_chunks(&state, origin, radius);
    if chunks.is_empty() {
        return Err("save contains no generated columns near the player".to_owned());
    }
    Ok((state, origin, chunks))
}

fn preview_tick(registries: &Registries, state: &AppState, options: &Options) -> SimulationTick {
    if options.load.is_some() {
        let tick = state.tick();
        let calendar = registries.core().calendar();
        if let Some(season) = options.season {
            let day = calendar.ticks_per_day();
            let hour = options
                .hour
                .unwrap_or((tick.value() % day) as f32 / day as f32 * 24.0);
            return display_tick(registries, season, hour);
        }
        if let Some(hour) = options.hour {
            let day = calendar.ticks_per_day();
            let offset = ((hour / 24.0).clamp(0.0, 0.9999) * day as f32) as u64;
            return SimulationTick::new((tick.value() / day * day).saturating_add(offset));
        }
        tick
    } else {
        display_tick(
            registries,
            options.season.unwrap_or(Season::Summer),
            options.hour.unwrap_or(4.0),
        )
    }
}

fn place_model(mesh: Arc<SectionMesh>) -> Option<Placed> {
    let (min, max) = mesh_bounds(&mesh)?;
    Some(Placed { min, max, mesh })
}

fn mesh_bounds(mesh: &SectionMesh) -> Option<([f32; 3], [f32; 3])> {
    let mut positions = mesh
        .opaque()
        .vertices()
        .iter()
        .chain(mesh.cutout().vertices())
        .chain(mesh.water().vertices())
        .map(|vertex| vertex.position());
    let first = positions.next()?;
    let mut min = first;
    let mut max = first;
    for position in positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(position[axis]);
            max[axis] = max[axis].max(position[axis]);
        }
    }
    Some((min, max))
}

fn generate_chunk(
    registries: &Registries,
    state: &mut AppState,
    seed: WorldGenerationSeed,
    chunk: ChunkCoord,
) -> Result<(), String> {
    if state.world().get_chunk(chunk).is_some() {
        return Ok(());
    }
    validate_generate_natural_chunk(registries, state, seed, chunk, BLOCK_STATE_STONE)
        .map_err(|error| format!("terrain generation failed at {chunk:?}: {error}"))?
        .commit(state)
        .map(|_| ())
        .map_err(|error| format!("terrain commit failed at {chunk:?}: {error}"))
}

/// First tick of the requested season's middle day, advanced to the requested hour after dawn.
fn display_tick(registries: &Registries, season: Season, hour: f32) -> SimulationTick {
    let calendar = registries.core().calendar();
    let day = calendar.ticks_per_day();
    let days: Vec<u64> = (0..2_000_u64)
        .filter(|&index| calendar.season_at(SimulationTick::new(index * day)) == season)
        .take_while({
            let mut previous = None;
            move |&index| {
                let contiguous = previous.is_none_or(|last| index == last + 1);
                previous = Some(index);
                contiguous
            }
        })
        .collect();
    let middle = days.get(days.len() / 2).copied().unwrap_or(0);
    let offset = ((hour / 24.0).clamp(0.0, 0.9999) * day as f32) as u64;
    SimulationTick::new(middle * day + offset)
}

/// Deterministic-order parallel map; empty results are dropped.
fn parallel_map<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> Option<R> + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(index) else { break };
                    if let Some(result) = work(item) {
                        local.push((index, result));
                    }
                }
                results
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend(local);
            });
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}
