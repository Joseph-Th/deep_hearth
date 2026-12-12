//! Euclidean acceleration-limit contracts for non-axis-aligned direct movement.

use super::*;
use crate::content::build_registries;

#[test]
fn near_axis_acceleration_does_not_exceed_authored_magnitude() {
    let registries = build_registries();
    let locomotion = registries.survival().physiology().locomotion();
    let maximum = horizontal_acceleration_velocity_delta(locomotion)
        .unwrap_or_else(|error| panic!("authored acceleration invalid: {error}"));

    // The norm is just over the limit even though integer sqrt rounds down to it.
    for (x, z) in [(maximum, 1), (-maximum, 1), (1, maximum), (1, -maximum)] {
        let result = accelerate_horizontal_velocity(
            HorizontalVelocity::ZERO,
            HorizontalVelocity::new(x, z),
            locomotion,
            GroundTraction::Firm,
        )
        .unwrap_or_else(|error| panic!("near-axis acceleration failed: {error}"));
        let dx = i128::from(result.x_nanometers_per_second());
        let dz = i128::from(result.z_nanometers_per_second());
        assert!(dx * dx + dz * dz <= i128::from(maximum) * i128::from(maximum));
    }
}

#[test]
fn traction_bounds_acceleration_and_braking_in_every_direction() {
    let registries = build_registries();
    let locomotion = registries.survival().physiology().locomotion();
    let base = horizontal_acceleration_velocity_delta(locomotion).unwrap();
    for traction in [
        GroundTraction::Firm,
        GroundTraction::WetSoil,
        GroundTraction::SoakedSoil,
        GroundTraction::Snow,
    ] {
        let cap =
            i64::try_from(i128::from(base) * i128::from(traction.acceleration_ppm()) / 1_000_000)
                .unwrap();
        let east = HorizontalVelocity::new(5 * base, 0);
        assert_eq!(
            accelerate_horizontal_velocity(HorizontalVelocity::ZERO, east, locomotion, traction)
                .unwrap(),
            HorizontalVelocity::new(cap, 0)
        );
        assert_eq!(
            accelerate_horizontal_velocity(east, HorizontalVelocity::ZERO, locomotion, traction)
                .unwrap(),
            HorizontalVelocity::new(5 * base - cap, 0)
        );
        let diagonal = accelerate_horizontal_velocity(
            HorizontalVelocity::ZERO,
            HorizontalVelocity::new(5 * base, -5 * base),
            locomotion,
            traction,
        )
        .unwrap();
        let x = i128::from(diagonal.x_nanometers_per_second());
        let z = i128::from(diagonal.z_nanometers_per_second());
        assert!(x > 0 && z < 0 && x * x + z * z <= i128::from(cap).pow(2));
    }
}

