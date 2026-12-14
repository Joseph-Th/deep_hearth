//! Text control of receipt-bound production follow-ups using stable physical IDs.

use super::{AppState, Registries, view};
use deep_hearth::production::{
    ProcessId, ProcessOutputStreamId, ProductionHandoffRequest, ProductionHandoffStatus,
    ProductionJobId, assign_production_handoff, cancel_production_handoff,
    production_handoff_candidates, resume_production_handoff, validate_resume_production_handoff,
};
use deep_hearth::{energy::EnergyStoreId, equipment::EquipmentId, inventory::StockpileId};
use std::fmt::Write as _;

pub(crate) fn handoff_status(registries: &Registries, state: &AppState) -> String {
    let mut out = String::new();
    for entry in state.production().production_handoffs() {
        let r = entry.request();
        let name = registries
            .production()
            .get_process(r.process)
            .expect("authored follow-up")
            .name();
        let status = match entry.status() {
            ProductionHandoffStatus::Armed => "armed; unattended on parent landing".to_owned(),
            ProductionHandoffStatus::AwaitingResume => {
                match validate_resume_production_handoff(registries, state, r.parent) {
                    Ok(()) => format!(
                        "ready; handoff resume {} or matching charge receipt",
                        r.parent.value()
                    ),
                    Err(e) => format!(
                        "manual resume blocked: {e}; automatic retry on matching energy ingress"
                    ),
                }
            }
            ProductionHandoffStatus::ChangedLanding => {
                "blocked: landed parcel merged or changed; cancel and select actual feed".to_owned()
            }
            ProductionHandoffStatus::Running(child) => {
                format!("child job {} active", child.value())
            }
            ProductionHandoffStatus::Complete(child) => {
                format!("complete; child job {}", child.value())
            }
        };
        let _ = writeln!(
            out,
            "Handoff #{} stream {}: {name} | {} g | C{} > C{} E{} H{}{} | {status}.",
            r.parent.value(),
            r.stream.value(),
            view::grams(entry.output().mass()),
            entry.source().value(),
            r.destination.value(),
            r.equipment.value(),
            r.energy.value(),
            r.secondary
                .map_or_else(String::new, |id| format!(" secondary C{}", id.value()))
        );
    }
    out
}

fn positive<T: std::str::FromStr + PartialEq + Default>(s: &str) -> Result<T, String> {
    s.parse::<T>()
        .ok()
        .filter(|id| *id != T::default())
        .ok_or_else(|| "use positive IDs from handoff".to_owned())
}

pub(crate) fn handoff_control(
    session: &mut crate::Session,
    args: &[&str],
) -> Result<String, String> {
    let reg = &session.registries;
    let state = &mut session.state;
    match args {
        [] => {
            let mut out = handoff_status(reg, state);
            for entry in production_handoff_candidates(reg, state) {
                let r = entry.request();
                let name = reg.production().get_process(r.process).expect("authored follow-up").name();
                let _ = writeln!(out, "  handoff {} {} {} {} {} {}{} | {name} | {} g from C{} to C{} | planned; unattended admission at landing", r.parent.value(), r.stream.value(), r.process.value(), r.equipment.value(), r.energy.value(), r.destination.value(), r.secondary.map_or_else(String::new, |id| format!(" secondary {}", id.value())), view::grams(entry.output().mass()), entry.source().value(), r.destination.value());
            }
            if out.is_empty() { out.push_str("No retained or compatible local production handoffs. Start a production batch with stationary output first.\n"); }
            Ok(out)
        }
        ["resume", parent] => {
            let job = resume_production_handoff(reg, state, ProductionJobId::new(positive(parent)?)).map_err(|e| e.to_string())?;
            Ok(format!("Resumed handoff; started child job {}.\n", job.value()))
        }
        ["cancel", parent] => {
            cancel_production_handoff(state, ProductionJobId::new(positive(parent)?)).map_err(|e| e.to_string())?;
            Ok("Cleared handoff intent; admitted jobs retained.\n".to_owned())
        }
        [parent, stream, process, equipment, energy, destination, rest @ ..] => {
            let secondary = match rest {
                [] => None,
                ["secondary", id] => Some(StockpileId::new(positive(id)?)),
                _ => return Err("use optional secondary STOCKPILE_ID".to_owned()),
            };
            let request = ProductionHandoffRequest { parent: ProductionJobId::new(positive(parent)?), stream: ProcessOutputStreamId::new(positive(stream)?), process: ProcessId::new(positive(process)?), equipment: EquipmentId::new(positive(equipment)?), energy: EnergyStoreId::new(positive(energy)?), destination: StockpileId::new(positive(destination)?), secondary };
            assign_production_handoff(reg, state, request).map_err(|e| e.to_string())?;
            Ok(format!("Armed unattended production handoff #{}; no future resources reserved.\n{}", request.parent.value(), handoff_status(reg, state)))
        }
        _ => Err("usage: handoff [JOB STREAM PROCESS EQUIPMENT_ID ENERGY_ID STOCKPILE_ID [secondary STOCKPILE_ID] | resume JOB | cancel JOB]".to_owned()),
    }
}
