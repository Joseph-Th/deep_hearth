//! Live-player physiological resolution for one authoritative survival tick.

use crate::core::quantity::{Energy, Volume};
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::labor::{PlayerWork, SleepSurface, local_sleep_surface};
use crate::registry::Registries;
use crate::survival::assessment::accumulate_diet_supported_vitality_recovery;
use crate::survival::consumption::{DirectConsumptionInstallment, direct_consumption_installment};
use crate::survival::state::{PlayerSurvivalRecord, player_record_with_thermal_comfort};
use crate::survival::{
    FoodCategory, SurvivalExertion, SurvivalTickResourceCostError, Vitality,
    resolve_survival_tick_resource_cost,
};

use super::SurvivalTickError;

pub(super) struct LivePlayerTickResolution {
    pub(super) after: PlayerSurvivalRecord,
    pub(super) clear_pending_consumption: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TickResourceResolution {
    after_intake: PlayerSurvivalRecord,
    energy_deficit: bool,
    hydration_deficit: bool,
    thermal_deficit: bool,
}

fn apply_direct_consumption_installment(
    physiology: crate::survival::PhysiologyDefinition,
    before: PlayerSurvivalRecord,
    installment: DirectConsumptionInstallment,
    energy_shortfall: Energy,
    hydration_shortfall: Volume,
) -> PlayerSurvivalRecord {
    let residual_energy = installment
        .energy()
        .checked_sub(energy_shortfall)
        .unwrap_or(Energy::ZERO);
    let available_energy = physiology
        .maximum_metabolic_energy()
        .checked_sub(before.metabolic_energy())
        .unwrap_or_else(|| panic!("trusted survival energy exceeded authored maximum"));
    let metabolic_energy = before
        .metabolic_energy()
        .checked_add(residual_energy.min(available_energy))
        .unwrap_or_else(|| unreachable!("capped direct-consumption energy fits reserve"));

    let available_hydration = physiology
        .maximum_hydration()
        .checked_sub(before.hydration())
        .unwrap_or_else(|| panic!("trusted survival hydration exceeded authored maximum"));
    let residual_hydration = installment
        .hydration()
        .microliters()
        .saturating_sub(u128::from(hydration_shortfall.microliters()));
    let hydration_gained = residual_hydration.min(u128::from(available_hydration.microliters()));
    let hydration_gained = Volume::from_microliters(
        u64::try_from(hydration_gained)
            .unwrap_or_else(|_| unreachable!("capped hydration installment fits u64")),
    );
    let hydration = before
        .hydration()
        .checked_add(hydration_gained)
        .unwrap_or_else(|| unreachable!("capped direct-consumption hydration fits reserve"));

    let mut nutrition = before.nutrition();
    for category in [
        FoodCategory::Grain,
        FoodCategory::Fruit,
        FoodCategory::Protein,
    ] {
        nutrition = nutrition
            .add(category, installment.nutrition().get(category))
            .0;
    }
    player_record_with_thermal_comfort(
        metabolic_energy,
        hydration,
        before.vitality(),
        nutrition,
        before.vitality_recovery_remainder(),
        before.thermal_comfort_ppm(),
    )
}

fn resolve_pending_installment(
    registries: &Registries,
    state: &AppState,
    next_tick: SimulationTick,
) -> DirectConsumptionInstallment {
    let Some(pending) = state.survival().pending_direct_consumption() else {
        return DirectConsumptionInstallment::default();
    };
    direct_consumption_installment(registries, pending, state.tick(), next_tick)
}

fn resolve_tick_resources(
    physiology: crate::survival::PhysiologyDefinition,
    before: PlayerSurvivalRecord,
    exertion: SurvivalExertion,
    installment: DirectConsumptionInstallment,
    local_heat: Energy,
    thermal_exposure: crate::survival::ThermalExposure,
) -> Result<TickResourceResolution, SurvivalTickError> {
    let resource_cost =
        resolve_survival_tick_resource_cost(physiology, exertion).map_err(|error| match error {
            SurvivalTickResourceCostError::EnergyOverflow => SurvivalTickError::EnergyCostOverflow,
            SurvivalTickResourceCostError::HydrationOverflow => {
                SurvivalTickError::HydrationCostOverflow
            }
        })?;
    let energy_cost = resource_cost.metabolic_energy();
    let hydration_loss = resource_cost.hydration();
    let energy_shortfall = energy_cost
        .checked_sub(before.metabolic_energy())
        .unwrap_or(Energy::ZERO);
    let hydration_shortfall = hydration_loss
        .checked_sub(before.hydration())
        .unwrap_or(Volume::ZERO);
    let energy_after_cost = before
        .metabolic_energy()
        .checked_sub(energy_cost)
        .unwrap_or(Energy::ZERO);
    let hydration_after_cost = before
        .hydration()
        .checked_sub(hydration_loss)
        .unwrap_or(Volume::ZERO);
    let thermal = physiology.thermal_comfort();
    let thermal_loss = thermal.exposure_loss_ppm_per_tick(thermal_exposure);
    let heat_gain = thermal
        .local_heat_gain_ppm(local_heat)
        .saturating_add(
            thermal
                .resting_warmth_gain_ppm_per_tick(thermal_exposure, before.thermal_comfort_ppm()),
        )
        .saturating_add(physiology.active_work_heat_gain_ppm_per_tick(exertion));
    let heat_shortfall = thermal_loss.saturating_sub(before.thermal_comfort_ppm());
    let thermal_after_loss = before.thermal_comfort_ppm().saturating_sub(thermal_loss);
    let thermal_after = thermal_after_loss
        .saturating_add(heat_gain.saturating_sub(heat_shortfall))
        .min(crate::core::arithmetic::NORMALIZED_PARTS_PER_MILLION);
    let after_cost = player_record_with_thermal_comfort(
        energy_after_cost,
        hydration_after_cost,
        before.vitality(),
        before.nutrition(),
        before.vitality_recovery_remainder(),
        thermal_after,
    );
    Ok(TickResourceResolution {
        after_intake: apply_direct_consumption_installment(
            physiology,
            after_cost,
            installment,
            energy_shortfall,
            hydration_shortfall,
        ),
        energy_deficit: {
            // Strict less-than is intentional: an installment covering the basal plus exertion
            // cost exactly leaves reserves at zero with no vitality penalty, a deterministic
            // one-tick grace at the exact-cover boundary.
            installment.energy() < energy_shortfall
        },
        hydration_deficit: installment.hydration().microliters()
            < u128::from(hydration_shortfall.microliters()),
        // At zero comfort, merely balancing a positive ongoing cold exposure
        // cannot prevent injury: recovery requires net warming. An exposure
        // rounded to zero loss cannot inflict further cold injury, even when
        // the player's previous warmth reserve is still depleted.
        thermal_deficit: heat_gain < heat_shortfall
            || (thermal_loss != 0 && before.thermal_comfort_ppm() == 0 && thermal_after == 0),
    })
}

fn resolve_vitality(
    physiology: crate::survival::PhysiologyDefinition,
    before: PlayerSurvivalRecord,
    resources: TickResourceResolution,
    fall_vitality_loss_ppm: u32,
    recovery_allowed: bool,
) -> (Vitality, u32) {
    let mut vitality_loss = fall_vitality_loss_ppm;
    if resources.energy_deficit {
        vitality_loss =
            vitality_loss.saturating_add(physiology.starvation_vitality_loss_ppm_per_tick());
    }
    if resources.hydration_deficit {
        vitality_loss =
            vitality_loss.saturating_add(physiology.dehydration_vitality_loss_ppm_per_tick());
    }
    if resources.thermal_deficit {
        vitality_loss = vitality_loss.saturating_add(
            physiology
                .thermal_comfort()
                .cold_vitality_loss_ppm_per_tick(),
        );
    }
    let mut recovery_remainder = before.vitality_recovery_remainder();
    let vitality_ppm = if vitality_loss > 0 {
        before
            .vitality()
            .parts_per_million()
            .saturating_sub(vitality_loss)
    } else if recovery_allowed
        && resources.after_intake.metabolic_energy() >= physiology.hungry_below()
        && resources.after_intake.hydration() >= physiology.thirsty_below()
        && resources.after_intake.thermal_comfort_ppm()
            >= physiology.thermal_comfort().warning_below_ppm()
        && before.vitality() < Vitality::MAXIMUM
    {
        let (recovery, next_remainder) = accumulate_diet_supported_vitality_recovery(
            physiology,
            resources.after_intake.nutrition(),
            recovery_remainder,
        );
        recovery_remainder = next_remainder;
        let recovered = before
            .vitality()
            .parts_per_million()
            .saturating_add(recovery)
            .min(Vitality::MAXIMUM.parts_per_million());
        if recovered == Vitality::MAXIMUM.parts_per_million() {
            recovery_remainder = 0;
        }
        recovered
    } else {
        if before.vitality() == Vitality::MAXIMUM {
            recovery_remainder = 0;
        }
        before.vitality().parts_per_million()
    };
    (
        Vitality::from_parts_per_million_unchecked(vitality_ppm),
        recovery_remainder,
    )
}

/// Physical effects resolved together at the same authoritative slow tick.
#[derive(Clone, Copy)]
pub(crate) struct SurvivalTickEnvironment {
    pub(crate) local_heat: Energy,
    pub(crate) thermal_exposure: crate::survival::ThermalExposure,
    pub(crate) precipitation: crate::world::Precipitation,
    pub(crate) fall_vitality_loss_ppm: u32,
}

pub(super) fn resolve_live_player_tick(
    registries: &Registries,
    state: &AppState,
    before: PlayerSurvivalRecord,
    exertion: SurvivalExertion,
    next_tick: SimulationTick,
    exposure: SurvivalTickEnvironment,
) -> Result<LivePlayerTickResolution, SurvivalTickError> {
    let SurvivalTickEnvironment {
        local_heat,
        thermal_exposure,
        precipitation,
        fall_vitality_loss_ppm,
    } = exposure;
    let physiology = registries.survival().physiology();
    let installment = resolve_pending_installment(registries, state, next_tick);
    let sleeping = matches!(
        state.player_work().active(),
        Some(PlayerWork::Sleeping { .. })
    );
    let sleep_surface = if sleeping {
        local_sleep_surface(state)
    } else {
        SleepSurface::Ground
    };
    let resources = resolve_tick_resources(
        physiology,
        before,
        exertion,
        installment,
        local_heat,
        crate::survival::wetness::body_exposure(
            thermal_exposure,
            before.wetness_ppm(),
            sleep_surface,
        ),
    )?;
    let restorative_sleep = sleeping
        && !resources.energy_deficit
        && !resources.hydration_deficit
        && !resources.thermal_deficit
        && resources.after_intake.metabolic_energy() >= physiology.hungry_below()
        && resources.after_intake.hydration() >= physiology.thirsty_below()
        && resources.after_intake.thermal_comfort_ppm()
            >= physiology.thermal_comfort().warning_below_ppm()
        && fall_vitality_loss_ppm == 0;
    let wake_debt = if restorative_sleep {
        let rate = sleep_surface.recovery_rate();
        before.wake_debt_ticks().saturating_sub(rate)
    } else {
        before
            .wake_debt_ticks()
            .saturating_add(1)
            .min(crate::survival::MAX_WAKE_DEBT_TICKS)
    };
    let (vitality_after, recovery_remainder) = resolve_vitality(
        physiology,
        before,
        resources,
        fall_vitality_loss_ppm,
        restorative_sleep || !before.is_fatigued(),
    );
    let clear_pending_consumption = installment.completes() || vitality_after == Vitality::ZERO;
    let nutrition_after = resources
        .after_intake
        .nutrition()
        .decay(physiology.nutrition().decay_ppm_per_tick());
    let after = player_record_with_thermal_comfort(
        resources.after_intake.metabolic_energy(),
        resources.after_intake.hydration(),
        vitality_after,
        nutrition_after,
        recovery_remainder,
        resources.after_intake.thermal_comfort_ppm(),
    )
    .with_wake_debt(wake_debt)
    .with_wetness(crate::survival::wetness::settle_wetness(
        before.wetness_ppm(),
        precipitation,
        local_heat,
        physiology.thermal_comfort(),
    ));
    Ok(LivePlayerTickResolution {
        after,
        clear_pending_consumption,
    })
}
