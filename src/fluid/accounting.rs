//! Recomputes aggregate fluid-volume ownership from persistent stores and consumed-fluid sinks.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::core::quantity::AggregateVolume;
use crate::core::state::AppState;

use super::definitions::FluidDefinitionId;

/// World-scale finite fluid volume grouped by authored fluid identity, including fluid transferred
/// into the terminal survival-consumption conservation boundary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FluidVolumeAccounting {
    by_fluid: BTreeMap<FluidDefinitionId, AggregateVolume>,
    total: AggregateVolume,
    rainwater_ingress: AggregateVolume,
    snowwater_ingress: AggregateVolume,
    snowwater_melted: AggregateVolume,
}

impl FluidVolumeAccounting {
    #[must_use]
    pub fn get_volume(&self, fluid: FluidDefinitionId) -> AggregateVolume {
        self.by_fluid
            .get(&fluid)
            .copied()
            .unwrap_or(AggregateVolume::ZERO)
    }

    /// Cumulative external input; not a second volume owner.
    #[must_use]
    pub const fn rainwater_ingress(&self) -> AggregateVolume {
        self.rainwater_ingress
    }

    /// Cumulative snowfall admitted as water equivalent, already in total.
    #[must_use]
    pub const fn snowwater_ingress(&self) -> AggregateVolume {
        self.snowwater_ingress
    }

    /// Cumulative melt, whose latent heat came from the external atmosphere.
    #[must_use]
    pub const fn snowwater_melted(&self) -> AggregateVolume {
        self.snowwater_melted
    }

    #[must_use]
    pub const fn total(&self) -> AggregateVolume {
        self.total
    }
}

/// Overflow while projecting world-scale fluid volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidVolumeAccountingError {
    FluidVolumeOverflow { fluid: FluidDefinitionId },
    TotalVolumeOverflow,
}

impl Display for FluidVolumeAccountingError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::FluidVolumeOverflow { fluid } => write!(
                formatter,
                "stored fluid {} exceeds aggregate volume range",
                fluid.value()
            ),
            Self::TotalVolumeOverflow => {
                formatter.write_str("total stored fluid exceeds aggregate volume range")
            }
        }
    }
}

impl Error for FluidVolumeAccountingError {}

/// Recomputes finite world fluid volume without trusting any cached aggregate.
pub fn calculate_fluid_volume_accounting(
    state: &AppState,
) -> Result<FluidVolumeAccounting, FluidVolumeAccountingError> {
    let mut by_fluid = BTreeMap::<FluidDefinitionId, AggregateVolume>::new();
    let mut total = AggregateVolume::ZERO;
    let stored = state.fluid().stores().filter_map(|store| {
        store.contents().map(|contents| {
            (
                contents.fluid(),
                AggregateVolume::from_volume(contents.volume()),
            )
        })
    });
    let consumed = state.survival().consumed_fluids();
    let catchments = state.fluid().spring_soil().flat_map(|(_, moisture)| {
        [
            moisture.soaked,
            moisture.snowpack,
            moisture.deep_soil.map_or(
                crate::core::quantity::Volume::ZERO,
                super::FluidContents::volume,
            ),
            moisture.root_zone.map_or(
                crate::core::quantity::Volume::ZERO,
                super::FluidContents::volume,
            ),
        ]
        .into_iter()
        .map(|volume| {
            (
                crate::content::FLUID_WATER,
                AggregateVolume::from_volume(volume),
            )
        })
    });
    for (fluid, volume) in stored
        .chain(consumed)
        .chain(state.kobold_state().consumed_fluids())
        .chain(catchments)
    {
        let current = by_fluid
            .get(&fluid)
            .copied()
            .unwrap_or(AggregateVolume::ZERO);
        let next = current
            .checked_add(volume)
            .ok_or(FluidVolumeAccountingError::FluidVolumeOverflow { fluid })?;
        by_fluid.insert(fluid, next);
        total = total
            .checked_add(volume)
            .ok_or(FluidVolumeAccountingError::TotalVolumeOverflow)?;
    }
    let (snowwater_ingress, snowwater_melted) = state.fluid().spring_soil().try_fold(
        (AggregateVolume::ZERO, AggregateVolume::ZERO),
        |(received, melted), (_, soil)| {
            let delta = soil
                .snow_received_ul
                .checked_sub(u128::from(soil.snowpack.microliters()))
                .ok_or(FluidVolumeAccountingError::TotalVolumeOverflow)?;
            Ok::<_, FluidVolumeAccountingError>((
                received
                    .checked_add(AggregateVolume::from_microliters(soil.snow_received_ul))
                    .ok_or(FluidVolumeAccountingError::TotalVolumeOverflow)?,
                melted
                    .checked_add(AggregateVolume::from_microliters(delta))
                    .ok_or(FluidVolumeAccountingError::TotalVolumeOverflow)?,
            ))
        },
    )?;
    Ok(FluidVolumeAccounting {
        snowwater_ingress,
        snowwater_melted,
        by_fluid,
        total,
        rainwater_ingress: AggregateVolume::from_microliters(state.fluid().rainwater_received_ul()),
    })
}
