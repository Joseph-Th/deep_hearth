//! Conserved seasonal regrowth of rooted shrubs, tuber patches and fungal colonies.
//!
//! Harvesting exhausts the current fruit; after a growing interval, an
//! established root or mycelium converts some of its *existing* finite
//! underground biomass into another fresh, locally gatherable crop. This is
//! transfer, not a photosynthetic source or loot respawn.

use crate::content::{
    MATERIAL_BERRIES, MATERIAL_EDIBLE_FUNGI, MATERIAL_WILD_NUTS, MATERIAL_WILD_TUBERS,
};
use crate::core::arithmetic::checked_mul_div_with_remainder;
use crate::core::quantity::{Mass, Volume};
use crate::core::state::AppState;
use crate::core::time::{CalendarDefinition, Season, SimulationTick};
use crate::fluid::RootWaterAllocation;
use crate::registry::Registries;
use crate::surface::{SurfaceResourceLifecycle, SurfaceResourceRecord};

use super::generation::{HabitatKind, habitat_at};
use super::sky::{
    MAX_SKYLIGHT_LEVEL, daylight_exposure_after_canopy, has_open_sky, living_canopy_shade_at,
};
use super::weather::weather_at;

pub(super) mod moisture;
#[cfg(test)]
use moisture::BASIN_ROOT_REACH_VOXELS;
use moisture::{RootMoisture, RootMoistureSurvey};

/// One check per regional front, not one vegetation scan per physics step.
const FIELD_CHECK_TICKS: u64 = super::WEATHER_FRONT_TICKS;
/// A ripe wild crop remains available for two days, including before a player
/// discovers its terrain. Unpicked matter then returns to the finite roots.
pub(super) const FRUIT_SENESCENCE_TICKS: u64 = 48_000;
const _: () = assert!(
    FRUIT_SENESCENCE_TICKS.is_multiple_of(FIELD_CHECK_TICKS),
    "first crop senescence must fall on an authoritative vegetation front"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NaturalForageCycleError {
    RevisionExhausted,
}

/// Optional vegetation changes yield to a scheduled player's surface mutation.
/// Capture this before due work settles, because the completion releases its
/// reservation and must not be undone by incidental senescence on that tick.
pub(crate) fn forage_cycle_deferred_for_surface_reservation(state: &AppState) -> bool {
    state
        .checked_future_surface_revision_demand()
        .is_some_and(|future| future != 0)
        && !state.can_spend_surface_revisions(1)
}

/// Potential crop increase from reachable water. The cycle separately funds
/// the extra yield through a finite fluid withdrawal; this projection is pure.
fn moisture_adjusted_crop(open_crop: u64, moisture: RootMoisture) -> u64 {
    match moisture {
        RootMoisture::NoBasin => open_crop,
        RootMoisture::Basin { fraction_ppm } => {
            // Empty natural water custody provides no additional moisture,
            // just like having no basin. Retained water can increase the
            // otherwise available fruit by up to 25% when the water is funded.
            let multiplier_ppm = 1_000_000 + u64::from(fraction_ppm) / 4;
            u64::try_from(u128::from(open_crop) * u128::from(multiplier_ppm) / 1_000_000)
                .expect("a quarter-crop with at most 25% moisture gain fits u64")
        }
    }
}

/// Ripening transfers existing biomass only when light supports a whole-milligram
/// crop. Dense overlapping crowns and fractional yields retain the root reserve.
fn ripened_crop(
    calendar: CalendarDefinition,
    root_reserve: Mass,
    original_fruit: Mass,
    moisture: RootMoisture,
    shade: u8,
) -> Mass {
    let daylight = daylight_exposure_after_canopy(calendar, shade);
    if daylight == 0 || root_reserve.is_zero() {
        return Mass::ZERO;
    }
    let open_batch = (original_fruit.milligrams() / 4).max(1);
    let watered_batch = moisture_adjusted_crop(open_batch, moisture);
    let (lit_batch, _) = checked_mul_div_with_remainder(
        u128::from(watered_batch),
        daylight,
        daylight_exposure_after_canopy(calendar, 0),
        0,
    )
    .expect("a bounded crop scaled by available daylight fits u128");
    let lit_batch =
        u64::try_from(lit_batch).expect("daylight cannot increase a moisture-adjusted crop");
    Mass::from_milligrams(root_reserve.milligrams().min(lit_batch))
}

/// Mycelium fruits in cool, moist seasons using only its stored organic
/// reserve. Canopy shade increases the yield, unlike leaf photosynthesis.
/// Neither shade nor nearby standing water contributes any new mass.
fn ripened_fungal_crop(
    root_reserve: Mass,
    original_fruit: Mass,
    moisture: RootMoisture,
    shade: u8,
) -> Mass {
    let wet_crop = moisture_adjusted_crop((original_fruit.milligrams() / 4).max(1), moisture);
    let shade_multiplier_ppm = match shade {
        0 => 600_000_u128,
        1..=3 => 1_000_000,
        _ => 1_250_000,
    };
    let fruit = u64::try_from(u128::from(wet_crop) * shade_multiplier_ppm / 1_000_000)
        .expect("bounded fungal yield fits u64");
    Mass::from_milligrams(root_reserve.milligrams().min(fruit))
}

/// A stripped plant needs real elapsed growth time; drought-tolerant scrub
/// has a longer cycle than the sheltered, moist grove.
fn recovery_ticks(habitat: HabitatKind) -> u64 {
    match habitat {
        HabitatKind::DampGrove => 800,
        HabitatKind::MixedWoodland => 1_200,
        HabitatKind::DryScrub => 2_400,
    }
}

/// Current blockers to the same biological ripening decision used by the field cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForageGrowthBlocker {
    NotDormant,
    NoRootReserve,
    InsufficientYield,
    NoGeneratedTerrain,
    Season,
    Recovery { remaining_ticks: u64 },
    Temperature { millikelvin: u32 },
    SoilOrObstruction,
    Light,
}

