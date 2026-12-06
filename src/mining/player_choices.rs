//! Read-only, exact-local player extraction choices over acquired evidence.

use super::{MiningMethodId, MiningStartError, MiningTargetResolution, validate_start_mining};
use crate::capability::CapabilityValue;
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::equipment::{EquipmentId, resolve_available_equipment_provider};
use crate::inventory::StockpileId;
use crate::logistics::validate_player_stockpile_access;
use crate::registry::Registries;

/// One independently validated requested batch, not a forecast of hidden ore yield.
pub struct PlayerMiningChoice {
    pub method: MiningMethodId,
    pub tool: EquipmentId,
    pub mass: Mass,
    pub admission: Result<(), MiningStartError>,
    /// Only available for admitted batches with acquired hardness evidence.
    pub duration: Option<TickSpan>,
}

/// Only carried tools and the actor's own pack are proposed. Batch sizes depend
/// on authored equipment capacity and available pack space, never private deposit
/// mass. The caller must still revalidate the retained target and request.
pub fn player_mining_choices(
    registries: &Registries,
    state: &AppState,
    target: MiningTargetResolution,
) -> Vec<PlayerMiningChoice> {
    let Some(player) = state.logistics().player() else {
        return Vec::new();
    };
    player_mining_choices_to(registries, state, target, player.carried_stockpile())
}

/// Project extraction into one accessible, explicitly selected stockpile. Capacity
/// bounds are public custody facts; private deposit size remains unreported.
pub fn player_mining_choices_to(
    registries: &Registries,
    state: &AppState,
    target: MiningTargetResolution,
    destination: StockpileId,
) -> Vec<PlayerMiningChoice> {
    if state.player_observation_position().is_none()
        || validate_player_stockpile_access(state, destination).is_err()
    {
        return Vec::new();
    }
    let Some(pack) = state.inventory().get_stockpile(destination) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for method in registries.mining().definitions() {
        for gear in state
            .available_local_equipment()
            .filter(|gear| state.logistics().is_equipment_carried(gear.id()))
        {
            let Ok(provider) = resolve_available_equipment_provider(registries, state, gear.id())
            else {
                continue;
            };
            let Some(CapabilityValue::Mass(maximum)) =
                provider.get_capability(method.max_batch_mass_capability())
            else {
                continue;
            };
            if !matches!(provider.get_capability(method.mass_flow_capability()),Some(CapabilityValue::MassFlow(flow)) if flow.milligrams_per_second()>0)
            {
                continue;
            }
            let ceiling = maximum.min(pack.available_capacity());
            // Keep an explanatory capacity failure rather than a zero-sized action.
            let ceiling = if ceiling.is_zero() { maximum } else { ceiling };
            let mut masses = vec![Mass::from_milligrams(200_000).min(ceiling), ceiling];
            masses.dedup();
            for mass in masses {
                let admission = validate_start_mining(
                    registries,
                    state,
                    method.id(),
                    target,
                    destination,
                    gear.id(),
                    mass,
                );
                let duration = admission
                    .as_ref()
                    .ok()
                    .and_then(|plan| plan.projected_duration());
                result.push(PlayerMiningChoice {
                    method: method.id(),
                    tool: gear.id(),
                    mass,
                    admission: admission.map(|_| ()),
                    duration,
                });
            }
        }
    }
    result
}
