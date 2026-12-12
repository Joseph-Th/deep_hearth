//! Behavioral coverage for player-performed field prospecting.

use super::abundance::resolve_region_abundance_bounds;
use super::*;
use crate::content::{
    EQUIPMENT_STONE_GEOLOGICAL_HAMMER, EQUIPMENT_STONE_PICK, FORM_HANDLE, FORM_ORE, FORM_TOOL,
    MATERIAL_COPPER, MATERIAL_STONE, MATERIAL_WOOD, PROSPECTING_DETAILED_FIELD_SURVEY,
    PROSPECTING_FIELD_INSPECTION, PROSPECTING_LOCAL_TRANSECT, PROSPECTING_REGIONAL_RECONNAISSANCE,
    build_registries,
};
use crate::core::quantity::{Energy, Mass, Pressure, Temperature};
use crate::core::state::{AppState, StateValidationError, validate_loaded_state};
use crate::core::time::TickSpan;
use crate::equipment::{EquipmentId, validate_assemble_equipment};
use crate::geology::{
    ExcavationHardnessEstimate, GeneratedDepositSpec, GeologicalEvidenceKind,
    GeologicalObservationId, validate_generate_geological_deposit,
};
use crate::inventory::{add_solid_stockpile_for_test, deposit_lot_for_test};
use crate::labor::{PlayerWork, PlayerWorkValidationError, ProspectingMethodId, ProspectingWork};
use crate::logistics::{
    PlayerEquipmentAccessError, place_equipment_for_fixture, validate_allocate_ground_stockpile,
    validate_initialize_player_logistics,
};
use crate::maintenance::calculate_condition_after_active_ticks;
use crate::material::{CommodityKey, CompositionComponent, MaterialComposition};
use crate::mining::{MiningTargetRequest, MiningTargetResolutionError, resolve_mining_target};
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope, validate_persistable_state};
use crate::player::validate_admit_player;
use crate::registry::Registries;
use crate::simulation::advance_tick;
use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::survival::{Vitality, assess_survival, initialize_player_survival, player_record};

fn one_voxel(x: i64) -> VoxelBounds {
    VoxelBounds::new(VoxelCoord::new(x, -1, 0), VoxelCoord::new(x + 1, 0, 1))
        .unwrap_or_else(|error| panic!("field prospecting bounds fixture failed: {error}"))
}

#[test]
fn generated_world_survey_requires_authority_over_the_entire_region() {
    use crate::content::BLOCK_STATE_STONE;
    use crate::logistics::project_player_standing_space;
    use crate::world::{
        ChunkCoord, WORLD_MAX_Y_EXCLUSIVE, WORLD_MIN_Y, WorldGenerationSeed,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let mut state = AppState::new();
    let seed = WorldGenerationSeed::new(7);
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
    let foot = (WORLD_MIN_Y + 1..WORLD_MAX_Y_EXCLUSIVE - 2)
        .rev()
        .map(|y| VoxelCoord::new(15, y, 5))
        .find(|&position| project_player_standing_space(&registries, &state, position))
        .expect("generated boundary must have standing space");
    validate_admit_player(&registries, &state, foot)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let local = VoxelBounds::new(foot, VoxelCoord::new(16, foot.y() + 1, 6)).unwrap();
    let crossing = VoxelBounds::new(foot, VoxelCoord::new(17, foot.y() + 1, 6)).unwrap();
    let request =
        |region| FieldProspectingRequest::new(PROSPECTING_LOCAL_TRANSECT, region, MATERIAL_COPPER);
    let before = state.clone();
    assert_eq!(
        validate_start_field_prospecting(&registries, &state, request(crossing)).err(),
        Some(FieldProspectingStartError::RegionOutsideGeneratedWorld)
    );
    assert_eq!(state, before);

    // Trusted loading must not admit the same invalid work through persistence.
    let mut tampered = state.clone();
    validate_start_field_prospecting(&registries, &tampered, request(local))
        .unwrap()
        .commit(&mut tampered)
        .unwrap();
    assert_eq!(validate_loaded_state(&registries, &tampered), Ok(()));
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &tampered)).unwrap();
    encoded["state"]["systems"]["player_work"]["active"]["Prospecting"]["work"]["region"] =
        serde_json::to_value(crossing).unwrap();
    let loaded: LoadedSaveEnvelope = serde_json::from_value(encoded).unwrap();
    assert_eq!(
        loaded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingRegionOutsideGeneratedWorld
        )))
    );

    let stale = validate_start_field_prospecting(&registries, &state, request(local)).unwrap();
    let expected = state.world().revision();
    validate_generate_chunk(
        &registries,
        &state,
        seed,
        ChunkCoord::new(1, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let actual = state.world().revision();
    let before = state.clone();
    assert_eq!(
        stale.commit(&mut state),
        Err(FieldProspectingCommitError::Work(
            crate::labor::PlayerWorkCommitError::StaleWorldRevision { expected, actual }
        ))
    );
    assert_eq!(state, before);
    let admitted =
        validate_start_field_prospecting(&registries, &state, request(crossing)).unwrap();
    let work = admitted.work();
    admitted.commit(&mut state).unwrap();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let completed = complete_prospecting_work(&registries, &mut state, work, "cross-chunk survey");
    assert_eq!(completed.region(), crossing);
    assert_eq!(completed.material(), MATERIAL_COPPER);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn player_prospecting_catalog_exposes_real_region_tradeoffs_and_only_local_usable_instruments() {
    let registries = build_registries();
    let mut state = AppState::new();
    let local_hammer = assemble_sampling_hammer(&registries, &mut state);
    let remote_hammer = assemble_sampling_hammer(&registries, &mut state);
    let region = one_voxel(42);
    place_equipment_for_fixture(&mut state, local_hammer, region.min());
    place_equipment_for_fixture(&mut state, remote_hammer, VoxelCoord::new(43, -1, 0));
    validate_admit_player(&registries, &state, region.min())
        .unwrap_or_else(|error| panic!("prospecting catalog player admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("prospecting catalog player commit failed: {error}"));

    let options = player_prospecting_options(&registries, &state, region)
        .unwrap_or_else(|error| panic!("player prospecting catalog failed: {error}"));
    assert!(
        options
            .windows(2)
            .all(|pair| pair[0].method() < pair[1].method()),
        "prospecting catalog must retain stable authored method order"
    );
    let inspection = options
        .iter()
        .find(|option| option.method() == PROSPECTING_FIELD_INSPECTION)
        .unwrap_or_else(|| panic!("one-voxel field inspection disappeared from player catalog"));
    let transect = options
        .iter()
        .find(|option| option.method() == PROSPECTING_LOCAL_TRANSECT)
        .unwrap_or_else(|| panic!("one-voxel local transect disappeared from player catalog"));
    assert!(inspection.duration() < transect.duration());
    assert!(inspection.abundance_uncertainty_ppm() > transect.abundance_uncertainty_ppm());
    assert!(!inspection.requires_equipment());

    let detailed = options
        .iter()
        .find(|option| option.method() == PROSPECTING_DETAILED_FIELD_SURVEY)
        .unwrap_or_else(|| panic!("detailed field survey disappeared from player catalog"));
    assert!(detailed.requires_equipment());
    assert_eq!(detailed.instruments().len(), 1);
    let instrument = detailed.instruments()[0];
    assert_eq!(instrument.equipment(), local_hammer);
    assert_ne!(instrument.condition_after(), instrument.condition());
    assert_ne!(instrument.equipment(), remote_hammer);

    let four_voxels = VoxelBounds::new(VoxelCoord::new(42, -1, 0), VoxelCoord::new(46, 0, 1))
        .unwrap_or_else(|error| panic!("four-voxel prospecting catalog bounds failed: {error}"));
    let broad = player_prospecting_options(&registries, &state, four_voxels)
        .unwrap_or_else(|error| panic!("broad prospecting catalog failed: {error}"));
    assert!(
        broad
            .iter()
            .all(|option| option.method() != PROSPECTING_FIELD_INSPECTION),
        "one-voxel inspection must not be offered for a four-voxel region"
    );
    assert!(
        broad
            .iter()
            .any(|option| option.method() == PROSPECTING_LOCAL_TRANSECT),
        "four-voxel local transect must remain available"
    );
}

#[test]
fn prospecting_rejects_player_outside_requested_region() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote-region prospecting survival setup failed: {error}"));
    let player_position = VoxelCoord::new(0, -1, 0);
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote-region prospecting logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote-region prospecting logistics commit failed: {error}")
        });
    let region = one_voxel(42);
    let before = state.clone();

    assert_eq!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
        )
        .err(),
        Some(FieldProspectingStartError::PlayerOutsideRegion {
            player_position,
            region,
        })
    );
    assert_eq!(state, before);
}

