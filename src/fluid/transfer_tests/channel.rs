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

const UPPER: VoxelCoord = VoxelCoord::new(8, 40, 8);
const LOWER: VoxelCoord = VoxelCoord::new(11, 39, 8);
const LIP: VoxelCoord = VoxelCoord::new(11, 40, 8);
const MEMBERS: [VoxelCoord; 2] = [VoxelCoord::new(9, 40, 8), VoxelCoord::new(10, 40, 8)];

fn check_pointed_gate_control(
    registries: &Registries,
    initial: &AppState,
    gate: crate::structural::StructuralElementId,
    destination: FluidStoreId,
) {
    use crate::simulation::{
        PlayerDirectControlInput, SecondaryActionOutcome, SecondaryControlIntent,
        advance_control_tick_with_direct_input,
    };
    let mut state = initial.clone();
    let aim = crate::spatial::ViewDirection::new(600_000, -800_000, 0).unwrap();
    let press =
        PlayerDirectControlInput::NEUTRAL.with_secondary(SecondaryControlIntent::use_active(aim));
    let hold = PlayerDirectControlInput::NEUTRAL
        .with_secondary(SecondaryControlIntent::RepeatActive { direction: aim });
    let volume = state
        .fluid()
        .get_store(destination)
        .unwrap()
        .stored_volume();
    let outcome = advance_control_tick_with_direct_input(registries, &mut state, press).unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::ChannelGateChanged {
            element: gate,
            closed: true
        })
    );
    for _ in 1..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick_with_direct_input(registries, &mut state, hold).unwrap();
        assert_eq!(outcome.secondary_action(), None);
    }
    assert!(
        state
            .structures()
            .get_element(gate)
            .unwrap()
            .channel_gate_closed()
    );
    assert_eq!(
        state
            .fluid()
            .get_store(destination)
            .unwrap()
            .stored_volume(),
        volume
    );
    let outcome = advance_control_tick_with_direct_input(registries, &mut state, press).unwrap();
    assert_eq!(
        outcome.secondary_action(),
        Some(&SecondaryActionOutcome::ChannelGateChanged {
            element: gate,
            closed: false
        })
    );
    assert!(!crate::fluid::player_gravity_channel_feeds(registries, &state).is_empty());
}

pub(super) fn channel_world() -> (Registries, AppState) {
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
    (registries, state)
}

