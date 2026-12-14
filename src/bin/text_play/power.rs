//! Manual power generation through real local equipment and finite stores.

use std::fmt::Write as _;

use deep_hearth::capability::CapabilityValue;
use deep_hearth::core::quantity::Energy;
use deep_hearth::energy::{
    EnergyCarrier, EnergyStoreDefinitionId, EnergyStoreDisassemblyError, EnergyStoreId,
    EnergyStoreUpgradeError, passive_dissipation_ticks_until_empty, validate_assemble_energy_store,
    validate_disassemble_energy_store, validate_upgrade_energy_store,
};
use deep_hearth::equipment::{EquipmentId, resolve_available_equipment_provider};
use deep_hearth::labor::{
    ManualPowerDestinationTargetAssessment, ManualPowerDestinationTargetBlocker,
    ManualPowerDestinationTargetRequest, ManualPowerFillAssessment, ManualPowerMethodId,
    ManualPowerRequest, assess_manual_power_destination_target, assess_manual_power_fill,
    validate_start_manual_power,
};
use deep_hearth::logistics::project_player_inventory;
use deep_hearth::production::{ProductionHandoff, ProductionHandoffStatus, ProductionJobId};
use deep_hearth::{AppState, Registries};

use super::{activity, command::parse_index, equipment, fire, storage, view};

/// Explicit opt-in for retained local batch orders. The owner matches the
/// actual energy delivery receipt to the originally selected energy store.
pub(super) fn order_charge(session: &mut super::Session, args: &[&str]) -> Result<String, String> {
    use deep_hearth::production::{local_charge_resume_settings, set_order_charge_resume};
    match args {
        [] => {
            let mut out = String::from(
                "Local production order recharge controls (order-charge ORDER_ID on|off; wait order ORDER_ID [MINUTES]):
Enabled orders with fully stationary routes can admit successors while you are away or working. Automatic retries require actual batch completion or charge ingress; an explicit local order watch also attempts one ready resume. Exact feed, equipment, capacity and power still gate every batch.
",
            );
            for setting in local_charge_resume_settings(&session.state) {
                let _ = writeln!(
                    out,
                    "  order #{} | store H{} | resume after energy ingress: {}",
                    setting.id.value(),
                    setting.store.value(),
                    if setting.enabled { "on" } else { "off" }
                );
            }
            Ok(out)
        }
        [id, flag @ ("on" | "off")] => {
            let id = super::command::parse_order_id(&[*id])?.expect("one ID");
            let enabled = *flag == "on";
            set_order_charge_resume(&mut session.state, id, enabled).map_err(|e| e.to_string())?;
            Ok(format!(
                "Order #{}: resume after energy ingress {} (unattended when the original route is fully stationary).
",
                id.value(),
                flag
            ))
        }
        _ => Err("usage: order-charge [ORDER_ID on|off]".to_owned()),
    }
}

#[derive(Clone, Copy)]
pub(super) struct WatchedOrder {
    completed: u8,
    total: u8,
    pub(super) active: Option<ProductionJobId>,
    equipment: EquipmentId,
}

pub(super) fn watched_order(state: &AppState, id: ProductionJobId) -> Option<WatchedOrder> {
    let production = state.production();
    if let Some(order) = production.reaction_orders().find(|order| order.id() == id) {
        return Some(WatchedOrder {
            completed: order.completed(),
            total: order.total(),
            active: order.active_job(),
            equipment: order.equipment(),
        });
    }
    production
        .powered_ore_orders()
        .chain(production.thermal_orders())
        .chain(production.powered_craft_orders())
        .find(|order| order.id() == id)
        .map(|order| WatchedOrder {
            completed: order.completed(),
            total: order.total(),
            active: order.active_job(),
            equipment: order.equipment(),
        })
}

/// An assigned serial successor is part of the same watch. Only one job in
/// this chain may be active at a time; unrelated jobs remain interruptions.
pub(super) fn watched_order_job(state: &AppState, id: ProductionJobId) -> Option<ProductionJobId> {
    let order = watched_order(state, id)?;
    order.active.or_else(
        || match state.production().recurring_handoff(id)?.status() {
            ProductionHandoffStatus::Running(job) => Some(job),
            _ => None,
        },
    )
}

fn local_handoff_route(state: &AppState, link: &ProductionHandoff) -> bool {
    let Some(player) = state.logistics().player() else {
        return false;
    };
    let site = player.position();
    let route = link.request();
    state
        .logistics()
        .stationary_equipment_position(route.equipment)
        == Some(site)
        && state.logistics().energy_store_position(route.energy) == Some(site)
        && [
            link.source(),
            route.destination,
            route.secondary.unwrap_or(route.destination),
        ]
        .into_iter()
        .all(|pile| state.logistics().stationary_stockpile_position(pile) == Some(site))
}

/// The owner keeps the serial association until its final downstream receipt.
pub(super) fn final_handoff_pending(state: &AppState, id: ProductionJobId) -> bool {
    state.production().recurring_handoff(id).is_some()
}

fn handoff_watch_blocker(
    registries: &Registries,
    state: &AppState,
    id: ProductionJobId,
) -> Option<deep_hearth::production::ProductionHandoffError> {
    use deep_hearth::production::{
        LocalOrderError, ProductionHandoffError as E, validate_automatic_production_handoff,
    };
    let link = state.production().recurring_handoff(id)?;
    if link.status() != ProductionHandoffStatus::AwaitingResume {
        return None;
    }
    let error =
        validate_automatic_production_handoff(registries, state, link.request().parent).err()?;
    let blocked = matches!(
        &error,
        E::StationaryRouteUnavailable | E::ChangedLanding | E::Admission(LocalOrderError::Stack(_))
    ) || matches!(&error, E::Admission(error) if error.batch_capacity_exceeded());
    blocked.then_some(error)
}

