//! Crown competition must affect real biomass, not just the light meter.

use super::super::trees::{SiteGrowth, WOODLAND_WATER_TICKS, seeded_tree_identity};
use super::super::woodland_population::RECRUITMENT_TICKS;
use super::*;
use crate::content::{BLOCK_STATE_SOIL, BLOCK_STATE_STONE, build_registries};
use crate::core::quantity::Mass;
use crate::core::state::{apply_clock_advance, validate_loaded_state};
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::simulation::{advance_control_tick, advance_tick};
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationProfile, WorldGenerationSeed,
    set_generated_block_for_test, validate_generate_chunk, validate_generate_player_neighborhood,
};

fn restored(registries: &Registries, state: &AppState) -> AppState {
    serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(registries, state)).unwrap(),
    )
    .unwrap()
    .into_state(registries)
    .unwrap()
}

fn approach(registries: &Registries, state: &AppState, root: VoxelCoord) -> Option<VoxelCoord> {
    [(-1, 0), (1, 0), (0, -1), (0, 1)]
        .into_iter()
        .map(|(dx, dz)| VoxelCoord::new(root.x() + dx, root.y(), root.z() + dz))
        .find(|cell| {
            state
                .world()
                .has_standing_clearance(registries.world(), *cell)
        })
}

