//! Receipt-bound production follow-up controls.

use super::{Action, CraftRow, ThermalAction, grams};
use crate::{icons::Icon, scene::Scene};
use deep_hearth::production::{
    ProductionHandoff, ProductionHandoffRequest, ProductionHandoffStatus,
    assign_production_handoff, cancel_production_handoff, production_handoff_candidates,
    resume_production_handoff, validate_resume_production_handoff,
};

pub(super) fn assign(
    scene: &mut Scene,
    request: ProductionHandoffRequest,
) -> Result<String, String> {
    assign_production_handoff(&scene.registries, &mut scene.state, request)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Armed unattended handoff #{}; no future reservations",
        request.parent.value()
    ))
}

pub(super) fn control(
    scene: &mut Scene,
    expected: &ProductionHandoff,
    resume: bool,
) -> Result<String, String> {
    let parent = expected.request().parent;
    if scene.state.production().production_handoff(parent) != Some(expected) {
        return Err("Handoff changed; refresh K".to_owned());
    }
    if resume {
        let child = resume_production_handoff(&scene.registries, &mut scene.state, parent)
            .map_err(|e| e.to_string())?;
        Ok(format!("Started follow-up job {}", child.value()))
    } else {
        cancel_production_handoff(&mut scene.state, parent).map_err(|e| e.to_string())?;
        Ok("Cleared handoff intent; admitted jobs retained".to_owned())
    }
}

pub(super) fn rows(scene: &Scene, rows: &mut Vec<CraftRow>) {
    let reg = &scene.registries;
    for entry in scene.state.production().production_handoffs() {
        let r = entry.request();
        let icon = Icon::Recipe(r.process);
        let status = match entry.status() {
            ProductionHandoffStatus::Armed => "unattended on landing".to_owned(),
            ProductionHandoffStatus::AwaitingResume => {
                validate_resume_production_handoff(reg, &scene.state, r.parent).map_or_else(
                    |e| format!("manual resume: {e}; retry on charge"),
                    |_| "ready; resume or retry on charge".to_owned(),
                )
            }
            ProductionHandoffStatus::ChangedLanding => "parcel merged or changed".to_owned(),
            ProductionHandoffStatus::Running(child) => format!("child {} active", child.value()),
            ProductionHandoffStatus::Complete(child) => format!("child {} complete", child.value()),
        };
        rows.push(CraftRow {
            label: format!(
                "Handoff #{} | {}{} | {status}",
                r.parent.value(),
                reg.production()
                    .get_process(r.process)
                    .expect("authored recipe")
                    .name(),
                r.secondary
                    .map_or_else(String::new, |id| format!(" W#{}", id.value()))
            ),
            icon,
            action: None,
        });
        if entry.status() == ProductionHandoffStatus::AwaitingResume {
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
    for entry in production_handoff_candidates(reg, &scene.state) {
        let r = entry.request();
        let name = reg
            .production()
            .get_process(r.process)
            .expect("authored recipe")
            .name();
        rows.push(CraftRow {
            label: format!(
                "Follow #{}:{} {} | {name} > #{} E{} H{}{} | unattended on landing",
                r.parent.value(),
                r.stream.value(),
                grams(entry.output().mass()),
                r.destination.value(),
                r.equipment.value(),
                r.energy.value(),
                r.secondary
                    .map_or_else(String::new, |id| format!(" W#{}", id.value()))
            ),
            icon: Icon::Recipe(r.process),
            action: Some(Action::Thermal(ThermalAction::AssignHandoff(r))),
        });
    }
}