#[test]
fn remote_prospecting_equipment_rejects_access_before_provider_compatibility() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap_or_else(|error| {
        panic!("remote incompatible prospecting survival setup failed: {error}")
    });
    let equipment = assemble_stone_pick_for_wrong_provider_test(&registries, &mut state);
    let region = one_voxel(42);
    let player_position = region.min();
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| {
            panic!("remote incompatible prospecting logistics setup failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote incompatible prospecting logistics commit failed: {error}")
        });
    let equipment_position = VoxelCoord::new(43, -1, 0);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        equipment,
        equipment_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new_with_equipment(
                PROSPECTING_DETAILED_FIELD_SURVEY,
                region,
                MATERIAL_COPPER,
                equipment,
            ),
        )
        .err(),
        Some(FieldProspectingStartError::EquipmentAccess(
            PlayerEquipmentAccessError::RemoteKnownEquipment {
                equipment,
                equipment_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn instrumented_prospecting_rejects_known_remote_hammer() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("remote-hammer prospecting survival setup failed: {error}"));
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let region = one_voxel(42);
    let player_position = region.min();
    validate_initialize_player_logistics(&state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote-hammer prospecting logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote-hammer prospecting logistics commit failed: {error}")
        });
    let equipment_position = VoxelCoord::new(43, -1, 0);
    let revision = state.logistics().revision();
    state.logistics_state_mut().apply_equipment_placement(
        revision,
        revision + 1,
        hammer,
        equipment_position,
    );
    let before = state.clone();

    assert_eq!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new_with_equipment(
                PROSPECTING_DETAILED_FIELD_SURVEY,
                region,
                MATERIAL_COPPER,
                hammer,
            ),
        )
        .err(),
        Some(FieldProspectingStartError::EquipmentAccess(
            PlayerEquipmentAccessError::RemoteKnownEquipment {
                equipment: hammer,
                equipment_position,
                player_position,
            }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn dead_player_cannot_inspect_remote_sampling_equipment_during_prospecting_start() {
    use crate::survival::player_record_with_thermal_comfort;

    let registries = build_registries();
    let mut state = AppState::new();
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let region = one_voxel(42);
    let equipment_position = VoxelCoord::new(43, -1, 0);
    place_equipment_for_fixture(&mut state, hammer, equipment_position);
    validate_admit_player(&registries, &state, region.min())
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let request = FieldProspectingRequest::new_with_equipment(
        PROSPECTING_DETAILED_FIELD_SURVEY,
        region,
        MATERIAL_COPPER,
        hammer,
    );
    assert!(matches!(
        validate_start_field_prospecting(&registries, &state, request),
        Err(FieldProspectingStartError::EquipmentAccess(
            PlayerEquipmentAccessError::RemoteKnownEquipment { .. }
        ))
    ));
    let player = state.survival().player().copied().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record_with_thermal_comfort(
            player.metabolic_energy(),
            player.hydration(),
            Vitality::ZERO,
            player.nutrition(),
            player.vitality_recovery_remainder(),
            player.thermal_comfort_ppm(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    assert_eq!(
        validate_start_field_prospecting(&registries, &state, request).err(),
        Some(FieldProspectingStartError::Work(
            crate::labor::PlayerWorkStartError::PlayerDead,
        )),
    );
    assert_eq!(state, before);
}

#[test]
fn prospecting_token_rejects_logistics_change_before_commit() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("stale prospecting survival setup failed: {error}"));
    let region = one_voxel(42);
    validate_initialize_player_logistics(&state, region.min(), Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("stale prospecting logistics setup failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("stale prospecting logistics commit failed: {error}"));
    let validated = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("stale prospecting validation failed: {error}"));
    let expected = state.logistics().revision();
    validate_allocate_ground_stockpile(&state, region.min(), Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("stale prospecting competing allocation failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("stale prospecting competing allocation commit failed: {error}")
        });
    let actual = state.logistics().revision();
    let before = state.clone();

    assert_eq!(
        validated.commit(&mut state),
        Err(FieldProspectingCommitError::Work(
            crate::labor::PlayerWorkCommitError::StaleLogisticsRevision { expected, actual }
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn trusted_load_rejects_active_prospecting_with_player_outside_region() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(42);
    let player_position = region.min();
    validate_admit_player(&registries, &state, player_position)
        .unwrap_or_else(|error| panic!("remote-load prospecting player admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote-load prospecting player admission commit failed: {error}")
        });
    validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("remote-load prospecting validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote-load prospecting commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    validate_persistable_state(&registries, &state)
        .unwrap_or_else(|error| panic!("remote-load prospecting baseline must persist: {error}"));

    let remote_position = VoxelCoord::new(0, -1, 0);
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("remote-load prospecting serialization failed: {error}"));
    encoded["state"]["systems"]["logistics"]["player"]["body"]["foot_position"] = serde_json::json!({
        "x_nanometers": 500_000_000_i64,
        "y_nanometers": -1_000_000_000_i64,
        "z_nanometers": 500_000_000_i64
    });
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("remote-load prospecting decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingPlayerOutsideRegion {
                player_position: remote_position,
                region,
            }
        )))
    );
}

#[test]
fn trusted_load_rejects_remote_prospecting_equipment_before_condition_state() {
    let registries = build_registries();
    let mut state = AppState::new();
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let region = one_voxel(42);
    let player_position = region.min();
    place_equipment_for_fixture(&mut state, hammer, player_position);
    validate_admit_player(&registries, &state, player_position)
        .unwrap_or_else(|error| {
            panic!("remote equipment load prospecting player admission failed: {error}")
        })
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("remote equipment load prospecting player admission commit failed: {error}")
        });
    validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new_with_equipment(
            PROSPECTING_DETAILED_FIELD_SURVEY,
            region,
            MATERIAL_COPPER,
            hammer,
        ),
    )
    .unwrap_or_else(|error| panic!("remote equipment load prospecting validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("remote equipment load prospecting commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    validate_persistable_state(&registries, &state).unwrap_or_else(|error| {
        panic!("remote equipment load prospecting baseline must persist: {error}")
    });

    let equipment_position = VoxelCoord::new(
        player_position.x() + 1,
        player_position.y(),
        player_position.z(),
    );
    let mut encoded =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("remote equipment load prospecting serialization failed: {error}")
        });
    encoded["state"]["systems"]["logistics"]["equipment_locations"][hammer.value().to_string()] = serde_json::json!({
        "x": equipment_position.x(),
        "y": equipment_position.y(),
        "z": equipment_position.z()
    });
    encoded["state"]["systems"]["equipment"]["records"][hammer.value().to_string()]["condition"] =
        serde_json::json!(999_999_u32);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded)
        .unwrap_or_else(|error| panic!("remote equipment load prospecting decode failed: {error}"));

    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingEquipmentAccess(
                PlayerEquipmentAccessError::RemoteKnownEquipment {
                    equipment: hammer,
                    equipment_position,
                    player_position,
                }
            )
        )))
    );
}