#[test]
fn built_copper_channel_delivers_to_lower_vessel_and_rejects_a_broken_route() {
    let (registries, mut state) = channel_world();
    let (upper, lower, lip, members) = (UPPER, LOWER, LIP, MEMBERS);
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
    let gate = state
        .structures()
        .elements()
        .find(|member| member.bounds().min() == MEMBERS[0])
        .unwrap()
        .id();
    let mut gated = state.clone();
    let stale_pour = route.validate(&registries, &gated, None).unwrap();
    crate::structural::validate_channel_gate_change(&registries, &gated, gate, true)
        .unwrap()
        .commit(&mut gated)
        .unwrap();
    let gated_before = gated.clone();
    assert_eq!(
        route.validate(&registries, &gated, None).err(),
        Some(FluidTransferError::InvalidChannelRoute { destination: dest })
    );
    assert!(stale_pour.commit(&mut gated).is_err());
    assert_eq!(gated, gated_before);
    crate::structural::validate_channel_gate_change(&registries, &gated, gate, false)
        .unwrap()
        .commit(&mut gated)
        .unwrap();
    assert!(route.validate(&registries, &gated, None).is_ok());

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

pub(super) fn stationary_reservoir(
    registries: &Registries,
    state: &mut AppState,
    position: VoxelCoord,
    microliters: u64,
) -> FluidStoreId {
    let id = add_fluid_store_with_contents_for_fixture(
        registries,
        state,
        Volume::from_microliters(1_000_000),
        FLUID_WATER,
        Volume::from_microliters(microliters),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    validate_place_fluid_store(state, id, position)
        .unwrap()
        .commit(state)
        .unwrap();
    id
}

// This basin and both terraces were reached in the ordinary seed-24318
// dry-scrub expedition. No synthetic terrain or water body is needed.
pub(super) const IRRIGATION_BASIN: VoxelCoord = VoxelCoord::new(-138, -5, 170);
pub(super) const IRRIGATION_INLET: VoxelCoord = VoxelCoord::new(-138, -4, 172);
pub(super) const IRRIGATION_CHANNEL: VoxelCoord = VoxelCoord::new(-138, -4, 171);
pub(super) const IRRIGATION_PUMP: VoxelCoord = VoxelCoord::new(-138, -6, 169);

pub(super) fn irrigation_world() -> (Registries, AppState, FluidStoreId) {
    let registries = build_registries();
    let mut state = AppState::new();
    crate::world::validate_generate_natural_chunk(
        &registries,
        &state,
        WorldGenerationSeed::new(24318),
        ChunkCoord::containing(IRRIGATION_BASIN),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut state)
    .unwrap();
    let basin = state
        .logistics()
        .fluid_stores_at(IRRIGATION_BASIN)
        .find(|id| state.fluid().is_natural_spring(*id))
        .unwrap();
    (registries, state, basin)
}

pub(super) fn take_irrigation_water(
    registries: &Registries,
    state: &mut AppState,
    basin: FluidStoreId,
    pack: crate::inventory::StockpileId,
    destination: VoxelCoord,
) -> FluidStoreId {
    use crate::logistics::relocate_player_for_test;
    relocate_player_for_test(state, IRRIGATION_BASIN);
    deposit_lot_for_test(
        registries,
        state,
        pack,
        CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
        WATER_JAR_BODY_MASS,
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let jar = validate_water_jar_action(registries, state, WaterJarAction::Create)
        .unwrap()
        .commit(state)
        .unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        registries,
        state,
        basin,
        jar,
        Volume::from_microliters(14_877),
    )
    .unwrap()
    .commit(state)
    .unwrap();
    validate_water_jar_action(registries, state, WaterJarAction::Pickup(jar))
        .unwrap()
        .commit(state)
        .unwrap();
    relocate_player_for_test(state, destination);
    validate_water_jar_action(registries, state, WaterJarAction::Drop)
        .unwrap()
        .commit(state)
        .unwrap();
    jar
}

#[test]
fn natural_basin_accepts_built_gravity_channel_and_gate_stops_irrigation() {
    use crate::fluid::{
        GravityChannelFeed, IncomingWaterFeed, player_gravity_channel_feeds,
        player_incoming_water_feeds, player_water_collection_status,
    };
    use crate::logistics::relocate_player_for_test;
    use crate::structural::validate_channel_gate_change;
    let (registries, mut state, basin) = irrigation_world();
    let pack = validate_admit_player(&registries, &state, IRRIGATION_INLET)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let channel = BasicStructuralMember::Channel;
    deposit_lot_for_test(
        &registries,
        &mut state,
        pack,
        channel.commodity(),
        Mass::from_milligrams(448_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let inventory = project_player_inventory(&registries, &state).unwrap();
    let stack = inventory
        .carried()
        .stacks()
        .iter()
        .find(|stack| stack.commodity() == channel.commodity())
        .unwrap();
    validate_start_player_member_at(&registries, &state, stack, IRRIGATION_CHANNEL)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for _ in 0..300 {
        if state.player_work().active().is_none() {
            break;
        }
        assert!(next_channel_tick(&registries, &mut state).is_empty());
    }
    assert!(state.player_work().active().is_none());
    let gate = state
        .structures()
        .elements()
        .find(|member| member.bounds().min() == IRRIGATION_CHANNEL)
        .unwrap()
        .id();
    let source = take_irrigation_water(&registries, &mut state, basin, pack, IRRIGATION_INLET);
    let initial = state.clone();
    let expected = GravityChannelFeed {
        source,
        destination: basin,
        volume: Volume::from_microliters(10_000),
    };
    assert_eq!(
        player_gravity_channel_feeds(&registries, &state),
        vec![expected]
    );
    assert!(player_incoming_water_feeds(&registries, &state, basin).is_empty());
    assert_eq!(state, initial);
    relocate_player_for_test(&mut state, IRRIGATION_BASIN);
    let before = state.clone();
    assert_eq!(
        player_incoming_water_feeds(&registries, &state, basin),
        vec![IncomingWaterFeed::Gravity(expected)]
    );
    let status = player_water_collection_status(&registries, &state, basin).unwrap();
    assert!(status.natural_basin && status.connected);
    assert_eq!(state, before);
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let thermal = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(
        &serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap(),
    )
    .unwrap()
    .into_state(&registries)
    .unwrap();
    assert_eq!(next_channel_tick(&registries, &mut state), vec![expected]);
    assert_eq!(next_channel_tick(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(basin).unwrap().stored_volume(),
        status.stored.checked_add(expected.volume).unwrap()
    );
    relocate_player_for_test(&mut state, IRRIGATION_INLET);
    validate_channel_gate_change(&registries, &state, gate, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(next_channel_tick(&registries, &mut state).is_empty());
    assert_eq!(
        state.fluid().get_store(source).unwrap().stored_volume(),
        Volume::from_microliters(4_877)
    );
    validate_channel_gate_change(&registries, &state, gate, false)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(
        next_channel_tick(&registries, &mut state),
        vec![GravityChannelFeed {
            volume: Volume::from_microliters(4_877),
            ..expected
        }]
    );
    assert!(next_channel_tick(&registries, &mut state).is_empty());
    assert_eq!(
        state.fluid().get_store(source).unwrap().stored_volume(),
        Volume::ZERO
    );
    assert_eq!(
        state.fluid().get_store(basin).unwrap().stored_volume(),
        status
            .stored
            .checked_add(Volume::from_microliters(14_877))
            .unwrap()
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        thermal
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}

fn next_channel_tick(
    registries: &Registries,
    state: &mut AppState,
) -> Vec<crate::fluid::GravityChannelFeed> {
    for _ in 0..crate::core::time::CONTROL_TICKS_PER_SIMULATION_TICK {
        let outcome = advance_control_tick(registries, state).unwrap();
        if let Some(slow) = outcome.simulation() {
            return slow.gravity_channel_feeds().to_vec();
        }
    }
    panic!("control interval did not reach simulation boundary");
}

#[test]
fn stationary_jars_feed_automatically_until_full_and_disconnect_when_lifted() {
    use crate::fluid::{
        GravityChannelFeed, IncomingWaterFeed, player_gravity_channel_feeds,
        player_incoming_water_feeds,
    };
    use crate::logistics::relocate_player_for_test;

    let (registries, mut state) = channel_world();
    let inlet_reservoir = stationary_reservoir(&registries, &mut state, UPPER, 750_000);
    let outlet_reservoir = stationary_reservoir(&registries, &mut state, LOWER, 985_123);
    let pack = validate_admit_player(&registries, &state, LOWER)
        .unwrap()
        .commit(&mut state)
        .unwrap()
        .carried_stockpile();
    let channel = BasicStructuralMember::Channel;
    for (commodity, mass) in [
        (
            CommodityKey::new(MATERIAL_CLAY, FORM_FIRED_CROCK),
            Mass::from_milligrams(3_200_000),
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
    let dest = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, outlet_reservoir, dest)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, UPPER);
    let source = validate_water_jar_action(&registries, &state, WaterJarAction::Create)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    for position in MEMBERS {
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
        for _ in 0..300 {
            if state.player_work().active().is_none() {
                break;
            }
            assert!(next_channel_tick(&registries, &mut state).is_empty());
        }
        assert!(state.player_work().active().is_none());
    }
    let _ = validate_fill_fluid_between_local_stores(&registries, &state, inlet_reservoir, source)
        .unwrap()
        .commit(&mut state)
        .unwrap();

    let initial = state.clone();
    let expected = GravityChannelFeed {
        source,
        destination: dest,
        volume: Volume::from_microliters(10_000),
    };
    assert_eq!(
        player_gravity_channel_feeds(&registries, &state),
        vec![expected]
    );
    assert_eq!(initial, state);
    assert!(player_incoming_water_feeds(&registries, &state, dest).is_empty());
    let mut at_receiver = state.clone();
    relocate_player_for_test(&mut at_receiver, LOWER);
    let before = at_receiver.clone();
    assert_eq!(
        player_incoming_water_feeds(&registries, &at_receiver, dest),
        vec![IncomingWaterFeed::Gravity(expected)]
    );
    assert_eq!(before, at_receiver);
    let water = calculate_fluid_volume_accounting(&state).unwrap();
    let energy = calculate_explicit_energy_accounting(&registries, &state)
        .unwrap()
        .fluid_material_thermal();
    let bytes = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(&bytes)
        .unwrap()
        .into_state(&registries)
        .unwrap();

    assert_eq!(next_channel_tick(&registries, &mut state), vec![expected]);
    assert_eq!(next_channel_tick(&registries, &mut replay), vec![expected]);
    assert_eq!(state, replay);
    assert_eq!(
        state.fluid().get_store(dest).unwrap().stored_volume(),
        Volume::from_microliters(995_123)
    );

    // Close and reopen without moving either vessel or changing the channel's matter.
    use crate::structural::{MemberControlError, validate_channel_gate_change};
    let gate = state
        .structures()
        .elements()
        .find(|member| member.bounds().min() == MEMBERS[0])
        .unwrap()
        .id();
    check_pointed_gate_control(&registries, &state, gate, dest);
    let matter = calculate_matter_accounting(&state).unwrap().total();
    let revision = state.structures().revision();
    let stale_close = validate_channel_gate_change(&registries, &state, gate, true).unwrap();
    validate_channel_gate_change(&registries, &state, gate, true)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert_eq!(state.structures().revision(), revision + 1);
    assert_eq!(
        stale_close.commit(&mut state),
        Err(MemberControlError::Stale)
    );
    assert_eq!(
        validate_channel_gate_change(&registries, &state, gate, true).err(),
        Some(MemberControlError::Unchanged)
    );
    assert!(player_gravity_channel_feeds(&registries, &state).is_empty());
    let closed_save = serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap();
    let mut closed_replay = serde_json::from_slice::<LoadedSaveEnvelope>(&closed_save)
        .unwrap()
        .into_state(&registries)
        .unwrap();
    assert!(
        closed_replay
            .structures()
            .get_element(gate)
            .unwrap()
            .channel_gate_closed()
    );
    assert!(next_channel_tick(&registries, &mut state).is_empty());
    assert!(next_channel_tick(&registries, &mut closed_replay).is_empty());
    assert_eq!(state, closed_replay);
    assert_eq!(
        state.fluid().get_store(dest).unwrap().stored_volume(),
        Volume::from_microliters(995_123)
    );
    for branch in [&mut state, &mut closed_replay] {
        validate_channel_gate_change(&registries, branch, gate, false)
            .unwrap()
            .commit(branch)
            .unwrap();
        assert_eq!(
            player_gravity_channel_feeds(&registries, branch)[0].volume,
            Volume::from_microliters(4_877)
        );
    }
    assert_eq!(state, closed_replay);
    assert_eq!(calculate_matter_accounting(&state).unwrap().total(), matter);

    let mut obstructed = state.clone();
    set_generated_block_for_test(registries.world(), &mut obstructed, LIP, BLOCK_STATE_STONE);
    assert!(next_channel_tick(&registries, &mut obstructed).is_empty());
    assert_eq!(
        obstructed.fluid().get_store(dest).unwrap().stored_volume(),
        Volume::from_microliters(995_123)
    );

    validate_water_jar_action(&registries, &state, WaterJarAction::Pickup(source))
        .unwrap()
        .commit(&mut state)
        .unwrap();
    assert!(player_gravity_channel_feeds(&registries, &state).is_empty());
    assert!(next_channel_tick(&registries, &mut state).is_empty());
    validate_water_jar_action(&registries, &state, WaterJarAction::Drop)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    relocate_player_for_test(&mut state, LOWER);
    assert!(player_gravity_channel_feeds(&registries, &state).is_empty());
    assert_eq!(
        next_channel_tick(&registries, &mut state),
        vec![GravityChannelFeed {
            volume: Volume::from_microliters(4_877),
            ..expected
        }]
    );
    assert!(next_channel_tick(&registries, &mut state).is_empty());
    assert_eq!(
        state.fluid().get_store(dest).unwrap().stored_volume(),
        Volume::from_microliters(1_000_000)
    );
    assert_eq!(
        state.fluid().get_store(source).unwrap().stored_volume(),
        Volume::from_microliters(735_123)
    );
    assert_eq!(calculate_fluid_volume_accounting(&state).unwrap(), water);
    assert_eq!(
        calculate_explicit_energy_accounting(&registries, &state)
            .unwrap()
            .fluid_material_thermal(),
        energy
    );
    assert_eq!(validate_loaded_state(&registries, &state), Ok(()));
}
