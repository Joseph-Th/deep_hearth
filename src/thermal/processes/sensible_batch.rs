//! Pure sensible-heating batch physics shared by runtime resolution and persistence replay.

use super::cohorts::PreservedMaterialCohorts;
use super::registry::HeatConversion;
use crate::core::quantity::{Energy, PreciseEnergy, Temperature};
use crate::inventory::ConsumedMaterialTrace;
use crate::material::{CommodityKey, MaterialLotSpec, MaterialLotSpecError, MaterialRegistry};

use super::super::physics::calculate_phase_sensible_heat_precise;
use super::super::{HeatDirection, PhaseSensibleHeatError, SensibleHeatError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SensibleHeatingBatchError {
    WrongConversionInput {
        expected: CommodityKey,
        actual: CommodityKey,
    },
    BelowConversionTemperature {
        required: Temperature,
        actual: Temperature,
    },
    TargetBelowInputTemperature {
        current: Temperature,
        target: Temperature,
    },
    Heat(PhaseSensibleHeatError),
    ArithmeticOverflow,
    Output(MaterialLotSpecError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ResolvedSensibleHeatingBatch {
    required_energy: Energy,
    outputs: Vec<MaterialLotSpec>,
}

impl ResolvedSensibleHeatingBatch {
    pub(super) const fn required_energy(&self) -> Energy {
        self.required_energy
    }

    pub(super) fn into_outputs(self) -> Vec<MaterialLotSpec> {
        self.outputs
    }
}

/// Resolves material-specific sensible heat and the exact conserved output snapshot for one batch.
pub(super) fn resolve_sensible_heating_batch(
    materials: &MaterialRegistry,
    inputs: &[ConsumedMaterialTrace],
    target: Temperature,
    conversion: Option<HeatConversion>,
) -> Result<ResolvedSensibleHeatingBatch, SensibleHeatingBatchError> {
    if let Some(conversion) = conversion
        && target < conversion.minimum_temperature()
    {
        return Err(SensibleHeatingBatchError::BelowConversionTemperature {
            required: conversion.minimum_temperature(),
            actual: target,
        });
    }
    let mut required_energy = PreciseEnergy::ZERO;
    let mut output_cohorts = PreservedMaterialCohorts::default();

    for trace in inputs {
        let profile = trace.profile();
        let output_commodity = if let Some(conversion) = conversion {
            if profile.commodity() != conversion.input() {
                return Err(SensibleHeatingBatchError::WrongConversionInput {
                    expected: conversion.input(),
                    actual: profile.commodity(),
                });
            }
            conversion.output()
        } else {
            profile.commodity()
        };
        if target < profile.temperature() {
            return Err(SensibleHeatingBatchError::TargetBelowInputTemperature {
                current: profile.temperature(),
                target,
            });
        }
        let (heat, direction) = calculate_phase_sensible_heat_precise(
            materials,
            trace.mass(),
            profile.commodity(),
            profile.composition(),
            profile.temperature(),
            target,
        )
        .map_err(SensibleHeatingBatchError::Heat)?;
        debug_assert!(matches!(
            direction,
            HeatDirection::None | HeatDirection::IntoMaterial
        ));
        required_energy = required_energy
            .checked_add(heat)
            .ok_or(SensibleHeatingBatchError::ArithmeticOverflow)?;

        output_cohorts
            .add(output_commodity, trace)
            .ok_or(SensibleHeatingBatchError::ArithmeticOverflow)?;
    }

    let outputs = output_cohorts
        .into_outputs(target)
        .map_err(SensibleHeatingBatchError::Output)?;

    let femtojoule_remainder = required_energy.femtojoule_remainder();
    let required_energy =
        required_energy
            .whole_nanojoules()
            .ok_or(SensibleHeatingBatchError::Heat(
                PhaseSensibleHeatError::Heat(SensibleHeatError::FractionalNanojoule {
                    femtojoule_remainder,
                }),
            ))?;

    Ok(ResolvedSensibleHeatingBatch {
        required_energy,
        outputs,
    })
}
