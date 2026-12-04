//! End-to-end mineral release from actual deadwood and woodland accounting.

use super::*;
use crate::content::{BLOCK_STATE_STONE, build_registries};
use crate::core::state::{apply_clock_advance, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::world::{
    ChunkCoord, WorldGenerationSeed, validate_generate_chunk, validate_generate_player_neighborhood,
};

fn restored(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

fn rooted_amendment() -> (
    Registries,
    AppState,
    VoxelCoord,
    SurfaceResourceId,
    VoxelCoord,
) {
    let registries = build_registries();
    let first = SimulationTick::new(WOODLAND_NUTRIENT_TICKS);
    let next = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * 2);
    for number in 0..512 {
        let seed = WorldGenerationSeed::new(number);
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
        let spawn = VoxelCoord::new(
            0,
            super::super::generation::terrain_height(seed, 0, 0) + 1,
            0,
        );
        let Ok(admit) = validate_admit_player(&registries, &state, spawn) else {
            continue;
        };
        admit.commit(&mut state).unwrap();
        validate_generate_player_neighborhood(&registries, &state)
            .unwrap()
            .unwrap()
            .commit(&mut state)
            .unwrap();
        apply_clock_advance(&mut state, first);
        super::super::apply_natural_decomposition_cycle(&registries, &mut state, first);
        let before = state.clone();
        apply_natural_woodland_nutrient_cycle(&registries, &mut state, first);
        assert_eq!(
            state, before,
            "fresh humus must mature before mineral release"
        );
        let plans = plan_nutrients(&registries, &state, next);
        for plan in plans {
            let root = plan.tree.root();
            let site = plan.site;
            if root.x().abs_diff(site.x()) + root.z().abs_diff(site.z()) < 2 {
                continue;
            }
            // A felling test uses a real level approach next to this tree.
            let approach = [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .into_iter()
                .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
                .find(|position| {
                    state
                        .world()
                        .has_standing_clearance(registries.world(), *position)
                });
            if let Some(approach) = approach {
                apply_clock_advance(&mut state, SimulationTick::new(next.value() - 1));
                crate::logistics::relocate_player_for_test(&mut state, approach);
                assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
                return (registries, state, root, plan.source, approach);
            }
        }
    }
    panic!("generated woodland must contain a tree connected to real decomposed humus");
}

#[test]
fn naturally_decomposed_humus_funds_wood_and_spent_residue_without_double_counting_carbon() {
    let (registries, mut state, root, source, _) = rooted_amendment();
    let at = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * 2);
    let before_tree = *state.world().tree_at(root).unwrap();
    let before_source = state.surface().get(source).unwrap().remaining_mass();
    let before = calculate_matter_accounting(&state).unwrap();
    let mut replay = restored(&registries, &state);
    let _ = advance_tick(&registries, &mut state).unwrap();
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    let receipt = *state
        .world()
        .woodland_nutrients()
        .iter()
        .find(|receipt| receipt.root == root)
        .expect("actual humus should fund tree growth");
    assert_eq!(receipt.source, source);
    assert_eq!(receipt.at, at);
    let after_tree = *state.world().tree_at(root).unwrap();
    let water_only = state
        .world()
        .woodland_water()
        .find(|water| water.root == root && water.at == at)
        .map_or(before_tree, |water| {
            before_tree.with_water_uptake(at, water.water).unwrap()
        });
    assert!(after_tree.wood_at(at) > water_only.wood_at(at));
    assert!(
        after_tree
            .wood_at(at)
            .checked_sub(water_only.wood_at(at))
            .unwrap()
            >= receipt.minerals
    );
    assert_eq!(after_tree.mineral_uptake(), receipt.minerals);
    let processed = receipt.processed().unwrap();
    let spent = receipt.spent().unwrap();
    assert_eq!(processed, spent.checked_add(receipt.minerals).unwrap());
    assert_eq!(
        state.surface().get(source).unwrap().remaining_mass(),
        before_source.checked_sub(processed).unwrap()
    );
    let residue = state.surface().get(receipt.residue).unwrap();
    assert_eq!(
        residue.commodity(),
        CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP)
    );
    assert_eq!(residue.remaining_mass(), spent);
    assert_eq!(residue.position(), receipt.site);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        before.total()
    );
    assert_eq!(state, restored(&registries, &state));

    let once = state.clone();
    apply_natural_woodland_nutrient_cycle(&registries, &mut state, at);
    assert_eq!(state, once, "one monthly uptake per tree and donor");
    let wood = after_tree.wood_at(at);
    let conserved = calculate_matter_accounting(&state).unwrap().total();
    let felled = super::super::felling::validate_fell_tree(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(felled.wood(), wood);
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        conserved
    );
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn severed_soil_prevents_nutrients_and_later_cuts_preserve_historical_transfer() {
    let (registries, mut state, root, source, _) = rooted_amendment();
    let at = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * 2);
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    let sever = |branch: &mut AppState| {
        let tick = branch.tick();
        for (dx, dy, dz) in [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0)] {
            let cell = VoxelCoord::new(floor.x() + dx, floor.y() + dy, floor.z() + dz);
            if branch.world().block_at(cell) == Some(BLOCK_STATE_SOIL) {
                let revision = branch.world().revision();
                branch.world_state_mut().apply_timed_excavated_cell_mass(
                    revision,
                    revision + 1,
                    cell,
                    BLOCK_STATE_SOIL,
                    full,
                    Mass::from_milligrams(1),
                    tick,
                );
            }
        }
    };
    let mut blocked = state.clone();
    sever(&mut blocked);
    let old = *blocked.world().tree_at(root).unwrap();
    apply_clock_advance(&mut blocked, at);
    apply_natural_woodland_nutrient_cycle(&registries, &mut blocked, at);
    assert_eq!(blocked.world().tree_at(root), Some(&old));
    assert!(
        blocked
            .world()
            .woodland_nutrients()
            .iter()
            .all(|r| r.root != root)
    );
    assert_eq!(blocked, restored(&registries, &blocked));

    // Mineralized residue is not another source, and taking away the
    // actual humus before the pulse leaves no credit from that parcel.
    let mut removed = state.clone();
    let candidates = removed
        .surface()
        .available_humus()
        .map(|source| (source.id(), source.remaining_mass()))
        .collect::<Vec<_>>();
    for (id, mass) in candidates {
        let revision = removed.surface().revision() + 1;
        let now = removed.tick();
        removed
            .surface_state_mut()
            .apply_gathering(id, mass, now, revision);
    }
    apply_clock_advance(&mut removed, at);
    apply_natural_woodland_nutrient_cycle(&registries, &mut removed, at);
    assert!(removed.world().woodland_nutrients().is_empty());

    apply_clock_advance(&mut state, at);
    apply_natural_woodland_nutrient_cycle(&registries, &mut state, at);
    assert!(
        state
            .world()
            .woodland_nutrients()
            .iter()
            .any(|r| r.root == root && r.source == source)
    );
    let paid = *state.world().tree_at(root).unwrap();
    apply_clock_advance(&mut state, SimulationTick::new(at.value() + 1));
    sever(&mut state);
    assert_eq!(state, restored(&registries, &state));
    apply_clock_advance(
        &mut state,
        SimulationTick::new(at.value() + WOODLAND_NUTRIENT_TICKS),
    );
    apply_natural_woodland_nutrient_cycle(
        &registries,
        &mut state,
        SimulationTick::new(at.value() + WOODLAND_NUTRIENT_TICKS),
    );
    assert_eq!(
        state.world().tree_at(root).unwrap().mineral_uptake(),
        paid.mineral_uptake()
    );
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn active_chopping_keeps_its_admitted_wood_yield_at_the_monthly_boundary() {
    use crate::content::{
        EQUIPMENT_STONE_WOODWORKING_ADZE, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE, MATERIAL_WOOD,
    };
    use crate::core::quantity::Temperature;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{
        PlayerActiveSelection, validate_pickup_equipment, validate_set_active_selection,
    };
    let (registries, mut state, root, _, _) = rooted_amendment();
    let at = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * 2);
    let carried = state.logistics().player().unwrap().carried_stockpile();
    for (commodity, mass) in [
        (CommodityKey::new(MATERIAL_STONE, FORM_TOOL), 800_000),
        (CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE), 200_000),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            carried,
            commodity,
            Mass::from_milligrams(mass),
            Temperature::from_millikelvin(293_150),
        )
        .unwrap();
    }
    let adze = validate_assemble_equipment(
        &registries,
        &state,
        EQUIPMENT_STONE_WOODWORKING_ADZE,
        carried,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    validate_pickup_equipment(&registries, &state, adze)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_set_active_selection(
        &registries,
        &state,
        Some(PlayerActiveSelection::Equipment(adze)),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let old = *state.world().tree_at(root).unwrap();
    assert!(
        plan_nutrients(&registries, &state, at)
            .iter()
            .any(|p| p.tree.root() == root)
    );
    let work = super::super::validate_start_player_tree_felling(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(work.completes_at() > at);
    let before = calculate_matter_accounting(&state).unwrap().total();
    let _ = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(state.tick(), at);
    assert_eq!(state.world().tree_at(root), Some(&old));
    assert!(
        state
            .world()
            .woodland_nutrients()
            .iter()
            .all(|receipt| receipt.root != root)
    );
    let mut replay = restored(&registries, &state);
    for branch in [&mut state, &mut replay] {
        let mut result = None;
        while branch.tick() < work.completes_at() {
            let outcome = advance_tick(&registries, branch).unwrap();
            if let Some(felled) = outcome.tree_felling() {
                result = Some(felled);
            }
        }
        assert_eq!(result.unwrap().wood(), old.wood_at(work.completes_at()));
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), before);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
}

#[test]
fn humus_can_be_collected_and_redeposited_but_spent_residue_cannot_fund_uptake_again() {
    use crate::surface::{
        player_surface_gathering_options, validate_drop_player_material,
        validate_start_player_surface_gathering_option,
    };
    let (registries, mut state, root, source, approach) = rooted_amendment();
    let site = state.surface().get(source).unwrap().position();
    let mass = state.surface().get(source).unwrap().remaining_mass();
    let before = calculate_matter_accounting(&state).unwrap().total();
    crate::logistics::relocate_player_for_test(&mut state, site);
    let option = player_surface_gathering_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == source)
        .unwrap();
    validate_start_player_surface_gathering_option(&registries, &state, option, mass)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    assert!(
        state
            .world()
            .woodland_nutrients()
            .iter()
            .all(|receipt| receipt.source != source),
        "timed gathering reserves the humus across the pulse"
    );
    let carried = state.logistics().player().unwrap().carried_stockpile();
    let commodity = CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP);
    assert_eq!(
        state
            .inventory()
            .get_stockpile(carried)
            .unwrap()
            .get_mass(commodity),
        mass
    );
    let drop = validate_drop_player_material(&registries, &state, commodity)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .resources()[0];
    let created = state.surface().get(drop).unwrap().created_at();
    crate::logistics::relocate_player_for_test(&mut state, approach);
    assert_eq!(state.surface().get(drop).unwrap().remaining_mass(), mass);
    let mut paid = None;
    for month in 3..=15 {
        let at = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * month);
        apply_clock_advance(&mut state, at);
        apply_natural_woodland_nutrient_cycle(&registries, &mut state, at);
        paid = state
            .world()
            .woodland_nutrients()
            .iter()
            .find(|receipt| receipt.source == drop)
            .copied();
        if paid.is_some() {
            break;
        }
    }
    let receipt = paid.expect("real moved humus should remain a finite mineral substrate");
    assert!(receipt.at.value() - created.value() >= WOODLAND_NUTRIENT_TICKS);
    let residue = state.surface().get(receipt.residue).unwrap();
    assert!(!is_nutrient_substrate(residue));
    assert_eq!(
        residue.commodity(),
        CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
    // Actually gather the spent residue, then drop it at the same site.
    let spent = residue.remaining_mass();
    crate::logistics::relocate_player_for_test(&mut state, receipt.site);
    let option = player_surface_gathering_options(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|option| option.resource() == receipt.residue)
        .unwrap();
    validate_start_player_surface_gathering_option(&registries, &state, option, spent)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    while state.player_work().active().is_some() {
        let _ = advance_control_tick(&registries, &mut state).unwrap();
    }
    let spent_drop = validate_drop_player_material(
        &registries,
        &state,
        CommodityKey::new(MATERIAL_SPENT_HUMUS, FORM_CHIP),
    )
    .unwrap()
    .commit(&mut state)
    .unwrap()
    .resources()[0];
    assert!(!is_nutrient_substrate(
        state.surface().get(spent_drop).unwrap()
    ));
    crate::logistics::relocate_player_for_test(&mut state, approach);
    let at = SimulationTick::new(receipt.at.value() + 2 * WOODLAND_NUTRIENT_TICKS);
    apply_clock_advance(&mut state, at);
    apply_natural_woodland_nutrient_cycle(&registries, &mut state, at);
    assert!(
        state
            .world()
            .woodland_nutrients()
            .iter()
            .all(|r| r.source != spent_drop)
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
    assert!(state.world().tree_at(root).is_some());
}

#[test]
fn decoded_nutrient_ledger_rejects_forged_mass_source_path_and_revision() {
    let (registries, mut state, root, _, _) = rooted_amendment();
    let at = SimulationTick::new(WOODLAND_NUTRIENT_TICKS * 2);
    apply_clock_advance(&mut state, at);
    apply_natural_woodland_nutrient_cycle(&registries, &mut state, at);
    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let index = state
        .world()
        .woodland_nutrients()
        .iter()
        .position(|r| r.root == root)
        .unwrap();
    for field in ["at", "observed_revision", "source_before", "minerals"] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["woodland_nutrients"][index][field] =
            serde_json::json!(u64::MAX);
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "forged {field}"
        );
    }
    let mut forged = saved.clone();
    forged["state"]["systems"]["world"]["woodland_nutrients"][index]["site"] =
        serde_json::to_value(VoxelCoord::new(i64::MAX, 0, 0)).unwrap();
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut forged = saved.clone();
    forged["state"]["systems"]["world"]["woodland_nutrients"] = serde_json::json!([]);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut forged = saved;
    let trees = forged["state"]["systems"]["world"]["trees"]
        .as_array_mut()
        .unwrap();
    let entry = trees
        .iter_mut()
        .find(|entry| entry["root"] == serde_json::to_value(root).unwrap())
        .unwrap();
    entry["mineral_uptake_mg"] = serde_json::json!(0);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
}
