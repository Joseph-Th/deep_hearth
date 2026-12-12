//! Contract tests for comminution execution and replay.

use super::*;
use crate::capability::{
    CapabilityComparison, CapabilityDefinition, CapabilityId, CapabilityImprovement,
    CapabilityProfile, CapabilityRequirement, CapabilityValue, CapabilityValueKind,
};
use crate::content::{
    ENERGY_MECHANICAL_SMALL_DRIVE, EQUIPMENT_COPPER_REINFORCED_STONE_CRUSHER,
    EQUIPMENT_STONE_COBBING_HAMMER, EQUIPMENT_STONE_CRUSHER, EQUIPMENT_STONE_MORTAR_AND_PESTLE,
    EQUIPMENT_STONE_ROTARY_QUERN, FORM_CONCENTRATE, FORM_CRUSHED, FORM_CRUSHER_BLOCK,
    FORM_CRUSHER_JAW_FACE, FORM_HANDLE, FORM_INGOT, FORM_ORE, FORM_REINFORCEMENT, FORM_TAILINGS,
    FORM_TOOL, MATERIAL_CASSITERITE, MATERIAL_COPPER, MATERIAL_SLAG, MATERIAL_STONE, MATERIAL_WOOD,
    PROCESS_CRUSH_ORE, PROCESS_HAND_BREAK_ORE, PROCESS_HAND_GRIND_CRUSHED_ORE,
    PROCESS_REGRIND_CASSITERITE_PICKING_TAILINGS, build_registries,
    make_test_registries_with_comminution,
};
use crate::core::quantity::{AggregateMass, Length, Mass, MassSpecificEnergy};
use crate::core::state::{StateValidationError, validate_loaded_state};
use crate::core::time::TickSpan;
use crate::energy::{
    EnergyCarrier, EnergyStoreDefinition, EnergyStoreDefinitionId,
    add_energy_store_with_initial_for_fixture,
};
use crate::equipment::{
    CapabilityConditionCurve, CapabilityConditionPoint, EquipmentDefinition, EquipmentDefinitionId,
    EquipmentId, add_equipment, validate_assemble_equipment, validate_upgrade_equipment,
};
use crate::inventory::{
    MaterialLotId, add_solid_stockpile_for_test, deposit_composed_lot_for_test,
    deposit_lot_for_test, deposit_lot_spec_for_test,
};
use crate::labor::PlayerWork;
use crate::logistics::{
    PlayerEquipmentAccessError, PlayerStockpileAccessError, place_equipment_for_fixture,
    validate_initialize_player_logistics, validate_place_ground_stockpile,
};
use crate::maintenance::{Condition, MaintenanceThresholds};
use crate::material::CompositionComponent;
use crate::matter::calculate_matter_accounting;
use crate::ore_processing::{
    ComminutionProcessDefinition, ManualOreJobValidationError, ManualOrePhysicsError,
    PoweredOreJobValidationError, PoweredOreProcessProfile,
};
use crate::persistence::{LoadError, LoadedSaveEnvelope, SaveEnvelope, validate_persistable_state};
use crate::player::validate_admit_player;
use crate::production::{ProcessDefinition, StartProcessError, validate_start_process};
use crate::simulation::advance_tick;
use crate::spatial::VoxelCoord;
use crate::survival::{assess_survival, initialize_player_survival};

const MASS_FLOW_CAPABILITY: CapabilityId = CapabilityId::new(970_001);
const MAX_BATCH_MASS_CAPABILITY: CapabilityId = CapabilityId::new(970_002);
const CRUSHER: EquipmentDefinitionId = EquipmentDefinitionId::new(970_001);
const ENERGY_STORE_DEFINITION: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(970_001);
const COMPATIBLE_ENERGY_STORE_DEFINITION: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(970_002);
const PROCESS: ProcessId = ProcessId::new(970_001);
const INPUT_TEMPERATURE: Temperature = Temperature::from_millikelvin(300_000);
const SPECIFIC_WORK: MassSpecificEnergy = MassSpecificEnergy::from_nanojoules_per_milligram(100);

#[test]
fn authored_quern_regrinds_coarse_cassiterite_picking_tailings_without_purifying_them() {
    let registries = build_registries();
    let mut state = AppState::new();
    let mass = Mass::from_milligrams(78_000);
    let source = add_solid_stockpile_for_test(&mut state, mass).unwrap();
    let destination = add_solid_stockpile_for_test(&mut state, mass).unwrap();
    let grade = MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_CASSITERITE, 230_769),
        CompositionComponent::new(MATERIAL_STONE, 769_231),
    ])
    .unwrap();
    let coarse = ParticleSizeRange::new(
        Length::from_micrometers(2_000),
        Length::from_micrometers(10_000),
    )
    .unwrap();
    let feed = MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_STONE, FORM_TAILINGS),
        mass,
        INPUT_TEMPERATURE,
        grade.clone(),
        coarse,
    )
    .unwrap();
    let lot = deposit_lot_spec_for_test(&registries, &mut state, source, feed).unwrap();
    let profile = registries
        .equipment()
        .get_equipment(EQUIPMENT_STONE_ROTARY_QUERN)
        .unwrap()
        .assembly_profile()
        .unwrap();
    let assembly = add_solid_stockpile_for_test(&mut state, profile.input_mass()).unwrap();
    for component in profile.inputs() {
        deposit_lot_for_test(
            &registries,
            &mut state,
            assembly,
            component.commodity(),
            component.mass(),
            INPUT_TEMPERATURE,
        )
        .unwrap();
    }
    let quern =
        validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_ROTARY_QUERN, assembly)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let drive = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(500_000_000_000),
    )
    .unwrap();
    let selection = [MaterialLotSelection::new(lot, mass)];
    let resolved = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS_REGRIND_CASSITERITE_PICKING_TAILINGS,
            source,
            &selection,
            quern,
            drive,
        ),
    )
    .unwrap();
    let product = &resolved.process_resolution().outputs()[0];
    assert_eq!(
        product.commodity(),
        CommodityKey::new(MATERIAL_STONE, FORM_TAILINGS)
    );
    assert_eq!(product.composition(), &grade);
    assert_eq!(product.mass(), mass);
    assert_eq!(
        product.particle_size(),
        Some(
            ParticleSizeRange::new(
                Length::from_micrometers(500),
                Length::from_micrometers(2_000),
            )
            .unwrap()
        )
    );
    assert!(!resolved.required_energy().is_zero());
    let baseline = calculate_matter_accounting(&state).unwrap().total();
    let ticks = resolved.process_resolution().duration().value();
    validate_start_process(
        &registries,
        &state,
        resolved.process_resolution(),
        source,
        destination,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    for _ in 0..ticks {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .unwrap()
            .stored_mass(),
        mass
    );
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        baseline
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

fn crushed_particle_size() -> ParticleSizeRange {
    match ParticleSizeRange::new(
        Length::from_micrometers(1),
        Length::from_micrometers(20_000),
    ) {
        Ok(range) => range,
        Err(error) => panic!("comminution particle-size fixture failed: {error}"),
    }
}

fn assemble_stone_mortar(registries: &Registries, state: &mut AppState) -> EquipmentId {
    let assembly = add_solid_stockpile_for_test(state, Mass::from_milligrams(1_000_000))
        .unwrap_or_else(|error| panic!("mortar assembly stockpile failed: {error}"));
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
            assembly,
            commodity,
            mass,
            INPUT_TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("mortar assembly material failed: {error}"));
    }
    validate_assemble_equipment(
        registries,
        state,
        EQUIPMENT_STONE_MORTAR_AND_PESTLE,
        assembly,
    )
    .unwrap_or_else(|error| panic!("mortar assembly failed: {error}"))
    .commit(state)
    .unwrap_or_else(|error| panic!("mortar assembly commit failed: {error}"))
}

