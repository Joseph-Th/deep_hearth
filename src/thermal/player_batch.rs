//! Actor-selected thermal work, keeping exact lot membership in inventory.

use std::fmt::{Display, Formatter};

use crate::core::quantity::{Mass, Temperature};
use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, MaterialStackProjectionError, StockpileId};
use crate::logistics::{
    PlayerEnergyStoreAccessError, PlayerEquipmentAccessError, PlayerStockpileAccessError,
    validate_player_energy_store_access, validate_player_equipment_access,
    validate_player_stockpile_access,
};
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::production::{
    OrderAdmission, ProcessId, StartPlayerProcessError, ValidatedStartProcess,
};
use crate::registry::Registries;

use super::{
    CastingRequest, CastingResolutionError, MeltingRequest, MeltingResolutionError,
    SensibleCoolingRequest, SensibleCoolingResolutionError, SensibleHeatingRequest,
    SensibleHeatingResolutionError, resolve_casting_process, resolve_melting_process,
    resolve_sensible_cooling_process, resolve_sensible_heating_process,
};

/// A fixed authored conversion or a player-selected sensible heating target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerThermalTarget {
    Authored(ProcessId),
    SensibleHeating {
        process: ProcessId,
        target: Temperature,
    },
}

impl PlayerThermalTarget {
    pub const fn process(self) -> ProcessId {
        match self {
            Self::Authored(process) | Self::SensibleHeating { process, .. } => process,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlayerThermalBatchError {
    PlayerNotAdmitted,
    PlayerDead,
    Stockpile(PlayerStockpileAccessError),
    Equipment(PlayerEquipmentAccessError),
    Energy(PlayerEnergyStoreAccessError),
    Stack(MaterialStackProjectionError),
    UnsupportedProcess(ProcessId),
    ExplicitTargetUnsupported(ProcessId),
    ExplicitTargetRequired(ProcessId),
    FoodCoolingDestinationRequired,
    Heating(SensibleHeatingResolutionError),
    Cooling(SensibleCoolingResolutionError),
    Melting(MeltingResolutionError),
    Casting(CastingResolutionError),
    Start(StartPlayerProcessError),
}

impl Display for PlayerThermalBatchError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerNotAdmitted => f.write_str("player is not admitted"),
            Self::PlayerDead => f.write_str("dead player cannot start thermal work"),
            Self::Stockpile(e) => write!(f, "{e}"),
            Self::Equipment(e) => write!(f, "{e}"),
            Self::Energy(e) => write!(f, "{e}"),
            Self::Stack(e) => write!(f, "{e}"),
            Self::UnsupportedProcess(id) => write!(
                f,
                "process {} is not an authored player thermal batch",
                id.value()
            ),
            Self::ExplicitTargetUnsupported(id) => write!(
                f,
                "process {} has an authored conversion target; explicit temperature is not supported",
                id.value()
            ),
            Self::ExplicitTargetRequired(id) => write!(
                f,
                "process {} requires an explicit sensible heating temperature",
                id.value()
            ),
            Self::FoodCoolingDestinationRequired => f.write_str("hot cooked food needs a local open ground destination for cooling; use ground and select that container"),
            Self::Heating(e) => write!(f, "{e}"),
            Self::Cooling(e) => write!(f, "{e}"),
            Self::Melting(e) => write!(f, "{e}"),
            Self::Casting(e) => write!(f, "{e}"),
            Self::Start(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for PlayerThermalBatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::PlayerNotAdmitted | Self::PlayerDead => None,
            Self::Stockpile(e) => Some(e),
            Self::Equipment(e) => Some(e),
            Self::Energy(e) => Some(e),
            Self::Stack(e) => Some(e),
            Self::UnsupportedProcess(_)
            | Self::ExplicitTargetUnsupported(_)
            | Self::ExplicitTargetRequired(_)
            | Self::FoodCoolingDestinationRequired => None,
            Self::Heating(e) => Some(e),
            Self::Cooling(e) => Some(e),
            Self::Melting(e) => Some(e),
            Self::Casting(e) => Some(e),
            Self::Start(e) => Some(e),
        }
    }
}

/// Cook, fire, cool, melt or cast at the authored conversion temperature.
/// The selected physical stack supplies input; the destination must be accessible and accept the resolved phase. The
/// production owner reserves the actual equipment, heat and output capacity.
pub fn validate_start_player_thermal_batch_from_stack(
    registries: &Registries,
    state: &AppState,
    process: ProcessId,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: EquipmentId,
    energy: EnergyStoreId,
    destination: StockpileId,
) -> Result<ValidatedStartProcess, PlayerThermalBatchError> {
    validate_start_player_thermal_target_from_stack(
        registries,
        state,
        PlayerThermalTarget::Authored(process),
        stack,
        mass,
        equipment,
        energy,
        destination,
    )
}

/// The same exact-local admission path for authored and explicitly targeted batches.
/// Explicit temperatures are restricted to generic sensible heating, not phase changes or authored heat conversions.
pub fn validate_start_player_thermal_target_from_stack(
    registries: &Registries,
    state: &AppState,
    target: PlayerThermalTarget,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: EquipmentId,
    energy: EnergyStoreId,
    destination: StockpileId,
) -> Result<ValidatedStartProcess, PlayerThermalBatchError> {
    validate_order_thermal_batch(
        registries,
        state,
        target,
        stack,
        mass,
        equipment,
        energy,
        destination,
        OrderAdmission::Player,
    )
}

pub(crate) fn validate_order_thermal_batch(
    registries: &Registries,
    state: &AppState,
    target: PlayerThermalTarget,
    stack: &MaterialStackProjection,
    mass: Mass,
    equipment: EquipmentId,
    energy: EnergyStoreId,
    destination: StockpileId,
    admission: OrderAdmission,
) -> Result<ValidatedStartProcess, PlayerThermalBatchError> {
    use PlayerThermalBatchError as E;
    let process = target.process();
    let heating = registries.thermal().get_sensible_heating(process);
    let heating_target = match target {
        PlayerThermalTarget::Authored(_) => match heating {
            Some(definition) => Some(
                definition
                    .heat_conversion()
                    .ok_or(E::ExplicitTargetRequired(process))?
                    .minimum_temperature(),
            ),
            None => None,
        },
        PlayerThermalTarget::SensibleHeating { target, .. } => {
            if !heating.is_some_and(|definition| definition.heat_conversion().is_none()) {
                return Err(E::ExplicitTargetUnsupported(process));
            }
            Some(target)
        }
    };
    validate_player_action(state).map_err(|e| match e {
        PlayerActionValidationError::PlayerNotAdmitted => E::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => E::PlayerDead,
    })?;
    let source = stack.stockpile();
    if !admission.is_stationary() {
        validate_player_stockpile_access(state, source).map_err(E::Stockpile)?;
        validate_player_stockpile_access(state, destination).map_err(E::Stockpile)?;
        validate_player_equipment_access(state, equipment).map_err(E::Equipment)?;
        validate_player_energy_store_access(state, energy).map_err(E::Energy)?;
    }
    let selections = stack
        .selections_for_mass(state, source, mass)
        .map_err(E::Stack)?;
    if let Some(target) = heating_target {
        if let Some(conversion) = heating.and_then(|definition| definition.heat_conversion())
            && let Some(food) = registries.survival().get_food(conversion.output())
            && target > food.consumption_temperature().maximum()
            && crate::inventory::ambient_at_ground(registries, state, destination, state.tick())
                .is_none()
        {
            return Err(E::FoodCoolingDestinationRequired);
        }
        let heating = resolve_sensible_heating_process(
            registries,
            state,
            SensibleHeatingRequest::new(process, source, &selections, equipment, energy, target),
        )
        .map_err(E::Heating)?;
        admission
            .start(
                registries,
                state,
                heating.process_resolution(),
                source,
                destination,
            )
            .map_err(E::Start)
    } else if registries.thermal().get_sensible_cooling(process).is_some() {
        let cooling = resolve_sensible_cooling_process(
            registries,
            state,
            SensibleCoolingRequest::new(process, source, &selections, equipment, energy),
        )
        .map_err(E::Cooling)?;
        admission
            .start(
                registries,
                state,
                cooling.process_resolution(),
                source,
                destination,
            )
            .map_err(E::Start)
    } else if registries.thermal().get_melting(process).is_some() {
        let melting = resolve_melting_process(
            registries,
            state,
            MeltingRequest::new(process, source, &selections, equipment, energy),
        )
        .map_err(E::Melting)?;
        admission
            .start(
                registries,
                state,
                melting.process_resolution(),
                source,
                destination,
            )
            .map_err(E::Start)
    } else if registries.thermal().get_casting(process).is_some() {
        let casting = resolve_casting_process(
            registries,
            state,
            CastingRequest::new(process, source, &selections, equipment, energy),
        )
        .map_err(E::Casting)?;
        admission
            .start(
                registries,
                state,
                casting.process_resolution(),
                source,
                destination,
            )
            .map_err(E::Start)
    } else {
        Err(E::UnsupportedProcess(process))
    }
}