fn make_next_tick_fatal(registries: &Registries, state: &mut AppState) {
    let physiology = registries.survival().physiology();
    let player = state
        .survival()
        .player()
        .copied()
        .unwrap_or_else(|| panic!("fatal prospecting fixture player disappeared"));
    let expected_revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        expected_revision,
        expected_revision + 1,
        player_record(
            Energy::ZERO,
            player.hydration(),
            Vitality::from_parts_per_million_unchecked(
                physiology.starvation_vitality_loss_ppm_per_tick(),
            ),
            player.nutrition(),
            player.vitality_recovery_remainder(),
        ),
    );
}

#[test]
fn voluntary_prospecting_stop_retains_instrument_wear_without_evidence() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state).unwrap();
    let region = one_voxel(42);
    insert_copper(&registries, &mut state, region);
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let request = FieldProspectingRequest::new_with_equipment(
        PROSPECTING_DETAILED_FIELD_SURVEY,
        region,
        MATERIAL_COPPER,
        hammer,
    );
    let start = validate_start_field_prospecting(&registries, &state, request).unwrap();
    let work = start.work();
    start.commit(&mut state).unwrap();
    let trace = work.equipment_trace().unwrap();
    let wear = registries
        .labor()
        .get_prospecting(PROSPECTING_DETAILED_FIELD_SURVEY)
        .unwrap()
        .equipment()
        .unwrap()
        .condition_wear_ppm_per_active_tick(trace.definition())
        .unwrap();
    let active = state.player_work().active().unwrap();
    let knowledge = state.geological_knowledge().clone();
    for elapsed in [0, 1] {
        let mut branch = state.clone();
        for _ in 0..elapsed {
            let _ = advance_tick(&registries, &mut branch).unwrap();
        }
        let clock = branch.control_tick();
        assert_eq!(
            crate::labor::cancel_player_work(&registries, &mut branch),
            Ok(active)
        );
        assert_eq!(branch.control_tick(), clock);
        assert_eq!(branch.geological_knowledge(), &knowledge);
        assert_eq!(
            branch
                .equipment()
                .get_equipment(hammer)
                .unwrap()
                .condition(),
            calculate_condition_after_active_ticks(wear, trace.condition(), TickSpan::new(elapsed))
        );
        assert!(branch.player_work().active().is_none());
        assert_eq!(validate_loaded_state(&registries, &branch), Ok(()));
        let _ = validate_start_field_prospecting(&registries, &branch, request)
            .unwrap()
            .commit(&mut branch)
            .unwrap();
        assert_eq!(validate_loaded_state(&registries, &branch), Ok(()));
    }
}

#[test]
fn fatal_tick_interrupts_unfinished_equipment_prospecting_without_evidence_but_with_elapsed_wear() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal prospecting survival setup failed: {error}"));
    let region = one_voxel(42);
    insert_copper(&registries, &mut state, region);
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let condition_before = state
        .equipment()
        .get_equipment(hammer)
        .unwrap_or_else(|| panic!("fatal prospecting hammer disappeared"))
        .condition();
    let knowledge_revision_before = state.geological_knowledge().revision();
    let next_observation_before = state.geological_knowledge().next_observation_id();
    let start = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new_with_equipment(
            PROSPECTING_DETAILED_FIELD_SURVEY,
            region,
            MATERIAL_COPPER,
            hammer,
        ),
    )
    .unwrap_or_else(|error| panic!("fatal prospecting validation failed: {error}"));
    let work = start.work();
    assert!(work.completes_at().value() > state.tick().value() + 1);
    let trace = work
        .equipment_trace()
        .unwrap_or_else(|| panic!("fatal prospecting work lost its instrument trace"));
    let wear = registries
        .labor()
        .get_prospecting(PROSPECTING_DETAILED_FIELD_SURVEY)
        .and_then(|method| method.equipment())
        .and_then(|profile| profile.condition_wear_ppm_per_active_tick(trace.definition()))
        .unwrap_or_else(|| panic!("fatal prospecting instrument wear disappeared"));
    let expected_condition =
        calculate_condition_after_active_ticks(wear, condition_before, TickSpan::new(1));
    start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("fatal prospecting commit failed: {error}"));
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal prospecting tick failed: {error}"));

    assert_eq!(outcome.field_prospecting(), None);
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.survival().player().map(|player| player.vitality()),
        Some(Vitality::ZERO)
    );
    assert_eq!(
        state.geological_knowledge().revision(),
        knowledge_revision_before
    );
    assert_eq!(
        state.geological_knowledge().next_observation_id(),
        next_observation_before
    );
    assert_eq!(state.geological_knowledge().observations().count(), 0);
    assert_eq!(
        state
            .equipment()
            .get_equipment(hammer)
            .map(|record| record.condition()),
        Some(expected_condition),
        "fatal interruption must retain wear from the elapsed prospecting tick"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("fatal prospecting state audit failed: {error}"));

    let post_death = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("post-death prospecting tick failed: {error}"));
    assert_eq!(post_death.field_prospecting(), None);
    assert_eq!(state.geological_knowledge().observations().count(), 0);
}

