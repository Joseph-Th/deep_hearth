//! World-model projection and explicit, non-simulation model galleries.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::commodities::commodity;
use super::infrastructure::{energy, storage, vessel};
use super::machinery::machine_with_motion;
use super::model::{Model, P, Paint};
use super::vertex::SectionMesh;
use super::world_objects::{Projection, StructureAppearance, structure};
use super::{mesh_kobold, mesh_tool};
use crate::content::*;
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::energy::{EnergyStoreDefinitionId, EnergyStoreId};
use crate::equipment::{EquipmentDefinitionId, EquipmentId};
use crate::fluid::FluidStoreId;
use crate::inventory::{StockpileId, StorageDefinitionId};
use crate::kobolds::{KoboldRole, current_temple_caste_positions, opening_kobold_positions};
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::StructuralElementId;
use crate::surface::SurfaceResourceId;
use crate::texture::BakedTextureArray;
use crate::world::{ChunkCoord, has_open_sky, temple_residents_at};

const ROLES: [KoboldRole; 4] = [
    KoboldRole::Scout,
    KoboldRole::Watchman,
    KoboldRole::TempleWarden,
    KoboldRole::TempleArchivist,
];

pub(super) fn relative(position: VoxelCoord, origin: VoxelCoord) -> P {
    let p = [position.x(), position.y(), position.z()];
    let o = [origin.x(), origin.y(), origin.z()];
    std::array::from_fn(|i| (i128::from(p[i]) - i128::from(o[i])) as f32)
}

fn resident(
    registries: &Registries,
    state: &AppState,
    position: VoxelCoord,
    origin: VoxelCoord,
    role: KoboldRole,
) -> ModelInput {
    let mut anchor = relative(position, origin);
    if role == KoboldRole::TempleArchivist {
        anchor[0] += 1.0;
    } else {
        anchor[0] += 0.5;
        anchor[2] += 0.5;
    }
    let light = if has_open_sky(registries, state, position) {
        1.0
    } else {
        0.0
    };
    ModelInput::Resident {
        role,
        anchor,
        light,
    }
}

/// Exact, inexpensive inputs to the existing model factories. Observe them
/// instead of generating large vertex/index buffers just to compare meshes.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ModelInput {
    Resident {
        role: KoboldRole,
        anchor: P,
        light: f32,
    },
    Structure {
        appearance: StructureAppearance,
        anchor: P,
        size: P,
        light: f32,
    },
    Storage {
        definition: StorageDefinitionId,
        anchor: P,
        light: f32,
    },
    Commodity {
        key: CommodityKey,
        mass: Mass,
        anchor: P,
        yaw: f32,
        light: f32,
    },
    Energy {
        definition: EnergyStoreDefinitionId,
        anchor: P,
        light: f32,
        charged: bool,
        speed: f32,
    },
    Vessel {
        anchor: P,
        light: f32,
        capacity: f32,
        fill: f32,
    },
    Equipment {
        definition: EquipmentDefinitionId,
        position: P,
        light: f32,
        operating: bool,
    },
}

impl ModelInput {
    fn mesh(self, registries: &Registries, textures: &BakedTextureArray) -> Option<SectionMesh> {
        match self {
            Self::Resident {
                role,
                anchor,
                light,
            } => Some(mesh_kobold(role, anchor, 0.0, light)),
            Self::Structure {
                appearance,
                anchor,
                size,
                light,
            } => Some(structure(textures, appearance, anchor, size, light)),
            Self::Storage {
                definition,
                anchor,
                light,
            } => storage(textures, definition, anchor, 0.0, light),
            Self::Commodity {
                key,
                mass,
                anchor,
                yaw,
                light,
            } => commodity(registries, textures, key, mass, anchor, yaw, light),
            Self::Energy {
                definition,
                anchor,
                light,
                charged,
                speed,
            } => energy(textures, definition, anchor, 0.0, light, charged, speed),
            Self::Vessel {
                anchor,
                light,
                capacity,
                fill,
            } => Some(vessel(textures, anchor, light, capacity, fill)),
            Self::Equipment {
                definition,
                position: [x, y, z],
                light,
                operating,
            } => {
                if let Some(mut mesh) =
                    mesh_tool(registries, textures, definition, [0.0; 3], 0.0, light)
                {
                    mesh.pass_mut(false)
                        .place_flat([x + 0.5, y + 0.025, z + 0.5]);
                    Some(mesh)
                } else {
                    machine_with_motion(
                        registries,
                        textures,
                        definition,
                        [x + 0.5, y, z + 0.5],
                        0.0,
                        light,
                        if operating { 1.0 } else { 0.0 },
                    )
                }
            }
        }
    }
}