fn seed_state(registries: &Registries, seed: WorldGenerationSeed) -> Option<AppState> {
    let mut state = AppState::new();
    validate_generate_chunk(
        registries,
        &state,
        seed,
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .ok()?
    .commit(&mut state)
    .ok()?;
    let spawn = VoxelCoord::new(
        0,
        super::super::generation::terrain_height(seed, 0, 0) + 1,
        0,
    );
    validate_admit_player(registries, &state, spawn)
        .ok()?
        .commit(&mut state)
        .ok()?;
    validate_generate_player_neighborhood(registries, &state)
        .ok()??
        .commit(&mut state)
        .ok()?;
    Some(state)
}

fn competing_crowns() -> (Registries, AppState, VoxelCoord, VoxelCoord, SimulationTick) {
    let registries = build_registries();
    for number in 1..128 {
        let Some(mut state) = seed_state(&registries, WorldGenerationSeed::new(number)) else {
            continue;
        };
        let birth = SimulationTick::new(RECRUITMENT_TICKS);
        apply_clock_advance(&mut state, birth);
        super::super::apply_natural_woodland_population_cycle(&registries, &mut state, birth);
        let at = SimulationTick::new(RECRUITMENT_TICKS * 15 + LIGHT_TICKS * 3);
        let candidate = state.world().trees().copied().find_map(|tree| {
            if tree.sprouted_at() != birth || tree.wood_at(at).milligrams() >= 1_600_000_000 {
                return None;
            }
            let sample = sample_tree(&registries, &state, tree, at)?;
            if sample.blocked_columns != 0 || sample.neighbors.len() != 1 || sample.light_ppm == 0 {
                return None;
            }
            let neighbor = sample.neighbors[0].root;
            approach(&registries, &state, neighbor)?;
            Some((tree.root(), neighbor))
        });
        if let Some((root, neighbor)) = candidate {
            let player = approach(&registries, &state, neighbor).unwrap();
            crate::logistics::relocate_player_for_test(&mut state, player);
            apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
            assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
            return (registries, state, root, neighbor, at);
        }
    }
    panic!("naturally recruited crowns must eventually overlap in real woodland");
}

fn juvenile() -> (Registries, AppState, VoxelCoord) {
    let registries = build_registries();
    for number in 0..256 {
        let seed = WorldGenerationSeed::new(number);
        let profile = WorldGenerationProfile::new(seed, BLOCK_STATE_STONE);
        let Some(tree) = seeded_tree_identity(profile, ChunkCoord::new(0, 0)) else {
            continue;
        };
        if tree.initial_wood().milligrams() != 8_000_000 {
            continue;
        }
        let Some(mut state) = seed_state(&registries, seed) else {
            continue;
        };
        let root = tree.root();
        let Some(player) = approach(&registries, &state, root) else {
            continue;
        };
        if state.world().tree_at(root).is_none() {
            continue;
        }
        crate::logistics::relocate_player_for_test(&mut state, player);
        assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
        return (registries, state, root);
    }
    panic!("seeded juvenile fixture");
}

#[test]
fn overlapping_recruited_crowns_limit_future_growth_and_felling_restores_light() {
    let (registries, mut state, root, neighbor, at) = competing_crowns();
    let before = calculate_matter_accounting(&state).unwrap().total();
    let original = *state.world().tree_at(root).unwrap();
    let mut replay = restored(&registries, &state);
    let _ = advance_tick(&registries, &mut state).unwrap();
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let _ = advance_control_tick(&registries, &mut replay).unwrap();
    }
    assert_eq!(state, replay);
    let shaded = *state.world().tree_at(root).unwrap();
    let receipt = state
        .world()
        .woodland_light()
        .iter()
        .find(|r| r.root == root && r.at == at)
        .unwrap();
    assert_eq!(receipt.neighbors.len(), 1);
    assert_eq!(receipt.neighbors[0].root, neighbor);
    assert!(shaded.light_ppm() > 0 && shaded.light_ppm() < FULL_LIGHT);
    let water_only = state
        .world()
        .woodland_water()
        .find(|r| r.root == root && r.at == at)
        .map_or(original, |r| {
            original.with_water_uptake(at, r.water).unwrap()
        });
    let unshaded = state
        .world()
        .woodland_nutrients()
        .iter()
        .find(|r| r.root == root && r.at == at)
        .map_or(water_only, |r| {
            water_only.with_nutrient_uptake(at, r.minerals).unwrap()
        });
    assert_eq!(
        shaded.wood_at(at),
        unshaded.wood_at(at),
        "light does not delete previously grown wood"
    );
    let next = SimulationTick::new(at.value() + LIGHT_TICKS);
    assert!(shaded.wood_at(next) < unshaded.wood_at(next));
    assert!(
        shaded.wanted_water(
            SimulationTick::new(at.value() + WOODLAND_WATER_TICKS),
            FULL_LIGHT
        ) < unshaded.wanted_water(
            SimulationTick::new(at.value() + WOODLAND_WATER_TICKS),
            FULL_LIGHT
        )
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));

    let saved = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let index = state
        .world()
        .woodland_light()
        .iter()
        .position(|r| r.root == root && r.at == at)
        .unwrap();
    for (field, value) in [
        ("light_ppm", serde_json::json!(1_000_001)),
        ("blocked_columns", serde_json::json!(u64::MAX)),
        ("at", serde_json::json!(at.value() + 1)),
        ("crown_radius", serde_json::json!(4)),
    ] {
        let mut forged = saved.clone();
        forged["state"]["systems"]["world"]["woodland_light"][index][field] = value;
        assert!(
            serde_json::from_value::<LoadedSaveEnvelope>(forged)
                .unwrap()
                .into_state(&registries)
                .is_err(),
            "{field}"
        );
    }
    let mut forged = saved.clone();
    let evidence =
        &mut forged["state"]["systems"]["world"]["woodland_light"][index]["neighbors"][0];
    evidence["identity"]["born"] = serde_json::json!(1);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );
    let mut forged = saved;
    forged["state"]["systems"]["world"]["woodland_light"]
        .as_array_mut()
        .unwrap()
        .remove(index);
    assert!(
        serde_json::from_value::<LoadedSaveEnvelope>(forged)
            .unwrap()
            .into_state(&registries)
            .is_err()
    );

    // Felling the competing crown changes the actual geometry but must
    // not erase its earlier historical contribution to shade.
    let felled = super::super::felling::validate_fell_tree(&registries, &state, neighbor)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(felled.wood() > Mass::ZERO);
    assert_eq!(state, restored(&registries, &state));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    apply_clock_advance(&mut state, next);
    let wood = state.world().tree_at(root).unwrap().wood_at(next);
    apply_natural_woodland_light_cycle(&registries, &mut state, next);
    let recovered = *state.world().tree_at(root).unwrap();
    assert_eq!(recovered.light_ppm(), FULL_LIGHT);
    assert_eq!(recovered.wood_at(next), wood);
    let later = SimulationTick::new(next.value() + LIGHT_TICKS);
    assert!(recovered.wood_at(later) > shaded.wood_at(later));
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn opaque_overhead_blocks_growth_then_open_sky_resumes_without_retroactive_credit() {
    let (registries, mut state, root) = juvenile();
    let at = SimulationTick::new(LIGHT_TICKS);
    let crown = VoxelCoord::new(root.x(), root.y() + 2, root.z());
    let roof = VoxelCoord::new(root.x(), root.y() + 4, root.z());
    assert!(has_open_sky(&registries, &state, crown));
    set_generated_block_for_test(registries.world(), &mut state, roof, BLOCK_STATE_STONE);
    assert!(!has_open_sky(&registries, &state, crown));
    apply_clock_advance(&mut state, at);
    let old = *state.world().tree_at(root).unwrap();
    let before = calculate_matter_accounting(&state).unwrap().total();
    apply_natural_woodland_light_cycle(&registries, &mut state, at);
    let dormant = *state.world().tree_at(root).unwrap();
    assert_eq!(dormant.light_ppm(), 0);
    assert_eq!(dormant.wood_at(at), old.wood_at(at));
    let next = SimulationTick::new(at.value() + LIGHT_TICKS);
    assert_eq!(dormant.wood_at(next), dormant.wood_at(at));
    assert!(
        dormant
            .wanted_water(
                SimulationTick::new(at.value() + WOODLAND_WATER_TICKS),
                FULL_LIGHT
            )
            .is_zero()
    );
    assert!(dormant.wanted_nutrients(next, FULL_LIGHT).is_zero());
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));

    // Opening the actual column restores the *next* interval, rather than
    // awarding the lost interval of carbon growth as a lump.
    set_generated_block_for_test(registries.world(), &mut state, roof, BlockStateId::AIR);
    assert!(has_open_sky(&registries, &state, crown));
    apply_clock_advance(&mut state, next);
    apply_natural_woodland_light_cycle(&registries, &mut state, next);
    let open = *state.world().tree_at(root).unwrap();
    assert_eq!(open.light_ppm(), FULL_LIGHT);
    assert_eq!(open.wood_at(next), dormant.wood_at(at));
    assert!(open.wood_at(SimulationTick::new(next.value() + LIGHT_TICKS)) > open.wood_at(next));
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn light_checkpoints_do_not_reset_root_loss_stress_or_fractional_growth() {
    let (registries, mut state, root) = juvenile();
    let floor = VoxelCoord::new(root.x(), root.y() - 1, root.z());
    let roof = VoxelCoord::new(root.x(), root.y() + 4, root.z());
    let at = SimulationTick::new(LIGHT_TICKS);
    apply_clock_advance(&mut state, at);
    let full = registries
        .world()
        .represented_mass_for_state(BLOCK_STATE_SOIL)
        .unwrap();
    let revision = state.world().revision();
    state.world_state_mut().apply_timed_excavated_cell_mass(
        revision,
        revision + 1,
        floor,
        BLOCK_STATE_SOIL,
        full,
        Mass::from_milligrams(1),
        at,
    );
    for month in 2..=3 {
        let time = SimulationTick::new(month * LIGHT_TICKS);
        let block = if month == 2 {
            BLOCK_STATE_STONE
        } else {
            BlockStateId::AIR
        };
        set_generated_block_for_test(registries.world(), &mut state, roof, block);
        apply_clock_advance(&mut state, time);
        apply_natural_woodland_light_cycle(&registries, &mut state, time);
        let tree = *state.world().tree_at(root).unwrap();
        assert_eq!(tree.root_changed_at(), at);
        assert_eq!(tree.last_light_at(), time);
        assert_eq!(state, restored(&registries, &state));
    }
    let death_at = SimulationTick::new(4 * LIGHT_TICKS);
    apply_clock_advance(&mut state, death_at);
    super::super::apply_natural_woodland_population_cycle(&registries, &mut state, death_at);
    assert!(state.world().tree_at(root).is_none());
    assert_eq!(state, restored(&registries, &state));

    // Piecewise constant light and soil scales preserve accumulated time
    // when an interval is split by a relocation/checkpoint.
    let initial = TreeRecord::new(
        VoxelCoord::new(0, 0, 0),
        Mass::from_milligrams(8_000_000),
        SiteGrowth::Favorable,
    );
    let changed = initial
        .with_root_soil(731_231, SimulationTick::ZERO)
        .with_light(at, 456_789)
        .unwrap();
    let split_at = SimulationTick::new(at.value() + 12345);
    let split = changed.transplanted_to(changed.root(), SiteGrowth::Favorable, 731_231, split_at);
    let end = SimulationTick::new(at.value() + 2 * LIGHT_TICKS);
    assert_eq!(changed.wood_at(end), split.wood_at(end));
}

