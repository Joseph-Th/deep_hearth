//! Contracts for reversible player structural work and exact embodied-matter recovery.

use super::*;
use crate::content::{
    FORM_LOG, MATERIAL_WOOD, STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    STRUCTURAL_PROFILE_AXIAL_COMPRESSION, build_registries,
};
use crate::core::quantity::{Area, Energy, Length, Mass, Temperature};
use crate::core::state::{AppState, validate_loaded_state};
use crate::inventory::{
    add_solid_stockpile_for_test, deposit_lot_for_test, project_material_stacks,
    validate_mount_stockpile,
};
use crate::labor::{PlayerWork, PlayerWorkCommitError, PlayerWorkStartError};
use crate::logistics::{relocate_player_for_test, validate_place_ground_stockpile};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::{validate_admit_player, validate_respawn_player};
use crate::simulation::advance_tick;
use crate::spatial::{VoxelBounds, VoxelCoord};
use crate::structural::{
    GroundedStructuralElementPlan, StructuralElementGeometry, StructuralLifecycle,
    SupportedStructuralElementPlan, validate_plan_player_grounded_structural_element,
    validate_start_player_grounded_structural_construction_from_stack,
    validate_start_player_supported_structural_construction_from_stack,
};
use crate::survival::{Vitality, player_record};

const ORIGIN: VoxelCoord = VoxelCoord::new(0, 0, 0);
const FRAMING_POSITION: VoxelCoord = VoxelCoord::new(0, 0, 1);
const MEMBER_MASS: Mass = Mass::from_milligrams(6_500_000);

fn local_member_plan() -> GroundedStructuralElementPlan {
    let bounds = VoxelBounds::new(VoxelCoord::new(1, 0, 0), VoxelCoord::new(2, 1, 1))
        .unwrap_or_else(|error| panic!("dismantling bounds failed: {error}"));
    let geometry = StructuralElementGeometry::new(
        bounds,
        Length::from_micrometers(2_000_000),
        Area::from_square_millimeters(5_000),
    )
    .unwrap_or_else(|error| panic!("dismantling geometry failed: {error}"));
    GroundedStructuralElementPlan::new(
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry,
    )
}

#[test]
fn dead_player_cannot_probe_structural_recovery_target_before_authorization() {
    let registries = build_registries();
    let mut state = AppState::new();
    let unknown = StructuralElementId::new(9_871);
    assert_eq!(
        validate_start_player_structural_dismantling(
            &registries,
            &state,
            unknown,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        )
        .err(),
        Some(PlayerStructuralDismantlingError::PlayerNotAdmitted),
    );
    validate_admit_player(&registries, &state, ORIGIN)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        validate_start_player_structural_dismantling(
            &registries,
            &state,
            unknown,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        )
        .err(),
        Some(PlayerStructuralDismantlingError::UnknownElement { element: unknown }),
    );
    let player = state.survival().player().copied().unwrap();
    let revision = state.survival().revision();
    state.survival_state_mut().apply_player(
        revision,
        revision + 1,
        player_record(
            player.metabolic_energy(),
            player.hydration(),
            Vitality::ZERO,
            player.nutrition(),
            player.vitality_recovery_remainder(),
        ),
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let before = state.clone();
    assert_eq!(
        validate_start_player_structural_dismantling(
            &registries,
            &state,
            unknown,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        )
        .err(),
        Some(PlayerStructuralDismantlingError::PlayerDead),
    );
    assert_eq!(state, before);
}

