//! Contracts for player-facing equipment service discovery and carried-stock admission.

use super::*;
use crate::content::{
    EQUIPMENT_STONE_PICK, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE, MATERIAL_WOOD, build_registries,
};
use crate::core::quantity::{Mass, Temperature};
use crate::core::state::{AppState, validate_loaded_state};
use crate::equipment::{degrade_equipment_condition_for_test, validate_assemble_equipment};
use crate::inventory::{add_solid_stockpile_for_test, deposit_lot_for_test};
use crate::logistics::validate_place_ground_stockpile;
use crate::maintenance::Condition;
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::player::validate_admit_player;
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;

fn worn_pick_with_player() -> (Registries, AppState, EquipmentId) {
    let registries = build_registries();
    let mut state = AppState::new();
    let position = VoxelCoord::new(0, 0, 0);
    let assembly = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("player maintenance assembly stock failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        assembly,
        CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
        Mass::from_milligrams(800_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("player maintenance stone input failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        assembly,
        CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
        Mass::from_milligrams(200_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("player maintenance handle input failed: {error}"));
    validate_place_ground_stockpile(&state, assembly, position)
        .unwrap_or_else(|error| panic!("player maintenance assembly placement failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| {
            panic!("player maintenance assembly placement commit failed: {error}")
        });
    validate_admit_player(&registries, &state, position)
        .unwrap_or_else(|error| panic!("player maintenance admission failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("player maintenance admission commit failed: {error}"));
    let pick = validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_PICK, assembly)
        .unwrap_or_else(|error| panic!("player maintenance pick assembly failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("player maintenance pick commit failed: {error}"));
    degrade_equipment_condition_for_test(&mut state, pick, 100_000);
    (registries, state, pick)
}

#[test]
fn player_maintenance_catalog_exposes_material_need_before_and_after_carried_stock_exists() {
    let (registries, mut state, pick) = worn_pick_with_player();
    let option = player_equipment_maintenance_options(&registries, &state)
        .unwrap_or_else(|error| panic!("player maintenance catalog failed: {error}"))
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap_or_else(|| panic!("worn local pick disappeared from player maintenance catalog"));
    assert_eq!(option.definition(), EQUIPMENT_STONE_PICK);
    assert!(!option.replacement_ready());
    assert!(matches!(
        option.admission(),
        Err(PlayerEquipmentMaintenanceStartError::Resolution(
            EquipmentMaintenanceResolutionError::InsufficientReplacementMaterial { .. }
        ))
    ));
    assert!(option.required_replacement_mass() > Mass::ZERO);
    assert!(option.target_condition() > option.condition_before());
    assert!(option.duration().value() > 0);

    let carried = state
        .logistics()
        .player()
        .copied()
        .unwrap_or_else(|| panic!("player maintenance player disappeared"))
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        option.replacement(),
        option.required_replacement_mass(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("player maintenance carried replacement failed: {error}"));
    let ready = player_equipment_maintenance_options(&registries, &state)
        .unwrap_or_else(|error| panic!("ready player maintenance catalog failed: {error}"))
        .into_iter()
        .find(|candidate| candidate.equipment() == pick)
        .unwrap_or_else(|| panic!("ready pick disappeared from maintenance catalog"));
    assert!(ready.replacement_ready());
    assert_eq!(ready.admission(), &Ok(()));
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        CommodityKey::new(MATERIAL_WOOD, crate::content::FORM_LOG),
        Mass::from_milligrams(3_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    crate::crafting::validate_start_player_manual_craft(
        &registries,
        &state,
        crate::content::PROCESS_SHAPE_WOOD_BOARDS,
        std::num::NonZeroU64::new(1).unwrap(),
        None,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let before = state.clone();
    let busy = player_equipment_maintenance_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap();
    assert!(busy.replacement_ready());
    assert!(matches!(
        busy.admission(),
        Err(PlayerEquipmentMaintenanceStartError::Validation(
            EquipmentMaintenanceError::PlayerWork(crate::labor::PlayerWorkStartError::Busy { .. })
        ))
    ));
    assert_eq!(
        busy.admission().as_ref().err(),
        validate_start_player_equipment_maintenance(&registries, &state, pick)
            .err()
            .as_ref()
    );
    assert_eq!(state, before);
}

#[test]
fn player_maintenance_action_services_local_pick_and_returns_spent_material_to_carried_custody() {
    let (registries, mut state, pick) = worn_pick_with_player();
    let option = player_equipment_maintenance_options(&registries, &state)
        .unwrap_or_else(|error| panic!("player maintenance catalog failed: {error}"))
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap_or_else(|| panic!("worn pick disappeared before service"));
    let carried = state
        .logistics()
        .player()
        .copied()
        .unwrap_or_else(|| panic!("player maintenance player disappeared before service"))
        .carried_stockpile();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        option.replacement(),
        option.required_replacement_mass(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap_or_else(|error| panic!("player maintenance replacement stock failed: {error}"));

    let start = validate_start_player_equipment_maintenance(&registries, &state, pick)
        .unwrap_or_else(|error| panic!("player maintenance start failed: {error}"))
        .commit(&mut state)
        .unwrap_or_else(|error| panic!("player maintenance commit failed: {error}"));
    assert_eq!(start.equipment(), pick);
    assert_eq!(start.target_condition(), option.target_condition());
    assert_eq!(start.material_mass(), option.required_replacement_mass());
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .map(|stockpile| stockpile.get_mass(option.spent())),
        Some(option.required_replacement_mass()),
        "service must return the replaced material to carried custody as its authored spent form"
    );
    while state.tick() < start.completes_at() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("player maintenance completion tick failed: {error}"));
    }
    assert_eq!(
        state
            .equipment()
            .get_equipment(pick)
            .map(|record| record.condition()),
        Some(option.target_condition())
    );
    assert!(
        player_equipment_maintenance_options(&registries, &state)
            .unwrap_or_else(|error| panic!("post-service maintenance catalog failed: {error}"))
            .into_iter()
            .all(|candidate| candidate.equipment() != pick),
        "fully serviced pick should leave the current maintenance-needs catalog"
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    assert_eq!(
        state
            .equipment()
            .get_equipment(pick)
            .map(|record| record.condition()),
        Some(Condition::PRISTINE)
    );
}

fn assemble_service_test_equipment(
    registries: &Registries,
    state: &mut AppState,
    definition: EquipmentDefinitionId,
) -> EquipmentId {
    let source = state.logistics().player().unwrap().carried_stockpile();
    let profile = registries
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap();
    for input in profile.inputs() {
        deposit_lot_for_test(
            registries,
            state,
            source,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_assemble_equipment(registries, state, definition, source)
        .unwrap()
        .commit(state)
        .unwrap()
}

#[test]
fn saw_blade_service_requires_carried_hammer_and_pays_atomic_wear() {
    use crate::content::{EQUIPMENT_COPPER_HAND_SAW, EQUIPMENT_STONE_COBBING_HAMMER};
    use crate::logistics::{validate_drop_equipment, validate_pickup_equipment};
    let (registries, mut state, _) = worn_pick_with_player();
    let saw = assemble_service_test_equipment(&registries, &mut state, EQUIPMENT_COPPER_HAND_SAW);
    degrade_equipment_condition_for_test(&mut state, saw, 100_000);
    let source = state.logistics().player().unwrap().carried_stockpile();
    let profile = registries
        .equipment()
        .get_equipment(EQUIPMENT_COPPER_HAND_SAW)
        .unwrap()
        .maintenance_profile()
        .unwrap();
    assert_eq!(
        profile.exchange_tool(),
        Some((EQUIPMENT_STONE_COBBING_HAMMER, 500))
    );
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        profile.replacement(),
        profile.full_service_replacement_mass(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let hammer =
        assemble_service_test_equipment(&registries, &mut state, EQUIPMENT_STONE_COBBING_HAMMER);
    let before = state.clone();
    let error = PlayerEquipmentMaintenanceStartError::Validation(
        EquipmentMaintenanceError::ExchangeToolUnavailable {
            definition: EQUIPMENT_STONE_COBBING_HAMMER,
        },
    );
    assert_eq!(
        validate_start_player_equipment_maintenance(&registries, &state, saw).err(),
        Some(error.clone())
    );
    let option = player_equipment_maintenance_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|o| o.equipment() == saw)
        .unwrap();
    assert!(option.replacement_ready());
    assert_eq!(option.admission(), &Err(error));
    assert_eq!(state, before);

    validate_pickup_equipment(&registries, &state, hammer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let stale = validate_start_player_equipment_maintenance(&registries, &state, saw).unwrap();
    validate_drop_equipment(&registries, &state, hammer)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before = state.clone();
    assert!(stale.commit(&mut state).is_err());
    assert_eq!(state, before);
    validate_pickup_equipment(&registries, &state, hammer)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let matter = calculate_matter_accounting(&state).unwrap().total();
    let revision = state.equipment().revision();
    let start = validate_start_player_equipment_maintenance(&registries, &state, saw)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(start.exchange_tool(), Some(hammer));
    assert_eq!(state.equipment().revision(), revision + 2);
    assert_eq!(
        state.equipment().get_equipment(hammer).unwrap().condition(),
        Condition::new(999_500).unwrap()
    );
    assert_eq!(
        state.equipment().get_equipment(saw).unwrap().condition(),
        start.condition_before()
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(source)
            .unwrap()
            .get_mass(profile.spent()),
        profile.full_service_replacement_mass()
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    let bytes =
        serde_json::to_vec(&crate::persistence::SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<crate::persistence::LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    while state.tick() < start.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
        let _ = advance_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    assert_eq!(
        state.equipment().get_equipment(saw).unwrap().condition(),
        Condition::PRISTINE
    );
    assert_eq!(
        state.equipment().get_equipment(hammer).unwrap().condition(),
        Condition::new(999_500).unwrap()
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
}

#[test]
fn drill_bit_service_selects_first_usable_carried_hammer_and_preserves_other_tools() {
    use crate::content::{
        EQUIPMENT_STONE_COBBING_HAMMER, EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL,
        EQUIPMENT_TIMBER_FLYWHEEL_LATHE, EQUIPMENT_TIMBER_SPINDLE_DRILL,
        EQUIPMENT_TIMBER_SPRING_POLE_LATHE, EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL,
    };
    use crate::logistics::validate_pickup_equipment;
    let (registries, mut state, _) = worn_pick_with_player();
    for (definition, wear) in [
        (EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL, 250),
        (EQUIPMENT_TIMBER_SPINDLE_DRILL, 250),
        (EQUIPMENT_TIMBER_TRIPOD_CORE_DRILL, 250),
        (EQUIPMENT_TIMBER_SPRING_POLE_LATHE, 500),
        (EQUIPMENT_TIMBER_FLYWHEEL_LATHE, 500),
    ] {
        let profile = registries
            .equipment()
            .get_equipment(definition)
            .unwrap()
            .maintenance_profile()
            .unwrap();
        assert_eq!(
            profile.exchange_tool(),
            Some((EQUIPMENT_STONE_COBBING_HAMMER, wear))
        );
    }
    let drill = assemble_service_test_equipment(
        &registries,
        &mut state,
        EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL,
    );
    degrade_equipment_condition_for_test(&mut state, drill, 100_000);
    let source = state.logistics().player().unwrap().carried_stockpile();
    let profile = registries
        .equipment()
        .get_equipment(EQUIPMENT_STONE_FLYWHEEL_PUMP_DRILL)
        .unwrap()
        .maintenance_profile()
        .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        profile.replacement(),
        profile.full_service_replacement_mass(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();

    let broken =
        assemble_service_test_equipment(&registries, &mut state, EQUIPMENT_STONE_COBBING_HAMMER);
    degrade_equipment_condition_for_test(&mut state, broken, 1_000_000);
    validate_pickup_equipment(&registries, &state, broken)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before = state.clone();
    assert_eq!(
        validate_start_player_equipment_maintenance(&registries, &state, drill).err(),
        Some(PlayerEquipmentMaintenanceStartError::Validation(
            EquipmentMaintenanceError::ExchangeToolUnavailable {
                definition: EQUIPMENT_STONE_COBBING_HAMMER
            }
        ))
    );
    assert_eq!(state, before);

    let first =
        assemble_service_test_equipment(&registries, &mut state, EQUIPMENT_STONE_COBBING_HAMMER);
    let second =
        assemble_service_test_equipment(&registries, &mut state, EQUIPMENT_STONE_COBBING_HAMMER);
    assert!(broken < first && first < second);
    for hammer in [second, first] {
        validate_pickup_equipment(&registries, &state, hammer)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let started = validate_start_player_equipment_maintenance(&registries, &state, drill)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(started.exchange_tool(), Some(first));
    assert_eq!(
        state.equipment().get_equipment(first).unwrap().condition(),
        Condition::new(999_750).unwrap()
    );
    assert_eq!(
        state.equipment().get_equipment(second).unwrap().condition(),
        Condition::PRISTINE
    );
    assert_eq!(
        state.equipment().get_equipment(broken).unwrap().condition(),
        Condition::FAILED
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
    while state.tick() < started.completes_at() {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(
        state.equipment().get_equipment(drill).unwrap().condition(),
        Condition::PRISTINE
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
}

#[test]
fn hot_replacement_is_not_ready_and_maintenance_rejects_without_mutation() {
    let (registries, mut state, pick) = worn_pick_with_player();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let option = player_equipment_maintenance_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap();
    let hot = Temperature::from_millikelvin(400_000);
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        option.replacement(),
        option.required_replacement_mass(),
        hot,
    )
    .unwrap();
    let before = state.clone();
    assert!(
        !player_equipment_maintenance_options(&registries, &state)
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.equipment() == pick)
            .unwrap()
            .replacement_ready()
    );
    assert!(matches!(
        validate_start_player_equipment_maintenance(&registries, &state, pick),
        Err(PlayerEquipmentMaintenanceStartError::Resolution(
            EquipmentMaintenanceResolutionError::ReplacementMaterialTooHot {
                commodity,
                temperature,
                maximum,
            }
        )) if commodity == option.replacement()
            && temperature == hot && maximum == Temperature::from_millikelvin(353_150)
    ));
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn maintenance_uses_newer_cool_replacement_without_consuming_hot_material() {
    let (registries, mut state, pick) = worn_pick_with_player();
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let option = player_equipment_maintenance_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap();
    let hot_lot = deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        option.replacement(),
        option.required_replacement_mass(),
        Temperature::from_millikelvin(400_000),
    )
    .unwrap();
    deposit_lot_for_test(
        &registries,
        &mut state,
        carried,
        option.replacement(),
        option.required_replacement_mass(),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let matter_before = calculate_matter_accounting(&state).unwrap().total();
    assert!(
        player_equipment_maintenance_options(&registries, &state)
            .unwrap()
            .into_iter()
            .find(|candidate| candidate.equipment() == pick)
            .unwrap()
            .replacement_ready()
    );
    let started = validate_start_player_equipment_maintenance(&registries, &state, pick)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(started.equipment(), pick);
    assert_eq!(started.material_mass(), option.required_replacement_mass());
    assert_eq!(
        state.inventory().get_lot(hot_lot).unwrap().mass(),
        option.required_replacement_mass()
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        matter_before
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn local_service_source_rejects_remote_stock_before_inspecting_material() {
    use crate::logistics::PlayerStockpileAccessError;
    let (registries, mut state, pick) = worn_pick_with_player();
    let source =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000)).unwrap();
    let remote_position = VoxelCoord::new(2, 0, 0);
    validate_place_ground_stockpile(&state, source, remote_position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let before = state.clone();
    let access = PlayerStockpileAccessError::RemoteKnownStockpile {
        stockpile: source,
        stockpile_position: remote_position,
        player_position: VoxelCoord::new(0, 0, 0),
    };
    assert_eq!(
        player_equipment_maintenance_options_from(&registries, &state, source).err(),
        Some(PlayerEquipmentMaintenanceCatalogError::SourceAccess(access))
    );
    assert_eq!(
        validate_start_player_equipment_maintenance_from(&registries, &state, pick, source).err(),
        Some(PlayerEquipmentMaintenanceStartError::Validation(
            EquipmentMaintenanceError::MaterialSourceAccess(access)
        ))
    );
    assert_eq!(state, before);
}

#[test]
fn remote_target_maintenance_rejects_before_resolving_service_requirements() {
    use crate::logistics::{PlayerEquipmentAccessError, relocate_player_for_test};

    let (registries, mut state, pick) = worn_pick_with_player();
    let equipment_position = state.logistics().equipment_position(pick).unwrap();
    let player_position = VoxelCoord::new(4, 0, 0);
    relocate_player_for_test(&mut state, player_position);
    let before = state.clone();
    assert!(
        player_equipment_maintenance_options(&registries, &state)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        validate_start_player_equipment_maintenance(&registries, &state, pick),
        Err(PlayerEquipmentMaintenanceStartError::Validation(
            EquipmentMaintenanceError::EquipmentAccess(
                PlayerEquipmentAccessError::RemoteKnownEquipment {
                    equipment,
                    equipment_position: at,
                    player_position: player_at,
                }
            )
        )) if equipment == pick && at == equipment_position && player_at == player_position
    ));
    assert_eq!(state, before);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

#[test]
fn dead_player_cannot_inspect_maintenance_replacement_stock_during_start() {
    use crate::survival::{Vitality, player_record_with_thermal_comfort};

    let (registries, mut state, pick) = worn_pick_with_player();
    let ready_before = player_equipment_maintenance_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.equipment() == pick)
        .unwrap();
    assert!(!ready_before.replacement_ready());
    assert!(matches!(
        validate_start_player_equipment_maintenance(&registries, &state, pick),
        Err(PlayerEquipmentMaintenanceStartError::Resolution(
            EquipmentMaintenanceResolutionError::InsufficientReplacementMaterial { .. }
        ))
    ));
    let player = *state.survival().player().unwrap();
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
    let snapshot = state.clone();
    assert!(matches!(
        player_equipment_maintenance_options(&registries, &state),
        Err(PlayerEquipmentMaintenanceCatalogError::PlayerDead)
    ));
    assert!(matches!(
        validate_start_player_equipment_maintenance(&registries, &state, pick),
        Err(PlayerEquipmentMaintenanceStartError::PlayerDead)
    ));
    assert_eq!(state, snapshot);
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