/// Watch an existing order, not the buffer charge it may immediately consume.
/// The production owner alone decides whether a new batch may be admitted.
pub(super) fn order_watch_stop(
    registries: &Registries,
    state: &AppState,
    id: ProductionJobId,
) -> Option<super::stepping::TimedStop> {
    use super::stepping::TimedStop;
    let Some(order) = watched_order(state, id) else {
        return Some(TimedStop::Interrupted);
    };
    if let Some(link) = state.production().recurring_handoff(id) {
        if !local_handoff_route(state, link)
            || link.status() == ProductionHandoffStatus::ChangedLanding
            || handoff_watch_blocker(registries, state, id).is_some()
        {
            return Some(TimedStop::Interrupted);
        }
        if matches!(
            link.status(),
            ProductionHandoffStatus::Running(_) | ProductionHandoffStatus::AwaitingResume
        ) {
            return None;
        }
    }
    if order.completed == order.total {
        return Some(TimedStop::HorizonReached);
    }
    let Some(setting) = deep_hearth::production::local_charge_resume_settings(state)
        .into_iter()
        .find(|setting| setting.id == id)
    else {
        return Some(TimedStop::Interrupted);
    };
    if !equipment::local_stationary(state).contains(&order.equipment)
        || !state
            .available_local_energy_stores()
            .any(|store| store.id() == setting.store)
        || (order.active.is_none()
            && (!setting.enabled
                || super::powered_ore::order_needs_smaller_batch(registries, state, id)))
    {
        return Some(TimedStop::Interrupted);
    }
    None
}

/// A deliberate watch is local player authorization for one ordinary resume,
/// even if fuel was delivered outside the simulation tick or space has just
/// become available. Unready orders still wait for real scheduler receipts.
fn resume_ready_watch(
    session: &mut super::Session,
    id: ProductionJobId,
) -> Result<Option<ProductionJobId>, String> {
    use deep_hearth::production::*;
    let registries = &session.registries;
    let state = &mut session.state;
    if watched_order_job(state, id).is_some() || order_watch_stop(registries, state, id).is_some() {
        return Ok(None);
    }
    if let Some(link) = state.production().recurring_handoff(id)
        && link.status() == ProductionHandoffStatus::AwaitingResume
    {
        let parent = link.request().parent;
        return if validate_resume_production_handoff(registries, state, parent).is_ok() {
            resume_production_handoff(registries, state, parent)
                .map(Some)
                .map_err(|error| error.to_string())
        } else {
            Ok(None)
        };
    }
    let order = Some(id);
    let resume = if validate_resume_thermal_order(registries, state, order).is_ok() {
        resume_thermal_order
    } else if validate_resume_powered_ore_order(registries, state, order).is_ok() {
        resume_powered_ore_order
    } else if validate_resume_reaction_order(registries, state, order).is_ok() {
        resume_reaction_order
    } else if validate_resume_powered_craft_order(registries, state, order).is_ok() {
        resume_powered_craft_order
    } else {
        return Ok(None);
    };
    resume(registries, state, order)
        .map(Some)
        .map_err(|error| error.to_string())
}

fn advance_order_watch(
    session: &mut super::Session,
    id: ProductionJobId,
    mut limit: u64,
) -> Result<super::stepping::TimedAdvanceReport, String> {
    use super::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::core::time::CONTROL_TICKS_PER_SIMULATION_TICK;
    use deep_hearth::simulation::PlayerDirectControlInput;
    let mut prefix = String::new();
    if watched_order_job(&session.state, id).is_none() {
        let remainder = session.state.control_tick().value() % CONTROL_TICKS_PER_SIMULATION_TICK;
        if remainder != 0 {
            let alignment = CONTROL_TICKS_PER_SIMULATION_TICK - remainder;
            let report = session.advance_many_with_report(
                PlayerDirectControlInput::NEUTRAL,
                alignment,
                false,
                TimedWaitMode::Order(id),
            )?;
            if report.stop != TimedStop::HorizonReached
                || order_watch_stop(&session.registries, &session.state, id).is_some()
            {
                return Ok(report);
            }
            prefix.push_str(&report.output[..report.summary_start]);
            let _ = writeln!(
                prefix,
                "Order watch aligned {alignment} control ticks to the work boundary."
            );
            limit -= alignment;
        }
        if let Some(job) = resume_ready_watch(session, id)? {
            let _ = writeln!(
                prefix,
                "Order watch resumed ready work; started job {}.",
                job.value()
            );
        }
    }
    let mut report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        limit,
        false,
        TimedWaitMode::Order(id),
    )?;
    report.summary_start += prefix.len();
    prefix.push_str(&report.output);
    report.output = prefix;
    Ok(report)
}

pub(super) fn wait_order(
    session: &mut super::Session,
    id: &str,
    minutes: Option<&str>,
) -> Result<String, String> {
    use super::stepping::TimedStop;
    let id = super::command::parse_order_id(&[id])?.expect("one order ID");
    let minutes = minutes
        .unwrap_or("60")
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=60).contains(n))
        .ok_or("order watch requires 1-60 whole minutes")?;
    if let Some(error) = handoff_watch_blocker(&session.registries, &session.state, id) {
        return Err(format!(
            "Downstream handoff blocked: {error}; inspect 'handoff' and 'gear'."
        ));
    }
    if order_watch_stop(&session.registries, &session.state, id).is_some() {
        return Err("select a local stationary order with unfinished work or a pending serial handoff; inspect 'order-charge', 'handoff' and the order catalog".to_owned());
    }
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err(
            "finish personal work or a queued interaction before watching an order".to_owned(),
        );
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before watching an order".to_owned());
    }
    let report = advance_order_watch(session, id, minutes * 1200)?;
    let mut output = report.output;
    if let Some(error) = handoff_watch_blocker(&session.registries, &session.state, id) {
        let _ = writeln!(
            output,
            "Downstream handoff blocked: {error}; inspect 'handoff' and 'gear'."
        );
    }
    if let Some(order) = watched_order(&session.state, id) {
        let status = if order.completed == order.total && !final_handoff_pending(&session.state, id)
        {
            "complete"
        } else if order.completed == order.total {
            "upstream complete; final handoff pending; inspect 'handoff'"
        } else if report.stop == TimedStop::Interrupted {
            "interrupted; reassess before continuing"
        } else {
            "time limit reached; inspect remaining work or supply blockers"
        };
        let _ = writeln!(
            output,
            "Order watch #{}: {}/{} batches completed; {status}.",
            id.value(),
            order.completed,
            order.total
        );
    } else {
        output.push_str("Order watch stopped: selected order no longer exists.\n");
    }
    Ok(output)
}

