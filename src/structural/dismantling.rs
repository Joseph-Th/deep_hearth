//! Timed recovery of one simple structural member into carried or exact-local custody.

use crate::core::quantity::Mass;
use crate::core::state::AppState;
use crate::core::time::SimulationTick;
use crate::inventory::{
    InboundReservationReleaseError, MaterialIngressEntry, MaterialIngressError, MaterialLotId,
    ValidatedInboundReservation, ValidatedInboundReservationRelease, ValidatedMaterialIngress,
    apply_material_ingress, validate_inbound_reservation, validate_inbound_reservation_release,
    validate_material_ingress, validate_reserved_material_ingress,
};
use crate::labor::{
    PlayerWork, StructuralConstructionMethodId, StructuralDismantlingWork,
    ValidatedPlayerWorkStart, validate_player_work_start,
};
use crate::logistics::validate_player_stockpile_access;
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::world::FixedFootingOwner;

use super::{StructuralElementId, StructuralLoadKind, bounds_are_within_player_reach};

mod errors;

pub use errors::{PlayerStructuralDismantlingCommitError, PlayerStructuralDismantlingError};

/// Simple player recovery admits only one-cell members. A materialized
/// full-footprint member in generated terrain is an actual collision floor.
fn removable_floor(state: &AppState, element: StructuralElementId) -> Option<VoxelCoord> {
    let record = state.structures().get_element(element)?;
    let floor = record.bounds().min();
    (record.bounds().voxel_count() == Some(1)
        && !record.embodied_material().is_empty()
        && record.geometry().covers_horizontal_footprint()
        && state.world().has_generated_terrain_at(floor))
    .then_some(floor)
}

pub(crate) fn member_has_fixed_footing_claim(
    state: &AppState,
    element: StructuralElementId,
) -> bool {
    removable_floor(state, element)
        .is_some_and(|floor| FixedFootingOwner::at(state, floor).is_some())
}

/// Opening residents (including their dragged cargo) must not acquire a
/// floor that an admitted player operation has already reserved for removal.
pub(crate) fn dismantling_floor_reserved_at(state: &AppState, floor: VoxelCoord) -> bool {
    state
        .player_work()
        .active()
        .and_then(PlayerWork::structural_dismantling)
        .is_some_and(|work| removable_floor(state, work.element()) == Some(floor))
}

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StructuralDismantlingStartOutcome {
    element: StructuralElementId,
    recovery_destination: crate::inventory::StockpileId,
    recovered_mass: Mass,
    completes_at: SimulationTick,
}

impl StructuralDismantlingStartOutcome {
    #[must_use]
    pub const fn element(self) -> StructuralElementId {
        self.element
    }
    #[must_use]
    pub const fn recovery_destination(self) -> crate::inventory::StockpileId {
        self.recovery_destination
    }
    #[must_use]
    pub const fn recovered_mass(self) -> Mass {
        self.recovered_mass
    }
    #[must_use]
    pub const fn completes_at(self) -> SimulationTick {
        self.completes_at
    }
}

#[must_use]
pub struct ValidatedPlayerStructuralDismantlingStart {
    expected_world_revision: u64,
    expected_structure_revision: u64,
    expected_logistics_revision: u64,
    expected_player_position: VoxelCoord,
    element: StructuralElementId,
    expected_mass: Mass,
    reservation: ValidatedInboundReservation,
    work_start: ValidatedPlayerWorkStart,
    outcome: StructuralDismantlingStartOutcome,
}

