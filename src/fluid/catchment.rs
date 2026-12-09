//! Exact liquid transfers between the four finite compartments of a natural spring.
//! Root-zone custody represents temporarily withdrawn liquid, not atmospheric vapor.

use crate::content::FLUID_WATER;
use crate::core::quantity::{Temperature, Volume};
use crate::core::state::AppState;
use crate::spatial::VoxelCoord;

use super::physics::exact_mixed_temperature;
use super::state::{FluidContents, FluidStoreId, SpringSoilExchange};

/// Choose the largest exchange whose resulting temperature is exactly representable.
/// For unequal temperatures the combined volume must divide the original
/// volume multiplied by the absolute temperature difference.
pub(super) fn largest_exact_mixing_exchange(
    existing: (Volume, Temperature),
    incoming_temperature: Temperature,
    maximum: Volume,
) -> Option<Volume> {
    let available = u128::from(maximum.microliters());
    if available == 0 {
        return None;
    }
    let original = u128::from(existing.0.microliters());
    let delta = u128::from(
        existing
            .1
            .millikelvin()
            .abs_diff(incoming_temperature.millikelvin()),
    );
    if original == 0 || delta == 0 {
        return Some(maximum);
    }
    let numerator = original * delta;
    let first_quotient = numerator.div_ceil(original + available);
    let last_quotient = numerator / (original + 1);
    if first_quotient > last_quotient {
        return None;
    }
    let amount = if last_quotient - first_quotient < available {
        (first_quotient..=last_quotient)
            .find(|&quotient| numerator.is_multiple_of(quotient))
            .map(|quotient| numerator / quotient - original)
    } else {
        (1..=available)
            .rev()
            .find(|&amount| numerator.is_multiple_of(original + amount))
    }?;
    Some(Volume::from_microliters(
        u64::try_from(amount).expect("exact exchange is bounded by preferred volume"),
    ))
}

fn volume(contents: Option<FluidContents>) -> Volume {
    contents.map_or(Volume::ZERO, FluidContents::volume)
}

/// No source changes if the destination cannot receive even a partial exact batch.
pub(super) fn exchange(
    source: &mut Option<FluidContents>,
    destination: &mut Option<FluidContents>,
    maximum: Volume,
    capacity: Volume,
) -> Volume {
    let Some(incoming) = *source else {
        return Volume::ZERO;
    };
    let existing_volume = volume(*destination);
    let Some(space) = capacity.checked_sub(existing_volume) else {
        return Volume::ZERO;
    };
    let existing_temperature = destination.map_or(incoming.temperature, FluidContents::temperature);
    let Some(amount) = largest_exact_mixing_exchange(
        (existing_volume, existing_temperature),
        incoming.temperature,
        incoming.volume.min(maximum).min(space),
    ) else {
        return Volume::ZERO;
    };
    let combined = existing_volume
        .checked_add(amount)
        .expect("bounded exchange fits capacity");
    let remaining = incoming
        .volume
        .checked_sub(amount)
        .expect("bounded withdrawal");
    let temperature = exact_mixed_temperature(
        (existing_volume, existing_temperature),
        (amount, incoming.temperature),
        combined,
    )
    .expect("selected exchange admits exact temperature");
    *destination = Some(FluidContents {
        fluid: FLUID_WATER,
        volume: combined,
        temperature,
    });
    *source = (!remaining.is_zero()).then_some(FluidContents {
        volume: remaining,
        ..incoming
    });
    amount
}

/// A short-lived plan projection. The fluid owner persists every compartment,
/// while the surface owner only receives the crop supported by a real withdrawal.
pub(super) struct CatchmentWater {
    store: FluidStoreId,
    capacity: Volume,
    pub(super) position: VoxelCoord,
    surface: Option<FluidContents>,
    soil: Option<FluidContents>,
    roots: Option<FluidContents>,
    deep: Option<FluidContents>,
    woodland_withdrawn_ul: u128,
    rain_received: Option<FluidContents>,
    snowpack: Volume,
    snow_received_ul: u128,
    snow_melted: Volume,
}

impl CatchmentWater {
    pub(super) fn observe(state: &AppState, store: FluidStoreId) -> Option<Self> {
        let soil = state.fluid().spring_soil.get(&store)?;
        let record = state.fluid().get_store(store)?;
        if state.logistics().fluid_store_position(store) != Some(soil.position)
            || record.supported_by().is_some()
            || record
                .contents()
                .is_some_and(|water| water.fluid() != FLUID_WATER)
        {
            return None;
        }
        Some(Self {
            store,
            capacity: record.capacity(),
            position: soil.position,
            surface: record.contents(),
            soil: soil.soaked_temperature.map(|temperature| FluidContents {
                fluid: FLUID_WATER,
                volume: soil.soaked,
                temperature,
            }),
            roots: soil.root_zone,
            deep: soil.deep_soil,
            woodland_withdrawn_ul: soil.woodland_withdrawn_ul,
            rain_received: None,
            snowpack: soil.snowpack,
            snow_received_ul: soil.snow_received_ul,
            snow_melted: Volume::ZERO,
        })
    }