/// Recovery covers all local embodied energy stores, including campfires,
/// thermal beds and electrical buffers. Stable IDs are explicit here so the
/// different power/fire/thermal display indexes can never be confused.
pub(super) fn recovery_catalog(
    registries: &Registries,
    state: &AppState,
) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let destination = inventory.carried().stockpile();
    let mut out = String::from(
        "Energy infrastructure recovery (recover-energy ID [to CONTAINER]; stable store IDs):\n",
    );
    for record in state.available_local_energy_stores() {
        let name = registries
            .energy()
            .get_store(record.definition())
            .expect("authored store")
            .name();
        let readiness =
            validate_disassemble_energy_store(registries, state, record.id(), destination);
        let _ = writeln!(
            out,
            "  {}. {name} | {} stored | {} g embodied | {}",
            record.id().value(),
            joule_label(record.stored()),
            view::grams(record.embodied_mass()),
            readiness.map_or_else(
                |e| recovery_blocker(registries, state, e),
                |_| "ready".to_owned()
            )
        );
    }
    Ok(out)
}

pub(super) fn recover(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let value = args[0]
        .parse::<u64>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or("store IDs must be positive integers")?;
    let id = EnergyStoreId::new(value);
    let record = state
        .available_local_energy_stores()
        .find(|store| store.id() == id)
        .ok_or("use a local store ID from recover-energy")?;
    let name = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store")
        .name();
    let mass = record.embodied_mass();
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let destination = match &args[1..] {
        [] => inventory.carried().stockpile(),
        ["to", target] => storage::destination(&inventory, target)?,
        _ => return Err("usage: recover-energy ID [to CONTAINER]".to_owned()),
    };
    let _ = validate_disassemble_energy_store(registries, state, id, destination)
        .map_err(|e| recovery_blocker(registries, state, e))?
        .commit(state)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Recovered {} g of {name} materials into the selected destination.\n",
        view::grams(mass)
    ))
}

pub(super) fn stores(registries: &Registries, state: &AppState) -> Vec<EnergyStoreId> {
    state
        .available_local_energy_stores()
        .filter(|store| {
            registries
                .energy()
                .get_store(store.definition())
                .is_some_and(|definition| definition.carrier() != EnergyCarrier::Thermal)
        })
        .map(|store| store.id())
        .collect()
}

fn positive_id(text: &str) -> Result<u32, String> {
    text.parse::<u32>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or_else(|| "definition IDs must be positive integers".to_owned())
}

fn joules(text: &str) -> Result<Energy, String> {
    let amount = super::quantity::parse_decimal_units(text, "energy", "joules", 9)?;
    if amount == 0 {
        return Err("energy must be positive".to_owned());
    }
    Ok(Energy::from_nanojoules(amount))
}

fn empty_store_guidance(
    registries: &Registries,
    state: &AppState,
    store: EnergyStoreId,
    stored: Energy,
) -> String {
    let record = state
        .energy()
        .get_store(store)
        .expect("known charged store");
    let definition = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store");
    match passive_dissipation_ticks_until_empty(registries, record.definition(), stored) {
        Ok(Some(ticks)) => format!(
            " Passive emptying in about {} without additional energy ingress or transfer. Use 'wait empty {}' to watch the actual store.",
            view::runway_label(Some(ticks.value())),
            store.value()
        ),
        Ok(None) if definition.carrier() == EnergyCarrier::Electrical =>
            " No passive discharge. If a compatible batch draws at least the remaining charge, use its exact energy demand as a generation target, then run that batch. Inspect 'thermal' or other powered process catalogs and 'power'.".to_owned(),
        Ok(None) => " No passive discharge; an authored consuming operation is required.".to_owned(),
        Err(_) => " Passive emptying time is not projected.".to_owned(),
    }
}

fn recovery_blocker(
    registries: &Registries,
    state: &AppState,
    error: EnergyStoreDisassemblyError,
) -> String {
    match error {
        EnergyStoreDisassemblyError::StoreNotEmpty { store, stored } => format!(
            "store still holds {}; it must be empty before recovery.{}",
            joule_label(stored),
            empty_store_guidance(registries, state, store, stored)
        ),
        other => other.to_string(),
    }
}

pub(super) fn upgrade_blocker(
    registries: &Registries,
    state: &AppState,
    error: EnergyStoreUpgradeError,
) -> String {
    match error {
        EnergyStoreUpgradeError::InsufficientMaterial {
            commodity,
            available,
            required,
            ..
        } => view::missing_construction_material(registries, commodity, available, required),
        EnergyStoreUpgradeError::UpgradeMaterialTooHot {
            commodity,
            temperature,
            maximum,
        } => view::unsafe_handling_material(
            registries,
            commodity,
            temperature,
            maximum,
            "hand assembly",
        ),
        EnergyStoreUpgradeError::StoreNotEmpty { store, stored } => format!(
            "store still holds {}; it must be empty before upgrading.{}",
            joule_label(stored),
            empty_store_guidance(registries, state, store, stored)
        ),
        other => other.to_string(),
    }
}

pub(super) fn joule_label(energy: Energy) -> String {
    let n = energy.nanojoules();
    let fraction = format!("{:09}", n % 1_000_000_000);
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        format!("{} J", n / 1_000_000_000)
    } else {
        format!("{}.{fraction} J", n / 1_000_000_000)
    }
}

