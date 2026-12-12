//! Audit the exact donor, fungal uptake and humus output of natural decay.

use std::collections::BTreeMap;

use crate::content::{FORM_CHIP, MATERIAL_EDIBLE_FUNGI, MATERIAL_HUMUS};
use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::material::CommodityKey;
use crate::registry::Registries;
use crate::world::{
    DECOMPOSITION_TICKS, OrganicDecayReceipt, is_decay_substrate, validate_decay_path_history,
};

use super::{
    OrganicTransfer, OrganicTransferAudit, SurfaceResourceId, SurfaceResourceKind,
    SurfaceResourceRecord, SurfaceResourceValidationError,
};

fn invalid(resource: SurfaceResourceId) -> SurfaceResourceValidationError {
    SurfaceResourceValidationError::InvalidDecompositionHistory { resource }
}

fn valid_decay_materials(
    app: &AppState,
    receipt: OrganicDecayReceipt,
    wood: &SurfaceResourceRecord,
    fungus: &SurfaceResourceRecord,
    humus: &SurfaceResourceRecord,
) -> bool {
    let Some(plant) = fungus.perennial else {
        return false;
    };
    let donor_position = wood.organic_position_at(receipt.observed_revision);
    is_decay_substrate(wood)
        && receipt.at.value().saturating_sub(wood.created_at().value()) >= DECOMPOSITION_TICKS
        && app.world().has_generated_terrain_at(donor_position)
        && !receipt.root_before.is_zero()
        && receipt.fruit_before <= plant.original_fruit
        && receipt
            .root_before
            .checked_add(receipt.fruit_before)
            .and_then(|live| live.checked_add(receipt.free_capacity))
            == Some(fungus.initial_mass())
        && fungus.commodity().material() == MATERIAL_EDIBLE_FUNGI
        && fungus.created_at() <= receipt.at
        && receipt.humus > receipt.fungus
        && humus.kind() == SurfaceResourceKind::Opportunity
        && humus.commodity() == CommodityKey::new(MATERIAL_HUMUS, FORM_CHIP)
        && humus.composition().parts_per_million(MATERIAL_HUMUS) == 1_000_000
        && humus.initial_mass() == receipt.residue()
        && humus.position() == donor_position
        && humus.temperature() == wood.temperature()
        && humus.created_at() == receipt.at
        && humus.perennial.is_none()
}

fn validate_organic_moves(
    source: &SurfaceResourceRecord,
    revision: u64,
) -> Result<(), SurfaceResourceValidationError> {
    if source.organic_moves.is_empty() {
        return Ok(());
    }
    if source.kind() != SurfaceResourceKind::Drop
        || !(is_decay_substrate(source) || crate::world::is_nutrient_substrate(source))
    {
        return Err(invalid(source.id()));
    }
    let mut previous: Option<&super::OrganicRelocation> = None;
    for movement in &source.organic_moves {
        if movement.revision == 0
            || movement.revision > revision
            || !movement.from.is_face_adjacent_to(movement.to)
            || previous
                .is_some_and(|last| last.revision >= movement.revision || last.to != movement.from)
        {
            return Err(invalid(source.id()));
        }
        previous = Some(movement);
    }
    if previous.is_some_and(|last| last.to != source.position()) {
        return Err(invalid(source.id()));
    }
    Ok(())
}

pub(super) fn validate_decomposition_history(
    registries: &Registries,
    app: &AppState,
) -> Result<(), SurfaceResourceValidationError> {
    let state = app.surface();
    let mut custody = OrganicTransferAudit::default();
    let mut assimilation_totals = BTreeMap::<SurfaceResourceId, Mass>::new();
    let mut previous_harvest = BTreeMap::<SurfaceResourceId, Mass>::new();
    let mut previous = None;
    for receipt in state.decomposition_receipts() {
        let order = (receipt.at, receipt.fungus);
        if previous.is_some_and(|last| last >= order)
            || receipt.at.value() == 0
            || !receipt.at.value().is_multiple_of(DECOMPOSITION_TICKS)
            || receipt.decomposed.is_zero()
        {
            return Err(invalid(receipt.fungus));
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
        if !valid_decay_materials(app, *receipt, wood, fungus, humus)
            || !custody.observe(
                wood,
                OrganicTransfer {
                    at: receipt.at,
                    observed_revision: receipt.observed_revision,
                    output: receipt.humus,
                    source_before: receipt.wood_before,
                    consumed: receipt.decomposed,
                },
                app.tick(),
                state.revision(),
            )
        {
            return Err(invalid(receipt.humus));
        }
        let plant = fungus.perennial.ok_or_else(|| invalid(receipt.fungus))?;
        let assimilated = assimilation_totals
            .entry(receipt.fungus)
            .or_insert(Mass::ZERO);
        // Live mass before the event derives cumulative harvest. It cannot
        // move backwards or exceed the final ledger.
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
        validate_organic_moves(source, state.revision())?;
        if source.kind() == SurfaceResourceKind::Opportunity
            && source.commodity().material() == MATERIAL_HUMUS
            && !custody.contains_output(source.id())
        {
            return Err(invalid(source.id()));
        }
        if let Some(plant) = source.perennial
            && !source.is_planted_annual()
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
