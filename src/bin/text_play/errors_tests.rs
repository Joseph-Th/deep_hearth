//! Work-admission formatting regressions against real public error chains.

use super::*;
use deep_hearth::core::time::{ControlTick, require_simulation_boundary};
use deep_hearth::crafting::{PlayerManualCraftError, StartManualCraftError};
use deep_hearth::geology::FieldProspectingStartError;
use deep_hearth::labor::PlayerWorkStartError;
use deep_hearth::mining::MiningStartError;
use deep_hearth::ore_processing::{
    StartManualComminutionError, StartManualConstituentSeparationError,
};
use deep_hearth::production::StartProcessError;

#[test]
fn mining_destination_errors_preserve_player_mass_and_temperature_units() {
    use deep_hearth::core::quantity::{Mass, Temperature};
    use deep_hearth::inventory::StockpileId;
    let stockpile = StockpileId::new(1);
    assert_eq!(
        work_start_error(MiningStartError::DestinationCapacityExceeded {
            stockpile,
            capacity: Mass::from_milligrams(200_000),
            committed: Mass::from_milligrams(199_999),
            requested: Mass::from_milligrams(2),
        }),
        "Mining destination has 199.999 g committed of 200 g capacity; this batch requires 0.002 g. Choose a smaller batch or a different local destination with 'to CONTAINER'."
    );
    assert_eq!(
        work_start_error(MiningStartError::DestinationTemperatureNotAcquired {
            stockpile,
            maximum: Temperature::from_millikelvin(333_151),
        }),
        "Mining destination has a temperature limit of 60.001 C, but output temperature is not known. Choose a compatible local destination."
    );
}

#[test]
fn finite_thermal_capacity_errors_use_exact_player_facing_energy_units() {
    use deep_hearth::core::quantity::Energy;
    use deep_hearth::energy::{EnergySinkError, EnergyStoreId, EnergySupplyError};
    use deep_hearth::thermal::{
        PlayerThermalBatchError, SensibleCoolingResolutionError, SensibleHeatingResolutionError,
    };
    let store = EnergyStoreId::new(1);
    assert_eq!(
        work_start_error(PlayerThermalBatchError::Heating(
            SensibleHeatingResolutionError::Energy(EnergySupplyError::InsufficientEnergy {
                store,
                available: Energy::from_nanojoules(1),
                requested: Energy::from_nanojoules(2),
            })
        )),
        "Energy store has 0.000000000000001 MJ available; batch requires 0.000000000000002 MJ."
    );
    assert_eq!(
        work_start_error(PlayerThermalBatchError::Cooling(
            SensibleCoolingResolutionError::EnergySink(EnergySinkError::InsufficientCapacity {
                store,
                stored: Energy::from_nanojoules(5_000_000_000_000_000),
                requested: Energy::from_nanojoules(2_000_000_000_000_000),
                capacity: Energy::from_nanojoules(6_000_000_000_000_000),
            })
        )),
        "Heat sink would contain 5.000 MJ before completion; batch releases 2.000 MJ, exceeding capacity 6.000 MJ."
    );
}

#[test]
fn nested_hot_output_rejection_uses_destination_temperature_in_celsius() {
    use deep_hearth::core::quantity::Temperature;
    use deep_hearth::inventory::{StockpileId, StockpileStorageError};
    use deep_hearth::production::StartPlayerProcessError;
    use deep_hearth::thermal::PlayerThermalBatchError;

    assert_eq!(
        work_start_error(PlayerThermalBatchError::Start(
            StartPlayerProcessError::Process(StartProcessError::DestinationStorage(
                StockpileStorageError::TemperatureExceedsMaximum {
                    stockpile: StockpileId::new(2),
                    temperature: Temperature::from_millikelvin(1_100_000),
                    maximum: Temperature::from_millikelvin(333_150),
                }
            ))
        )),
        "Destination rejects material at 826.85 C (maximum 60 C); choose a compatible container."
    );
}

#[test]
fn nested_typed_boundaries_receive_boundary_instruction_without_false_positives() {
    let boundary = require_simulation_boundary(ControlTick::new(1)).unwrap_err();
    let desired = "This task must start on a simulation boundary. Run 'wait boundary', then retry. For supported work commands, prefix the command with 'begin' to align and attempt it in one step (see 'help').";
    for error in [
        work_start_error(FieldProspectingStartError::Work(
            PlayerWorkStartError::SimulationBoundary(boundary),
        )),
        work_start_error(MiningStartError::Work(
            PlayerWorkStartError::SimulationBoundary(boundary),
        )),
        work_start_error(StartManualComminutionError::Process(
            StartProcessError::SimulationBoundary(boundary),
        )),
        work_start_error(StartManualConstituentSeparationError::Work(
            PlayerWorkStartError::SimulationBoundary(boundary),
        )),
        work_start_error(PlayerManualCraftError::Start(StartManualCraftError::Work(
            PlayerWorkStartError::SimulationBoundary(boundary),
        ))),
    ] {
        assert_eq!(error, desired);
    }

    assert_eq!(
        work_start_error(StartManualComminutionError::PlayerDead),
        "dead player cannot start manual comminution"
    );
    let misleading = "slow-scheduled work cannot begin: this is an unrelated error";
    assert_eq!(
        work_start_error(std::io::Error::other(misleading)),
        misleading,
        "displayed text must not be mistaken for a typed scheduling failure"
    );
}