/// Resolve the real ecological gates before surveying nearby finite water.
/// Mushrooms may fruit below a canopy or roof, but still require rooted
/// substrate, cool temperatures, an appropriate season and an intact site.
fn ripening_site(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
    seed: super::WorldGenerationSeed,
    season: Season,
    at: SimulationTick,
) -> Result<u8, ForageGrowthBlocker> {
    // Wild nuts retain their seeded spring availability and summer recovery,
    // but also ripen from their finite roots during autumn. The old shared
    // spring/summer gate wrongly removed the main storable food in autumn.
    let season_allows = match source.commodity().material() {
        MATERIAL_EDIBLE_FUNGI => matches!(season, Season::Spring | Season::Autumn),
        MATERIAL_WILD_NUTS | MATERIAL_WILD_TUBERS => {
            matches!(season, Season::Spring | Season::Summer | Season::Autumn)
        }
        MATERIAL_BERRIES => matches!(season, Season::Spring | Season::Summer),
        _ if source.is_planted_annual() => {
            matches!(season, Season::Spring | Season::Summer | Season::Autumn)
        }
        _ => false,
    };
    if source.lifecycle() != SurfaceResourceLifecycle::Depleted {
        return Err(ForageGrowthBlocker::NotDormant);
    }
    if source.perennial_root_mass().is_zero() {
        return Err(ForageGrowthBlocker::NoRootReserve);
    }
    if !season_allows {
        return Err(ForageGrowthBlocker::Season);
    }
    if !state.world().has_generated_terrain_at(source.position()) {
        return Err(ForageGrowthBlocker::NoGeneratedTerrain);
    }
    let recovery = rooted_crop_recovery_at(seed, source.position(), source.commodity());
    let since = source
        .depleted_at()
        .ok_or(ForageGrowthBlocker::NotDormant)?
        .max(
            source
                .last_shrub_transplant_at()
                .unwrap_or(SimulationTick::ZERO),
        );
    let elapsed = at.value().saturating_sub(since.value());
    if elapsed < recovery {
        return Err(ForageGrowthBlocker::Recovery {
            remaining_ticks: recovery - elapsed,
        });
    }
    ripening_environment(registries, state, source, seed, at)
}

