//! Owner tests for renderer-neutral section and tree meshing.

use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::AppState;
use crate::core::time::{Season, SimulationTick};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::texture::BakedTextureArray;
use crate::world::{
    BlockStateId, ChunkCoord, SECTION_SIDE, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_natural_chunk,
};

use super::*;

const SEED: WorldGenerationSeed = WorldGenerationSeed::new(0x4D45_5348_4552);

fn generated(chunks: &[ChunkCoord]) -> (Registries, AppState) {
    let registries = build_registries();
    let mut state = AppState::new();
    for &chunk in chunks {
        validate_generate_natural_chunk(&registries, &state, SEED, chunk, BLOCK_STATE_STONE)
            .unwrap_or_else(|error| panic!("generation failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("generation commit failed: {error}"));
    }
    (registries, state)
}

fn neighborhood() -> Vec<ChunkCoord> {
    (-1..=1)
        .flat_map(|x| (-1..=1).map(move |z| ChunkCoord::new(x, z)))
        .collect()
}

fn section_ys(state: &AppState, chunk: ChunkCoord) -> Vec<i64> {
    state
        .world()
        .get_chunk(chunk)
        .map(|column| column.sections().map(|section| section.y()).collect())
        .unwrap_or_default()
}

fn opaque(registries: &Registries, state: &AppState, cell: VoxelCoord) -> bool {
    if cell.y() < crate::world::WORLD_MIN_Y {
        return true;
    }
    state
        .world()
        .block_at(cell)
        .and_then(|block| registries.world().block_for_state(block))
        .is_some_and(|block| block.is_opaque())
}

/// Brute-force count of opaque-cell faces that touch a non-opaque neighbor.
fn exposed_faces(registries: &Registries, state: &AppState, chunk: ChunkCoord, y: i64) -> usize {
    let side = SECTION_SIDE as i64;
    let (min_x, min_z, min_y) = (chunk.x() * side, chunk.z() * side, y * side);
    let mut faces = 0;
    for x in min_x..min_x + side {
        for y in min_y..min_y + side {
            for z in min_z..min_z + side {
                if !opaque(registries, state, VoxelCoord::new(x, y, z)) {
                    continue;
                }
                faces += [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ]
                .into_iter()
                .filter(|(dx, dy, dz)| {
                    !opaque(registries, state, VoxelCoord::new(x + dx, y + dy, z + dz))
                })
                .count();
            }
        }
    }
    faces
}

/// The first four vertices retain each source face's lattice corners;
/// a natural patch then adds four edge midpoints and a center.
fn source_faces(mesh: &SurfaceMesh) -> impl Iterator<Item = &[SurfaceVertex]> {
    let mut remaining = mesh.vertices();
    std::iter::from_fn(move || {
        let first = remaining.first()?;
        let count = if first.texture_key() != first.secondary_texture_key() {
            9
        } else {
            4
        };
        let (face, rest) = remaining.split_at(count);
        remaining = rest;
        Some(face)
    })
}

fn source_quads(mesh: &SurfaceMesh) -> impl Iterator<Item = &[SurfaceVertex; 4]> {
    source_faces(mesh).map(|face| face[..4].try_into().unwrap())
}

/// Lattice-face area before the bounded presentation displacement.
fn covered_area(mesh: &SurfaceMesh) -> f32 {
    source_quads(mesh)
        .map(|quad| {
            let [a, b, _, d] = quad.map(|v| v.position().map(f32::round));
            let edge = |p: [f32; 3], q: [f32; 3]| {
                ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
            };
            edge(a, b) * edge(a, d)
        })
        .sum()
}

fn upward_lattice_face(quad: &[SurfaceVertex; 4]) -> bool {
    let [a, b, c, d] = quad.map(|v| v.position().map(f32::round));
    b[1] == a[1]
        && c[1] == a[1]
        && d[1] == a[1]
        && (b[2] - a[2]) * (d[0] - a[0]) - (b[0] - a[0]) * (d[2] - a[2]) > 0.0
}

#[test]
fn natural_terrain_shares_shape_and_material_across_chunk_seams() {
    let (registries, state) = generated(&neighborhood());
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let soil_key = textures
        .get_descriptor(crate::content::TEXTURE_CLAY_EARTH)
        .unwrap()
        .gpu_key();
    let rock_key = textures
        .get_descriptor(crate::content::TEXTURE_HOST_ROCK)
        .unwrap()
        .gpu_key();
    let mut corners =
        std::collections::BTreeMap::<[i32; 3], (usize, [f32; 3], [f32; 2], f32)>::new();
    let mut edges = std::collections::BTreeMap::new();
    let mut shared_edges = 0;
    let mut shared = 0;
    let mut blended = 0;
    for (side, chunk) in [ChunkCoord::new(0, 0), ChunkCoord::new(1, 0)]
        .into_iter()
        .enumerate()
    {
        for y in section_ys(&state, chunk) {
            let mesh = mesher.mesh_section(state.world(), chunk, y, VoxelCoord::new(0, 0, 0));
            let rebased = mesher.mesh_section(state.world(), chunk, y, VoxelCoord::new(16, -8, 32));
            assert_eq!(
                mesh.opaque().vertices().len(),
                rebased.opaque().vertices().len()
            );
            for face in source_faces(mesh.opaque()).filter(|face| face.len() == 9) {
                for i in 0..4 {
                    let a = face[i].position().map(|v| v.round() as i32);
                    let b = face[(i + 1) % 4].position().map(|v| v.round() as i32);
                    if a[0] != SECTION_SIDE as i32 || b[0] != SECTION_SIDE as i32 {
                        continue;
                    }
                    let key = if a < b { [a, b] } else { [b, a] };
                    let mid = face[4 + i];
                    if let Some(&(other_side, position, uv, light, ao)) = edges.get(&key) {
                        assert_eq!(mid.position(), position);
                        assert_eq!(mid.uv(), uv);
                        assert_eq!(mid.light(), light);
                        assert_eq!(mid.ambient_occlusion(), ao);
                        if side != other_side {
                            shared_edges += 1;
                        }
                    } else {
                        edges.insert(
                            key,
                            (
                                side,
                                mid.position(),
                                mid.uv(),
                                mid.light(),
                                mid.ambient_occlusion(),
                            ),
                        );
                    }
                }
            }
            for (vertex, shifted) in source_quads(mesh.opaque())
                .flatten()
                .zip(source_quads(rebased.opaque()).flatten())
            {
                let key = vertex.texture_key();
                if key != soil_key && key != rock_key {
                    continue;
                }
                let weight = if key == soil_key {
                    1.0 - vertex.secondary_weight()
                } else {
                    vertex.secondary_weight()
                };
                assert!((0.0..=1.0).contains(&weight));
                let [fraction, moisture] = vertex.uv();
                assert!((fraction - weight).abs() < 0.0001);
                assert!((0.0..=1.0).contains(&moisture));
                assert_eq!(
                    vertex.uv(),
                    shifted.uv(),
                    "material inputs must not move on rebase"
                );
                assert_eq!(
                    vertex.tint(),
                    [1.0; 4],
                    "procedural pigment owns the natural surface color"
                );
                if weight > 0.0 && weight < 1.0 {
                    blended += 1;
                }
                let pos = vertex.position();
                // Edge and center vertices are checked separately below; only
                // the source corners round back to their original lattice point.
                let corner = pos.map(|v| v.round() as i32);
                if corner[0] != SECTION_SIDE as i32 {
                    continue;
                }
                if let Some(&(prior_side, prior_pos, prior_uv, prior_weight)) = corners.get(&corner)
                {
                    assert_eq!(pos, prior_pos);
                    assert_eq!(vertex.uv(), prior_uv);
                    assert!((weight - prior_weight).abs() < 0.0001_f32);
                    if side != prior_side {
                        shared += 1;
                    }
                } else {
                    corners.insert(corner, (side, pos, vertex.uv(), weight));
                }
            }
        }
    }
    assert!(
        shared_edges > 0,
        "curved edge samples must coincide across section boundaries"
    );
    assert!(
        shared > 0,
        "both chunks must contribute shared terrain corners"
    );
    assert!(
        blended > 0,
        "natural terrain must contain material transitions"
    );
}

#[test]
fn landscape_cover_is_deterministic_bounded_and_preserves_the_base_mesh() {
    let (registries, state) = generated(&neighborhood());
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let origin = VoxelCoord::new(0, 0, 0);
    let tick = tick_in(&registries, Season::Summer);
    let mut details = 0;
    for chunk in neighborhood() {
        for y in section_ys(&state, chunk) {
            let mut bare = mesher.mesh_section(state.world(), chunk, y, origin);
            let springs = water::springs(&state, chunk, y);
            let centers: std::collections::BTreeSet<_> = ground::upward_patches(&bare, origin)
                .filter(|(cell, _, _)| springs.contains_key(cell))
                .map(|(_, start, _)| start + 8)
                .collect();
            let original_mesh = bare.clone();
            water::shape_basins(&mut bare, origin, &springs);
            for (i, (before, after)) in original_mesh
                .opaque()
                .vertices()
                .iter()
                .zip(bare.opaque().vertices())
                .enumerate()
            {
                if !centers.contains(&i) {
                    assert_eq!(before, after);
                } else {
                    assert!(after.position()[1] <= before.position()[1]);
                }
            }
            let decorated = mesher.mesh_landscape_section(&state, chunk, y, origin, tick);
            let opaque = decorated.opaque();
            let original = bare.opaque().vertices().len();
            assert_eq!(&opaque.vertices()[..original], bare.opaque().vertices());
            assert_eq!(
                &opaque.indices()[..bare.opaque().indices().len()],
                bare.opaque().indices()
            );
            assert_eq!(decorated.cutout(), bare.cutout());
            let detail = &opaque.vertices()[original..];
            if detail.is_empty() {
                continue;
            }
            details += detail.len();
            assert_eq!(
                decorated,
                mesher.mesh_landscape_section(&state, chunk, y, origin, tick)
            );
            let sites = forage::sites(&state, chunk);
            let cosmetic = ground::mesh_cover(
                &bare,
                origin,
                &registries,
                &state,
                tick,
                &springs,
                &sites,
                wind::Wind::for_chunk(&registries, state.world(), chunk, tick),
            );
            assert_eq!(&detail[..cosmetic.vertices().len()], cosmetic.vertices());
            assert!(
                cosmetic
                    .vertices()
                    .iter()
                    .all(|v| (0.72..=1.0001).contains(&v.light()[0]))
            );
            for vertex in detail {
                assert_eq!(vertex.texture_key(), u32::MAX);
                assert_eq!(vertex.secondary_texture_key(), u32::MAX);
                assert!(vertex.position().into_iter().all(f32::is_finite));
                assert!((0.0..=1.0001).contains(&vertex.light()[0]));
                let min = [
                    chunk.x() * SECTION_SIDE as i64,
                    y * SECTION_SIDE as i64,
                    chunk.z() * SECTION_SIDE as i64,
                ];
                for (position, minimum) in vertex.position().into_iter().zip(min) {
                    assert!(
                        (minimum as f32 - 1.0..=minimum as f32 + SECTION_SIDE as f32 + 1.0)
                            .contains(&position)
                    );
                }
            }
            assert!(
                opaque
                    .indices()
                    .iter()
                    .all(|&i| (i as usize) < opaque.vertices().len())
            );
        }
    }
    assert!(details > 0, "natural ground must contain cosmetic cover");
}

#[test]
fn forage_geometry_tracks_seeded_crops_and_senescence() {
    use crate::content::{
        MATERIAL_BERRIES, MATERIAL_EDIBLE_FUNGI, MATERIAL_GRAIN, MATERIAL_LEGUMES,
        MATERIAL_WILD_NUTS, MATERIAL_WILD_TUBERS,
    };
    use crate::surface::SurfaceResourceKind;
    use crate::world::{HabitatKind, apply_natural_forage_cycle, generate_natural_world_start};

    let registries = build_registries();
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let seed = WorldGenerationSeed::new(1);
    let mut seen = [false; 6];
    for habitat in [
        HabitatKind::DampGrove,
        HabitatKind::DryScrub,
        HabitatKind::MixedWoodland,
    ] {
        let (mut state, origin) =
            generate_natural_world_start(&registries, seed, Some(habitat)).unwrap();
        let center = ChunkCoord::containing(origin);
        for dx in -4..=4 {
            for dz in -4..=4 {
                let chunk = ChunkCoord::new(center.x() + dx, center.z() + dz);
                if state.world().get_chunk(chunk).is_none() {
                    validate_generate_natural_chunk(
                        &registries,
                        &mut state,
                        seed,
                        chunk,
                        BLOCK_STATE_STONE,
                    )
                    .unwrap()
                    .commit(&mut state)
                    .unwrap();
                }
            }
        }
        let sites: Vec<_> = state
            .surface()
            .resources()
            .filter(|r| r.kind() == SurfaceResourceKind::Opportunity)
            .filter_map(|r| {
                let kind = match r.commodity().material() {
                    MATERIAL_BERRIES => 0,
                    MATERIAL_WILD_NUTS => 1,
                    MATERIAL_WILD_TUBERS => 2,
                    MATERIAL_EDIBLE_FUNGI => 3,
                    MATERIAL_GRAIN => 4,
                    MATERIAL_LEGUMES => 5,
                    _ => return None,
                };
                Some((kind, r.position()))
            })
            .collect();
        let pigments = [
            [0.48, 0.035, 0.065],
            [0.37, 0.20, 0.055],
            [0.15, 0.31, 0.075],
            [0.42, 0.24, 0.105],
            [0.78, 0.57, 0.19],
            [0.31, 0.17, 0.055],
        ];
        let mesh_at = |state: &AppState, site: VoxelCoord| {
            let chunk = ChunkCoord::containing(site);
            let y = (site.y() - 1).div_euclid(SECTION_SIDE as i64);
            let bare = mesher.mesh_section(state.world(), chunk, y, site);
            let sites = forage::sites(state, chunk);
            forage::mesh_forage(
                &bare,
                &sites,
                site,
                wind::Wind::for_chunk(&registries, state.world(), chunk, state.tick()),
            )
        };
        let has_pigment = |mesh: &SurfaceMesh, kind: usize| {
            mesh.vertices().iter().any(|v| {
                v.tint()[..3] == pigments[kind]
                    && v.position().iter().all(|p| (-0.6..=1.6).contains(p))
            })
        };
        for &(kind, site) in &sites {
            let before = mesh_at(&state, site);
            assert!(has_pigment(&before, kind), "missing forage at {site:?}");
            assert_eq!(before, mesh_at(&state, site));
            let chunk = ChunkCoord::containing(site);
            let y = (site.y() - 1).div_euclid(SECTION_SIDE as i64);
            let bare = mesher.mesh_section(state.world(), chunk, y, site);
            let mut isolated = SectionMesh::default();
            let (cell, _, face) = ground::upward_patches(&bare, site)
                .find(|(cell, _, _)| {
                    *cell
                        == [
                            i128::from(site.x()),
                            i128::from(site.y()),
                            i128::from(site.z()),
                        ]
                })
                .expect("forage root has a natural patch");
            let visible_sites = forage::sites(&state, chunk);
            assert!(visible_sites.contains(&cell));
            isolated
                .pass_mut(false)
                .push_patch(face.try_into().unwrap());
            assert!(
                ground::mesh_cover(
                    &isolated,
                    site,
                    &registries,
                    &state,
                    tick_in(&registries, Season::Summer),
                    &water::Springs::new(),
                    &visible_sites,
                    wind::Wind::for_chunk(
                        &registries,
                        state.world(),
                        chunk,
                        tick_in(&registries, Season::Summer)
                    ),
                )
                .is_empty(),
                "visible food must not be buried in decorative ground cover"
            );
            if !seen[kind] {
                eprintln!(
                    "forage kind {kind}, habitat {habitat:?}, camera relative offset ({}, {}, {})",
                    site.x() - origin.x(),
                    site.y() - origin.y(),
                    site.z() - origin.z()
                );
            }
            seen[kind] = true;
        }
        // Keep the displayed time fixed to isolate crop-lifecycle invalidation
        // from a simultaneous seasonal or weather change.
        let watches: Vec<_> = sites
            .iter()
            .filter(|(kind, _)| matches!(kind, 0 | 1 | 3))
            .map(|(_, site)| {
                let chunk = ChunkCoord::containing(*site);
                (
                    chunk,
                    LandscapeVisualState::new(&registries, &state, &[chunk], state.tick()),
                )
            })
            .collect();
        apply_natural_forage_cycle(&registries, &mut state, SimulationTick::new(48_000)).unwrap();
        for (chunk, mut visual) in watches {
            assert!(visual.refresh(&registries, &state, &[chunk], state.tick()));
            assert!(!visual.refresh(&registries, &state, &[chunk], state.tick()));
        }
        for (kind, site) in sites {
            let after = mesh_at(&state, site);
            assert_eq!(
                has_pigment(&after, kind),
                kind == 2 || kind >= 4,
                "crop lifecycle at {site:?}"
            );
            if kind < 2 {
                assert!(
                    after
                        .vertices()
                        .iter()
                        .any(|v| v.position().iter().all(|p| (-0.6..=1.6).contains(p))),
                    "dormant shrub must keep visible leaves"
                );
            }
        }
    }
    assert!(
        seen.into_iter().all(|value| value),
        "seeded habitats should exercise all six food appearances"
    );
}

fn bake(registries: &Registries) -> BakedTextureArray {
    registries.textures().bake_texture_array()
}

#[test]
fn boundary_chunk_mesh_does_not_wrap_or_overflow_lighting_margin() {
    let side = SECTION_SIDE as i64;
    let chunk = ChunkCoord::new(i64::MIN.div_euclid(side), i64::MAX.div_euclid(side));
    let registries = build_registries();
    let mut state = AppState::new();
    crate::world::validate_generate_chunk(&registries, &state, SEED, chunk, BLOCK_STATE_STONE)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let origin = VoxelCoord::new(
        chunk.world_min_x().unwrap(),
        0,
        chunk.world_min_z().unwrap(),
    );
    let mut vertices = 0;
    for y in section_ys(&state, chunk) {
        let mesh = mesher.mesh_section(state.world(), chunk, y, origin);
        for vertex in mesh.opaque().vertices() {
            let [x, _, z] = vertex.position();
            assert!((0.0..=side as f32).contains(&x.round()));
            assert!((0.0..=side as f32).contains(&z.round()));
            vertices += 1;
        }
    }
    assert!(vertices > 0);
    let _ = mesher.mesh_chunk_trees(state.world(), chunk, SimulationTick::ZERO, origin);
}

#[test]
fn flat_soil_shelf_stays_nearly_planar() {
    let (registries, mut state) = generated(&[ChunkCoord::new(0, 0)]);
    let surface = (crate::world::WORLD_MIN_Y..crate::world::WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(8, y, 8))
                .is_some_and(BlockStateId::is_natural_ground)
        })
        .unwrap();
    for x in 3..=12 {
        for z in 3..=12 {
            for y in surface - 2..=surface + 2 {
                set_generated_block_for_test(
                    registries.world(),
                    &mut state,
                    VoxelCoord::new(x, y, z),
                    if y <= surface {
                        crate::content::BLOCK_STATE_SOIL
                    } else {
                        BlockStateId::AIR
                    },
                );
            }
        }
    }
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let origin = VoxelCoord::new(0, surface + 1, 0);
    let mesh = mesher.mesh_section(
        state.world(),
        ChunkCoord::new(0, 0),
        surface.div_euclid(SECTION_SIDE as i64),
        origin,
    );
    let mut checked = 0;
    for (cell, _, face) in ground::upward_patches(&mesh, origin) {
        if cell[1] != i128::from(surface + 1)
            || !(5..=10).contains(&cell[0])
            || !(5..=10).contains(&cell[2])
        {
            continue;
        }
        for vertex in face {
            assert!(vertex.position()[1].abs() <= 0.03);
            assert!(vertex.normal()[1] > 0.999);
        }
        checked += 1;
    }
    assert_eq!(checked, 36);
}