fn assemble_stone_cobbing_hammer(fixture: &mut ManualComminutionFixture) -> EquipmentId {
    let assembly = add_solid_stockpile_for_test(&mut fixture.state, Mass::from_milligrams(800_000))
        .unwrap_or_else(|error| panic!("cobbing-hammer assembly stockpile failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_TOOL),
            Mass::from_milligrams(600_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(200_000),
        ),
    ] {
        deposit_lot_for_test(
            &fixture.registries,
            &mut fixture.state,
            assembly,
            commodity,
            mass,
            INPUT_TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("cobbing-hammer assembly material failed: {error}"));
    }
    validate_assemble_equipment(
        &fixture.registries,
        &fixture.state,
        EQUIPMENT_STONE_COBBING_HAMMER,
        assembly,
    )
    .unwrap_or_else(|error| panic!("cobbing-hammer assembly failed: {error}"))
    .commit(&mut fixture.state)
    .unwrap_or_else(|error| panic!("cobbing-hammer assembly commit failed: {error}"))
}

#[test]
fn mineral_chip_recovery_conserves_mixed_feed_and_routes_into_dedicated_ore_storage() {
    use crate::content::{
        FORM_CHIP, MATERIAL_GRAPHITE, PROCESS_HAND_CRUSH_MINERAL_CHIPS, STORAGE_STONE_ORE_BIN,
    };
    use crate::inventory::validate_build_storage_enclosure;
    let registries = build_registries();
    let mut state = AppState::new();
    let site = VoxelCoord::new(0, 0, 0);
    let source =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(20_000_000)).unwrap();
    let bin = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(300_000_000)).unwrap();
    for pile in [source, bin] {
        validate_place_ground_stockpile(&state, pile, site)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&registries, &state, site)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for part in registries
        .storage()
        .get(STORAGE_STONE_ORE_BIN)
        .unwrap()
        .assembly_profile()
        .inputs()
    {
        deposit_lot_for_test(
            &registries,
            &mut state,
            source,
            part.commodity(),
            part.mass(),
            INPUT_TEMPERATURE,
        )
        .unwrap();
    }
    validate_build_storage_enclosure(&registries, &state, STORAGE_STONE_ORE_BIN, bin, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let mass = Mass::from_milligrams(100_000);
    let composition = MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_GRAPHITE, 800_000),
        CompositionComponent::new(MATERIAL_STONE, 200_000),
    ])
    .unwrap();
    let chip = CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP);
    let product = CommodityKey::new(MATERIAL_GRAPHITE, FORM_CRUSHED);
    let graphite = deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        chip,
        mass,
        INPUT_TEMPERATURE,
        composition.clone(),
    )
    .unwrap();
    let wood = deposit_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
        mass,
        INPUT_TEMPERATURE,
    )
    .unwrap();
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let before = state.clone();
    let selection = [MaterialLotSelection::new(wood, mass)];
    let invalid = resolve_manual_comminution_process(
        &registries,
        &state,
        ManualComminutionRequest::new(PROCESS_HAND_CRUSH_MINERAL_CHIPS, source, &selection),
    );
    if let Ok(resolved) = invalid {
        assert!(
            validate_start_manual_comminution(&registries, &state, &resolved, source, source)
                .is_err()
        );
    }
    assert_eq!(state, before);
    let selection = [MaterialLotSelection::new(graphite, mass)];
    let resolved = resolve_manual_comminution_process(
        &registries,
        &state,
        ManualComminutionRequest::new(PROCESS_HAND_CRUSH_MINERAL_CHIPS, source, &selection),
    )
    .unwrap();
    let output = &resolved.process_resolution().outputs()[0];
    assert_eq!(output.commodity(), product);
    assert_eq!(output.mass(), mass);
    assert_eq!(output.temperature(), INPUT_TEMPERATURE);
    assert_eq!(output.composition(), &composition);
    let size = output.particle_size().unwrap();
    assert_eq!(size.minimum_diameter(), Length::from_micrometers(2_000));
    assert_eq!(size.maximum_diameter(), Length::from_micrometers(10_000));
    let duration = resolved.duration();
    let _job = validate_start_manual_comminution(&registries, &state, &resolved, source, bin)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..10 {
        let _ = advance_tick(&registries, &mut state).unwrap();
    }
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert_eq!(state, replay);
    for branch in [&mut state, &mut replay] {
        for _ in 10..duration.value() {
            let _ = advance_tick(&registries, branch).unwrap();
        }
        assert!(branch.player_work().active().is_none());
        let output = branch
            .inventory()
            .get_lot(branch.inventory().lot_ids(bin).next().unwrap())
            .unwrap();
        assert_eq!(output.commodity(), product);
        assert_eq!(output.mass(), mass);
        assert_eq!(output.composition(), &composition);
        assert_eq!(output.particle_size(), Some(size));
        assert_eq!(
            calculate_matter_accounting(branch).unwrap().total(),
            conserved
        );
        validate_persistable_state(&registries, branch).unwrap();
    }
    assert_eq!(state, replay);
}

#[test]
fn mortar_grinding_bridges_coarse_hand_broken_ore_to_liberated_fines_without_changing_composition()
{
    let registries = build_registries();
    let mut state = AppState::new();
    initialize_player_survival(&registries, &mut state)
        .unwrap_or_else(|error| panic!("mortar grinding survival setup failed: {error}"));
    let mass = Mass::from_milligrams(100_000);
    let source = add_solid_stockpile_for_test(&mut state, mass)
        .unwrap_or_else(|error| panic!("mortar grinding source failed: {error}"));
    let destination = add_solid_stockpile_for_test(&mut state, mass)
        .unwrap_or_else(|error| panic!("mortar grinding destination failed: {error}"));
    let definition = registries
        .ore_processing()
        .get_manual_comminution(PROCESS_HAND_GRIND_CRUSHED_ORE)
        .unwrap_or_else(|| panic!("manual mortar grinding definition disappeared"));
    let coarse = definition
        .input_particle_size_range()
        .unwrap_or_else(|| panic!("manual mortar grinding lost its coarse-feed range"));
    let input = MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED),
        mass,
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
        coarse,
    )
    .unwrap_or_else(|error| panic!("mortar grinding input failed: {error}"));
    let lot = deposit_lot_spec_for_test(&registries, &mut state, source, input)
        .unwrap_or_else(|error| panic!("mortar grinding lot failed: {error}"));
    let mortar = assemble_stone_mortar(&registries, &mut state);
    let selection = [MaterialLotSelection::new(lot, mass)];

    let unaided = resolve_manual_comminution_process(
        &registries,
        &state,
        ManualComminutionRequest::new(PROCESS_HAND_GRIND_CRUSHED_ORE, source, &selection),
    )
    .unwrap_or_else(|error| panic!("unaided mortar-route projection failed: {error}"));
    let assisted = resolve_manual_comminution_process(
        &registries,
        &state,
        ManualComminutionRequest::new(PROCESS_HAND_GRIND_CRUSHED_ORE, source, &selection)
            .with_equipment(mortar),
    )
    .unwrap_or_else(|error| panic!("mortar-assisted grinding resolution failed: {error}"));
    assert!(assisted.duration() < unaided.duration());
    assert_eq!(
        assisted.processing_rate(),
        MassFlow::from_milligrams_per_second(600)
    );
    let outputs = assisted.process_resolution().outputs();
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        outputs[0].commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(outputs[0].mass(), mass);
    assert_eq!(outputs[0].composition(), &mixed_ore_composition());
    assert_eq!(
        outputs[0].particle_size(),
        Some(definition.output_particle_size())
    );
    assert!(definition.output_particle_size().maximum_diameter() < coarse.maximum_diameter());

    let matter_before = calculate_matter_accounting(&state)
        .unwrap_or_else(|error| panic!("mortar grinding matter setup failed: {error}"))
        .total();
    let duration = assisted.duration();
    let _job =
        validate_start_manual_comminution(&registries, &state, &assisted, source, destination)
            .unwrap_or_else(|error| panic!("mortar grinding start failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("mortar grinding commit failed: {error}"));
    for _ in 0..duration.value() {
        let _ = advance_tick(&registries, &mut state)
            .unwrap_or_else(|error| panic!("mortar grinding tick failed: {error}"));
    }
    assert_eq!(state.player_work().active(), None);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(destination)
            .map(|stockpile| stockpile.stored_mass()),
        Some(mass)
    );
    let output_lot_id = state
        .inventory()
        .lot_ids(destination)
        .next()
        .unwrap_or_else(|| panic!("mortar grinding output lot disappeared"));
    let output_lot = state
        .inventory()
        .get_lot(output_lot_id)
        .unwrap_or_else(|| panic!("mortar grinding output lot disappeared"));
    assert_eq!(
        output_lot.commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(output_lot.mass(), mass);
    assert_eq!(output_lot.composition(), &mixed_ore_composition());
    assert_eq!(
        output_lot.particle_size(),
        Some(definition.output_particle_size())
    );
    let before_retry = state.clone();
    assert_eq!(
        resolve_manual_comminution_process(
            &registries,
            &state,
            ManualComminutionRequest::new(
                PROCESS_HAND_GRIND_CRUSHED_ORE,
                destination,
                &[MaterialLotSelection::new(output_lot_id, mass)],
            ),
        )
        .err(),
        Some(ManualComminutionResolutionError::Batch(
            ComminutionBatchError::InputParticleSizeOutsideOperatingRange {
                required: coarse,
                found: definition.output_particle_size(),
            }
        )),
        "fine mortar output must not re-enter the same grinding route"
    );
    assert_eq!(state, before_retry);
    assert_eq!(
        calculate_matter_accounting(&state)
            .unwrap_or_else(|error| panic!("mortar grinding matter audit failed: {error}"))
            .total(),
        matter_before
    );
    validate_loaded_state(&registries, &state)
        .unwrap_or_else(|error| panic!("mortar grinding state audit failed: {error}"));
}

#[test]
fn copper_reinforced_stone_crusher_increases_real_throughput_and_single_batch_capacity() {
    let registries = build_registries();
    let mut state = AppState::new();
    let full_upgraded_batch = Mass::from_milligrams(1_500_000);
    let source = add_solid_stockpile_for_test(&mut state, full_upgraded_batch)
        .unwrap_or_else(|error| panic!("reinforced crusher source failed: {error}"));
    let lot = deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        full_upgraded_batch,
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
    )
    .unwrap_or_else(|error| panic!("reinforced crusher ore failed: {error}"));

    let assembly = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(2_000_000))
        .unwrap_or_else(|error| panic!("reinforced crusher assembly source failed: {error}"));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_BLOCK),
            Mass::from_milligrams(1_200_000),
        ),
        (
            CommodityKey::new(MATERIAL_STONE, FORM_CRUSHER_JAW_FACE),
            Mass::from_milligrams(400_000),
        ),
        (
            CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
            Mass::from_milligrams(400_000),
        ),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            assembly,
            commodity,
            mass,
            INPUT_TEMPERATURE,
        )
        .unwrap_or_else(|error| panic!("reinforced crusher assembly material failed: {error}"));
    }
    let crusher =
        validate_assemble_equipment(&registries, &state, EQUIPMENT_STONE_CRUSHER, assembly)
            .unwrap_or_else(|error| panic!("stone crusher assembly validation failed: {error}"))
            .commit(&mut state)
            .unwrap_or_else(|error| panic!("stone crusher assembly commit failed: {error}"));
    let energy = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_MECHANICAL_SMALL_DRIVE,
        Energy::from_nanojoules(10_000_000_000_000),
    )
    .unwrap_or_else(|error| panic!("reinforced crusher energy fixture failed: {error}"));

    let comparison_mass = Mass::from_milligrams(1_000_000);
    let base = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS_CRUSH_ORE,
            source,
            &[MaterialLotSelection::new(lot, comparison_mass)],
            crusher,
            energy,
        ),
    )
    .unwrap_or_else(|error| panic!("base stone crusher resolution failed: {error}"));
    assert!(matches!(
        resolve_comminution_process(
            &registries,
            &state,
            ComminutionRequest::new(
                PROCESS_CRUSH_ORE,
                source,
                &[MaterialLotSelection::new(lot, full_upgraded_batch)],
                crusher,
                energy,
            ),
        ),
        Err(ComminutionResolutionError::BatchMassExceeded { selected, maximum })
            if selected == full_upgraded_batch && maximum == comparison_mass
    ));

    let reinforcement = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(20_000))
        .unwrap_or_else(|error| panic!("reinforced crusher copper source failed: {error}"));
    deposit_lot_for_test(
        &registries,
        &mut state,
        reinforcement,
        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
        Mass::from_milligrams(20_000),
        INPUT_TEMPERATURE,
    )
    .unwrap_or_else(|error| panic!("reinforced crusher copper material failed: {error}"));
    validate_upgrade_equipment(
        &registries,
        &state,
        crusher,
        EQUIPMENT_COPPER_REINFORCED_STONE_CRUSHER,
        reinforcement,
    )
    .unwrap_or_else(|error| panic!("reinforced crusher upgrade validation failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("reinforced crusher upgrade commit failed: {error}"));

    let upgraded_same_mass = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS_CRUSH_ORE,
            source,
            &[MaterialLotSelection::new(lot, comparison_mass)],
            crusher,
            energy,
        ),
    )
    .unwrap_or_else(|error| panic!("reinforced crusher same-mass resolution failed: {error}"));
    assert!(
        upgraded_same_mass.process_resolution().duration() < base.process_resolution().duration(),
        "copper reinforcement must shorten the same crushing workload"
    );
    let upgraded_full_batch = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS_CRUSH_ORE,
            source,
            &[MaterialLotSelection::new(lot, full_upgraded_batch)],
            crusher,
            energy,
        ),
    )
    .unwrap_or_else(|error| panic!("reinforced crusher full-batch resolution failed: {error}"));
    assert_eq!(
        upgraded_full_batch.process_resolution().input_mass(),
        full_upgraded_batch
    );
}