/// Stable physical identity plus a submodel slot. Observation order remains
/// the draw order; the cache never iterates its map to determine that order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ModelKey {
    OpeningResident(usize),
    TempleResident(ChunkCoord, usize),
    Structure(StructuralElementId),
    Storage(StockpileId),
    StockpileCommodity(StockpileId, usize),
    Energy(EnergyStoreId),
    Vessel(FluidStoreId),
    Resource(SurfaceResourceId),
    Equipment(EquipmentId),
}

pub(super) type ObservedModel = (ModelKey, ModelInput);

type CachedModel = (ModelInput, Option<Arc<SectionMesh>>);

/// Disposable renderer-neutral model inputs for one drawable window. Recreate
/// this observation when changing the registry/texture bake or replacing a save.
#[derive(Default)]
pub struct WorldModelVisualState {
    inputs: Vec<ObservedModel>,
    scratch: Vec<ObservedModel>,
    geometry: BTreeMap<ModelKey, CachedModel>,
}

impl WorldModelVisualState {
    /// Observe the precise current model inputs, retaining allocations and
    /// reporting only an actual change to their ordered values.
    pub fn refresh(
        &mut self,
        registries: &Registries,
        state: &AppState,
        chunks: &[ChunkCoord],
        origin: VoxelCoord,
    ) -> bool {
        self.scratch.clear();
        observe_models(registries, state, chunks, origin, &mut self.scratch);
        if self.inputs == self.scratch {
            return false;
        }
        std::mem::swap(&mut self.inputs, &mut self.scratch);
        true
    }

    /// Retain exact geometry for each unchanged physical model, even if an
    /// insertion or removal shifts its position in the ordered draw list.
    /// Removed models leave the cache; repeated keys in a window share geometry.
    pub fn shared_meshes(
        &mut self,
        registries: &Registries,
        textures: &BakedTextureArray,
    ) -> Vec<Arc<SectionMesh>> {
        let mut next = BTreeMap::new();
        let mut meshes = Vec::with_capacity(self.inputs.len());
        for &(key, input) in &self.inputs {
            let (_, mesh) = next.entry(key).or_insert_with(|| {
                self.geometry
                    .remove(&key)
                    .filter(|(previous, _)| *previous == input)
                    .unwrap_or_else(|| (input, input.mesh(registries, textures).map(Arc::new)))
            });
            if let Some(mesh) = mesh {
                meshes.push(Arc::clone(mesh));
            }
        }
        self.geometry = next;
        meshes
    }

    /// Build geometry from the retained observations using the same authored
    /// factories as ordinary stateless projection.
    #[must_use]
    pub fn mesh(&self, registries: &Registries, textures: &BakedTextureArray) -> Vec<SectionMesh> {
        self.inputs
            .iter()
            .copied()
            .filter_map(|(_, input)| input.mesh(registries, textures))
            .collect()
    }
}

/// Render the actual resident positions and stationary equipment
/// in already generated columns. Free-camera presentation, not player knowledge.
#[must_use]
pub fn mesh_world_models(
    registries: &Registries,
    textures: &BakedTextureArray,
    state: &AppState,
    chunks: &[ChunkCoord],
    origin: VoxelCoord,
) -> Vec<SectionMesh> {
    let mut visual = WorldModelVisualState::default();
    visual.refresh(registries, state, chunks, origin);
    visual.mesh(registries, textures)
}

fn observe_models(
    registries: &Registries,
    state: &AppState,
    chunks: &[ChunkCoord],
    origin: VoxelCoord,
    models: &mut Vec<ObservedModel>,
) {
    if let Some(positions) = opening_kobold_positions(state) {
        for (slot, (role, p)) in ROLES[..2].iter().copied().zip(positions).enumerate() {
            if chunks.contains(&ChunkCoord::containing(p)) {
                models.push((
                    ModelKey::OpeningResident(slot),
                    resident(registries, state, p, origin, role),
                ));
            }
        }
    }
    for &chunk in chunks {
        let (Some(x), Some(z)) = (chunk.world_min_x(), chunk.world_min_z()) else {
            continue;
        };
        let Some(homes) = temple_residents_at(registries, state, VoxelCoord::new(x, 0, z)) else {
            continue;
        };
        let Some(positions) = current_temple_caste_positions(registries, state, homes) else {
            continue;
        };
        for (slot, (role, p)) in ROLES[2..].iter().copied().zip(positions).enumerate() {
            if chunks.contains(&ChunkCoord::containing(p)) {
                models.push((
                    ModelKey::TempleResident(chunk, slot),
                    resident(registries, state, p, origin, role),
                ));
            }
        }
    }
    Projection {
        registries,
        state,
        chunks,
        origin,
    }
    .append(models);
    append_equipment(registries, state, chunks, origin, models);
}

