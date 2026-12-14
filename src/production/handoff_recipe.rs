//! Authored handoff recipe eligibility and canonical downstream admission.

use super::ProductionHandoffRequest;
use crate::capability::{CapabilityId, CapabilityValue};
use crate::core::{quantity::Mass, state::AppState};
use crate::inventory::{MaterialStackProjection, StockpileId};
use crate::material::{MaterialLotSpec, MaterialPhase, ParticleSizeRange};
use crate::ore_processing::{
    ExactPoweredOreRoute, resolve_representable_screening_mass, validate_exact_order_ore_batch,
};
use crate::production::{
    LocalOrderError, OrderAdmission, ProcessId, ProcessOutputStreamId, ValidatedStartProcess,
};
use crate::registry::Registries;
use crate::thermal::{PlayerThermalTarget, player_thermal_recipes, validate_order_thermal_batch};

fn batch_capacity_capability(registries: &Registries, process: ProcessId) -> Option<CapabilityId> {
    let thermal = registries.thermal();
    let ore = registries.ore_processing();
    thermal
        .get_casting(process)
        .map(|def| def.max_batch_mass_capability())
        .or_else(|| {
            thermal
                .get_melting(process)
                .map(|def| def.max_batch_mass_capability())
        })
        .or_else(|| {
            thermal
                .get_sensible_heating(process)
                .map(|def| def.max_batch_mass_capability())
        })
        .or_else(|| {
            thermal
                .get_sensible_cooling(process)
                .map(|def| def.max_batch_mass_capability())
        })
        .or_else(|| {
            ore.get_comminution(process)
                .map(|def| def.max_batch_mass_capability())
        })
        .or_else(|| {
            ore.get_constituent_separation(process)
                .map(|def| def.max_batch_mass_capability())
        })
        .or_else(|| {
            ore.get_screening(process)
                .map(|def| def.max_batch_mass_capability())
        })
}

pub(super) struct HandoffRecipe {
    pub(super) process: ProcessId,
    pub(super) output_phase: MaterialPhase,
    pub(super) secondary_stream: Option<ProcessOutputStreamId>,
    powered_ore: bool,
}

fn within_range(spec: &MaterialLotSpec, range: Option<ParticleSizeRange>) -> bool {
    range.is_none_or(|range| {
        spec.particle_size().is_some_and(|size| {
            size.minimum_diameter() >= range.minimum_diameter()
                && size.maximum_diameter() <= range.maximum_diameter()
        })
    })
}

impl HandoffRecipe {
    pub(super) fn matching(
        registries: &Registries,
        process: ProcessId,
        spec: &MaterialLotSpec,
    ) -> Option<Self> {
        if let Some(recipe) = player_thermal_recipes(registries)
            .into_iter()
            .find(|recipe| recipe.process == process && recipe.matches_output_spec(spec))
        {
            return Some(Self {
                process,
                output_phase: recipe.output_phase,
                secondary_stream: None,
                powered_ore: false,
            });
        }
        Self::matching_ore(registries, process, spec)
    }

    fn matching_ore(
        registries: &Registries,
        process: ProcessId,
        spec: &MaterialLotSpec,
    ) -> Option<Self> {
        let ore = registries.ore_processing();
        let form = spec.commodity().form();
        let secondary_stream = if let Some(def) = ore.get_comminution(process) {
            if def.input_form() != form || !within_range(spec, def.input_particle_size_range()) {
                return None;
            }
            None
        } else if let Some(def) = ore.get_constituent_separation(process) {
            let target = def.target_material();
            let ppm = spec.composition().parts_per_million(target);
            if def.input_form() != form
                || !within_range(spec, def.input_particle_size_range())
                || (def.requires_target_host() && spec.commodity().material() != target)
                || ppm == 1_000_000
                || def
                    .maximum_homogeneous_target_recovery_from_feed(spec.mass(), ppm)
                    .is_none_or(|mass| mass.is_zero())
            {
                return None;
            }
            Some(crate::ore_processing::ConstituentSeparationProcessDefinition::RESIDUE_STREAM)
        } else if let Some(def) = ore.get_screening(process) {
            if def.input_form() != form
                || resolve_representable_screening_mass(
                    def,
                    spec.particle_size_distribution()?,
                    spec.mass(),
                )
                .ok()?
                    != spec.mass()
            {
                return None;
            }
            Some(crate::ore_processing::ScreeningProcessDefinition::OVERSIZE_STREAM)
        } else {
            return None;
        };
        Some(Self {
            process,
            output_phase: MaterialPhase::Solid,
            secondary_stream,
            powered_ore: true,
        })
    }

    pub(super) fn matching_recipes(registries: &Registries, spec: &MaterialLotSpec) -> Vec<Self> {
        let mut recipes = player_thermal_recipes(registries)
            .into_iter()
            .filter(|recipe| recipe.matches_output_spec(spec))
            .map(|recipe| Self {
                process: recipe.process,
                output_phase: recipe.output_phase,
                secondary_stream: None,
                powered_ore: false,
            })
            .collect::<Vec<_>>();
        let ore = registries.ore_processing();
        let processes = ore
            .comminution_definitions()
            .map(|def| def.process())
            .chain(
                ore.constituent_separation_definitions()
                    .map(|def| def.process()),
            )
            .chain(ore.screening_definitions().map(|def| def.process()));
        recipes
            .extend(processes.filter_map(|process| Self::matching_ore(registries, process, spec)));
        recipes
    }

    pub(super) fn accepts_secondary(&self, secondary: Option<StockpileId>) -> bool {
        secondary.is_none() || self.secondary_stream.is_some()
    }

    /// A planned handoff may wait for future charge, repairs, or free space,
    /// but an entire parcel must fit the station's pristine authored limit.
    pub(super) fn nominal_batch_capacity(
        &self,
        registries: &Registries,
        equipment: crate::equipment::EquipmentDefinitionId,
    ) -> Option<Mass> {
        let capability = batch_capacity_capability(registries, self.process)?;
        let definition = registries.equipment().get_equipment(equipment)?;
        match definition.capabilities().get_capability(capability)? {
            CapabilityValue::Mass(maximum) => Some(maximum),
            _ => None,
        }
    }

    pub(super) fn validate_start(
        &self,
        registries: &Registries,
        state: &AppState,
        request: ProductionHandoffRequest,
        stack: &MaterialStackProjection,
        mass: Mass,
        admission: OrderAdmission,
    ) -> Result<ValidatedStartProcess, LocalOrderError> {
        if self.powered_ore {
            validate_exact_order_ore_batch(
                registries,
                state,
                stack,
                mass,
                ExactPoweredOreRoute {
                    process: request.process,
                    equipment: request.equipment,
                    store: request.energy,
                    destination: request.destination,
                    secondary: request.secondary,
                },
                admission,
            )
            .map_err(LocalOrderError::Ore)
        } else {
            validate_order_thermal_batch(
                registries,
                state,
                PlayerThermalTarget::Authored(request.process),
                stack,
                mass,
                request.equipment,
                request.energy,
                request.destination,
                admission,
            )
            .map_err(LocalOrderError::Thermal)
        }
    }
}