#[test]
fn prospecting_due_on_fatal_tick_records_evidence_before_attention_is_released() {
    let (registries, mut state) = inspection_ready_to_complete_fixture();
    let active = state
        .player_work()
        .active()
        .unwrap_or_else(|| panic!("fatal due prospecting work disappeared"));
    let PlayerWork::Prospecting { work } = active else {
        panic!("fatal due prospecting fixture has wrong player-work kind: {active:?}");
    };
    assert_eq!(work.completes_at().value(), state.tick().value() + 1);
    let next_observation_before = state.geological_knowledge().next_observation_id();
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal due prospecting tick failed: {error}"));

    let observation = outcome
        .field_prospecting()
        .unwrap_or_else(|| panic!("prospecting due on fatal tick did not complete"));
    assert_eq!(
        observation.observation(),
        GeologicalObservationId::new(next_observation_before)
    );
    assert_eq!(observation.observation_count(), 1);
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.survival().player().map(|player| player.vitality()),
        Some(Vitality::ZERO)
    );
    assert_eq!(state.geological_knowledge().observations().count(), 1);
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("fatal due prospecting state audit failed: {error}"));
}

#[test]
fn local_transect_reduces_repeated_point_work_without_revealing_an_exact_target() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("local-transect survival setup failed: {error}"));
    let region = horizontal_region(50, 4);
    let target_region = one_voxel(52);
    insert_copper(&registries, &mut state, target_region);

    let transect = registries
        .labor()
        .get_prospecting(PROSPECTING_LOCAL_TRANSECT)
        .copied()
        .unwrap_or_else(|| panic!("local-transect definition disappeared"));
    let inspection = registries
        .labor()
        .get_prospecting(PROSPECTING_FIELD_INSPECTION)
        .copied()
        .unwrap_or_else(|| panic!("field-inspection definition disappeared"));
    assert_eq!(transect.maximum_region_voxels(), 4);
    assert_eq!(transect.abundance_uncertainty_ppm(), 75_000);
    assert!(
        transect.duration().value() < inspection.duration().value() * 4,
        "one bounded transect should cost less active time than four independent point inspections"
    );
    assert!(matches!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
        ),
        Err(FieldProspectingStartError::RegionTooLarge {
            actual: 4,
            maximum: 1,
        })
    ));

    let work = start_prospecting(&registries, &mut state, PROSPECTING_LOCAL_TRANSECT, region);
    let observation = complete_prospecting_work(&registries, &mut state, work, "local transect");
    assert_eq!(observation.method(), PROSPECTING_LOCAL_TRANSECT);
    assert_eq!(observation.region(), region);
    assert_eq!(
        observation.evidence(),
        GeologicalEvidenceKind::SurfaceExposure
    );
    let finding = state
        .geological_knowledge()
        .get_observation(observation.observation())
        .and_then(|record| record.finding(MATERIAL_COPPER))
        .unwrap_or_else(|| panic!("local-transect finding disappeared"));
    assert_eq!((finding.lower_ppm(), finding.upper_ppm()), (0, 1_000_000));
    assert_eq!(
        resolve_mining_target(
            &state,
            MiningTargetRequest::new(target_region, MATERIAL_COPPER),
        ),
        Err(
            MiningTargetResolutionError::EvidenceInsufficientToResolveTarget {
                material: MATERIAL_COPPER,
                region: target_region,
            }
        ),
        "area evidence must narrow search effort without leaking the exact occupied voxel"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("local-transect final audit failed: {error}"));
}

#[test]
fn positive_local_transect_stays_area_evidence_even_with_one_hidden_deposit() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("positive local-transect survival setup failed: {error}"));
    let region = horizontal_region(60, 4);
    let requested_voxel = one_voxel(62);
    insert_copper(&registries, &mut state, region);

    let work = start_prospecting(&registries, &mut state, PROSPECTING_LOCAL_TRANSECT, region);
    let observation =
        complete_prospecting_work(&registries, &mut state, work, "positive local transect");
    let finding = state
        .geological_knowledge()
        .get_observation(observation.observation())
        .and_then(|record| record.finding(MATERIAL_COPPER))
        .unwrap_or_else(|| panic!("positive local-transect finding disappeared"));
    assert_eq!(
        (finding.lower_ppm(), finding.upper_ppm()),
        (925_000, 1_000_000)
    );
    assert_eq!(
        resolve_mining_target(
            &state,
            MiningTargetRequest::new(requested_voxel, MATERIAL_COPPER),
        ),
        Err(
            MiningTargetResolutionError::EvidenceInsufficientToResolveTarget {
                material: MATERIAL_COPPER,
                region,
            }
        ),
        "positive area evidence must require real local refinement instead of revealing the hidden deposit through a narrow query"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("positive local-transect final audit failed: {error}"));
}

fn horizontal_region(start_x: i64, width: i64) -> VoxelBounds {
    VoxelBounds::new(
        VoxelCoord::new(start_x, -1, 0),
        VoxelCoord::new(start_x + width, 0, 1),
    )
    .unwrap_or_else(|error| panic!("regional prospecting bounds fixture failed: {error}"))
}