    /// Admit a bounded external rainfall pulse to standing water, then retain
    /// any exactly mixable remainder in the physical shallow soil pores.
    pub(super) fn capture_rain(
        &mut self,
        maximum: Volume,
        temperature: Temperature,
        pore_capacity: Volume,
    ) -> Volume {
        let admitted = self.capture_liquid(maximum, temperature, pore_capacity);
        self.rain_received = (!admitted.is_zero()).then_some(FluidContents {
            fluid: FLUID_WATER,
            volume: admitted,
            temperature,
        });
        admitted
    }

    fn capture_liquid(
        &mut self,
        maximum: Volume,
        temperature: Temperature,
        pore_capacity: Volume,
    ) -> Volume {
        let mut incoming = Some(FluidContents {
            fluid: FLUID_WATER,
            volume: maximum,
            temperature,
        });
        let surface = exchange(&mut incoming, &mut self.surface, maximum, self.capacity);
        let soil = exchange(
            &mut incoming,
            &mut self.soil,
            maximum,
            self.capacity.min(pore_capacity),
        );
        surface.checked_add(soil).expect("bounded water pulse")
    }

    /// A separate bounded solid reserve, expressed in liquid-equivalent volume.
    pub(super) fn capture_snow(&mut self, maximum: Volume) -> Volume {
        let space = self
            .capacity
            .checked_sub(self.snowpack)
            .expect("validated snow capacity");
        let headroom = u64::try_from(u128::MAX - self.snow_received_ul).unwrap_or(u64::MAX);
        let amount = maximum.min(space).min(Volume::from_microliters(headroom));
        self.snowpack = self
            .snowpack
            .checked_add(amount)
            .expect("bounded snow accumulation");
        self.snow_received_ul += u128::from(amount.microliters());
        amount
    }

    /// Atmospheric heat supplies the latent heat of exactly the admitted melt.
    /// Unmixable water remains frozen, rather than being rounded or discarded.
    pub(super) fn melt_snow(&mut self, maximum: Volume, pore_capacity: Volume) -> Volume {
        let amount = self.capture_liquid(
            maximum.min(self.snowpack),
            crate::content::WATER_MELTING_POINT,
            pore_capacity,
        );
        self.snowpack = self
            .snowpack
            .checked_sub(amount)
            .expect("bounded snow melt");
        self.snow_melted = amount;
        amount
    }

    pub(super) fn is_empty(&self) -> bool {
        self.surface.is_none() && self.soil.is_none() && self.roots.is_none() && self.deep.is_none()
    }

    pub(super) fn available_fraction_ppm(&self) -> u32 {
        let available = u128::from(volume(self.surface).microliters())
            + u128::from(volume(self.soil).microliters());
        let capacity = u128::from(self.capacity.microliters());
        u32::try_from(available.min(capacity) * 1_000_000 / capacity)
            .expect("bounded natural water ratio fits ppm")
    }

    pub(super) fn infiltrate(&mut self, maximum: Volume, pore_capacity: Volume) -> Volume {
        exchange(
            &mut self.surface,
            &mut self.soil,
            maximum,
            self.capacity.min(pore_capacity),
        )
    }

    /// Drain only shallow water above a retained film into the deeper
    /// physical horizon. No water can cross an absent soil cell.
    pub(super) fn percolate(
        &mut self,
        maximum: Volume,
        retention: Volume,
        deep_capacity: Volume,
    ) -> Volume {
        let mobile = volume(self.soil)
            .checked_sub(retention)
            .unwrap_or(Volume::ZERO);
        exchange(
            &mut self.soil,
            &mut self.deep,
            maximum.min(mobile),
            self.capacity.min(deep_capacity),
        )
    }

    /// Capillary return must fit the actual shallow horizon before it can
    /// become standing water or fund rooted vegetation.
    pub(super) fn recharge(&mut self, maximum: Volume, shallow_capacity: Volume) -> Volume {
        exchange(
            &mut self.deep,
            &mut self.soil,
            maximum,
            self.capacity.min(shallow_capacity),
        )
    }

    /// Prefer discharge from the actual floor; a later cool front can also
    /// return temporarily withdrawn root-zone water to the same basin.
    pub(super) fn discharge(&mut self, maximum: Volume) -> Volume {
        let soil = exchange(&mut self.soil, &mut self.surface, maximum, self.capacity);
        let remaining = maximum.checked_sub(soil).expect("bounded exchange");
        let roots = exchange(&mut self.roots, &mut self.surface, remaining, self.capacity);
        soil.checked_add(roots).expect("bounded exchange")
    }

