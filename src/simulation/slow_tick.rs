//! Deterministic slow-tick accounting and cross-owner settlement.

use super::planning::{
    decide_automatic_mining_output, decide_storage_dismantling_after_completions,
    decide_structural_construction_after_completions,
    decide_structural_dismantling_after_completions, decide_surface_gathering_after_completions,
    require_revision_capacity,
};
use super::player_death::{apply_player_death_effects, decide_player_death_effects};
use super::{TickError, TickOutcome, map_block_excavation_tick_error};

use crate::core::state::{AppState, apply_clock_advance, debug_assert_runtime_invariants};
use crate::core::time::SimulationTick;
use crate::energy::{
    apply_carrier_conversion, apply_line_transmission, apply_passive_energy_dissipation,
    apply_wind_capture, assess_player_local_warmth, decide_line_transmission,
    decide_passive_energy_dissipation, idle_conversion_ports, idle_wind_ports,
};
use crate::equipment::{apply_equipment_maintenance_tick, decide_equipment_maintenance_tick};
use crate::fluid::{
    NaturalWaterCycleError, apply_gravity_channel_flow, apply_natural_water_cycle,
    apply_water_lift_pumps, decide_natural_water_cycle, idle_pump_drives,
};
use crate::geology::{apply_field_prospecting_tick, decide_field_prospecting_tick};
use crate::inventory::apply_storage_enclosure_dismantling_tick;
use crate::kobolds::{apply_kobold_scout_tick, apply_temple_warden_tick};
use crate::labor::{
    apply_manual_power_tick, apply_player_work_tick, decide_manual_power_tick,
    decide_player_work_tick, player_work_exertion,
};
use crate::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
use crate::mining::{apply_mining_tick, decide_mining_tick};
use crate::production::{CompletionApplication, apply_completion_plan, decide_due_completions};
use crate::registry::Registries;
use crate::structural::{apply_structural_construction_tick, apply_structural_dismantling_tick};
use crate::surface::apply_surface_gathering_tick;
use crate::survival::{
    SurvivalExertion, SurvivalTickEnvironment, ThermalExposure, apply_survival_tick,
    assess_survival, decide_survival_tick_with_local_heat,
};
use crate::world::{
    NaturalForageCycleError, apply_block_excavation_tick, apply_natural_forage_cycle,
    apply_tree_felling_wear, assess_player_weather_at, decide_block_excavation_tick,
    decide_tree_felling_wear, forage_cycle_deferred_for_surface_reservation,
    validate_due_player_tree_felling,
};

/// Advances the full slow simulation by one 3.6-second physical/accounting quantum.
///
/// Every authoritative subsystem phase is sequenced here. Decisions read the pre-tick state or an
/// explicit same-tick projection when an earlier completion changes a downstream admission fact,
/// then mutations apply in one deterministic order.
pub(super) fn advance_simulation_tick(
    registries: &Registries,
    state: &mut AppState,
    next_tick: SimulationTick,
    locomotion_exertion: SurvivalExertion,
    fall_vitality_loss_ppm: u32,
) -> Result<TickOutcome, TickError> {
    // Natural changes observe the world after same-tick constructions, removals,
    // and excavation. The surface headroom check includes all already-promised
    // player-work mutations plus one prospective forage change. Water has no
    // other slow-tick writer. Stage only fronts where those revision reservations
    // cannot be made, so rejection stays atomic without cloning ordinary fronts.
    let weather_front = next_tick
        .value()
        .is_multiple_of(crate::world::WEATHER_FRONT_TICKS);
    // Preserve the pre-settlement reservation decision. A due harvest can
    // release this reservation before incidental vegetation is considered.
    let defer_natural_forage_cycle =
        weather_front && forage_cycle_deferred_for_surface_reservation(state);
    let water_revision_at_limit = state.fluid().revision() == u64::MAX
        && (state.fluid().has_rain_collectors()
            || (weather_front && state.fluid().spring_soil().next().is_some()));
    if water_revision_at_limit
        || (weather_front
            && state.surface().perennial_resources().next().is_some()
            && !state.can_spend_surface_revisions(1)
            && !defer_natural_forage_cycle)
    {
        let mut staged = state.snapshot_for_control_transaction();
        let outcome = advance_simulation_tick_unstaged(
            registries,
            &mut staged,
            next_tick,
            locomotion_exertion,
            fall_vitality_loss_ppm,
            defer_natural_forage_cycle,
        )?;
        *state = staged;
        return Ok(outcome);
    }
    advance_simulation_tick_unstaged(
        registries,
        state,
        next_tick,
        locomotion_exertion,
        fall_vitality_loss_ppm,
        defer_natural_forage_cycle,
    )
}