#[test]
fn cobbing_hammer_is_an_ordinary_wearing_attention_investment_with_exact_save_replay() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = unadmitted_manual_comminution_fixture(mass);
    let hammer = assemble_stone_cobbing_hammer(&mut fixture);
    admit_manual_comminution_fixture(&mut fixture, &[hammer]);
    let hand = resolve_manual_comminution(&fixture, mass);
    let assisted = resolve_manual_comminution_process(
        &fixture.registries,
        &fixture.state,
        ManualComminutionRequest::new(
            PROCESS_HAND_BREAK_ORE,
            fixture.source,
            &[MaterialLotSelection::new(fixture.lot, mass)],
        )
        .with_equipment(hammer),
    )
    .unwrap_or_else(|error| panic!("cobbing-hammer resolution failed: {error}"));

    assert_eq!(
        assisted.processing_rate(),
        MassFlow::from_milligrams_per_second(750)
    );
    assert_eq!(assisted.duration(), TickSpan::new(38));
    assert!(assisted.duration() < hand.duration());
    assert_eq!(
        assisted.process_resolution().outputs(),
        hand.process_resolution().outputs(),
        "cobbing equipment must improve attention without changing comminution yield or sizing"
    );
    let condition_after = assisted
        .process_resolution()
        .equipment_condition_after()
        .unwrap_or_else(|| panic!("cobbing-hammer resolution lost its wear outcome"));
    assert!(condition_after < Condition::PRISTINE);

    let matter_before = calculate_matter_accounting(&fixture.state)
        .unwrap_or_else(|error| panic!("cobbing-hammer matter audit failed: {error}"))
        .total();
    let duration = assisted.duration();
    let job = validate_start_manual_comminution(
        &fixture.registries,
        &fixture.state,
        &assisted,
        fixture.source,
        fixture.destination,
    )
    .unwrap_or_else(|error| panic!("cobbing-hammer start failed: {error}"))
    .commit(&mut fixture.state)
    .unwrap_or_else(|error| panic!("cobbing-hammer start commit failed: {error}"));
    let job_record = fixture
        .state
        .production()
        .get_job(job)
        .unwrap_or_else(|| panic!("cobbing-hammer job disappeared after start"));
    assert_eq!(
        job_record
            .equipment_provider()
            .map(|provider| provider.equipment()),
        Some(hammer)
    );
    assert_eq!(
        job_record.equipment_condition_after(),
        Some(condition_after)
    );

    for _ in 0..10 {
        let _ = advance_tick(&fixture.registries, &mut fixture.state)
            .unwrap_or_else(|error| panic!("cobbing-hammer pre-save tick failed: {error}"));
    }
    validate_persistable_state(&fixture.registries, &fixture.state)
        .unwrap_or_else(|error| panic!("cobbing-hammer save baseline must persist: {error}"));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&fixture.registries, &fixture.state))
        .unwrap_or_else(|error| panic!("cobbing-hammer save serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("cobbing-hammer save decode failed: {error}"));
    let mut loaded = decoded
        .into_state(&fixture.registries)
        .unwrap_or_else(|error| panic!("cobbing-hammer save validation failed: {error}"));
    assert_eq!(loaded, fixture.state);

    for _ in 10..duration.value() {
        let _ = advance_tick(&fixture.registries, &mut fixture.state)
            .unwrap_or_else(|error| panic!("cobbing-hammer uninterrupted tick failed: {error}"));
        let _ = advance_tick(&fixture.registries, &mut loaded)
            .unwrap_or_else(|error| panic!("cobbing-hammer resumed tick failed: {error}"));
    }
    assert_eq!(loaded, fixture.state);
    assert_eq!(
        fixture
            .state
            .equipment()
            .get_equipment(hammer)
            .map(|record| record.condition()),
        Some(condition_after)
    );
    assert_eq!(
        calculate_matter_accounting(&fixture.state)
            .unwrap_or_else(|error| panic!("cobbing-hammer final matter audit failed: {error}"))
            .total(),
        matter_before
    );
    validate_loaded_state(&fixture.registries, &fixture.state)
        .unwrap_or_else(|error| panic!("cobbing-hammer final state audit failed: {error}"));
}

fn copper_bearing_tailings_composition() -> MaterialComposition {
    MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_COPPER, 130_435),
        CompositionComponent::new(MATERIAL_STONE, 869_565),
    ])
    .unwrap_or_else(|error| panic!("tailings composition fixture failed: {error}"))
}

fn ground_particle_size() -> ParticleSizeRange {
    match ParticleSizeRange::new(Length::from_micrometers(1), Length::from_micrometers(5_000)) {
        Ok(range) => range,
        Err(error) => panic!("grinding particle-size fixture failed: {error}"),
    }
}

#[test]
fn comminution_preserves_gangue_host_and_copper_content_while_preparing_tailings() {
    let registries = make_registries_with_definition(
        EnergyCarrier::Mechanical,
        Power::from_microwatts(100),
        ComminutionProcessDefinition::new_with_input_particle_size_range(
            PROCESS,
            FORM_CRUSHED,
            FORM_CRUSHED,
            crushed_particle_size(),
            ground_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
    );
    let mut state = AppState::new();
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .unwrap_or_else(|error| panic!("tailings grinding source failed: {error}"));
    let input = MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_STONE, FORM_CRUSHED),
        Mass::from_milligrams(20),
        INPUT_TEMPERATURE,
        copper_bearing_tailings_composition(),
        crushed_particle_size(),
    )
    .unwrap_or_else(|error| panic!("tailings grinding input failed: {error}"));
    let lot = deposit_lot_spec_for_test(&registries, &mut state, source, input)
        .unwrap_or_else(|error| panic!("tailings grinding lot failed: {error}"));
    let equipment = add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE)
        .unwrap_or_else(|error| panic!("tailings grinding equipment failed: {error}"));
    let energy_store = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    )
    .unwrap_or_else(|error| panic!("tailings grinding energy failed: {error}"));

    let resolved = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS,
            source,
            &[MaterialLotSelection::new(lot, Mass::from_milligrams(20))],
            equipment,
            energy_store,
        ),
    )
    .unwrap_or_else(|error| panic!("tailings grinding resolution failed: {error}"));
    let outputs = resolved.process_resolution().outputs();
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        outputs[0].commodity(),
        CommodityKey::new(MATERIAL_STONE, FORM_CRUSHED),
        "particle-size reduction must not relabel gangue-hosted tailings as target-hosted feed"
    );
    assert_eq!(
        outputs[0].composition(),
        &copper_bearing_tailings_composition(),
        "comminution must preserve exact recoverable copper content while changing particle state"
    );
    assert_eq!(outputs[0].particle_size(), Some(ground_particle_size()));
}

