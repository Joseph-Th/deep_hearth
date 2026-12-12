//! Exact hand-decant, vertical gravity feed and carried-jar terrace pours between finite fluid stores.
//!
//! These are player-controlled transfers, including bounded built gravity channels,
//! not automatic pipe or pump networks.
//! Unprotected hands cannot manipulate dangerously hot source vessels, and
//! local decanting also requires a safe receiving vessel. Neither endpoint may
//! disappear, change its phase, or silently round away
//! thermal energy during a temperature blend. Both stores and supported weights
//! change atomically, and exact explicit heat is conserved.

use crate::core::quantity::{Temperature, Volume};
use crate::core::state::AppState;
use crate::logistics::{
    PlayerFluidStoreAccessError, player_stationary_placement_supported,
    validate_player_fluid_store_access,
};
use crate::material::MAX_HAND_SAFE_MATERIAL_TEMPERATURE;
use crate::player::{PlayerActionGuard, validate_player_action};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;
use crate::structural::{StructuralAnalysis, StructuralMutationOutcome};

use super::FluidStoreId;
use super::physics::exact_mixed_temperature;
use super::state::FluidContents;
use super::structural_integration::{
    FluidContentsChange, ValidatedFluidStructuralLoad, validate_fluid_contents_changes,
    validate_unreserved_fluid_structural_load_headroom,
};

mod errors;
pub use errors::{FluidTransferCommitError, FluidTransferError};

mod catalog;
pub(super) mod channel;

pub use catalog::{
    PlayerFluidRoute, PlayerFluidTransferOption, PlayerFluidTransferRoute,
    player_fluid_transfer_options, player_fluid_transfer_routes,
    validate_player_fluid_transfer_option,
};

/// Computes same-fluid equilibrium without any external heat source or sink.
///
/// At the current authored fixed-density, fixed-specific-heat fluid model,
/// sensible heat is proportional to volume times absolute millikelvin for a
/// given fluid identity. Latent heat depends only on volume and phase. A
/// weighted mean conserves both exact terms, but only if millikelvin arithmetic
/// divides evenly: rounding is forbidden.
fn equilibrium_temperature(
    source: FluidContents,
    destination: FluidContents,
    moved: Volume,
    combined_volume: Volume,
) -> Result<Temperature, FluidTransferError> {
    exact_mixed_temperature(
        (destination.volume(), destination.temperature()),
        (moved, source.temperature()),
        combined_volume,
    )
    .map_err(
        |error| FluidTransferError::UnrepresentableEquilibriumTemperature {
            weighted_millikelvin_microliters: error.weighted_millikelvin_microliters,
            combined_volume: error.combined_volume,
        },
    )
}

/// Revision-bound proof of an authorized local or gravity-fed two-store volume move.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct ValidatedFluidTransfer {
    source: FluidStoreId,
    destination: FluidStoreId,
    before_source: FluidContents,
    before_destination: Option<FluidContents>,
    after_source: Option<FluidContents>,
    after_destination: FluidContents,
    volume: Volume,
    expected_fluid_revision: u64,
    expected_world_revision: Option<u64>,
    expected_structure_revision: Option<u64>,
    expected_logistics_revision: u64,
    expected_player_work_revision: u64,
    expected_combat_revision: u64,
    player_action: PlayerActionGuard,
    structural: Option<ValidatedFluidStructuralLoad>,
}

/// Completed transfer and any structural consequence of its redistributed weight.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
pub struct FluidTransferOutcome {
    structural: Option<StructuralMutationOutcome>,
}

impl FluidTransferOutcome {
    #[must_use]
    pub fn structural_analysis(&self) -> Option<&StructuralAnalysis> {
        self.structural
            .as_ref()
            .map(StructuralMutationOutcome::analysis)
    }
}

impl ValidatedFluidTransfer {
    #[must_use]
    pub const fn volume(&self) -> Volume {
        self.volume
    }