fn insert_copper(registries: &Registries, state: &mut AppState, region: VoxelBounds) {
    let spec = GeneratedDepositSpec::new(
        region,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
        Pressure::from_pascals(350_000_000),
        MaterialComposition::pure(MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("field prospecting deposit fixture failed: {error}"));
    validate_generate_geological_deposit(registries, state, spec)
        .unwrap_or_else(|error| panic!("field prospecting deposit insertion failed: {error}"))
        .apply(state);
}

#[test]
fn regional_reconnaissance_trades_precision_for_footprint_then_local_inspection_resolves_target() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("regional prospecting survival setup failed: {error}"));
    let region = horizontal_region(40, 4);
    let target_region = one_voxel(42);
    insert_copper(&registries, &mut state, target_region);

    assert!(matches!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
        ),
        Err(FieldProspectingStartError::RegionTooLarge {
            actual: 4,
            maximum: 1,
        })
    ));

    let regional_work = start_prospecting(
        &registries,
        &mut state,
        PROSPECTING_REGIONAL_RECONNAISSANCE,
        region,
    );
    let regional_duration = prospecting_duration(&registries, PROSPECTING_REGIONAL_RECONNAISSANCE);
    assert!(
        regional_duration > prospecting_duration(&registries, PROSPECTING_DETAILED_FIELD_SURVEY),
        "regional reconnaissance should trade more elapsed field time for broader coverage"
    );
    let observation = complete_prospecting_work(
        &registries,
        &mut state,
        regional_work,
        "regional prospecting",
    );
    assert_eq!(observation.method(), PROSPECTING_REGIONAL_RECONNAISSANCE);
    assert_eq!(observation.region(), region);
    assert_eq!(
        observation.evidence(),
        GeologicalEvidenceKind::LooseIndicator
    );
    let finding = state
        .geological_knowledge()
        .get_observation(observation.observation())
        .and_then(|record| record.finding(MATERIAL_COPPER))
        .unwrap_or_else(|| panic!("regional prospecting finding disappeared"));
    assert_eq!((finding.lower_ppm(), finding.upper_ppm()), (0, 1_000_000));
    assert_eq!(
        resolve_mining_target(
            &state,
            MiningTargetRequest::new(target_region, MATERIAL_COPPER),
        ),
        Err(
            MiningTargetResolutionError::EvidenceInsufficientToResolveTarget {
                material: MATERIAL_COPPER,
                region: target_region,
            }
        )
    );

    let work = start_inspection(&registries, &mut state, target_region);
    let _ = complete_prospecting_work(&registries, &mut state, work, "local refinement");
    let target = resolve_mining_target(
        &state,
        MiningTargetRequest::new(target_region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("local refinement did not resolve target: {error}"));
    assert_eq!(target.region(), target_region);
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("regional refinement final audit failed: {error}"));
}

fn insert_low_grade_copper(registries: &Registries, state: &mut AppState, region: VoxelBounds) {
    let composition = MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_COPPER, 75_000),
        CompositionComponent::new(MATERIAL_STONE, 925_000),
    ])
    .unwrap_or_else(|error| panic!("low-grade prospecting composition failed: {error}"));
    let spec = GeneratedDepositSpec::new(
        region,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        Mass::from_milligrams(1_000_000),
        Temperature::from_millikelvin(293_150),
        Pressure::from_pascals(350_000_000),
        composition,
    )
    .unwrap_or_else(|error| panic!("low-grade prospecting deposit fixture failed: {error}"));
    validate_generate_geological_deposit(registries, state, spec)
        .unwrap_or_else(|error| panic!("low-grade prospecting deposit insertion failed: {error}"))
        .apply(state);
}

fn start_prospecting(
    registries: &Registries,
    state: &mut AppState,
    method: ProspectingMethodId,
    region: VoxelBounds,
) -> ProspectingWork {
    let start = validate_start_field_prospecting(
        registries,
        state,
        FieldProspectingRequest::new(method, region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("field prospecting start failed: {error}"));
    let work = start.work();
    start
        .commit(state)
        .unwrap_or_else(|error| panic!("field prospecting commit failed: {error}"));
    work
}

fn start_inspection(
    registries: &Registries,
    state: &mut AppState,
    region: VoxelBounds,
) -> ProspectingWork {
    start_prospecting(registries, state, PROSPECTING_FIELD_INSPECTION, region)
}

fn complete_prospecting_work(
    registries: &Registries,
    state: &mut AppState,
    work: ProspectingWork,
    context: &'static str,
) -> FieldProspectingOutcome {
    let mut completed = None;
    while state.tick() < work.completes_at() {
        let outcome = advance_tick(registries, state)
            .unwrap_or_else(|error| panic!("{context} tick failed: {error}"));
        if state.tick() < work.completes_at() {
            assert_eq!(outcome.field_prospecting(), None);
        } else {
            completed = outcome.field_prospecting();
        }
    }
    completed.unwrap_or_else(|| panic!("{context} did not complete"))
}

fn assemble_sampling_hammer(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(650_000))
        .unwrap_or_else(|error| panic!("sampling-hammer assembly stockpile failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(500_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(150_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("sampling-hammer assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_GEOLOGICAL_HAMMER, source)
        .unwrap_or_else(|error| panic!("sampling-hammer assembly failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("sampling-hammer assembly commit failed: {error}"))
}

fn assemble_stone_pick_for_wrong_provider_test(
    registries: &Registries,
    state: &mut AppState,
) -> EquipmentId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("wrong-provider pick assembly stockpile failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(800_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
    ] {
        deposit_lot_for_test(
            registries,
            state,
            source,
            commodity,
            mass,
            Temperature::from_millikelvin(293_150),
        )
        .unwrap_or_else(|error| panic!("wrong-provider pick assembly material failed: {error}"));
    }
    validate_assemble_equipment(registries, state, EQUIPMENT_STONE_PICK, source)
        .unwrap_or_else(|error| panic!("wrong-provider pick assembly failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| panic!("wrong-provider pick assembly commit failed: {error}"))
}

fn admit_prospecting_player(
    registries: &Registries,
    state: &mut AppState,
    region: VoxelBounds,
    equipment: Option<EquipmentId>,
) {
    let position = region.min();
    if let Some(equipment) = equipment {
        place_equipment_for_fixture(state, equipment, position);
    }
    validate_admit_player(registries, state, position)
        .unwrap_or_else(|error| panic!("prospecting persistence player admission failed: {error}"))
        .commit(state)
        .unwrap_or_else(|error| {
            panic!("prospecting persistence player admission commit failed: {error}")
        });
}

fn prospecting_duration(registries: &Registries, method: ProspectingMethodId) -> u64 {
    registries
        .labor()
        .get_prospecting(method)
        .unwrap_or_else(|| panic!("prospecting definition {method:?} disappeared"))
        .duration()
        .value()
}

fn inspection_ready_to_complete_fixture() -> (Registries, AppState) {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(40);
    insert_copper(&registries, &mut state, region);
    admit_prospecting_player(&registries, &mut state, region, None);
    let work = start_inspection(&registries, &mut state, region);
    let remaining = work
        .completes_at()
        .value()
        .checked_sub(state.tick().value())
        .unwrap_or_else(|| panic!("prospecting exhaustion completion precedes start"));
    for _ in 1..remaining {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("prospecting exhaustion setup tick failed: {error}"));
    }
    validate_persistable_state(&registries, &state)
        .unwrap_or_else(|error| panic!("prospecting exhaustion baseline must persist: {error}"));
    (registries, state)
}

#[test]
fn trusted_load_rejects_active_prospecting_without_completion_observation_id() {
    let (registries, state) = inspection_ready_to_complete_fixture();
    let mut encoded =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("prospecting observation-id exhaustion serialization failed: {error}")
        });
    encoded["state"]["systems"]["geological_knowledge"]["next_observation_id"] =
        serde_json::json!(u32::MAX);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded).unwrap_or_else(|error| {
        panic!("prospecting observation-id exhaustion decode failed: {error}")
    });
    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingObservationIdExhausted
        )))
    );
}

