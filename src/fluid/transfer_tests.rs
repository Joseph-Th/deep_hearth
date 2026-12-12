//! Exact local water custody, stale authorization, and conservation.

#[path = "transfer_tests/authorization.rs"]
mod authorization;

#[path = "transfer_tests/thermal.rs"]
mod thermal;

#[path = "transfer_tests/gravity.rs"]
mod gravity;

#[path = "transfer_tests/gravity_capacity.rs"]
mod gravity_capacity;

#[path = "transfer_tests/terrain.rs"]
mod terrain;

#[path = "transfer_tests/channel.rs"]
mod channel;

#[path = "transfer_tests/pump.rs"]
mod pump;

#[path = "transfer_tests/catalog.rs"]
mod catalog;

#[path = "transfer_tests/molten.rs"]
mod molten;

#[path = "transfer_tests/diagnostics.rs"]
mod diagnostics;

use super::*;
use crate::content::{FLUID_WATER, build_registries};
use crate::core::state::{AppState, validate_loaded_state};
use crate::fluid::{
    add_fluid_store, add_fluid_store_with_contents_for_fixture, calculate_fluid_volume_accounting,
};
use crate::logistics::validate_place_fluid_store;
use crate::persistence::{LoadedSaveEnvelope, SaveEnvelope};
use crate::player::validate_admit_player;
use crate::spatial::VoxelCoord;

const POSITION: VoxelCoord = VoxelCoord::new(0, 0, 0);
const ROOM_TEMPERATURE: Temperature = Temperature::from_millikelvin(293_150);

struct Fixture {
    registries: Registries,
    state: AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
}

fn fixture(destination_contents: Option<(Volume, Temperature)>) -> Fixture {
    fixture_at(destination_contents, POSITION)
}

fn fixture_at(
    destination_contents: Option<(Volume, Temperature)>,
    destination_position: VoxelCoord,
) -> Fixture {
    let registries = build_registries();
    let mut state = AppState::new();
    let source = add_fluid_store_with_contents_for_fixture(
        &registries,
        &mut state,
        Volume::from_microliters(2_000_000),
        FLUID_WATER,
        Volume::from_microliters(1_000_000),
        ROOM_TEMPERATURE,
    )
    .unwrap();
    let destination = match destination_contents {
        Some((volume, temperature)) => add_fluid_store_with_contents_for_fixture(
            &registries,
            &mut state,
            Volume::from_microliters(1_000_000),
            FLUID_WATER,
            volume,
            temperature,
        )
        .unwrap(),
        None => add_fluid_store(&mut state, Volume::from_microliters(1_000_000)).unwrap(),
    };
    for (store, position) in [(source, POSITION), (destination, destination_position)] {
        validate_place_fluid_store(&state, store, position)
            .unwrap()
            .commit(&mut state)
            .unwrap();
    }
    validate_admit_player(&registries, &state, POSITION)
        .unwrap()
        .commit(&mut state)
        .unwrap();
    Fixture {
        registries,
        state,
        source,
        destination,
    }
}

