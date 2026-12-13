//! Read-only survival assessment and diet-supported vitality-recovery arithmetic.

use crate::core::arithmetic::scaled_ratio_floor_saturating;
use crate::core::quantity::{Energy, Volume};
use crate::core::state::AppState;
use crate::core::time::TickSpan;
use crate::labor::{PlayerWork, local_sleep_surface};
use crate::logistics::{PlayerOverheadCoverAssessment, assess_player_overhead_cover};
use crate::registry::Registries;

use super::state::PlayerSurvivalRecord;
use super::{
    NUTRITION_PARTS_PER_MILLION, NutritionReserves, PhysiologyDefinition, ThermalExposure, Vitality,
};

/// Conditional warmth runway at the player's current position, assuming no local heat.
///
/// This is an actionable forecast, not a promise about weather, travel or future fuel. The
/// cover alternatives model overhead sky and its effect on local airflow, while retaining
/// the actual lateral inlets. Only `current()` describes the player's actual terrain and
/// active structures. Active sleep insulation lasts only to its scheduled end.
/// Missing world authority cannot be mistaken for open sky or for shelter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerUnheatedComfortRunway {
    overhead_cover: PlayerOverheadCoverAssessment,
    wind_shelter: Option<PlayerWindShelter>,
    current: Option<TickSpan>,
    if_open: Option<TickSpan>,
    if_covered: Option<TickSpan>,
    weather_changes_in: Option<TickSpan>,
}

/// Number of body levels shielded from real local airflow by walls, trunks,
/// or the lack of an open inlet beneath cover. Regional air temperature stays unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerWindShelter {
    Calm,
    Exposed,
    Partial,
    Sheltered,
}

/// Time until a living player's first hunger/thirst warning while resting without intake.
/// Movement, labor, meals, illness or other future changes invalidate these conditional
/// estimates; they are not a guarantee of uninterrupted safe travel. No forecast is
/// offered while already-admitted intake or non-sleep player work is scheduled to change the reserves.
/// Sleep incurs the same basal costs as awake rest, so its remaining interval can be assessed.
/// Exertion already incurred by control-rate movement is charged at the next slow tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerRestingProvisionRunway {
    hungry_in: Option<TickSpan>,
    thirsty_in: Option<TickSpan>,
    starving_in: Option<TickSpan>,
    dehydrated_in: Option<TickSpan>,
}

impl PlayerRestingProvisionRunway {
    /// `None` means no finite duration is representable at this resting rate.
    #[must_use]
    pub const fn hungry_in(self) -> Option<TickSpan> {
        self.hungry_in
    }

    #[must_use]
    pub const fn thirsty_in(self) -> Option<TickSpan> {
        self.thirsty_in
    }

    /// When the metabolic reserve reaches zero at the same conditional resting rate.
    #[must_use]
    pub const fn starving_in(self) -> Option<TickSpan> {
        self.starving_in
    }

    /// When the hydration reserve reaches zero at the same conditional resting rate.
    #[must_use]
    pub const fn dehydrated_in(self) -> Option<TickSpan> {
        self.dehydrated_in
    }
}

fn warning_runway(remaining: u128, warning: u128, loss: u128) -> Option<TickSpan> {
    // A zero threshold still has a real zero-reserve emergency state.
    let comfortable_floor = warning.max(1);
    if remaining < comfortable_floor {
        return Some(TickSpan::ZERO);
    }
    if loss == 0 {
        return None;
    }
    let to_spend = remaining - comfortable_floor + 1;
    u64::try_from(to_spend.div_ceil(loss))
        .ok()
        .map(TickSpan::new)
}

/// Control-rate movement can incur energy and hydration cost before the next survival tick.
/// Charge this one-time debt in the forecast, but not before its slow-tick settlement.
fn warning_runway_with_pending_exertion(
    remaining: u128,
    warning: u128,
    basal_loss: u128,
    pending_exertion: u128,
) -> Option<TickSpan> {
    let comfortable_floor = warning.max(1);
    if remaining < comfortable_floor {
        return Some(TickSpan::ZERO);
    }
    let after_pending = remaining.saturating_sub(pending_exertion);
    if after_pending < comfortable_floor {
        return Some(TickSpan::new(1));
    }
    warning_runway(after_pending, warning, basal_loss)
}