fn advance_simulation_tick_unstaged(
    registries: &Registries,
    state: &mut AppState,
    next_tick: SimulationTick,
    locomotion_exertion: SurvivalExertion,
    fall_vitality_loss_ppm: u32,
    defer_natural_forage_cycle: bool,
) -> Result<TickOutcome, TickError> {
    let world_revision_before = state.world().revision();
    let pump_drives = idle_pump_drives(registries, state);
    let conversion_ports = idle_conversion_ports(registries, state);
    let wind_ports = idle_wind_ports(registries, state, next_tick);
    debug_assert_eq!(next_tick.value(), state.tick().value() + 1);

    // Due jobs are indexed by exact authoritative tick. Downstream enclosure dismantling and
    // structural activation use projected owner state because production completion commits first.
    // Snapshot isolation is intentional: every other phase decides against the pre-tick snapshot
    // and defers same-tick completion effects by one tick. Revision-budget prechecks make that
    // deferral fail-closed (a newly freed store, tool, or calorie is denied this tick rather than
    // admitted against stale facts), so no additional projection is needed for those phases.
    let mut completion_plan = decide_due_completions(registries, state, next_tick)?;
    // These snapshots can contain entire inventory and structure owners. Build each once and
    // share its post-production view among all dependent phases instead of cloning it per planner.
    let projected_inventory_after_completions =
        completion_plan.project_inventory_after_deposits(state.inventory());
    let after_production_structures =
        completion_plan.project_structures_after_load(state.structures());
    let structural_construction_plan = decide_structural_construction_after_completions(
        registries,
        state,
        after_production_structures.as_ref(),
        next_tick,
    );
    let structural_dismantling_plan = decide_structural_dismantling_after_completions(
        registries,
        state,
        projected_inventory_after_completions.as_ref(),
        after_production_structures.as_ref(),
        next_tick,
    )?;
    let surface_gathering_plan = decide_surface_gathering_after_completions(
        registries,
        state,
        projected_inventory_after_completions.as_ref(),
        next_tick,
    )?;
    let storage_enclosure_dismantling_plan = decide_storage_dismantling_after_completions(
        registries,
        state,
        projected_inventory_after_completions.as_ref(),
        next_tick,
    )?;
    let block_excavation_plan = decide_block_excavation_tick(
        registries,
        state,
        projected_inventory_after_completions.as_ref(),
        next_tick,
    )
    .map_err(map_block_excavation_tick_error)?;
    let tree_felling_plan = validate_due_player_tree_felling(registries, state, next_tick)
        .map_err(|_| TickError::TreeFellingBlocked)?;
    let equipment_maintenance_plan = decide_equipment_maintenance_tick(state, next_tick);
    let field_prospecting_plan = decide_field_prospecting_tick(registries, state, next_tick)?;
    let manual_power_plan = decide_manual_power_tick(state, next_tick);
    let mining_plan = decide_mining_tick(state, next_tick);
    require_revision_capacity(
        state.mining().revision(),
        [mining_plan
            .as_ref()
            .map_or(0, |plan| plan.mining_revision_steps())],
        TickError::MiningRevisionExhausted,
    )?;
    require_revision_capacity(
        state.geology().revision(),
        [mining_plan
            .as_ref()
            .map_or(0, |plan| plan.geology_revision_steps())],
        TickError::GeologyRevisionExhausted,
    )?;
    let passive_energy_plan = decide_passive_energy_dissipation(registries, state);
    let passive_energy_revision_steps = passive_energy_plan.energy_revision_steps();
    // Passive dissipation is unavoidable, so its incidental mutation must fit
    // beyond all outstanding production and manual-power completion reservations.
    if passive_energy_revision_steps != 0
        && !state.can_spend_energy_revisions(passive_energy_revision_steps)
    {
        return Err(TickError::EnergyRevisionExhausted);
    }
    let local_warmth = assess_player_local_warmth(
        registries,
        state,
        &passive_energy_plan,
        registries
            .survival()
            .physiology()
            .thermal_comfort()
            .local_heat_for_maximum_gain(),
    );
    let work_exertion =
        player_work_exertion(registries, state, completion_plan.availability_changes());
    let exertion = SurvivalExertion::new(
        work_exertion
            .energy_cost_per_tick()
            .checked_add(locomotion_exertion.energy_cost_per_tick())
            .ok_or(TickError::SurvivalEnergyCostOverflow)?,
        work_exertion
            .hydration_loss_per_tick()
            .checked_add(locomotion_exertion.hydration_loss_per_tick())
            .ok_or(TickError::SurvivalHydrationCostOverflow)?,
    );
    let covered = matches!(
        assess_player_overhead_cover(registries, state),
        Some(PlayerOverheadCoverAssessment::Covered)
    );
    let weather = assess_player_weather_at(registries, state, next_tick);
    let (cooling, body_wetting_ppm) = weather.map_or((None, 0), |weather| {
        let (cooling, wetting) = weather.body_conditions_at(
            registries,
            state,
            next_tick,
            covered,
            weather.sheltered_body_levels(registries, state),
        );
        (Some(cooling), wetting)
    });
    let thermal_exposure = ThermalExposure::from_local_conditions(covered, cooling);
    let survival_plan = decide_survival_tick_with_local_heat(
        registries,
        state,
        exertion,
        next_tick,
        SurvivalTickEnvironment {
            local_heat: local_warmth,
            thermal_exposure,
            body_wetting_ppm,
            fall_vitality_loss_ppm,
        },
    )?;
    // Player attention uses the projected survival result so fatality, work release, and direct-
    // consumption cancellation become authoritative on the same tick without reading partially
    // mutated state.
    let player_dead_after_tick = survival_plan
        .as_ref()
        .is_some_and(|plan| plan.player_dead_after_tick());
    let player_death_effects = decide_player_death_effects(
        registries,
        state,
        next_tick,
        player_dead_after_tick,
        &mut completion_plan,
        projected_inventory_after_completions.as_ref(),
    )?;
    let tree_felling_wear_plan = decide_tree_felling_wear(state, next_tick, player_dead_after_tick);
    let inventory_owner_busy = completion_plan.has_inventory_deposits()
        || block_excavation_plan
            .as_ref()
            .is_some_and(|plan| plan.mutates_inventory())
        || surface_gathering_plan.is_some()
        || storage_enclosure_dismantling_plan.is_some()
        || structural_dismantling_plan.is_some()
        || player_death_effects
            .as_ref()
            .is_some_and(|plan| plan.mutates_inventory());
    let automatic_mining_output = decide_automatic_mining_output(
        registries,
        state,
        next_tick,
        mining_plan,
        inventory_owner_busy,
        structural_construction_plan
            .as_ref()
            .is_some_and(|plan| plan.mutates_structures())
            || structural_dismantling_plan.is_some(),
    )?;
    // Production, construction and automatic mining output settle before
    // mechanical work. Any of their actual support-load changes can crack
    // a shaft roller. Include every earlier structural owner in the physical
    // eligibility check, but retain pre-tick shaft and stored-energy custody
    // so newly assembled rollers and newly released work remain deferred.
    let after_construction_structures = structural_construction_plan
        .as_ref()
        .and_then(|plan| plan.project_structures(after_production_structures.as_ref()));
    let before_mining_structures = after_construction_structures
        .as_ref()
        .unwrap_or(after_production_structures.as_ref());
    let after_mining_structures = automatic_mining_output
        .as_ref()
        .and_then(|plan| plan.project_structures(before_mining_structures));
    let effective_structures = after_mining_structures
        .as_ref()
        .unwrap_or(before_mining_structures);
    let mut transmission_plan = decide_line_transmission(
        registries,
        state,
        effective_structures,
        &passive_energy_plan,
        structural_dismantling_plan
            .as_ref()
            .map(|plan| plan.element()),
    );
    // Shafts, unlike passive losses, can defer a transfer. A future job owns
    // its promised revision even if an idle shaft has more stored work to send.
    // Skipping only the optional transfer lets that job progress to completion
    // instead of trapping the entire world on an unadvanceable tick.
    let transmission_revision_steps = transmission_plan.energy_revision_steps();
    if transmission_revision_steps != 0
        && !passive_energy_revision_steps
            .checked_add(transmission_revision_steps)
            .is_some_and(|steps| state.can_spend_energy_revisions(steps))
    {
        transmission_plan = Default::default();
    }
    let transmission_revision_steps = transmission_plan.energy_revision_steps();
    require_revision_capacity(
        state.energy().revision(),
        [
            completion_plan.energy_revision_steps(),
            manual_power_plan
                .as_ref()
                .map_or(0, |plan| plan.energy_revision_steps()),
            passive_energy_revision_steps,
            transmission_revision_steps,
        ],
        TickError::EnergyRevisionExhausted,
    )?;
    require_revision_capacity(
        state.equipment().revision(),
        [
            completion_plan.equipment_revision_steps(),
            mining_plan
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
            manual_power_plan
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
            equipment_maintenance_plan
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
            field_prospecting_plan
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
            u64::from(block_excavation_plan.is_some()),
            tree_felling_wear_plan
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
            player_death_effects
                .as_ref()
                .map_or(0, |plan| plan.equipment_revision_steps()),
        ],
        TickError::EquipmentRevisionExhausted,
    )?;
    let player_work_plan = decide_player_work_tick(
        registries,
        state,
        next_tick,
        completion_plan.availability_changes(),
        player_dead_after_tick,
    )
    .map_err(|_error| TickError::PlayerWorkRevisionExhausted)?;
    // Settle reserved standing wood before other owner completions can alter surface
    // or structure revisions. This is exact mass transfer, not a second growth tick.
    let tree_felling = tree_felling_plan.map(|validated| {
        validated
            .commit(state)
            .unwrap_or_else(|error| panic!("prechecked due tree felling became stale: {error:?}"))
    });
    let CompletionApplication {
        completions: production_completions,
        availability_changes: production_availability_changes,
    } = apply_completion_plan(state, completion_plan)?;
    let (structural_construction, structural_construction_interrupted) =
        apply_structural_construction_tick(state, structural_construction_plan);
    let structural_dismantling =
        apply_structural_dismantling_tick(state, structural_dismantling_plan);
    let block_excavation = apply_block_excavation_tick(registries, state, block_excavation_plan);
    let _completed_mining_job = apply_mining_tick(state, mining_plan);
    let mining_output =
        automatic_mining_output.map(|settlement| settlement.apply_prechecked(state));
    let surface_gathering = apply_surface_gathering_tick(state, surface_gathering_plan);
    let manual_power = apply_manual_power_tick(state, manual_power_plan);
    let equipment_maintenance = apply_equipment_maintenance_tick(state, equipment_maintenance_plan);
    // Only actual prevalidated loss from a receiving thermal store can
    // reopen a cooling/casting admission. Fuel burn is not a charge event.
    let dissipated_sinks: Vec<_> = passive_energy_plan
        .dissipated_stores()
        .filter(|&id| {
            state
                .energy()
                .get_store(id)
                .and_then(|record| registries.energy().get_store(record.definition()))
                .is_some_and(|definition| {
                    definition.carrier() == crate::energy::EnergyCarrier::Thermal
                        && !definition.max_input_power().is_zero()
                })
        })
        .collect();
    apply_passive_energy_dissipation(state, passive_energy_plan);
    let (mechanical_transmissions, electrical_transmissions): (Vec<_>, Vec<_>) =
        apply_line_transmission(state, transmission_plan)
            .into_iter()
            .partition(|receipt| receipt.carrier() == crate::energy::EnergyCarrier::Mechanical);
    let field_prospecting = apply_field_prospecting_tick(state, field_prospecting_plan);
    let storage_enclosure_dismantling =
        apply_storage_enclosure_dismantling_tick(state, storage_enclosure_dismantling_plan);
    apply_player_death_effects(state, player_death_effects);
    // A separate tool can finish production or mining on this tick. Their prevalidated
    // equipment revisions settle first; chopping wears its occupied adze last.
    apply_tree_felling_wear(state, tree_felling_wear_plan);
    let released_player_work = apply_player_work_tick(state, player_work_plan);
    // The slow-tick survival decision is already finalized. Install fatality
    // before residents assess a player's actual living threat: a death on this
    // very tick must not make a corpse deter or challenge a neighboring scout.
    let _ = apply_survival_tick(state, survival_plan);
    // Discharge and infiltration settle before crops compete for that
    // front's water. Newly withdrawn root-zone water cannot discharge again
    // on the same front; residents see the actual remaining standing volume.
    let natural_water_plan = decide_natural_water_cycle(registries, state, next_tick)
        .map_err(|NaturalWaterCycleError::RevisionExhausted| TickError::FluidRevisionExhausted)?;
    apply_natural_water_cycle(state, natural_water_plan);
    if !defer_natural_forage_cycle {
        apply_natural_forage_cycle(registries, state, next_tick).map_err(
            |NaturalForageCycleError::RevisionExhausted| TickError::SurfaceRevisionExhausted,
        )?;
    }
    // Woodland shares the post-forage finite water balance. Daily uptake is
    // optional and never consumes revision space reserved for admitted work.
    crate::world::apply_natural_woodland_water_cycle(registries, state, next_tick);
    // Organic substrate settlement follows crop/water allocation. Replenished
    // mycelium can fruit on a later front, not retroactively on this one.
    crate::world::apply_natural_decomposition_cycle(registries, state, next_tick);
    crate::world::apply_natural_woodland_nutrient_cycle(registries, state, next_tick);
    crate::world::apply_natural_woodland_hydric_cycle(registries, state, next_tick);
    crate::world::apply_natural_woodland_population_cycle(registries, state, next_tick);
    crate::world::apply_natural_woodland_light_cycle(registries, state, next_tick);
    let gravity_settlement = apply_gravity_channel_flow(registries, state);
    let water_lift_flows = apply_water_lift_pumps(
        registries,
        state,
        pump_drives,
        &gravity_settlement,
        &mechanical_transmissions,
    );
    let conversion_flows = apply_carrier_conversion(
        registries,
        state,
        conversion_ports,
        &mechanical_transmissions,
        &electrical_transmissions,
        &water_lift_flows,
    );
    let wind_captures = apply_wind_capture(
        registries,
        state,
        wind_ports,
        next_tick,
        &mechanical_transmissions,
        &water_lift_flows,
        &conversion_flows,
    );
    let temple_drive_services = apply_temple_warden_tick(registries, state, next_tick);
    let (kobold_scout, kobold_alarm_pulses) = apply_kobold_scout_tick(registries, state, next_tick);
    if player_dead_after_tick {
        // Raised weapons cannot survive a fatal survival transition or grant a charged respawn hit.
        state.combat_state_mut().clear_preparation_on_death();
        // Buffered actions are only valid for a living player. Clear them inside the slow
        // transaction, before its invariant check and any subsequent save can observe death.
        let _ = crate::logistics::take_player_pending_primary_break(state);
        let _ = crate::logistics::take_player_pending_secondary_use(state);
    }
    crate::inventory::apply_ambient_solid_cooling(registries, state, next_tick);
    apply_clock_advance(state, next_tick);
    // A fresh batch is an optional ordinary admission after every already-promised
    // tick mutation settled. Rejection leaves the retained order awaiting resume.
    let charged: Vec<_> = manual_power
        .filter(|receipt| !receipt.energy().is_zero())
        .map(|receipt| receipt.destination())
        .into_iter()
        .chain(
            mechanical_transmissions
                .iter()
                .chain(&electrical_transmissions)
                .filter(|receipt| !receipt.delivered().is_zero())
                .map(|receipt| receipt.destination()),
        )
        .chain(
            conversion_flows
                .iter()
                .filter(|receipt| !receipt.delivered.is_zero())
                .map(|receipt| receipt.destination),
        )
        .chain(wind_captures.iter().map(|receipt| receipt.destination))
        .collect();
    crate::production::continue_local_production_order(
        registries,
        state,
        &production_completions,
        &charged,
        &dissipated_sinks,
    );

    // Residents can inflict nonlethal contact injury after basal survival settles.
    // Report the final authoritative vitality, not the earlier physiology plan.
    let survival = assess_survival(registries, state);

    debug_assert_runtime_invariants(registries, state, world_revision_before);
    Ok(TickOutcome {
        tick: next_tick,
        released_player_work,
        production_availability_changes,
        production_completions,
        mining_output,
        surface_gathering,
        block_excavation,
        tree_felling,
        manual_power,
        mechanical_transmissions,
        electrical_transmissions,
        gravity_channel_feeds: gravity_settlement.feeds,
        water_lift_flows,
        conversion_flows,
        wind_captures,
        equipment_maintenance,
        storage_enclosure_dismantling,
        structural_construction,
        structural_construction_interrupted,
        structural_dismantling,
        field_prospecting,
        kobold_scout,
        kobold_alarm_pulses,
        temple_drive_services,
        survival,
    })
}
