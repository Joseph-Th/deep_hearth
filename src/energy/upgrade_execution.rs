//! Additive, matter-conserving upgrades of idle finite energy stores.

use crate::core::quantity::{Energy, Mass};
use crate::core::state::AppState;
use crate::inventory::{
    ConsumedMaterialTrace, StockpileId, StockpileStoredMassChange,
    TemperatureLimitedSelectionError, ValidatedMaterialEgress, ValidatedStockpileStructuralLoad,
    apply_material_egress, validate_material_egress_from_selection,
    validate_stockpile_stored_mass_changes, validate_temperature_limited_consumption_selection,
    validate_unreserved_stockpile_structural_load_headroom,
};
use crate::logistics::{validate_player_energy_store_access, validate_player_stockpile_access};
use crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE;
use crate::player::{PlayerActionGuard, validate_optional_player_action};
use crate::registry::Registries;

use super::state::EnergyStoreUpgradeMutation;
use super::{EnergyStoreDefinitionId, EnergyStoreId, EnergyStoreOccupancy, energy_store_occupancy};

mod errors;

pub use errors::{EnergyStoreUpgradeCommitError, EnergyStoreUpgradeError};

#[must_use]
pub struct ValidatedEnergyStoreUpgrade {
    player_action: PlayerActionGuard,
    expected_combat_revision: u64,
    store: EnergyStoreId,
    expected_definition: EnergyStoreDefinitionId,
    target_definition: EnergyStoreDefinitionId,
    expected_embodied_mass: Mass,
    expected_stored: Energy,
    additions: Vec<ConsumedMaterialTrace>,
    expected_energy_revision: u64,
    next_energy_revision: u64,
    expected_logistics_revision: u64,
    egress: ValidatedMaterialEgress,
    structural_load: Option<ValidatedStockpileStructuralLoad>,
}

impl ValidatedEnergyStoreUpgrade {
    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<EnergyStoreId, EnergyStoreUpgradeCommitError> {
        let actual_logistics_revision = state.logistics().revision();
        if actual_logistics_revision != self.expected_logistics_revision {
            return Err(EnergyStoreUpgradeCommitError::StaleLogistics {
                expected: self.expected_logistics_revision,
                actual: actual_logistics_revision,
            });
        }
        self.player_action.precheck(state).map_err(|stale| {
            EnergyStoreUpgradeCommitError::StaleSurvival {
                expected: stale.expected,
                actual: stale.actual,
            }
        })?;
        if state.logistics().player().is_some() && state.player_work().active().is_some() {
            return Err(EnergyStoreUpgradeCommitError::PlayerBecameBusy);
        }
        let actual_combat_revision = state.combat().revision();
        if actual_combat_revision != self.expected_combat_revision {
            return Err(EnergyStoreUpgradeCommitError::StaleCombatRevision {
                expected: self.expected_combat_revision,
                actual: actual_combat_revision,
            });
        }
        if state.inventory().revision() != self.egress.expected_revision() {
            return Err(EnergyStoreUpgradeCommitError::StaleInventory {
                expected: self.egress.expected_revision(),
                actual: state.inventory().revision(),
            });
        }
        if state.energy().revision() != self.expected_energy_revision {
            return Err(EnergyStoreUpgradeCommitError::StaleEnergy {
                expected: self.expected_energy_revision,
                actual: state.energy().revision(),
            });
        }
        self.egress.assert_matches_state(state.inventory());
        let record = state
            .energy()
            .get_store(self.store)
            .ok_or(EnergyStoreUpgradeCommitError::UnknownStore { store: self.store })?;
        if record.definition() != self.expected_definition
            || record.stored() != self.expected_stored
            || record.embodied_mass() != self.expected_embodied_mass
        {
            return Err(EnergyStoreUpgradeCommitError::StoreChanged { store: self.store });
        }
        match energy_store_occupancy(state, self.store) {
            Some(EnergyStoreOccupancy::Production { job, .. }) => {
                return Err(EnergyStoreUpgradeCommitError::StoreBusyProduction {
                    store: self.store,
                    job,
                });
            }
            Some(EnergyStoreOccupancy::ManualPower) => {
                return Err(EnergyStoreUpgradeCommitError::StoreBusyManualPower {
                    store: self.store,
                });
            }
            None => {}
        }
        let mutation = EnergyStoreUpgradeMutation {
            store: self.store,
            expected_definition: self.expected_definition,
            target_definition: self.target_definition,
            expected_embodied_mass: self.expected_embodied_mass,
            expected_stored: self.expected_stored,
            additions: self.additions,
        };
        state.energy().assert_upgrade_available(
            &mutation,
            self.expected_energy_revision,
            self.next_energy_revision,
        );
        if let Some(load) = self.structural_load {
            load.commit(state)
                .map_err(EnergyStoreUpgradeCommitError::Structure)?;
        }
        apply_material_egress(state.inventory_state_mut(), self.egress);
        state.energy_state_mut().apply_upgrade(
            mutation,
            self.expected_energy_revision,
            self.next_energy_revision,
        );
        Ok(self.store)
    }
}