impl ValidatedPlayerStructuralDismantlingStart {
    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<StructuralDismantlingStartOutcome, PlayerStructuralDismantlingCommitError> {
        if state.world().revision() != self.expected_world_revision {
            return Err(PlayerStructuralDismantlingCommitError::StaleWorldRevision {
                expected: self.expected_world_revision,
                actual: state.world().revision(),
            });
        }
        if state.structures().revision() != self.expected_structure_revision {
            return Err(
                PlayerStructuralDismantlingCommitError::StaleStructureRevision {
                    expected: self.expected_structure_revision,
                    actual: state.structures().revision(),
                },
            );
        }
        if state.logistics().revision() != self.expected_logistics_revision {
            return Err(
                PlayerStructuralDismantlingCommitError::StaleLogisticsRevision {
                    expected: self.expected_logistics_revision,
                    actual: state.logistics().revision(),
                },
            );
        }
        let actual_position = state.logistics().player().map(|player| player.position());
        if actual_position != Some(self.expected_player_position) {
            return Err(PlayerStructuralDismantlingCommitError::PlayerMoved {
                expected: self.expected_player_position,
                actual: actual_position,
            });
        }
        if !state
            .structures()
            .get_element(self.element)
            .is_some_and(|record| record.embodied_mass() == self.expected_mass)
        {
            return Err(PlayerStructuralDismantlingCommitError::ElementChanged {
                element: self.element,
            });
        }
        let actual_inventory_revision = state.inventory().revision();
        if actual_inventory_revision != self.reservation.expected_revision() {
            return Err(
                PlayerStructuralDismantlingCommitError::StaleInventoryRevision {
                    expected: self.reservation.expected_revision(),
                    actual: actual_inventory_revision,
                },
            );
        }
        self.reservation.assert_matches_state(state.inventory());
        self.work_start
            .precheck(state)
            .map_err(PlayerStructuralDismantlingCommitError::Work)?;
        if member_has_fixed_footing_claim(state, self.element) {
            return Err(
                PlayerStructuralDismantlingCommitError::ElementSupportsFixedFooting {
                    element: self.element,
                },
            );
        }
        self.reservation.apply(state.inventory_state_mut());
        self.work_start.apply(state);
        Ok(self.outcome)
    }
}

fn recoverable_target<'a>(
    registries: &Registries,
    state: &'a AppState,
    element: StructuralElementId,
) -> Result<&'a super::StructuralElementRecord, PlayerStructuralDismantlingError> {
    let record = state
        .structures()
        .get_element(element)
        .ok_or(PlayerStructuralDismantlingError::UnknownElement { element })?;
    if !bounds_are_within_player_reach(registries, state, record.bounds()) {
        return Err(PlayerStructuralDismantlingError::ElementOutOfReach { element });
    }
    // Interrupted construction already transferred exact material custody into the planned
    // member. Treat that positioned matter like active or failed embodied structure for recovery;
    // an empty plan remains only configuration and cannot produce material on dismantling.
    if record.embodied_mass().is_zero() {
        return Err(PlayerStructuralDismantlingError::ElementNotRecoverable { element });
    }
    if state.structures().has_dependents(element) {
        return Err(PlayerStructuralDismantlingError::ElementHasDependents { element });
    }
    if record
        .loads()
        .any(|(kind, load)| kind != StructuralLoadKind::SelfWeight && !load.is_zero())
    {
        return Err(PlayerStructuralDismantlingError::ElementHasExternalLoad { element });
    }
    if state
        .equipment()
        .supported_equipment(element)
        .next()
        .is_some()
    {
        return Err(PlayerStructuralDismantlingError::ElementSupportsEquipment { element });
    }
    if state
        .inventory()
        .supported_stockpiles(element)
        .next()
        .is_some()
    {
        return Err(PlayerStructuralDismantlingError::ElementSupportsStockpile { element });
    }
    if state.fluid().supported_stores(element).next().is_some() {
        return Err(PlayerStructuralDismantlingError::ElementSupportsFluidStore { element });
    }
    if member_has_fixed_footing_claim(state, element) {
        return Err(PlayerStructuralDismantlingError::ElementSupportsFixedFooting { element });
    }
    Ok(record)
}

pub fn validate_start_player_structural_dismantling(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    method: StructuralConstructionMethodId,
) -> Result<ValidatedPlayerStructuralDismantlingStart, PlayerStructuralDismantlingError> {
    validate_start_player_structural_dismantling_to(registries, state, element, method, None)
}

