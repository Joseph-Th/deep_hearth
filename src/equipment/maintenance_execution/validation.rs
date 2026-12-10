//! Authorization-stage validation for one already-resolved equipment maintenance operation.

use crate::core::state::AppState;
use crate::equipment::{
    EquipmentOccupancy, EquipmentOperationTrace, EquipmentRecord, equipment_occupancy,
};
use crate::labor::{EquipmentMaintenanceWork, PlayerWork, validate_player_work_start};
use crate::logistics::{validate_player_equipment_access, validate_player_stockpile_access};
use crate::registry::Registries;

use super::super::state::EquipmentMaintenanceAdmission;
use super::material::validate_maintenance_material;
use super::{EquipmentMaintenanceError, ExchangeToolUse, ValidatedEquipmentMaintenance};
use crate::equipment::maintenance_resolution::{
    EquipmentMaintenanceResolution, impure_replacement_commodity,
};

fn validate_equipment_availability(
    state: &AppState,
    equipment: crate::equipment::EquipmentId,
) -> Result<(), EquipmentMaintenanceError> {
    match equipment_occupancy(state, equipment) {
        Some(EquipmentOccupancy::Production { job, release }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusy {
                equipment,
                job,
                release,
            });
        }
        Some(EquipmentOccupancy::Mining { job }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusyMining { equipment, job });
        }
        Some(EquipmentOccupancy::ManualPower { .. }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusyManualPower { equipment });
        }
        Some(EquipmentOccupancy::Prospecting { completes_at }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusyProspecting {
                equipment,
                completes_at,
            });
        }
        Some(EquipmentOccupancy::TreeFelling { completes_at }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusyTreeFelling {
                equipment,
                completes_at,
            });
        }
        Some(EquipmentOccupancy::BlockExcavation { completes_at }) => {
            return Err(EquipmentMaintenanceError::EquipmentBusyBlockExcavation {
                equipment,
                completes_at,
            });
        }
        Some(EquipmentOccupancy::Maintenance { completes_at }) => {
            return Err(EquipmentMaintenanceError::EquipmentUnderMaintenance {
                equipment,
                completes_at,
            });
        }
        None => {}
    }
    Ok(())
}

fn validate_resolved_equipment<'a>(
    registries: &Registries,
    state: &'a AppState,
    resolution: &EquipmentMaintenanceResolution,
) -> Result<&'a EquipmentRecord, EquipmentMaintenanceError> {
    let equipment = resolution.equipment;
    let record = state
        .equipment()
        .get_equipment(equipment)
        .ok_or(EquipmentMaintenanceError::UnknownEquipment { equipment })?;
    let actual_revision = state.equipment().revision();
    if actual_revision != resolution.expected_equipment_revision {
        return Err(EquipmentMaintenanceError::StaleEquipmentResolution {
            equipment,
            expected_revision: resolution.expected_equipment_revision,
            actual_revision,
        });
    }
    if record.condition() != resolution.condition_before {
        return Err(EquipmentMaintenanceError::ConditionChangedSinceResolution {
            equipment,
            expected: resolution.condition_before,
            actual: record.condition(),
        });
    }
    if registries
        .equipment()
        .get_equipment(record.definition())
        .is_none()
    {
        return Err(EquipmentMaintenanceError::UnknownDefinition {
            equipment,
            definition: record.definition(),
        });
    }
    validate_equipment_availability(state, equipment)?;
    Ok(record)
}

fn validate_resolved_outcome(
    resolution: &EquipmentMaintenanceResolution,
) -> Result<(), EquipmentMaintenanceError> {
    if resolution.condition_after <= resolution.condition_before {
        return Err(EquipmentMaintenanceError::ConditionNotImproved {
            equipment: resolution.equipment,
            before: resolution.condition_before,
            after: resolution.condition_after,
        });
    }
    if let Some(commodity) = impure_replacement_commodity(&resolution.material) {
        return Err(EquipmentMaintenanceError::ImpureReplacementMaterial { commodity });
    }
    Ok(())
}