/// Watch an existing finite store through the ordinary control clock.
/// No discharge sink, artificial loss or assumption that ingress stops.
pub(super) fn wait_empty(session: &mut super::Session, id: &str) -> Result<String, String> {
    use super::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::simulation::PlayerDirectControlInput;
    let value = id
        .parse::<u64>()
        .ok()
        .filter(|value| *value != 0)
        .ok_or("store IDs must be positive integers from 'recover-energy'")?;
    let store = EnergyStoreId::new(value);
    let record = session
        .state
        .available_local_energy_stores()
        .find(|record| record.id() == store)
        .ok_or("select a local energy store ID from 'recover-energy'")?;
    let stored = record.stored();
    if stored.is_zero() {
        return Ok("Selected energy store is already empty.\n".to_owned());
    }
    passive_dissipation_ticks_until_empty(&session.registries, record.definition(), stored)
        .map_err(|error| error.to_string())?
        .ok_or("Selected store has no passive discharge; use an authored consuming operation.")?;
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err("finish active or queued work before an energy emptying watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before an energy emptying watch".to_owned());
    }
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        activity::COMPLETION_WAIT_LIMIT,
        false,
        TimedWaitMode::EnergyAtMost(store, Energy::ZERO),
    )?;
    let mut output = report.output;
    if let Some(record) = session
        .state
        .available_local_energy_stores()
        .find(|record| record.id() == store)
    {
        if record.stored().is_zero() {
            output.push_str("Selected energy store is now empty; inspect 'recover-energy' for recovery readiness.\n");
        } else {
            let _ = writeln!(
                output,
                "Selected energy store still holds {}.{}",
                joule_label(record.stored()),
                empty_store_guidance(&session.registries, &session.state, store, record.stored())
            );
            let reason = if report.stop == TimedStop::Interrupted {
                "Energy watch interrupted before emptying."
            } else {
                "Energy watch reached its one-hour limit."
            };
            let _ = writeln!(
                output,
                "{reason} Reassess fuel and survival before repeating."
            );
        }
    } else {
        output.push_str("Energy watch interrupted: selected store is no longer local.\n");
    }
    Ok(output)
}

/// Observe a receiving endpoint through the real clock. The target is a
/// minimum, not a reservation or a command to consume only that much energy.
pub(super) fn wait_charge(
    session: &mut super::Session,
    id: &str,
    target: &str,
) -> Result<String, String> {
    use super::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::energy::player_passive_charge_status;
    use deep_hearth::simulation::PlayerDirectControlInput;
    let store = EnergyStoreId::new(
        id.parse::<u64>()
            .ok()
            .filter(|id| *id != 0)
            .ok_or("store IDs must be positive integers (H IDs from 'power')")?,
    );
    let status = player_passive_charge_status(&session.registries, &session.state, store)
        .ok_or("select a local nonthermal energy store ID from 'power'")?;
    let target = if target == "fill" {
        status.capacity
    } else {
        joules(target)?
    };
    if target > status.capacity {
        return Err("charge target exceeds store capacity".to_owned());
    }
    if status.stored >= target {
        return Ok("Selected energy store already meets target.\n".to_owned());
    }
    if !status.can_watch() {
        return Err(
            "Selected store has no projected passive charge or exposed wind-backed route."
                .to_owned(),
        );
    }
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err("finish active or queued work before a passive charge watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before a passive charge watch".to_owned());
    }
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        activity::COMPLETION_WAIT_LIMIT,
        false,
        TimedWaitMode::LineCharge(store, target),
    )?;
    let mut output = report.output;
    let Some(status) = player_passive_charge_status(&session.registries, &session.state, store)
    else {
        output.push_str("Passive charge watch interrupted: store no longer local.\n");
        return Ok(output);
    };
    let reason = if status.stored >= target {
        "Passive charge target reached."
    } else if !status.can_watch() {
        "Passive charge watch stopped: passive supply unavailable."
    } else if report.stop == TimedStop::Interrupted {
        "Passive charge watch interrupted."
    } else {
        "Passive charge watch reached its one-hour limit."
    };
    let _ = writeln!(
        output,
        "{reason} H{} holds {} / target {}.",
        store.value(),
        joule_label(status.stored),
        joule_label(target)
    );
    Ok(output)
}

struct FillPlan {
    energy: Energy,
    projected: Energy,
    capacity: Energy,
}

fn fill_plan(
    registries: &Registries,
    state: &AppState,
    method: ManualPowerMethodId,
    id: EquipmentId,
    store: EnergyStoreId,
) -> Result<Option<FillPlan>, String> {
    match assess_manual_power_fill(registries, state, method, id, store)
        .map_err(super::errors::work_start_error)?
    {
        ManualPowerFillAssessment::AlreadyFull => Ok(None),
        ManualPowerFillAssessment::Charge { energy, projected, capacity } => Ok(Some(FillPlan { energy, projected, capacity })),
        ManualPowerFillAssessment::NoImprovement => Err("No single work order can increase this store's current charge with the selected generator.".to_owned()),
        ManualPowerFillAssessment::Blocked(ManualPowerDestinationTargetBlocker::GenerationCapacity) => Err("Cannot fill this store in one work order with the selected generator and its current condition; choose a smaller charge or service the equipment.".to_owned()),
        ManualPowerFillAssessment::Blocked(ManualPowerDestinationTargetBlocker::SurvivalReserve) => Err("Insufficient survival reserves to fill this store in one work order; eat, drink, or request a smaller charge.".to_owned()),
        ManualPowerFillAssessment::Blocked(ManualPowerDestinationTargetBlocker::DestinationCapacity) => Err("Cannot fill this store within its finite input capacity.".to_owned()),
    }
}

fn target_plan(
    registries: &Registries,
    state: &AppState,
    method: ManualPowerMethodId,
    id: EquipmentId,
    store: EnergyStoreId,
    target: Energy,
) -> Result<Option<FillPlan>, String> {
    let record = state
        .energy()
        .get_store(store)
        .expect("selected local store");
    let capacity = registries
        .energy()
        .get_store(record.definition())
        .expect("authored store")
        .capacity();
    match assess_manual_power_destination_target(
        registries,
        state,
        ManualPowerDestinationTargetRequest::new(method, id, store, target),
    )
    .map_err(super::errors::work_start_error)?
    {
        ManualPowerDestinationTargetAssessment::AlreadySatisfied { .. } => Ok(None),
        ManualPowerDestinationTargetAssessment::Feasible(plan) => Ok(Some(FillPlan {
            energy: plan.generated_energy(),
            projected: plan.destination_energy_after(),
            capacity,
        })),
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::GenerationCapacity) => Err("Cannot reach this charge in one work order with the selected generator and its current condition; choose a smaller target or service the equipment.".to_owned()),
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::SurvivalReserve) => Err("Insufficient survival reserves to reach this charge in one work order; eat, drink, or choose a smaller target.".to_owned()),
        ManualPowerDestinationTargetAssessment::Blocked(ManualPowerDestinationTargetBlocker::DestinationCapacity) => Err(format!("Cannot reach {} within this store's finite capacity of {} and release constraints.", joule_label(target), joule_label(capacity))),
    }
}

