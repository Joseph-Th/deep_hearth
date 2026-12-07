//! A sealed oxide charge conserves both molten product and finite captured exhaust.
use super::*;
use crate::content::{
    ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER, EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO,
    EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE, MANUAL_POWER_TREADLE_DYNAMO,
    PROCESS_REDUCE_CASSITERITE, STORAGE_REFRACTORY_COPPER_VESSEL,
    STORAGE_REFRACTORY_EXHAUST_RECEIVER,
};
use crate::energy::validate_assemble_energy_store;
use crate::equipment::validate_assemble_equipment;
use crate::inventory::{
    project_material_stacks, validate_place_player_storage_from,
    validate_start_storage_enclosure_dismantling,
};
use crate::labor::{ManualPowerRequest, validate_start_manual_power};
use crate::logistics::{validate_place_ground_stockpile, validate_transfer_local_stack};
use crate::ore_processing::{
    ChemicalReactionKind, PlayerReactionRequest, chemical_reaction_energy,
    validate_start_player_reaction,
};
use crate::player::validate_admit_player;

#[test]
fn sealed_tin_reduction_conserves_gas_and_metal_across_save() {
    let reg = build_registries();
    let mut state = AppState::new();
    let charge = ChemicalReactionKind::TinReduction.charge();
    let equation = crate::content::reactions::REACTIONS[2];
    assert!(equation.is_balanced());
    assert_eq!(
        equation.mass_milligrams(true),
        2 * (charge.ore_mass.milligrams() + charge.reductant_mass.milligrams())
    );
    assert_eq!(
        equation.mass_milligrams(false),
        2 * (charge.primary_mass.milligrams() + charge.residue_mass.milligrams())
    );
    let position = VoxelCoord::new(0, 0, 0);
    let parts =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(100_000_000)).unwrap();
    let feed = add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(1_000_000)).unwrap();
    for pile in [parts, feed] {
        validate_place_ground_stockpile(&state, pile, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&reg, &state, position)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let temperature = Temperature::from_millikelvin(293_150);
    for profile in [
        reg.equipment()
            .get_equipment(EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        reg.equipment()
            .get_equipment(EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        reg.energy()
            .get_store(ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        reg.storage()
            .get(STORAGE_REFRACTORY_COPPER_VESSEL)
            .unwrap()
            .assembly_profile(),
        reg.storage()
            .get(STORAGE_REFRACTORY_EXHAUST_RECEIVER)
            .unwrap()
            .assembly_profile(),
    ] {
        for input in profile.inputs() {
            deposit_lot_for_test(
                &reg,
                &mut state,
                parts,
                input.commodity(),
                input.mass(),
                temperature,
            )
            .unwrap();
        }
    }
    for (commodity, mass) in [
        (charge.ore, charge.ore_mass),
        (charge.reductant, charge.reductant_mass),
    ] {
        let spec = MaterialLotSpec::with_composition_and_particle_size(
            commodity,
            mass,
            temperature,
            MaterialComposition::pure(commodity.material()),
            ParticleSizeRange::new(
                Length::from_micrometers(500),
                Length::from_micrometers(2_000),
            )
            .unwrap(),
        )
        .unwrap();
        deposit_lot_spec_for_test(&reg, &mut state, feed, spec).unwrap();
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let furnace = validate_assemble_equipment(
        &reg,
        &state,
        EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE,
        parts,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let dynamo =
        validate_assemble_equipment(&reg, &state, EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO, parts)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let store = validate_assemble_energy_store(
        &reg,
        &state,
        ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
        parts,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let metal =
        validate_place_player_storage_from(&reg, &state, STORAGE_REFRACTORY_COPPER_VESSEL, parts)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    let exhaust = validate_place_player_storage_from(
        &reg,
        &state,
        STORAGE_REFRACTORY_EXHAUST_RECEIVER,
        parts,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let energy = chemical_reaction_energy(&reg, PROCESS_REDUCE_CASSITERITE).unwrap();
    assert_eq!(energy, Energy::from_nanojoules(235_885_500_000_000));
    let charging = validate_start_manual_power(
        &reg,
        &state,
        ManualPowerRequest::new(MANUAL_POWER_TREADLE_DYNAMO, dynamo, store, energy),
    )
    .unwrap();
    let duration = charging.work().completes_at().value() - state.tick().value();
    charging.commit(&mut state).unwrap();
    for _ in 0..duration {
        let _ = advance_tick(&reg, &mut state).unwrap();
    }
    let stacks = project_material_stacks(&reg, &state, feed).unwrap();
    let ore = stacks.iter().find(|s| s.commodity() == charge.ore).unwrap();
    let reductant = stacks
        .iter()
        .find(|s| s.commodity() == charge.reductant)
        .unwrap();
    let request = PlayerReactionRequest {
        process: PROCESS_REDUCE_CASSITERITE,
        ore,
        reductant,
        equipment: furnace,
        energy_store: store,
        primary_destination: metal,
        residue_destination: exhaust,
    };
    let before = state.clone();
    assert!(
        validate_start_player_reaction(
            &reg,
            &state,
            PlayerReactionRequest {
                residue_destination: parts,
                ..request
            }
        )
        .is_err()
    );
    let (preview, start) = validate_start_player_reaction(&reg, &state, request).unwrap();
    assert_eq!(state, before);
    start.commit(&mut state).unwrap();
    let save = serde_json::to_vec(&SaveEnvelope::new(&reg, &state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&reg)
        .unwrap();
    for _ in 0..preview.duration.value() {
        let _ = advance_tick(&reg, &mut state).unwrap();
        let _ = advance_tick(&reg, &mut resumed).unwrap();
    }
    assert_eq!(state, resumed);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(metal)
            .unwrap()
            .get_mass(charge.primary),
        charge.primary_mass
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(exhaust)
            .unwrap()
            .get_mass(charge.residue),
        charge.residue_mass
    );
    let gas = project_material_stacks(&reg, &state, exhaust).unwrap();
    assert!(
        validate_transfer_local_stack(&reg, &state, &gas[0], parts, charge.residue_mass).is_err()
    );
    assert!(validate_start_storage_enclosure_dismantling(&reg, &state, exhaust, parts).is_err());
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(validate_loaded_state(&reg, &state), Ok(()));
}
