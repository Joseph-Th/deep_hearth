//! Audit the exact donor, fungal uptake and humus output of natural decay.

use std::collections::{BTreeMap, BTreeSet};

use crate::content::{FORM_CHIP, MATERIAL_EDIBLE_FUNGI, MATERIAL_HUMUS};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::world::{DECOMPOSITION_TICKS, is_natural_wood, validate_decay_path_history};

use super::{SurfaceResourceId, SurfaceResourceKind, SurfaceResourceValidationError};

pub(super) fn validate_decomposition_history(
    registries: &Registries,
    app: &AppState,
) -> Result<(), SurfaceResourceValidationError> {
    let state = app.surface();
    let mut donor_remaining = BTreeMap::<SurfaceResourceId, Mass>::new();
    let mut assimilation_totals = BTreeMap::<SurfaceResourceId, Mass>::new();
    let mut previous_harvest = BTreeMap::<SurfaceResourceId, Mass>::new();
    let mut humus_ids = BTreeSet::new();
    let mut donors_this_front = BTreeSet::new();
    let mut previous = None;
    let mut previous_humus = None;
    let invalid =
        |resource| SurfaceResourceValidationError::InvalidDecompositionHistory { resource };
    for receipt in state.decomposition_receipts() {
        let order = (receipt.at, receipt.fungus);
        if previous.is_some_and(|last| last >= order)
            || receipt.at.value() == 0
            || !receipt.at.value().is_multiple_of(DECOMPOSITION_TICKS)
            || receipt.at > app.tick()
            || receipt.decomposed.is_zero()
        {
            return Err(invalid(receipt.fungus));
        }
        if previous.is_none_or(|(at, _)| at != receipt.at) {
            donors_this_front.clear();
        }
        previous = Some(order);
        let wood = state
            .get(receipt.wood)
            .ok_or_else(|| invalid(receipt.wood))?;
        let fungus = state
            .get(receipt.fungus)
            .ok_or_else(|| invalid(receipt.fungus))?;
        let humus = state
            .get(receipt.humus)
            .ok_or_else(|| invalid(receipt.humus))?;
        let plant = fungus.perennial.ok_or_else(|| invalid(receipt.fungus))?;
        if !is_natural_wood(wood)
            || !donors_this_front.insert(receipt.wood)
            || receipt.at.value().saturating_sub(wood.created_at().value()) < DECOMPOSITION_TICKS
            || wood.depleted_at().is_some_and(|at| at < receipt.at)
            || !app.world().has_generated_terrain_at(wood.position())
            || receipt.root_before.is_zero()
            || receipt.fruit_before > plant.original_fruit
            || receipt
                .root_before
                .checked_add(receipt.fruit_before)
                .and_then(|live| live.checked_add(receipt.free_capacity))
                != Some(fungus.initial_mass())
            || fungus.commodity().material() != MATERIAL_EDIBLE_FUNGI
            || fungus.created_at() > receipt.at
            || receipt.humus <= receipt.wood
            || receipt.humus <= receipt.fungus
            || previous_humus.is_some_and(|last| last >= receipt.humus)
            || !humus_ids.insert(receipt.humus)
            || humus.kind() != SurfaceResourceKind::Opportunity
            || humus.commodity() != CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP)
            || humus.composition().parts_per_million(MATERIAL_HUMUS) != 1_000_000
            || humus.initial_mass() != receipt.residue()
            || humus.position() != wood.position()
            || humus.temperature() != wood.temperature()
            || humus.created_at() != receipt.at
            || humus.perennial.is_some()
        {
            return Err(invalid(receipt.humus));
        }
        previous_humus = Some(receipt.humus);
        let donor = donor_remaining
            .entry(receipt.wood)
            .or_insert(wood.initial_mass());
        if receipt.wood_before > *donor {
            return Err(invalid(receipt.wood));
        }
        *donor = receipt
            .wood_before
            .checked_sub(receipt.decomposed)
            .ok_or_else(|| invalid(receipt.wood))?;
        if *donor < wood.remaining_mass() {
            return Err(invalid(receipt.wood));
        }
        let assimilated = assimilation_totals
            .entry(receipt.fungus)
            .or_insert(Mass::ZERO);
        // Live mass before this event derives the cumulative harvest at
        // this point in history. Harvest cannot move backwards or exceed
        // the final ledger; earlier assimilations cannot be counted twice.
        let harvested = assimilated
            .checked_add(receipt.free_capacity)
            .ok_or_else(|| invalid(receipt.fungus))?;
        let last_harvest = previous_harvest.entry(receipt.fungus).or_insert(Mass::ZERO);
        if harvested < *last_harvest || harvested > plant.harvested {
            return Err(invalid(receipt.fungus));
        }
        *last_harvest = harvested;
        *assimilated = assimilated
            .checked_add(receipt.assimilated())
            .ok_or_else(|| invalid(receipt.fungus))?;
    }
    for source in state.resources() {
        if source.kind() == SurfaceResourceKind::Opportunity
            && source.commodity().material() == MATERIAL_HUMUS
            && !humus_ids.contains(&source.id())
        {
            return Err(invalid(source.id()));
        }
        if let Some(plant) = source.perennial
            && plant.assimilated
                != assimilation_totals
                    .get(&source.id())
                    .copied()
                    .unwrap_or(Mass::ZERO)
        {
            return Err(invalid(source.id()));
        }
    }
    validate_decay_path_history(registries, app, state.decomposition_receipts()).map_err(invalid)
}