fn selective_feed_particle_size() -> ParticleSizeRange {
    match ParticleSizeRange::new(
        Length::from_micrometers(5_001),
        Length::from_micrometers(20_000),
    ) {
        Ok(range) => range,
        Err(error) => panic!("selective grinding feed-size fixture failed: {error}"),
    }
}

fn condition(parts_per_million: u32) -> Condition {
    match Condition::new(parts_per_million) {
        Ok(condition) => condition,
        Err(error) => panic!("comminution condition fixture failed: {error}"),
    }
}

fn mixed_ore_composition() -> MaterialComposition {
    match MaterialComposition::new(vec![
        CompositionComponent::new(MATERIAL_COPPER, 400_000),
        CompositionComponent::new(MATERIAL_SLAG, 600_000),
    ]) {
        Ok(composition) => composition,
        Err(error) => panic!("comminution composition fixture failed: {error}"),
    }
}

fn make_registries_with_energy(carrier: EnergyCarrier, max_output_power: Power) -> Registries {
    make_registries_with_definition(
        carrier,
        max_output_power,
        ComminutionProcessDefinition::new(
            PROCESS,
            FORM_ORE,
            FORM_CRUSHED,
            crushed_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
    )
}

fn make_registries_with_definition(
    carrier: EnergyCarrier,
    max_output_power: Power,
    comminution_definition: ComminutionProcessDefinition,
) -> Registries {
    make_registries_with_definition_and_provider_batch_threshold(
        carrier,
        max_output_power,
        comminution_definition,
        Mass::from_milligrams(1),
    )
}

fn make_registries_with_definition_and_provider_batch_threshold(
    carrier: EnergyCarrier,
    max_output_power: Power,
    comminution_definition: ComminutionProcessDefinition,
    provider_batch_threshold: Mass,
) -> Registries {
    let capabilities = match CapabilityProfile::new([
        (
            MASS_FLOW_CAPABILITY,
            CapabilityValue::MassFlow(MassFlow::from_milligrams_per_second(200)),
        ),
        (
            MAX_BATCH_MASS_CAPABILITY,
            CapabilityValue::Mass(Mass::from_milligrams(100)),
        ),
    ]) {
        Ok(profile) => profile,
        Err(error) => panic!("comminution capability fixture failed: {error}"),
    };
    let thresholds = match MaintenanceThresholds::new(condition(600_000), condition(250_000)) {
        Ok(thresholds) => thresholds,
        Err(error) => panic!("comminution maintenance fixture failed: {error}"),
    };
    let throughput_curve = CapabilityConditionCurve::new(
        MASS_FLOW_CAPABILITY,
        vec![CapabilityConditionPoint::new(
            Condition::FAILED,
            CapabilityValue::MassFlow(MassFlow::ZERO),
        )],
    );
    let equipment = EquipmentDefinition::new_with_capability_condition_curves(
        CRUSHER,
        "test jaw crusher",
        Mass::from_milligrams(1_000_000),
        capabilities,
        thresholds,
        vec![throughput_curve],
    );
    let process = ProcessDefinition::new(
        PROCESS,
        "test ore crushing",
        vec![
            CapabilityRequirement::new(
                MASS_FLOW_CAPABILITY,
                CapabilityComparison::AtLeast,
                CapabilityValue::MassFlow(MassFlow::from_milligrams_per_second(1)),
            ),
            CapabilityRequirement::new(
                MAX_BATCH_MASS_CAPABILITY,
                CapabilityComparison::AtLeast,
                CapabilityValue::Mass(provider_batch_threshold),
            ),
        ],
    );
    let mut energy_definitions = vec![EnergyStoreDefinition::new_with_transfer_limits(
        ENERGY_STORE_DEFINITION,
        "test crusher work buffer",
        carrier,
        Energy::from_nanojoules(1_000_000),
        Power::ZERO,
        max_output_power,
    )];
    if carrier != EnergyCarrier::Mechanical {
        energy_definitions.push(EnergyStoreDefinition::new_with_transfer_limits(
            COMPATIBLE_ENERGY_STORE_DEFINITION,
            "test compatible mechanical crusher work buffer",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(1_000_000),
            Power::ZERO,
            max_output_power,
        ));
    }
    make_test_registries_with_comminution(
        vec![
            CapabilityDefinition::new_with_improvement(
                MASS_FLOW_CAPABILITY,
                "material mass throughput",
                CapabilityValueKind::MassFlow,
                CapabilityImprovement::Higher,
            ),
            CapabilityDefinition::new(
                MAX_BATCH_MASS_CAPABILITY,
                "maximum comminution batch mass",
                CapabilityValueKind::Mass,
            ),
        ],
        equipment,
        energy_definitions,
        process,
        comminution_definition,
    )
}

fn make_registries() -> Registries {
    make_registries_with_energy(EnergyCarrier::Mechanical, Power::from_microwatts(100))
}

#[test]
fn provider_batch_capability_threshold_does_not_become_an_operation_minimum_batch() {
    let registries = make_registries_with_definition_and_provider_batch_threshold(
        EnergyCarrier::Mechanical,
        Power::from_microwatts(100),
        ComminutionProcessDefinition::new(
            PROCESS,
            FORM_ORE,
            FORM_CRUSHED,
            crushed_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
        Mass::from_milligrams(50),
    );
    let mut state = AppState::new();
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("minimum selection source failed: {error}"));
    let lot = deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        Mass::from_milligrams(1),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
    )
    .unwrap_or_else(|error| panic!("minimum selection lot failed: {error}"));
    let equipment = add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE)
        .unwrap_or_else(|error| panic!("minimum selection crusher failed: {error}"));
    let energy_store = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    )
    .unwrap_or_else(|error| panic!("minimum selection energy failed: {error}"));

    let resolved = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS,
            source,
            &[MaterialLotSelection::new(lot, Mass::from_milligrams(1))],
            equipment,
            energy_store,
        ),
    )
    .unwrap_or_else(|error| panic!("1 mg comminution below provider threshold failed: {error}"));

    assert_eq!(
        resolved.process_resolution().input_mass(),
        Mass::from_milligrams(1)
    );
}

#[test]
fn comminution_can_reduce_particle_size_without_relabeling_the_material_form() {
    let registries = make_registries_with_definition(
        EnergyCarrier::Mechanical,
        Power::from_microwatts(100),
        ComminutionProcessDefinition::new_with_input_particle_size_range(
            PROCESS,
            FORM_CRUSHED,
            FORM_CRUSHED,
            crushed_particle_size(),
            ground_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
    );
    let mut state = AppState::new();
    assert_eq!(
        registries
            .ore_processing()
            .get_comminution(PROCESS)
            .and_then(ComminutionProcessDefinition::input_particle_size_range),
        Some(crushed_particle_size())
    );
    let source = match add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100)) {
        Ok(source) => source,
        Err(error) => panic!("grinding source fixture failed: {error}"),
    };
    let input = match MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED),
        Mass::from_milligrams(20),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
        crushed_particle_size(),
    ) {
        Ok(input) => input,
        Err(error) => panic!("grinding input specification failed: {error}"),
    };
    let lot = match deposit_lot_spec_for_test(&registries, &mut state, source, input) {
        Ok(lot) => lot,
        Err(error) => panic!("grinding input fixture failed: {error}"),
    };
    let equipment = match add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE) {
        Ok(equipment) => equipment,
        Err(error) => panic!("grinding equipment fixture failed: {error}"),
    };
    let energy_store = match add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    ) {
        Ok(energy_store) => energy_store,
        Err(error) => panic!("grinding energy fixture failed: {error}"),
    };

    let resolved = match resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS,
            source,
            &[MaterialLotSelection::new(lot, Mass::from_milligrams(20))],
            equipment,
            energy_store,
        ),
    ) {
        Ok(resolved) => resolved,
        Err(error) => panic!("same-form grinding resolution failed: {error}"),
    };
    let outputs = resolved.process_resolution().outputs();
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        outputs[0].commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(outputs[0].particle_size(), Some(ground_particle_size()));
}

