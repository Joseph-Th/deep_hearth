//! Physical pore capacity of both finite soil horizons beneath a natural spring.
//! The spring remains the fluid owner; no unrepresented subsurface water is minted.

use crate::content::BLOCK_STATE_SOIL;
use crate::core::quantity::{Mass, Volume};
use crate::core::state::AppState;
use crate::labor::PlayerWork;
use crate::spatial::VoxelCoord;
use crate::world::WorldRegistry;

use super::FluidStoreId;

/// Authored 40% pore volume in one full cubic metre of weathered soil.
/// Soil excavation removes its proportional pore capacity along with dry matter.
const FULL_SOIL_PORE_MICROLITERS: u128 = 400_000_000;

pub(crate) fn pore_capacity_for_mass(registry: &WorldRegistry, soil_mass: Mass) -> Volume {
    let Some(full) = registry.represented_mass_for_state(BLOCK_STATE_SOIL) else {
        return Volume::ZERO;
    };
    if full.is_zero() {
        return Volume::ZERO;
    }
    let pores = FULL_SOIL_PORE_MICROLITERS * u128::from(soil_mass.min(full).milligrams())
        / u128::from(full.milligrams());
    Volume::from_microliters(u64::try_from(pores).expect("a full soil cell fits volume"))
}

/// Include a pending excavation's promised removal. A later weather front
/// cannot fill pore space that the existing work already owns the right to remove.
pub(super) fn spring_soil_capacity(
    registry: &WorldRegistry,
    state: &AppState,
    basin: VoxelCoord,
) -> Volume {
    horizon_capacity(registry, state, basin, 1)
}

pub(super) fn deep_soil_capacity(
    registry: &WorldRegistry,
    state: &AppState,
    basin: VoxelCoord,
) -> Volume {
    horizon_capacity(registry, state, basin, 2)
}

fn horizon_capacity(
    registry: &WorldRegistry,
    state: &AppState,
    basin: VoxelCoord,
    depth: i64,
) -> Volume {
    let Some(y) = basin.y().checked_sub(depth) else {
        return Volume::ZERO;
    };
    let floor = VoxelCoord::new(basin.x(), y, basin.z());
    if state.world().block_at(floor) != Some(BLOCK_STATE_SOIL) {
        return Volume::ZERO;
    }
    let mass = state
        .world()
        .represented_mass_at(registry, floor)
        .unwrap_or(Mass::ZERO);
    let retained = match state.player_work().active() {
        Some(PlayerWork::BlockExcavation { work }) if work.target() == floor => work
            .source_mass_before()
            .checked_sub(work.excavated_mass())
            .unwrap_or(Mass::ZERO)
            .min(mass),
        _ => mass,
    };
    pore_capacity_for_mass(registry, retained)
}

/// Local lookup, never a scan of remote basins. The caller has already
/// computed the retained capacity from the same authoritative soil definition.
pub(crate) fn spring_pore_cut_blocker(
    state: &AppState,
    floor: VoxelCoord,
    retained_capacity: Option<Volume>,
) -> Option<FluidStoreId> {
    let capacity = retained_capacity?;
    (1..=2).find_map(|depth| {
        let above = VoxelCoord::new(floor.x(), floor.y().checked_add(depth)?, floor.z());
        state.logistics().fluid_stores_at(above).find(|id| {
            state.fluid().spring_soil.get(id).is_some_and(|soil| {
                let retained = if depth == 1 {
                    soil.soaked
                } else {
                    soil.deep_soil
                        .map_or(Volume::ZERO, super::FluidContents::volume)
                };
                soil.position == above && retained > capacity
            })
        })
    })
}
