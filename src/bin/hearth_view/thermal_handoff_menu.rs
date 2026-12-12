//! Receipt-bound thermal follow-up controls.

use super::{Action, CraftRow, ThermalAction, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::production::{
    ThermalHandoff, ThermalHandoffRequest, ThermalHandoffStatus, assign_thermal_handoff,
    cancel_thermal_handoff, resume_thermal_handoff, thermal_handoff_candidates,
    validate_resume_thermal_handoff,
};

pub(super) fn assign(scene: &mut Scene, request: ThermalHandoffRequest) -> Result<String, String> {
    assign_thermal_handoff(&scene.registries, &mut scene.state, request)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Armed handoff #{}; no future reservations",
        request.parent.value()
    ))
}

pub(super) fn control(
    scene: &mut Scene,
    expected: &ThermalHandoff,
    resume: bool,
) -> Result<String, String> {
    let parent = expected.request().parent;
    if scene.state.production().thermal_handoff(parent) != Some(expected) {
        return Err("Handoff changed; refresh K".to_owned());
    }
    if resume {
        let child = resume_thermal_handoff(&scene.registries, &mut scene.state, parent)
            .map_err(|e| e.to_string())?;
        Ok(format!("Started follow-up job {}", child.value()))
    } else {
        cancel_thermal_handoff(&mut scene.state, parent).map_err(|e| e.to_string())?;
        Ok("Cleared handoff intent; admitted jobs retained".to_owned())
    }
}

pub(super) fn rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    for entry in scene.state.production().thermal_handoffs() {
        let r = entry.request();
        let icon = Icon::Recipe(r.process);
        let status = match entry.status() {
            ThermalHandoffStatus::Armed => "awaiting landing".to_owned(),
            ThermalHandoffStatus::AwaitingResume => {
                validate_resume_thermal_handoff(reg, &scene.state, r.parent)
                    .map_or_else(|e| e.to_string(), |_| "ready to resume".to_owned())
            }
            ThermalHandoffStatus::ChangedLanding => "parcel merged or changed".to_owned(),
            ThermalHandoffStatus::Running(child) => format!("child {} active", child.value()),
            ThermalHandoffStatus::Complete(child) => format!("child {} complete", child.value()),
        };
        rows.push(CraftRow {
            label: format!(
                "Handoff #{} | {} | {status}",
                r.parent.value(),
                reg.production()
                    .get_process(r.process)
                    .expect("authored recipe")
                    .name()
            ),
            icon,
            action: None,
        });
        if entry.status() == ThermalHandoffStatus::AwaitingResume {
            rows.push(CraftRow {
                label: format!("Resume handoff #{}", r.parent.value()),
                icon,
                action: Some(Action::Thermal(ThermalAction::ControlHandoff(
                    Box::new(entry.clone()),
                    true,
                ))),
            });
        }
        rows.push(CraftRow {
            label: format!("Clear handoff #{} (keeps admitted jobs)", r.parent.value()),
            icon,
            action: Some(Action::Thermal(ThermalAction::ControlHandoff(
                Box::new(entry.clone()),
                false,
            ))),
        });
    }
    for entry in thermal_handoff_candidates(reg, &scene.state) {
        let r = entry.request();
        let name = reg
            .production()
            .get_process(r.process)
            .expect("authored recipe")
            .name();
        rows.push(CraftRow {
            label: format!(
                "Follow #{}:{} {} | {name} > #{} E{} H{} | planned",
                r.parent.value(),
                r.stream.value(),
                grams(entry.output().mass()),
                r.destination.value(),
                r.equipment.value(),
                r.energy.value()
            ),
            icon: Icon::Recipe(r.process),
            action: Some(Action::Thermal(ThermalAction::AssignHandoff(r))),
        });
    }
}