#[test]
fn local_fill_matches_exact_capacity_and_source_limited_transfers() {
    let mut test = fixture(Some((Volume::from_microliters(123_456), ROOM_TEMPERATURE)));
    let mut exact = test.state.clone();
    let conserved = calculate_fluid_volume_accounting(&test.state).unwrap();
    let fill = validate_fill_fluid_between_local_stores(
        &test.registries,
        &test.state,
        test.source,
        test.destination,
    )
    .unwrap();
    assert_eq!(fill.volume(), Volume::from_microliters(876_544));
    let _ = fill.commit(&mut test.state).unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &test.registries,
        &exact,
        test.source,
        test.destination,
        Volume::from_microliters(876_544),
    )
    .unwrap()
    .commit(&mut exact)
    .unwrap();
    assert_eq!(test.state, exact);
    assert!(matches!(
        validate_fill_fluid_between_local_stores(&test.registries, &test.state, test.source, test.destination),
        Err(FluidTransferError::InsufficientCapacity { available, .. }) if available.is_zero()
    ));
    assert_eq!(test.state, exact);
    let fill = validate_fill_fluid_between_local_stores(
        &test.registries,
        &test.state,
        test.destination,
        test.source,
    )
    .unwrap();
    assert_eq!(fill.volume(), Volume::from_microliters(1_000_000));
    let _ = fill.commit(&mut test.state).unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &test.registries,
        &exact,
        test.destination,
        test.source,
        Volume::from_microliters(1_000_000),
    )
    .unwrap()
    .commit(&mut exact)
    .unwrap();
    assert_eq!(test.state, exact);
    assert_eq!(
        calculate_fluid_volume_accounting(&test.state).unwrap(),
        conserved
    );
    assert!(matches!(
        validate_fill_fluid_between_local_stores(
            &test.registries,
            &test.state,
            test.destination,
            test.source
        ),
        Err(FluidTransferError::EmptySource { .. })
    ));
    assert_eq!(test.state, exact);
    assert_eq!(validate_loaded_state(&test.registries, &test.state), Ok(()));
}

#[test]
fn local_fill_does_not_round_unrepresentable_equilibrium() {
    let test = fixture(Some((
        Volume::from_microliters(123_456),
        Temperature::from_millikelvin(293_151),
    )));
    let before = test.state.clone();
    let actual = validate_fill_fluid_between_local_stores(
        &test.registries,
        &test.state,
        test.source,
        test.destination,
    )
    .unwrap_err();
    let exact = validate_transfer_fluid_between_local_stores(
        &test.registries,
        &test.state,
        test.source,
        test.destination,
        Volume::from_microliters(876_544),
    )
    .unwrap_err();
    assert!(matches!(
        actual,
        FluidTransferError::UnrepresentableEquilibriumTemperature { .. }
    ));
    assert_eq!(actual, exact);
    assert_eq!(
        suggest_exact_local_pour(
            &test.registries,
            &test.state,
            test.source,
            test.destination,
            Volume::from_microliters(876_544)
        ),
        None
    );
    assert_eq!(test.state, before);
}

#[test]
fn exact_pour_suggestion_preserves_heat_and_does_not_commit() {
    let mut test = fixture(Some((
        Volume::from_microliters(10),
        Temperature::from_millikelvin(303_150),
    )));
    let before = test.state.clone();
    let requested = Volume::from_microliters(9);
    assert!(matches!(
        validate_transfer_fluid_between_local_stores(
            &test.registries,
            &test.state,
            test.source,
            test.destination,
            requested
        ),
        Err(FluidTransferError::UnrepresentableEquilibriumTemperature { .. })
    ));
    let suggested = suggest_exact_local_pour(
        &test.registries,
        &test.state,
        test.source,
        test.destination,
        requested,
    )
    .unwrap();
    assert_eq!(suggested, Volume::from_microliters(6));
    assert_eq!(test.state, before);
    let total = calculate_fluid_volume_accounting(&test.state).unwrap();
    let _ = validate_transfer_fluid_between_local_stores(
        &test.registries,
        &test.state,
        test.source,
        test.destination,
        suggested,
    )
    .unwrap()
    .commit(&mut test.state)
    .unwrap();
    let destination = test
        .state
        .fluid()
        .get_store(test.destination)
        .unwrap()
        .contents()
        .unwrap();
    assert_eq!(destination.volume(), Volume::from_microliters(16));
    assert_eq!(
        destination.temperature(),
        Temperature::from_millikelvin(299_400)
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&test.state).unwrap(),
        total
    );
    assert_eq!(validate_loaded_state(&test.registries, &test.state), Ok(()));
    let remote = fixture_at(
        Some((
            Volume::from_microliters(10),
            Temperature::from_millikelvin(303_150),
        )),
        VoxelCoord::new(1, 0, 0),
    );
    assert_eq!(
        suggest_exact_local_pour(
            &remote.registries,
            &remote.state,
            remote.source,
            remote.destination,
            requested
        ),
        None
    );
}