#[test]
fn shaped_section_mesh_covers_exactly_the_exposed_terrain_faces() {
    let (registries, state) = generated(&neighborhood());
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let center = ChunkCoord::new(0, 0);
    let mut total_faces = 0;
    let mut shaped_vertices = 0;
    for y in section_ys(&state, center) {
        let mesh = mesher.mesh_section(state.world(), center, y, VoxelCoord::new(0, 0, 0));
        let faces = exposed_faces(&registries, &state, center, y);
        let area = covered_area(mesh.opaque()) + covered_area(mesh.cutout());
        assert!(
            (area - faces as f32).abs() < 0.01,
            "section {y}: mesh covers {area} faces but {faces} are exposed"
        );
        total_faces += faces;
        shaped_vertices += mesh
            .opaque()
            .vertices()
            .iter()
            .filter(|vertex| {
                vertex
                    .position()
                    .iter()
                    .any(|value| *value != value.round())
            })
            .count();
    }
    assert!(total_faces > 0, "generated terrain must expose a surface");
    assert!(
        shaped_vertices > 0,
        "natural terrain must have non-cubic corners"
    );
}

#[test]
fn meshing_is_deterministic_and_encodes_the_surface_vertex_contract() {
    let (registries, state) = generated(&neighborhood());
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let center = ChunkCoord::new(0, 0);
    let origin = VoxelCoord::new(3, 70, -5);
    for y in section_ys(&state, center) {
        let first = mesher.mesh_section(state.world(), center, y, origin);
        let second = mesher.mesh_section(state.world(), center, y, origin);
        assert_eq!(first, second);
        let opaque = first.opaque();
        assert_eq!(
            opaque.vertex_bytes().len(),
            opaque.vertices().len() * SURFACE_VERTEX_STRIDE
        );
        assert_eq!(opaque.index_bytes().len(), opaque.indices().len() * 4);
        assert_eq!(
            opaque.indices().len(),
            source_faces(opaque)
                .map(|face| if face.len() == 9 { 24 } else { 6 })
                .sum::<usize>()
        );
        assert!(
            opaque
                .indices()
                .iter()
                .all(|&index| (index as usize) < opaque.vertices().len())
        );
        if let Some(vertex) = opaque.vertices().first() {
            let bytes = opaque.vertex_bytes();
            let key_offset = SURFACE_VERTEX_OFFSETS[3];
            assert_eq!(
                u32::from_le_bytes([
                    bytes[key_offset],
                    bytes[key_offset + 1],
                    bytes[key_offset + 2],
                    bytes[key_offset + 3],
                ]),
                vertex.texture_key()
            );
        }
    }
}