    pub fn commit(
        self,
        state: &mut AppState,
    ) -> Result<FluidTransferOutcome, FluidTransferCommitError> {
        let actual_logistics = state.logistics().revision();
        if actual_logistics != self.expected_logistics_revision {
            return Err(FluidTransferCommitError::StaleLogisticsRevision {
                expected: self.expected_logistics_revision,
                actual: actual_logistics,
            });
        }
        self.player_action.precheck(state).map_err(|stale| {
            FluidTransferCommitError::StaleSurvivalRevision {
                expected: stale.expected,
                actual: stale.actual,
            }
        })?;
        let actual_work = state.player_work().revision();
        if actual_work != self.expected_player_work_revision {
            return Err(FluidTransferCommitError::StalePlayerWorkRevision {
                expected: self.expected_player_work_revision,
                actual: actual_work,
            });
        }
        let actual_combat = state.combat().revision();
        if actual_combat != self.expected_combat_revision {
            return Err(FluidTransferCommitError::StaleCombatRevision {
                expected: self.expected_combat_revision,
                actual: actual_combat,
            });
        }
        let actual_fluid = state.fluid().revision();
        if actual_fluid != self.expected_fluid_revision {
            return Err(FluidTransferCommitError::StaleFluidRevision {
                expected: self.expected_fluid_revision,
                actual: actual_fluid,
            });
        }
        if let Some(expected) = self.expected_world_revision {
            let actual = state.world().revision();
            if actual != expected {
                return Err(FluidTransferCommitError::StaleWorldRevision { expected, actual });
            }
        }
        if let Some(expected) = self.expected_structure_revision {
            let actual = state.structures().revision();
            if actual != expected {
                return Err(FluidTransferCommitError::StaleStructureRevision { expected, actual });
            }
        }
        for (store, expected) in [
            (self.source, Some(self.before_source)),
            (self.destination, self.before_destination),
        ] {
            if state
                .fluid()
                .get_store(store)
                .map(|record| record.contents())
                != Some(expected)
            {
                return Err(FluidTransferCommitError::ContentsChanged { store });
            }
        }
        let structural = match self.structural {
            Some(structural) => structural
                .commit_unreserved(state)
                .map_err(FluidTransferCommitError::Structure)?,
            None => None,
        };
        state.fluid_state_mut().apply_store_transfer(
            self.source,
            self.after_source,
            self.destination,
            self.after_destination,
            self.expected_fluid_revision + 1,
        );
        Ok(FluidTransferOutcome { structural })
    }
}

/// Moves existing homogeneous liquid between two stores at the player's exact voxel.
///
/// Different fluid identities cannot be mixed. The same fluid at different
/// temperatures equilibrates at the exact volume-weighted temperature, or
/// refuses the transfer if the result would require sub-millikelvin rounding.
/// This assumes constant authored density and specific heat, and does not
/// model phase transitions or environmental heat exchange. An empty destination
/// adopts the source temperature. Structure receives the joint final load.
pub fn validate_transfer_fluid_between_local_stores(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
    volume: Volume,
) -> Result<ValidatedFluidTransfer, FluidTransferError> {
    validate_transfer_fluid(
        registries,
        state,
        source,
        destination,
        Some(volume),
        TransferGeometry::Local,
    )
}

/// Pour the lesser of source contents and destination free capacity at the
/// player's exact voxel. All normal compatibility, heat and structural
/// constraints still apply; an unrepresentable temperature blend is rejected.
pub fn validate_fill_fluid_between_local_stores(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
) -> Result<ValidatedFluidTransfer, FluidTransferError> {
    validate_transfer_fluid(
        registries,
        state,
        source,
        destination,
        None,
        TransferGeometry::Local,
    )
}

/// Suggest a smaller exact local pour after a temperature-representation rejection.
/// Search at most one litre below the requested volume, without changing state.
/// The candidate still passes complete transfer admission; this is not a
/// general capacity optimizer or a substitute for an explicitly chosen amount.
pub fn suggest_exact_local_pour(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
    requested: Volume,
) -> Option<Volume> {
    let incoming = state.fluid().get_store(source)?.contents()?;
    let existing = state.fluid().get_store(destination)?.contents()?;
    let maximum = requested.min(fill_volume(incoming, state.fluid().get_store(destination)?).ok()?);
    let upper = maximum.microliters();
    let lower = upper.saturating_sub(1_000_000).max(1);
    let resident = u128::from(existing.volume().microliters());
    let difference = incoming
        .temperature()
        .millikelvin()
        .abs_diff(existing.temperature().millikelvin());
    let product = resident * u128::from(difference);
    // The weighted mean equals incoming temperature plus/minus
    // resident * temperature_difference / combined_volume.
    let candidate = if product == 0 {
        upper
    } else {
        let first_offset = product.div_ceil(resident + u128::from(upper));
        let last_offset = product / (resident + u128::from(lower));
        // Search whichever interval is shorter. Normal water temperatures
        // differ by far fewer millikelvin than a jar contains microlitres.
        if last_offset.saturating_sub(first_offset) < u128::from(upper.saturating_sub(lower)) {
            let offset = (first_offset..=last_offset).find(|&offset| product % offset == 0)?;
            u64::try_from(product / offset - resident).ok()?
        } else {
            (lower..=upper)
                .rev()
                .find(|&moved| product % (resident + u128::from(moved)) == 0)?
        }
    };
    let volume = Volume::from_microliters(candidate);
    validate_transfer_fluid_between_local_stores(registries, state, source, destination, volume)
        .ok()
        .map(|proof| proof.volume())
}