#[test]
fn stored_fluid_contents_and_support_fields_are_required_on_load() {
    let fixture = fixture(None);
    let saved =
        serde_json::to_value(SaveEnvelope::new(&fixture.registries, &fixture.state)).unwrap();
    assert_eq!(
        serde_json::from_value::<LoadedSaveEnvelope>(saved.clone())
            .unwrap()
            .into_state(&fixture.registries)
            .unwrap(),
        fixture.state
    );
    for store in [fixture.source, fixture.destination] {
        for field in ["contents", "supported_by", "jar_body"] {
            let mut incomplete = saved.clone();
            assert!(
                incomplete["state"]["systems"]["fluid"]["records"][store.value().to_string()]
                    .as_object_mut()
                    .unwrap()
                    .remove(field)
                    .is_some()
            );
            assert!(
                serde_json::from_value::<LoadedSaveEnvelope>(incomplete).is_err(),
                "missing {field} must not silently empty or detach fluid store {}",
                store.value()
            );
        }
    }
}

#[test]
fn same_voxel_decant_and_merge_preserve_water_temperature_volume_and_save_continuation() {
    let mut fixture = fixture(None);
    let baseline = calculate_fluid_volume_accounting(&fixture.state).unwrap();
    let revision_before = fixture.state.fluid().revision();
    let first = validate_transfer_fluid_between_local_stores(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(400_000),
    )
    .unwrap();
    assert_eq!(first.volume().microliters(), 400_000);
    let outcome = first.commit(&mut fixture.state).unwrap();
    assert!(outcome.structural_analysis().is_none());
    assert_eq!(fixture.state.fluid().revision(), revision_before + 1);
    let moved = fixture
        .state
        .fluid()
        .get_store(fixture.destination)
        .unwrap()
        .contents()
        .unwrap();
    assert_eq!(moved.fluid(), FLUID_WATER);
    assert_eq!(moved.temperature(), ROOM_TEMPERATURE);
    assert_eq!(moved.volume().microliters(), 400_000);
    assert_eq!(
        fixture
            .state
            .fluid()
            .get_store(fixture.source)
            .unwrap()
            .stored_volume()
            .microliters(),
        600_000
    );

    let second = validate_transfer_fluid_between_local_stores(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(600_000),
    )
    .unwrap();
    let saved =
        serde_json::to_vec(&SaveEnvelope::new(&fixture.registries, &fixture.state)).unwrap();
    let mut loaded = serde_json::from_slice::<LoadedSaveEnvelope>(&saved)
        .unwrap()
        .into_state(&fixture.registries)
        .unwrap();
    let loaded_token = validate_transfer_fluid_between_local_stores(
        &fixture.registries,
        &loaded,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(600_000),
    )
    .unwrap();
    let _ = second.commit(&mut fixture.state).unwrap();
    let _ = loaded_token.commit(&mut loaded).unwrap();
    assert_eq!(fixture.state, loaded);
    assert_eq!(
        fixture
            .state
            .fluid()
            .get_store(fixture.source)
            .unwrap()
            .contents(),
        None
    );
    assert_eq!(
        fixture
            .state
            .fluid()
            .get_store(fixture.destination)
            .unwrap()
            .stored_volume()
            .microliters(),
        1_000_000
    );
    assert_eq!(
        calculate_fluid_volume_accounting(&fixture.state).unwrap(),
        baseline
    );
    assert_eq!(
        validate_loaded_state(&fixture.registries, &fixture.state),
        Ok(())
    );
}