fn fill_preview(
    registries: &Registries,
    state: &AppState,
    method: ManualPowerMethodId,
    id: EquipmentId,
    store: EnergyStoreId,
) -> String {
    let plan = match fill_plan(registries, state, method, id, store) {
        Ok(Some(plan)) => plan,
        Ok(None) => return "already full".to_owned(),
        Err(error) => return format!("blocked: {error}"),
    };
    match validate_start_manual_power(
        registries,
        state,
        ManualPowerRequest::new(method, id, store, plan.energy),
    ) {
        Ok(validated) => format!(
            "generates {} | projected completion charge {} / {} | work {}",
            joule_label(plan.energy),
            joule_label(plan.projected),
            joule_label(plan.capacity),
            activity::gathering_duration(
                validated.work().completes_at().value() - state.tick().value()
            )
        ),
        Err(error) => format!("blocked: {}", super::errors::work_start_error(error)),
    }
}

fn describe_generation_requirements(
    registries: &Registries,
    state: &AppState,
    method: &deep_hearth::labor::ManualPowerDefinition,
    local: &[EnergyStoreId],
    has_generator: bool,
    out: &mut String,
) {
    if !has_generator {
        let choices = registries
            .equipment()
            .definitions()
            .filter(|definition| {
                !definition.requires_structural_support()
                    && matches!(
                        definition.capabilities().get_capability(method.power_capability()),
                        Some(CapabilityValue::Power(power)) if !power.is_zero()
                    )
            })
            .map(|definition| super::infrastructure::equipment_label(registries, definition))
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "     No usable local generator; compatible definitions: {choices}"
        );
    }
    if !local.iter().any(|id| {
        state
            .energy()
            .get_store(*id)
            .and_then(|record| registries.energy().get_store(record.definition()))
            .is_some_and(|definition| definition.carrier() == method.carrier())
    }) {
        let choices = registries
            .energy()
            .definitions()
            .filter(|definition| {
                definition.carrier() == method.carrier()
                    && !definition.max_input_power().is_zero()
                    && definition.assembly_profile().is_some()
            })
            .map(super::infrastructure::store_label)
            .collect::<Vec<_>>()
            .join(" / ");
        let _ = writeln!(
            out,
            "     No local destination store; construction: {choices}"
        );
    }
}

fn append_build_catalog(
    registries: &Registries,
    state: &AppState,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    out: &mut String,
) {
    let source = inventory.carried().stockpile();
    out.push_str("Power stores (build-power DEFINITION [from CONTAINER]):\n");
    for definition in registries.energy().definitions().filter(|definition| {
        definition.carrier() != EnergyCarrier::Thermal && definition.assembly_profile().is_some()
    }) {
        let readiness = validate_assemble_energy_store(registries, state, definition.id(), source);
        let _ = writeln!(
            out,
            "  {}. {} | {} capacity | {}",
            definition.id().value(),
            definition.name(),
            joule_label(definition.capacity()),
            readiness.map_or_else(
                |e| fire::assembly_blocker(registries, e),
                |_| "ready".to_owned()
            )
        );
        for (i, pile) in inventory.local_containers().iter().enumerate() {
            if validate_assemble_energy_store(registries, state, definition.id(), pile.stockpile())
                .is_ok()
            {
                let _ = writeln!(
                    out,
                    "     build-power {} from {} | ready",
                    definition.id().value(),
                    i + 1
                );
            }
        }
        for input in definition
            .assembly_profile()
            .expect("assemblable store")
            .inputs()
        {
            super::infrastructure::append_requirement(
                registries,
                input.commodity(),
                input.mass(),
                out,
            );
        }
    }
}

pub(super) fn append_store_upgrade_catalog(
    registries: &Registries,
    state: &AppState,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    (index, id): (usize, EnergyStoreId),
    out: &mut String,
) {
    let record = state.energy().get_store(id).expect("local store");
    let source = inventory.carried().stockpile();
    for target in registries.energy().definitions().filter(|target| {
        target
            .upgrade_profile()
            .is_some_and(|profile| profile.from() == record.definition())
    }) {
        let readiness = validate_upgrade_energy_store(registries, state, id, target.id(), source);
        let _ = writeln!(
            out,
            "     upgrade-power {} {}: {}{} | {}",
            index,
            target.id().value(),
            target.name(),
            if target
                .upgrade_profile()
                .is_some_and(|profile| profile.retains_charge())
            {
                " (retains existing charge)"
            } else {
                ""
            },
            readiness.map_or_else(
                |e| upgrade_blocker(registries, state, e),
                |_| "ready".to_owned()
            )
        );
        for input in target
            .upgrade_profile()
            .expect("matching upgrade")
            .additions()
            .inputs()
        {
            super::infrastructure::append_requirement(
                registries,
                input.commodity(),
                input.mass(),
                out,
            );
        }
        for (i, pile) in inventory.local_containers().iter().enumerate() {
            if validate_upgrade_energy_store(registries, state, id, target.id(), pile.stockpile())
                .is_ok()
            {
                let _ = writeln!(
                    out,
                    "     upgrade-power {} {} from {} | ready",
                    index,
                    target.id().value(),
                    i + 1
                );
            }
        }
    }
}

fn append_local_catalog(
    registries: &Registries,
    state: &AppState,
    inventory: &deep_hearth::logistics::PlayerInventoryProjection,
    local: &[EnergyStoreId],
    out: &mut String,
) {
    out.push_str("Local power stores:\n");
    for (index, id) in local.iter().enumerate() {
        let record = state.energy().get_store(*id).expect("local store");
        let definition = registries
            .energy()
            .get_store(record.definition())
            .expect("authored store");
        let _ = writeln!(
            out,
            "  {}. {} | {} / {}",
            index + 1,
            definition.name(),
            joule_label(record.stored()),
            joule_label(definition.capacity())
        );
        let _ = writeln!(out, "     stable store ID H{}", id.value());
        append_charge_watch(registries, state, *id, out);
        append_store_upgrade_catalog(registries, state, inventory, (index + 1, *id), out);
    }
    if local.is_empty() {
        out.push_str("  (none)\n");
    }
}

