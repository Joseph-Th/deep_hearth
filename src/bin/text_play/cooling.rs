//! Player-facing ambient solid cooling observations and bounded watches.

use std::fmt::Write as _;

use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
use deep_hearth::inventory::{AmbientSolidCoolingProjection, project_player_ambient_solid_cooling};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::{AppState, Registries};

use super::{Session, activity, command::parse_index, stepping::TimedWaitMode, view};

fn report(projection: AmbientSolidCoolingProjection) -> String {
    let readiness = match projection.handling_horizon() {
        Some(span) if span.is_zero() => "within hand-handling temperature limit".to_owned(),
        Some(span) => format!(
            "about {} to hand-safe temperature if ambient remains constant",
            activity::gathering_duration(span.value())
        ),
        None => "ambient temperature is above the handling limit".to_owned(),
    };
    format!(
        "hottest cooling solid {} C | air {} C | cooling floor {} C | {readiness}",
        view::celsius(projection.hottest()),
        view::celsius(projection.ambient()),
        view::celsius(projection.cooling_floor())
    )
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let mut out = String::from(
        "Ambient solid cooling (wait cool CONTAINER; up to one simulated hour per attempt):\n",
    );
    let mut found = false;
    for (i, container) in inventory.local_containers().iter().enumerate() {
        if let Some(projection) =
            project_player_ambient_solid_cooling(registries, state, container.stockpile())
        {
            found = true;
            let _ = writeln!(out, "  {}. {}", i + 1, report(projection));
        }
    }
    if !found {
        out.push_str(
            "  No solid material in local open ground custody. Use ground and route hot solid products there.\n",
        );
    }
    Ok(out)
}

pub(super) fn wait(session: &mut Session, index: &str) -> Result<String, String> {
    let inventory =
        project_player_inventory(&session.registries, &session.state).map_err(|e| e.to_string())?;
    let containers = inventory.local_containers();
    let stockpile = containers[parse_index(index, containers.len())? - 1].stockpile();
    let projection =
        project_player_ambient_solid_cooling(&session.registries, &session.state, stockpile)
            .ok_or("select an open ground stockpile containing solid material")?;
    let horizon = projection
        .handling_horizon()
        .ok_or("current ambient air cannot cool the solids to hand-safe temperature")?;
    if horizon.is_zero() {
        return Ok(format!("{}\n", report(projection)));
    }
    if session.state.player_work().active().is_some() {
        return Err("finish active work before a cooling watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before a cooling watch".to_owned());
    }
    let scale = CONTROL_TICKS_PER_SIMULATION_TICK;
    let limit = horizon
        .value()
        .checked_mul(scale)
        .and_then(|ticks| ticks.checked_sub(session.state.control_tick().value() % scale))
        .ok_or("cooling watch exceeds control-clock range")?
        .min(activity::COMPLETION_WAIT_LIMIT);
    let mut out = session
        .advance_many_with_report(
            PlayerDirectControlInput::NEUTRAL,
            limit,
            false,
            TimedWaitMode::Ordinary,
        )?
        .output;
    if let Some(updated) =
        project_player_ambient_solid_cooling(&session.registries, &session.state, stockpile)
    {
        let _ = writeln!(out, "Cooling: {}", report(updated));
    } else {
        out.push_str("Cooling watch ended: selected material is no longer locally observable.\n");
    }
    Ok(out)
}