/// Environmental gates shared by actual ripening and conditional recovery forecasts.
fn ripening_environment(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
    seed: super::WorldGenerationSeed,
    at: SimulationTick,
) -> Result<u8, ForageGrowthBlocker> {
    let fungal = source.commodity().material() == MATERIAL_EDIBLE_FUNGI;
    let temperature = weather_at(registries, seed.value(), source.position(), at)
        .ambient_temperature()
        .millikelvin();
    if !(if fungal {
        (280_150..=299_150).contains(&temperature)
    } else {
        (283_150..=303_150).contains(&temperature)
    }) {
        return Err(ForageGrowthBlocker::Temperature {
            millikelvin: temperature,
        });
    }
    if !state.world().has_rootable_soil_floor(source.position())
        || state.structures().blocks_full_cell(source.position())
        || state.has_enclosed_stockpile_at(source.position())
    {
        return Err(ForageGrowthBlocker::SoilOrObstruction);
    }
    if !has_open_sky(registries, state, source.position()) {
        return fungal
            .then_some(MAX_SKYLIGHT_LEVEL)
            .ok_or(ForageGrowthBlocker::Light);
    }
    let shade = living_canopy_shade_at(registries, state, source.position(), at);
    (fungal || daylight_exposure_after_canopy(registries.core().calendar(), shade) > 0)
        .then_some(shade)
        .ok_or(ForageGrowthBlocker::Light)
}

fn ripening_site_shade(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
    seed: super::WorldGenerationSeed,
    season: Season,
    at: SimulationTick,
) -> Option<u8> {
    ripening_site(registries, state, source, seed, season, at).ok()
}

/// Current conditions only; weather, crop availability and finite uptake may change before a front.
pub(crate) fn rooted_crop_recovery_at(
    seed: super::WorldGenerationSeed,
    position: crate::spatial::VoxelCoord,
    commodity: crate::material::CommodityKey,
) -> u64 {
    let habitat = habitat_at(seed, position.x(), position.z());
    if crate::surface::is_annual_seed(commodity) {
        return crate::surface::ANNUAL_RECOVERY_TICKS;
    }
    if commodity.material() == MATERIAL_WILD_TUBERS {
        // Rebuilding underground storage organs is slower than fruit ripening.
        return crate::content::DEFAULT_TICKS_PER_DAY;
    }
    if commodity.material() == MATERIAL_EDIBLE_FUNGI {
        match habitat {
            HabitatKind::DampGrove => 800,
            HabitatKind::MixedWoodland => 1_400,
            HabitatKind::DryScrub => 2_400,
        }
    } else {
        recovery_ticks(habitat)
    }
}

/// Isolated yield under present conditions, without reserving water or biomass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForageCropForecast {
    pub dry_crop: Mass,
    pub total_crop: Mass,
    pub water_uptake: Volume,
}

/// Relative site conditions, not a measurement of hidden root reserves.
/// Moisture is soil-path-attenuated natural basin saturation, not soil water content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForageSiteConditions {
    pub soil_ppm: u32,
    pub seepage_ppm: Option<u32>,
}

pub(crate) fn assess_forage_sites(
    registries: &Registries,
    state: &AppState,
    positions: impl IntoIterator<Item = crate::spatial::VoxelCoord>,
) -> std::collections::BTreeMap<crate::spatial::VoxelCoord, ForageSiteConditions> {
    let mut positions = positions.into_iter().peekable();
    if positions.peek().is_none() {
        return std::collections::BTreeMap::new();
    }
    let survey = RootMoistureSurvey::observe(state);
    positions
        .filter_map(|position| {
            if !state.world().has_rootable_soil_floor(position) {
                return None;
            }
            let (remaining, full) = root_floor_mass(registries, state, position)?;
            let soil_ppm = u32::try_from(
                (u128::from(remaining.min(full).milligrams()) * 1_000_000)
                    .checked_div(u128::from(full.milligrams()))?,
            )
            .ok()?;
            let seepage_ppm = match survey
                .best_at(registries.world(), state.world(), position)
                .0
            {
                RootMoisture::NoBasin => None,
                RootMoisture::Basin { fraction_ppm } => Some(fraction_ppm),
            };
            Some((
                position,
                ForageSiteConditions {
                    soil_ppm,
                    seepage_ppm,
                },
            ))
        })
        .collect()
}

pub(crate) fn assess_forage_growth(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
) -> Result<ForageCropForecast, ForageGrowthBlocker> {
    let profile = state
        .world()
        .generation_profile()
        .ok_or(ForageGrowthBlocker::NoGeneratedTerrain)?;
    let shade = ripening_site(
        registries,
        state,
        source,
        profile.seed(),
        registries.core().calendar().season_at(state.tick()),
        state.tick(),
    )?;
    project_crop(registries, state, source, shade)
}