#[test]
fn constrained_comminution_rejects_out_of_range_feed_without_mutation() {
    let required = selective_feed_particle_size();
    let found = crushed_particle_size();
    let registries = make_registries_with_definition(
        EnergyCarrier::Mechanical,
        Power::from_microwatts(100),
        ComminutionProcessDefinition::new_with_input_particle_size_range(
            PROCESS,
            FORM_CRUSHED,
            FORM_CRUSHED,
            required,
            ground_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
    );
    let mut state = AppState::new();
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .unwrap_or_else(|error| panic!("constrained grinding source failed: {error}"));
    let input = MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED),
        Mass::from_milligrams(20),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
        found,
    )
    .unwrap_or_else(|error| panic!("constrained grinding input failed: {error}"));
    let lot = deposit_lot_spec_for_test(&registries, &mut state, source, input)
        .unwrap_or_else(|error| panic!("constrained grinding lot seed failed: {error}"));
    let equipment = add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE)
        .unwrap_or_else(|error| panic!("constrained grinding equipment failed: {error}"));
    let energy_store = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    )
    .unwrap_or_else(|error| panic!("constrained grinding energy failed: {error}"));
    let before = state.clone();

    match resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS,
            source,
            &[MaterialLotSelection::new(lot, Mass::from_milligrams(20))],
            equipment,
            energy_store,
        ),
    ) {
        Err(ComminutionResolutionError::Batch(
            ComminutionBatchError::InputParticleSizeOutsideOperatingRange {
                required: actual_required,
                found: actual_found,
            },
        )) => {
            assert_eq!(actual_required, required);
            assert_eq!(actual_found, found);
        }
        other => panic!("out-of-range constrained grinding returned {other:?}"),
    }
    assert_eq!(state, before);
}

#[test]
fn constrained_comminution_persistence_rejects_forged_feed_size_trace() {
    let required = selective_feed_particle_size();
    let registries = make_registries_with_definition(
        EnergyCarrier::Mechanical,
        Power::from_microwatts(100),
        ComminutionProcessDefinition::new_with_input_particle_size_range(
            PROCESS,
            FORM_CRUSHED,
            FORM_CRUSHED,
            required,
            ground_particle_size(),
            PoweredOreProcessProfile::new(
                MASS_FLOW_CAPABILITY,
                MAX_BATCH_MASS_CAPABILITY,
                EnergyCarrier::Mechanical,
                SPECIFIC_WORK,
                1_000,
            ),
        ),
    );
    let mut state = AppState::new();
    let source = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .unwrap_or_else(|error| panic!("constrained persistence source failed: {error}"));
    let destination = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100))
        .unwrap_or_else(|error| panic!("constrained persistence destination failed: {error}"));
    let input = MaterialLotSpec::with_composition_and_particle_size(
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED),
        Mass::from_milligrams(20),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
        required,
    )
    .unwrap_or_else(|error| panic!("constrained persistence input failed: {error}"));
    let lot = deposit_lot_spec_for_test(&registries, &mut state, source, input)
        .unwrap_or_else(|error| panic!("constrained persistence lot seed failed: {error}"));
    let equipment = add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE)
        .unwrap_or_else(|error| panic!("constrained persistence equipment failed: {error}"));
    let energy_store = add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    )
    .unwrap_or_else(|error| panic!("constrained persistence energy failed: {error}"));
    let resolved = resolve_comminution_process(
        &registries,
        &state,
        ComminutionRequest::new(
            PROCESS,
            source,
            &[MaterialLotSelection::new(lot, Mass::from_milligrams(20))],
            equipment,
            energy_store,
        ),
    )
    .unwrap_or_else(|error| panic!("constrained persistence resolution failed: {error}"));
    let job = validate_start_process(
        &registries,
        &state,
        resolved.process_resolution(),
        source,
        destination,
    )
    .unwrap_or_else(|error| panic!("constrained persistence start failed: {error}"))
    .commit(&mut state)
    .unwrap_or_else(|error| panic!("constrained persistence commit failed: {error}"));
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));

    let mut tampered = serde_json::to_value(SaveEnvelope::new(&registries, &state))
        .unwrap_or_else(|error| panic!("constrained persistence serialization failed: {error}"));
    tampered["state"]["systems"]["production"]["jobs"][job.value().to_string()]["resources"]["consumed_inputs"]
        [0]["profile"]["particle_size"]["classes"][0]["range"]["minimum_diameter"] =
        serde_json::json!(1_u64);
    let tampered: LoadedSaveEnvelope = serde_json::from_value(tampered)
        .unwrap_or_else(|error| panic!("constrained persistence decode failed: {error}"));
    let forged = ParticleSizeRange::new(
        Length::from_micrometers(1),
        Length::from_micrometers(20_000),
    )
    .unwrap_or_else(|error| panic!("forged feed-size fixture failed: {error}"));
    assert_eq!(
        tampered.into_state(&registries),
        Err(LoadError::InvalidState(
            StateValidationError::ComminutionJob(ComminutionJobValidationError::Batch {
                job,
                error: ComminutionBatchError::InputParticleSizeOutsideOperatingRange {
                    required,
                    found: forged,
                },
            })
        ))
    );
}

struct Fixture {
    registries: Registries,
    state: AppState,
    source: StockpileId,
    destination: StockpileId,
    lot: crate::inventory::MaterialLotId,
    equipment: EquipmentId,
    energy_store: EnergyStoreId,
}

fn make_fixture_with_registries(
    registries: Registries,
    input_mass: Mass,
    equipment_condition: Condition,
    initial_energy: Energy,
) -> Fixture {
    let mut state = AppState::new();
    let source = match add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000)) {
        Ok(source) => source,
        Err(error) => panic!("comminution source fixture failed: {error}"),
    };
    let destination = match add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000)) {
        Ok(destination) => destination,
        Err(error) => panic!("comminution destination fixture failed: {error}"),
    };
    let lot = match deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        input_mass,
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
    ) {
        Ok(lot) => lot,
        Err(error) => panic!("comminution input fixture failed: {error}"),
    };
    let equipment = match add_equipment(&registries, &mut state, CRUSHER, equipment_condition) {
        Ok(equipment) => equipment,
        Err(error) => panic!("comminution equipment fixture failed: {error}"),
    };
    let energy_store = match add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        initial_energy,
    ) {
        Ok(energy_store) => energy_store,
        Err(error) => panic!("comminution energy fixture failed: {error}"),
    };
    Fixture {
        registries,
        state,
        source,
        destination,
        lot,
        equipment,
        energy_store,
    }
}

fn make_fixture(input_mass: Mass, equipment_condition: Condition) -> Fixture {
    make_fixture_with_registries(
        make_registries(),
        input_mass,
        equipment_condition,
        Energy::from_nanojoules(1_000_000),
    )
}

fn matter_total(state: &AppState) -> AggregateMass {
    match calculate_matter_accounting(state) {
        Ok(accounting) => accounting.total(),
        Err(error) => panic!("comminution matter accounting failed: {error}"),
    }
}

fn resolve_mass(
    fixture: &Fixture,
    state: &AppState,
    mass: Mass,
) -> Result<ResolvedComminution, ComminutionResolutionError> {
    resolve_comminution_process(
        &fixture.registries,
        state,
        ComminutionRequest::new(
            PROCESS,
            fixture.source,
            &[MaterialLotSelection::new(fixture.lot, mass)],
            fixture.equipment,
            fixture.energy_store,
        ),
    )
}

fn finish_job(registries: &Registries, state: &mut AppState, duration: TickSpan) {
    for _ in 0..duration.value() {
        if let Err(error) = advance_tick(registries, state) {
            panic!("comminution completion tick failed: {error}");
        }
    }
}