fn operating_equipment(
    state: &AppState,
) -> std::collections::BTreeSet<crate::equipment::EquipmentId> {
    let mut operating = std::collections::BTreeSet::new();
    for job in state.production().jobs().filter(|job| !job.is_suspended()) {
        if let Some(provider) = job.equipment_provider() {
            operating.insert(provider.equipment());
        }
    }
    match state.player_work().active() {
        Some(crate::labor::PlayerWork::ManualPower { work }) => {
            operating.insert(work.equipment());
        }
        Some(crate::labor::PlayerWork::Prospecting { work }) => {
            operating.extend(work.equipment());
        }
        _ => {}
    }
    operating
}

fn append_equipment(
    registries: &Registries,
    state: &AppState,
    chunks: &[ChunkCoord],
    origin: VoxelCoord,
    models: &mut Vec<ObservedModel>,
) {
    let operating = operating_equipment(state);
    for (id, p) in state.logistics().equipment_locations_in_chunks(chunks) {
        let Some(record) = state.equipment().get_equipment(id) else {
            continue;
        };
        let light = if has_open_sky(registries, state, p) {
            1.0
        } else {
            0.0
        };
        models.push((
            ModelKey::Equipment(id),
            ModelInput::Equipment {
                definition: record.definition(),
                position: relative(p, origin),
                light,
                operating: operating.contains(&id),
            },
        ));
    }
}

/// Renderer-neutral point-light presentation, not authoritative visibility.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelLight {
    pub position: [f32; 3],
    pub level: u8,
    /// Only a real combustion store (or explicit gallery sample) produces smoke.
    pub combustion: bool,
    /// Source-local horizontal airflow in presentation units; zero when sheltered.
    pub wind: [f32; 2],
}

/// Use the existing finite-energy light projection, ordered by descending
/// current strength and then stable store identity. Galleries have one explicit
/// sample light at the authored campfire display position.
#[must_use]
pub fn model_lights(
    registries: &Registries,
    state: &AppState,
    chunks: &[ChunkCoord],
    origin: VoxelCoord,
    gallery: Option<ModelGallery>,
) -> Vec<ModelLight> {
    if let Some(kind) = gallery {
        return super::object_gallery::fire_sample(registries, kind)
            .map(|mut position| {
                position[1] += 0.29;
                ModelLight {
                    position,
                    level: 7,
                    combustion: true,
                    wind: [0.45, 0.0],
                }
            })
            .into_iter()
            .collect();
    }
    let mut sources =
        crate::energy::project_local_light_sources_in_chunks(registries, state, chunks);
    sources.sort_by_key(|source| (std::cmp::Reverse(source.level()), source.store()));
    sources
        .into_iter()
        .take(512)
        .map(|source| {
            let [x, y, z] = relative(source.position(), origin);
            ModelLight {
                position: [x + 0.5, y + 0.29, z + 0.5],
                level: source.level(),
                wind: smoke_wind(registries, state, source.position()),
                combustion: state
                    .energy()
                    .get_store(source.store())
                    .and_then(|record| registries.energy().get_store(record.definition()))
                    .is_some_and(|definition| definition.combustion_profile().is_some()),
            }
        })
        .collect()
}

/// The world's actual airflow query includes shelter and upwind obstruction.
fn smoke_wind(registries: &Registries, state: &AppState, position: VoxelCoord) -> [f32; 2] {
    use crate::world::{WindCondition, WindDirection, local_airflow_at};
    let Some(weather) = local_airflow_at(registries, state, position, state.tick()) else {
        return [0.0; 2];
    };
    let speed = match weather.wind() {
        WindCondition::Calm => 0.0,
        WindCondition::Breeze => 0.65,
        WindCondition::Gusting => 1.65,
    };
    match weather.wind_direction() {
        Some(WindDirection::East) => [speed, 0.0],
        Some(WindDirection::West) => [-speed, 0.0],
        Some(WindDirection::North) => [0.0, -speed],
        Some(WindDirection::South) => [0.0, speed],
        None => [0.0; 2],
    }
}

/// Explicit asset review, never an inventory grant or actor spawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelGallery {
    Kobolds,
    Tools,
    Variants,
    /// Zero-based page of stationary workshop equipment.
    Machines(u8),
    Storage(u8),
    Energy(u8),
    Materials(u8),
    Structures,
    Utilities,
}