/// Estimate a recovering crop as if its remaining recovery elapsed with the
/// present environmental conditions unchanged. Other gates remain in force.
pub(crate) fn assess_recovering_forage_yield(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
) -> Option<ForageCropForecast> {
    let profile = state.world().generation_profile()?;
    let seed = profile.seed();
    let at = state.tick();
    let season = registries.core().calendar().season_at(at);
    if !matches!(
        ripening_site(registries, state, source, seed, season, at),
        Err(ForageGrowthBlocker::Recovery { .. })
    ) {
        return None;
    }
    let shade = ripening_environment(registries, state, source, seed, at).ok()?;
    project_crop(registries, state, source, shade).ok()
}

fn project_crop(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
    shade: u8,
) -> Result<ForageCropForecast, ForageGrowthBlocker> {
    // A viable climate and root reserve are necessary, not sufficient.
    // Reuse the actual crop calculation with disposable water allocation;
    // no water or biomass is reserved by this isolated local projection.
    let crop = water_backed_crop(
        registries,
        state,
        source,
        shade,
        &mut None,
        &mut RootWaterAllocation::default(),
    )
    .filter(|crop| !crop.total_crop.is_zero())
    .ok_or(ForageGrowthBlocker::InsufficientYield)?;
    Ok(crop)
}

/// Soil support is a continuous physical resource, not just a block label.
/// A nearly excavated soil cell may retain living roots but cannot support
/// the same fruit production as an intact cell.
fn soil_scaled_crop(crop: Mass, remaining_soil: Mass, full_soil: Mass) -> Mass {
    if full_soil.is_zero() {
        return Mass::ZERO;
    }
    let scaled = u128::from(crop.milligrams())
        * u128::from(remaining_soil.min(full_soil).milligrams())
        / u128::from(full_soil.milligrams());
    Mass::from_milligrams(u64::try_from(scaled).expect("soil scaling cannot increase yield"))
}

fn root_floor_mass(
    registries: &Registries,
    state: &AppState,
    position: crate::spatial::VoxelCoord,
) -> Option<(Mass, Mass)> {
    let floor =
        crate::spatial::VoxelCoord::new(position.x(), position.y().checked_sub(1)?, position.z());
    let remaining = state
        .world()
        .represented_mass_at(registries.world(), floor)?;
    let full = registries
        .world()
        .represented_mass_for_state(crate::content::BLOCK_STATE_SOIL)?;
    Some((remaining, full))
}

/// The dry crop still transfers finite root biomass. Each additional mg of
/// edible crop requires one microliter of real local water to be withdrawn
/// into temporary root-zone custody. This is an authored uptake coefficient,
/// not a model of biochemical assimilation or the liquid content of fruit.
fn water_backed_crop(
    registries: &Registries,
    state: &AppState,
    source: &SurfaceResourceRecord,
    shade: u8,
    survey: &mut Option<RootMoistureSurvey>,
    allocation: &mut RootWaterAllocation,
) -> Option<ForageCropForecast> {
    let plant = source.perennial?;
    let (remaining_soil, full_soil) = root_floor_mass(registries, state, source.position())?;
    let annual_fertility = if source.is_planted_annual() {
        Some(crate::surface::annual_crop_fertility(state, source)?)
    } else {
        None
    };
    let crop = |moisture| {
        let nominal = if let Some(fertility) = annual_fertility {
            let calendar = registries.core().calendar();
            let base =
                crate::surface::fertility_scaled_crop(crate::surface::ANNUAL_DRY_CROP, fertility);
            let open = moisture_adjusted_crop(base.milligrams(), moisture);
            let (lit, _) = checked_mul_div_with_remainder(
                u128::from(open),
                daylight_exposure_after_canopy(calendar, shade),
                daylight_exposure_after_canopy(calendar, 0),
                0,
            )
            .expect("bounded annual crop");
            Mass::from_milligrams(u64::try_from(lit).expect("bounded annual crop"))
        } else if source.commodity().material() == MATERIAL_EDIBLE_FUNGI {
            ripened_fungal_crop(plant.root_reserve, plant.original_fruit, moisture, shade)
        } else {
            ripened_crop(
                registries.core().calendar(),
                plant.root_reserve,
                plant.original_fruit,
                moisture,
                shade,
            )
        };
        soil_scaled_crop(nominal, remaining_soil, full_soil)
    };
    let dry = crop(RootMoisture::NoBasin);
    // A marginal site cannot replace its seed investment: keep the plot dormant
    // without drawing optional irrigation water for a crop that cannot mature.
    if source.is_planted_annual() && dry <= crate::surface::ANNUAL_SEED_MASS {
        return None;
    }
    let survey = survey.get_or_insert_with(|| RootMoistureSurvey::observe(state));
    let (moisture, basin) = survey.best_at(registries.world(), state.world(), source.position());
    let wanted = crop(moisture).checked_sub(dry)?;
    let taken = basin
        .and_then(|basin| {
            let (taken, fraction_ppm) =
                allocation.draw(state, basin, Volume::from_microliters(wanted.milligrams()))?;
            survey.record_draw(basin, fraction_ppm);
            Some(taken)
        })
        .unwrap_or(Volume::ZERO);
    Some(ForageCropForecast {
        dry_crop: dry,
        total_crop: dry.checked_add(Mass::from_milligrams(taken.microliters()))?,
        water_uptake: taken,
    })
}