/// A player-visible resting baseline for deciding whether to provision before work or travel.
/// Uses the same current reserves and basal costs as survival execution, without assuming that
/// later locomotion or manual work is free.
#[must_use]
pub fn assess_player_resting_provision_runway(
    registries: &Registries,
    state: &AppState,
) -> Option<PlayerRestingProvisionRunway> {
    let player = state.survival().player()?;
    if player.vitality() == Vitality::ZERO
        || state.survival().pending_direct_consumption().is_some()
        || state
            .player_work()
            .active()
            .is_some_and(|work| !matches!(work, PlayerWork::Sleeping { .. }))
    {
        return None;
    }
    let unsettled_exertion = state.logistics().player()?.locomotion_exertion().pending();
    let physiology = registries.survival().physiology();
    Some(PlayerRestingProvisionRunway {
        hungry_in: warning_runway_with_pending_exertion(
            player.metabolic_energy().nanojoules(),
            physiology.hungry_below().nanojoules(),
            physiology.basal_energy_cost_per_tick().nanojoules(),
            unsettled_exertion.energy_cost_per_tick().nanojoules(),
        ),
        thirsty_in: warning_runway_with_pending_exertion(
            u128::from(player.hydration().microliters()),
            u128::from(physiology.thirsty_below().microliters()),
            u128::from(physiology.hydration_loss_per_tick().microliters()),
            u128::from(unsettled_exertion.hydration_loss_per_tick().microliters()),
        ),
        starving_in: warning_runway_with_pending_exertion(
            player.metabolic_energy().nanojoules(),
            0,
            physiology.basal_energy_cost_per_tick().nanojoules(),
            unsettled_exertion.energy_cost_per_tick().nanojoules(),
        ),
        dehydrated_in: warning_runway_with_pending_exertion(
            u128::from(player.hydration().microliters()),
            0,
            u128::from(physiology.hydration_loss_per_tick().microliters()),
            u128::from(unsettled_exertion.hydration_loss_per_tick().microliters()),
        ),
    })
}

impl PlayerUnheatedComfortRunway {
    #[must_use]
    pub const fn overhead_cover(self) -> PlayerOverheadCoverAssessment {
        self.overhead_cover
    }

    /// `None` denotes an ungenerated opening without a regional wind field.
    #[must_use]
    pub const fn wind_shelter(self) -> Option<PlayerWindShelter> {
        self.wind_shelter
    }

    /// Ticks until the first chilly/cold state at rest without external heat.
    /// `None` means either unknown terrain/roof truth or comfortable thermal equilibrium.
    /// `overhead_cover()` distinguishes unavailable world truth from a known
    /// exposure with no finite discomfort horizon.
    #[must_use]
    pub const fn current(self) -> Option<TickSpan> {
        self.current
    }

    #[must_use]
    /// `None` means open-air resting equilibrium stays comfortable.
    pub const fn if_open(self) -> Option<TickSpan> {
        self.if_open
    }

    #[must_use]
    /// `None` means covered resting equilibrium stays comfortable.
    pub const fn if_covered(self) -> Option<TickSpan> {
        self.if_covered
    }

    /// The forecast assumes current weather stays unchanged. This bound tells
    /// the player when a regional front or day-phase transition may invalidate it.
    #[must_use]
    pub const fn weather_changes_in(self) -> Option<TickSpan> {
        self.weather_changes_in
    }
}

/// Combines real current cover, live survival reserve and resting thermal regulation.
/// The projection is deliberately conditional on staying in place without a heat source.
/// Alternatives assume open or closed sky above both body samples, retaining
/// existing lateral obstacles and upwind sky. They do not assess whether a
/// particular roof can be built or whether its footprint changes those inlets.
#[must_use]
pub fn assess_player_unheated_comfort_runway(
    registries: &Registries,
    state: &AppState,
) -> Option<PlayerUnheatedComfortRunway> {
    unheated_comfort_runway(registries, state, None)
}

