//! Discrete pointed use of existing material-backed structural controls.

use crate::core::state::AppState;
use crate::registry::Registries;
use crate::simulation::SecondaryActionOutcome;
use crate::spatial::ViewDirection;
use crate::structural::{
    StructuralElementId, validate_channel_gate_change, validate_conductor_switch_change,
    validate_shaft_coupling_change, validate_timber_gate_change,
};

pub(super) enum PointedControl {
    Gate(StructuralElementId, bool),
    Switch(StructuralElementId, bool),
    Shaft(StructuralElementId, bool),
    TimberGate(StructuralElementId, bool),
    Ambiguous(usize),
}

pub(super) fn pointed_control(
    registries: &Registries,
    state: &AppState,
    direction: ViewDirection,
) -> Option<PointedControl> {
    let element =
        match super::super::project_pointed_structural_break_target(registries, state, direction) {
            Ok(Some(element)) => element,
            Ok(None) => return None,
            Err(count) => return Some(PointedControl::Ambiguous(count)),
        };
    let member = state.structures().get_element(element)?;
    if member.has_timber_gate() {
        Some(PointedControl::TimberGate(
            element,
            !member.timber_gate_open(),
        ))
    } else if member.has_channel_gate() {
        Some(PointedControl::Gate(element, !member.channel_gate_closed()))
    } else if member.has_conductor_switch() {
        Some(PointedControl::Switch(
            element,
            !member.conductor_switch_open(),
        ))
    } else if member.has_shaft_coupling() {
        Some(PointedControl::Shaft(
            element,
            !member.shaft_coupling_disengaged(),
        ))
    } else {
        None
    }
}

impl PointedControl {
    pub(super) fn execute(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> SecondaryActionOutcome {
        let (element, plan, success) = match self {
            Self::Gate(element, closed) => (
                element,
                validate_channel_gate_change(registries, state, element, closed),
                SecondaryActionOutcome::ChannelGateChanged { element, closed },
            ),
            Self::Switch(element, open) => (
                element,
                validate_conductor_switch_change(registries, state, element, open),
                SecondaryActionOutcome::ConductorSwitchChanged { element, open },
            ),
            Self::Shaft(element, disengaged) => (
                element,
                validate_shaft_coupling_change(registries, state, element, disengaged),
                SecondaryActionOutcome::ShaftCouplingChanged {
                    element,
                    disengaged,
                },
            ),
            Self::TimberGate(element, open) => (
                element,
                validate_timber_gate_change(registries, state, element, open),
                SecondaryActionOutcome::TimberGateChanged { element, open },
            ),
            Self::Ambiguous(count) => {
                return SecondaryActionOutcome::AmbiguousUtilityTarget { count };
            }
        };
        match plan.and_then(|validated| validated.commit(state)) {
            Ok(()) => success,
            Err(error) => SecondaryActionOutcome::UtilityControlRejected { element, error },
        }
    }
}
