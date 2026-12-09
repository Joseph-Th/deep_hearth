//! Built gravity channels require real material, continuous geometry and a clear outlet.

use super::*;
use crate::content::{BLOCK_STATE_STONE, BasicStructuralMember, FORM_FIRED_CROCK, MATERIAL_CLAY};
use crate::core::quantity::Mass;
use crate::energy::calculate_explicit_energy_accounting;
use crate::fluid::{WATER_JAR_BODY_MASS, WaterJarAction, validate_water_jar_action};
use crate::inventory::deposit_lot_for_test;
use crate::logistics::project_player_inventory;
use crate::material::CommodityKey;
use crate::matter::calculate_matter_accounting;
use crate::simulation::{advance_control_tick, validate_start_player_member_at};
use crate::structural::StructuralLifecycle;
use crate::world::{
    BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
    validate_generate_chunk,
};

#[test]
fn built_copper_channel_delivers_to_lower_vessel_and_rejects_a_broken_route() {
    let registries = build_registries();
    let mut state = AppState::new();
    validate_generate_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(0xF17D_F10D_2026),
        ChunkCoord::new(0, 0),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let upper = VoxelCoord::new(8, 40, 8);
    let lower = VoxelCoord::new(11, 39, 8);
    let lip = VoxelCoord::new(11, 40, 8);
    let members = [VoxelCoord::new(9, 40, 8), VoxelCoord::new(10, 40, 8)];
    for x in 8..=11 {
        let floor = if x == 11 { 38 } else { 39 };
        set_generated_block_for_test(
            registries.world(),
            &mut state,
            VoxelCoord::new(x, floor, 8),
            BLOCK_STATE_STONE,
        );
        for y in floor + 1..=42 {
            set_generated_block_for_test(
                registries.world(),
                &mut state,
                VoxelCoord::new(x, y, 8),
                BlockStateId::AIR,
            );
        }
    }
    let spring = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(1_000_000),
        FLUID_WATER,
        Volume::from_microliters(750_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let dest = add_fluid_store(&mut state, Volume::from_microliters(500_000)).unwrap();
    for (store, pos) in [(spring, upper), (dest, lower)] {
        validate_place_fluid_store(&state, store, pos)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    let pack = validate_admit_player(&registries, &state, upper)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let channel = BasicStructuralMember::Channel;
    let mass = channel.required_mass(registries.materials()).unwrap();
    assert_eq!(mass, Mass::from_milligrams(448_000));
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
            WATER_JAR_BODY_MASS,
        ),
        (channel.commodity(), Mass::from_milligrams(896_000)),
    ] {
        deposit_lot_for_test(
            &registries,
            &mut state,
            pack,
            commodity,
            mass,
            ROOM_TEMPERATURE,
        )
        .unwrap();
    }

    let matter = calculate_matter_accounting(&state).unwrap().total();
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let jar = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, spring, jar)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(jar))
        .unwrap()
        .commit(&mut state)
        .unwrap();

    for position in members {
        assert!(
            player_fluid_transfer_routes(&registries, &state)
                .unwrap()
                .iter()
                .all(|r| r.route() != PlayerFluidTransferRoute::ChannelDown)
        );
        let inventory = project_player_inventory(&registries, &state).unwrap();
        let stock = inventory
            .carried()
            .stacks()
            .iter()
            .find(|stack| stack.commodity() == channel.commodity())
            .unwrap();
        let _ = validate_start_player_member_at(&registries, &state, stock, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
        for _ in 0..20_000 {
            if state.player_work().active().is_none() {
                break;
            }
            let _ = advance_control_tick(&registries, &mut state).unwrap();
        }
        assert!(state.player_work().active().is_none());
        let record = state
            .structures()
            .elements()
            .find(|record| record.bounds().min() == position)
            .unwrap();
        assert_eq!(record.lifecycle(), StructuralLifecycle::Active);
        assert_eq!(record.embodied_mass(), mass);
    }
    let before = state.clone();
    let route = player_fluid_transfer_routes(&registries, &state)
        .unwrap()
        .into_iter()
        .find(|route| route.route() == PlayerFluidTransferRoute::ChannelDown)
        .unwrap();
    assert_eq!((route.source(), route.destination()), (jar, dest));
    assert_eq!(state, before);
    let stale = route.validate(&registries, &state, None).unwrap();
    let mut blocked = state.clone();
    set_generated_block_for_test(registries.world(), &mut blocked, lip, BLOCK_STATE_STONE);
    let blocked_before = blocked.clone();
    assert_eq!(
        route.validate(&registries, &blocked, None).err(),
        Some(FluidTransferError::InvalidChannelRoute { destination: dest })
    );
    assert!(stale.commit(&mut blocked).is_err());
    assert_eq!(blocked, blocked_before);
    assert!(
        player_fluid_transfer_routes(&registries, &blocked)
            .unwrap()
            .iter()
            .all(|r| r.route() != PlayerFluidTransferRoute::ChannelDown)
    );

    let energy = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .total()
        .unwrap();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    for branch in [&mut state, &mut replay] {
        let plan = route.validate(&registries, branch, None).unwrap();
        assert_eq!(plan.volume(), Volume::from_microliters(500_000));
        let _ = plan.commit(branch).unwrap();
    }
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(jar).unwrap().stored_volume(),
        Volume::from_microliters(250_000)
    );
    assert_eq!(
        state.fluid().get_store(dest).unwrap().stored_volume(),
        Volume::from_microliters(500_000)
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .total()
            .unwrap(),
        energy
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
