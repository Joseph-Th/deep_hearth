//! Regional wind encoded in the existing equal-key foliage vertex lane.
//! The integer portion selects the weather front; the fractional portion is
//! compliance from rooted (zero) to flexible (one). No physical wind speed is invented.

use crate::core::time::SimulationTick;
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::world::{ChunkCoord, WindCondition, WindDirection, WorldState, weather_at};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wind(u8);

impl Wind {
    pub fn for_chunk(
        reg: &Registries,
        world: &WorldState,
        chunk: ChunkCoord,
        at: SimulationTick,
    ) -> Self {
        let (Some(profile), Some(x), Some(z)) = (
            world.generation_profile(),
            chunk.world_min_x(),
            chunk.world_min_z(),
        ) else {
            return Self::default();
        };
        let weather = weather_at(reg, profile.seed().value(), VoxelCoord::new(x, 0, z), at);
        Self::from_conditions(weather.wind(), weather.wind_direction())
    }

    fn from_conditions(condition: WindCondition, direction: Option<WindDirection>) -> Self {
        let direction = match direction {
            Some(WindDirection::East) => 0,
            Some(WindDirection::West) => 1,
            Some(WindDirection::North) => 2,
            Some(WindDirection::South) => 3,
            None => return Self::default(),
        };
        match condition {
            WindCondition::Calm => Self::default(),
            WindCondition::Breeze => Self(1 + direction),
            WindCondition::Gusting => Self(5 + direction),
        }
    }

    pub fn marker(self, compliance: f32) -> f32 {
        -(f32::from(self.0 + 1) + compliance.clamp(0.0, 1.0) * 0.5)
    }
}

#[cfg(test)]
#[path = "wind_tests.rs"]
mod tests;