impl ModelGallery {
    /// Reject a gallery page outside the authored catalog.
    #[must_use]
    pub fn valid_page(self, registries: &Registries) -> bool {
        use super::object_gallery::{MATERIAL_PAGE_SIZE, PAGE_SIZE};
        match self {
            Self::Storage(page) => {
                usize::from(page) * PAGE_SIZE < registries.storage().definitions().count()
            }
            Self::Energy(page) => {
                usize::from(page) * PAGE_SIZE < registries.energy().definitions().count()
            }
            Self::Materials(page) => {
                usize::from(page) * MATERIAL_PAGE_SIZE
                    < registries.materials().commodities().count()
            }
            Self::Machines(page) => {
                usize::from(page) * PAGE_SIZE < machine_definitions(registries).count()
            }
            _ => true,
        }
    }
}

/// Terrain-studio presentation meshes on stone terraces and timber stands.
/// Models use the same production geometry as the generated-world projection.
#[must_use]
pub fn mesh_model_gallery(
    registries: &Registries,
    textures: &BakedTextureArray,
    gallery: ModelGallery,
) -> Vec<SectionMesh> {
    let mut result = Vec::new();
    let mut stage = Model::new([0.0; 3], 0.0, [1.0; 3], 1.0);
    let plinth = super::infrastructure::pigment(textures, TEXTURE_STONE);
    studio_terrace(&mut stage, textures, plinth);
    match gallery {
        ModelGallery::Kobolds => {
            for (i, role) in ROLES.into_iter().enumerate() {
                let x = 2.25 - i as f32 * 1.5;
                studio_pedestal(&mut stage, [x, 0.16, 0.0], [0.64, 0.65], plinth);
                result.push(mesh_kobold(role, [x, 0.16, 0.0], 0.22, 1.0));
            }
        }
        ModelGallery::Machines(page) => {
            machine_gallery(registries, textures, page, &mut stage, plinth, &mut result);
        }
        ModelGallery::Storage(_)
        | ModelGallery::Energy(_)
        | ModelGallery::Materials(_)
        | ModelGallery::Structures
        | ModelGallery::Utilities => {
            result.extend(super::object_gallery::gallery(
                registries, textures, gallery, &mut stage, plinth,
            ));
        }
        ModelGallery::Tools | ModelGallery::Variants => {
            let ids = if gallery == ModelGallery::Tools {
                [
                    EQUIPMENT_STONE_PICK,
                    EQUIPMENT_STONE_QUARRY_PICK,
                    EQUIPMENT_STONE_GEOLOGICAL_HAMMER,
                    EQUIPMENT_STONE_WOODWORKING_ADZE,
                    EQUIPMENT_STONE_DIGGING_SHOVEL,
                    EQUIPMENT_FLINT_WOODWORKING_KNIFE,
                    EQUIPMENT_COPPER_HAND_SAW,
                    EQUIPMENT_COPPER_STONE_CHISEL,
                    EQUIPMENT_WOODEN_CLUB,
                ]
            } else {
                [
                    EQUIPMENT_COPPER_REINFORCED_PICK,
                    EQUIPMENT_IRON_PICK,
                    EQUIPMENT_COPPER_REINFORCED_STONE_QUARRY_PICK,
                    EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER,
                    EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE,
                    EQUIPMENT_STONE_COBBING_HAMMER,
                    EQUIPMENT_STONE_HAND_CRANK,
                    EQUIPMENT_COPPER_REINFORCED_HAND_CRANK,
                    EQUIPMENT_STONE_SPEAR,
                ]
            };
            for (i, id) in ids.into_iter().enumerate() {
                let row = i / 5;
                let x = if row == 0 {
                    2.2 - (i % 5) as f32 * 1.1
                } else {
                    1.65 - (i % 5) as f32 * 1.1
                };
                let z = row as f32 * 1.05;
                let height = if row == 0 { 0.18 } else { 1.16 };
                studio_pedestal(&mut stage, [x, height, z], [0.48, 0.44], plinth);
                if let Some(mesh) = mesh_tool(
                    registries,
                    textures,
                    id,
                    [x, height, z],
                    if matches!(
                        id,
                        EQUIPMENT_STONE_WOODWORKING_ADZE
                            | EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE
                    ) {
                        0.88
                    } else {
                        0.20
                    },
                    1.0,
                ) {
                    result.push(mesh);
                }
            }
        }
    }
    let mut mesh = SectionMesh::default();
    mesh.pass_mut(false).append(stage.mesh);
    result.push(mesh);
    result
}