fn fill_volume(
    source: FluidContents,
    destination: &super::FluidStoreRecord,
) -> Result<Volume, FluidTransferError> {
    let available = destination
        .capacity()
        .checked_sub(destination.stored_volume())
        .ok_or(FluidTransferError::DestinationOverflow)?;
    if available.is_zero() {
        return Err(FluidTransferError::InsufficientCapacity {
            available,
            requested: source.volume(),
        });
    }
    Ok(source.volume().min(available))
}

/// Allows player-controlled gravity delivery from a vessel at the player's voxel
/// to one vessel immediately below it in the same vertical column.
///
/// The route is exactly one downward face: no distant targets, upward lifts,
/// horizontal siphons or intermediate voxels. There is no pump, pipe, or
/// persistent network. The paired stores still use the canonical fluid-owner
/// transfer and structural-load transaction. Moving the player or either store
/// before commit invalidates the authorization.
pub fn validate_gravity_feed_fluid_to_lower_store(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
    volume: Volume,
) -> Result<ValidatedFluidTransfer, FluidTransferError> {
    validate_transfer_fluid(
        registries,
        state,
        source,
        destination,
        Some(volume),
        TransferGeometry::Gravity,
    )
}

#[derive(Clone, Copy)]
enum TransferGeometry {
    Local,
    Gravity,
    Terrace,
    TerraceScoop,
    ChannelDown,
}

/// A carried jar can be tipped or dipped over one adjacent lower terrace.
/// Both the horizontal reach cell and the lower store cell must be known clear.
fn validate_terrace_path(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
) -> Result<(), FluidTransferError> {
    if state.logistics().carried_water_jar() != Some(source) {
        return Err(FluidTransferError::DownhillRequiresCarriedJar);
    }
    if !player_stationary_placement_supported(registries, state) {
        return Err(FluidTransferError::DownhillRequiresFooting);
    }
    let source_position = state
        .logistics()
        .player()
        .ok_or(FluidTransferError::PlayerNotAdmitted)?
        .position();
    let destination_position = state.logistics().fluid_store_position(destination).ok_or(
        FluidTransferError::DestinationAccess(PlayerFluidStoreAccessError::UnlocatedFluidStore {
            store: destination,
        }),
    )?;
    let dx = (i128::from(source_position.x()) - i128::from(destination_position.x())).abs();
    let dz = (i128::from(source_position.z()) - i128::from(destination_position.z())).abs();
    if dx + dz != 1 || i128::from(source_position.y()) - i128::from(destination_position.y()) != 1 {
        return Err(FluidTransferError::InvalidDownhillRoute {
            source_position,
            destination_position,
        });
    }
    let reach = VoxelCoord::new(
        destination_position.x(),
        source_position.y(),
        destination_position.z(),
    );
    for position in [reach, destination_position] {
        if state.structures().blocks_full_cell(position) {
            return Err(FluidTransferError::BlockedDownhillPath { position });
        }
        match state
            .world()
            .full_cell_collision_at(registries.world(), position)
        {
            Some(false) => {}
            Some(true) => return Err(FluidTransferError::BlockedDownhillPath { position }),
            None => return Err(FluidTransferError::UnknownDownhillPath { position }),
        }
    }
    Ok(())
}

