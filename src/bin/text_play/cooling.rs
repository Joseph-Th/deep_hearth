//! Player-facing ambient solid cooling observations and bounded watches.

use std::fmt::Write as _;

use deep_hearth::inventory::{AmbientSolidCoolingProjection, project_player_ambient_solid_cooling};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::{AppState, Registries};

use super::{
    Session, activity,
    command::parse_index,
    stepping::{TimedStop, TimedWaitMode},
    view,
};

fn report(projection: AmbientSolidCoolingProjection) -> String {
    let limit = if projection.contains_food() {
        "handling and food intake limits"
    } else {
        "hand-handling temperature limit"
    };
    let readiness = match projection.ready_horizon() {
        Some(span) if span.is_zero() => format!("within {limit}"),
        Some(span) => format!(
            "about {} to {limit} if ambient remains constant",
            activity::gathering_duration(span.value())
        ),
        None => format!("ambient cooling floor is above the {limit}"),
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
    let horizon = projection.ready_horizon().ok_or(
        "current ambient air cannot cool the solids to their handling or food intake limit",
    )?;
    if horizon.is_zero() {
        return Ok(format!("{}\n", report(projection)));
    }
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err("finish active or queued work before a cooling watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before a cooling watch".to_owned());
    }
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        activity::COMPLETION_WAIT_LIMIT,
        false,
        TimedWaitMode::AmbientCooling(stockpile),
    )?;
    let mut out = report.output;
    if let Some(updated) =
        project_player_ambient_solid_cooling(&session.registries, &session.state, stockpile)
    {
        let _ = writeln!(out, "Cooling: {}", self::report(updated));
        if !updated.ready_horizon().is_some_and(|span| span.is_zero()) {
            let reason = if updated.ready_horizon().is_none() {
                "Current ambient air cannot reach the handling or food intake limit."
            } else if report.stop == TimedStop::Interrupted && updated.contains_food() {
                "Cooling watch interrupted before the handling and food intake limits."
            } else if report.stop == TimedStop::Interrupted {
                "Cooling watch interrupted before the handling limit."
            } else {
                "Cooling watch reached its one-hour limit."
            };
            let _ = writeln!(out, "{reason} Reassess fuel and survival before repeating.");
        }
    } else {
        out.push_str("Cooling watch ended: selected material is no longer locally observable.\n");
    }
    Ok(out)
}