#[test]
fn interrupted_planned_member_can_be_recovered_after_respawn() {
    let registries = build_registries();
    let mut state = AppState::new();
    let carried = validate_admit_player(&registries, &state, ORIGIN)
        .unwrap_or_else(|error| panic!("interrupted recovery admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("interrupted recovery admission commit failed: {error}"))
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        MEMBER_MASS,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("interrupted recovery timber setup failed: {error}"));
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap_or_else(|error| panic!("interrupted recovery stack projection failed: {error}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("interrupted recovery timber stack disappeared"));
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("interrupted recovery matter baseline failed: {error}"))
        .total();
    let construction = validate_start_player_grounded_structural_construction_from_stack(
        &registries,
        &state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        local_member_plan(),
        &stack,
    )
    .unwrap_or_else(|error| panic!("interrupted recovery construction start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("interrupted recovery construction commit failed: {error}"));
    let element = construction.element();
    assert!(construction.completes_at().value() > state.tick().value() + 1);
    make_next_tick_fatal(&registries, &mut state);

    let _ = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("interrupted recovery fatal tick failed: {error}"));
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state
            .structures()
            .get_element(element)
            .map(|record| (record.lifecycle(), record.embodied_mass())),
        Some((StructuralLifecycle::Planned, MEMBER_MASS))
    );

    let respawn = validate_respawn_player(&registries, &state)
        .unwrap_or_else(|error| panic!("interrupted recovery respawn failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("interrupted recovery respawn commit failed: {error}"));
    let recovery_destination = respawn.carried_stockpile();
    let dismantling = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap_or_else(|error| panic!("interrupted planned member was not recoverable: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("interrupted recovery dismantling commit failed: {error}"));
    assert_eq!(dismantling.recovery_destination(), recovery_destination);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("interrupted recovery save failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("interrupted recovery decode failed: {error}"));
    state = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("interrupted recovery trusted load failed: {error}"));

    while state.tick() < dismantling.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap_or_else(|error| {
            panic!("interrupted recovery dismantling tick failed: {error}")
        });
    }

    assert!(state.structures().get_element(element).is_none());
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(recovery_destination)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG))),
        Some(MEMBER_MASS)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("interrupted recovery matter audit failed: {error}"))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn unmaterialized_planned_member_is_not_recoverable() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_admit_player(&registries, &state, ORIGIN)
        .unwrap_or_else(|error| panic!("empty planned recovery admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("empty planned recovery admission commit failed: {error}"));
    let element =
        validate_plan_player_grounded_structural_element(&registries, &state, local_member_plan())
            .unwrap_or_else(|error| panic!("empty planned recovery planning failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| {
                panic!("empty planned recovery planning commit failed: {error}")
            });
    let before = state.clone();

    let error = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .err()
    .expect("an empty blueprint must not yield recovery material");
    assert_eq!(
        error,
        PlayerStructuralDismantlingError::ElementNotRecoverable { element }
    );
    assert_eq!(
        error.to_string(),
        format!(
            "structural member {} has no embodied material to recover",
            element.value()
        )
    );
    assert_eq!(state, before);
}

fn geometry_at(position: VoxelCoord, context: &str) -> StructuralElementGeometry {
    let bounds = VoxelBounds::new(
        position,
        VoxelCoord::new(position.x() + 1, position.y() + 1, position.z() + 1),
    )
    .unwrap_or_else(|error| panic!("{context} bounds failed: {error}"));
    StructuralElementGeometry::new(
        bounds,
        Length::from_micrometers(2_000_000),
        Area::from_square_millimeters(5_000),
    )
    .unwrap_or_else(|error| panic!("{context} geometry failed: {error}"))
}

fn make_next_tick_fatal(registries: &crate::registry::Registries, state: &mut AppState) {
    let physiology = registries.survival().physiology();
    let player = state
        .survival()
        .player()
        .copied()
        .unwrap_or_else(|| panic!("dismantling fatality fixture lost survival player"));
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

fn active_supported_leaf() -> (
    crate::registry::Registries,
    AppState,
    StructuralElementId,
    StructuralElementId,
    crate::inventory::StockpileId,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    let carried = validate_admit_player(&registries, &state, ORIGIN)
        .unwrap_or_else(|error| panic!("supported dismantling admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("supported dismantling admission commit failed: {error}"))
        .carried_stockpile();
    let total_mass = MEMBER_MASS
        .checked_add(MEMBER_MASS)
        .unwrap_or_else(|| panic!("supported dismantling fixture mass overflowed"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        total_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("supported dismantling timber setup failed: {error}"));
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap_or_else(|error| panic!("supported dismantling support stack failed: {error}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("supported dismantling support timber disappeared"));
    let support_start = validate_start_player_grounded_structural_construction_from_stack(
        &registries,
        &state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        GroundedStructuralElementPlan::new(
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            geometry_at(VoxelCoord::new(1, 0, 0), "supported dismantling support"),
        ),
        &stack,
    )
    .unwrap_or_else(|error| panic!("supported dismantling support start failed: {error}"));
    let support = support_start.element();
    let support_work = support_start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("supported dismantling support commit failed: {error}"));
    while state.tick() < support_work.completes_at() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("supported dismantling support tick failed: {error}"));
    }
    assert_eq!(
        state
            .structures()
            .get_element(support)
            .map(|record| record.lifecycle()),
        Some(StructuralLifecycle::Active)
    );

    relocate_player_for_test(&mut state, FRAMING_POSITION);

    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap_or_else(|error| panic!("supported dismantling leaf stack failed: {error}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("supported dismantling leaf timber disappeared"));
    let leaf_start = validate_start_player_supported_structural_construction_from_stack(
        &registries,
        &state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        SupportedStructuralElementPlan::new(
            STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
            MATERIAL_WOOD,
            geometry_at(VoxelCoord::new(1, 0, 1), "supported dismantling leaf"),
            support,
        ),
        &stack,
    )
    .unwrap_or_else(|error| panic!("supported dismantling leaf start failed: {error}"));
    let leaf = leaf_start.element();
    let leaf_work = leaf_start
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("supported dismantling leaf commit failed: {error}"));
    while state.tick() < leaf_work.completes_at() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("supported dismantling leaf tick failed: {error}"));
    }
    assert_eq!(
        state
            .structures()
            .supports(leaf)
            .map(|supports| supports.collect::<Vec<_>>()),
        Some(vec![support])
    );
    assert_eq!(
        state
            .structures()
            .dependents(support)
            .map(|dependents| dependents.collect::<Vec<_>>()),
        Some(vec![leaf])
    );
    (registries, state, support, leaf, carried)
}

#[test]
fn remote_target_dismantling_rejects_before_inspecting_support_dependencies() {
    let (registries, mut state, support, leaf, _) = active_supported_leaf();
    relocate_player_for_test(&mut state, VoxelCoord::new(10, 0, 10));
    let before = state.clone();
    for element in [support, leaf] {
        assert_eq!(
            validate_start_player_structural_dismantling(
                &registries,
                &state,
                element,
                STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
            )
            .err(),
            Some(PlayerStructuralDismantlingError::ElementOutOfReach { element })
        );
    }
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn detached_failed_joint_allows_recovery_of_bearing_without_destroying_debris() {
    use crate::core::quantity::Force;
    use crate::structural::{
        PlayerSupportTarget, player_structural_support_options, validate_set_structural_load,
    };
    let (registries, mut state, support, leaf, carried) = active_supported_leaf();
    let detach = |state: &AppState| {
        player_structural_support_options(&registries, state)
            .into_iter()
            .find(|option| {
                option.target() == PlayerSupportTarget::Member(leaf)
                    && option.member() == support
                    && !option.mounting()
            })
            .expect("local joint must be discoverable")
    };
    let live = detach(&state);
    assert!(
        live.assessment().is_err(),
        "sole live support must not be detached"
    );
    let before = state.clone();
    assert!(live.execute(&registries, &mut state).is_err());
    assert_eq!(state, before);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let _ = validate_set_structural_load(
        &registries,
        &state,
        leaf,
        StructuralLoadKind::Permanent,
        Force::from_millinewtons(1_000_000_000),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(
        state.structures().get_element(leaf).unwrap().lifecycle(),
        StructuralLifecycle::Failed
    );
    let debris = state.structures().get_element(leaf).unwrap().clone();
    assert_eq!(
        validate_start_player_structural_dismantling(
            &registries,
            &state,
            support,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER
        )
        .err(),
        Some(PlayerStructuralDismantlingError::ElementHasDependents { element: support })
    );
    let before = state.clone();
    assert!(
        live.execute(&registries, &mut state).is_err(),
        "previously blocked observation cannot authorize a new action"
    );
    assert_eq!(state, before);
    let failed = detach(&state);
    assert_eq!(failed.assessment(), Ok([].as_slice()));
    assert_eq!(state, before, "catalog must be read-only");
    failed.execute(&registries, &mut state).unwrap();
    assert_eq!(state.structures().get_element(leaf), Some(&debris));
    assert_eq!(state.structures().supports(leaf).unwrap().count(), 0);
    assert_eq!(state.structures().dependents(support).unwrap().count(), 0);
    assert!(
        player_structural_support_options(&registries, &state)
            .iter()
            .all(|option| option.target() != PlayerSupportTarget::Member(leaf))
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let start = validate_start_player_structural_dismantling(
        &registries,
        &state,
        support,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < start.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
        let _ = advance_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    assert!(state.structures().get_element(support).is_none());
    assert_eq!(state.structures().get_element(leaf), Some(&debris));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        MEMBER_MASS
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn structural_dismantling_recovers_supported_leaf_and_cleans_support_edge() {
    let (registries, mut state, support, leaf, carried) = active_supported_leaf();
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("supported dismantling matter baseline failed: {error}"))
        .total();
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG))),
        Some(Mass::ZERO)
    );

    let start = validate_start_player_structural_dismantling(
        &registries,
        &state,
        leaf,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap_or_else(|error| panic!("supported dismantling validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("supported dismantling commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("supported dismantling save failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("supported dismantling decode failed: {error}"));
    let mut state = decoded
        .into_state(&registries)
        .unwrap_or_else(|error| panic!("supported dismantling trusted load failed: {error}"));

    let mut completion = None;
    while state.tick() < start.completes_at() {
        let outcome = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("supported dismantling completion failed: {error}"));
        if outcome.structural_dismantling().is_some() {
            completion = outcome.structural_dismantling().cloned();
        }
    }
    let completion =
        completion.unwrap_or_else(|| panic!("supported dismantling produced no completion"));
    assert_eq!(completion.element(), leaf);
    assert_eq!(completion.recovered_lots().len(), 1);
    assert!(state.structures().get_element(leaf).is_none());
    assert_eq!(
        state
            .structures()
            .get_element(support)
            .map(|record| record.lifecycle()),
        Some(StructuralLifecycle::Active)
    );
    assert_eq!(
        state
            .structures()
            .dependents(support)
            .map(|dependents| dependents.collect::<Vec<_>>()),
        Some(vec![])
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG))),
        Some(MEMBER_MASS)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!(
                "supported dismantling final matter audit failed: {error}"
            ))
            .total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

fn active_grounded_member() -> (
    crate::registry::Registries,
    AppState,
    StructuralElementId,
    crate::inventory::StockpileId,
) {
    let registries = build_registries();
    let mut state = AppState::new();
    let carried = validate_admit_player(&registries, &state, ORIGIN)
        .unwrap_or_else(|error| panic!("dismantling player admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("dismantling player admission commit failed: {error}"))
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
        MEMBER_MASS,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("dismantling timber setup failed: {error}"));
    let stack = project_material_stacks(&registries, &state, carried)
        .unwrap_or_else(|error| panic!("dismantling stack projection failed: {error}"))
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("dismantling timber stack disappeared"));
    let work = validate_start_player_grounded_structural_construction_from_stack(
        &registries,
        &state,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        local_member_plan(),
        &stack,
    )
    .unwrap_or_else(|error| panic!("dismantling construction start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("dismantling construction commit failed: {error}"));
    let element = work.element();
    while state.tick() < work.completes_at() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("dismantling construction tick failed: {error}"));
    }
    assert_eq!(
        state
            .structures()
            .get_element(element)
            .map(|record| (record.lifecycle(), record.embodied_mass())),
        Some((StructuralLifecycle::Active, MEMBER_MASS))
    );
    assert_eq!(state.player_work().active(), None);
    (registries, state, element, carried)
}

#[test]
fn structural_recovery_into_local_storage_reserves_capacity_and_replays() {
    use crate::logistics::validate_allocate_player_ground_stockpile;
    let (registries, mut state, element, carried) = active_grounded_member();
    let remote = add_solid_stockpile_for_test(&mut state, MEMBER_MASS).unwrap();
    validate_place_ground_stockpile(&state, remote, VoxelCoord::new(0, 0, 2))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let small = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000)).unwrap();
    validate_place_ground_stockpile(&state, small, ORIGIN)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let local = validate_allocate_player_ground_stockpile(&registries, &state, MEMBER_MASS)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let start = |state: &AppState, destination| {
        validate_start_player_structural_dismantling_to(
            &registries,
            state,
            element,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
            Some(destination),
        )
    };
    let before = state.clone();
    assert!(matches!(
        start(&state, remote),
        Err(PlayerStructuralDismantlingError::RecoveryAccess(_))
    ));
    assert!(matches!(
        start(&state, small),
        Err(PlayerStructuralDismantlingError::RecoveryCapacity {
            required: MEMBER_MASS,
            ..
        })
    ));
    assert_eq!(state, before);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let work = start(&state, local).unwrap().commit(&mut state).unwrap();
    assert_eq!(work.recovery_destination(), local);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(local)
            .unwrap()
            .reserved_inbound(),
        MEMBER_MASS
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .reserved_inbound(),
        Mass::ZERO
    );
    assert!(matches!(
        validate_mount_stockpile(&registries, &state, local, element),
        Err(crate::inventory::StockpileSupportError::StockpileBusyStructuralDismantling { stockpile }) if stockpile == local
    ));
    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < work.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
        let _ = advance_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    assert!(state.structures().get_element(element).is_none());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(local)
            .unwrap()
            .stored_mass(),
        MEMBER_MASS
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(local)
            .unwrap()
            .reserved_inbound(),
        Mass::ZERO
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn fatal_tick_releases_local_structural_salvage_reservation() {
    let (registries, mut state, element, _) = active_grounded_member();
    let local = crate::logistics::validate_allocate_player_ground_stockpile(
        &registries,
        &state,
        MEMBER_MASS,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let _ = validate_start_player_structural_dismantling_to(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        Some(local),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    make_next_tick_fatal(&registries, &mut state);
    let outcome = advance_tick(&registries, &mut state).unwrap();
    assert!(outcome.structural_dismantling().is_none());
    assert!(state.structures().get_element(element).is_some());
    let destination = state.inventory().get_stockpile(local).unwrap();
    assert_eq!(destination.reserved_inbound(), Mass::ZERO);
    assert_eq!(destination.stored_mass(), Mass::ZERO);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn authorized_structural_dismantling_survives_intervening_material_drop_without_panicking() {
    use crate::content::{FORM_LUMP, MATERIAL_STONE};
    use crate::simulation::advance_control_tick;
    use crate::surface::validate_drop_player_material;

    let (registries, mut state, element, carried) = active_grounded_member();
    let stone = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        stone,
        Mass::from_milligrams(2_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let initial_mass = calculate_matter_accounting(&state).unwrap().total();
    let authorization = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap();
    let previous_inventory_revision = state.inventory().revision();

    // Player-controlled surface drop is a valid, separately owned custody
    // transaction. It advances inventory without changing the structural target.
    let dropped = validate_drop_player_material(&registries, &state, stone)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(dropped.dropped_mass(), Mass::from_milligrams(2_000));
    assert_eq!(
        state.inventory().revision(),
        previous_inventory_revision + 1
    );
    assert_eq!(
        state
            .structures()
            .get_element(element)
            .unwrap()
            .embodied_mass(),
        MEMBER_MASS
    );
    let after_drop = state.clone();
    let attempted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        authorization.commit(&mut state)
    }));
    assert!(
        attempted.is_ok(),
        "a stale dismantling reservation must return a typed error, not panic"
    );
    let error = attempted.unwrap().unwrap_err();
    assert_eq!(
        error,
        PlayerStructuralDismantlingCommitError::StaleInventoryRevision {
            expected: previous_inventory_revision,
            actual: previous_inventory_revision + 1,
        }
    );
    assert_eq!(
        error.to_string(),
        format!(
            "structural dismantling expected inventory revision {} but current revision is {}",
            previous_inventory_revision,
            previous_inventory_revision + 1
        )
    );
    assert_eq!(state, after_drop);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let saved = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let replay = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, replay);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        initial_mass
    );
    let restarted = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    assert_eq!(restarted.element(), element);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    // The fresh recovery and the unrelated dropped parcel must both complete
    // through the real 20 Hz pickup/slow-work path, with identical continuation.
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < restarted.completes_at() {
        assert_eq!(
            advance_control_tick(&registries, &mut state).unwrap(),
            advance_control_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert_eq!(state.player_work().active(), None);
    assert!(state.structures().get_element(element).is_none());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        MEMBER_MASS
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        initial_mass
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn structural_dismantling_busy_admission_reports_the_underlying_work_blocker() {
    use std::error::Error as _;

    let (registries, mut state, element, _) = active_grounded_member();
    let started = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();

    let error = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .err()
    .expect("player cannot begin a second job while dismantling");
    assert!(matches!(
        error,
        PlayerStructuralDismantlingError::Work(PlayerWorkStartError::Busy { .. })
    ));
    assert_eq!(
        error.to_string(),
        format!(
            "structural dismantling cannot begin player work: {}",
            error.source().unwrap()
        )
    );
    assert_eq!(started.element(), element);
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn structural_dismantling_control_time_staleness_preserves_nested_work_error() {
    use crate::simulation::advance_control_tick;
    use std::error::Error as _;

    let (registries, mut state, element, _) = active_grounded_member();
    let token = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap();
    let original_control_tick = state.control_tick();
    let _ = advance_control_tick(&registries, &mut state).unwrap();
    let actual_control_tick = state.control_tick();
    assert!(actual_control_tick > original_control_tick);
    let before = state.clone();
    let error = token.commit(&mut state).unwrap_err();
    assert_eq!(
        error,
        PlayerStructuralDismantlingCommitError::Work(PlayerWorkCommitError::StaleControlTick {
            expected: original_control_tick,
            actual: actual_control_tick,
        })
    );
    assert_eq!(
        error.to_string(),
        format!(
            "structural dismantling player-work authorization became stale: {}",
            error.source().unwrap()
        )
    );
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn structural_dismantling_reserves_capacity_then_recovers_exact_embodied_matter() {
    let (registries, mut state, element, carried) = active_grounded_member();
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("dismantling matter baseline failed: {error}"));
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG))),
        Some(Mass::ZERO)
    );

    let start = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap_or_else(|error| panic!("dismantling validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("dismantling commit failed: {error}"));

    assert_eq!(start.element(), element);
    assert_eq!(start.recovered_mass(), MEMBER_MASS);
    assert_eq!(start.recovery_destination(), carried);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.reserved_inbound()),
        Some(MEMBER_MASS)
    );
    assert!(matches!(
        state.player_work().active(),
        Some(PlayerWork::StructuralDismantling { work }) if work.element() == element
    ));
    assert!(state.structures().get_element(element).is_some());
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let mut completion = None;
    while state.tick() < start.completes_at() {
        let outcome = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("dismantling completion tick failed: {error}"));
        if outcome.structural_dismantling().is_some() {
            completion = outcome.structural_dismantling().cloned();
        }
    }
    let completion = completion.unwrap_or_else(|| panic!("dismantling produced no completion"));
    assert_eq!(completion.element(), element);
    assert_eq!(completion.recovered_lots().len(), 1);
    assert!(state.structures().get_element(element).is_none());
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state.inventory().get_stockpile(carried).map(|record| {
            (
                record.get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
                record.reserved_inbound(),
            )
        }),
        Some((MEMBER_MASS, Mass::ZERO))
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("dismantling matter audit failed: {error}"))
            .total(),
        matter_before.total()
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn fatal_tick_cancels_structural_dismantling_without_losing_member_matter() {
    let (registries, mut state, element, carried) = active_grounded_member();
    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("fatal dismantling matter baseline failed: {error}"));
    let start = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap_or_else(|error| panic!("fatal dismantling start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("fatal dismantling start commit failed: {error}"));
    assert!(start.completes_at().value() > state.tick().value() + 1);
    make_next_tick_fatal(&registries, &mut state);

    let outcome = advance_tick(&registries, &mut state)
        .unwrap_or_else(|error| panic!("fatal dismantling tick failed: {error}"));

    assert!(outcome.structural_dismantling().is_none());
    assert!(state.structures().get_element(element).is_some());
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|record| record.reserved_inbound()),
        Some(Mass::ZERO)
    );
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("fatal dismantling matter audit failed: {error}"))
            .total(),
        matter_before.total()
    );
}