fn validate_transfer_geometry(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
    geometry: TransferGeometry,
) -> Result<(), FluidTransferError> {
    // Scooping touches the carried jar at the player's voxel and a lower
    // natural basin through the same bounded path as a terrace pour.
    if matches!(geometry, TransferGeometry::TerraceScoop) {
        validate_player_fluid_store_access(state, destination)
            .map_err(FluidTransferError::DestinationAccess)?;
        validate_terrace_path(registries, state, destination, source)?;
        if !state.fluid().is_natural_spring(source) {
            return Err(FluidTransferError::ScoopRequiresNaturalSpring);
        }
        return Ok(());
    }
    validate_player_fluid_store_access(state, source).map_err(FluidTransferError::SourceAccess)?;
    match geometry {
        TransferGeometry::Local => validate_player_fluid_store_access(state, destination)
            .map_err(FluidTransferError::DestinationAccess),
        TransferGeometry::Terrace => validate_terrace_path(registries, state, source, destination),
        TransferGeometry::TerraceScoop => unreachable!("scoop geometry is admitted above"),
        TransferGeometry::ChannelDown => {
            if state.logistics().carried_water_jar() != Some(source) {
                return Err(FluidTransferError::DownhillRequiresCarriedJar);
            }
            if !player_stationary_placement_supported(registries, state) {
                return Err(FluidTransferError::DownhillRequiresFooting);
            }
            let position = state
                .logistics()
                .player()
                .ok_or(FluidTransferError::PlayerNotAdmitted)?
                .position();
            if !channel::channel_destinations(registries, state, position).contains(&destination) {
                return Err(FluidTransferError::InvalidChannelRoute { destination });
            }
            Ok(())
        }
        TransferGeometry::Gravity => {
            let source_position = state.logistics().fluid_store_position(source).ok_or(
                FluidTransferError::SourceAccess(
                    PlayerFluidStoreAccessError::UnlocatedFluidStore { store: source },
                ),
            )?;
            let destination_position = state.logistics().fluid_store_position(destination).ok_or(
                FluidTransferError::DestinationAccess(
                    PlayerFluidStoreAccessError::UnlocatedFluidStore { store: destination },
                ),
            )?;
            if source_position.x() != destination_position.x()
                || source_position.z() != destination_position.z()
                || i128::from(source_position.y()) - i128::from(destination_position.y()) != 1
            {
                return Err(FluidTransferError::InvalidGravityRoute {
                    source_position,
                    destination_position,
                });
            }
            if state.structures().blocks_full_cell(destination_position) {
                return Err(FluidTransferError::BlockedGravityDestination {
                    destination_position,
                });
            }
            match state
                .world()
                .full_cell_collision_at(registries.world(), destination_position)
            {
                Some(true) => {
                    return Err(FluidTransferError::BlockedGravityDestination {
                        destination_position,
                    });
                }
                None if state.world().has_generated_terrain_at(destination_position) => {
                    return Err(FluidTransferError::UnknownGravityTerrain {
                        destination_position,
                    });
                }
                _ => {}
            }
            Ok(())
        }
    }
}