#[test]
fn trusted_load_rejects_active_prospecting_without_completion_knowledge_revision() {
    let (registries, state) = inspection_ready_to_complete_fixture();
    let mut encoded =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("prospecting knowledge revision exhaustion serialization failed: {error}")
        });
    encoded["state"]["systems"]["geological_knowledge"]["revision"] = serde_json::json!(u64::MAX);
    let decoded: LoadedSaveEnvelope = serde_json::from_value(encoded).unwrap_or_else(|error| {
        panic!("prospecting knowledge revision exhaustion decode failed: {error}")
    });
    assert_eq!(
        decoded.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingKnowledgeRevisionExhausted
        )))
    );
}

#[test]
fn prospecting_admission_reserves_completion_identity_and_owner_revisions() {
    let registries = build_registries();
    let mut state = AppState::new();
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    let region = one_voxel(41);
    admit_prospecting_player(&registries, &mut state, region, Some(hammer));
    let encoded =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("prospecting revision-budget serialization failed: {error}")
        });

    let cases = [
        (
            "observation-id",
            FieldProspectingStartError::ObservationIdExhausted,
        ),
        (
            "knowledge-revision",
            FieldProspectingStartError::KnowledgeRevisionExhausted,
        ),
        (
            "equipment-revision",
            FieldProspectingStartError::EquipmentRevisionExhausted,
        ),
    ];
    for (case, expected) in cases {
        let mut candidate = encoded.clone();
        let request = match case {
            "observation-id" => {
                candidate["state"]["systems"]["geological_knowledge"]["next_observation_id"] =
                    serde_json::json!(u32::MAX);
                FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER)
            }
            "knowledge-revision" => {
                candidate["state"]["systems"]["geological_knowledge"]["revision"] =
                    serde_json::json!(u64::MAX);
                FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER)
            }
            "equipment-revision" => {
                candidate["state"]["systems"]["equipment"]["revision"] =
                    serde_json::json!(u64::MAX);
                FieldProspectingRequest::new_with_equipment(
                    PROSPECTING_DETAILED_FIELD_SURVEY,
                    region,
                    MATERIAL_COPPER,
                    hammer,
                )
            }
            _ => unreachable!("bounded prospecting revision-budget case"),
        };
        let decoded: LoadedSaveEnvelope = serde_json::from_value(candidate)
            .unwrap_or_else(|error| panic!("prospecting revision-budget decode failed: {error}"));
        let loaded = decoded.into_state(&registries).unwrap_or_else(|error| {
            panic!("idle exhausted prospecting completion owner should load: {error}")
        });
        let before = loaded.clone();

        assert_eq!(
            validate_start_field_prospecting(&registries, &loaded, request).err(),
            Some(expected)
        );
        assert_eq!(loaded, before);
    }
}

#[test]
fn field_inspection_is_timed_survival_costed_and_records_uncertain_evidence() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("field prospecting survival setup failed: {error}"));
    let region = one_voxel(0);
    insert_copper(&registries, &mut state, region);
    let survival_before = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("field prospecting survival state disappeared"));

    let start = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER),
    )
    .unwrap_or_else(|error| panic!("field prospecting start failed: {error}"));
    let resource_budget = start.resource_budget();
    let work = start.work();
    start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("field prospecting commit failed: {error}"));
    assert!(matches!(
        state.player_work().active(),
        Some(PlayerWork::Prospecting { .. })
    ));
    assert_eq!(state.geological_knowledge().observations().count(), 0);

    let observation = complete_prospecting_work(&registries, &mut state, work, "field prospecting");
    assert_eq!(observation.method(), PROSPECTING_FIELD_INSPECTION);
    assert_eq!(observation.region(), region);
    assert_eq!(observation.material(), MATERIAL_COPPER);
    assert_eq!(
        observation.evidence(),
        GeologicalEvidenceKind::SurfaceExposure
    );
    assert_eq!(state.player_work().active(), None);

    let record = state
        .geological_knowledge()
        .get_observation(observation.observation())
        .unwrap_or_else(|| panic!("field prospecting observation disappeared"));
    let finding = record
        .finding(MATERIAL_COPPER)
        .unwrap_or_else(|| panic!("field prospecting copper finding disappeared"));
    assert_eq!(finding.lower_ppm(), 850_000);
    assert_eq!(finding.upper_ppm(), 1_000_000);
    assert_eq!(
        record.resource_mass(),
        None,
        "surface inspection must not reveal localized resource scale"
    );
    let survival_after = assess_survival(&registries, &state)
        .unwrap_or_else(|| panic!("field prospecting final survival state disappeared"));
    assert_eq!(
        survival_before.metabolic_energy().nanojoules()
            - survival_after.metabolic_energy().nanojoules(),
        resource_budget.metabolic_energy().nanojoules(),
        "prospecting admission duration must equal the exact number of charged field-work ticks"
    );
    assert_eq!(
        survival_before.hydration().microliters() - survival_after.hydration().microliters(),
        resource_budget.hydration().microliters(),
        "prospecting hydration budgeting must match realized field-work cost"
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("field prospecting final audit failed: {error}"));
}

#[test]
fn empty_ground_produces_uncertain_negative_evidence_without_hidden_presence_oracle() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("empty prospecting survival setup failed: {error}"));
    let region = one_voxel(10);
    let work = start_inspection(&registries, &mut state, region);
    let observation = complete_prospecting_work(&registries, &mut state, work, "empty prospecting");
    let finding = state
        .geological_knowledge()
        .get_observation(observation.observation())
        .and_then(|record| record.finding(MATERIAL_COPPER))
        .unwrap_or_else(|| panic!("empty prospecting finding disappeared"));
    assert_eq!(finding.lower_ppm(), 0);
    assert_eq!(finding.upper_ppm(), 150_000);
}

#[test]
fn regional_abundance_includes_uncovered_ground_in_lower_bound() {
    let registries = build_registries();
    let mut state = AppState::new();
    let west = one_voxel(0);
    let region = VoxelBounds::new(VoxelCoord::new(0, -1, 0), VoxelCoord::new(2, 0, 1))
        .unwrap_or_else(|error| panic!("regional prospecting bounds failed: {error}"));
    insert_copper(&registries, &mut state, west);

    assert_eq!(
        resolve_region_abundance_bounds(&state, region, MATERIAL_COPPER, 25_000),
        (0, 1_000_000)
    );
}