/// Grounded, open-air masonry court; every display shares this set.
fn studio_terrace(stage: &mut Model, textures: &BakedTextureArray, stone: Paint) {
    let timber = super::infrastructure::pigment(textures, TEXTURE_WOOD_SIDE);
    let earth = super::infrastructure::pigment(textures, TEXTURE_CLAY_EARTH);
    // The buried foundation reaches uneven ground. Packed earth fills the
    // court between the flagstone apron and retaining walls.
    stage.box_part([0.0, -4.12, 0.8], [4.8, 4.0, 3.65], stone.tint(0.58));
    for row in 0..8 {
        for col in 0..12 {
            let x = -4.4 + col as f32 * 0.8;
            let z = -2.4 + row as f32 * 0.9;
            let tone = 0.68 + ((col * 17 + row * 7) % 5) as f32 * 0.04;
            let paved = col == 0 || col == 11 || row == 0 || row == 7;
            let (paint, half) = if paved {
                (stone.tint(tone), [0.392, 0.06, 0.442])
            } else {
                (earth.tint(tone), [0.4, 0.06, 0.45])
            };
            stage.box_part([x, -0.06, z], half, paint);
        }
    }
    // Low retaining walls frame the court while leaving the real landscape open.
    for side in [-1.0, 1.0] {
        for i in 0..8 {
            let z = -2.4 + i as f32 * 0.9;
            let y = 0.13 + (i % 3) as f32 * 0.025;
            stage.box_part([side * 4.65, y, z], [0.20, y, 0.435], stone.tint(0.86));
        }
        for z in [-2.65, 0.8, 4.25] {
            stage.box_part([side * 4.65, 0.55, z], [0.10, 0.55, 0.10], timber);
        }
        stage.box_part([side * 4.65, 0.73, 0.8], [0.065, 0.065, 3.45], timber);
    }
    for i in 0..12 {
        let x = -4.4 + i as f32 * 0.8;
        stage.box_part([x, 0.16, 4.28], [0.39, 0.16, 0.21], stone.tint(0.87));
    }
    // Timber entrance steps and rail ends establish the scene as a workshop
    // yard rather than a floating gallery.
    for i in 0..3 {
        let y = -0.13 - i as f32 * 0.15;
        let z = -2.9 - i as f32 * 0.29;
        stage.box_part([0.0, y - 0.08, z], [1.35, 0.08, 0.18], timber);
    }
}

pub(super) fn studio_pedestal(stage: &mut Model, at: P, half: [f32; 2], stone: Paint) {
    let [x, height, z] = at;
    let [w, d] = half;
    if height <= 0.2 {
        stage.box_part([x, height * 0.5, z], [w, height * 0.5, d], stone);
        return;
    }
    // High rear displays are timber benches with open space beneath their tops.
    let timber = Paint::color([0.24, 0.14, 0.065]);
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            stage.box_part(
                [x + sx * w * 0.78, (height - 0.1) * 0.5, z + sz * d * 0.78],
                [0.065, (height - 0.1) * 0.5, 0.065],
                timber,
            );
        }
    }
    stage.box_part([x, height - 0.05, z], [w, 0.05, d], timber.tint(1.3));
    stage.box_part(
        [x, height * 0.37, z],
        [w * 0.85, 0.035, d * 0.80],
        timber.tint(0.8),
    );
}

fn machine_definitions(
    registries: &Registries,
) -> impl Iterator<Item = crate::equipment::EquipmentDefinitionId> + '_ {
    registries
        .equipment()
        .definitions()
        .map(|definition| definition.id())
        .filter(|id| !super::tools::has_tool_model(*id))
}

fn machine_gallery(
    registries: &Registries,
    textures: &BakedTextureArray,
    page: u8,
    stage: &mut Model,
    plinth: Paint,
    result: &mut Vec<SectionMesh>,
) {
    use super::object_gallery::PAGE_SIZE;
    for (i, id) in machine_definitions(registries)
        .skip(usize::from(page) * PAGE_SIZE)
        .take(PAGE_SIZE)
        .enumerate()
    {
        let x = 3.15 - (i % 4) as f32 * 2.1;
        let z = (i / 4) as f32 * 2.2;
        let height = if i < 4 { 0.18 } else { 0.75 };
        studio_pedestal(stage, [x, height, z], [1.01, 0.99], plinth);
        if let Some(mesh) =
            machine_with_motion(registries, textures, id, [x, height, z], 0.32, 1.0, 0.65)
        {
            result.push(mesh);
        }
    }
}