/// Conditional first cold warning within the requested sleep interval, assuming
/// unchanged local weather and no additional heat. This previews the actual
/// local sleep surface without admitting work or changing the clock. A nearby
/// radiating source suppresses this unheated warning, not other survival risks.
/// Sleep admission remains the labor owner's responsibility.
#[must_use]
pub fn assess_player_sleep_cold_warning(
    registries: &Registries,
    state: &AppState,
    duration: TickSpan,
) -> Option<TickSpan> {
    if !crate::energy::project_player_nearby_warmth_sources(registries, state).is_empty() {
        return None;
    }
    unheated_comfort_runway(registries, state, Some(duration))?
        .current()
        .filter(|ticks| ticks.value() <= duration.value())
}

fn unheated_comfort_runway(
    registries: &Registries,
    state: &AppState,
    planned_sleep: Option<TickSpan>,
) -> Option<PlayerUnheatedComfortRunway> {
    let player = state.survival().player()?;
    if player.vitality() == Vitality::ZERO {
        return None;
    }
    let cover = assess_player_overhead_cover(registries, state)?;
    let comfort = registries.survival().physiology().thermal_comfort();
    let weather = crate::world::assess_player_weather(registries, state);
    let sheltered_levels = weather.map(|weather| weather.sheltered_body_levels(registries, state));
    let wind_shelter =
        weather
            .zip(sheltered_levels)
            .map(|(weather, levels)| match weather.wind_direction() {
                None => PlayerWindShelter::Calm,
                Some(_) => match levels {
                    0 => PlayerWindShelter::Exposed,
                    1 => PlayerWindShelter::Partial,
                    2 => PlayerWindShelter::Sheltered,
                    _ => unreachable!("there are exactly two wind-facing body samples"),
                },
            });
    let sleep = planned_sleep
        .or_else(|| match state.player_work().active() {
            Some(PlayerWork::Sleeping { work }) => {
                work.completes_at().checked_duration_since(state.tick())
            }
            _ => None,
        })
        .map(|duration| (local_sleep_surface(state), duration));
    let runway = |covered, cooling, incoming| {
        super::wetness::unheated_runway(
            comfort,
            player.thermal_comfort_ppm(),
            player.wetness_ppm(),
            ThermalExposure::from_local_conditions(covered, cooling),
            incoming,
            sleep,
        )
    };
    let open_cooling =
        weather.map(|weather| weather.projected_cooling_multiplier_ppm(registries, state, true));
    let covered_cooling =
        weather.map(|weather| weather.projected_cooling_multiplier_ppm(registries, state, false));
    let open_incoming = weather.map_or(0, |w| w.precipitation().body_wetting_ppm());
    let if_open = runway(false, open_cooling, open_incoming);
    let if_covered = runway(true, covered_cooling, 0);
    let (actual_cooling, incoming) =
        weather
            .zip(sheltered_levels)
            .map_or((None, 0), |(w, levels)| {
                let (cooling, wetting) = w.body_conditions_at(
                    registries,
                    state,
                    state.tick(),
                    cover == PlayerOverheadCoverAssessment::Covered,
                    levels,
                );
                (Some(cooling), wetting)
            });
    // Identical physical exposure and wetting have identical runways,
    // including any sleeping interval. Do not simulate that transient twice.
    let current = match cover {
        PlayerOverheadCoverAssessment::Open
            if actual_cooling == open_cooling && incoming == open_incoming =>
        {
            if_open
        }
        PlayerOverheadCoverAssessment::Covered
            if actual_cooling == covered_cooling && incoming == 0 =>
        {
            if_covered
        }
        PlayerOverheadCoverAssessment::Open => runway(false, actual_cooling, incoming),
        PlayerOverheadCoverAssessment::Covered => runway(true, actual_cooling, incoming),
        PlayerOverheadCoverAssessment::WorldUnavailable => None,
    };
    Some(PlayerUnheatedComfortRunway {
        overhead_cover: cover,
        wind_shelter,
        current,
        if_open,
        if_covered,
        weather_changes_in: weather.map(|weather| weather.changes_in()),
    })
}

/// Qualitative energy state derived from authored physiology thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HungerState {
    Fed,
    Hungry,
    Starving,
}