#[test]
fn partial_roof_reduces_only_covered_crown_columns() {
    let (registries, mut state, root) = juvenile();
    let at = SimulationTick::new(RECRUITMENT_TICKS * 3 + LIGHT_TICKS);
    apply_clock_advance(&mut state, at);
    let old = *state.world().tree_at(root).unwrap();
    let radius = old.canopy_radius_voxels(at);
    assert!(radius > 0);
    assert!(sample_tree(&registries, &state, old, at).is_none());
    let columns = crown_columns(root, radius).unwrap();
    let column = columns[0];
    let roof = VoxelCoord::new(column.x(), column.y() + 2, column.z());
    set_generated_block_for_test(registries.world(), &mut state, roof, BLOCK_STATE_STONE);
    let before = calculate_matter_accounting(&state).unwrap().total();
    let sample = sample_tree(&registries, &state, old, at).unwrap();
    assert_eq!(sample.blocked_columns, 1);
    assert!(sample.neighbors.is_empty());
    let count = u32::try_from(columns.len()).unwrap();
    assert_eq!(sample.light_ppm, FULL_LIGHT * (count - 1) / count);
    apply_natural_woodland_light_cycle(&registries, &mut state, at);
    assert_eq!(
        state.world().tree_at(root).unwrap().light_ppm(),
        sample.light_ppm
    );
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), before);
    assert_eq!(state, restored(&registries, &state));
}