pub(crate) fn apply_natural_forage_cycle(
    registries: &Registries,
    state: &mut AppState,
    at: SimulationTick,
) -> Result<(), NaturalForageCycleError> {
    if !at.value().is_multiple_of(FIELD_CHECK_TICKS) {
        return Ok(());
    }
    // Growth and senescence are incidental. A scheduled harvest owns its future
    // surface revision even when it completes after this weather front. Defer
    // vegetation changes rather than consuming that promised mutation space.
    // With no outstanding reservation, a genuinely exhausted revision still
    // reports an error instead of silently suppressing an otherwise due cycle.
    if forage_cycle_deferred_for_surface_reservation(state) {
        return Ok(());
    }
    let season = registries.core().calendar().season_at(at);
    let Some(profile) = state.world().generation_profile() else {
        return Ok(());
    };
    // Only survey springs if a depleted rooted crop actually reaches a viable
    // ripening decision. Senescence, winter, and barren districts need no
    // moisture scan or allocation at this weather front.
    let mut moisture = None;
    let mut allocation = RootWaterAllocation::default();
    let changes = state
        .surface()
        .perennial_resources()
        .filter_map(|source| {
            let mut plant = source.perennial?;
            if source.lifecycle() == SurfaceResourceLifecycle::Available {
                // Dry annual seeds remain on the stalk, with ordinary food age,
                // until harvested. They never create a second crop in place.
                if source.is_planted_annual() {
                    return None;
                }
                let being_gathered = state
                    .player_work()
                    .active()
                    .and_then(|work| work.surface_gathering())
                    .is_some_and(|work| work.resource() == source.id());
                if being_gathered
                    || at.value().saturating_sub(plant.ripened_at.value()) < FRUIT_SENESCENCE_TICKS
                {
                    return None;
                }
                plant.root_reserve = plant.root_reserve.checked_add(source.remaining_mass())?;
                return Some((
                    source.id(),
                    plant,
                    Mass::ZERO,
                    SurfaceResourceLifecycle::Depleted,
                    Some(at),
                ));
            }
            // Root reserve, region, soil, weather, roof and real canopy constraints are
            // checked before any regional spring-moisture survey is allocated.
            let shade = ripening_site_shade(registries, state, source, profile.seed(), season, at)?;
            let batch = water_backed_crop(
                registries,
                state,
                source,
                shade,
                &mut moisture,
                &mut allocation,
            )?
            .total_crop;
            if batch.is_zero() {
                return None;
            }
            if source.is_planted_annual() {
                plant.assimilated = batch.checked_sub(plant.root_reserve)?;
                plant.root_reserve = Mass::ZERO;
            } else {
                plant.root_reserve = plant.root_reserve.checked_sub(batch)?;
            }
            plant.ripened_at = at;
            Some((
                source.id(),
                plant,
                batch,
                SurfaceResourceLifecycle::Available,
                None,
            ))
        })
        .collect::<Vec<_>>();
    if !changes.is_empty() {
        let next_revision = state
            .surface()
            .revision()
            .checked_add(1)
            .ok_or(NaturalForageCycleError::RevisionExhausted)?;
        // Both owners are prechecked before either changes. Water withdrawals
        // fund only admitted crop changes, under one fluid and surface revision.
        allocation.apply(state);
        state
            .surface_state_mut()
            .apply_perennial_cycle(changes, next_revision);
    }
    Ok(())
}

#[cfg(test)]
#[path = "forage_cycle_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "forage_moisture_tests.rs"]
mod moisture_tests;

#[cfg(test)]
#[path = "forage_daylight_tests.rs"]
mod daylight_tests;

#[cfg(test)]
#[path = "fungal_cycle_tests.rs"]
mod fungal_tests;