#[test]
fn adjacent_deposits_jointly_cover_regional_abundance() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = VoxelBounds::new(VoxelCoord::new(0, -1, 0), VoxelCoord::new(2, 0, 1))
        .unwrap_or_else(|error| panic!("joint prospecting bounds failed: {error}"));
    insert_low_grade_copper(&registries, &mut state, one_voxel(0));
    insert_copper(&registries, &mut state, one_voxel(1));

    assert_eq!(
        resolve_region_abundance_bounds(&state, region, MATERIAL_COPPER, 25_000),
        (50_000, 1_000_000)
    );
}

#[test]
fn overlapping_deposits_all_contribute_to_regional_abundance_range() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(0);
    insert_low_grade_copper(&registries, &mut state, region);
    insert_copper(&registries, &mut state, region);

    assert_eq!(
        resolve_region_abundance_bounds(&state, region, MATERIAL_COPPER, 25_000),
        (50_000, 1_000_000)
    );
}

#[test]
fn prebounded_multivoxel_prospecting_matches_global_geology_projections() {
    use super::abundance::resolve_region_abundance_bounds_from_deposits;
    use super::hardness::{
        resolve_region_excavation_hardness, resolve_region_excavation_hardness_from_deposits,
    };
    use super::resource_mass::{
        resolve_region_resource_mass, resolve_region_resource_mass_from_deposits,
    };
    use crate::geology::GeologicalDepositLifecycle;

    let registries = build_registries();
    let mut state = AppState::new();
    let region = horizontal_region(0, 4);
    insert_low_grade_copper(&registries, &mut state, one_voxel(0));
    insert_copper(&registries, &mut state, one_voxel(1));
    insert_low_grade_copper(&registries, &mut state, one_voxel(1));
    insert_copper(&registries, &mut state, one_voxel(3));
    let depleted = state
        .geology()
        .deposits()
        .last()
        .expect("four deposited bodies exist")
        .id();
    let at = state.tick();
    let next_revision = state.geology().revision() + 1;
    state.geology_state_mut().apply_extraction(
        depleted,
        Mass::from_milligrams(1_000_000),
        at,
        next_revision,
    );
    insert_copper(&registries, &mut state, one_voxel(100));

    let local_deposits = state
        .geology()
        .deposits()
        .filter(|deposit| {
            deposit.lifecycle() == GeologicalDepositLifecycle::Available
                && deposit.bounds().has_intersection(region)
        })
        .collect::<Vec<_>>();
    assert_eq!(
        local_deposits.len(),
        3,
        "remote and depleted bodies are excluded"
    );

    for sampled in [
        one_voxel(0),
        one_voxel(1),
        one_voxel(2),
        one_voxel(3),
        region,
    ] {
        for material in [MATERIAL_COPPER, MATERIAL_STONE] {
            assert_eq!(
                resolve_region_abundance_bounds_from_deposits(
                    local_deposits.iter().copied(),
                    sampled,
                    material,
                    25_000,
                ),
                resolve_region_abundance_bounds(&state, sampled, material, 25_000),
                "abundance diverged in {sampled:?} for {material:?}"
            );
            assert_eq!(
                resolve_region_excavation_hardness_from_deposits(
                    local_deposits.iter().copied(),
                    sampled,
                    material,
                    Pressure::from_pascals(50_000_000),
                ),
                resolve_region_excavation_hardness(
                    &state,
                    sampled,
                    material,
                    Pressure::from_pascals(50_000_000),
                ),
                "hardness diverged in {sampled:?} for {material:?}"
            );
            assert_eq!(
                resolve_region_resource_mass_from_deposits(
                    local_deposits.iter().copied(),
                    sampled,
                    material,
                    Mass::from_milligrams(1_000_000),
                ),
                resolve_region_resource_mass(
                    &state,
                    sampled,
                    material,
                    Mass::from_milligrams(1_000_000),
                ),
                "resource-mass scale diverged in {sampled:?} for {material:?}"
            );
        }
    }
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn field_inspection_rejects_region_larger_than_authored_local_footprint() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("large prospecting survival setup failed: {error}"));
    let region = VoxelBounds::new(VoxelCoord::new(0, -1, 0), VoxelCoord::new(2, 0, 1))
        .unwrap_or_else(|error| panic!("large prospecting bounds failed: {error}"));

    assert!(matches!(
        validate_start_field_prospecting(
            &registries,
            &state,
            FieldProspectingRequest::new(PROSPECTING_FIELD_INSPECTION, region, MATERIAL_COPPER,),
        ),
        Err(FieldProspectingStartError::RegionTooLarge {
            actual: 2,
            maximum: 1,
        })
    ));
    assert_eq!(state.player_work().active(), None);
    assert_eq!(state.geological_knowledge().observations().count(), 0);
}

#[test]
fn completed_field_inspection_provides_the_evidence_required_for_mining_target_resolution() {
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("target prospecting survival setup failed: {error}"));
    let region = one_voxel(20);
    insert_copper(&registries, &mut state, region);
    assert!(
        resolve_mining_target(&state, MiningTargetRequest::new(region, MATERIAL_COPPER)).is_err()
    );

    let work = start_inspection(&registries, &mut state, region);
    let _ = complete_prospecting_work(&registries, &mut state, work, "target prospecting");
    let target = resolve_mining_target(&state, MiningTargetRequest::new(region, MATERIAL_COPPER))
        .unwrap_or_else(|error| panic!("field evidence did not resolve mining target: {error}"));
    assert_eq!(target.region(), region);
    assert_eq!(target.material(), MATERIAL_COPPER);
}