fn append_charge_watch(
    registries: &Registries,
    state: &AppState,
    id: EnergyStoreId,
    out: &mut String,
) {
    if let Some(status) = deep_hearth::energy::player_passive_charge_status(registries, state, id)
        && status.can_watch()
    {
        let source = if status.wind_backed {
            " | intermittent wind-backed route; no guaranteed rate"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "     wait charge {} JOULES|fill | {} projected net gain / 3.6 s (conditional){source}",
            id.value(),
            joule_label(status.net_gain)
        );
    }
}

fn append_line_flows(registries: &Registries, state: &AppState, out: &mut String) {
    for flow in deep_hearth::energy::player_local_line_transmissions(registries, state) {
        let _ = writeln!(
            out,
            "  {:?} line H{} -> H{} | {} cells | {} drawn, {} delivered, {} lost / 3.6 s (conditional)",
            flow.carrier(),
            flow.source().value(),
            flow.destination().value(),
            flow.segments(),
            joule_label(flow.drawn()),
            joule_label(flow.delivered()),
            joule_label(flow.lost())
        );
    }
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let mut out = String::new();
    append_build_catalog(registries, state, &inventory, &mut out);
    let local = stores(registries, state);
    append_local_catalog(registries, state, &inventory, &local, &mut out);
    append_line_flows(registries, state, &mut out);
    append_converters(registries, state, &mut out);
    append_wind_drives(registries, state, &mut out);
    let tools = inventory
        .equipment()
        .iter()
        .enumerate()
        .map(|(i, item)| (format!("with {}", i + 1), item.equipment()))
        .chain(
            equipment::local_stationary(state)
                .into_iter()
                .enumerate()
                .map(|(i, id)| (format!("at {}", i + 1), id)),
        )
        .collect::<Vec<_>>();
    out.push_str("Manual generation (generate METHOD STORE JOULES|fill|target JOULES with TOOL | at STATION):\n");
    for method in registries.labor().manual_power_definitions() {
        let name = registries
            .capabilities()
            .get_capability(method.power_capability())
            .map_or("power output", |definition| definition.name());
        let _ = writeln!(
            out,
            "  {}. {name} ({:?})",
            method.id().value(),
            method.carrier()
        );
        let mut has_generator = false;
        for (label, id) in &tools {
            let Ok(provider) = resolve_available_equipment_provider(registries, state, *id) else {
                continue;
            };
            if !matches!(provider.get_capability(method.power_capability()), Some(CapabilityValue::Power(p)) if !p.is_zero())
            {
                continue;
            }
            let record = state
                .equipment()
                .get_equipment(*id)
                .expect("local provider");
            if record.supported_by().is_some() {
                continue;
            }
            let definition = registries
                .equipment()
                .get_equipment(record.definition())
                .expect("authored equipment");
            has_generator = true;
            let _ = writeln!(out, "     {label} ({})", definition.name());
            for (i, store_id) in local.iter().enumerate() {
                let store = state.energy().get_store(*store_id).expect("local store");
                if registries
                    .energy()
                    .get_store(store.definition())
                    .is_some_and(|d| d.carrier() == method.carrier())
                {
                    let _ = writeln!(
                        out,
                        "       generate {} {} JOULES {label}",
                        method.id().value(),
                        i + 1
                    );
                    let _ = writeln!(
                        out,
                        "       generate {} {} fill {label} | {}",
                        method.id().value(),
                        i + 1,
                        fill_preview(registries, state, method.id(), *id, *store_id)
                    );
                }
            }
        }
        describe_generation_requirements(
            registries,
            state,
            method,
            &local,
            has_generator,
            &mut out,
        );
    }
    out.push_str("Generation accepts decimal joules to 0.000000001 J, or target JOULES for a minimum post-work charge. Use the energy demand from a workshop, ore or thermal batch as the target, not as an addition to current charge. A satisfied target starts no work and never drains excess charge. Use fill to target full capacity (accounting for dissipation during generation). If the release capacity prevents an exact fill, the command reports the best attainable post-work charge; insufficient labor or equipment still blocks the request. Generation spends real player labor and reserves store capacity; exact admission checks wear, headroom, survival and work boundary. Stored mechanical energy may dissipate.\n");
    out.push_str("Line shafts: build mechanical buffers at opposite ends of a level straight run. Use plan-at STACK X Y Z and build-at STACK X Y Z with a wood handle for each grounded roller cell. Use timber flywheel stock to build 1:1 geared junctions where shafts turn or branch; plain rollers never turn. Connected idle buffers equalize at up to 50 W with 20% loss per segment. See recipes find geared shaft junction. Inspect each endpoint with power.\n");
    out.push_str("Copper networks: build grounded copper conductors from winding stock with build-at. Same-height face contacts form bends and branches; place electrical buffers beside the conductors. Idle buffers exchange energy through shortest routes (600 W draw cap, 5% loss per cell). Shared cells cannot carry competing transfers on the same tick. Approach a conductor and use power switch ID open|close; opening isolates all four faces, and intact detours can still conduct. See recipes find conductor.\n");
    append_switches(registries, state, &mut out);
    append_shaft_controls(registries, state, &mut out);
    Ok(out)
}

fn append_switches(registries: &Registries, state: &AppState, out: &mut String) {
    use deep_hearth::structural::{
        available_player_local_structural_members, validate_conductor_switch_change,
    };
    for member in available_player_local_structural_members(registries, state) {
        if !member.has_conductor_switch() {
            continue;
        }
        let open = member.conductor_switch_open();
        let status = validate_conductor_switch_change(registries, state, member.id(), !open)
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
        let _ = writeln!(
            out,
            "  Conductor #{} switch {} | power switch {} {} | {status}",
            member.id().value(),
            if open {
                "open (isolated)"
            } else {
                "closed (connected)"
            },
            member.id().value(),
            if open { "close" } else { "open" }
        );
    }
}

pub(super) fn command(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    match args {
        [] => catalog(registries, state),
        ["switch", tail @ ..] => switch(registries, state, tail),
        ["clutch", tail @ ..] => clutch(registries, state, tail),
        ["shaft", tail @ ..] => shaft(registries, state, tail),
        _ => Err("usage: power [switch ID open|close | clutch ID engage|disengage | shaft ID engage|disengage]".to_owned()),
    }
}

