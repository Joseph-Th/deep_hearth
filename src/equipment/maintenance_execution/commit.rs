//! Commit-stage stale-state checks and atomic equipment-maintenance mutation.

use crate::core::state::AppState;
use crate::equipment::{EquipmentOccupancy, equipment_occupancy};

use super::{
    EquipmentMaintenanceCommitError, EquipmentMaintenanceStartOutcome,
    ValidatedEquipmentMaintenance,
};

impl ValidatedEquipmentMaintenance {
    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<EquipmentMaintenanceStartOutcome, EquipmentMaintenanceCommitError> {
        let actual_logistics_revision = state.logistics().revision();
        if actual_logistics_revision != self.expected_logistics_revision {
            return Err(EquipmentMaintenanceCommitError::StaleLogisticsRevision {
                expected: self.expected_logistics_revision,
                actual: actual_logistics_revision,
            });
        }
        let actual_revision = state.equipment().revision();
        if actual_revision != self.expected_equipment_revision {
            return Err(EquipmentMaintenanceCommitError::StaleEquipmentRevision {
                expected: self.expected_equipment_revision,
                actual: actual_revision,
            });
        }
        if state.tick() != self.expected_tick {
            return Err(EquipmentMaintenanceCommitError::StaleSimulationTick {
                expected: self.expected_tick,
                actual: state.tick(),
            });
        }
        match equipment_occupancy(state, self.equipment) {
            Some(EquipmentOccupancy::Production { job, release }) => {
                return Err(EquipmentMaintenanceCommitError::EquipmentBusy {
                    equipment: self.equipment,
                    job,
                    release,
                });
            }
            Some(EquipmentOccupancy::Mining { job }) => {
                return Err(EquipmentMaintenanceCommitError::EquipmentBusyMining {
                    equipment: self.equipment,
                    job,
                });
            }
            Some(EquipmentOccupancy::ManualPower { .. }) => {
                return Err(EquipmentMaintenanceCommitError::EquipmentBusyManualPower {
                    equipment: self.equipment,
                });
            }
            Some(EquipmentOccupancy::Prospecting { completes_at }) => {
                return Err(EquipmentMaintenanceCommitError::EquipmentBusyProspecting {
                    equipment: self.equipment,
                    completes_at,
                });
            }
            Some(EquipmentOccupancy::TreeFelling { completes_at }) => {
                return Err(EquipmentMaintenanceCommitError::EquipmentBusyTreeFelling {
                    equipment: self.equipment,
                    completes_at,
                });
            }
            Some(EquipmentOccupancy::BlockExcavation { completes_at }) => {
                return Err(
                    EquipmentMaintenanceCommitError::EquipmentBusyBlockExcavation {
                        equipment: self.equipment,
                        completes_at,
                    },
                );
            }
            Some(EquipmentOccupancy::Maintenance { .. }) => {
                unreachable!(
                    "validated maintenance cannot race another service without changing equipment revision"
                )
            }
            None => {}
        }
        let Some(record) = state.equipment().get_equipment(self.equipment) else {
            return Err(EquipmentMaintenanceCommitError::UnknownEquipment {
                equipment: self.equipment,
            });
        };
        if record.condition() != self.condition_before {
            return Err(EquipmentMaintenanceCommitError::ConditionChanged {
                equipment: self.equipment,
                expected: self.condition_before,
                actual: record.condition(),
            });
        }
        if let Some(tool) = self.exchange_tool {
            if !state.logistics().is_equipment_carried(tool.equipment)
                || equipment_occupancy(state, tool.equipment).is_some()
                || !state
                    .equipment()
                    .get_equipment(tool.equipment)
                    .is_some_and(|record| record.condition() == tool.before)
            {
                return Err(EquipmentMaintenanceCommitError::ExchangeToolUnavailable {
                    equipment: tool.equipment,
                });
            }
        }
        self.player_work
            .precheck(state)
            .map_err(EquipmentMaintenanceCommitError::PlayerWork)?;

        let material_mass = self.material.material_mass();
        self.material.commit(
            state,
            self.equipment,
            self.admission,
            self.expected_equipment_revision,
            self.next_equipment_revision,
        )?;
        if let Some(tool) = self.exchange_tool {
            state.equipment_state_mut().apply_condition_change(
                tool.equipment,
                tool.before,
                tool.after,
                self.next_equipment_revision
                    .checked_add(1)
                    .expect("exchange-tool wear revision reserved"),
            );
        }
        self.player_work.apply(state);

        Ok(EquipmentMaintenanceStartOutcome {
            equipment: self.equipment,
            condition_before: self.condition_before,
            target_condition: self.condition_after,
            material_mass,
            exchange_tool: self.exchange_tool.map(|tool| tool.equipment),
            completes_at: self.work.completes_at(),
        })
    }
}