#[test]
fn reserved_chopping_and_exhausted_revision_do_not_spend_light_transition() {
    use crate::content::{
        EQUIPMENT_STONE_WOODWORKING_ADZE, FORM_HANDLE, FORM_TOOL, MATERIAL_STONE, MATERIAL_WOOD,
    };
    use crate::core::quantity::Temperature;
    use crate::equipment::validate_assemble_equipment;
    use crate::inventory::deposit_lot_for_test;
    use crate::logistics::{
        PlayerActiveSelection, validate_pickup_equipment, validate_set_active_selection,
    };
    use crate::material::CommodityKey;
    let (registries, mut state, root) = juvenile();
    let at = SimulationTick::new(LIGHT_TICKS);
    let roof = VoxelCoord::new(root.x(), root.y() + 4, root.z());
    set_generated_block_for_test(registries.world(), &mut state, roof, BLOCK_STATE_STONE);
    apply_clock_advance(&mut state, SimulationTick::new(at.value() - 1));
    let original = *state.world().tree_at(root).unwrap();
    assert_eq!(
        sample_tree(&registries, &state, original, at)
            .unwrap()
            .light_ppm,
        0
    );
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    encoded["state"]["systems"]["world"]["revision"] = serde_json::json!(u64::MAX);
    let mut exhausted = serde_json::from_value::<LoadedSaveEnvelope>(encoded)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    apply_clock_advance(&mut exhausted, at);
    let snapshot = exhausted.clone();
    apply_natural_woodland_light_cycle(&registries, &mut exhausted, at);
    assert_eq!(snapshot, exhausted);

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
    let work = super::super::validate_start_player_tree_felling(&registries, &state, root)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(work.completes_at() > at);
    let before = calculate_matter_accounting(&state).unwrap().total();
    let _ = advance_tick(&registries, &mut state).unwrap();
    assert_eq!(state.world().tree_at(root), Some(&original));
    assert!(
        state
            .world()
            .woodland_light()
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
        assert_eq!(
            result.unwrap().wood(),
            original.wood_at(work.completes_at())
        );
        assert_eq!(calculate_matter_accounting(branch).unwrap().total(), before);
        assert_eq!(validate_loaded_state(&registries, branch), Ok(()));
    }
    assert_eq!(state, replay);
}