#[test]
fn local_decant_rejects_unrepresentable_heat_and_insufficient_volume_or_capacity() {
    let regular = fixture(Some((Volume::from_microliters(200_000), ROOM_TEMPERATURE)));
    let before = regular.state.clone();
    let decant = |volume| {
        validate_transfer_fluid_between_local_stores(
            &regular.registries,
            &regular.state,
            regular.source,
            regular.destination,
            Volume::from_microliters(volume),
        )
        .err()
    };
    assert_eq!(decant(0), Some(FluidTransferError::ZeroVolume));
    assert_eq!(
        decant(1_000_001),
        Some(FluidTransferError::InsufficientVolume {
            available: Volume::from_microliters(1_000_000),
            requested: Volume::from_microliters(1_000_001),
        })
    );
    assert_eq!(
        decant(900_000),
        Some(FluidTransferError::InsufficientCapacity {
            available: Volume::from_microliters(800_000),
            requested: Volume::from_microliters(900_000),
        })
    );
    assert_eq!(
        validate_transfer_fluid_between_local_stores(
            &regular.registries,
            &regular.state,
            regular.source,
            regular.source,
            Volume::from_microliters(1),
        )
        .err(),
        Some(FluidTransferError::SameStore),
    );
    assert_eq!(regular.state, before);

    let different_temperature = Temperature::from_millikelvin(303_150);
    let hot = fixture(Some((Volume::from_microliters(10), different_temperature)));
    let hot_before = hot.state.clone();
    assert_eq!(
        validate_transfer_fluid_between_local_stores(
            &hot.registries,
            &hot.state,
            hot.source,
            hot.destination,
            Volume::from_microliters(1),
        )
        .err(),
        Some(FluidTransferError::UnrepresentableEquilibriumTemperature {
            weighted_millikelvin_microliters: 3_324_650,
            combined_volume: Volume::from_microliters(11),
        }),
    );
    assert_eq!(hot.state, hot_before);
}

#[test]
fn prevalidated_decant_rejects_stale_owner_revision_without_any_movement() {
    let mut fixture = fixture(None);
    let token = validate_transfer_fluid_between_local_stores(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(1),
    )
    .unwrap();
    let expected = fixture.state.fluid().revision();
    let _unrelated = add_fluid_store(&mut fixture.state, Volume::from_microliters(1)).unwrap();
    let actual = fixture.state.fluid().revision();
    let before = fixture.state.clone();
    assert_eq!(
        token.commit(&mut fixture.state),
        Err(FluidTransferCommitError::StaleFluidRevision { expected, actual })
    );
    assert_eq!(fixture.state, before);
}

#[test]
fn manual_decant_rejects_remote_stores_without_teleporting_water() {
    let fixture = fixture_at(None, VoxelCoord::new(1, 0, 0));
    let before = fixture.state.clone();
    assert_eq!(
        validate_transfer_fluid_between_local_stores(
            &fixture.registries,
            &fixture.state,
            fixture.source,
            fixture.destination,
            Volume::from_microliters(1),
        )
        .err(),
        Some(FluidTransferError::DestinationAccess(
            PlayerFluidStoreAccessError::RemoteKnownFluidStore {
                store: fixture.destination,
                store_position: VoxelCoord::new(1, 0, 0),
                player_position: POSITION,
            }
        ))
    );
    assert_eq!(fixture.state, before);
}

#[test]
fn prevalidated_decant_rejects_stale_logistics_without_any_movement() {
    let mut fixture = fixture(None);
    let token = validate_transfer_fluid_between_local_stores(
        &fixture.registries,
        &fixture.state,
        fixture.source,
        fixture.destination,
        Volume::from_microliters(1),
    )
    .unwrap();
    let expected = fixture.state.logistics().revision();
    let extra = add_fluid_store(&mut fixture.state, Volume::from_microliters(1)).unwrap();
    validate_place_fluid_store(&fixture.state, extra, POSITION)
        .unwrap()
        .commit(&mut fixture.state)
        .unwrap();
    let actual = fixture.state.logistics().revision();
    let before = fixture.state.clone();
    assert_eq!(
        token.commit(&mut fixture.state),
        Err(FluidTransferCommitError::StaleLogisticsRevision { expected, actual })
    );
    assert_eq!(fixture.state, before);
}
