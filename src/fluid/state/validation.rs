//! Validates persisted fluid stores, contents, support indexes, authored references, and cursors.

use std::collections::BTreeSet;

use crate::content::FLUID_WATER;
use crate::core::quantity::Temperature;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::material::MaterialRegistry;
use crate::spatial::VoxelCoord;
use crate::structural::{SupportIndexValidationFault, validate_support_index};
use crate::world::{ChunkCoord, seeded_spring_matches};

use super::super::definitions::FluidRegistry;
use super::{FluidState, FluidStoreId, FluidStoreRecord};

mod error;

pub use error::FluidValidationError;

pub(crate) fn validate_loaded_fluid(
    registry: &FluidRegistry,
    materials: &MaterialRegistry,
    state: &FluidState,
    current: SimulationTick,
) -> Result<(), FluidValidationError> {
    if !state.has_valid_id_cursor() {
        return Err(FluidValidationError::InvalidIdCursor);
    }
    for (key, record) in &state.records {
        validate_fluid_store(registry, materials, state, *key, record, current)?;
    }
    for (id, at) in &state.rain_collectors {
        if *at > current
            || !state
                .records
                .get(id)
                .is_some_and(|jar| jar.is_water_jar() && jar.created_at() <= *at)
        {
            return Err(FluidValidationError::InvalidRainCollector { store: *id });
        }
    }
    let bound = u128::from(current.value())
        .saturating_mul(u128::from(state.next_store_id().saturating_sub(1)))
        .saturating_mul(u128::from(
            super::super::rain_collection::MAX_JAR_RAIN_PER_TICK_UL,
        ));
    if state.rainwater_received_ul() > bound {
        return Err(FluidValidationError::InvalidRainwaterReceipt);
    }
    for (id, soil) in &state.spring_soil {
        let Some(store) = state.records.get(id) else {
            return Err(FluidValidationError::InvalidNaturalSpring { store: *id });
        };
        let max_snow = u128::from(
            current.value().saturating_sub(store.created_at.value())
                / crate::world::WEATHER_FRONT_TICKS,
        ) * u128::from(super::super::spring_cycle::SNOW_PER_FRONT.microliters());
        if soil.snowpack > store.capacity
            || u128::from(soil.snowpack.microliters()) > soil.snow_received_ul
            || soil.snow_received_ul > max_snow
            || soil.soaked > store.capacity
            || store.supported_by.is_some()
            || store.created_at > current
            || soil.soaked.is_zero() != soil.soaked_temperature.is_none()
            || [soil.root_zone, soil.deep_soil]
                .into_iter()
                .flatten()
                .any(|water| {
                    water.fluid() != FLUID_WATER
                        || water.volume().is_zero()
                        || water.volume() > store.capacity
                        || water.temperature() == Temperature::ZERO
                        || registry
                            .get_fluid(FLUID_WATER)
                            .and_then(|fluid| fluid.minimum_modeled_temperature(materials))
                            .is_some_and(|minimum| water.temperature() < minimum)
                })
            || soil.soaked_temperature.is_some_and(|temperature| {
                temperature == Temperature::ZERO
                    || registry
                        .get_fluid(FLUID_WATER)
                        .and_then(|fluid| fluid.minimum_modeled_temperature(materials))
                        .is_some_and(|minimum| temperature < minimum)
            })
        {
            return Err(FluidValidationError::InvalidNaturalSpring { store: *id });
        }
    }
    validate_fluid_support_index(state)
}