/// Qualitative hydration state derived from authored physiology thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HydrationState {
    Hydrated,
    Thirsty,
    Dehydrated,
}

/// Qualitative short-horizon warmth state derived from authored physiology thresholds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThermalComfortState {
    Comfortable,
    Chilly,
    Cold,
}

/// Read-only survival projection suitable for UI and gameplay policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurvivalAssessment {
    metabolic_energy: Energy,
    hydration: Volume,
    vitality: Vitality,
    nutrition: NutritionReserves,
    diet_quality_ppm: u32,
    diet_supported_vitality_recovery_ppm_per_tick: u32,
    recovery_remainder: u32,
    hunger: HungerState,
    hydration_state: HydrationState,
    thermal_comfort_ppm: u32,
    thermal_comfort_state: ThermalComfortState,
    wetness_ppm: u32,
    fatigued: bool,
}

impl SurvivalAssessment {
    #[must_use]
    pub const fn metabolic_energy(self) -> Energy {
        self.metabolic_energy
    }

    #[must_use]
    pub const fn hydration(self) -> Volume {
        self.hydration
    }

    /// Presentation-only percentages of the authored food and water reserves.
    /// Keep scaling lazy: survival assessments also run during simulation and
    /// gameplay planning, which must not pay for percentage divisions.
    #[must_use]
    pub fn reserve_percentages(self, registries: &Registries) -> (u8, u8) {
        let physiology = registries.survival().physiology();
        (
            reserve_percent(
                self.metabolic_energy.nanojoules(),
                physiology.maximum_metabolic_energy().nanojoules(),
            ),
            reserve_percent(
                u128::from(self.hydration.microliters()),
                u128::from(physiology.maximum_hydration().microliters()),
            ),
        )
    }

    #[must_use]
    pub const fn vitality(self) -> Vitality {
        self.vitality
    }

    #[must_use]
    pub const fn nutrition(self) -> NutritionReserves {
        self.nutrition
    }

    #[must_use]
    pub const fn diet_quality_ppm(self) -> u32 {
        self.diet_quality_ppm
    }

    /// Returns a coarse whole-ppm per-tick vitality-recovery signal supported by recent dietary
    /// balance, rounded to the nearest ppm for presentation.
    ///
    /// The survival owner still accumulates sub-ppm recovery exactly; this read surface avoids
    /// implying that tiny fractional differences are automatically meaningful player decisions.
    /// Recovery still requires the player to remain above the authored hunger and thirst warning
    /// thresholds and at or above the thermal-comfort warning threshold.
    #[must_use]
    pub const fn diet_supported_vitality_recovery_ppm_per_tick(self) -> u32 {
        self.diet_supported_vitality_recovery_ppm_per_tick
    }

    /// Conditional time to full vitality at unchanged dietary balance, with
    /// adequate food, water and warmth and no additional harm.
    #[must_use]
    pub fn recovery_duration_at_current_diet(self, registries: &Registries) -> Option<TickSpan> {
        if self.vitality == Vitality::ZERO {
            return None;
        }
        let missing = Vitality::MAXIMUM.parts_per_million() - self.vitality.parts_per_million();
        if missing == 0 {
            return Some(TickSpan::ZERO);
        }
        let numerator = diet_recovery_numerator(registries.survival().physiology(), self.nutrition);
        if numerator == 0 {
            return None;
        }
        let needed = u64::from(missing) * u64::from(NUTRITION_PARTS_PER_MILLION)
            - u64::from(self.recovery_remainder);
        Some(TickSpan::new(needed.div_ceil(numerator)))
    }

    #[must_use]
    pub const fn hunger(self) -> HungerState {
        self.hunger
    }

    #[must_use]
    pub const fn hydration_state(self) -> HydrationState {
        self.hydration_state
    }

    #[must_use]
    pub const fn wetness_ppm(self) -> u32 {
        self.wetness_ppm
    }

    #[must_use]
    pub const fn is_fatigued(self) -> bool {
        self.fatigued
    }

    #[must_use]
    pub const fn thermal_comfort_ppm(self) -> u32 {
        self.thermal_comfort_ppm
    }