#[test]
fn soil_cover_controls_tree_generation_and_rendered_ground() {
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(41);
    let mut state = AppState::new();
    let wooded = ChunkCoord::new(0, 0);
    let rocky = ChunkCoord::new(5, 7);
    for chunk in [wooded, rocky] {
        crate::world::validate_generate_chunk(&registries, &state, seed, chunk, BLOCK_STATE_STONE)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let root = VoxelCoord::new(8, -3, 11);
    let bare = VoxelCoord::new(86, -9, 116);
    let soil = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    assert!(state.world().tree_at(root).is_some());
    assert_eq!(state.world().trees().count(), 1);
    for (floor, substrate) in [
        (soil, crate::content::BLOCK_STATE_SOIL),
        (bare, BLOCK_STATE_STONE),
    ] {
        assert_eq!(state.world().block_at(floor), Some(substrate));
        assert_eq!(
            state
                .world()
                .block_at(VoxelCoord::new(floor.x(), floor.y() + 1, floor.z())),
            Some(BlockStateId::AIR)
        );
    }
    let depth = state.world().rooting_soil_at(soil).unwrap().depth();
    assert!(state.world().rooting_soil_at(bare).is_none());
    let buried = VoxelCoord::new(soil.x(), soil.y() - depth, soil.z());
    assert_eq!(state.world().block_at(buried), Some(BLOCK_STATE_STONE));
    assert!(state.world().rooting_soil_at(buried).is_none());
    assert_eq!(
        crate::core::state::validate_loaded_state(&registries, &state),
        Ok(())
    );

    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let soil_key = textures
        .get_descriptor(crate::content::TEXTURE_CLAY_EARTH)
        .unwrap()
        .gpu_key();
    let rock_key = textures
        .get_descriptor(crate::content::TEXTURE_HOST_ROCK)
        .unwrap()
        .gpu_key();
    for (floor, expected) in [(soil, soil_key), (bare, rock_key)] {
        let mesh = mesher.mesh_section(
            state.world(),
            ChunkCoord::containing(floor),
            floor.y().div_euclid(SECTION_SIDE as i64),
            floor,
        );
        let surface = source_quads(mesh.opaque())
            .find(|quad| {
                upward_lattice_face(quad)
                    && quad.iter().all(|v| v.position()[1].round() == 1.0)
                    && [0, 2].into_iter().all(|axis| {
                        quad.iter().any(|v| v.position()[axis].round() <= 0.5)
                            && quad.iter().any(|v| v.position()[axis].round() >= 0.5)
                    })
            })
            .expect("the original terrain top remains visible");
        assert!(surface.iter().all(|v| v.texture_key() == expected));
    }
}

#[test]
fn a_roof_shades_the_ground_beneath_it_while_open_ground_stays_sky_lit() {
    let (registries, mut state) = generated(&neighborhood());
    let surface = |state: &AppState, x: i64, z: i64| {
        (crate::world::WORLD_MIN_Y..crate::world::WORLD_MAX_Y_EXCLUSIVE)
            .rev()
            .find(|&y| opaque(&registries, state, VoxelCoord::new(x, y, z)))
            .unwrap_or_else(|| panic!("generated column has ground"))
    };
    let ground = surface(&state, 8, 8);
    let open_ground = surface(&state, 0, 0);
    // A 9x9 stone slab four cells above the ground shades the column at its center.
    for x in 4..=12 {
        for z in 4..=12 {
            let roof = VoxelCoord::new(x, ground.max(surface(&state, x, z)) + 4, z);
            set_generated_block_for_test(registries.world(), &mut state, roof, BLOCK_STATE_STONE);
        }
    }
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let top_light_at = |state: &AppState, x: i64, y: i64, z: i64| {
        let section = y.div_euclid(SECTION_SIDE as i64);
        let mesh = mesher.mesh_section(
            state.world(),
            ChunkCoord::new(0, 0),
            section,
            VoxelCoord::new(0, 0, 0),
        );
        source_quads(mesh.opaque())
            .find(|quad| {
                let covers = |axis: usize, value: i64| {
                    let low = quad
                        .iter()
                        .map(|v| v.position()[axis].round())
                        .fold(f32::MAX, f32::min);
                    let high = quad
                        .iter()
                        .map(|v| v.position()[axis].round())
                        .fold(f32::MIN, f32::max);
                    low <= value as f32 && (value + 1) as f32 <= high
                };
                upward_lattice_face(quad)
                    && quad
                        .iter()
                        .all(|vertex| vertex.position()[1].round() == (y + 1) as f32)
                    && covers(0, x)
                    && covers(2, z)
            })
            .map(|quad| quad.iter().map(|v| v.light()[0]).fold(0.0, f32::max))
            .unwrap_or_else(|| panic!("ground top face at {x},{z} is meshed"))
    };
    let shaded = top_light_at(&state, 8, ground, 8);
    let open = top_light_at(&state, 0, open_ground, 0);
    assert_eq!(open, 1.0, "open ground receives full skylight");
    assert!(shaded < 0.5, "roofed ground must be darker, got {shaded}");
    assert!(shaded > 0.0, "skylight spreads under a low open-sided roof");
}

#[test]
fn unexposed_and_ungenerated_sections_emit_nothing() {
    let (registries, state) = generated(&neighborhood());
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let origin = VoxelCoord::new(0, 0, 0);
    let deepest = section_ys(&state, ChunkCoord::new(0, 0))
        .into_iter()
        .min()
        .unwrap_or_else(|| panic!("generated chunk has sections"));
    let floor = mesher.mesh_section(state.world(), ChunkCoord::new(0, 0), deepest, origin);
    assert_eq!(
        exposed_faces(&registries, &state, ChunkCoord::new(0, 0), deepest),
        (covered_area(floor.opaque()) + 0.5) as usize
    );
    assert!(
        mesher
            .mesh_section(state.world(), ChunkCoord::new(9, 9), 4, origin)
            .is_empty()
    );
    assert!(
        mesher
            .mesh_section(state.world(), ChunkCoord::new(0, 0), 19, origin)
            .is_empty()
    );
}

fn first_tree_chunk(state: &AppState) -> ChunkCoord {
    state
        .world()
        .trees()
        .map(|tree| ChunkCoord::containing(tree.root()))
        .min()
        .unwrap_or_else(|| panic!("natural neighborhood contains a living tree"))
}

fn tick_in(registries: &Registries, season: Season) -> SimulationTick {
    let calendar = registries.core().calendar();
    (0..)
        .map(|day| SimulationTick::new(day * calendar.ticks_per_day()))
        .find(|&tick| calendar.season_at(tick) == season)
        .unwrap_or_else(|| panic!("calendar reaches every season"))
}

#[test]
fn retained_landscape_geometry_matches_fresh_meshing_across_time_and_edits() {
    let chunks = neighborhood();
    let (registries, mut state) = generated(&chunks);
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let chunk = first_tree_chunk(&state);
    let origin = VoxelCoord::new(0, 0, 0);
    let capture = |state: &AppState, at| {
        let sections: Vec<_> = section_ys(state, chunk)
            .into_iter()
            .map(|y| mesher.mesh_landscape_section(state, chunk, y, origin, at))
            .collect();
        (
            sections,
            mesher.mesh_chunk_trees(state.world(), chunk, at, origin),
        )
    };
    let mut visual = LandscapeVisualState::new(&registries, &state, &[chunk], SimulationTick::ZERO);
    let mut retained = capture(&state, SimulationTick::ZERO);
    let original_wind =
        wind::Wind::for_chunk(&registries, state.world(), chunk, SimulationTick::ZERO);
    let changed_wind = (1..=100)
        .map(|front| SimulationTick::new(front * crate::world::WEATHER_FRONT_TICKS))
        .find(|&at| wind::Wind::for_chunk(&registries, state.world(), chunk, at) != original_wind)
        .unwrap();
    for (at, require_change) in [
        (SimulationTick::new(1), false),
        (SimulationTick::new(2), false),
        (changed_wind, true),
        (tick_in(&registries, Season::Summer), true),
        (tick_in(&registries, Season::Winter), true),
    ] {
        let changed = visual.refresh(&registries, &state, &[chunk], at);
        assert_eq!(changed, require_change, "appearance at {at:?}");
        let fresh = capture(&state, at);
        if changed {
            retained = fresh;
        } else {
            assert!(retained == fresh, "stale landscape at {at:?}");
        }
        assert!(!visual.refresh(&registries, &state, &[chunk], at));
    }
    // A tree can cross a geometric growth threshold without changing any
    // owner revision. Find a real seeded tree's next threshold inside the
    // same weather front and season, then compare its actual meshes.
    let calendar = registries.core().calendar();
    let (tree, before, after) = state
        .world()
        .trees()
        .find_map(|tree| {
            let mut low = 0_u64;
            let mut high = crate::world::BIOLOGICAL_YEAR_TICKS * 100;
            let original = tree.canopy_radius_voxels(SimulationTick::ZERO);
            if tree.canopy_radius_voxels(SimulationTick::new(high)) == original {
                return None;
            }
            while high - low > 1 {
                let mid = low + (high - low) / 2;
                if tree.canopy_radius_voxels(SimulationTick::new(mid)) == original {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            let (before, after) = (SimulationTick::new(low), SimulationTick::new(high));
            let chunk = ChunkCoord::containing(tree.root());
            (calendar.season_at(before) == calendar.season_at(after)
                && wind::Wind::for_chunk(&registries, state.world(), chunk, before)
                    == wind::Wind::for_chunk(&registries, state.world(), chunk, after))
            .then_some((*tree, before, after))
        })
        .expect("seeded neighborhood contains a growing crown");
    let tree_chunk = ChunkCoord::containing(tree.root());
    let mut growth = LandscapeVisualState::new(&registries, &state, &[tree_chunk], before);
    assert!(growth.refresh(&registries, &state, &[tree_chunk], after));
    assert_ne!(
        mesher.mesh_chunk_trees(state.world(), tree_chunk, before, origin),
        mesher.mesh_chunk_trees(state.world(), tree_chunk, after, origin)
    );
    let at = tick_in(&registries, Season::Winter);
    let cell = VoxelCoord::new(
        chunk.world_min_x().unwrap(),
        100,
        chunk.world_min_z().unwrap(),
    );
    assert_eq!(state.world().block_at(cell), Some(BlockStateId::AIR));
    set_generated_block_for_test(registries.world(), &mut state, cell, BLOCK_STATE_STONE);
    assert!(visual.refresh(&registries, &state, &[chunk], at));
    assert!(retained != capture(&state, at));
    assert!(visual.refresh(&registries, &state, &chunks, at));
    assert!(!visual.refresh(&registries, &state, &chunks, at));
}

#[test]
fn trees_show_solid_trunks_and_seasonal_cutout_crowns() {
    let chunks: Vec<_> = (-3..=3)
        .flat_map(|x| (-3..=3).map(move |z| ChunkCoord::new(x, z)))
        .collect();
    let (registries, state) = generated(&chunks);
    let textures = bake(&registries);
    let mesher = SectionMesher::new(&registries, &textures);
    let chunk = first_tree_chunk(&state);
    let origin = VoxelCoord::new(0, 0, 0);
    let summer = mesher.mesh_chunk_trees(
        state.world(),
        chunk,
        tick_in(&registries, Season::Summer),
        origin,
    );
    assert!(!summer.opaque().is_empty(), "trunks are opaque geometry");
    assert!(
        summer.opaque().vertices().iter().any(|v| v
            .normal()
            .iter()
            .filter(|n| n.abs() > 0.15)
            .count()
            >= 2),
        "wood must include non-axis-aligned branch surfaces"
    );
    assert!(
        summer.cutout().vertices().iter().any(|v| v
            .normal()
            .iter()
            .filter(|n| n.abs() > 0.15)
            .count()
            >= 2),
        "leaf sprays must be oriented in three dimensions"
    );
    assert!(
        !summer.cutout().is_empty(),
        "summer crowns are alpha-tested foliage"
    );

    // Every folded leaf spray shares its two central vertices. Four triangles
    // reference six vertices, with no duplicate uploads along the fold.
    let foliage = summer.cutout();
    assert_eq!(foliage.vertices().len() % 6, 0);
    assert_eq!(foliage.indices().len(), foliage.vertices().len() * 2);
    for (spray, indices) in foliage.indices().chunks_exact(12).enumerate() {
        let base = (spray * 6) as u32;
        assert_eq!(
            indices,
            [0, 1, 4, 0, 4, 5, 1, 2, 3, 1, 3, 4].map(|i| base + i)
        );
    }
    assert!(
        foliage
            .vertices()
            .iter()
            .all(|v| v.secondary_weight() < 0.0)
    );

    let winter = mesher.mesh_chunk_trees(
        state.world(),
        chunk,
        tick_in(&registries, Season::Winter),
        origin,
    );
    let deciduous_only = state
        .world()
        .trees()
        .filter(|tree| ChunkCoord::containing(tree.root()) == chunk)
        .all(|tree| !tree.species().evergreen());
    if deciduous_only {
        assert!(
            winter.cutout().is_empty(),
            "bare deciduous trees keep no winter crown"
        );
    }
    assert!(winter.cutout().vertices().len() <= summer.cutout().vertices().len());
    assert_eq!(
        mesher.mesh_chunk_trees(state.world(), chunk, SimulationTick::new(0), origin),
        mesher.mesh_chunk_trees(state.world(), chunk, SimulationTick::new(0), origin)
    );
    assert_ne!(BlockStateId::AIR, BLOCK_STATE_STONE);
}