/// Select the lowest-id compatible carried, idle tool. The exchange uses
/// the tool immediately; it is not a provider held by the subsequent work.
fn resolve_exchange_tool(
    registries: &Registries,
    state: &AppState,
    record: &EquipmentRecord,
) -> Result<Option<ExchangeToolUse>, EquipmentMaintenanceError> {
    let Some((definition, wear)) = registries
        .equipment()
        .get_equipment(record.definition())
        .and_then(|d| d.maintenance_profile())
        .and_then(|profile| profile.exchange_tool())
    else {
        return Ok(None);
    };
    state
        .logistics()
        .carried_equipment()
        .filter_map(|equipment| {
            if equipment == record.id() || equipment_occupancy(state, equipment).is_some() {
                return None;
            }
            let tool = state.equipment().get_equipment(equipment)?;
            if tool.definition() != definition || tool.supported_by().is_some() {
                return None;
            }
            let before = tool.condition();
            let after = crate::maintenance::calculate_usable_condition_after_active_ticks(
                wear,
                before,
                crate::core::time::TickSpan::new(1),
            )
            .ok()?;
            Some(ExchangeToolUse {
                equipment,
                before,
                after,
            })
        })
        .min_by_key(|tool| tool.equipment)
        .map(Some)
        .ok_or(EquipmentMaintenanceError::ExchangeToolUnavailable { definition })
}

/// Validates one already-resolved, resource-backed equipment maintenance without mutating any owner.
pub fn validate_equipment_maintenance(
    registries: &Registries,
    state: &AppState,
    resolution: EquipmentMaintenanceResolution,
) -> Result<ValidatedEquipmentMaintenance, EquipmentMaintenanceError> {
    let equipment = resolution.equipment;
    let condition_before = resolution.condition_before;
    let condition_after = resolution.condition_after;
    validate_resolved_outcome(&resolution)?;
    validate_player_equipment_access(state, equipment)
        .map_err(EquipmentMaintenanceError::EquipmentAccess)?;
    validate_player_stockpile_access(state, resolution.material_source())
        .map_err(EquipmentMaintenanceError::MaterialSourceAccess)?;
    validate_player_stockpile_access(state, resolution.spent_destination())
        .map_err(EquipmentMaintenanceError::SpentDestinationAccess)?;
    let record = validate_resolved_equipment(registries, state, &resolution)?;
    let exchange_tool = resolve_exchange_tool(registries, state, record)?;
    let expected_equipment_revision = state.equipment().revision();
    // Maintenance mutates equipment twice: admission exchanges the service component and
    // completion applies the deferred condition recovery. Reserve both owner revisions before
    // consuming material or player attention so an accepted service cannot become permanently
    // stranded at its due tick solely because revision space was exhausted at admission.
    if !state.can_spend_equipment_revisions(2 + u64::from(exchange_tool.is_some())) {
        return Err(EquipmentMaintenanceError::EquipmentRevisionExhausted);
    }
    let next_equipment_revision = expected_equipment_revision
        .checked_add(1)
        .unwrap_or_else(|| unreachable!("two-step maintenance revision budget includes admission"));
    let duration = resolution.duration;
    let exertion = resolution.exertion;
    let material = validate_maintenance_material(registries, state, record, resolution)
        .map_err(EquipmentMaintenanceError::Material)?;
    let completes_at = state.tick().checked_add_executable_span(duration).ok_or(
        EquipmentMaintenanceError::CompletionTickOverflow {
            current: state.tick(),
            duration,
        },
    )?;
    let admission = EquipmentMaintenanceAdmission::new(
        next_equipment_revision,
        condition_before,
        condition_after,
        state.tick(),
    );
    let work = EquipmentMaintenanceWork::new(
        EquipmentOperationTrace::new(equipment, record.definition(), condition_before),
        condition_after,
        admission.equipment_revision(),
        state.tick(),
        completes_at,
    );
    let player_work = validate_player_work_start(
        registries,
        state,
        PlayerWork::EquipmentMaintenance { work },
        duration,
        exertion,
    )
    .map_err(EquipmentMaintenanceError::PlayerWork)?;

    Ok(ValidatedEquipmentMaintenance {
        equipment,
        expected_tick: state.tick(),
        condition_before,
        condition_after,
        expected_equipment_revision,
        next_equipment_revision,
        expected_logistics_revision: state.logistics().revision(),
        admission,
        material,
        exchange_tool,
        work,
        player_work,
    })
}
