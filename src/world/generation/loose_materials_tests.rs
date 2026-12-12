//! Natural resource availability must vary, remain physical, and replay.

use super::*;
use crate::content::{BLOCK_STATE_STONE, FORM_FOOD, build_registries};
use crate::core::state::{AppState, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::surface::{
    player_surface_gathering_options, validate_start_player_surface_gathering_option,
};
use crate::world::{
    WorldGenerationSeed, validate_generate_chunk, validate_generate_player_neighborhood,
};
use std::collections::BTreeSet;

fn weathered_copper_fixture() -> (
    Registries,
    WorldGenerationProfile,
    WorldChunk,
    GeneratedDepositSpec,
) {
    let registries = build_registries();
    let profile = WorldGenerationProfile::new(
        WorldGenerationSeed::new(4251902342231240388),
        BLOCK_STATE_STONE,
    );
    let state = AppState::new();
    for x in 16..24 {
        let chunk = super::super::build_generated_chunk(
            registries.world(),
            profile,
            ChunkCoord::new(x, -10),
        )
        .unwrap();
        if let Some(copper) = seeded_copper_spec(&registries, &state, profile, &chunk, &[]) {
            return (registries, profile, chunk, copper);
        }
    }
    panic!("known seeded landscape has a walkable weathered copper site");
}

#[test]
fn full_footprint_construction_closes_the_only_walkable_approaches_to_weathered_ore() {
    use crate::content::{
        BASIC_TIMBER_COVER_PANEL_AREA, BASIC_TIMBER_COVER_PANEL_THICKNESS, FORM_BOARD,
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
    };
    use crate::spatial::VoxelBounds;
    use crate::structural::{
        StructuralElementGeometry, add_structural_element, materialize_structural_element_for_test,
    };

    let (registries, profile, chunk, copper) = weathered_copper_fixture();
    let position = copper.bounds().min();
    let mut state = AppState::new();
    let tree = super::super::super::generated_tree(profile, &chunk);
    let context = LooseSiteContext {
        registries: &registries,
        state: &state,
        profile,
        chunk: &chunk,
        tree,
    };
    assert!(context.clear(position, &[]));
    assert!(weathered_stone_site(&context, position));
    let approaches = [(1_i64, 0_i64), (-1, 0), (0, 1), (0, -1)]
        .into_iter()
        .filter_map(|(dx, dz)| context.position(position.x() + dx, position.z() + dz))
        .filter(|&neighbor| {
            neighbor.y() == position.y()
                && chunk.block_at(neighbor) == BlockStateId::AIR
                && chunk.block_at(VoxelCoord::new(
                    neighbor.x(),
                    neighbor.y() + 1,
                    neighbor.z(),
                )) == BlockStateId::AIR
                && !tree.is_some_and(|tree| tree.occupies_trunk(neighbor))
        })
        .collect::<Vec<_>>();
    assert!(!approaches.is_empty());
    for neighbor in &approaches {
        let bounds = VoxelBounds::new(
            *neighbor,
            VoxelCoord::new(neighbor.x() + 1, neighbor.y() + 1, neighbor.z() + 1),
        )
        .unwrap();
        let geometry = StructuralElementGeometry::new(
            bounds,
            BASIC_TIMBER_COVER_PANEL_THICKNESS,
            BASIC_TIMBER_COVER_PANEL_AREA,
        )
        .unwrap();
        let member = add_structural_element(
            &registries,
            &mut state,
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            geometry,
            false,
        )
        .unwrap();
        materialize_structural_element_for_test(&registries, &mut state, member, FORM_BOARD);
        assert!(state.structures().blocks_full_cell(*neighbor));
    }
    let context = LooseSiteContext {
        registries: &registries,
        state: &state,
        profile,
        chunk: &chunk,
        tree,
    };
    assert!(
        context.clear(position, &[]),
        "the ore cell itself remains unobstructed"
    );
    assert!(
        !weathered_stone_site(&context, position),
        "built full-cell walls cannot masquerade as a traversable ore approach"
    );
    assert_ne!(
        seeded_copper_spec(&registries, &state, profile, &chunk, &[])
            .map(|spec| spec.bounds().min()),
        Some(position),
        "new natural mineral generation must select a genuinely accessible alternative"
    );
}

#[test]
fn distant_geological_history_does_not_displace_a_local_seeded_ore_body() {
    use crate::geology::validate_generate_geological_deposit;
    use crate::spatial::VoxelBounds;

    let (registries, profile, chunk, copper) = weathered_copper_fixture();
    let mut state = AppState::new();
    let bounds = VoxelBounds::new(
        VoxelCoord::new(4_096, -10, 4_096),
        VoxelCoord::new(4_097, -9, 4_097),
    )
    .unwrap();
    let distant = GeneratedDepositSpec::new(
        bounds,
        copper.commodity(),
        copper.mass(),
        copper.temperature(),
        copper.excavation_hardness(),
        copper.composition().clone(),
    )
    .unwrap();
    let generation = validate_generate_geological_deposit(&registries, &state, distant).unwrap();
    generation.precheck(&state).unwrap();
    generation.apply(&mut state);
    assert_eq!(
        seeded_copper_spec(&registries, &state, profile, &chunk, &[]),
        Some(copper.clone()),
        "a remote deposit cannot alter the local finite geology identity"
    );

    // Conversely, existing geology inside the generated chunk must continue
    // to reserve its exact footprint. Filtering remote history is not license
    // to duplicate matter where an earlier local deposit already exists.
    let local = validate_generate_geological_deposit(&registries, &state, copper.clone()).unwrap();
    local.precheck(&state).unwrap();
    local.apply(&mut state);
    assert_ne!(
        seeded_copper_spec(&registries, &state, profile, &chunk, &[])
            .map(|spec| spec.bounds().min()),
        Some(copper.bounds().min()),
        "local geological custody still prevents overlapping generated ore"
    );
}

#[test]
fn natural_districts_expose_all_four_materials_without_guaranteeing_any_one_at_spawn() {
    let registries = build_registries();
    let mut materials = BTreeSet::new();
    let mut missing = 0;
    let mut occupied = 0;
    let mut seeds_with_sources = 0;
    for seed_value in 0..28_u64 {
        let seed = WorldGenerationSeed::new(seed_value);
        let mut state = AppState::new();
        validate_generate_chunk(
            &registries,
            &state,
            seed,
            ChunkCoord::new(0, 0),
            BLOCK_STATE_STONE,
        )
        .unwrap()
        .commit(&mut state)
        .unwrap();
        let spawn = VoxelCoord::new(0, terrain_height(seed, 0, 0) + 1, 0);
        validate_admit_player(&registries, &state, spawn)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let before = calculate_matter_accounting(&state).unwrap().total();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        let mut current = 0;
        for record in state.surface().resources() {
            if record.commodity().form() == FORM_FOOD {
                continue;
            }
            current += 1;
            materials.insert(record.commodity());
            assert_eq!(record.kind(), SurfaceResourceKind::Opportunity);
            assert_eq!(
                record.lifecycle(),
                crate::surface::SurfaceResourceLifecycle::Available
            );
            assert_eq!(record.created_at(), crate::core::time::SimulationTick::ZERO);
            assert_eq!(
                state.world().block_at(record.position()),
                Some(BlockStateId::AIR)
            );
            let floor = VoxelCoord::new(
                record.position().x(),
                record.position().y() - 1,
                record.position().z(),
            );
            assert!(
                state
                    .world()
                    .block_at(floor)
                    .is_some_and(BlockStateId::is_natural_ground)
            );
            assert!(record.remaining_mass() > Mass::ZERO);
        }
        if current == 0 {
            missing += 1;
        } else {
            occupied += current;
            seeds_with_sources += 1;
        }
        assert!(calculate_matter_accounting(&state).unwrap().total() > before);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
        let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
            .unwrap()
            .into_state(&registries)
            .unwrap();
        assert_eq!(
            restored, state,
            "seed {seed_value} must persist natural raw materials"
        );
    }
    assert_eq!(
        materials,
        BTreeSet::from([
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            CommodityKey::new(MATERIAL_FLINT, FORM_LUMP),
            CommodityKey::new(MATERIAL_CLAY, FORM_LUMP),
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        ]),
        "random natural worlds must expose all primitive raw material paths"
    );
    assert!(seeds_with_sources >= 20 && occupied >= 30);
    assert!(
        missing <= 10,
        "some worlds may be sparse, not universally empty"
    );
}

#[test]
fn natural_weathered_copper_is_visible_finite_and_surveyable() {
    use crate::content::PROSPECTING_FIELD_INSPECTION;
    use crate::geology::{
        FieldProspectingRequest, validate_start_field_prospecting, visible_weathered_copper_sites,
    };
    use crate::world::validate_generate_natural_chunk;

    // Find a real seeded site through natural generation, not a fixture deposit.
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(4251902342231240388);
    let mut state = AppState::new();
    for x in 16..24 {
        let plan = validate_generate_natural_chunk(
            &registries,
            &state,
            seed,
            ChunkCoord::new(x, -10),
            BLOCK_STATE_STONE,
        )
        .unwrap();
        plan.commit(&mut state).unwrap();
        if state.geology().deposits().next().is_some() {
            break;
        }
    }
    let deposit = state
        .geology()
        .deposits()
        .next()
        .expect("seeded weathered copper");
    assert_eq!(
        deposit.commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE)
    );
    let site = deposit.bounds();
    let mass = deposit.remaining_mass();
    let position = site.min();
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), position)
    );
    assert!(
        state
            .surface()
            .available_resources_at(Some(position))
            .next()
            .is_none()
    );
    assert!(state.logistics().fluid_stores_at(position).next().is_none());
    assert!(visible_weathered_copper_sites(&registries, &state).is_empty());
    validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(visible_weathered_copper_sites(&registries, &state).contains(&position));
    let before = calculate_matter_accounting(&state).unwrap().total();
    let plan = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, site, MATERIAL_COPPER),
    )
    .unwrap();
    plan.commit(&mut state).unwrap();
    for _ in 0..350 {
        if state.player_work().active().is_none() {
            break;
        }
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert!(state.player_work().active().is_none());
    assert_eq!(
        state.geology().deposits().next().unwrap().remaining_mass(),
        mass
    );
    let assessment = crate::geology::assess_geological_knowledge(
        state.geological_knowledge(),
        site,
        MATERIAL_COPPER,
    );
    assert!(matches!(
        assessment.consistency(),
        crate::geology::GeologicalEvidenceConsistency::Compatible { .. }
    ));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, replay);
}