/// A spring persists at one seed-derived site with its original finite basin capacity,
/// even when its water is exhausted. A district cannot gain a second spring through a
/// forged record: generation chooses at most one candidate for each two-by-two district.
pub(crate) fn validate_loaded_natural_spring_locations(
    registry: &crate::world::WorldRegistry,
    state: &AppState,
) -> Result<(), FluidValidationError> {
    let mut districts = BTreeSet::new();
    for (id, soil) in state.fluid().spring_soil() {
        let chunk = ChunkCoord::containing(soil.position);
        let district = (chunk.x().div_euclid(2), chunk.z().div_euclid(2));
        let seeded = state.world().generation_profile().is_some_and(|profile| {
            state.fluid().get_store(id).is_some_and(|store| {
                seeded_spring_matches(profile, soil.position, store.capacity())
                    && store
                        .contents()
                        .is_none_or(|water| water.fluid() == FLUID_WATER)
            })
        });
        if state.logistics().fluid_store_position(id) != Some(soil.position)
            || !state.world().has_generated_terrain_at(soil.position)
            || state.structures().blocks_full_cell(soil.position)
            || !soil.position.y().checked_sub(1).is_some_and(|floor_y| {
                state
                    .world()
                    .block_at(VoxelCoord::new(
                        soil.position.x(),
                        floor_y,
                        soil.position.z(),
                    ))
                    .is_some_and(crate::world::BlockStateId::is_natural_ground)
            })
            || soil.soaked
                > super::super::soil_pores::spring_soil_capacity(registry, state, soil.position)
            || soil.deep_soil.is_some_and(|water| {
                water.volume()
                    > super::super::soil_pores::deep_soil_capacity(registry, state, soil.position)
            })
            || !seeded
            || !districts.insert(district)
        {
            return Err(FluidValidationError::InvalidNaturalSpring { store: id });
        }
    }
    Ok(())
}

fn validate_fluid_store(
    registry: &FluidRegistry,
    materials: &MaterialRegistry,
    state: &FluidState,
    key: FluidStoreId,
    record: &FluidStoreRecord,
    current: SimulationTick,
) -> Result<(), FluidValidationError> {
    validate_fluid_store_identity(key, record.id)?;
    if record.is_water_jar() {
        validate_water_jar_body(materials, state, record, current)?;
    }
    if record.capacity.is_zero() {
        return Err(FluidValidationError::ZeroCapacity { store: record.id });
    }
    validate_fluid_contents(registry, materials, record)?;
    validate_fluid_support_reference(state, record)?;
    if record.created_at > current {
        return Err(FluidValidationError::CreatedInFuture {
            store: record.id,
            created_at: record.created_at,
            current,
        });
    }
    Ok(())
}

fn validate_water_jar_body(
    materials: &MaterialRegistry,
    state: &FluidState,
    record: &FluidStoreRecord,
    current: SimulationTick,
) -> Result<(), FluidValidationError> {
    use crate::fluid::water_jar::jar_body_mass;
    let body = record.jar_body().expect("jar body");
    let Some(key) = body.first().map(|trace| trace.profile().commodity()) else {
        return Err(FluidValidationError::InvalidWaterJar { store: record.id() });
    };
    let Some(expected_mass) = jar_body_mass(key, record.capacity()) else {
        return Err(FluidValidationError::InvalidWaterJar { store: record.id() });
    };
    if state.is_natural_spring(record.id())
        || record.supported_by().is_some()
        || crate::inventory::checked_consumed_material_mass(body) != Some(expected_mass)
        || !valid_jar_traces(materials, record, key, current)
        || record.contents().is_some_and(|contents| {
            contents.fluid() != FLUID_WATER
                || contents.temperature() > crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE
        })
    {
        return Err(FluidValidationError::InvalidWaterJar { store: record.id() });
    }
    Ok(())
}

/// Preserve the initial body's creation bound; later bank additions may
/// have been crafted after the vessel was placed, like energy-store upgrades.
fn valid_jar_traces(
    materials: &MaterialRegistry,
    record: &FluidStoreRecord,
    key: crate::material::CommodityKey,
    current: SimulationTick,
) -> bool {
    let initial_capacity = if record.is_stone_water_bank() {
        crate::fluid::WATER_JAR_CAPACITY
    } else {
        record.capacity()
    };
    let mut initial = crate::fluid::water_jar::jar_body_mass(key, initial_capacity)
        .expect("validated vessel material");
    record
        .jar_body()
        .expect("validated body")
        .iter()
        .all(|trace| {
            let bound = if initial.is_zero() && record.is_stone_water_bank() {
                current
            } else {
                record.created_at()
            };
            initial = initial
                .checked_sub(trace.mass())
                .unwrap_or(crate::core::quantity::Mass::ZERO);
            trace.validate_hand_assembly_state(materials, bound).ok() == Some(key)
        })
}

