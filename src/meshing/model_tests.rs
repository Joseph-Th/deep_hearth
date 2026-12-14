//! Geometry, material identity and world custody for authored models.

use super::*;
use crate::content::*;
use crate::core::quantity::Temperature;
use crate::equipment::validate_assemble_equipment;
use crate::inventory::deposit_lot_for_test;
use crate::kobolds::{KoboldRole, opening_kobold_positions};
use crate::logistics::{validate_drop_equipment, validate_pickup_equipment};
use crate::player::validate_admit_player;
use crate::spatial::VoxelCoord;
use crate::world::{
    BlockStateId, ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
    validate_generate_chunk,
};
use crate::world_generation::validate_generate_initial_wilderness;

fn bounds(mesh: &SectionMesh) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    assert!(!mesh.opaque().is_empty());
    for v in mesh.opaque().vertices() {
        let p = v.position();
        let n = v.normal();
        assert!(p.into_iter().all(f32::is_finite));
        assert!((n.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 0.002);
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    assert!(
        mesh.opaque()
            .indices()
            .iter()
            .all(|&i| (i as usize) < mesh.opaque().vertices().len())
    );
    assert_eq!(mesh.opaque().indices().len() % 3, 0);
    assert!(mesh.cutout().is_empty() && mesh.water().is_empty());
    (min, max)
}

#[test]
fn four_roles_have_distinct_bodies_within_their_physical_footprints() {
    let roles = [
        KoboldRole::Scout,
        KoboldRole::Watchman,
        KoboldRole::TempleWarden,
        KoboldRole::TempleArchivist,
    ];
    let mut meshes = Vec::new();
    for role in roles {
        let mesh = mesh_kobold(role, [0.0; 3], 0.0, 1.0);
        let (min, max) = bounds(&mesh);
        let (half, height) = if role == KoboldRole::TempleArchivist {
            (1.0, 3.0)
        } else {
            (0.5, 2.0)
        };
        assert!(min[1] >= 0.0 && min[1] < 0.07);
        assert!(max[1] > 1.5 && max[1] <= height);
        for i in [0, 2] {
            assert!(
                min[i] >= -half && max[i] <= half,
                "{role:?}: {min:?} to {max:?}"
            );
        }
        assert!(!meshes.contains(&mesh));
        assert_eq!(mesh, mesh_kobold(role, [0.0; 3], 0.0, 1.0));
        meshes.push(mesh);
    }
}

#[test]
fn all_eighteen_tools_use_registered_texture_slots_and_distinct_geometry() {
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let ids = [
        EQUIPMENT_STONE_PICK,
        EQUIPMENT_STONE_QUARRY_PICK,
        EQUIPMENT_STONE_GEOLOGICAL_HAMMER,
        EQUIPMENT_STONE_WOODWORKING_ADZE,
        EQUIPMENT_STONE_DIGGING_SHOVEL,
        EQUIPMENT_FLINT_WOODWORKING_KNIFE,
        EQUIPMENT_COPPER_HAND_SAW,
        EQUIPMENT_COPPER_STONE_CHISEL,
        EQUIPMENT_WOODEN_CLUB,
        EQUIPMENT_COPPER_REINFORCED_PICK,
        EQUIPMENT_IRON_PICK,
        EQUIPMENT_COPPER_REINFORCED_STONE_QUARRY_PICK,
        EQUIPMENT_COPPER_REINFORCED_GEOLOGICAL_HAMMER,
        EQUIPMENT_COPPER_REINFORCED_WOODWORKING_ADZE,
        EQUIPMENT_STONE_COBBING_HAMMER,
        EQUIPMENT_STONE_HAND_CRANK,
        EQUIPMENT_COPPER_REINFORCED_HAND_CRANK,
        EQUIPMENT_STONE_SPEAR,
    ];
    let mut meshes = Vec::new();
    for id in ids {
        let mesh = mesh_tool(&registries, &textures, id, [0.0; 3], 0.0, 1.0).unwrap();
        bounds(&mesh);
        let object = registries
            .textures()
            .get_equipment_appearance(id)
            .unwrap()
            .object();
        let keys: Vec<_> = textures
            .get_object(object)
            .unwrap()
            .textures()
            .iter()
            .map(|d| d.gpu_key())
            .collect();
        assert!(
            mesh.opaque()
                .vertices()
                .iter()
                .all(|v| v.texture_key() == u32::MAX || keys.contains(&v.texture_key()))
        );
        assert!(keys.iter().any(|k| {
            mesh.opaque()
                .vertices()
                .iter()
                .any(|v| v.texture_key() == *k)
        }));
        assert!(!meshes.contains(&mesh), "duplicate model for {id:?}");
        meshes.push(mesh);
    }
    assert!(
        mesh_tool(
            &registries,
            &textures,
            EQUIPMENT_JAW_CRUSHER,
            [0.0; 3],
            0.0,
            1.0
        )
        .is_none()
    );
    assert_eq!(
        mesh_model_gallery(&registries, &textures, ModelGallery::Kobolds).len(),
        5
    );
    assert_eq!(
        mesh_model_gallery(&registries, &textures, ModelGallery::Tools).len(),
        10
    );
    assert_eq!(
        mesh_model_gallery(&registries, &textures, ModelGallery::Variants).len(),
        10
    );
}

#[test]
fn every_equipment_definition_has_a_distinct_material_bound_model() {
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let mut machines = Vec::new();
    let mut tool_count = 0;
    for definition in registries.equipment().definitions() {
        let id = definition.id();
        let tool = mesh_tool(&registries, &textures, id, [0.0; 3], 0.0, 1.0);
        let machine = mesh_machine(&registries, &textures, id, [0.0; 3], 0.0, 1.0);
        assert_ne!(
            tool.is_some(),
            machine.is_some(),
            "missing or ambiguous model for {id:?}"
        );
        if tool.is_some() {
            tool_count += 1;
            continue;
        }
        let mesh = machine.unwrap();
        let (min, max) = bounds(&mesh);
        assert!(min[1] >= -0.001 && min[1] <= 0.07, "{id:?}: {min:?}");
        let min_height = if id == EQUIPMENT_TIMBER_CHANNEL_SAMPLING_FRAME {
            0.12 // Ground-level sampling guide, not a standing workstation.
        } else {
            0.15
        };
        assert!(max[1] > min_height && max[1] < 2.3, "{id:?}: {max:?}");
        let object = registries
            .textures()
            .get_equipment_appearance(id)
            .unwrap()
            .object();
        let keys: Vec<_> = textures
            .get_object(object)
            .unwrap()
            .textures()
            .iter()
            .map(|d| d.gpu_key())
            .collect();
        assert!(
            mesh.opaque()
                .vertices()
                .iter()
                .all(|v| v.texture_key() == u32::MAX || keys.contains(&v.texture_key()))
        );
        assert!(
            mesh.opaque()
                .vertices()
                .iter()
                .any(|v| keys.contains(&v.texture_key()))
        );
        assert!(!machines.contains(&mesh), "duplicate model for {id:?}");
        assert_eq!(
            mesh,
            mesh_machine(&registries, &textures, id, [0.0; 3], 0.0, 1.0).unwrap()
        );
        machines.push(mesh);
    }
    assert_eq!(tool_count, 18);
    let gallery_count: usize = (0..=u8::MAX)
        .map(ModelGallery::Machines)
        .take_while(|gallery| gallery.valid_page(&registries))
        .map(|gallery| mesh_model_gallery(&registries, &textures, gallery).len() - 1)
        .sum();
    assert_eq!(gallery_count, machines.len());
    assert_eq!(machines.len(), 58);
}

#[test]
fn infrastructure_and_material_catalogs_have_complete_geometry() {
    use super::commodities::commodity;
    use super::infrastructure::{energy, storage, vessel};
    use crate::core::quantity::Mass;
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let mut storage_meshes = Vec::new();
    for definition in registries.storage().definitions() {
        let mesh = storage(&textures, definition.id(), [0.0; 3], 0.0, 1.0).unwrap();
        bounds(&mesh);
        assert!(
            !storage_meshes.contains(&mesh),
            "duplicate storage model {:?}",
            definition.id()
        );
        storage_meshes.push(mesh);
    }
    assert_eq!(storage_meshes.len(), 20);
    let mut energy_meshes = Vec::new();
    for definition in registries.energy().definitions() {
        let mesh = energy(&textures, definition.id(), [0.0; 3], 0.0, 1.0, false, 0.0).unwrap();
        bounds(&mesh);
        assert!(
            !energy_meshes.contains(&mesh),
            "duplicate energy model {:?}",
            definition.id()
        );
        energy_meshes.push(mesh);
    }
    assert_eq!(energy_meshes.len(), 22);
    let cold = energy(
        &textures,
        ENERGY_STONE_RING_CAMPFIRE,
        [0.0; 3],
        0.0,
        1.0,
        false,
        0.0,
    )
    .unwrap();
    let hot = energy(
        &textures,
        ENERGY_STONE_RING_CAMPFIRE,
        [0.0; 3],
        0.0,
        1.0,
        true,
        0.0,
    )
    .unwrap();
    assert!(hot.opaque().vertices().len() > cold.opaque().vertices().len());
    let mut count = 0;
    for key in registries.materials().commodities() {
        let mesh = commodity(
            &registries,
            &textures,
            key,
            Mass::from_milligrams(1_000_000),
            [0.0; 3],
            0.0,
            1.0,
        )
        .unwrap();
        bounds(&mesh);
        assert!(commodity(&registries, &textures, key, Mass::ZERO, [0.0; 3], 0.0, 1.0).is_none());
        count += 1;
    }
    let sum: usize = (0..=u8::MAX)
        .map(ModelGallery::Materials)
        .take_while(|g| g.valid_page(&registries))
        .map(|g| mesh_model_gallery(&registries, &textures, g).len() - 1)
        .sum();
    assert_eq!(sum, count);
    let empty = vessel(&textures, [0.0; 3], 1.0, 0.035, 0.0);
    assert!(empty.water().is_empty());
    let half = vessel(&textures, [0.0; 3], 1.0, 0.035, 0.5);
    let full = vessel(&textures, [0.0; 3], 1.0, 0.035, 1.0);
    assert_eq!(empty.opaque(), half.opaque());
    assert!(!half.water().is_empty());
    assert!(full.water().vertices()[0].position()[1] > half.water().vertices()[0].position()[1]);
}

#[test]
fn constructed_storage_and_finite_campfire_project_from_owner_state() {
    use super::infrastructure::{energy, storage};
    use crate::energy::{validate_assemble_energy_store, validate_combust_fuel};
    use crate::inventory::validate_place_player_storage;
    use crate::material::CommodityKey;

    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let (mut state, spawn) =
        crate::world::generate_natural_world_start(&registries, WorldGenerationSeed::new(1), None)
            .unwrap();
    let chunks = [ChunkCoord::containing(spawn)];
    let carried = validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let light = if crate::world::has_open_sky(&registries, &state, spawn) {
        1.0
    } else {
        0.0
    };
    let anchor = [0.5, 0.0, 0.5];
    let mesh = |s: &AppState| mesh_world_models(&registries, &textures, s, &chunks, spawn);
    let lights = |s: &AppState| model_lights(&registries, s, &chunks, spawn, None);
    assert!(lights(&state).is_empty());
    let initial = mesh(&state);
    let mut visual = WorldModelVisualState::default();
    assert!(visual.refresh(&registries, &state, &chunks, spawn));
    assert_eq!(visual.mesh(&registries, &textures), initial);
    let original = visual.shared_meshes(&registries, &textures);
    assert!(original.iter().map(AsRef::as_ref).eq(initial.iter()));
    assert!(!original.is_empty());
    assert!(!visual.refresh(&registries, &state, &chunks, spawn));

    let mut boxed = state.clone();
    let box_mass = registries
        .storage()
        .get(STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap()
        .assembly_profile()
        .input_mass();
    deposit_lot_for_test(
        &registries,
        &mut boxed,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_ROUGH_BOX_BODY),
        box_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    validate_place_player_storage(&registries, &boxed, STORAGE_ROUGH_TIMBER_FIELD_BOX)
        .unwrap()
        .commit(&mut boxed)
        .unwrap();
    let snapshot = boxed.clone();
    let expected = storage(
        &textures,
        STORAGE_ROUGH_TIMBER_FIELD_BOX,
        anchor,
        0.0,
        light,
    )
    .unwrap();
    assert!(!initial.contains(&expected));
    assert!(mesh(&boxed).contains(&expected));
    assert!(visual.refresh(&registries, &boxed, &chunks, spawn));
    assert_eq!(visual.mesh(&registries, &textures), mesh(&boxed));
    let with_box = visual.shared_meshes(&registries, &textures);
    assert!(with_box.iter().map(AsRef::as_ref).eq(mesh(&boxed).iter()));
    assert!(
        original
            .iter()
            .all(|old| with_box.iter().any(|new| std::sync::Arc::ptr_eq(old, new)))
    );
    assert_eq!(with_box.len(), original.len() + 1);
    assert!(!visual.refresh(&registries, &boxed, &chunks, spawn));
    assert_eq!(boxed, snapshot);

    let stone_mass = registries
        .energy()
        .get_store(ENERGY_STONE_RING_CAMPFIRE)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .input_mass();
    for (key, mass) in [
        (CommodityKey::new(MATERIAL_STONE, FORM_LUMP), stone_mass),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            CAMPFIRE_FUEL_MASS,
        ),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            key,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let fire =
        validate_assemble_energy_store(&registries, &state, ENERGY_STONE_RING_CAMPFIRE, carried)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let cold = energy(
        &textures,
        ENERGY_STONE_RING_CAMPFIRE,
        anchor,
        0.0,
        light,
        false,
        0.0,
    )
    .unwrap();
    let hot = energy(
        &textures,
        ENERGY_STONE_RING_CAMPFIRE,
        anchor,
        0.0,
        light,
        true,
        0.0,
    )
    .unwrap();
    assert!(mesh(&state).contains(&cold));
    assert!(visual.refresh(&registries, &state, &chunks, spawn));
    assert_eq!(visual.mesh(&registries, &textures), mesh(&state));
    let unlit = visual.shared_meshes(&registries, &textures);
    assert!(unlit.iter().map(AsRef::as_ref).eq(mesh(&state).iter()));
    assert!(
        original
            .iter()
            .all(|old| unlit.iter().any(|new| std::sync::Arc::ptr_eq(old, new)))
    );
    assert!(!unlit.iter().any(|mesh| **mesh == expected));
    assert!(!mesh(&state).contains(&hot));
    assert!(lights(&state).is_empty());
    validate_combust_fuel(&registries, &state, fire, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let snapshot = state.clone();
    let burning = mesh(&state);
    assert!(burning.contains(&hot));
    assert!(visual.refresh(&registries, &state, &chunks, spawn));
    assert_eq!(visual.mesh(&registries, &textures), burning);
    let lit = visual.shared_meshes(&registries, &textures);
    assert!(lit.iter().map(AsRef::as_ref).eq(burning.iter()));
    assert_eq!(lit.len(), unlit.len());
    assert_eq!(
        lit.iter()
            .filter(|new| !unlit.iter().any(|old| std::sync::Arc::ptr_eq(old, new)))
            .count(),
        1
    );
    assert!(lit.iter().any(|mesh| **mesh == hot));
    assert!(!visual.refresh(&registries, &state, &chunks, spawn));
    let rebased = VoxelCoord::new(spawn.x() + 16, spawn.y(), spawn.z());
    assert!(visual.refresh(&registries, &state, &chunks, rebased));
    assert_eq!(
        visual.mesh(&registries, &textures),
        mesh_world_models(&registries, &textures, &state, &chunks, rebased)
    );
    assert!(visual.refresh(&registries, &state, &[], rebased));
    assert!(visual.mesh(&registries, &textures).is_empty());
    assert!(visual.shared_meshes(&registries, &textures).is_empty());
    assert!(visual.refresh(&registries, &state, &chunks, spawn));
    let restored = visual.shared_meshes(&registries, &textures);
    assert!(restored.iter().map(AsRef::as_ref).eq(burning.iter()));
    assert!(
        !restored
            .iter()
            .any(|new| lit.iter().any(|old| std::sync::Arc::ptr_eq(old, new)))
    );
    assert!(!burning.contains(&cold));
    let sources = crate::energy::project_local_light_sources(&registries, &state);
    assert_eq!(sources.len(), 1);
    assert_eq!(
        lights(&state),
        vec![ModelLight {
            position: [0.5, 0.29, 0.5],
            level: sources[0].level(),
            combustion: true,
            wind: lights(&state)[0].wind,
        }]
    );
    assert_eq!(state, snapshot);
}

#[test]
fn world_models_follow_real_residents_and_stationary_equipment() {
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let seed = WorldGenerationSeed::new(0x5749_4C44_4552_4E53);
    let mut state = AppState::new();
    let chunk = ChunkCoord::new(0, 0);
    validate_generate_chunk(&registries, &state, seed, chunk, BLOCK_STATE_STONE)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let surface_y = (WORLD_MIN_Y..WORLD_MAX_Y_EXCLUSIVE)
        .rev()
        .find(|&y| {
            state
                .world()
                .block_at(VoxelCoord::new(8, y, 8))
                .is_some_and(BlockStateId::is_natural_ground)
        })
        .unwrap();
    let spawn = VoxelCoord::new(8, surface_y + 1, 8);
    validate_generate_initial_wilderness(&registries, &state, seed, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let residents = opening_kobold_positions(&state).expect("generated opening colony");
    let mut chunks = vec![ChunkCoord::containing(spawn)];
    for p in residents {
        let chunk = ChunkCoord::containing(p);
        if !chunks.contains(&chunk) {
            chunks.push(chunk);
        }
    }
    let initial = state.clone();
    let before = mesh_world_models(&registries, &textures, &state, &chunks, spawn);
    assert_eq!(state, initial);
    assert!(before.len() >= 2);
    for (i, p) in residents.into_iter().enumerate() {
        let (min, max) = bounds(&before[i]);
        let offset = [
            (p.x() - spawn.x()) as f32,
            (p.y() - spawn.y()) as f32,
            (p.z() - spawn.z()) as f32,
        ];
        assert!(min[1] >= offset[1] && max[1] <= offset[1] + 2.0);
        assert!(min[0] >= offset[0] && max[0] <= offset[0] + 1.0);
        assert!(min[2] >= offset[2] && max[2] <= offset[2] + 1.0);
    }
    let carried = validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let assembly = registries
        .equipment()
        .get_equipment(EQUIPMENT_STONE_PICK)
        .unwrap()
        .assembly_profile()
        .unwrap();
    for input in assembly.inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let pick = validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_PICK, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_pickup_equipment(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        mesh_world_models(&registries, &textures, &state, &chunks, spawn),
        before
    );
    validate_drop_equipment(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let p = state
        .logistics()
        .stationary_equipment_position(pick)
        .unwrap();
    let dropped = state.clone();
    let after = mesh_world_models(&registries, &textures, &state, &chunks, spawn);
    assert_eq!(state, dropped);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(&after[..before.len()], before.as_slice());
    let (min, max) = bounds(after.last().unwrap());
    assert!((min[1] - (p.y() - spawn.y()) as f32 - 0.025).abs() < 0.001);
    assert!(max[1] - min[1] < 0.3);
    assert!(((min[0] + max[0]) * 0.5 - (p.x() - spawn.x()) as f32 - 0.5).abs() < 0.001);
    assert!(((min[2] + max[2]) * 0.5 - (p.z() - spawn.z()) as f32 - 0.5).abs() < 0.001);

    let definition = EQUIPMENT_STONE_MORTAR_AND_PESTLE;
    for input in registries
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .inputs()
    {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let mortar = validate_assemble_equipment(&registries, &state, definition, carried)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let p = state
        .logistics()
        .stationary_equipment_position(mortar)
        .unwrap();
    let assembled = state.clone();
    let placed = mesh_world_models(&registries, &textures, &state, &chunks, spawn);
    assert_eq!(state, assembled);
    assert_eq!(placed.len(), after.len() + 1);
    let anchor = [
        (p.x() - spawn.x()) as f32 + 0.5,
        (p.y() - spawn.y()) as f32,
        (p.z() - spawn.z()) as f32 + 0.5,
    ];
    let light = if crate::world::has_open_sky(&registries, &state, p) {
        1.0
    } else {
        0.0
    };
    assert_eq!(
        placed.last().unwrap(),
        &mesh_machine(&registries, &textures, definition, anchor, 0.0, light).unwrap()
    );
}

// Decode the actual bytes the adapter uploads, not a parallel pose implementation.
fn assert_motion(mesh: &SurfaceMesh) {
    assert!(mesh.is_animated());
    let neutral = mesh.vertex_bytes();
    assert_eq!(mesh.posed_vertex_bytes(0.0), neutral);
    let pad = mesh.motion_padding();
    for seconds in [0.13, 0.37, 0.81, 2.3, 7.2] {
        let posed = mesh.posed_vertex_bytes(seconds);
        assert_ne!(posed, neutral);
        assert_eq!(posed.len(), neutral.len());
        for (bytes, vertex) in posed
            .chunks_exact(SURFACE_VERTEX_STRIDE)
            .zip(mesh.vertices())
        {
            let f =
                |offset: usize| f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            for (axis, p) in vertex.position().into_iter().enumerate() {
                assert!((f(axis * 4) - p).abs() <= pad + 0.0001);
            }
            let normal_length = (0..3).map(|i| f(28 + 4 * i).powi(2)).sum::<f32>();
            assert!((normal_length - 1.0).abs() < 0.001);
        }
        for (a, b) in neutral
            .chunks_exact(SURFACE_VERTEX_STRIDE)
            .zip(posed.chunks_exact(SURFACE_VERTEX_STRIDE))
        {
            assert_eq!(&a[12..28], &b[12..28]);
            assert_eq!(&a[40..], &b[40..]);
        }
    }
}

#[test]
fn operating_models_have_bounded_rigid_motion_and_idle_machines_are_static() {
    use super::infrastructure::energy;
    use super::machinery::machine_with_motion;
    let reg = build_registries();
    let tex = reg.textures().bake_texture_array();
    let mut animated = 0;
    for definition in reg.equipment().definitions() {
        let id = definition.id();
        let Some(idle) = mesh_machine(&reg, &tex, id, [3.0, 2.0, -4.0], 0.73, 1.0) else {
            continue;
        };
        let running =
            machine_with_motion(&reg, &tex, id, [3.0, 2.0, -4.0], 0.73, 1.0, 1.0).unwrap();
        assert!(!idle.opaque().is_animated());
        assert_eq!(
            idle.opaque().vertex_bytes(),
            running.opaque().vertex_bytes()
        );
        assert_eq!(idle.opaque().indices(), running.opaque().indices());
        if running.opaque().is_animated() {
            assert_motion(running.opaque());
            animated += 1;
        }
    }
    assert!(animated >= 20, "only {animated} mechanisms move");
    for role in [
        KoboldRole::Scout,
        KoboldRole::Watchman,
        KoboldRole::TempleWarden,
        KoboldRole::TempleArchivist,
    ] {
        assert_motion(mesh_kobold(role, [2.0, 0.0, 3.0], 0.61, 1.0).opaque());
    }
    for id in [
        ENERGY_MECHANICAL_SMALL_DRIVE,
        ENERGY_STONE_FLYWHEEL_DRIVE,
        ENERGY_TIMBER_FRAME_FLYWHEEL_BANK,
    ] {
        let empty = energy(&tex, id, [0.0; 3], 0.38, 1.0, false, 0.0).unwrap();
        let charged = energy(&tex, id, [0.0; 3], 0.38, 1.0, true, 0.7).unwrap();
        assert!(!empty.opaque().is_animated());
        assert_eq!(
            empty.opaque().vertex_bytes(),
            charged.opaque().vertex_bytes()
        );
        assert_motion(charged.opaque());
    }
    let cold = energy(
        &tex,
        ENERGY_STONE_RING_CAMPFIRE,
        [0.0; 3],
        0.0,
        1.0,
        false,
        0.0,
    )
    .unwrap();
    let lit = energy(
        &tex,
        ENERGY_STONE_RING_CAMPFIRE,
        [0.0; 3],
        0.0,
        1.0,
        true,
        0.0,
    )
    .unwrap();
    assert!(!cold.opaque().is_animated());
    assert_motion(lit.opaque());
}

fn model_refresh_workload(retained: bool) {
    let registries = build_registries();
    let textures = registries.textures().bake_texture_array();
    let (state, spawn) =
        crate::world::generate_natural_world_start(&registries, WorldGenerationSeed::new(1), None)
            .unwrap();
    let chunks = state
        .world()
        .chunks()
        .map(|chunk| chunk.coord())
        .collect::<Vec<_>>();
    let reference = mesh_world_models(&registries, &textures, &state, &chunks, spawn);
    assert!(!reference.is_empty());
    let mut visual = WorldModelVisualState::default();
    assert!(visual.refresh(&registries, &state, &chunks, spawn));
    assert_eq!(visual.mesh(&registries, &textures), reference);
    for _ in 0..256 {
        if retained {
            assert!(!std::hint::black_box(visual.refresh(
                &registries,
                &state,
                &chunks,
                spawn
            )));
        } else {
            let fresh = mesh_world_models(&registries, &textures, &state, &chunks, spawn);
            assert_eq!(std::hint::black_box(fresh), reference);
        }
    }
}

#[test]
#[ignore = "external world-model remeshing workload comparison"]
fn world_model_full_refresh_workload() {
    model_refresh_workload(false);
}

#[test]
#[ignore = "external world-model observation workload comparison"]
fn world_model_retained_refresh_workload() {
    model_refresh_workload(true);
}