fn append_shaft_controls(registries: &Registries, state: &AppState, out: &mut String) {
    use deep_hearth::structural::{
        available_player_local_structural_members, validate_shaft_coupling_change,
    };
    for member in available_player_local_structural_members(registries, state) {
        if !member.has_shaft_coupling() {
            continue;
        }
        let disengaged = member.shaft_coupling_disengaged();
        let status = validate_shaft_coupling_change(registries, state, member.id(), !disengaged)
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
        let _ = writeln!(
            out,
            "  Shaft #{} coupling {} | power shaft {} {} | {status}",
            member.id().value(),
            if disengaged { "disengaged" } else { "engaged" },
            member.id().value(),
            if disengaged { "engage" } else { "disengage" }
        );
    }
}

fn shaft(registries: &Registries, state: &mut AppState, args: &[&str]) -> Result<String, String> {
    use deep_hearth::structural::{StructuralElementId, validate_shaft_coupling_change};
    let [id, position] = args else {
        return Err("usage: power shaft ID engage|disengage".to_owned());
    };
    let id = id
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("shaft member ID must be a positive integer")?;
    let disengaged = match *position {
        "engage" => false,
        "disengage" => true,
        _ => return Err("usage: power shaft ID engage|disengage".to_owned()),
    };
    validate_shaft_coupling_change(registries, state, StructuralElementId::new(id), disengaged)
        .map_err(|error| error.to_string())?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Shaft #{id} coupling {}.\n{}",
        if disengaged { "disengaged" } else { "engaged" },
        catalog(registries, state)?
    ))
}

fn switch(registries: &Registries, state: &mut AppState, args: &[&str]) -> Result<String, String> {
    use deep_hearth::structural::{StructuralElementId, validate_conductor_switch_change};
    let [id, position] = args else {
        return Err("usage: power switch ID open|close".to_owned());
    };
    let id = id
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("conductor ID must be a positive integer")?;
    let open = match *position {
        "open" => true,
        "close" => false,
        _ => return Err("usage: power switch ID open|close".to_owned()),
    };
    validate_conductor_switch_change(registries, state, StructuralElementId::new(id), open)
        .map_err(|error| error.to_string())?
        .commit(state)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Conductor #{id} switch {}.\n{}",
        if open {
            "opened (isolated)"
        } else {
            "closed (connected)"
        },
        catalog(registries, state)?
    ))
}

fn clutch(registries: &Registries, state: &mut AppState, args: &[&str]) -> Result<String, String> {
    let [id, position] = args else {
        return Err("usage: power clutch ID engage|disengage".to_owned());
    };
    let id = id
        .parse::<u32>()
        .ok()
        .filter(|id| *id != 0)
        .ok_or("machine ID must be a positive integer")?;
    let disengaged = match *position {
        "engage" => false,
        "disengage" => true,
        _ => return Err("usage: power clutch ID engage|disengage".to_owned()),
    };
    deep_hearth::equipment::validate_machine_clutch(
        registries,
        state,
        EquipmentId::new(id),
        disengaged,
    )
    .map_err(|error| error.to_string())?
    .commit(state)
    .map_err(|error| error.to_string())?;
    let pump = state
        .equipment()
        .get_equipment(EquipmentId::new(id))
        .is_some_and(|record| {
            record.definition() == deep_hearth::content::EQUIPMENT_COPPER_LIFT_PUMP
        });
    let (kind, report) = if pump {
        ("Water lift pump", super::water::catalog(registries, state))
    } else {
        ("Converter", catalog(registries, state)?)
    };
    Ok(format!(
        "{kind} #{id} clutch {}.\n{report}",
        if disengaged { "disengaged" } else { "engaged" },
    ))
}

pub(super) fn append_clutch_control(
    registries: &Registries,
    state: &AppState,
    out: &mut String,
    machine: EquipmentId,
) {
    let disengage = !state
        .equipment()
        .get_equipment(machine)
        .expect("local machine")
        .clutch_disengaged();
    let readiness =
        deep_hearth::equipment::validate_machine_clutch(registries, state, machine, disengage)
            .map_or_else(|error| error.to_string(), |_| "ready".to_owned());
    let _ = writeln!(
        out,
        "     power clutch {} {} | {readiness}",
        machine.value(),
        if disengage { "disengage" } else { "engage" }
    );
}

fn append_converters(registries: &Registries, state: &AppState, out: &mut String) {
    out.push_str("Shaft dynamo (assemble 73): mechanical to electrical, 150 W input, 75% efficiency. Electric shaft motor (assemble 74): electrical to mechanical, 200 W input, 80% efficiency. Place converters beside both buffers in the same cell; opposed engaged machines stop both. Operate the local clutch to isolate a direction without moving equipment. See 'gear find shaft'.\n");
    for status in deep_hearth::energy::player_conversion_status(registries, state) {
        let _ = write!(
            out,
            "  {} #{} | {}",
            status.kind.label(),
            status.machine.value(),
            status.readiness
        );
        if let Some(flow) = status.flow {
            let _ = write!(
                out,
                " | #{} -> #{} | {} drawn -> {} delivered per 3.6 s",
                flow.source.value(),
                flow.destination.value(),
                joule_label(flow.drawn),
                joule_label(flow.delivered)
            );
        }
        let _ = writeln!(out);
        append_clutch_control(registries, state, out, status.machine);
    }
}

fn append_wind_drives(registries: &Registries, state: &AppState, out: &mut String) {
    out.push_str("Wind drive (assemble 76): 8 W in a breeze, 24 W in gusts when pristine; calm, blocked wind, roofs and unavailable buffers stop capture; full flywheels can replenish drag losses. Place on fixed ground beside a mechanical buffer in the same cell. One active rotor per cell; disengage its clutch to stop. Weather and competing equipment can change output.\n");
    for status in deep_hearth::energy::player_wind_drive_status(registries, state) {
        let _ = write!(
            out,
            "  Wind drive #{} | {}",
            status.machine.value(),
            status.readiness
        );
        if let Some(flow) = status.flow {
            let _ = write!(
                out,
                " | H{} receives {} per 3.6 s (conditional)",
                flow.destination.value(),
                joule_label(flow.energy)
            );
        }
        let _ = writeln!(out);
        append_clutch_control(registries, state, out, status.machine);
    }
}