#[test]
fn comminution_preserves_exact_mixed_profile_and_derates_throughput_with_wear() {
    let mut fixture = make_fixture(Mass::from_milligrams(20), condition(500_000));
    let initial_matter = matter_total(&fixture.state);
    let resolved = match resolve_mass(&fixture, &fixture.state, Mass::from_milligrams(20)) {
        Ok(resolved) => resolved,
        Err(error) => panic!("comminution resolution failed: {error}"),
    };
    assert_eq!(
        resolved.processing_rate(),
        MassFlow::from_milligrams_per_second(100)
    );
    assert_eq!(resolved.required_energy(), Energy::from_nanojoules(2_000));
    assert_eq!(resolved.available_power(), Power::from_microwatts(100));
    assert_eq!(resolved.condition_before(), condition(500_000));
    assert_eq!(resolved.condition_after(), condition(499_000));
    assert_eq!(resolved.process_resolution().duration(), TickSpan::new(1));
    assert_eq!(resolved.process_resolution().outputs().len(), 1);
    let output = &resolved.process_resolution().outputs()[0];
    assert_eq!(
        output.commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(output.mass(), Mass::from_milligrams(20));
    assert_eq!(output.temperature(), INPUT_TEMPERATURE);
    assert_eq!(output.composition(), &mixed_ore_composition());
    assert_eq!(output.particle_size(), Some(crushed_particle_size()));
    assert_eq!(
        resolved.process_resolution().equipment_condition_after(),
        Some(condition(499_000))
    );

    let duration = resolved.process_resolution().duration();
    let token = match validate_start_process(
        &fixture.registries,
        &fixture.state,
        resolved.process_resolution(),
        fixture.source,
        fixture.destination,
    ) {
        Ok(token) => token,
        Err(error) => panic!("comminution start validation failed: {error}"),
    };
    if let Err(error) = token.commit(&mut fixture.state) {
        panic!("comminution start commit failed: {error}");
    }
    assert_eq!(
        validate_loaded_state(&fixture.registries, &fixture.state),
        Ok(())
    );
    assert_eq!(matter_total(&fixture.state), initial_matter);
    finish_job(&fixture.registries, &mut fixture.state, duration);

    let output = match fixture
        .state
        .inventory()
        .lots()
        .find(|lot| lot.stockpile() == fixture.destination)
    {
        Some(output) => output,
        None => panic!("completed comminution output disappeared"),
    };
    assert_eq!(
        output.commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(output.composition(), &mixed_ore_composition());
    assert_eq!(output.particle_size(), Some(crushed_particle_size()));
    assert_eq!(matter_total(&fixture.state), initial_matter);
    assert_eq!(
        fixture
            .state
            .equipment()
            .get_equipment(fixture.equipment)
            .map(|record| record.condition()),
        Some(condition(499_000))
    );
}

#[test]
fn weak_energy_delivery_extends_active_time_and_equipment_wear() {
    let fixture = make_fixture_with_registries(
        make_registries_with_energy(EnergyCarrier::Mechanical, Power::from_picowatts(100_000)),
        Mass::from_milligrams(20),
        Condition::PRISTINE,
        Energy::from_nanojoules(1_000_000),
    );
    let resolved = match resolve_mass(&fixture, &fixture.state, Mass::from_milligrams(20)) {
        Ok(resolved) => resolved,
        Err(error) => panic!("power-limited comminution resolution failed: {error}"),
    };

    assert_eq!(
        resolved.processing_rate(),
        MassFlow::from_milligrams_per_second(200)
    );
    assert_eq!(resolved.required_energy(), Energy::from_nanojoules(2_000));
    assert_eq!(resolved.available_power(), Power::from_picowatts(100_000));
    assert_eq!(resolved.condition_before(), Condition::PRISTINE);
    assert_eq!(resolved.throughput_duration(), TickSpan::new(1));
    assert_eq!(resolved.energy_duration(), TickSpan::new(6));
    assert_eq!(resolved.condition_after(), condition(994_000));
    assert_eq!(resolved.process_resolution().duration(), TickSpan::new(6));
    assert_eq!(
        resolved.process_resolution().equipment_condition_after(),
        Some(condition(994_000))
    );
}

#[test]
fn comminution_reports_wrong_energy_carrier_before_insufficient_energy() {
    let fixture = make_fixture_with_registries(
        make_registries_with_energy(EnergyCarrier::Electrical, Power::from_microwatts(100)),
        Mass::from_milligrams(20),
        Condition::PRISTINE,
        Energy::ZERO,
    );
    let before = fixture.state.clone();

    assert!(matches!(
        resolve_mass(&fixture, &fixture.state, Mass::from_milligrams(20)),
        Err(ComminutionResolutionError::WrongEnergyCarrier {
            required: EnergyCarrier::Mechanical,
            provided: EnergyCarrier::Electrical,
        })
    ));
    assert_eq!(fixture.state, before);
}

#[test]
fn comminution_rejects_wrong_form_and_oversized_batch_without_mutation() {
    let registries = make_registries();
    let mut state = AppState::new();
    let source = match add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(500)) {
        Ok(source) => source,
        Err(error) => panic!("comminution rejection source failed: {error}"),
    };
    let wrong_form_lot = match deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_INGOT),
        Mass::from_milligrams(10),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
    ) {
        Ok(lot) => lot,
        Err(error) => panic!("wrong-form comminution fixture failed: {error}"),
    };
    let oversized_lot = match deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        Mass::from_milligrams(101),
        INPUT_TEMPERATURE,
        mixed_ore_composition(),
    ) {
        Ok(lot) => lot,
        Err(error) => panic!("oversized comminution fixture failed: {error}"),
    };
    let equipment = match add_equipment(&registries, &mut state, CRUSHER, Condition::PRISTINE) {
        Ok(equipment) => equipment,
        Err(error) => panic!("comminution rejection equipment failed: {error}"),
    };
    let energy_store = match add_energy_store_with_initial_for_fixture(
        &registries,
        &mut state,
        ENERGY_STORE_DEFINITION,
        Energy::from_nanojoules(1_000_000),
    ) {
        Ok(energy_store) => energy_store,
        Err(error) => panic!("comminution rejection energy fixture failed: {error}"),
    };
    let before = state.clone();

    assert!(matches!(
        resolve_comminution_process(
            &registries,
            &state,
            ComminutionRequest::new(
                PROCESS,
                source,
                &[MaterialLotSelection::new(
                    wrong_form_lot,
                    Mass::from_milligrams(10)
                )],
                equipment,
                energy_store,
            ),
        ),
        Err(ComminutionResolutionError::Batch(
            ComminutionBatchError::InputFormMismatch {
                expected: FORM_ORE,
                found: FORM_INGOT,
            }
        ))
    ));
    assert!(matches!(
        resolve_comminution_process(
            &registries,
            &state,
            ComminutionRequest::new(
                PROCESS,
                source,
                &[MaterialLotSelection::new(
                    oversized_lot,
                    Mass::from_milligrams(101),
                )],
                equipment,
                energy_store,
            ),
        ),
        Err(ComminutionResolutionError::BatchMassExceeded { selected, maximum })
            if selected == Mass::from_milligrams(101)
                && maximum == Mass::from_milligrams(100)
    ));
    assert_eq!(state, before);
}

#[test]
fn comminution_job_round_trip_revalidates_exact_outputs_and_continues() {
    let mut fixture = make_fixture(Mass::from_milligrams(20), Condition::PRISTINE);
    let resolved = match resolve_mass(&fixture, &fixture.state, Mass::from_milligrams(20)) {
        Ok(resolved) => resolved,
        Err(error) => panic!("round-trip comminution resolution failed: {error}"),
    };
    let required_energy = resolved.required_energy();
    let duration = resolved.process_resolution().duration();
    let token = match validate_start_process(
        &fixture.registries,
        &fixture.state,
        resolved.process_resolution(),
        fixture.source,
        fixture.destination,
    ) {
        Ok(token) => token,
        Err(error) => panic!("round-trip comminution start validation failed: {error}"),
    };
    let job = match token.commit(&mut fixture.state) {
        Ok(job) => job,
        Err(error) => panic!("round-trip comminution start failed: {error}"),
    };
    assert_eq!(
        validate_loaded_state(&fixture.registries, &fixture.state),
        Ok(())
    );

    let encoded = match serde_json::to_vec(&SaveEnvelope::new(&fixture.registries, &fixture.state))
    {
        Ok(encoded) => encoded,
        Err(error) => panic!("comminution save serialization failed: {error}"),
    };
    let decoded: LoadedSaveEnvelope = match serde_json::from_slice(&encoded) {
        Ok(decoded) => decoded,
        Err(error) => panic!("comminution save decode failed: {error}"),
    };
    let mut loaded = match decoded.into_state(&fixture.registries) {
        Ok(loaded) => loaded,
        Err(error) => panic!("comminution save validation failed: {error}"),
    };
    assert_eq!(loaded, fixture.state);

    let mut tampered =
        match serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state)) {
            Ok(encoded) => encoded,
            Err(error) => panic!("comminution tamper serialization failed: {error}"),
        };
    tampered["state"]["systems"]["production"]["jobs"][job.value().to_string()]["output_streams"]
        [0]["outputs"][0]["commodity"] =
        serde_json::json!(CommodityKey::new(MATERIAL_COPPER, FORM_CONCENTRATE).value());
    let tampered: LoadedSaveEnvelope = match serde_json::from_value(tampered) {
        Ok(decoded) => decoded,
        Err(error) => panic!("comminution tampered save decode failed: {error}"),
    };
    assert_eq!(
        tampered.into_state(&fixture.registries),
        Err(LoadError::InvalidState(
            StateValidationError::ComminutionJob(ComminutionJobValidationError::OutputMismatch {
                job
            })
        ))
    );

    let mut tampered_particle_size =
        match serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state)) {
            Ok(encoded) => encoded,
            Err(error) => {
                panic!("comminution particle-size tamper serialization failed: {error}")
            }
        };
    tampered_particle_size["state"]["systems"]["production"]["jobs"][job.value().to_string()]["output_streams"]
        [0]["outputs"][0]["particle_size"]["classes"][0]["range"]["maximum_diameter"] =
        serde_json::json!(5_000_u64);
    let tampered_particle_size: LoadedSaveEnvelope =
        match serde_json::from_value(tampered_particle_size) {
            Ok(decoded) => decoded,
            Err(error) => panic!("comminution particle-size tamper failed decode: {error}"),
        };
    assert_eq!(
        tampered_particle_size.into_state(&fixture.registries),
        Err(LoadError::InvalidState(
            StateValidationError::ComminutionJob(ComminutionJobValidationError::OutputMismatch {
                job
            })
        ))
    );

    let mut tampered_energy =
        match serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state)) {
            Ok(encoded) => encoded,
            Err(error) => panic!("comminution energy tamper serialization failed: {error}"),
        };
    tampered_energy["state"]["systems"]["production"]["jobs"][job.value().to_string()]["resources"]
        ["consumed_energy"]["energy"] = serde_json::json!(1_u64);
    let tampered_energy: LoadedSaveEnvelope = match serde_json::from_value(tampered_energy) {
        Ok(decoded) => decoded,
        Err(error) => panic!("comminution energy tamper failed decode: {error}"),
    };
    assert_eq!(
        tampered_energy.into_state(&fixture.registries),
        Err(LoadError::InvalidState(
            StateValidationError::ComminutionJob(ComminutionJobValidationError::Powered {
                job,
                error: PoweredOreJobValidationError::EnergyMismatch {
                    traced: Energy::from_nanojoules(1),
                    required: required_energy,
                },
            })
        ))
    );

    finish_job(&fixture.registries, &mut fixture.state, duration);
    finish_job(&fixture.registries, &mut loaded, duration);
    assert_eq!(loaded, fixture.state);
}