#[test]
fn weather_traction_uses_fixed_contact_and_sky_and_replays_real_control_ticks() {
    use crate::content::{BLOCK_STATE_SOIL, BLOCK_STATE_STONE};
    use crate::core::state::apply_clock_advance;
    use crate::core::time::SimulationTick;
    use crate::matter::calculate_matter_accounting;
    use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
    use crate::player::validate_admit_player;
    use crate::simulation::{PlayerDirectControlInput, advance_control_tick_with_direct_input};
    use crate::spatial::VerticalVelocity;
    use crate::world::{
        BlockStateId, ChunkCoord, WorldGenerationSeed, set_generated_block_for_test,
        validate_generate_chunk,
    };

    let registries = build_registries();
    let seed = WorldGenerationSeed::new(41);
    let origin = VoxelCoord::new(5, 30, 5);
    let mut initial = AppState::new();
    validate_generate_chunk(
        &registries,
        &initial,
        seed,
        ChunkCoord::containing(origin),
        BLOCK_STATE_STONE,
    )
    .unwrap()
    .commit(&mut initial)
    .unwrap();
    // Isolate a flat controlled test track from natural terrain. Actual weather
    // still comes from the persisted seed and calendar, not a fixture override.
    for x in 2..=12 {
        for z in 3..=7 {
            set_generated_block_for_test(
                registries.world(),
                &mut initial,
                VoxelCoord::new(x, 29, z),
                BLOCK_STATE_SOIL,
            );
        }
    }
    validate_admit_player(&registries, &initial, origin)
        .unwrap()
        .commit(&mut initial)
        .unwrap();
    let locomotion = registries.survival().physiology().locomotion();
    let base = horizontal_acceleration_velocity_delta(locomotion).unwrap();
    let calendar = registries.core().calendar();
    let sprint = PlayerDirectControlInput::new(
        PlayerControlInput::new(HorizontalControlInput::new(1_000_000, 0).unwrap())
            .with_sprint(true),
    );
    let tick = |state: &mut AppState, input| {
        let _ = advance_control_tick_with_direct_input(&registries, state, input).unwrap();
    };
    for (weather, expected) in [
        (Precipitation::Dry, GroundTraction::Firm),
        (Precipitation::Rain, GroundTraction::WetSoil),
        (Precipitation::Downpour, GroundTraction::SoakedSoil),
        (Precipitation::Snow, GroundTraction::Snow),
    ] {
        let at = (0..calendar.ticks_per_day() * 360)
            .step_by(crate::world::WEATHER_FRONT_TICKS as usize)
            .map(SimulationTick::new)
            .find(|at| {
                weather_at(&registries, seed.value(), origin, *at).precipitation() == weather
            })
            .unwrap();
        let mut state = initial.clone();
        apply_clock_advance(&mut state, at);
        let before = state.clone();
        assert_eq!(
            assess_player_ground_traction(&registries, &state),
            Some(expected)
        );
        assert_eq!(state, before);
        let cap =
            i64::try_from(i128::from(base) * i128::from(expected.acceleration_ppm()) / 1_000_000)
                .unwrap();
        tick(&mut state, sprint);
        assert_eq!(
            state
                .logistics()
                .player()
                .unwrap()
                .body()
                .horizontal_velocity(),
            HorizontalVelocity::new(cap, 0)
        );
        tick(&mut state, sprint);
        let mut replay = serde_json::from_slice::<LoadedSaveEnvelope>(
            &serde_json::to_vec(&SaveEnvelope::new(&registries, &state)).unwrap(),
        )
        .unwrap()
        .into_state(&registries)
        .unwrap();
        assert_eq!(state, replay);
        let total = calculate_matter_accounting(&state).unwrap().total();
        let speed = state
            .logistics()
            .player()
            .unwrap()
            .body()
            .horizontal_velocity()
            .x_nanometers_per_second();
        for branch in [&mut state, &mut replay] {
            tick(branch, PlayerDirectControlInput::NEUTRAL);
            assert_eq!(
                branch
                    .logistics()
                    .player()
                    .unwrap()
                    .body()
                    .horizontal_velocity(),
                HorizontalVelocity::new((speed - cap).max(0), 0)
            );
            for _ in 0..30 {
                if branch
                    .logistics()
                    .player()
                    .unwrap()
                    .body()
                    .horizontal_velocity()
                    == HorizontalVelocity::ZERO
                {
                    break;
                }
                tick(branch, PlayerDirectControlInput::NEUTRAL);
            }
            assert_eq!(
                branch
                    .logistics()
                    .player()
                    .unwrap()
                    .body()
                    .horizontal_velocity(),
                HorizontalVelocity::ZERO
            );
            assert_eq!(calculate_matter_accounting(branch).unwrap().total(), total);
            assert_eq!(
                crate::core::state::validate_loaded_state(&registries, branch),
                Ok(())
            );
        }
        assert_eq!(state, replay);
        let mut sheltered = before.clone();
        set_generated_block_for_test(
            registries.world(),
            &mut sheltered,
            VoxelCoord::new(5, 32, 5),
            BLOCK_STATE_STONE,
        );
        assert_eq!(
            assess_player_ground_traction(&registries, &sheltered),
            Some(GroundTraction::Firm)
        );
        tick(&mut sheltered, sprint);
        assert_eq!(
            sheltered
                .logistics()
                .player()
                .unwrap()
                .body()
                .horizontal_velocity(),
            HorizontalVelocity::new(base, 0)
        );
        let mut stone = before.clone();
        set_generated_block_for_test(
            registries.world(),
            &mut stone,
            VoxelCoord::new(5, 29, 5),
            BLOCK_STATE_STONE,
        );
        assert_eq!(
            assess_player_ground_traction(&registries, &stone),
            Some(if weather == Precipitation::Snow {
                expected
            } else {
                GroundTraction::Firm
            })
        );
        // A body straddling a firm/soil boundary still contacts the soil.
        let body = stone.logistics().player().unwrap().body();
        let straddled = body.with_motion(
            WorldPoint::new(5_900_000_000, 30_000_000_000, 5_500_000_000),
            HorizontalVelocity::ZERO,
            VerticalVelocity::ZERO,
            body.stance(),
        );
        assert_eq!(
            ground_traction_at(&registries, &stone, straddled, locomotion),
            Some(expected)
        );
        let mut unsupported = before.clone();
        set_generated_block_for_test(
            registries.world(),
            &mut unsupported,
            VoxelCoord::new(5, 29, 5),
            BlockStateId::AIR,
        );
        assert_eq!(
            assess_player_ground_traction(&registries, &unsupported),
            None
        );
    }
}

#[test]
fn acceleration_keeps_exactly_reachable_vectors() {
    let registries = build_registries();
    let locomotion = registries.survival().physiology().locomotion();
    let maximum = horizontal_acceleration_velocity_delta(locomotion)
        .unwrap_or_else(|error| panic!("authored acceleration invalid: {error}"));
    let desired = HorizontalVelocity::new(maximum, 0);
    assert_eq!(
        accelerate_horizontal_velocity(
            HorizontalVelocity::ZERO,
            desired,
            locomotion,
            GroundTraction::Firm
        ),
        Ok(desired)
    );
}
