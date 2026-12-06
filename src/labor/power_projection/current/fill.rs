//! Shared full-charge planning for player-facing power controls.

use crate::core::quantity::Energy;
use crate::core::state::AppState;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::labor::power_execution::resolve_manual_power_bindings;
use crate::labor::{ManualPowerError, ManualPowerMethodId};
use crate::registry::Registries;

use super::{
    ManualPowerDestinationTargetAssessment, ManualPowerDestinationTargetBlocker,
    ManualPowerDestinationTargetRequest, ManualPowerEnergyEnvelopeRequest,
    assess_manual_power_destination_target, assess_manual_power_energy_envelope,
};

/// A full store needs no work. If the release constraint makes an exact
/// full charge impossible, report the highest attainable post-work charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualPowerFillAssessment {
    AlreadyFull,
    Charge {
        energy: Energy,
        projected: Energy,
        capacity: Energy,
    },
    Blocked(ManualPowerDestinationTargetBlocker),
    NoImprovement,
}

pub fn assess_manual_power_fill(
    registries: &Registries,
    state: &AppState,
    method: ManualPowerMethodId,
    equipment: EquipmentId,
    store: EnergyStoreId,
) -> Result<ManualPowerFillAssessment, ManualPowerError> {
    let bindings = resolve_manual_power_bindings(registries, state, method, equipment, store)?;
    let capacity = bindings.sink().capacity();
    let assessment = assess_manual_power_destination_target(
        registries,
        state,
        ManualPowerDestinationTargetRequest::new(method, equipment, store, capacity),
    )?;
    Ok(match assessment {
        ManualPowerDestinationTargetAssessment::AlreadySatisfied { .. } => {
            ManualPowerFillAssessment::AlreadyFull
        }
        ManualPowerDestinationTargetAssessment::Feasible(projection) => {
            ManualPowerFillAssessment::Charge {
                energy: projection.generated_energy(),
                projected: projection.destination_energy_after(),
                capacity,
            }
        }
        ManualPowerDestinationTargetAssessment::Blocked(
            ManualPowerDestinationTargetBlocker::DestinationCapacity,
        ) => {
            let envelope = assess_manual_power_energy_envelope(
                registries,
                state,
                ManualPowerEnergyEnvelopeRequest::new(method, equipment, store, capacity),
            )?;
            let energy = envelope.energy_for_maximum_destination();
            if energy.is_zero() {
                ManualPowerFillAssessment::NoImprovement
            } else {
                ManualPowerFillAssessment::Charge {
                    energy,
                    projected: envelope.maximum_destination_energy(),
                    capacity,
                }
            }
        }
        ManualPowerDestinationTargetAssessment::Blocked(blocker) => {
            ManualPowerFillAssessment::Blocked(blocker)
        }
    })
}
