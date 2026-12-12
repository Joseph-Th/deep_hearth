//! Controlled component-custody regression of the ordinary lead foundry.
use super::*;
use crate::content::{
    ENERGY_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
    EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO, EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
    MANUAL_POWER_TREADLE_DYNAMO,
};
use crate::energy::{validate_assemble_energy_store, validate_upgrade_energy_store};
use crate::equipment::validate_assemble_equipment;
use crate::inventory::project_material_stacks;
use crate::labor::{ManualPowerRequest, validate_start_manual_power};
use crate::logistics::{project_player_inventory, validate_place_ground_stockpile};
use crate::ore_processing::{
    PlayerReactionRequest, chemical_reaction_energy, player_reaction_catalog,
    validate_start_player_reaction,
};
use crate::player::validate_admit_player;

#[test]
fn assembled_double_rack_powers_player_lead_precipitation() {
    let mut f = charge_fixture();
    let position = VoxelCoord::new(0, 0, 0);
    let parts =
        add_solid_stockpile_for_test(&mut f.state, Mass::from_milligrams(40_000_000)).unwrap();
    for pile in [parts, f.source, f.lead_destination, f.matte_destination] {
        validate_place_ground_stockpile(&f.state, pile, position)
            .unwrap()
            .commit(&mut f.state)
            .unwrap();
    }
    validate_admit_player(&f.registries, &f.state, position)
        .unwrap()
        .commit(&mut f.state)
        .unwrap();
    let rack = f
        .registries
        .energy()
        .get_store(ENERGY_COPPER_RACK_ELECTRICAL_BUFFER)
        .unwrap();
    let double = f
        .registries
        .energy()
        .get_store(ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER)
        .unwrap();
    let energy =
        chemical_reaction_energy(&f.registries, PROCESS_PRECIPITATE_LEAD_FROM_GALENA).unwrap();
    assert_eq!(energy, Energy::from_nanojoules(106_237_800_000_000));
    assert!(rack.capacity() < energy && double.capacity() >= energy);
    assert_eq!(rack.max_output_power(), double.max_output_power());
    for profile in [
        rack.assembly_profile().unwrap(),
        double.upgrade_profile().unwrap().additions(),
        f.registries
            .equipment()
            .get_equipment(EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        f.registries
            .equipment()
            .get_equipment(EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO)
            .unwrap()
            .assembly_profile()
            .unwrap(),
    ] {
        for input in profile.inputs() {
            deposit_lot_for_test(
                &f.registries,
                &mut f.state,
                parts,
                input.commodity(),
                input.mass(),
                Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
    }
    let matter = calculate_matter_accounting(&f.state).unwrap().total();
    let furnace = validate_assemble_equipment(
        &f.registries,
        &f.state,
        EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
        parts,
    )
    .unwrap()
    .commit(&mut f.state)
    .unwrap();
    let dynamo = validate_assemble_equipment(
        &f.registries,
        &f.state,
        EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO,
        parts,
    )
    .unwrap()
    .commit(&mut f.state)
    .unwrap();
    let store = validate_assemble_energy_store(
        &f.registries,
        &f.state,
        ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
        parts,
    )
    .unwrap()
    .commit(&mut f.state)
    .unwrap();
    assert!(
        validate_start_manual_power(
            &f.registries,
            &f.state,
            ManualPowerRequest::new(MANUAL_POWER_TREADLE_DYNAMO, dynamo, store, energy)
        )
        .is_err()
    );
    validate_upgrade_energy_store(
        &f.registries,
        &f.state,
        store,
        ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
        parts,
    )
    .unwrap()
    .commit(&mut f.state)
    .unwrap();
    assert_eq!(
        f.state
            .inventory()
            .get_stockpile(parts)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    let before_charge = f.state.clone();
    let inventory = project_player_inventory(&f.registries, &f.state).unwrap();
    let catalog = player_reaction_catalog(
        &f.registries,
        &f.state,
        &inventory,
        PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
    );
    assert!(catalog.missing.is_empty());
    let choices = catalog.choices;
    let local_route = |choice: &crate::ore_processing::PlayerReactionChoice<'_>| {
        choice.request.equipment == furnace
            && choice.request.energy_store == store
            && choice.request.primary_destination == f.lead_destination
            && choice.request.residue_destination == f.matte_destination
    };
    assert!(
        choices
            .iter()
            .any(|choice| local_route(choice) && choice.admission.is_err())
    );
    assert_eq!(f.state, before_charge);
    let charging = validate_start_manual_power(
        &f.registries,
        &f.state,
        ManualPowerRequest::new(MANUAL_POWER_TREADLE_DYNAMO, dynamo, store, energy),
    )
    .unwrap();
    let duration = charging.work().completes_at().value() - f.state.tick().value();
    charging.commit(&mut f.state).unwrap();
    for _ in 0..duration {
        let _ = advance_tick(&f.registries, &mut f.state).unwrap();
    }
    assert_eq!(f.state.energy().get_store(store).unwrap().stored(), energy);
    let stacks = project_material_stacks(&f.registries, &f.state, f.source).unwrap();
    let galena = stacks
        .iter()
        .find(|s| s.commodity().material() == MATERIAL_GALENA)
        .unwrap();
    let iron = stacks
        .iter()
        .find(|s| s.commodity().material() == MATERIAL_IRON)
        .unwrap();
    let request = PlayerReactionRequest {
        process: PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
        ore: galena,
        reductant: iron,
        equipment: furnace,
        energy_store: store,
        primary_destination: f.lead_destination,
        residue_destination: f.matte_destination,
    };
    let before = f.state.clone();
    let inventory = project_player_inventory(&f.registries, &f.state).unwrap();
    let catalog = player_reaction_catalog(
        &f.registries,
        &f.state,
        &inventory,
        PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
    );
    assert!(catalog.missing.is_empty());
    let choices = catalog.choices;
    let ready = choices
        .iter()
        .find(|choice| local_route(choice))
        .expect("local route");
    let projected = ready.admission.as_ref().unwrap();
    assert_eq!(projected.required_energy, energy);
    assert_eq!(ready.request.ore, request.ore);
    assert_eq!(ready.request.reductant, request.reductant);
    assert_eq!(f.state, before);
    assert!(
        validate_start_player_reaction(
            &f.registries,
            &f.state,
            PlayerReactionRequest {
                primary_destination: f.matte_destination,
                ..request
            }
        )
        .is_err()
    );
    assert!(
        validate_start_player_reaction(
            &f.registries,
            &f.state,
            PlayerReactionRequest {
                ore: iron,
                ..request
            }
        )
        .is_err()
    );
    assert_eq!(before, f.state);
    let (preview, start) =
        validate_start_player_reaction(&f.registries, &f.state, request).unwrap();
    assert_eq!(preview.required_energy, energy);
    assert_eq!(before, f.state);
    start.commit(&mut f.state).unwrap();
    let save = serde_json::to_vec(&SaveEnvelope::new(&f.registries, &f.state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&f.registries)
        .unwrap();
    for _ in 0..preview.duration.value() {
        let _ = advance_tick(&f.registries, &mut f.state).unwrap();
        let _ = advance_tick(&f.registries, &mut resumed).unwrap();
    }
    assert_eq!(f.state, resumed);
    assert_eq!(
        f.state
            .inventory()
            .get_stockpile(f.lead_destination)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_LEAD, FORM_MOLTEN))
            .milligrams(),
        LEAD_MG
    );
    assert_eq!(
        f.state
            .inventory()
            .get_stockpile(f.matte_destination)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_IRON_SULFIDE, FORM_MATTE))
            .milligrams(),
        MATTE_MG
    );
    assert_eq!(
        calculate_matter_accounting(&f.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&f.registries, &f.state), Ok(()));
}
