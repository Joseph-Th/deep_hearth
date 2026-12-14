//! Text control of receipt-bound production follow-ups using stable physical IDs.

use super::{AppState, Registries, view};
use deep_hearth::production::{
    ProcessId, ProcessOutputStreamId, ProductionHandoffRequest, ProductionHandoffStatus,
    ProductionJobId, assign_production_handoff, assign_recurring_ore_handoff,
    cancel_production_handoff, production_handoff_candidates, recurring_ore_handoff_candidate,
    resume_production_handoff, validate_automatic_production_handoff,
    validate_resume_production_handoff,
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
                    Err(_) => match validate_automatic_production_handoff(
                        registries, state, r.parent,
                    ) {
                        Ok(()) => {
                            "ready for matching energy ingress; manual resume requires local access"
                                .to_owned()
                        }
                        Err(e) => format!("automatic retry blocked: {e}"),
                    },
                }
            }
            ProductionHandoffStatus::ChangedLanding => {
                "blocked: landed parcel merged or changed; cancel and select actual feed".to_owned()
            }
            ProductionHandoffStatus::Running(child) => {
                format!("child job {} active", child.value())
            }
            ProductionHandoffStatus::Complete(child) => {
                if entry.recurring_order().is_some() {
                    format!(
                        "child job {} complete; waiting for next upstream admission",
                        child.value()
                    )
                } else {
                    format!("complete; child job {}", child.value())
                }
            }
        };
        let _ = writeln!(
            out,
            "Handoff #{} stream {}: {name} | {} g | C{} > C{} E{} H{}{}{} | {status}.",
            r.parent.value(),
            r.stream.value(),
            view::grams(entry.output().mass()),
            entry.source().value(),
            r.destination.value(),
            r.equipment.value(),
            r.energy.value(),
            r.secondary
                .map_or_else(String::new, |id| format!(" secondary C{}", id.value())),
            entry
                .recurring_order()
                .map_or_else(String::new, |id| format!(
                    " | serial ore order #{}",
                    id.value()
                ))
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

fn parse_route(args: &[&str]) -> Result<ProductionHandoffRequest, String> {
    let [
        parent,
        stream,
        process,
        equipment,
        energy,
        destination,
        rest @ ..,
    ] = args
    else {
        return Err("usage: handoff [[repeat ORDER] JOB STREAM PROCESS EQUIPMENT_ID ENERGY_ID STOCKPILE_ID [secondary STOCKPILE_ID] | resume JOB | cancel JOB]".to_owned());
    };
    let secondary = match rest {
        [] => None,
        ["secondary", id] => Some(StockpileId::new(positive(id)?)),
        _ => return Err("use optional secondary STOCKPILE_ID".to_owned()),
    };
    Ok(ProductionHandoffRequest {
        parent: ProductionJobId::new(positive(parent)?),
        stream: ProcessOutputStreamId::new(positive(stream)?),
        process: ProcessId::new(positive(process)?),
        equipment: EquipmentId::new(positive(equipment)?),
        energy: EnergyStoreId::new(positive(energy)?),
        destination: StockpileId::new(positive(destination)?),
        secondary,
    })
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
                let name = reg
                    .production()
                    .get_process(r.process)
                    .expect("authored follow-up")
                    .name();
                let route = format!(
                    "{} {} {} {} {} {}{}",
                    r.parent.value(),
                    r.stream.value(),
                    r.process.value(),
                    r.equipment.value(),
                    r.energy.value(),
                    r.destination.value(),
                    r.secondary
                        .map_or_else(String::new, |id| format!(" secondary {}", id.value()))
                );
                let _ = writeln!(
                    out,
                    "  handoff {route} | {name} | {} g from C{} to C{} | planned; unattended admission at landing",
                    view::grams(entry.output().mass()),
                    entry.source().value(),
                    r.destination.value()
                );
                if let Some(order) = recurring_ore_handoff_candidate(state, r) {
                    let _ = writeln!(
                        out,
                        "  handoff repeat {} {route} | serial remaining ore batches; wait for downstream completion; leave batch headroom for wear",
                        order.value()
                    );
                }
            }
            if out.is_empty() {
                out.push_str("No retained or compatible local production handoffs. Start a production batch with stationary output first.\n");
            }
            Ok(out)
        }
        ["resume", parent] => {
            let job =
                resume_production_handoff(reg, state, ProductionJobId::new(positive(parent)?))
                    .map_err(|e| e.to_string())?;
            Ok(format!(
                "Resumed handoff; started child job {}.\n",
                job.value()
            ))
        }
        ["cancel", parent] => {
            cancel_production_handoff(state, ProductionJobId::new(positive(parent)?))
                .map_err(|e| e.to_string())?;
            Ok("Cleared handoff intent; admitted jobs retained.\n".to_owned())
        }
        ["repeat", order, route @ ..] => {
            let request = parse_route(route)?;
            assign_recurring_ore_handoff(
                reg,
                state,
                ProductionJobId::new(positive(order)?),
                request,
            )
            .map_err(|e| e.to_string())?;
            Ok(format!(
                "Armed serial ore handoff for order #{order}; upstream charge resume enabled.\n{}",
                handoff_status(reg, state)
            ))
        }
        route => {
            let request = parse_route(route)?;
            assign_production_handoff(reg, state, request).map_err(|e| e.to_string())?;
            Ok(format!(
                "Armed unattended production handoff #{}; no future resources reserved.\n{}",
                request.parent.value(),
                handoff_status(reg, state)
            ))
        }
    }
}
