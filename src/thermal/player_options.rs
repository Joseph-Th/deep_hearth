//! Actor-local thermal batch discovery shared by player clients.
//!
//! Projection is read-only; every displayed choice is checked by the same
//! start operation that will reserve actual input, energy and output custody.

use crate::core::quantity::{Energy, Mass, Temperature};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::energy::EnergyStoreId;
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::logistics::PlayerInventoryProjection;
use crate::material::{CommodityKey, MaterialPhase};
use crate::production::{ProcessId, ValidatedStartProcess};
use crate::registry::Registries;

use super::{
    CastingResolutionError, MeltingResolutionError, PlayerThermalBatchError,
    SensibleCoolingResolutionError, SensibleHeatingResolutionError,
    validate_start_player_thermal_batch_from_stack,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerThermalRecipe {
    pub process: ProcessId,
    pub inputs: Vec<CommodityKey>,
    pub target: Temperature,
    pub output_phase: MaterialPhase,
    require_hotter: bool,
    firing: bool,
}

impl PlayerThermalRecipe {
    pub fn matches(&self, stack: &MaterialStackProjection) -> bool {
        self.inputs.contains(&stack.commodity())
            && (!self.require_hotter || stack.temperature() > self.target)
    }

    /// Whether firing output can cool passively at this destination under
    /// the current generated-air conditions. Other thermal recipes return None.
    pub fn firing_ambient_cooling(
        &self,
        registries: &Registries,
        state: &AppState,
        destination: StockpileId,
    ) -> Option<bool> {
        self.firing.then(|| {
            crate::inventory::ambient_at_ground(registries, state, destination, state.tick())
                .is_some_and(|air| air <= crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE)
        })
    }

    /// Fired ware can cool passively only in stationary open ground custody.
    /// Offer that route ahead of pack output; include other phase-compatible
    /// destinations so canonical admission can explain temperature/capacity.
    pub fn destinations(
        &self,
        state: &AppState,
        inventory: &PlayerInventoryProjection,
    ) -> Vec<StockpileId> {
        let pack = inventory.carried().stockpile();
        let mut ids = std::iter::once(inventory.carried())
            .chain(inventory.local_containers())
            .filter_map(|container| {
                let id = container.stockpile();
                state
                    .inventory()
                    .get_stockpile(id)?
                    .storage_profile()
                    .can_store_phase(self.output_phase)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        if self.firing {
            ids.sort_by_key(|id| {
                if *id == pack {
                    1
                } else if state
                    .inventory()
                    .get_stockpile(*id)
                    .is_some_and(|pile| pile.enclosure().is_none() && pile.supported_by().is_none())
                {
                    0
                } else {
                    2
                }
            });
        }
        ids
    }
}

pub fn player_thermal_recipes(registries: &Registries) -> Vec<PlayerThermalRecipe> {
    let firing = registries
        .thermal()
        .sensible_heating_definitions()
        .filter_map(|definition| {
            let conversion = definition.firing_conversion()?;
            Some(PlayerThermalRecipe {
                process: definition.process(),
                inputs: vec![conversion.input()],
                target: conversion.minimum_temperature(),
                output_phase: MaterialPhase::Solid,
                require_hotter: false,
                firing: true,
            })
        });
    let cooling = registries
        .thermal()
        .sensible_cooling_definitions()
        .map(|definition| PlayerThermalRecipe {
            process: definition.process(),
            inputs: vec![definition.commodity()],
            target: definition.target_temperature(),
            output_phase: MaterialPhase::Solid,
            require_hotter: true,
            firing: false,
        });
    let melting = registries
        .thermal()
        .melting_definitions()
        .map(|definition| PlayerThermalRecipe {
            process: definition.process(),
            inputs: definition
                .solid_forms()
                .iter()
                .map(|form| CommodityKey::new(definition.material(), *form))
                .collect(),
            target: registries
                .materials()
                .get_material(definition.material())
                .expect("authored melting material")
                .properties()
                .thermal()
                .melting_point()
                .expect("authored fusion temperature"),
            output_phase: MaterialPhase::Liquid,
            require_hotter: false,
            firing: false,
        });
    let casting = registries
        .thermal()
        .casting_definitions()
        .map(|definition| PlayerThermalRecipe {
            process: definition.process(),
            inputs: vec![CommodityKey::new(
                definition.material(),
                definition.liquid_form(),
            )],
            target: definition.output_temperature(),
            output_phase: MaterialPhase::Solid,
            require_hotter: false,
            firing: false,
        });
    firing
        .chain(cooling)
        .chain(melting)
        .chain(casting)
        .collect()
}

/// Exact schedule and energy consequences of a currently admissible batch.
/// This projection reserves nothing and does not authorize later execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerThermalBatchPreview {
    pub duration: TickSpan,
    pub consumed_energy: Option<Energy>,
    pub released_energy: Option<Energy>,
}

impl PlayerThermalBatchPreview {
    fn from_validated(plan: ValidatedStartProcess) -> Self {
        let job = plan.planned_job();
        Self {
            duration: job.active_duration(),
            consumed_energy: job.consumed_energy().map(|trace| trace.energy()),
            released_energy: job.released_energy().map(|trace| trace.energy()),
        }
    }
}

pub struct PlayerThermalBatchChoice {
    pub mass: Mass,
    pub equipment: EquipmentId,
    pub energy: EnergyStoreId,
    pub destination: StockpileId,
    pub admission: Result<PlayerThermalBatchPreview, PlayerThermalBatchError>,
}

fn batch_limit(error: &PlayerThermalBatchError) -> Option<Mass> {
    match error {
        PlayerThermalBatchError::Firing(
            SensibleHeatingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Cooling(
            SensibleCoolingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Melting(
            MeltingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        )
        | PlayerThermalBatchError::Casting(
            CastingResolutionError::BatchMassExceedsEquipmentCapacity { maximum, .. },
        ) => Some(*maximum),
        _ => None,
    }
}

/// Enumerate compatible exact-local station/store pairs for a specific observed
/// stack and destination. A rejected full stack is retained for explanation;
/// an equipment-limited smaller choice is independently validated, not inferred.
pub fn player_thermal_batch_choices(
    registries: &Registries,
    state: &AppState,
    recipe: &PlayerThermalRecipe,
    stack: &MaterialStackProjection,
    destination: StockpileId,
) -> Vec<PlayerThermalBatchChoice> {
    let Some(topology) = registries.process_topology(recipe.process) else {
        return Vec::new();
    };
    if !recipe.matches(stack) {
        return Vec::new();
    }
    let mut choices = Vec::new();
    for station in state.available_local_equipment().filter(|record| {
        !state.logistics().is_equipment_carried(record.id())
            && topology.nominal_providers().contains(&record.definition())
    }) {
        for energy in state.available_local_energy_stores().filter(|store| {
            topology
                .compatible_energy_stores()
                .contains(&store.definition())
        }) {
            let make = |mass| PlayerThermalBatchChoice {
                mass,
                equipment: station.id(),
                energy: energy.id(),
                destination,
                admission: validate_start_player_thermal_batch_from_stack(
                    registries,
                    state,
                    recipe.process,
                    stack,
                    mass,
                    station.id(),
                    energy.id(),
                    destination,
                )
                .map(PlayerThermalBatchPreview::from_validated),
            };
            let full = make(stack.mass());
            let limit = full.admission.as_ref().err().and_then(batch_limit);
            choices.push(full);
            if let Some(mass) = limit.filter(|mass| !mass.is_zero() && *mass < stack.mass()) {
                choices.push(make(mass));
            }
        }
    }
    choices
}