#[test]
fn detailed_field_survey_refines_ambiguous_surface_evidence_into_a_mining_target() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(25);
    insert_low_grade_copper(&registries, &mut state, region);
    let request = MiningTargetRequest::new(region, MATERIAL_COPPER);
    let hammer = assemble_sampling_hammer(&registries, &mut state);
    admit_prospecting_player(&registries, &mut state, region, Some(hammer));

    let field_work = start_prospecting(
        &registries,
        &mut state,
        PROSPECTING_FIELD_INSPECTION,
        region,
    );
    let field_duration = field_work
        .completes_at()
        .value()
        .checked_sub(field_work.started_at().value())
        .unwrap_or_else(|| panic!("surface refinement completion precedes admission"));
    let _ = complete_prospecting_work(
        &registries,
        &mut state,
        field_work,
        "surface refinement prospecting",
    );
    assert_eq!(
        resolve_mining_target(&state, request),
        Err(
            MiningTargetResolutionError::EvidenceInsufficientToResolveTarget {
                material: MATERIAL_COPPER,
                region,
            }
        )
    );
    let surface_record = state
        .geological_knowledge()
        .observations()
        .last()
        .unwrap_or_else(|| panic!("surface refinement observation disappeared"));
    let surface = surface_record
        .finding(MATERIAL_COPPER)
        .unwrap_or_else(|| panic!("surface refinement finding disappeared"));
    assert_eq!((surface.lower_ppm(), surface.upper_ppm()), (0, 225_000));
    assert_eq!(
        surface_record.excavation_hardness(),
        None,
        "equipment-free surface inspection must not reveal excavation resistance"
    );

    let detailed_start = validate_start_field_prospecting(
        &registries,
        &state,
        FieldProspectingRequest::new_with_equipment(
            PROSPECTING_DETAILED_FIELD_SURVEY,
            region,
            MATERIAL_COPPER,
            hammer,
        ),
    )
    .unwrap_or_else(|error| panic!("detailed refinement prospecting start failed: {error}"));
    let detailed_work = detailed_start.work();
    detailed_start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("detailed refinement prospecting commit failed: {error}"));
    let detailed_duration = detailed_work
        .completes_at()
        .value()
        .checked_sub(detailed_work.started_at().value())
        .unwrap_or_else(|| panic!("detailed refinement completion precedes admission"));
    assert!(detailed_duration > field_duration);
    let _ = complete_prospecting_work(
        &registries,
        &mut state,
        detailed_work,
        "detailed refinement prospecting",
    );
    let detailed_record = state
        .geological_knowledge()
        .observations()
        .last()
        .unwrap_or_else(|| panic!("detailed refinement observation disappeared"));
    assert_eq!(
        detailed_record.evidence(),
        GeologicalEvidenceKind::ExcavationSample
    );
    let detailed = detailed_record
        .finding(MATERIAL_COPPER)
        .unwrap_or_else(|| panic!("detailed refinement finding disappeared"));
    assert_eq!(
        (detailed.lower_ppm(), detailed.upper_ppm()),
        (50_000, 100_000)
    );
    assert_eq!(
        detailed_record.excavation_hardness(),
        Some(
            ExcavationHardnessEstimate::new(
                Pressure::from_pascals(300_000_000),
                Pressure::from_pascals(350_000_000),
            )
            .unwrap_or_else(|error| panic!("detailed hardness expectation failed: {error}"))
        )
    );
    assert_eq!(
        detailed_record.resource_mass(),
        Some(
            crate::geology::ResourceMassEstimate::new(
                Mass::ZERO,
                Mass::from_milligrams(5_000_000),
            )
            .unwrap_or_else(|error| panic!("detailed resource-mass expectation failed: {error}"))
        ),
        "localized physical sampling must expose a bounded extractable-body scale"
    );
    let target = resolve_mining_target(&state, request).unwrap_or_else(|error| {
        panic!("detailed surface evidence did not resolve target: {error}")
    });
    assert_eq!(target.region(), region);
    assert_eq!(target.material(), MATERIAL_COPPER);
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("refined prospecting final audit failed: {error}"));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("refined prospecting serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("refined prospecting decode failed: {error}"));
    let loaded = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("refined prospecting load failed: {error}"));
    assert_eq!(loaded, state);
    assert_eq!(
        loaded
            .geological_knowledge()
            .observations()
            .last()
            .and_then(|record| record.excavation_hardness()),
        detailed_record.excavation_hardness(),
        "completed physical-sample hardness knowledge must round-trip exactly"
    );
    assert_eq!(
        loaded
            .geological_knowledge()
            .observations()
            .last()
            .and_then(|record| record.resource_mass()),
        detailed_record.resource_mass(),
        "completed physical-sample resource-scale knowledge must round-trip exactly"
    );
    let mut missing: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    let observation = detailed_record.id();
    missing["state"]["systems"]["geological_knowledge"]["observations"]
        [observation.value().to_string()]["resource_mass"] = serde_json::Value::Null;
    let decoded: LoadedSaveEnvelope = serde_json::from_value(missing).unwrap();
    assert_eq!(
        decoded.into_state(&registries),
        Err(crate::persistence::LoadError::InvalidState(
            StateValidationError::GeologicalKnowledge(
                crate::geology::GeologicalKnowledgeValidationError::ObservationCannotMatchAuthoredMethod {
                    observation,
                    evidence: GeologicalEvidenceKind::ExcavationSample,
                },
            ),
        )),
        "a completed localized survey cannot lose its mandatory resource-mass measurement"
    );
}

#[test]
fn in_progress_field_inspection_round_trip_preserves_deterministic_continuation() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(30);
    insert_copper(&registries, &mut state, region);
    admit_prospecting_player(&registries, &mut state, region, None);
    let work = start_inspection(&registries, &mut state, region);
    let field_duration = work
        .completes_at()
        .value()
        .checked_sub(work.started_at().value())
        .unwrap_or_else(|| panic!("round-trip prospecting completion precedes admission"));
    let pre_save_ticks = (field_duration / 2).max(1);
    assert!(pre_save_ticks < field_duration);
    for _ in 0..pre_save_ticks {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("round-trip prospecting pre-save tick failed: {error}"));
    }

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("round-trip prospecting serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("round-trip prospecting decode failed: {error}"));
    let mut loaded = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("round-trip prospecting load failed: {error}"));
    assert_eq!(loaded, state);

    while state.tick() < work.completes_at() {
        let expected = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("round-trip prospecting source tick failed: {error}"));
        let actual = advance_tick(&registries, &mut loaded)
            .unwrap_or_else(|error| panic!("round-trip prospecting loaded tick failed: {error}"));
        assert_eq!(actual, expected);
    }
    assert_eq!(loaded, state);
}

#[test]
fn trusted_load_rejects_forged_field_prospecting_duration() {
    let registries = build_registries();
    let mut state = AppState::new();
    let region = one_voxel(31);
    insert_copper(&registries, &mut state, region);
    admit_prospecting_player(&registries, &mut state, region, None);
    start_inspection(&registries, &mut state, region);
    validate_persistable_state(&registries, &state)
        .unwrap_or_else(|error| panic!("prospecting duration baseline must persist: {error}"));

    let mut tampered =
        serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap_or_else(|error| {
            panic!("prospecting duration-tamper serialization failed: {error}")
        });
    let completion = tampered["state"]["systems"]["player_work"]["active"]["Prospecting"]
        ["work"]["completes_at"]
        .as_u64()
        .unwrap_or_else(|| panic!("prospecting completion tick was not serialized as u64"));
    tampered["state"]["systems"]["player_work"]["active"]["Prospecting"]["work"]["completes_at"] =
        serde_json::json!(completion + 1);
    let tampered: LoadedSaveEnvelope = serde_json::from_value(tampered)
        .unwrap_or_else(|error| panic!("prospecting duration-tamper decode failed: {error}"));

    assert_eq!(
        tampered.into_state(&registries),
        Err(LoadError::InvalidState(StateValidationError::PlayerWork(
            PlayerWorkValidationError::ProspectingDurationMismatch
        )))
    );
}
