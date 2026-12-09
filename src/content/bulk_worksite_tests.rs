//! Heavy worksite construction through the same local custody used by players.

use super::*;
use crate::core::quantity::{Energy, Mass, Power, Temperature};
use crate::core::state::{AppState, validate_loaded_state};
use crate::energy::{validate_assemble_energy_store, validate_upgrade_energy_store};
use crate::inventory::{
    StockpileId, add_solid_stockpile_for_test, deposit_lot_for_test, project_material_stacks,
    validate_place_player_storage_from,
};
use crate::logistics::{validate_place_ground_stockpile, validate_transfer_local_stack};
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

const SITE: VoxelCoord = VoxelCoord::new(0, 0, 0);
const AMBIENT: Temperature = Temperature::from_millikelvin(293_150);
const STONE: CommodityKey = CommodityKey::new(MATERIAL_STONE, FORM_LUMP);
const COPPER: CommodityKey = CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT);

fn local_stock(reg: &Registries, state: &mut AppState) -> StockpileId {
    let source = add_solid_stockpile_for_test(state, Mass::from_milligrams(250_000_000)).unwrap();
    validate_place_ground_stockpile(state, source, SITE)
        .unwrap()
        .commit(state)
        .unwrap();
    let definition = reg.storage().get(STORAGE_WORKSITE_STAGING_BAY).unwrap();
    for input in definition.assembly_profile().inputs() {
        deposit_lot_for_test(reg, state, source, input.commodity(), input.mass(), AMBIENT).unwrap();
    }
    source
}

fn haul_bulk_stock(reg: &Registries, state: &mut AppState, source: StockpileId, bay: StockpileId) {
    // Fixture stock is hauled through bounded ordinary transfers, not inserted into the bay.
    for (commodity, grams) in [(STONE, 160_000), (COPPER, 800)] {
        let mut remaining = grams * 1_000;
        while remaining > 0 {
            let stack = project_material_stacks(reg, state, source)
                .unwrap()
                .into_iter()
                .find(|stack| stack.commodity() == commodity)
                .unwrap();
            let moved = remaining.min(5_000_000);
            validate_transfer_local_stack(reg, state, &stack, bay, Mass::from_milligrams(moved))
                .unwrap()
                .commit(state)
                .unwrap();
            remaining -= moved;
        }
    }
}

#[test]
fn staged_bulk_cooling_bank_assembles_and_upgrades_with_exact_local_matter() {
    let reg = build_registries();
    let mut state = AppState::new();
    let source = local_stock(&reg, &mut state);
    let pack = validate_admit_player(&reg, &state, SITE)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let initial = calculate_matter_accounting(&state).unwrap().total();
    let bay =
        validate_place_player_storage_from(&reg, &state, STORAGE_WORKSITE_STAGING_BAY, source)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    assert_eq!(
        calculate_matter_accounting(&state).unwrap().total(),
        initial
    );
    let storage = reg.storage().get(STORAGE_WORKSITE_STAGING_BAY).unwrap();
    assert_eq!(
        storage.maximum_stockpile_capacity(),
        Mass::from_milligrams(250_000_000)
    );
    assert_eq!(
        storage.storage_profile().preservation_multiplier_ppm(),
        1_000_000
    );

    let definition = reg
        .energy()
        .get_store(ENERGY_BULK_STONE_COOLING_BANK)
        .unwrap();
    assert_eq!(
        definition.capacity(),
        Energy::from_nanojoules(20_000_000_000_000_000)
    );
    assert_eq!(
        definition.max_input_power(),
        Power::from_microwatts(100_000_000_000)
    );
    assert_eq!(definition.max_output_power(), Power::ZERO);
    for input in definition.assembly_profile().unwrap().inputs() {
        deposit_lot_for_test(
            &reg,
            &mut state,
            source,
            input.commodity(),
            input.mass(),
            AMBIENT,
        )
        .unwrap();
    }
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let before = state.clone();
    assert!(
        validate_assemble_energy_store(&reg, &state, ENERGY_BULK_STONE_COOLING_BANK, pack).is_err()
    );
    assert_eq!(state, before);
    haul_bulk_stock(&reg, &mut state, source, bay);
    assert_eq!(
        state.inventory().get_stockpile(bay).unwrap().stored_mass(),
        Mass::from_milligrams(160_800_000)
    );
    let mut upgraded = state.clone();
    let direct = validate_assemble_energy_store(&reg, &state, ENERGY_BULK_STONE_COOLING_BANK, bay)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let base = validate_assemble_energy_store(
        &reg,
        &upgraded,
        ENERGY_COPPER_BANDED_STONE_THERMAL_SINK,
        bay,
    )
    .unwrap()
    .commit(&mut upgraded)
    .unwrap();
    assert_eq!(
        validate_upgrade_energy_store(&reg, &upgraded, base, ENERGY_BULK_STONE_COOLING_BANK, bay,)
            .unwrap()
            .commit(&mut upgraded)
            .unwrap(),
        base
    );
    for (game, store) in [(&state, direct), (&upgraded, base)] {
        let record = game.energy().get_store(store).unwrap();
        assert_eq!(record.definition(), ENERGY_BULK_STONE_COOLING_BANK);
        assert_eq!(record.stored(), Energy::ZERO);
        assert_eq!(record.embodied_mass(), Mass::from_milligrams(160_800_000));
        for pile in [bay, pack] {
            assert_eq!(
                game.inventory().get_stockpile(pile).unwrap().stored_mass(),
                Mass::ZERO
            );
        }
        assert_eq!(calculate_matter_accounting(game).unwrap().total(), matter);
        assert_eq!(validate_loaded_state(&reg, game), Ok(()));
        let encoded = serde_json::to_vec(&SaveEnvelope::new(&reg, game)).unwrap();
        assert_eq!(
            serde_json::from_slice::<LoadedSaveEnvelope>(&encoded)
                .unwrap()
                .into_state(&reg)
                .unwrap(),
            *game
        );
    }
}