pub(super) fn build(
    registries: &Registries,
    state: &mut AppState,
    id: &str,
    source: Option<&str>,
) -> Result<String, String> {
    let id = EnergyStoreDefinitionId::new(positive_id(id)?);
    let definition = registries
        .energy()
        .get_store(id)
        .filter(|definition| {
            definition.carrier() != EnergyCarrier::Thermal
                && definition.assembly_profile().is_some()
        })
        .ok_or("use an assemblable definition from 'power'")?;
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let source = storage::destination(&inventory, source.unwrap_or("pack"))?;
    let store = validate_assemble_energy_store(registries, state, id, source)
        .map_err(|e| fire::assembly_blocker(registries, e))?
        .commit(state)
        .map_err(|e| e.to_string())?;
    Ok(construction_receipt(
        definition.name(),
        store,
        &stores(registries, state),
        "power",
    ))
}

/// Distinguish the current operation catalog's selection from the durable
/// identity used by recovery and passive-emptying watches.
pub(super) fn construction_receipt(
    name: &str,
    store: EnergyStoreId,
    local: &[EnergyStoreId],
    catalog: &str,
) -> String {
    let selection = local
        .iter()
        .position(|&candidate| candidate == store)
        .map(|index| format!(" (local {catalog} store {})", index + 1))
        .unwrap_or_default();
    format!(
        "Built {name}{selection}. Stable store ID {} for 'recover-energy' or 'wait empty'; inspect '{catalog}' for current operation choices.\n",
        store.value()
    )
}

pub(super) fn upgrade(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    let target = EnergyStoreDefinitionId::new(positive_id(args[1])?);
    // The target carrier determines which displayed store list supplies the index.
    let local = if registries
        .energy()
        .get_store(target)
        .is_some_and(|definition| definition.carrier() == EnergyCarrier::Thermal)
    {
        super::thermal::stores(registries, state)
    } else {
        stores(registries, state)
    };
    let store = local[parse_index(args[0], local.len())? - 1];
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    validate_upgrade_energy_store(
        registries,
        state,
        store,
        target,
        storage::destination(&inventory, args.get(3).copied().unwrap_or("pack"))?,
    )
    .map_err(|e| upgrade_blocker(registries, state, e))?
    .commit(state)
    .map_err(|e| e.to_string())?;
    let stored = state
        .energy()
        .get_store(store)
        .expect("upgraded store retained")
        .stored();
    if stored.is_zero() {
        Ok("Upgraded local power store.\n".to_owned())
    } else {
        Ok(format!(
            "Upgraded local power store; retained {}.\n",
            joule_label(stored)
        ))
    }
}

pub(super) fn start(
    registries: &Registries,
    state: &mut AppState,
    args: &[&str],
) -> Result<String, String> {
    resolve_generation(registries, state, args)?.start(registries, state)
}

enum GenerationAmount {
    Exact(Energy),
    Fill,
    Target(Energy),
}

pub(super) struct GenerationOrder {
    method: ManualPowerMethodId,
    store: EnergyStoreId,
    generator: EquipmentId,
    amount: GenerationAmount,
}

pub(super) fn resolve_generation(
    registries: &Registries,
    state: &AppState,
    args: &[&str],
) -> Result<GenerationOrder, String> {
    let (method, store, amount, target, kind, tool) = match args {
        [method, store, "target", target, kind, tool] => {
            (method, store, "target", Some(*target), kind, tool)
        }
        [method, store, amount, kind, tool] => (method, store, *amount, None, kind, tool),
        _ => {
            return Err(
                "usage: generate METHOD STORE JOULES|fill|target JOULES with TOOL | at STATION"
                    .to_owned(),
            );
        }
    };
    let method = ManualPowerMethodId::new(positive_id(method)?);
    let local = stores(registries, state);
    let store = local[parse_index(store, local.len())? - 1];
    let inventory = project_player_inventory(registries, state).map_err(|e| e.to_string())?;
    let id: EquipmentId = match *kind {
        "with" => {
            inventory.equipment()[parse_index(tool, inventory.equipment().len())? - 1].equipment()
        }
        "at" => {
            let stations = equipment::local_stationary(state);
            stations[parse_index(tool, stations.len())? - 1]
        }
        _ => {
            return Err("select a carried tool with 'with N' or local gear with 'at N'".to_owned());
        }
    };
    let amount = match target {
        Some(value) => GenerationAmount::Target(joules(value)?),
        None if amount == "fill" => GenerationAmount::Fill,
        None => GenerationAmount::Exact(joules(amount)?),
    };
    Ok(GenerationOrder {
        method,
        store,
        generator: id,
        amount,
    })
}

impl GenerationOrder {
    pub(super) fn start(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<String, String> {
        let Self {
            method,
            store,
            generator: id,
            amount,
        } = self;
        // Resolve numbered choices before alignment, but assess charge, losses,
        // condition and reserves at the actual work boundary.
        if !stores(registries, state).contains(&store) {
            return Err("the selected power store is no longer local; inspect 'power'".to_owned());
        }
        let (energy, projection) = if let GenerationAmount::Exact(energy) = amount {
            (energy, String::new())
        } else {
            let plan = match amount {
                GenerationAmount::Target(value) => {
                    target_plan(registries, state, method, id, store, value)?
                }
                _ => fill_plan(registries, state, method, id, store)?,
            };
            let Some(FillPlan {
                energy,
                projected,
                capacity,
            }) = plan
            else {
                return Ok(if matches!(amount, GenerationAmount::Target(_)) {
                    "The selected power store already meets the target charge; no generation started.\n"
                        .to_owned()
                } else {
                    "The selected power store is already full; no generation started.\n".to_owned()
                });
            };
            (
                energy,
                format!(
                    " Projected completion charge: {} / {}.",
                    joule_label(projected),
                    joule_label(capacity)
                ),
            )
        };
        let work = validate_start_manual_power(
            registries,
            state,
            ManualPowerRequest::new(method, id, store, energy),
        )
        .map_err(super::errors::work_start_error)?
        .commit(state)
        .map_err(|e| e.to_string())?;
        Ok(format!(
            "Started generation of {}. Scheduled work: {}.{projection} Use 'wait finish'.\n",
            joule_label(energy),
            activity::gathering_duration(work.completes_at().value() - state.tick().value())
        ))
    }
}
