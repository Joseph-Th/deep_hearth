//! Player-facing equipment-service discovery and accessible-stock admission.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::inventory::StockpileId;
use crate::logistics::{
    PlayerStockpileAccessError, validate_player_equipment_access, validate_player_stockpile_access,
};
use crate::maintenance::Condition;
use crate::material::CommodityKey;
use crate::registry::Registries;

use super::{
    EquipmentDefinitionId, EquipmentId, EquipmentMaintenanceError, EquipmentMaintenanceRequest,
    EquipmentMaintenanceResolutionError, ValidatedEquipmentMaintenance, equipment_occupancy,
    resolve_equipment_maintenance, validate_equipment_maintenance,
};

/// One exact-local equipment service need the player can inspect without naming inventory lots.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerEquipmentMaintenanceOption {
    equipment: EquipmentId,
    source: StockpileId,
    definition: EquipmentDefinitionId,
    condition_before: Condition,
    target_condition: Condition,
    replacement: CommodityKey,
    required_replacement_mass: Mass,
    spent: CommodityKey,
    duration: TickSpan,
    admission: Result<(), PlayerEquipmentMaintenanceStartError>,
}

impl PlayerEquipmentMaintenanceOption {
    #[must_use]
    pub const fn equipment(&self) -> EquipmentId {
        self.equipment
    }

    #[must_use]
    pub const fn source(&self) -> StockpileId {
        self.source
    }

    #[must_use]
    pub const fn definition(&self) -> EquipmentDefinitionId {
        self.definition
    }

    #[must_use]
    pub const fn condition_before(&self) -> Condition {
        self.condition_before
    }

    #[must_use]
    pub const fn target_condition(&self) -> Condition {
        self.target_condition
    }

    #[must_use]
    pub const fn replacement(&self) -> CommodityKey {
        self.replacement
    }

    #[must_use]
    pub const fn required_replacement_mass(&self) -> Mass {
        self.required_replacement_mass
    }

    #[must_use]
    pub const fn spent(&self) -> CommodityKey {
        self.spent
    }

    #[must_use]
    pub const fn duration(&self) -> TickSpan {
        self.duration
    }

    #[must_use]
    pub const fn replacement_ready(&self) -> bool {
        matches!(
            self.admission,
            Ok(()) | Err(PlayerEquipmentMaintenanceStartError::Validation(_))
        )
    }

    /// Current complete admission result, not a reservation or authorization token.
    pub const fn admission(&self) -> &Result<(), PlayerEquipmentMaintenanceStartError> {
        &self.admission
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerEquipmentMaintenanceCatalogError {
    PlayerNotAdmitted,
    PlayerDead,
    SourceAccess(PlayerStockpileAccessError),
}

impl Display for PlayerEquipmentMaintenanceCatalogError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerNotAdmitted => formatter.write_str("player is not admitted"),
            Self::PlayerDead => formatter.write_str("player is dead"),
            Self::SourceAccess(error) => {
                write!(formatter, "equipment service source access failed: {error}")
            }
        }
    }
}

impl Error for PlayerEquipmentMaintenanceCatalogError {}

/// Lists exact-local idle equipment below its authored service target.
///
/// `replacement_ready` describes material resolution; `admission` also reflects the current
/// complete work and exchange validation. Both are observations, not authorization tokens.
pub fn player_equipment_maintenance_options(
    registries: &Registries,
    state: &AppState,
) -> Result<Vec<PlayerEquipmentMaintenanceOption>, PlayerEquipmentMaintenanceCatalogError> {
    let source = state
        .logistics()
        .player()
        .ok_or(PlayerEquipmentMaintenanceCatalogError::PlayerNotAdmitted)?
        .carried_stockpile();
    player_equipment_maintenance_options_from(registries, state, source)
}