    #[must_use]
    pub const fn thermal_comfort_state(self) -> ThermalComfortState {
        self.thermal_comfort_state
    }
}

/// Returns the current survival projection when a player has been admitted.
#[must_use]
pub fn assess_survival(registries: &Registries, state: &AppState) -> Option<SurvivalAssessment> {
    state
        .survival()
        .player()
        .copied()
        .map(|player| assess_record(registries, player))
}

fn reserve_percent(remaining: u128, maximum: u128) -> u8 {
    // A direct multiplication can overflow for a valid full-width energy reserve.
    // Trusted survival reserves cannot exceed the authored maximum.
    u8::try_from(scaled_ratio_floor_saturating(remaining, maximum, 100))
        .unwrap_or_else(|_| unreachable!("validated survival reserve cannot exceed 100%"))
}

pub(super) fn assess_record(
    registries: &Registries,
    player: PlayerSurvivalRecord,
) -> SurvivalAssessment {
    let physiology = registries.survival().physiology();
    let hunger = if player.metabolic_energy().is_zero() {
        HungerState::Starving
    } else if player.metabolic_energy() < physiology.hungry_below() {
        HungerState::Hungry
    } else {
        HungerState::Fed
    };
    let hydration_state = if player.hydration().is_zero() {
        HydrationState::Dehydrated
    } else if player.hydration() < physiology.thirsty_below() {
        HydrationState::Thirsty
    } else {
        HydrationState::Hydrated
    };
    let thermal_comfort_state = if player.thermal_comfort_ppm() == 0 {
        ThermalComfortState::Cold
    } else if player.thermal_comfort_ppm() < physiology.thermal_comfort().warning_below_ppm() {
        ThermalComfortState::Chilly
    } else {
        ThermalComfortState::Comfortable
    };
    SurvivalAssessment {
        metabolic_energy: player.metabolic_energy(),
        hydration: player.hydration(),
        vitality: player.vitality(),
        nutrition: player.nutrition(),
        diet_quality_ppm: player.nutrition().quality_ppm(),
        diet_supported_vitality_recovery_ppm_per_tick:
            diet_supported_vitality_recovery_ppm_per_tick(physiology, player.nutrition()),
        recovery_remainder: player.vitality_recovery_remainder(),
        hunger,
        hydration_state,
        thermal_comfort_ppm: player.thermal_comfort_ppm(),
        thermal_comfort_state,
        wetness_ppm: player.wetness_ppm(),
        fatigued: player.is_fatigued(),
    }
}

#[cfg(test)]
#[path = "assessment_tests.rs"]
mod tests;

fn diet_recovery_numerator(physiology: PhysiologyDefinition, nutrition: NutritionReserves) -> u64 {
    u64::from(physiology.nutrition().vitality_recovery_ppm_per_tick())
        * u64::from(nutrition.quality_ppm())
}

fn diet_supported_vitality_recovery_ppm_per_tick(
    physiology: PhysiologyDefinition,
    nutrition: NutritionReserves,
) -> u32 {
    let scale = u64::from(NUTRITION_PARTS_PER_MILLION);
    let recovery = (diet_recovery_numerator(physiology, nutrition) + scale / 2) / scale;
    u32::try_from(recovery)
        .unwrap_or_else(|_| unreachable!("normalized vitality recovery always fits u32"))
}

pub(super) fn accumulate_diet_supported_vitality_recovery(
    physiology: PhysiologyDefinition,
    nutrition: NutritionReserves,
    remainder: u32,
) -> (u32, u32) {
    debug_assert!(remainder < NUTRITION_PARTS_PER_MILLION);
    let scale = u64::from(NUTRITION_PARTS_PER_MILLION);
    let numerator = diet_recovery_numerator(physiology, nutrition) + u64::from(remainder);
    let recovery = u32::try_from(numerator / scale)
        .unwrap_or_else(|_| unreachable!("normalized vitality recovery always fits u32"));
    let next_remainder = u32::try_from(numerator % scale)
        .unwrap_or_else(|_| unreachable!("normalized vitality recovery remainder always fits u32"));
    (recovery, next_remainder)
}
