//! Two-reactant lead precipitation and sealed oxide reduction.

use super::super::capabilities::{
    CAPABILITY_OXIDE_REDUCTION_FLOW, CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
    CAPABILITY_THERMAL_BATCH, CAPABILITY_THERMAL_MAX_TEMPERATURE,
};
use super::{
    PROCESS_PRECIPITATE_LEAD_FROM_GALENA, PROCESS_REDUCE_CASSITERITE, PROCESS_REDUCE_HEMATITE,
    mass_flow_resolver_requirements,
};
use crate::capability::{
    CapabilityComparison, CapabilityId, CapabilityRequirement, CapabilityValue,
};
use crate::core::quantity::Temperature;
use crate::production::{ProcessDefinition, ProcessId};

fn reaction(process: ProcessId, name: &str, flow: CapabilityId) -> ProcessDefinition {
    let mut requirements = mass_flow_resolver_requirements(flow, CAPABILITY_THERMAL_BATCH);
    requirements.push(CapabilityRequirement::new(
        CAPABILITY_THERMAL_MAX_TEMPERATURE,
        CapabilityComparison::AtLeast,
        CapabilityValue::Temperature(Temperature::from_millikelvin(1_325_000)),
    ));
    ProcessDefinition::new(process, name, requirements)
}

pub(super) fn definitions() -> [ProcessDefinition; 3] {
    [
        reaction(
            PROCESS_PRECIPITATE_LEAD_FROM_GALENA,
            "precipitate lead from crushed galena and iron",
            CAPABILITY_SULFIDE_PRECIPITATION_FLOW,
        ),
        reaction(
            PROCESS_REDUCE_HEMATITE,
            "reduce crushed hematite to solid iron bloom",
            CAPABILITY_OXIDE_REDUCTION_FLOW,
        ),
        reaction(
            PROCESS_REDUCE_CASSITERITE,
            "reduce crushed cassiterite with graphite",
            CAPABILITY_OXIDE_REDUCTION_FLOW,
        ),
    ]
}