/// Validates an additive upgrade of one idle, material-backed energy store.
/// Only authored modular electrical expansions may retain existing charge.
pub fn validate_upgrade_energy_store(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    target: EnergyStoreDefinitionId,
    source: StockpileId,
) -> Result<ValidatedEnergyStoreUpgrade, EnergyStoreUpgradeError> {
    let player_action =
        validate_optional_player_action(state).map_err(|_| EnergyStoreUpgradeError::PlayerDead)?;
    if state.logistics().player().is_some() && state.player_work().active().is_some() {
        return Err(EnergyStoreUpgradeError::PlayerBusy);
    }
    if state.logistics().player().is_some() && state.combat().has_prepared_strike() {
        return Err(EnergyStoreUpgradeError::PreparedStrikeActive);
    }
    validate_player_energy_store_access(state, store)
        .map_err(EnergyStoreUpgradeError::StoreAccess)?;
    validate_player_stockpile_access(state, source)
        .map_err(EnergyStoreUpgradeError::SourceAccess)?;
    let record = state
        .energy()
        .get_store(store)
        .ok_or(EnergyStoreUpgradeError::UnknownStore { store })?;
    let target_definition = registries
        .energy()
        .get_store(target)
        .ok_or(EnergyStoreUpgradeError::UnknownTargetDefinition { target })?;
    let upgrade = target_definition
        .upgrade_profile()
        .ok_or(EnergyStoreUpgradeError::NoUpgradeProfile { target })?;
    if record.definition() != upgrade.from() {
        return Err(EnergyStoreUpgradeError::WrongBaseDefinition {
            store,
            required: upgrade.from(),
            actual: record.definition(),
        });
    }
    if !record.stored().is_zero() && !upgrade.retains_charge() {
        return Err(EnergyStoreUpgradeError::StoreNotEmpty {
            store,
            stored: record.stored(),
        });
    }
    match energy_store_occupancy(state, store) {
        Some(EnergyStoreOccupancy::Production { job, release }) => {
            return Err(EnergyStoreUpgradeError::StoreBusyProduction {
                store,
                job,
                release,
            });
        }
        Some(EnergyStoreOccupancy::ManualPower) => {
            return Err(EnergyStoreUpgradeError::StoreBusyManualPower { store });
        }
        None => {}
    }
    let selection = validate_temperature_limited_consumption_selection(
        state.inventory(),
        source,
        upgrade.additions().inputs(),
        MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
    )
    .map_err(|error| match error {
        TemperatureLimitedSelectionError::Selection(
            crate::inventory::ConsumptionSelectionError::UnknownStockpile { stockpile },
        ) => EnergyStoreUpgradeError::UnknownSource { stockpile },
        TemperatureLimitedSelectionError::Selection(
            crate::inventory::ConsumptionSelectionError::InsufficientMass {
                stockpile,
                commodity,
                available,
                requested,
            },
        ) => EnergyStoreUpgradeError::InsufficientMaterial {
            stockpile,
            commodity,
            available,
            required: requested,
        },
        TemperatureLimitedSelectionError::Selection(
            crate::inventory::ConsumptionSelectionError::MassOverflow { stockpile },
        ) => EnergyStoreUpgradeError::SourceMassOverflow { stockpile },
        TemperatureLimitedSelectionError::TooHot {
            commodity,
            temperature,
            maximum,
        } => EnergyStoreUpgradeError::UpgradeMaterialTooHot {
            commodity,
            temperature,
            maximum,
        },
    })?;
    let additions = selection.consumed_inputs().to_vec();
    let egress =
        validate_material_egress_from_selection(state.inventory(), selection).map_err(|error| {
            match error {
                crate::inventory::MaterialEgressError::StaleSelection { expected, actual } => {
                    EnergyStoreUpgradeError::StaleInventorySelection { expected, actual }
                }
                crate::inventory::MaterialEgressError::RevisionExhausted => {
                    EnergyStoreUpgradeError::InventoryRevisionExhausted
                }
            }
        })?;
    let source_after = egress.source_stored_mass_after(state.inventory());
    let structural_load = validate_stockpile_stored_mass_changes(
        registries,
        state,
        [StockpileStoredMassChange::new(source, source_after)],
    )
    .map_err(EnergyStoreUpgradeError::StructuralLoad)?;
    validate_unreserved_stockpile_structural_load_headroom(state, structural_load.as_ref())
        .map_err(EnergyStoreUpgradeError::StructuralLoad)?;
    let expected_energy_revision = state.energy().revision();
    if !state.can_spend_inventory_revisions(1) {
        return Err(EnergyStoreUpgradeError::InventoryRevisionExhausted);
    }
    if !state.can_spend_energy_revisions(1) {
        return Err(EnergyStoreUpgradeError::EnergyRevisionExhausted);
    }
    let next_energy_revision = expected_energy_revision
        .checked_add(1)
        .unwrap_or_else(|| unreachable!("energy headroom check includes store upgrade revision"));
    Ok(ValidatedEnergyStoreUpgrade {
        player_action,
        expected_combat_revision: state.combat().revision(),
        store,
        expected_definition: record.definition(),
        target_definition: target,
        expected_embodied_mass: record.embodied_mass(),
        expected_stored: record.stored(),
        additions,
        expected_energy_revision,
        next_energy_revision,
        expected_logistics_revision: state.logistics().revision(),
        egress,
        structural_load,
    })
}

#[cfg(test)]
#[path = "upgrade_execution_tests.rs"]
mod tests;