#[test]
fn structural_dismantling_rejects_member_that_still_supports_a_stockpile() {
    let (registries, mut state, element, _) = active_grounded_member();
    let support_position = VoxelCoord::new(1, 0, 0);
    relocate_player_for_test(&mut state, support_position);
    let stockpile = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("dismantling mounted stockpile setup failed: {error}"));
    validate_place_ground_stockpile(&state, stockpile, support_position)
        .unwrap_or_else(|error| panic!("dismantling mounted stockpile placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("dismantling mounted stockpile placement commit failed: {error}")
        });
    let _ = validate_mount_stockpile(&registries, &state, stockpile, element)
        .unwrap_or_else(|error| panic!("dismantling stockpile mount failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("dismantling stockpile mount commit failed: {error}"));
    // Inspect the supported member from an adjacent, reachable position.
    relocate_player_for_test(&mut state, VoxelCoord::new(0, 0, 0));
    let before = state.clone();

    assert_eq!(
        validate_start_player_structural_dismantling(
            &registries,
            &state,
            element,
            STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
        )
        .err(),
        Some(PlayerStructuralDismantlingError::ElementSupportsStockpile { element })
    );
    assert_eq!(state, before);
}

#[test]
fn dismantling_reserves_member_against_new_support_plans() {
    use crate::structural::{
        MultiSupportedStructuralElementPlan, PlanPlayerStructuralElementCommitError,
        PlanPlayerStructuralElementError, PlayerStructuralPlacementProjectionError,
        project_player_multi_supported_structural_placement,
        validate_plan_player_supported_structural_element,
    };

    let (registries, mut state, element, carried) = active_grounded_member();
    let plan = SupportedStructuralElementPlan::new(
        STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
        MATERIAL_WOOD,
        geometry_at(VoxelCoord::new(1, 0, 1), "dismantling reservation"),
        element,
    );
    let stale_plan =
        validate_plan_player_supported_structural_element(&registries, &state, plan).unwrap();
    let expected_revision = state.player_work().revision();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    let work = validate_start_player_structural_dismantling(
        &registries,
        &state,
        element,
        STRUCTURAL_CONSTRUCTION_HAND_SET_MEMBER,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(
        validate_plan_player_supported_structural_element(&registries, &state, plan).err(),
        Some(PlanPlayerStructuralElementError::SupportUnderDismantling { support: element }),
    );
    assert_eq!(
        project_player_multi_supported_structural_placement(
            &registries,
            &state,
            MultiSupportedStructuralElementPlan::new(
                STRUCTURAL_PROFILE_AXIAL_COMPRESSION,
                MATERIAL_WOOD,
                geometry_at(VoxelCoord::new(1, 0, 1), "dismantling reservation"),
                vec![element],
            ),
        )
        .err(),
        Some(PlayerStructuralPlacementProjectionError::Plan(
            PlanPlayerStructuralElementError::SupportUnderDismantling { support: element },
        )),
    );
    let actual_revision = state.player_work().revision();
    assert_eq!(
        stale_plan.commit(&mut state),
        Err(
            PlanPlayerStructuralElementCommitError::StalePlayerWorkRevision {
                expected: expected_revision,
                actual: actual_revision,
            }
        ),
    );
    assert_eq!(state, before);
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < work.completes_at() {
        assert_eq!(
            advance_tick(&registries, &mut state).unwrap(),
            advance_tick(&registries, &mut replay).unwrap()
        );
    }
    assert_eq!(state, replay);
    assert!(state.structures().get_element(element).is_none());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
        MEMBER_MASS
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