/// Each material-backed jar has exactly one stationary or carried location.
pub(crate) fn validate_loaded_water_jar_custody(
    state: &AppState,
) -> Result<(), FluidValidationError> {
    if state.world().generation_profile().is_none()
        && (state.fluid().has_rain_collectors() || state.fluid().rainwater_received_ul() != 0)
    {
        return Err(FluidValidationError::InvalidRainwaterReceipt);
    }
    let carried = state.logistics().carried_water_jar();
    if let Some(store) = carried {
        if state.logistics().player().is_none()
            || !state.fluid().get_store(store).is_some_and(|record| {
                record.is_water_jar() && !record.is_stone_water_bank() && !record.is_rain_basin()
            })
        {
            return Err(FluidValidationError::InvalidWaterJar { store });
        }
    }
    for record in state.fluid().stores().filter(|store| store.is_water_jar()) {
        let id = record.id();
        let located = state.logistics().fluid_store_position(id).is_some();
        if located == (carried == Some(id)) {
            return Err(FluidValidationError::InvalidWaterJar { store: id });
        }
    }
    Ok(())
}

fn validate_fluid_store_identity(
    key: FluidStoreId,
    record: FluidStoreId,
) -> Result<(), FluidValidationError> {
    if key.value() == 0 || record.value() == 0 {
        return Err(FluidValidationError::ZeroStoreId);
    }
    if key != record {
        return Err(FluidValidationError::RecordKeyMismatch { key, record });
    }
    Ok(())
}

fn validate_fluid_contents(
    registry: &FluidRegistry,
    materials: &MaterialRegistry,
    record: &FluidStoreRecord,
) -> Result<(), FluidValidationError> {
    let Some(contents) = record.contents else {
        return Ok(());
    };
    if contents.volume.is_zero() {
        return Err(FluidValidationError::ZeroStoredVolume { store: record.id });
    }
    if contents.temperature == Temperature::ZERO {
        return Err(FluidValidationError::ZeroStoredTemperature { store: record.id });
    }
    if contents.volume > record.capacity {
        return Err(FluidValidationError::CapacityExceeded {
            store: record.id,
            stored: contents.volume,
            capacity: record.capacity,
        });
    }
    let definition =
        registry
            .get_fluid(contents.fluid)
            .ok_or(FluidValidationError::UnknownDefinition {
                store: record.id,
                definition: contents.fluid,
            })?;
    if let Some(melting_point) = definition.minimum_modeled_temperature(materials)
        && contents.temperature < melting_point
    {
        return Err(FluidValidationError::StoredBelowMeltingPoint {
            store: record.id,
            definition: contents.fluid,
            temperature: contents.temperature,
            melting_point,
        });
    }
    Ok(())
}

fn validate_fluid_support_reference(
    state: &FluidState,
    record: &FluidStoreRecord,
) -> Result<(), FluidValidationError> {
    if record
        .supported_by
        .is_some_and(|element| element.value() == 0)
    {
        return Err(FluidValidationError::ZeroSupportElementId { store: record.id });
    }
    if let Some(element) = record.supported_by
        && !state
            .stores_by_support
            .get(&element)
            .is_some_and(|stores| stores.contains(&record.id))
    {
        return Err(FluidValidationError::MissingSupportIndex {
            store: record.id,
            element,
        });
    }
    Ok(())
}

fn validate_fluid_support_index(state: &FluidState) -> Result<(), FluidValidationError> {
    validate_support_index(
        &state.stores_by_support,
        |store| store.value() == 0,
        |store| state.records.get(&store).map(|record| record.supported_by),
    )
    .map_err(|fault| match fault {
        SupportIndexValidationFault::ZeroSupportElementId => {
            FluidValidationError::ZeroIndexedSupportElementId
        }
        SupportIndexValidationFault::EmptySupportBucket { element } => {
            FluidValidationError::EmptySupportIndex { element }
        }
        SupportIndexValidationFault::InvalidItemId { element, .. } => {
            FluidValidationError::ZeroIndexedStoreId { element }
        }
        SupportIndexValidationFault::UnknownIndexedItem { item, element } => {
            FluidValidationError::UnknownIndexedStore {
                store: item,
                element,
            }
        }
        SupportIndexValidationFault::SupportMismatch {
            item,
            indexed,
            actual,
        } => FluidValidationError::SupportIndexMismatch {
            store: item,
            indexed,
            actual,
        },
    })
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;