struct ManualComminutionFixture {
    registries: Registries,
    state: AppState,
    source: StockpileId,
    destination: StockpileId,
    lot: MaterialLotId,
}

fn manual_comminution_fixture(mass: Mass) -> ManualComminutionFixture {
    let mut fixture = unadmitted_manual_comminution_fixture(mass);
    initialize_player_survival(&fixture.registries, &mut fixture.state)
        .unwrap_or_else(|error| panic!("manual comminution survival fixture failed: {error}"));
    fixture
}

fn unadmitted_manual_comminution_fixture(mass: Mass) -> ManualComminutionFixture {
    manual_comminution_fixture_at_temperature(mass, INPUT_TEMPERATURE)
}

fn manual_comminution_fixture_at_temperature(
    mass: Mass,
    temperature: Temperature,
) -> ManualComminutionFixture {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = add_solid_stockpile_for_test(&mut state, mass)
        .unwrap_or_else(|error| panic!("manual comminution source fixture failed: {error}"));
    let destination = add_solid_stockpile_for_test(&mut state, mass)
        .unwrap_or_else(|error| panic!("manual comminution destination fixture failed: {error}"));
    let lot = deposit_composed_lot_for_test(
        &registries,
        &mut state,
        source,
        CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
        mass,
        temperature,
        mixed_ore_composition(),
    )
    .unwrap_or_else(|error| panic!("manual comminution ore fixture failed: {error}"));
    ManualComminutionFixture {
        registries,
        state,
        source,
        destination,
        lot,
    }
}

fn admit_manual_comminution_fixture(
    fixture: &mut ManualComminutionFixture,
    equipment: &[EquipmentId],
) {
    let position = VoxelCoord::new(0, 0, 0);
    for stockpile in [fixture.source, fixture.destination] {
        validate_place_ground_stockpile(&fixture.state, stockpile, position)
            .unwrap_or_else(|error| {
                panic!("manual comminution admission placement failed: {error}")
            })
            .commit(&mut fixture.state)
            .unwrap_or_else(|error| {
                panic!("manual comminution admission placement commit failed: {error}")
            });
    }
    for &equipment in equipment {
        place_equipment_for_fixture(&mut fixture.state, equipment, position);
    }
    validate_admit_player(&fixture.registries, &fixture.state, position)
        .unwrap_or_else(|error| panic!("manual comminution player admission failed: {error}"))
        .commit(&mut fixture.state)
        .unwrap_or_else(|error| {
            panic!("manual comminution player admission commit failed: {error}")
        });
}

fn resolve_manual_comminution(
    fixture: &ManualComminutionFixture,
    mass: Mass,
) -> ResolvedManualComminution {
    resolve_manual_comminution_process(
        &fixture.registries,
        &fixture.state,
        ManualComminutionRequest::new(
            PROCESS_HAND_BREAK_ORE,
            fixture.source,
            &[MaterialLotSelection::new(fixture.lot, mass)],
        ),
    )
    .unwrap_or_else(|error| panic!("manual comminution resolution failed: {error}"))
}

#[test]
fn manual_comminution_enforces_hand_temperature_boundary() {
    let maximum = crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE;
    let hot = Temperature::from_millikelvin(maximum.millikelvin() + 1);
    let mass = Mass::from_milligrams(100_000);
    for temperature in [maximum, hot] {
        let mut fixture = manual_comminution_fixture_at_temperature(mass, temperature);
        let hammer = assemble_stone_cobbing_hammer(&mut fixture);
        admit_manual_comminution_fixture(&mut fixture, &[hammer]);
        let before = fixture.state.clone();
        let selection = [MaterialLotSelection::new(fixture.lot, mass)];
        let request =
            ManualComminutionRequest::new(PROCESS_HAND_BREAK_ORE, fixture.source, &selection);
        for request in [request, request.with_equipment(hammer)] {
            let result =
                resolve_manual_comminution_process(&fixture.registries, &fixture.state, request);
            if temperature == maximum {
                assert!(result.is_ok(), "{result:?}");
            } else {
                assert_eq!(
                    result.err(),
                    Some(ManualComminutionResolutionError::Physics(
                        ManualOrePhysicsError::InputTooHot {
                            commodity: CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
                            temperature,
                            maximum,
                        },
                    ))
                );
            }
        }
        assert_eq!(fixture.state, before);
        if temperature == maximum {
            let resolved = resolve_manual_comminution(&fixture, mass);
            let job = validate_start_manual_comminution(
                &fixture.registries,
                &fixture.state,
                &resolved,
                fixture.source,
                fixture.destination,
            )
            .unwrap()
            .commit(&mut fixture.state)
            .unwrap();
            assert_eq!(
                validate_loaded_state(&fixture.registries, &fixture.state),
                Ok(())
            );
            let mut saved =
                serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state))
                    .unwrap();
            let record =
                &mut saved["state"]["systems"]["production"]["jobs"][job.value().to_string()];
            record["resources"]["consumed_inputs"][0]["profile"]["temperature"] =
                serde_json::json!(hot.millikelvin());
            for stream in record["output_streams"].as_array_mut().unwrap() {
                for output in stream["outputs"].as_array_mut().unwrap() {
                    output["temperature"] = serde_json::json!(hot.millikelvin());
                }
            }
            let loaded: LoadedSaveEnvelope = serde_json::from_value(saved).unwrap();
            assert_eq!(
                loaded.into_state(&fixture.registries),
                Err(LoadError::InvalidState(
                    StateValidationError::ComminutionJob(ComminutionJobValidationError::Manual {
                        job,
                        error: ManualOreJobValidationError::Physics(
                            ManualOrePhysicsError::InputTooHot {
                                commodity: CommodityKey::new(MATERIAL_COPPER, FORM_ORE),
                                temperature: hot,
                                maximum,
                            }
                        ),
                    }),
                ))
            );
        }
    }
}

#[test]
fn manual_comminution_rejects_known_remote_source() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = manual_comminution_fixture(mass);
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&fixture.state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| panic!("remote comminution logistics setup failed: {error}"))
        .commit(&mut fixture.state)
        .unwrap_or_else(|error| panic!("remote comminution logistics commit failed: {error}"));
    let source_position = VoxelCoord::new(1, 0, 0);
    validate_place_ground_stockpile(&fixture.state, fixture.source, source_position)
        .unwrap_or_else(|error| panic!("remote comminution source placement failed: {error}"))
        .commit(&mut fixture.state)
        .unwrap_or_else(|error| {
            panic!("remote comminution source placement commit failed: {error}")
        });
    let resolved = resolve_manual_comminution(&fixture, mass);
    let before = fixture.state.clone();

    assert_eq!(
        validate_start_manual_comminution(
            &fixture.registries,
            &fixture.state,
            &resolved,
            fixture.source,
            fixture.destination,
        )
        .err(),
        Some(StartManualComminutionError::StockpileAccess(
            PlayerStockpileAccessError::RemoteKnownStockpile {
                stockpile: fixture.source,
                stockpile_position: source_position,
                player_position,
            }
        ))
    );
    assert_eq!(fixture.state, before);
}

#[test]
fn manual_comminution_rejects_unlocated_equipment_after_player_logistics_initialization() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = manual_comminution_fixture(mass);
    let equipment = assemble_stone_cobbing_hammer(&mut fixture);
    let player_position = VoxelCoord::new(0, 0, 0);
    validate_initialize_player_logistics(&fixture.state, player_position, Mass::from_milligrams(1))
        .unwrap_or_else(|error| {
            panic!("equipment-access comminution logistics setup failed: {error}")
        })
        .commit(&mut fixture.state)
        .unwrap_or_else(|error| {
            panic!("equipment-access comminution logistics commit failed: {error}")
        });
    for stockpile in [fixture.source, fixture.destination] {
        validate_place_ground_stockpile(&fixture.state, stockpile, player_position)
            .unwrap_or_else(|error| {
                panic!("equipment-access comminution placement failed: {error}")
            })
            .commit(&mut fixture.state)
            .unwrap_or_else(|error| {
                panic!("equipment-access comminution placement commit failed: {error}")
            });
    }
    let resolved = resolve_manual_comminution_process(
        &fixture.registries,
        &fixture.state,
        ManualComminutionRequest::new(
            PROCESS_HAND_BREAK_ORE,
            fixture.source,
            &[MaterialLotSelection::new(fixture.lot, mass)],
        )
        .with_equipment(equipment),
    )
    .unwrap_or_else(|error| panic!("equipment-access comminution resolution failed: {error}"));
    let before = fixture.state.clone();

    assert_eq!(
        validate_start_manual_comminution(
            &fixture.registries,
            &fixture.state,
            &resolved,
            fixture.source,
            fixture.destination,
        )
        .err(),
        Some(StartManualComminutionError::EquipmentAccess(
            PlayerEquipmentAccessError::UnlocatedEquipment { equipment }
        ))
    );
    assert_eq!(fixture.state, before);
}