fn validate_transfer_fluid(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    destination: FluidStoreId,
    volume: Option<Volume>,
    geometry: TransferGeometry,
) -> Result<ValidatedFluidTransfer, FluidTransferError> {
    let player_action = validate_player_action(state).map_err(|error| match error {
        crate::player::PlayerActionValidationError::PlayerNotAdmitted => {
            FluidTransferError::PlayerNotAdmitted
        }
        crate::player::PlayerActionValidationError::PlayerDead => FluidTransferError::PlayerDead,
    })?;
    // Hand decant and controlled gravity feeding occupy the same exclusive player attention
    // as other timed work. Check this before inspecting vessel contents or geometry.
    if state.player_work().active().is_some() {
        return Err(FluidTransferError::PlayerBusy);
    }
    // A raised melee weapon already owns the actor's exclusive attention.
    // Instantaneous pours cannot run alongside that windup or bypass it
    // through a token admitted before the weapon was raised.
    if state.combat().has_prepared_strike() {
        return Err(FluidTransferError::PreparedStrikeActive);
    }
    if source == destination {
        return Err(FluidTransferError::SameStore);
    }
    if volume.is_some_and(|volume| volume.is_zero()) {
        return Err(FluidTransferError::ZeroVolume);
    }
    // Authorization and physical route precede vessel existence and contents.
    // Otherwise an inaccessible source with a nonexistent destination could
    // disclose the latter's inventory status instead of rejecting the source.
    validate_transfer_geometry(registries, state, source, destination, geometry)?;
    let fluid = state.fluid();
    let source_record = fluid
        .get_store(source)
        .ok_or(FluidTransferError::UnknownStore { store: source })?;
    let destination_record = fluid
        .get_store(destination)
        .ok_or(FluidTransferError::UnknownStore { store: destination })?;
    let before_source = source_record
        .contents()
        .ok_or(FluidTransferError::EmptySource { store: source })?;
    if registries
        .fluid()
        .get_fluid(before_source.fluid())
        .is_none()
    {
        return Err(FluidTransferError::UnknownDefinition {
            definition: before_source.fluid(),
        });
    }
    let volume = match volume {
        Some(exact) => exact,
        None => fill_volume(before_source, destination_record)?,
    };
    let remaining = before_source.volume().checked_sub(volume).ok_or(
        FluidTransferError::InsufficientVolume {
            available: before_source.volume(),
            requested: volume,
        },
    )?;
    // The physical spring basin is permanently water-owned even after
    // complete drainage. Treating it as an ordinary empty vessel would admit
    // another liquid that neither the weather cycle nor trusted load can own.
    if fluid.is_natural_spring(destination) && before_source.fluid() != crate::content::FLUID_WATER
    {
        return Err(FluidTransferError::NaturalSpringRequiresWater {
            store: destination,
            found: before_source.fluid(),
        });
    }
    if destination_record.is_water_jar() && before_source.fluid() != crate::content::FLUID_WATER {
        return Err(FluidTransferError::WaterJarRequiresWater {
            store: destination,
            found: before_source.fluid(),
        });
    }
    let before_destination = destination_record.contents();
    if let Some(existing) = before_destination
        && existing.fluid() != before_source.fluid()
    {
        return Err(FluidTransferError::IncompatibleFluid {
            expected: existing.fluid(),
            found: before_source.fluid(),
        });
    }
    // This is unprotected pouring, not an industrial ladle or pump. The source
    // is always touched; a same-voxel receiver or carried scoop jar is
    // handled as well. A gravity or terrace pour need not touch the receiver.
    // No heat is silently discarded in any route.
    for (store, contents) in [
        (source, Some(before_source)),
        (
            destination,
            if matches!(
                geometry,
                TransferGeometry::Local | TransferGeometry::TerraceScoop
            ) {
                before_destination
            } else {
                None
            },
        ),
    ] {
        if let Some(contents) = contents
            && contents.temperature() > MAX_HAND_SAFE_MATERIAL_TEMPERATURE
        {
            return Err(FluidTransferError::UnsafeHandTemperature {
                store,
                temperature: contents.temperature(),
                maximum: MAX_HAND_SAFE_MATERIAL_TEMPERATURE,
            });
        }
    }
    let available = destination_record
        .capacity()
        .checked_sub(destination_record.stored_volume())
        .ok_or(FluidTransferError::DestinationOverflow)?;
    if volume > available {
        return Err(FluidTransferError::InsufficientCapacity {
            available,
            requested: volume,
        });
    }
    let next_destination_volume = destination_record
        .stored_volume()
        .checked_add(volume)
        .ok_or(FluidTransferError::DestinationOverflow)?;
    let destination_temperature = match before_destination {
        Some(existing) => {
            equilibrium_temperature(before_source, existing, volume, next_destination_volume)?
        }
        None => before_source.temperature(),
    };
    let after_source = (!remaining.is_zero()).then_some(FluidContents {
        fluid: before_source.fluid(),
        volume: remaining,
        temperature: before_source.temperature(),
    });
    let after_destination = FluidContents {
        fluid: before_source.fluid(),
        volume: next_destination_volume,
        temperature: destination_temperature,
    };
    let structural = validate_fluid_contents_changes(
        registries,
        state,
        [
            FluidContentsChange::new(source, after_source),
            FluidContentsChange::new(destination, Some(after_destination)),
        ],
    )
    .map_err(FluidTransferError::StructuralLoad)?;
    validate_unreserved_fluid_structural_load_headroom(state, structural.as_ref())
        .map_err(FluidTransferError::StructuralLoad)?;
    fluid
        .revision()
        .checked_add(1)
        .ok_or(FluidTransferError::RevisionExhausted)?;
    Ok(ValidatedFluidTransfer {
        source,
        destination,
        before_source,
        before_destination,
        after_source,
        after_destination,
        volume,
        expected_fluid_revision: fluid.revision(),
        expected_world_revision: (!matches!(geometry, TransferGeometry::Local))
            .then_some(state.world().revision()),
        expected_structure_revision: (!matches!(geometry, TransferGeometry::Local))
            .then_some(state.structures().revision()),
        expected_logistics_revision: state.logistics().revision(),
        expected_player_work_revision: state.player_work().revision(),
        expected_combat_revision: state.combat().revision(),
        player_action,
        structural,
    })
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