/// Project exact-local service against one accessible replacement stockpile.
pub fn player_equipment_maintenance_options_from(
    registries: &Registries,
    state: &AppState,
    source: StockpileId,
) -> Result<Vec<PlayerEquipmentMaintenanceOption>, PlayerEquipmentMaintenanceCatalogError> {
    if state.logistics().player().is_none() {
        return Err(PlayerEquipmentMaintenanceCatalogError::PlayerNotAdmitted);
    }
    if state.player_observation_position().is_none() {
        return Err(PlayerEquipmentMaintenanceCatalogError::PlayerDead);
    }
    validate_player_stockpile_access(state, source)
        .map_err(PlayerEquipmentMaintenanceCatalogError::SourceAccess)?;
    let mut options = Vec::new();
    for record in state.available_local_equipment() {
        if equipment_occupancy(state, record.id()).is_some() {
            continue;
        }
        let definition = registries
            .equipment()
            .get_equipment(record.definition())
            .unwrap_or_else(|| {
                panic!("runtime invariant broken: local equipment definition disappeared")
            });
        let Some(profile) = definition.maintenance_profile() else {
            continue;
        };
        if record.condition() >= profile.restored_condition() {
            continue;
        }
        let admission = validate_start_player_equipment_maintenance_from(
            registries,
            state,
            record.id(),
            source,
        )
        .map(|_| ());
        options.push(PlayerEquipmentMaintenanceOption {
            equipment: record.id(),
            source,
            definition: record.definition(),
            condition_before: record.condition(),
            target_condition: profile.restored_condition(),
            replacement: profile.replacement(),
            required_replacement_mass: profile.required_replacement_mass(record.condition()),
            spent: profile.spent(),
            duration: profile.required_service_duration(record.condition()),
            admission,
        });
    }
    Ok(options)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayerEquipmentMaintenanceStartError {
    PlayerNotAdmitted,
    PlayerDead,
    Resolution(EquipmentMaintenanceResolutionError),
    Validation(EquipmentMaintenanceError),
}

impl Display for PlayerEquipmentMaintenanceStartError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PlayerNotAdmitted => formatter.write_str("player is not admitted"),
            Self::PlayerDead => formatter.write_str("player is dead"),
            Self::Resolution(error) => {
                write!(formatter, "equipment service resolution failed: {error}")
            }
            Self::Validation(error) => {
                write!(formatter, "equipment service validation failed: {error}")
            }
        }
    }
}

impl Error for PlayerEquipmentMaintenanceStartError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::PlayerNotAdmitted | Self::PlayerDead => None,
            Self::Resolution(error) => Some(error),
            Self::Validation(error) => Some(error),
        }
    }
}

/// Validates service of one visible local equipment instance from current carried replacement stock.
///
/// Spent material returns to the same carried stockpile. Exact lot selection, equipment locality,
/// material purity, occupancy, survival cost, work timing, and condition transition remain owned by
/// the canonical maintenance resolver/validator.
pub fn validate_start_player_equipment_maintenance(
    registries: &Registries,
    state: &AppState,
    equipment: EquipmentId,
) -> Result<ValidatedEquipmentMaintenance, PlayerEquipmentMaintenanceStartError> {
    let carried = state
        .logistics()
        .player()
        .map(|player| player.carried_stockpile())
        .ok_or(PlayerEquipmentMaintenanceStartError::PlayerNotAdmitted)?;
    validate_start_player_equipment_maintenance_from(registries, state, equipment, carried)
}

/// Service equipment using replacement stock at an accessible worksite. Spent matter
/// returns to that same stockpile; no transfer through carried custody occurs.
pub fn validate_start_player_equipment_maintenance_from(
    registries: &Registries,
    state: &AppState,
    equipment: EquipmentId,
    source: StockpileId,
) -> Result<ValidatedEquipmentMaintenance, PlayerEquipmentMaintenanceStartError> {
    if state.logistics().player().is_none() {
        return Err(PlayerEquipmentMaintenanceStartError::PlayerNotAdmitted);
    }
    if state.player_observation_position().is_none() {
        return Err(PlayerEquipmentMaintenanceStartError::PlayerDead);
    }
    // Resolve service requirements only for accessible equipment. Otherwise the
    // resolution error could reveal a remote tool's condition or material needs.
    validate_player_equipment_access(state, equipment)
        .map_err(EquipmentMaintenanceError::EquipmentAccess)
        .map_err(PlayerEquipmentMaintenanceStartError::Validation)?;
    validate_player_stockpile_access(state, source)
        .map_err(EquipmentMaintenanceError::MaterialSourceAccess)
        .map_err(PlayerEquipmentMaintenanceStartError::Validation)?;
    let resolution = resolve_equipment_maintenance(
        registries,
        state,
        EquipmentMaintenanceRequest::new(equipment, source, source),
    )
    .map_err(PlayerEquipmentMaintenanceStartError::Resolution)?;
    validate_equipment_maintenance(registries, state, resolution)
        .map_err(PlayerEquipmentMaintenanceStartError::Validation)
}

#[cfg(test)]
#[path = "player_maintenance_tests.rs"]
mod tests;