#[test]
fn seeded_district_sites_are_distinct_at_signed_chunk_boundaries() {
    let profile =
        WorldGenerationProfile::new(WorldGenerationSeed::new(0xD15A_9A19), BLOCK_STATE_STONE);
    let mut seen = BTreeSet::new();
    for x in -12..12 {
        for z in -12..12 {
            let chunk = ChunkCoord::new(x, z);
            if let Some((_, world_x, world_z)) = district_site(profile, chunk) {
                assert_eq!(
                    ChunkCoord::containing(VoxelCoord::new(world_x, 0, world_z)),
                    chunk
                );
                assert!(seen.insert((world_x, world_z)));
            }
        }
    }
    assert_eq!(
        seen.len(),
        12 * 12,
        "each 2x2 district has one site, across zero"
    );
}

#[test]
fn damp_grove_clay_bank_supports_bulk_gathering_without_regeneration() {
    use crate::world::{ChunkGenerationError, validate_generate_natural_chunk};

    let registries = build_registries();
    let commodity = CommodityKey::new(MATERIAL_CLAY, FORM_LUMP);
    // Search a bounded, disclosed set of ordinary landscapes, not fixture deposits.
    let (seed, coord, mut state, source) = (0..8_u64)
        .flat_map(|seed| {
            (-4..4).map(move |x| (WorldGenerationSeed::new(seed), ChunkCoord::new(x, 0)))
        })
        .find_map(|(seed, coord)| {
            let mut state = AppState::new();
            validate_generate_natural_chunk(&registries, &state, seed, coord, BLOCK_STATE_STONE)
                .unwrap()
                .commit(&mut state)
                .unwrap();
            let source = state
                .surface()
                .resources()
                .find(|record| {
                    record.commodity() == commodity
                        && record.remaining_mass() >= Mass::from_milligrams(24_000_000)
                })?
                .id();
            Some((seed, coord, state, source))
        })
        .expect("sampled natural landscapes must contain a clay bank");
    let resource = state.surface().get(source).unwrap();
    let position = resource.position();
    let initial_mass = resource.remaining_mass();
    assert!(initial_mass < Mass::from_milligrams(36_000_000));
    assert_eq!(
        super::super::habitat_at(seed, position.x(), position.z()),
        HabitatKind::DampGrove
    );
    assert_eq!(resource.kind(), SurfaceResourceKind::Opportunity);
    assert!(state.logistics().fluid_stores_at(position).next().is_none());
    assert!(
        state
            .world()
            .has_standing_clearance(registries.world(), position)
    );
    assert_eq!(
        state
            .surface()
            .available_resources_at(Some(position))
            .count(),
        1
    );

    let mut replay = AppState::new();
    validate_generate_natural_chunk(&registries, &replay, seed, coord, BLOCK_STATE_STONE)
        .unwrap()
        .commit(&mut replay)
        .unwrap();
    assert_eq!(replay, state);
    let carried = validate_admit_player(&registries, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let total = calculate_matter_accounting(&state).unwrap().total();
    let batch = Mass::from_milligrams(5_000_000);
    for _ in 0..2 {
        let option = player_surface_gathering_options(&registries, &state)
            .unwrap()
            .into_iter()
            .find(|option| option.resource() == source)
            .unwrap();
        validate_start_player_surface_gathering_option(&registries, &state, option, batch)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        for _ in 0..350 {
            if state.player_work().active().is_none() {
                break;
            }
            let _ = advance_tick(&registries, &mut state).unwrap();
        }
        assert!(state.player_work().active().is_none());
    }
    let gathered = Mass::from_milligrams(10_000_000);
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        initial_mass.checked_sub(gathered).unwrap()
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(commodity),
        gathered
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(replay, state);
    assert_eq!(
        validate_generate_natural_chunk(&registries, &replay, seed, coord, BLOCK_STATE_STONE).err(),
        Some(ChunkGenerationError::AlreadyGenerated { chunk: coord })
    );
}

#[test]
fn natural_stone_age_material_is_physically_gatherable_finite_and_persistent() {
    let registries = build_registries();
    let seed = WorldGenerationSeed::new(7);
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let spawn = VoxelCoord::new(0, terrain_height(seed, 0, 0) + 1, 0);
    validate_admit_player(&registries, &state, spawn)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_generate_player_neighborhood(&registries, &state)
        .unwrap()
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let resource = state
        .surface()
        .resources()
        .find(|record| record.commodity().form() != FORM_FOOD)
        .expect("seed 7 should expose a naturally generated primitive material");
    let source = resource.id();
    let commodity = resource.commodity();
    let position = resource.position();
    let before_mass = resource.remaining_mass();
    let total = calculate_matter_accounting(&state).unwrap().total();
    assert!(
        state.logistics().fluid_stores_at(position).next().is_none(),
        "generated raw material cannot overlap a finite spring"
    );
    crate::logistics::relocate_player_for_test(&mut state, position);
    let option = player_surface_gathering_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == source)
        .expect("a natural material source must be obtainable with ordinary player actions");
    let sample = Mass::from_milligrams(25_000);
    validate_start_player_surface_gathering_option(&registries, &state, option, sample)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..350 {
        if state.player_work().active().is_none() {
            break;
        }
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert!(
        state.player_work().active().is_none(),
        "raw material gathering must finish"
    );
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        before_mass.checked_sub(sample).unwrap(),
    );
    let carried = state.logistics().player().unwrap().carried_stockpile();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(commodity),
        sample
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), total);
    if let Some(expansion) = validate_generate_player_neighborhood(&registries, &state).unwrap() {
        // Walking to a nearby source may reveal another chunk. This can add
        // new finite material, but never refill the already worked source.
        expansion.commit(&mut state).unwrap();
    }
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        before_mass.checked_sub(sample).unwrap(),
        "new chunk generation cannot refill the original material parcel",
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(restored, state);
}