    /// Root uptake prefers existing soil water over drinkable standing water.
    /// Both draw from the same finite, competing catchment budget.
    pub(super) fn draw_for_roots(&mut self, maximum: Volume) -> Volume {
        let soil = exchange(&mut self.soil, &mut self.roots, maximum, self.capacity);
        let remaining = maximum.checked_sub(soil).expect("bounded exchange");
        let surface = exchange(&mut self.surface, &mut self.roots, remaining, self.capacity);
        soil.checked_add(surface).expect("bounded exchange")
    }

    pub(super) fn settle(self) -> SpringSoilExchange {
        SpringSoilExchange {
            store: self.store,
            surface: self.surface,
            soaked: volume(self.soil),
            soaked_temperature: self.soil.map(FluidContents::temperature),
            root_zone: self.roots,
            deep_soil: self.deep,
            woodland_withdrawn_ul: self.woodland_withdrawn_ul,
            rain_received: self.rain_received,
            snowpack: self.snowpack,
            snow_received_ul: self.snow_received_ul,
            snow_melted: self.snow_melted,
        }
    }
}

/// Survey only authoritative, placed natural springs. Temporarily withdrawn
/// root-zone water is deliberately excluded from immediately available water.
pub(crate) fn root_water_sources(state: &AppState) -> impl Iterator<Item = (VoxelCoord, u32)> + '_ {
    state.fluid().spring_soil().filter_map(|(id, _)| {
        let catchment = CatchmentWater::observe(state, id)?;
        Some((catchment.position, catchment.available_fraction_ppm()))
    })
}

/// Front-local allocation for competing crops. One surface planning pass may
/// draw repeatedly, but all withdrawals share one projected fluid revision.
#[derive(Default)]
pub(crate) struct RootWaterAllocation {
    changes: std::collections::BTreeMap<FluidStoreId, CatchmentWater>,
    expected_revision: Option<u64>,
}

impl RootWaterAllocation {
    pub(crate) fn draw(
        &mut self,
        state: &AppState,
        basin: VoxelCoord,
        requested: Volume,
    ) -> Option<(Volume, u32)> {
        self.draw_inner(state, basin, requested, false)
            .map(|(_, taken, ppm)| (taken, ppm))
    }

    /// Use the identical finite catchment exchange, additionally recording
    /// the actual withdrawal for cross-owner woodland provenance.
    pub(crate) fn draw_woodland(
        &mut self,
        state: &AppState,
        basin: VoxelCoord,
        requested: Volume,
    ) -> Option<(FluidStoreId, Volume, u32)> {
        self.draw_inner(state, basin, requested, true)
    }

    fn draw_inner(
        &mut self,
        state: &AppState,
        basin: VoxelCoord,
        requested: Volume,
        woodland: bool,
    ) -> Option<(FluidStoreId, Volume, u32)> {
        // A water-backed bonus is optional. No bonus can spend an exhausted
        // fluid revision or force a partially applied crop settlement.
        let revision = state.fluid().revision();
        revision.checked_add(1)?;
        assert!(
            self.expected_revision
                .is_none_or(|expected| expected == revision),
            "root water allocation must use one immutable fluid snapshot"
        );
        if requested.is_zero() {
            return None;
        }
        let id = state
            .logistics()
            .fluid_stores_at(basin)
            .find(|id| state.fluid().is_natural_spring(*id))?;
        if let Some(catchment) = self.changes.get_mut(&id) {
            let taken = Self::draw_catchment(catchment, requested, woodland);
            return Some((id, taken, catchment.available_fraction_ppm()));
        }
        let mut catchment = CatchmentWater::observe(state, id)?;
        let taken = Self::draw_catchment(&mut catchment, requested, woodland);
        let remaining_ppm = catchment.available_fraction_ppm();
        if !taken.is_zero() {
            self.expected_revision = Some(revision);
            self.changes.insert(id, catchment);
        }
        Some((id, taken, remaining_ppm))
    }

    fn draw_catchment(catchment: &mut CatchmentWater, requested: Volume, woodland: bool) -> Volume {
        let allowed = if woodland {
            let headroom = u128::MAX - catchment.woodland_withdrawn_ul;
            requested.min(Volume::from_microliters(
                u64::try_from(headroom).unwrap_or(u64::MAX),
            ))
        } else {
            requested
        };
        let taken = catchment.draw_for_roots(allowed);
        if woodland {
            catchment.woodland_withdrawn_ul += u128::from(taken.microliters());
        }
        taken
    }

    pub(crate) fn apply(self, state: &mut AppState) {
        if self.changes.is_empty() {
            return;
        }
        let expected = self
            .expected_revision
            .expect("nonempty allocation is revision-bound");
        assert_eq!(state.fluid().revision(), expected);
        let revision = expected
            .checked_add(1)
            .expect("prechecked root water revision");
        let changes = self
            .changes
            .into_values()
            .map(CatchmentWater::settle)
            .collect();
        state
            .fluid_state_mut()
            .apply_spring_soil_exchange(changes, revision);
    }
}
