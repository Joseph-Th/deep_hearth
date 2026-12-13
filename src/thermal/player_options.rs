//! Actor-local thermal batch discovery shared by player clients.
//!
//! Projection is read-only; every displayed choice is checked by the same
//! start operation that will reserve actual input, energy and output custody.

use crate::core::quantity::{Energy, Mass, Temperature};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::energy::{EnergySinkError, EnergyStoreId, EnergySupplyError};
use crate::equipment::EquipmentId;
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::logistics::PlayerInventoryProjection;
use crate::material::{CommodityKey, MaterialPhase};
use crate::production::{
    ProcessId, StartPlayerProcessError, StartProcessError, ValidatedStartProcess,
};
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
    /// Authored product, including unchanged commodity for sensible cooling.
    pub output: CommodityKey,
    pub target: Temperature,
    pub output_phase: MaterialPhase,
    require_hotter: bool,
    conversion: bool,
}

impl PlayerThermalRecipe {
    pub(crate) fn matches_output_spec(&self, spec: &crate::material::MaterialLotSpec) -> bool {
        self.inputs.contains(&spec.commodity())
            && (!self.require_hotter || spec.temperature() > self.target)
    }

    pub fn matches(&self, stack: &MaterialStackProjection) -> bool {
        self.inputs.contains(&stack.commodity())
            && (!self.require_hotter || stack.temperature() > self.target)
    }

    /// Whether converted output can cool passively at this destination under
    /// the current generated-air conditions. Other thermal recipes return None.
    pub fn conversion_ambient_cooling(
        &self,
        registries: &Registries,
        state: &AppState,
        destination: StockpileId,
    ) -> Option<bool> {
        self.conversion.then(|| {
            let limit = registries
                .survival()
                .get_food(self.output)
                .map(|food| food.consumption_temperature().maximum())
                .unwrap_or(crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE)
                .min(crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE);
            crate::inventory::ambient_at_ground(registries, state, destination, state.tick())
                .is_some_and(|air| air.max(Temperature::from_millikelvin(293_150)) <= limit)
        })
    }

    /// Heat-converted solids can cool passively only in stationary open ground custody.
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
        if self.conversion {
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
    let conversions = registries
        .thermal()
        .sensible_heating_definitions()
        .filter_map(|definition| {
            let conversion = definition.heat_conversion()?;
            Some(PlayerThermalRecipe {
                process: definition.process(),
                inputs: vec![conversion.input()],
                output: conversion.output(),
                target: conversion.minimum_temperature(),
                output_phase: MaterialPhase::Solid,
                require_hotter: false,
                conversion: true,
            })
        });
    let cooling = registries
        .thermal()
        .sensible_cooling_definitions()
        .map(|definition| PlayerThermalRecipe {
            process: definition.process(),
            inputs: vec![definition.commodity()],
            output: definition.commodity(),
            target: definition.target_temperature(),
            output_phase: definition.phase(),
            require_hotter: true,
            conversion: false,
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
            output: CommodityKey::new(definition.material(), definition.liquid_form()),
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
            conversion: false,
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
            output: CommodityKey::new(definition.material(), definition.solid_form()),
            target: definition.output_temperature(),
            output_phase: MaterialPhase::Solid,
            require_hotter: false,
            conversion: false,
        });
    conversions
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
        PlayerThermalBatchError::Heating(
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

/// Choose another candidate from a mass-dependent rejection. The ratio is only
/// a search hint: whole-nanojoule rounding, mixed lot slices and deferred sink
/// recovery can change admission. Never expose an unvalidated candidate as ready.
fn smaller_candidate(mass: Mass, error: &PlayerThermalBatchError) -> Option<Mass> {
    if let Some(limit) = batch_limit(error) {
        return (!limit.is_zero() && limit < mass).then_some(limit);
    }
    let current = mass.milligrams();
    let estimate = match error {
        PlayerThermalBatchError::Heating(SensibleHeatingResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        ))
        | PlayerThermalBatchError::Melting(MeltingResolutionError::Energy(
            EnergySupplyError::InsufficientEnergy {
                available,
                requested,
                ..
            },
        )) => {
            if available.is_zero() {
                return None;
            }
            u128::from(current)
                .checked_mul(available.nanojoules())
                .and_then(|scaled| scaled.checked_div(requested.nanojoules()))
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or(current / 2)
        }
        PlayerThermalBatchError::Cooling(SensibleCoolingResolutionError::EnergySink(
            EnergySinkError::InsufficientCapacity { .. },
        ))
        | PlayerThermalBatchError::Casting(CastingResolutionError::EnergySink(
            EnergySinkError::InsufficientCapacity { .. },
        )) => current / 2,
        PlayerThermalBatchError::Start(StartPlayerProcessError::Process(
            StartProcessError::CapacityExceeded {
                capacity,
                committed_after_consumption,
                requested_inbound,
                ..
            },
        )) => {
            let headroom = capacity.checked_sub(*committed_after_consumption)?;
            u64::try_from(
                u128::from(current) * u128::from(headroom.milligrams())
                    / u128::from(requested_inbound.milligrams().max(1)),
            )
            .unwrap_or(current / 2)
        }
        _ => return None,
    };
    let next = estimate.min(current.saturating_sub(1));
    (next != 0).then_some(Mass::from_milligrams(next))
}

/// Enumerate compatible exact-local station/store pairs for a specific observed
/// stack and destination. A rejected full stack is retained for explanation.
/// Independently validate a bounded sequence of smaller mass candidates for
/// equipment, finite energy and output capacity limits, not a claimed maximum.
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
            let mut choice = make(stack.mass());
            // Keep the original rejection and a bounded set of retryable choices.
            for _ in 0..4 {
                let next = choice
                    .admission
                    .as_ref()
                    .err()
                    .and_then(|error| smaller_candidate(choice.mass, error));
                choices.push(choice);
                let Some(mass) = next else {
                    break;
                };
                choice = make(mass);
                if choice.admission.is_ok() {
                    choices.push(choice);
                    break;
                }
            }
        }
    }
    choices
}
