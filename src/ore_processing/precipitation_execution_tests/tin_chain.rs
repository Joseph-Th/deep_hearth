//! Material-backed sealed oxide reactions and their downstream solid-metal use.
#[path = "reaction_orders.rs"]
mod reaction_orders;
use super::*;
use crate::content::{
    ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER, ENERGY_STONE_CERAMIC_COOLING_BED,
    EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO, EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD,
    EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE, EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE,
    MANUAL_POWER_TREADLE_DYNAMO, PROCESS_COOL_IRON_BLOOM, PROCESS_REDUCE_CASSITERITE,
    PROCESS_REDUCE_HEMATITE, STORAGE_REFRACTORY_COPPER_VESSEL, STORAGE_REFRACTORY_EXHAUST_RECEIVER,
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
use crate::thermal::validate_start_player_thermal_batch_from_stack;

struct Workshop {
    reg: Registries,
    state: AppState,
    parts: StockpileId,
    feed: StockpileId,
    liquid: StockpileId,
    exhaust: StockpileId,
    furnace: EquipmentId,
    lead_furnace: EquipmentId,
    cooling_mold: EquipmentId,
    dynamo: EquipmentId,
    store: EnergyStoreId,
    cooling_bed: EnergyStoreId,
}

fn deposit_feed(
    reg: &Registries,
    state: &mut AppState,
    feed: StockpileId,
    commodity: CommodityKey,
    mass: Mass,
) {
    let spec = MaterialLotSpec::with_composition_and_particle_size(
        commodity,
        mass,
        Temperature::from_millikelvin(293_150),
        MaterialComposition::pure(commodity.material()),
        ParticleSizeRange::new(
            Length::from_micrometers(500),
            Length::from_micrometers(2_000),
        )
        .unwrap(),
    )
    .unwrap();
    deposit_lot_spec_for_test(reg, state, feed, spec).unwrap();
}

fn workshop(kind: ChemicalReactionKind) -> Workshop {
    workshop_with_charges(kind, 1)
}

fn workshop_with_charges(kind: ChemicalReactionKind, units: u64) -> Workshop {
    let reg = build_registries();
    let mut state = AppState::new();
    let charge = kind.charge();
    let position = VoxelCoord::new(0, 0, 0);
    let parts =
        add_solid_stockpile_for_test(&mut state, Mass::from_milligrams(150_000_000)).unwrap();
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
    let stations = [
        EQUIPMENT_SEALED_OXIDE_REDUCTION_FURNACE,
        EQUIPMENT_DOUBLE_WOUND_TREADLE_DYNAMO,
        EQUIPMENT_FOUR_POT_ARC_CRUCIBLE_FURNACE,
        EQUIPMENT_FOUR_CAVITY_STONE_INGOT_MOLD,
    ];
    let stores = [
        ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
        ENERGY_STONE_CERAMIC_COOLING_BED,
    ];
    let enclosures = [
        STORAGE_REFRACTORY_COPPER_VESSEL,
        STORAGE_REFRACTORY_EXHAUST_RECEIVER,
    ];
    let profiles = stations
        .iter()
        .map(|id| {
            reg.equipment()
                .get_equipment(*id)
                .unwrap()
                .assembly_profile()
                .unwrap()
        })
        .chain(stores.iter().map(|id| {
            reg.energy()
                .get_store(*id)
                .unwrap()
                .assembly_profile()
                .unwrap()
        }))
        .chain(
            enclosures
                .iter()
                .map(|id| reg.storage().get(*id).unwrap().assembly_profile()),
        );
    for profile in profiles {
        for input in profile.inputs() {
            deposit_lot_for_test(
                &reg,
                &mut state,
                parts,
                input.commodity(),
                input.mass(),
                Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
    }
    let ore_mass = Mass::from_milligrams(charge.ore_mass.milligrams().checked_mul(units).unwrap());
    let reductant_mass = Mass::from_milligrams(
        charge
            .reductant_mass
            .milligrams()
            .checked_mul(units)
            .unwrap(),
    );
    deposit_feed(&reg, &mut state, feed, charge.ore, ore_mass);
    // Supply raw refractory offcuts, not a ready chemical reductant.
    // Both oxide chains must obtain the exact particulate charge through
    // ordinary hand processing before assembly and reduction.
    let chips = CommodityKey::new(charge.reductant.material(), crate::content::FORM_CHIP);
    deposit_lot_for_test(
        &reg,
        &mut state,
        feed,
        chips,
        reductant_mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let stack = project_material_stacks(&reg, &state, feed)
        .unwrap()
        .into_iter()
        .find(|stack| stack.commodity() == chips)
        .unwrap();
    let resolved = crate::ore_processing::resolve_manual_comminution_from_stack(
        &reg,
        &state,
        crate::content::PROCESS_HAND_CRUSH_MINERAL_CHIPS,
        &stack,
        reductant_mass,
        None,
    )
    .unwrap();
    let before = calculate_matter_accounting(&state).unwrap().total();
    let duration = resolved.duration();
    crate::ore_processing::validate_start_manual_comminution(&reg, &state, &resolved, feed, feed)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..duration.value() {
        let _ = advance_tick(&reg, &mut state).unwrap();
    }
    let stockpile = state.inventory().get_stockpile(feed).unwrap();
    assert_eq!(stockpile.get_mass(chips), Mass::ZERO);
    assert_eq!(stockpile.get_mass(charge.reductant), reductant_mass);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    if kind == ChemicalReactionKind::HematiteReduction {
        let lead_charge = ChemicalReactionKind::LeadPrecipitation.charge();
        deposit_feed(
            &reg,
            &mut state,
            parts,
            lead_charge.ore,
            lead_charge.ore_mass,
        );
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let [furnace, dynamo, lead_furnace, cooling_mold] = stations.map(|id| {
        validate_assemble_equipment(&reg, &state, id, parts)
            .unwrap()
            .commit(&mut state)
            .unwrap()
    });
    let [store, cooling_bed] = stores.map(|id| {
        validate_assemble_energy_store(&reg, &state, id, parts)
            .unwrap()
            .commit(&mut state)
            .unwrap()
    });
    let [liquid, exhaust] = enclosures.map(|id| {
        validate_place_player_storage_from(&reg, &state, id, parts)
            .unwrap()
            .commit(&mut state)
            .unwrap()
    });
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    Workshop {
        reg,
        state,
        parts,
        feed,
        liquid,
        exhaust,
        furnace,
        lead_furnace,
        cooling_mold,
        dynamo,
        store,
        cooling_bed,
    }
}

fn charge_electricity(w: &mut Workshop, energy: Energy) {
    let charging = validate_start_manual_power(
        &w.reg,
        &w.state,
        ManualPowerRequest::new(MANUAL_POWER_TREADLE_DYNAMO, w.dynamo, w.store, energy),
    )
    .unwrap();
    let duration = charging.work().completes_at().value() - w.state.tick().value();
    charging.commit(&mut w.state).unwrap();
    for _ in 0..duration {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
}

fn run_oxide_charge(
    w: &mut Workshop,
    kind: ChemicalReactionKind,
    process: ProcessId,
    product: StockpileId,
    wrong_product: StockpileId,
) {
    let charge = kind.charge();
    let energy = chemical_reaction_energy(&w.reg, process).unwrap();
    charge_electricity(w, energy);
    let stacks = project_material_stacks(&w.reg, &w.state, w.feed).unwrap();
    let ore = stacks.iter().find(|s| s.commodity() == charge.ore).unwrap();
    let reductant = stacks
        .iter()
        .find(|s| s.commodity() == charge.reductant)
        .unwrap();
    let request = PlayerReactionRequest {
        process,
        ore,
        reductant,
        equipment: w.furnace,
        energy_store: w.store,
        primary_destination: product,
        residue_destination: w.exhaust,
    };
    let before = w.state.clone();
    let inventory = crate::logistics::project_player_inventory(&w.reg, &w.state).unwrap();
    let catalog =
        crate::ore_processing::player_reaction_catalog(&w.reg, &w.state, &inventory, process);
    assert!(catalog.missing.is_empty());
    let choices = catalog.choices;
    let ready = choices
        .iter()
        .find(|choice| {
            choice.request.equipment == w.furnace
                && choice.request.energy_store == w.store
                && choice.request.primary_destination == product
                && choice.request.residue_destination == w.exhaust
                && choice.request.ore == ore
                && choice.request.reductant == reductant
        })
        .expect("projected oxide reduction route");
    assert_eq!(ready.admission.as_ref().unwrap().required_energy, energy);
    assert!(
        !choices
            .iter()
            .any(|choice| choice.request.residue_destination == w.parts)
    );
    assert_eq!(w.state, before);
    for invalid in [
        PlayerReactionRequest {
            residue_destination: w.parts,
            ..request
        },
        PlayerReactionRequest {
            primary_destination: wrong_product,
            ..request
        },
    ] {
        assert!(validate_start_player_reaction(&w.reg, &w.state, invalid).is_err());
    }
    let (preview, start) = validate_start_player_reaction(&w.reg, &w.state, request).unwrap();
    assert_eq!(w.state, before);
    assert_eq!(preview.required_energy, energy);
    start.commit(&mut w.state).unwrap();
    let save = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    for _ in 0..preview.duration.value() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
        let _ = advance_tick(&w.reg, &mut resumed).unwrap();
    }
    assert_eq!(w.state, resumed);
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(product)
            .unwrap()
            .get_mass(charge.primary),
        charge.primary_mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .get_mass(charge.residue),
        charge.residue_mass
    );
    let gas = project_material_stacks(&w.reg, &w.state, w.exhaust).unwrap();
    assert!(
        validate_transfer_local_stack(&w.reg, &w.state, &gas[0], w.parts, charge.residue_mass)
            .is_err()
    );
    assert!(
        validate_start_storage_enclosure_dismantling(&w.reg, &w.state, w.exhaust, w.parts).is_err()
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

#[test]
fn repeated_hematite_charges_retain_exact_cohorts_and_stop_at_finite_exhaust_capacity() {
    let kind = ChemicalReactionKind::HematiteReduction;
    let charge = kind.charge();
    let process = PROCESS_REDUCE_HEMATITE;
    let mut w = workshop_with_charges(kind, 3);
    let bank_definition = crate::content::STORAGE_COOLED_EXHAUST_BANK;
    let profile = w
        .reg
        .storage()
        .get(bank_definition)
        .unwrap()
        .assembly_profile();
    for input in profile.inputs() {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let bank = validate_place_player_storage_from(&w.reg, &w.state, bank_definition, w.parts)
        .unwrap()
        .commit(&mut w.state)
        .unwrap();
    let energy = chemical_reaction_energy(&w.reg, process).unwrap();
    let total = calculate_matter_accounting(&w.state).unwrap().total();
    charge_electricity(&mut w, energy);
    let stacks = project_material_stacks(&w.reg, &w.state, w.feed).unwrap();
    let mut ore = stacks
        .iter()
        .find(|s| s.commodity() == charge.ore)
        .unwrap()
        .clone();
    let mut reductant = stacks
        .iter()
        .find(|s| s.commodity() == charge.reductant)
        .unwrap()
        .clone();
    for i in 1..=2 {
        let request = PlayerReactionRequest {
            process,
            ore: &ore,
            reductant: &reductant,
            equipment: w.furnace,
            energy_store: w.store,
            primary_destination: w.parts,
            residue_destination: w.exhaust,
        };
        let (preview, start) = validate_start_player_reaction(&w.reg, &w.state, request).unwrap();
        assert_eq!(preview.required_energy, energy);
        let job = start.commit(&mut w.state).unwrap();
        finish_banked_job_with_replay(&mut w, job);
        assert_eq!(
            w.state.energy().get_store(w.store).unwrap().stored(),
            Energy::ZERO
        );
        let remaining = request
            .remaining_after_charge(&w.reg, &w.state)
            .unwrap()
            .unwrap();
        assert_eq!(
            remaining.0.mass().milligrams(),
            (3 - i) * charge.ore_mass.milligrams()
        );
        assert_eq!(
            remaining.1.mass().milligrams(),
            (3 - i) * charge.reductant_mass.milligrams()
        );
        assert_eq!(
            w.state
                .inventory()
                .get_stockpile(w.exhaust)
                .unwrap()
                .stored_mass()
                .milligrams(),
            i * charge.residue_mass.milligrams()
        );
        assert_eq!(
            calculate_matter_accounting(&w.state).unwrap().total(),
            total
        );
        // Replenishment is a separate real work operation, not an entitlement
        // of the repeated order. Reproject the exact same cohorts afterward.
        charge_electricity(&mut w, energy);
        ore = remaining.0.refreshed(&w.reg, &w.state).unwrap();
        reductant = remaining.1.refreshed(&w.reg, &w.state).unwrap();
    }
    let request = PlayerReactionRequest {
        process,
        ore: &ore,
        reductant: &reductant,
        equipment: w.furnace,
        energy_store: w.store,
        primary_destination: w.parts,
        residue_destination: w.exhaust,
    };
    let before = w.state.clone();
    let error = validate_start_player_reaction(&w.reg, &w.state, request)
        .err()
        .unwrap();
    assert!(
        matches!(error, crate::ore_processing::PlayerReactionError::Start(_)),
        "{error}"
    );
    assert!(error.to_string().contains("capacity"), "{error}");
    assert_eq!(w.state, before);
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(charge.primary)
            .milligrams(),
        2 * charge.primary_mass.milligrams()
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));

    let gas = project_material_stacks(&w.reg, &w.state, w.exhaust).unwrap();
    assert_eq!(gas.len(), 1);
    let stack = &gas[0];
    let mass = stack.mass();
    assert_eq!(mass.milligrams(), 2 * charge.residue_mass.milligrams());
    let cooling = crate::content::PROCESS_COOL_CAPTURED_EXHAUST;
    assert!(validate_transfer_local_stack(&w.reg, &w.state, stack, bank, mass).is_err());
    assert!(
        crate::logistics::validate_transfer_cooled_gas(&w.reg, &w.state, stack, bank, mass)
            .is_err()
    );
    let recipe = crate::thermal::player_thermal_recipes(&w.reg)
        .into_iter()
        .find(|recipe| recipe.process == cooling)
        .unwrap();
    assert_eq!(recipe.output_phase, crate::material::MaterialPhase::Gas);
    assert!(recipe.matches(stack));
    let inventory = crate::logistics::project_player_inventory(&w.reg, &w.state).unwrap();
    assert!(recipe.destinations(&w.state, &inventory).contains(&bank));
    assert!(!recipe.destinations(&w.state, &inventory).contains(&w.parts));
    for (equipment, destination) in [(w.cooling_mold, bank), (w.furnace, w.parts)] {
        assert!(
            validate_start_player_thermal_batch_from_stack(
                &w.reg,
                &w.state,
                cooling,
                stack,
                mass,
                equipment,
                w.cooling_bed,
                destination
            )
            .is_err()
        );
    }
    assert_eq!(w.state, before);
    // Exact stationary gas custody permits two cooling batches without
    // hand transfer, venting, or reserving the future batch's sink headroom.
    use crate::production::{
        LocalOrderError, ThermalOrderRequest, cancel_thermal_order, start_thermal_order,
        thermal_order_feed_limit, validate_resume_thermal_order,
    };
    let cooling_request = ThermalOrderRequest {
        process: cooling,
        stack,
        mass: charge.residue_mass,
        equipment: w.furnace,
        energy: w.cooling_bed,
        destination: bank,
    };
    assert_eq!(thermal_order_feed_limit(&w.state, cooling_request), 2);
    assert_eq!(
        start_thermal_order(&w.reg, &mut w.state, cooling_request, 3),
        Err(LocalOrderError::InsufficientSelectedFeed)
    );
    assert_eq!(w.state, before);
    let job = start_thermal_order(&w.reg, &mut w.state, cooling_request, 2).unwrap();
    let active = w.state.production().get_job(job).unwrap();
    assert!(active.released_energy().unwrap().energy() > Energy::ZERO);
    assert_eq!(
        active.released_energy().unwrap().destination(),
        w.cooling_bed
    );
    assert_eq!(
        validate_resume_thermal_order(&w.reg, &w.state, None),
        Err(LocalOrderError::Running)
    );
    let snapshot = serde_json::to_value(SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    for (key, value) in [
        ("batch_mass", serde_json::json!(0)),
        ("energy_store", serde_json::json!(999999)),
        ("secondary", serde_json::json!(1)),
    ] {
        let mut invalid = snapshot.clone();
        invalid["state"]["systems"]["production"]["local_orders"]["thermal"][0][key] = value;
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(invalid)
                .unwrap()
                .into_state(&w.reg)
                .is_err()
        );
    }
    finish_banked_job_with_replay(&mut w, job);
    let order = w.state.production().thermal_order(None).unwrap();
    assert_eq!(order.completed(), 1);
    let next = order.active_job().expect("second cooling admission");
    finish_banked_job_with_replay(&mut w, next);
    assert!(
        w.state
            .production()
            .thermal_order(None)
            .unwrap()
            .is_finished()
    );
    assert_eq!(
        validate_resume_thermal_order(&w.reg, &w.state, None),
        Err(LocalOrderError::Finished)
    );
    assert!(cancel_thermal_order(&mut w.state, None).is_ok());
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    let cooled = project_material_stacks(&w.reg, &w.state, bank).unwrap();
    assert_eq!(cooled.len(), 1);
    assert_eq!(cooled[0].mass(), mass);
    assert_eq!(
        cooled[0].temperature(),
        Temperature::from_millikelvin(293_150)
    );
    assert!(validate_transfer_local_stack(&w.reg, &w.state, &cooled[0], w.parts, mass).is_err());
    assert!(validate_start_storage_enclosure_dismantling(&w.reg, &w.state, bank, w.parts).is_err());
    prove_cold_exhaust_relocation(&w, bank, &cooled[0], charge.residue_mass);
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        total
    );
    let feed = project_material_stacks(&w.reg, &w.state, w.feed).unwrap();
    let ore = feed.iter().find(|s| s.commodity() == charge.ore).unwrap();
    let reductant = feed
        .iter()
        .find(|s| s.commodity() == charge.reductant)
        .unwrap();
    assert_eq!(ore.mass(), charge.ore_mass);
    assert_eq!(reductant.mass(), charge.reductant_mass);
    let (_, start) = validate_start_player_reaction(
        &w.reg,
        &w.state,
        PlayerReactionRequest {
            ore: &ore,
            reductant: &reductant,
            ..request
        },
    )
    .unwrap();
    let job = start.commit(&mut w.state).unwrap();
    finish_banked_job_with_replay(&mut w, job);
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .get_mass(charge.residue),
        charge.residue_mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(bank)
            .unwrap()
            .get_mass(charge.residue),
        mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(charge.primary)
            .milligrams(),
        3 * charge.primary_mass.milligrams()
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        total
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

fn prove_cold_exhaust_relocation(
    w: &Workshop,
    bank: StockpileId,
    stack: &crate::inventory::MaterialStackProjection,
    portion: Mass,
) {
    use crate::logistics::validate_transfer_cooled_gas;
    let mut state = w.state.clone();
    for target in [w.parts, bank] {
        assert!(validate_transfer_cooled_gas(&w.reg, &state, stack, target, portion).is_err());
    }
    assert!(validate_transfer_local_stack(&w.reg, &state, stack, w.exhaust, portion).is_err());
    assert_eq!(state, w.state);
    let stale = validate_transfer_cooled_gas(&w.reg, &state, stack, w.exhaust, portion).unwrap();
    validate_transfer_cooled_gas(&w.reg, &state, stack, w.exhaust, portion)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let checkpoint = state.clone();
    assert!(stale.commit(&mut state).is_err());
    assert_eq!(state, checkpoint);
    let receipt = project_material_stacks(&w.reg, &state, w.exhaust).unwrap();
    assert_eq!(receipt.len(), 1);
    assert_eq!(receipt[0].mass(), portion);
    assert_eq!(receipt[0].temperature(), stack.temperature());
    assert_eq!(receipt[0].composition(), stack.composition());
    assert_eq!(state.energy(), w.state.energy());
    let save = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &state)).unwrap();
    let mut loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    let transfer_back = |state: &mut AppState| {
        let stacks = project_material_stacks(&w.reg, state, w.exhaust).unwrap();
        validate_transfer_cooled_gas(&w.reg, state, &stacks[0], bank, portion)
            .unwrap()
            .commit(state)
            .unwrap();
    };
    transfer_back(&mut state);
    transfer_back(&mut loaded);
    assert_eq!(state, loaded);
    assert_eq!(state.energy(), w.state.energy());
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        calculate_matter_accounting(&w.state).unwrap().total()
    );
    assert_eq!(
        state
            .inventory()
            .get_stockpile(w.exhaust)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    let final_stack = project_material_stacks(&w.reg, &state, bank).unwrap();
    assert_eq!(final_stack[0].mass(), stack.mass());
    assert_eq!(final_stack[0].temperature(), stack.temperature());
    assert_eq!(validate_loaded_state(&w.reg, &state), Ok(()));
}

#[test]
fn sealed_tin_reduction_conserves_gas_and_metal_across_save() {
    let kind = ChemicalReactionKind::TinReduction;
    let charge = kind.charge();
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
    let mut w = workshop(kind);
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    assert_eq!(
        chemical_reaction_energy(&w.reg, PROCESS_REDUCE_CASSITERITE).unwrap(),
        Energy::from_nanojoules(235_885_500_000_000)
    );
    let (liquid, ground) = (w.liquid, w.parts);
    run_oxide_charge(&mut w, kind, PROCESS_REDUCE_CASSITERITE, liquid, ground);
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
}

#[test]
fn hematite_bloom_cools_and_supplies_lead_without_reclaimed_iron() {
    let kind = ChemicalReactionKind::HematiteReduction;
    let charge = kind.charge();
    let equation = crate::content::reactions::REACTIONS[0];
    assert!(equation.is_balanced());
    assert_eq!(
        equation.mass_milligrams(true),
        3 * (charge.ore_mass.milligrams() + charge.reductant_mass.milligrams())
    );
    assert_eq!(
        equation.mass_milligrams(false),
        3 * (charge.primary_mass.milligrams() + charge.residue_mass.milligrams())
    );
    let mut w = workshop(kind);
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    assert_eq!(
        chemical_reaction_energy(&w.reg, PROCESS_REDUCE_HEMATITE).unwrap(),
        Energy::from_nanojoules(176_148_000_000_000)
    );
    let (ground, liquid) = (w.parts, w.liquid);
    run_oxide_charge(&mut w, kind, PROCESS_REDUCE_HEMATITE, ground, liquid);
    cool_bloom(&mut w, charge);
    precipitate_with_bloom(&mut w, charge);
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

#[test]
fn assembled_graphite_foundry_remelts_and_casts_reduced_iron() {
    use crate::content::{
        EQUIPMENT_GRAPHITE_ARC_FURNACE, EQUIPMENT_GRAPHITE_INGOT_MOLD, FORM_BLOCK, FORM_CHIP,
        FORM_MOLTEN, FORM_ORE, MATERIAL_GRAPHITE, MATERIAL_IRON, PROCESS_CAST_IRON_INGOT,
        PROCESS_MELT_RECYCLED_IRON, PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK,
        STORAGE_GRAPHITE_REFRACTORY_VESSEL,
    };
    let kind = ChemicalReactionKind::HematiteReduction;
    let charge = kind.charge();
    let mut w = workshop(kind);
    let profiles = [
        w.reg
            .equipment()
            .get_equipment(EQUIPMENT_GRAPHITE_ARC_FURNACE)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        w.reg
            .equipment()
            .get_equipment(EQUIPMENT_GRAPHITE_INGOT_MOLD)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        w.reg
            .storage()
            .get(STORAGE_GRAPHITE_REFRACTORY_VESSEL)
            .unwrap()
            .assembly_profile(),
    ];
    // Controlled component provision only: equipment and all subsequent matter
    // transformations still enter through the ordinary player validators.
    for profile in profiles {
        for input in profile.inputs() {
            if input.commodity() == CommodityKey::new(MATERIAL_GRAPHITE, FORM_BLOCK) {
                continue;
            }
            deposit_lot_for_test(
                &w.reg,
                &mut w.state,
                w.parts,
                input.commodity(),
                input.mass(),
                Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
    }
    let ore = CommodityKey::new(MATERIAL_GRAPHITE, FORM_ORE);
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        w.parts,
        ore,
        Mass::from_milligrams(2_000_000),
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let matter = calculate_matter_accounting(&w.state).unwrap().total();
    let graphite = project_material_stacks(&w.reg, &w.state, w.parts)
        .unwrap()
        .into_iter()
        .find(|s| s.commodity() == ore)
        .unwrap();
    crate::crafting::validate_start_player_local_manual_craft_from_stack(
        &w.reg,
        &w.state,
        PROCESS_SHAPE_GRAPHITE_REFRACTORY_BLOCK,
        std::num::NonZeroU64::new(4).unwrap(),
        &graphite,
        None,
        None,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    while w.state.production().jobs().next().is_some() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(CommodityKey::new(MATERIAL_GRAPHITE, FORM_CHIP)),
        Mass::from_milligrams(400_000)
    );
    let [arc, mold] = [
        EQUIPMENT_GRAPHITE_ARC_FURNACE,
        EQUIPMENT_GRAPHITE_INGOT_MOLD,
    ]
    .map(|id| {
        validate_assemble_equipment(&w.reg, &w.state, id, w.parts)
            .unwrap()
            .commit(&mut w.state)
            .unwrap()
    });
    let vessel = validate_place_player_storage_from(
        &w.reg,
        &w.state,
        STORAGE_GRAPHITE_REFRACTORY_VESSEL,
        w.parts,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    let (ground, liquid) = (w.parts, w.liquid);
    run_oxide_charge(&mut w, kind, PROCESS_REDUCE_HEMATITE, ground, liquid);
    cool_bloom(&mut w, charge);
    charge_electricity(&mut w, Energy::from_nanojoules(60_000_000_000_000));
    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let bloom = stacks
        .iter()
        .find(|s| s.commodity() == charge.primary)
        .unwrap();
    let before = w.state.clone();
    for (station, output) in [(w.lead_furnace, vessel), (arc, w.liquid), (arc, w.parts)] {
        assert!(
            validate_start_player_thermal_batch_from_stack(
                &w.reg,
                &w.state,
                PROCESS_MELT_RECYCLED_IRON,
                bloom,
                charge.primary_mass,
                station,
                w.store,
                output
            )
            .is_err()
        );
    }
    let plan = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_MELT_RECYCLED_IRON,
        bloom,
        charge.primary_mass,
        arc,
        w.store,
        vessel,
    )
    .unwrap();
    assert_eq!(w.state, before);
    let consumed = plan.planned_job().consumed_energy().unwrap().energy();
    assert!(consumed > Energy::ZERO);
    let stored = w.state.energy().get_store(w.store).unwrap().stored();
    let job = plan.commit(&mut w.state).unwrap();
    let save = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    while w.state.production().get_job(job).is_some() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
        let _ = advance_tick(&w.reg, &mut resumed).unwrap();
    }
    assert_eq!(w.state, resumed);
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        stored.checked_sub(consumed).unwrap()
    );
    let liquid = project_material_stacks(&w.reg, &w.state, vessel).unwrap();
    let molten = &liquid[0];
    assert_eq!(
        molten.commodity(),
        CommodityKey::new(MATERIAL_IRON, FORM_MOLTEN)
    );
    assert_eq!(molten.mass(), charge.primary_mass);
    assert_eq!(
        molten.temperature(),
        Temperature::from_millikelvin(1_811_000)
    );
    assert!(
        validate_transfer_local_stack(&w.reg, &w.state, molten, w.liquid, charge.primary_mass)
            .is_err()
    );
    let before = w.state.clone();
    assert!(
        validate_start_player_thermal_batch_from_stack(
            &w.reg,
            &w.state,
            PROCESS_CAST_IRON_INGOT,
            molten,
            charge.primary_mass,
            w.cooling_mold,
            w.cooling_bed,
            w.parts
        )
        .is_err()
    );
    let plan = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_CAST_IRON_INGOT,
        molten,
        charge.primary_mass,
        mold,
        w.cooling_bed,
        w.parts,
    )
    .unwrap();
    assert_eq!(w.state, before);
    assert!(plan.planned_job().released_energy().unwrap().energy() > Energy::ZERO);
    let job = plan.commit(&mut w.state).unwrap();
    let save = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut resumed = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    while w.state.production().get_job(job).is_some() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
        let _ = advance_tick(&w.reg, &mut resumed).unwrap();
    }
    assert_eq!(w.state, resumed);
    let ground = w.state.inventory().get_stockpile(w.parts).unwrap();
    assert_eq!(ground.get_mass(charge.primary), Mass::ZERO);
    assert_eq!(
        ground.get_mass(CommodityKey::new(MATERIAL_IRON, FORM_INGOT)),
        charge.primary_mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(vessel)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        matter
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

#[test]
fn banked_graphite_foundry_assembles_charges_and_casts_fourfold_iron_batch() {
    use crate::content::{
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER, EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE,
        EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD, FORM_MOLTEN, FORM_SCRAP, MATERIAL_IRON,
        PROCESS_CAST_IRON_INGOT, PROCESS_MELT_RECYCLED_IRON,
        STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL,
    };
    use crate::energy::validate_upgrade_energy_store;

    let mut w = workshop(ChemicalReactionKind::HematiteReduction);
    let bank = w
        .reg
        .energy()
        .get_store(ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER)
        .unwrap();
    let profiles = [
        w.reg
            .equipment()
            .get_equipment(EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        w.reg
            .equipment()
            .get_equipment(EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD)
            .unwrap()
            .assembly_profile()
            .unwrap(),
        w.reg
            .storage()
            .get(STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL)
            .unwrap()
            .assembly_profile(),
        bank.upgrade_profile().unwrap().additions(),
    ];
    // Controlled supply of already fabricated parts; assembly, upgrade,
    // installation, generation, melting and casting use ordinary operations.
    for profile in profiles {
        for input in profile.inputs() {
            deposit_lot_for_test(
                &w.reg,
                &mut w.state,
                w.parts,
                input.commodity(),
                input.mass(),
                Temperature::from_millikelvin(293_150),
            )
            .unwrap();
        }
    }
    let mass = Mass::from_milligrams(320_000);
    let scrap = CommodityKey::new(MATERIAL_IRON, FORM_SCRAP);
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        w.parts,
        scrap,
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    let before = calculate_matter_accounting(&w.state).unwrap().total();
    let [arc, mold] = [
        EQUIPMENT_BANKED_GRAPHITE_ARC_FURNACE,
        EQUIPMENT_BANKED_GRAPHITE_INGOT_MOLD,
    ]
    .map(|id| {
        validate_assemble_equipment(&w.reg, &w.state, id, w.parts)
            .unwrap()
            .commit(&mut w.state)
            .unwrap()
    });
    let vessel = validate_place_player_storage_from(
        &w.reg,
        &w.state,
        STORAGE_BANKED_GRAPHITE_REFRACTORY_VESSEL,
        w.parts,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    validate_upgrade_energy_store(
        &w.reg,
        &w.state,
        w.store,
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER,
        w.parts,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().definition(),
        ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        before
    );

    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let feed = stacks.iter().find(|s| s.commodity() == scrap).unwrap();
    assert!(
        validate_start_player_thermal_batch_from_stack(
            &w.reg,
            &w.state,
            PROCESS_MELT_RECYCLED_IRON,
            feed,
            mass,
            arc,
            w.store,
            vessel
        )
        .is_err()
    );
    // Controlled structural footing; the canonical mount operation still
    // records the actual loads of both assembled machines.
    mount_machine_fixture(&w.reg, &mut w.state, arc, 0);
    let support = w
        .state
        .equipment()
        .get_equipment(arc)
        .unwrap()
        .supported_by()
        .unwrap();
    let _ = validate_mount_equipment(&w.reg, &w.state, mold, support)
        .unwrap()
        .commit(&mut w.state)
        .unwrap();
    let total = calculate_matter_accounting(&w.state).unwrap().total();
    let charge = Energy::from_nanojoules(500_000_000_000_000);
    charge_electricity(&mut w, charge);
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        charge
    );
    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let feed = stacks.iter().find(|s| s.commodity() == scrap).unwrap();
    assert!(
        validate_start_player_thermal_batch_from_stack(
            &w.reg,
            &w.state,
            PROCESS_MELT_RECYCLED_IRON,
            feed,
            mass,
            arc,
            w.store,
            w.liquid
        )
        .is_err()
    );
    let start = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_MELT_RECYCLED_IRON,
        feed,
        mass,
        arc,
        w.store,
        vessel,
    )
    .unwrap();
    let spent = start.planned_job().consumed_energy().unwrap().energy();
    assert!(spent > Energy::from_nanojoules(240_000_000_000_000));
    let job = start.commit(&mut w.state).unwrap();
    finish_banked_job_with_replay(&mut w, job);
    assert_eq!(
        w.state.energy().get_store(w.store).unwrap().stored(),
        charge.checked_sub(spent).unwrap()
    );
    let stacks = project_material_stacks(&w.reg, &w.state, vessel).unwrap();
    let molten = &stacks[0];
    assert_eq!(
        molten.commodity(),
        CommodityKey::new(MATERIAL_IRON, FORM_MOLTEN)
    );
    assert_eq!(molten.mass(), mass);
    assert!(validate_transfer_local_stack(&w.reg, &w.state, molten, w.liquid, mass).is_err());
    let start = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_CAST_IRON_INGOT,
        molten,
        mass,
        mold,
        w.cooling_bed,
        w.parts,
    )
    .unwrap();
    assert!(start.planned_job().released_energy().unwrap().energy() > Energy::ZERO);
    let job = start.commit(&mut w.state).unwrap();
    finish_banked_job_with_replay(&mut w, job);
    let parts = w.state.inventory().get_stockpile(w.parts).unwrap();
    assert_eq!(parts.get_mass(scrap), Mass::ZERO);
    assert_eq!(
        parts.get_mass(CommodityKey::new(MATERIAL_IRON, FORM_INGOT)),
        mass
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(vessel)
            .unwrap()
            .stored_mass(),
        Mass::ZERO
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        total
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

fn finish_banked_job_with_replay(w: &mut Workshop, job: crate::production::ProductionJobId) {
    let save = serde_json::to_vec(&SaveEnvelope::new(&w.reg, &w.state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&save)
        .unwrap()
        .into_state(&w.reg)
        .unwrap();
    while w.state.production().get_job(job).is_some() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
        let _ = advance_tick(&w.reg, &mut replay).unwrap();
    }
    assert_eq!(w.state, replay);
}

fn assemble_extra_station(
    w: &mut Workshop,
    definition: crate::equipment::EquipmentDefinitionId,
) -> EquipmentId {
    for input in w
        .reg
        .equipment()
        .get_equipment(definition)
        .unwrap()
        .assembly_profile()
        .unwrap()
        .inputs()
    {
        deposit_lot_for_test(
            &w.reg,
            &mut w.state,
            w.parts,
            input.commodity(),
            input.mass(),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    validate_assemble_equipment(&w.reg, &w.state, definition, w.parts)
        .unwrap()
        .commit(&mut w.state)
        .unwrap()
}

#[test]
fn copper_handoff_rejects_oversized_parcel_and_retries_after_sink_dissipation() {
    use crate::content::{
        EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD, EQUIPMENT_STONE_PIT_KILN, FORM_FIRED_CROCK, FORM_INGOT,
        MATERIAL_CLAY, MATERIAL_COPPER, PROCESS_CAST_PURE_COPPER, PROCESS_COOL_FIRED_CLAY_CROCK,
        PROCESS_MELT_PURE_COPPER,
    };
    use crate::production::{
        ProcessOutputStreamId, ProductionHandoffError, ProductionHandoffRequest,
        ProductionHandoffStatus as Status, assign_production_handoff,
        production_handoff_candidates, validate_assign_production_handoff,
    };
    let mut w = workshop(ChemicalReactionKind::HematiteReduction);
    let small_mold = assemble_extra_station(&mut w, EQUIPMENT_FIRED_CERAMIC_INGOT_MOLD);
    let kiln = assemble_extra_station(&mut w, EQUIPMENT_STONE_PIT_KILN);
    let copper = CommodityKey::new(MATERIAL_COPPER, FORM_INGOT);
    let crock = CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK);
    let mass = Mass::from_milligrams(80_000);
    let crock_mass = Mass::from_milligrams(1_600_000);
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        w.parts,
        copper,
        mass,
        Temperature::from_millikelvin(293_150),
    )
    .unwrap();
    charge_electricity(&mut w, Energy::from_nanojoules(60_000_000_000_000));
    let stack = project_material_stacks(&w.reg, &w.state, w.parts)
        .unwrap()
        .into_iter()
        .find(|stack| stack.commodity() == copper)
        .unwrap();
    let parent = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_MELT_PURE_COPPER,
        &stack,
        mass,
        w.lead_furnace,
        w.store,
        w.liquid,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    let request = ProductionHandoffRequest {
        parent,
        stream: ProcessOutputStreamId::PRIMARY,
        process: PROCESS_CAST_PURE_COPPER,
        equipment: small_mold,
        energy: w.cooling_bed,
        destination: w.parts,
        secondary: None,
    };
    let before = w.state.clone();
    assert_eq!(
        validate_assign_production_handoff(&w.reg, &w.state, request).unwrap_err(),
        ProductionHandoffError::BatchExceedsNominalCapacity {
            selected: mass,
            maximum: Mass::from_milligrams(20_000),
        }
    );
    assert!(
        !production_handoff_candidates(&w.reg, &w.state)
            .iter()
            .any(|entry| entry.request() == request)
    );
    assert_eq!(w.state, before);
    let request = ProductionHandoffRequest {
        equipment: w.cooling_mold,
        ..request
    };
    assign_production_handoff(&w.reg, &mut w.state, request).unwrap();

    // Occupy the selected cooling bed immediately before the melt lands.
    let end = w
        .state
        .production()
        .get_job(parent)
        .unwrap()
        .completes_at()
        .value();
    while w.state.tick().value() + 1 < end {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
    deposit_lot_for_test(
        &w.reg,
        &mut w.state,
        w.parts,
        crock,
        crock_mass,
        Temperature::from_millikelvin(1_100_000),
    )
    .unwrap();
    let conserved = calculate_matter_accounting(&w.state).unwrap().total();
    let stack = project_material_stacks(&w.reg, &w.state, w.parts)
        .unwrap()
        .into_iter()
        .find(|stack| stack.commodity() == crock)
        .unwrap();
    let competing = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_COOL_FIRED_CLAY_CROCK,
        &stack,
        crock_mass,
        kiln,
        w.cooling_bed,
        w.parts,
    )
    .unwrap()
    .commit(&mut w.state)
    .unwrap();
    finish_banked_job_with_replay(&mut w, parent);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        Status::AwaitingResume
    );
    finish_banked_job_with_replay(&mut w, competing);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        Status::AwaitingResume
    );
    let stored = w.state.energy().get_store(w.cooling_bed).unwrap().stored();
    assert!(!stored.is_zero());
    let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    assert!(w.state.energy().get_store(w.cooling_bed).unwrap().stored() < stored);
    let Status::Running(child) = w
        .state
        .production()
        .production_handoff(parent)
        .unwrap()
        .status()
    else {
        panic!("actual receiver dissipation must reopen the pending cast");
    };
    finish_banked_job_with_replay(&mut w, child);
    assert_eq!(
        w.state
            .production()
            .production_handoff(parent)
            .unwrap()
            .status(),
        Status::Complete(child)
    );
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.parts)
            .unwrap()
            .get_mass(copper),
        mass
    );
    assert_eq!(
        calculate_matter_accounting(&w.state).unwrap().total(),
        conserved
    );
    assert_eq!(validate_loaded_state(&w.reg, &w.state), Ok(()));
}

fn cool_bloom(w: &mut Workshop, charge: crate::ore_processing::ChemicalCharge) {
    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let bloom = stacks
        .iter()
        .find(|s| s.commodity() == charge.primary)
        .unwrap();
    assert_eq!(
        bloom.temperature(),
        Temperature::from_millikelvin(1_325_000)
    );
    assert!(
        validate_transfer_local_stack(&w.reg, &w.state, bloom, w.feed, charge.primary_mass)
            .is_err()
    );
    let plan = validate_start_player_thermal_batch_from_stack(
        &w.reg,
        &w.state,
        PROCESS_COOL_IRON_BLOOM,
        bloom,
        charge.primary_mass,
        w.cooling_mold,
        w.cooling_bed,
        w.parts,
    )
    .unwrap();
    plan.commit(&mut w.state).unwrap();
    while w.state.production().jobs().next().is_some() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
    assert!(w.state.energy().get_store(w.cooling_bed).unwrap().stored() > Energy::ZERO);
    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let bloom = stacks
        .iter()
        .find(|s| s.commodity() == charge.primary)
        .unwrap();
    assert_eq!(bloom.mass(), charge.primary_mass);
    assert_eq!(bloom.temperature(), Temperature::from_millikelvin(293_150));
    assert!(
        validate_transfer_local_stack(&w.reg, &w.state, bloom, w.feed, charge.primary_mass).is_ok()
    );
}

fn precipitate_with_bloom(w: &mut Workshop, iron_charge: crate::ore_processing::ChemicalCharge) {
    let process = PROCESS_PRECIPITATE_LEAD_FROM_GALENA;
    let charge = ChemicalReactionKind::LeadPrecipitation.charge();
    let energy = chemical_reaction_energy(&w.reg, process).unwrap();
    charge_electricity(w, energy);
    let stacks = project_material_stacks(&w.reg, &w.state, w.parts).unwrap();
    let ore = stacks.iter().find(|s| s.commodity() == charge.ore).unwrap();
    let reductant = stacks
        .iter()
        .find(|s| s.commodity() == iron_charge.primary)
        .unwrap();
    let request = PlayerReactionRequest {
        process,
        ore,
        reductant,
        equipment: w.lead_furnace,
        energy_store: w.store,
        primary_destination: w.liquid,
        residue_destination: w.parts,
    };
    let (preview, start) = validate_start_player_reaction(&w.reg, &w.state, request).unwrap();
    start.commit(&mut w.state).unwrap();
    for _ in 0..preview.duration.value() {
        let _ = advance_tick(&w.reg, &mut w.state).unwrap();
    }
    let ground = w.state.inventory().get_stockpile(w.parts).unwrap();
    assert_eq!(
        ground.get_mass(iron_charge.primary),
        Mass::from_milligrams(26_061)
    );
    assert_eq!(ground.get_mass(charge.residue), charge.residue_mass);
    assert_eq!(
        w.state
            .inventory()
            .get_stockpile(w.liquid)
            .unwrap()
            .get_mass(charge.primary),
        charge.primary_mass
    );
}