#[test]
fn manual_comminution_token_rejects_location_added_after_validation() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = manual_comminution_fixture(mass);
    let resolved = resolve_manual_comminution(&fixture, mass);
    let validated = validate_start_manual_comminution(
        &fixture.registries,
        &fixture.state,
        &resolved,
        fixture.source,
        fixture.destination,
    )
    .unwrap_or_else(|error| panic!("stale-location comminution validation failed: {error}"));
    validate_place_ground_stockpile(&fixture.state, fixture.source, VoxelCoord::new(5, 0, 0))
        .unwrap_or_else(|error| panic!("stale-location comminution placement failed: {error}"))
        .commit(&mut fixture.state)
        .unwrap_or_else(|error| {
            panic!("stale-location comminution placement commit failed: {error}")
        });
    let before = fixture.state.clone();

    assert_eq!(
        validated.commit(&mut fixture.state),
        Err(ManualComminutionCommitError::StaleLogisticsRevision {
            expected: 0,
            actual: 1,
        })
    );
    assert_eq!(fixture.state, before);
}

#[test]
fn manual_comminution_start_rejects_resolution_from_different_registry_without_panicking() {
    let mass = Mass::from_milligrams(100_000);
    let fixture = manual_comminution_fixture(mass);
    let resolved = resolve_manual_comminution(&fixture, mass);
    let unrelated = crate::content::make_test_registries_with_standard_sensible_heating(
        ProcessId::new(970_099),
    );

    assert_eq!(
        validate_start_manual_comminution(
            &unrelated,
            &fixture.state,
            &resolved,
            fixture.source,
            fixture.destination,
        )
        .err(),
        Some(StartManualComminutionError::Process(
            StartProcessError::UnknownProcess {
                process: PROCESS_HAND_BREAK_ORE,
            }
        ))
    );
}

#[test]
fn hand_breaking_is_conserved_survival_costed_and_resource_free() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = manual_comminution_fixture(mass);
    let resolved = resolve_manual_comminution(&fixture, mass);
    let definition = fixture
        .registries
        .ore_processing()
        .get_manual_comminution(PROCESS_HAND_BREAK_ORE)
        .unwrap_or_else(|| panic!("manual comminution definition disappeared"));
    assert_eq!(definition.max_batch_mass(), mass);
    assert_eq!(
        definition.processing_rate(),
        MassFlow::from_milligrams_per_second(250)
    );
    assert_eq!(resolved.duration(), TickSpan::new(112));
    let outputs = resolved.process_resolution().outputs();
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        outputs[0].commodity(),
        CommodityKey::new(MATERIAL_COPPER, FORM_CRUSHED)
    );
    assert_eq!(outputs[0].mass(), mass);
    assert_eq!(outputs[0].composition(), &mixed_ore_composition());
    assert_eq!(
        outputs[0].particle_size(),
        Some(definition.output_particle_size())
    );
    assert_eq!(
        validate_start_process(
            &fixture.registries,
            &fixture.state,
            resolved.process_resolution(),
            fixture.source,
            fixture.destination,
        )
        .err(),
        Some(StartProcessError::ManualProcessRequiresPlayerWork {
            process: PROCESS_HAND_BREAK_ORE,
        })
    );
    let matter_before = calculate_matter_accounting(&fixture.state)
        .unwrap_or_else(|error| panic!("manual comminution initial matter audit failed: {error}"))
        .total();
    let survival_before = assess_survival(&fixture.registries, &fixture.state)
        .unwrap_or_else(|| panic!("manual comminution survival state disappeared"));
    let duration = resolved.duration();
    let job = validate_start_manual_comminution(
        &fixture.registries,
        &fixture.state,
        &resolved,
        fixture.source,
        fixture.destination,
    )
    .unwrap_or_else(|error| panic!("manual comminution start failed: {error}"))
    .commit(&mut fixture.state)
    .unwrap_or_else(|error| panic!("manual comminution commit failed: {error}"));
    assert_eq!(
        fixture.state.player_work().active(),
        Some(PlayerWork::ManualProduction { job })
    );
    let job_record = fixture
        .state
        .production()
        .get_job(job)
        .unwrap_or_else(|| panic!("manual comminution job disappeared after start"));
    assert_eq!(job_record.consumed_energy(), None);
    assert_eq!(job_record.released_energy(), None);
    assert_eq!(job_record.equipment_provider(), None);
    for _ in 0..duration.value() {
        let _ = advance_tick(&fixture.registries, &mut fixture.state)
            .unwrap_or_else(|error| panic!("manual comminution tick failed: {error}"));
    }
    assert_eq!(fixture.state.player_work().active(), None);
    assert_eq!(
        fixture
            .state
            .inventory()
            .get_stockpile(fixture.destination)
            .map(|stockpile| stockpile.stored_mass()),
        Some(mass)
    );
    assert_eq!(
        calculate_matter_accounting(&fixture.state)
            .unwrap_or_else(|error| panic!("manual comminution final matter audit failed: {error}"))
            .total(),
        matter_before
    );
    let survival_after = assess_survival(&fixture.registries, &fixture.state)
        .unwrap_or_else(|| panic!("manual comminution final survival state disappeared"));
    assert!(survival_after.metabolic_energy() < survival_before.metabolic_energy());
    assert!(survival_after.hydration() < survival_before.hydration());
    validate_loaded_state(&fixture.registries, &fixture.state)
        .unwrap_or_else(|error| panic!("manual comminution final state audit failed: {error}"));
}

#[test]
fn hand_breaking_enforces_its_attention_bounded_batch() {
    let mass = Mass::from_milligrams(100_001);
    let fixture = manual_comminution_fixture(mass);
    assert_eq!(
        resolve_manual_comminution_process(
            &fixture.registries,
            &fixture.state,
            ManualComminutionRequest::new(
                PROCESS_HAND_BREAK_ORE,
                fixture.source,
                &[MaterialLotSelection::new(fixture.lot, mass)],
            ),
        )
        .err(),
        Some(ManualComminutionResolutionError::Physics(
            ManualOrePhysicsError::BatchMassExceeded {
                selected: mass,
                maximum: Mass::from_milligrams(100_000),
            }
        ))
    );
}

#[test]
fn in_progress_hand_breaking_round_trip_replays_exact_manual_physics() {
    let mass = Mass::from_milligrams(100_000);
    let mut fixture = unadmitted_manual_comminution_fixture(mass);
    admit_manual_comminution_fixture(&mut fixture, &[]);
    let resolved = resolve_manual_comminution(&fixture, mass);
    let duration = resolved.duration();
    let job = validate_start_manual_comminution(
        &fixture.registries,
        &fixture.state,
        &resolved,
        fixture.source,
        fixture.destination,
    )
    .unwrap_or_else(|error| panic!("manual comminution round-trip start failed: {error}"))
    .commit(&mut fixture.state)
    .unwrap_or_else(|error| panic!("manual comminution round-trip commit failed: {error}"));
    for _ in 0..10 {
        let _ = advance_tick(&fixture.registries, &mut fixture.state)
            .unwrap_or_else(|error| panic!("manual comminution pre-save tick failed: {error}"));
    }
    validate_persistable_state(&fixture.registries, &fixture.state)
        .unwrap_or_else(|error| panic!("manual comminution save baseline must persist: {error}"));
    let encoded = serde_json::to_vec(&SaveEnvelope::new(&fixture.registries, &fixture.state))
        .unwrap_or_else(|error| panic!("manual comminution save serialization failed: {error}"));
    let decoded: LoadedSaveEnvelope = serde_json::from_slice(&encoded)
        .unwrap_or_else(|error| panic!("manual comminution save decode failed: {error}"));
    let mut loaded = decoded
        .into_state(&fixture.registries)
        .unwrap_or_else(|error| panic!("manual comminution save validation failed: {error}"));
    assert_eq!(loaded, fixture.state);

    let mut tampered = serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state))
        .unwrap_or_else(|error| panic!("manual comminution tamper serialization failed: {error}"));
    tampered["state"]["systems"]["production"]["jobs"][job.value().to_string()]["schedule"]["active_duration"] =
        serde_json::json!(duration.value() + 1);
    let tampered: LoadedSaveEnvelope = serde_json::from_value(tampered)
        .unwrap_or_else(|error| panic!("manual comminution tamper decode failed: {error}"));
    assert_eq!(
        tampered.into_state(&fixture.registries),
        Err(LoadError::InvalidState(
            StateValidationError::ComminutionJob(ComminutionJobValidationError::Manual {
                job,
                error: ManualOreJobValidationError::DurationMismatch {
                    stored: TickSpan::new(duration.value() + 1),
                    required: duration,
                },
            })
        ))
    );

    let remaining = duration
        .value()
        .checked_sub(10)
        .unwrap_or_else(|| unreachable!("manual comminution duration exceeds pre-save work"));
    for _ in 0..remaining {
        let _ = advance_tick(&fixture.registries, &mut fixture.state).unwrap_or_else(|error| {
            panic!("manual comminution uninterrupted tick failed: {error}")
        });
        let _ = advance_tick(&fixture.registries, &mut loaded)
            .unwrap_or_else(|error| panic!("manual comminution resumed tick failed: {error}"));
    }
    assert_eq!(loaded, fixture.state);
    assert!(loaded.production().get_job(job).is_none());
}

#[cfg(feature = "test-soak")]
#[path = "comminution_execution_tests/soak.rs"]
mod soak;