/// Reserve the exact destination before beginning timed dismantling. None
/// retains the familiar primary-break behavior of recovering into the pack.
pub fn validate_start_player_structural_dismantling_to(
    registries: &Registries,
    state: &AppState,
    element: StructuralElementId,
    method: StructuralConstructionMethodId,
    destination: Option<crate::inventory::StockpileId>,
) -> Result<ValidatedPlayerStructuralDismantlingStart, PlayerStructuralDismantlingError> {
    // Do not expose a target's existence or embodied contents to an obsolete
    // actor. The later player-work admission still owns the actual transaction.
    validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => {
            PlayerStructuralDismantlingError::PlayerNotAdmitted
        }
        PlayerActionValidationError::PlayerDead => PlayerStructuralDismantlingError::PlayerDead,
    })?;
    let player = state
        .logistics()
        .player()
        .copied()
        .unwrap_or_else(|| unreachable!("validated structural actor has logistics"));
    let record = recoverable_target(registries, state, element)?;
    let definition = registries
        .labor()
        .get_structural_construction(method)
        .copied()
        .ok_or(PlayerStructuralDismantlingError::UnknownMethod { method })?;
    let recovered_mass = record.embodied_mass();
    let duration = definition.duration_for_mass(recovered_mass).ok_or(
        PlayerStructuralDismantlingError::MemberTooHeavy {
            required: recovered_mass,
            maximum: definition.maximum_member_mass(),
        },
    )?;
    let completes_at = state
        .tick()
        .checked_add_executable_span(duration)
        .ok_or(PlayerStructuralDismantlingError::CompletionTickOverflow)?;
    let recovery_destination = destination.unwrap_or_else(|| player.carried_stockpile());
    validate_player_stockpile_access(state, recovery_destination)
        .map_err(PlayerStructuralDismantlingError::RecoveryAccess)?;
    // An empty open cache does not yet claim its floor. Reserving salvage
    // would create that claim, so do not reserve the very floor being removed.
    if let Some(floor) = removable_floor(state, element)
        && crate::spatial::CubeFace::Top
            .adjacent_voxel(floor)
            .is_some_and(|above| {
                state
                    .logistics()
                    .stationary_stockpile_position(recovery_destination)
                    == Some(above)
            })
    {
        return Err(PlayerStructuralDismantlingError::ElementSupportsFixedFooting { element });
    }
    if state
        .inventory()
        .get_stockpile(recovery_destination)
        .is_some_and(|record| record.supported_by().is_some())
    {
        return Err(PlayerStructuralDismantlingError::RecoveryMounted {
            stockpile: recovery_destination,
        });
    }
    crate::world::validate_stockpile_landing(registries, state, recovery_destination)
        .map_err(PlayerStructuralDismantlingError::RecoveryLanding)?;
    if let Some(destination) = state.inventory().get_stockpile(recovery_destination)
        && destination.available_capacity() < recovered_mass
    {
        return Err(PlayerStructuralDismantlingError::RecoveryCapacity {
            required: recovered_mass,
            available: destination.available_capacity(),
        });
    }
    if !state.can_spend_inventory_revisions(2) {
        return Err(PlayerStructuralDismantlingError::InventoryRevisionExhausted);
    }
    if !state.can_spend_structure_revisions(1) {
        return Err(PlayerStructuralDismantlingError::StructureRevisionExhausted);
    }
    let recovery_parcels = u64::try_from(record.embodied_material().len())
        .unwrap_or_else(|_| unreachable!("resident structural trace count fits u64"));
    if !state.has_material_lot_id_headroom_from(state.inventory().next_lot_id(), recovery_parcels) {
        return Err(PlayerStructuralDismantlingError::MaterialLotIdExhausted);
    }
    let _ = validate_material_ingress(
        registries,
        state.inventory(),
        recovery_destination,
        record
            .embodied_material()
            .iter()
            .map(MaterialIngressEntry::from_consumed_trace),
        state.tick(),
    )
    .map_err(|_| PlayerStructuralDismantlingError::RecoveryIngress)?;
    let reservation =
        validate_inbound_reservation(state.inventory(), recovery_destination, recovered_mass)
            .map_err(|_| PlayerStructuralDismantlingError::RecoveryReservation)?;
    let work = StructuralDismantlingWork::new(
        element,
        recovery_destination,
        method,
        recovered_mass,
        recovery_parcels,
        state.tick(),
        completes_at,
    );
    let work_start = validate_player_work_start(
        registries,
        state,
        PlayerWork::StructuralDismantling { work },
        duration,
        definition.exertion(),
    )
    .map_err(PlayerStructuralDismantlingError::Work)?;
    Ok(ValidatedPlayerStructuralDismantlingStart {
        expected_world_revision: state.world().revision(),
        expected_structure_revision: state.structures().revision(),
        expected_logistics_revision: state.logistics().revision(),
        expected_player_position: player.position(),
        element,
        expected_mass: recovered_mass,
        reservation,
        work_start,
        outcome: StructuralDismantlingStartOutcome {
            element,
            recovery_destination,
            recovered_mass,
            completes_at,
        },
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructuralDismantlingTickError {
    MaterialLotIds,
    InventoryRevision,
    StructureRevision,
}

#[must_use]
pub(crate) struct StructuralDismantlingTickPlan {
    work: StructuralDismantlingWork,
    ingress: ValidatedMaterialIngress,
    expected_structure_revision: u64,
    next_structure_revision: u64,
}

impl StructuralDismantlingTickPlan {
    pub(crate) const fn element(&self) -> StructuralElementId {
        self.work.element()
    }
}

#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StructuralDismantlingOutcome {
    element: StructuralElementId,
    recovered_lots: Vec<MaterialLotId>,
}

impl StructuralDismantlingOutcome {
    #[must_use]
    pub const fn element(&self) -> StructuralElementId {
        self.element
    }
    #[must_use]
    pub fn recovered_lots(&self) -> &[MaterialLotId] {
        &self.recovered_lots
    }
}

pub(crate) fn decide_structural_dismantling_tick(
    registries: &Registries,
    state: &AppState,
    projected_inventory: &crate::inventory::InventoryState,
    projected_structures: &super::StructureState,
    next_tick: SimulationTick,
) -> Result<Option<StructuralDismantlingTickPlan>, StructuralDismantlingTickError> {
    let Some(work) = state.player_work().structural_dismantling_due_at(next_tick) else {
        return Ok(None);
    };
    let record = projected_structures
        .get_element(work.element())
        .unwrap_or_else(|| panic!("active structural dismantling target disappeared"));
    assert_eq!(record.embodied_mass(), work.recovered_mass());
    assert!(
        !projected_structures.has_dependents(work.element()),
        "admitted simple structural dismantling acquired a dependent before completion"
    );
    let ingress = validate_reserved_material_ingress(
        registries,
        projected_inventory,
        work.recovery_destination(),
        record
            .embodied_material()
            .iter()
            .map(MaterialIngressEntry::from_consumed_trace),
        next_tick,
        work.recovered_mass(),
    )
    .map_err(|error| match error {
        MaterialIngressError::LotIdExhausted => StructuralDismantlingTickError::MaterialLotIds,
        MaterialIngressError::RevisionExhausted => {
            StructuralDismantlingTickError::InventoryRevision
        }
        error @ (MaterialIngressError::Empty
        | MaterialIngressError::UnknownStockpile { .. }
        | MaterialIngressError::UnknownMaterial { .. }
        | MaterialIngressError::UnknownForm { .. }
        | MaterialIngressError::UnknownCompositionMaterial { .. }
        | MaterialIngressError::ZeroMass
        | MaterialIngressError::InvalidComposition { .. }
        | MaterialIngressError::CompositionMissingHost { .. }
        | MaterialIngressError::Storage(_)
        | MaterialIngressError::ProvenanceInFuture { .. }
        | MaterialIngressError::MassOverflow { .. }
        | MaterialIngressError::CapacityExceeded { .. }
        | MaterialIngressError::ReservationMismatch { .. }) => {
            panic!("admitted structural recovery became invalid: {error}")
        }
    })?;
    let expected_structure_revision = projected_structures.revision();
    let next_structure_revision = expected_structure_revision
        .checked_add(1)
        .ok_or(StructuralDismantlingTickError::StructureRevision)?;
    Ok(Some(StructuralDismantlingTickPlan {
        work,
        ingress,
        expected_structure_revision,
        next_structure_revision,
    }))
}

pub(crate) fn apply_structural_dismantling_tick(
    state: &mut AppState,
    plan: Option<StructuralDismantlingTickPlan>,
) -> Option<StructuralDismantlingOutcome> {
    let plan = plan?;
    plan.ingress.assert_matches_state(state.inventory());
    assert_eq!(
        state.structures().revision(),
        plan.expected_structure_revision
    );
    let recovered_lots = apply_material_ingress(state.inventory_state_mut(), plan.ingress);
    state
        .structure_state_mut()
        .remove_element(plan.work.element());
    state
        .structure_state_mut()
        .apply_revision(plan.next_structure_revision);
    Some(StructuralDismantlingOutcome {
        element: plan.work.element(),
        recovered_lots,
    })
}

pub(crate) struct StructuralDismantlingCancellationPlan {
    release: ValidatedInboundReservationRelease,
}

pub(crate) fn decide_structural_dismantling_cancellation(
    projected_inventory: &crate::inventory::InventoryState,
    work: StructuralDismantlingWork,
) -> Result<StructuralDismantlingCancellationPlan, StructuralDismantlingTickError> {
    let release = validate_inbound_reservation_release(
        projected_inventory,
        work.recovery_destination(),
        work.recovered_mass(),
    )
    .map_err(|error| match error {
        InboundReservationReleaseError::RevisionExhausted => {
            StructuralDismantlingTickError::InventoryRevision
        }
    })?;
    Ok(StructuralDismantlingCancellationPlan { release })
}

pub(crate) fn apply_structural_dismantling_cancellation(
    state: &mut AppState,
    plan: StructuralDismantlingCancellationPlan,
) {
    plan.release.apply(state.inventory_state_mut());
}

#[cfg(test)]
#[path = "dismantling_tests.rs"]
mod tests;
