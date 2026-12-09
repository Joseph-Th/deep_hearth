//! Player-local, non-reserving routes and exact-volume pour candidates.
//!
//! A caller does not have to know store IDs in advance or rebuild fluid
//! temperature, geometry, container capacity and support rules. This read
//! projection intentionally reveals only the player's own voxel and its
//! immediate gravity destinations and clear adjacent lower terraces, never distant fluid ownership.

use crate::core::quantity::Volume;
use crate::core::state::AppState;
use crate::player::{PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::VoxelCoord;

use super::{
    FluidContents, FluidStoreId, FluidTransferError, TransferGeometry, ValidatedFluidTransfer,
    validate_terrace_path, validate_transfer_fluid,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerFluidTransferRoute {
    SameVoxel,
    OneVoxelDown,
    AdjacentTerraceDown,
    AdjacentTerraceScoop,
    ChannelDown,
}

/// An observed local route. Amounts and physical admission are revalidated
/// against current state, including when filling to available capacity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerFluidRoute {
    source: FluidStoreId,
    destination: FluidStoreId,
    route: PlayerFluidTransferRoute,
}

impl PlayerFluidRoute {
    #[must_use]
    pub const fn source(self) -> FluidStoreId {
        self.source
    }

    #[must_use]
    pub const fn destination(self) -> FluidStoreId {
        self.destination
    }

    #[must_use]
    pub const fn route(self) -> PlayerFluidTransferRoute {
        self.route
    }

    /// None requests the lesser of source contents and destination free capacity.
    pub fn validate(
        self,
        registries: &Registries,
        state: &AppState,
        volume: Option<Volume>,
    ) -> Result<ValidatedFluidTransfer, FluidTransferError> {
        let geometry = match self.route {
            PlayerFluidTransferRoute::SameVoxel => TransferGeometry::Local,
            PlayerFluidTransferRoute::OneVoxelDown => TransferGeometry::Gravity,
            PlayerFluidTransferRoute::AdjacentTerraceDown => TransferGeometry::Terrace,
            PlayerFluidTransferRoute::AdjacentTerraceScoop => TransferGeometry::TerraceScoop,
            PlayerFluidTransferRoute::ChannelDown => TransferGeometry::ChannelDown,
        };
        validate_transfer_fluid(
            registries,
            state,
            self.source,
            self.destination,
            volume,
            geometry,
        )
    }
}

/// A proposed volume, including either its exact future contents or the
/// canonical typed blocker. This is an observation, not an authorization.
#[must_use]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerFluidTransferOption {
    source: FluidStoreId,
    destination: FluidStoreId,
    route: PlayerFluidTransferRoute,
    requested: Volume,
    source_after: Option<FluidContents>,
    destination_after: Option<FluidContents>,
    blocker: Option<FluidTransferError>,
}

impl PlayerFluidTransferOption {
    #[must_use]
    pub const fn source(&self) -> FluidStoreId {
        self.source
    }

    #[must_use]
    pub const fn destination(&self) -> FluidStoreId {
        self.destination
    }

    #[must_use]
    pub const fn route(&self) -> PlayerFluidTransferRoute {
        self.route
    }

    #[must_use]
    pub const fn requested(&self) -> Volume {
        self.requested
    }

    #[must_use]
    pub const fn source_after(&self) -> Option<FluidContents> {
        self.source_after
    }

    #[must_use]
    pub const fn destination_after(&self) -> Option<FluidContents> {
        self.destination_after
    }

    #[must_use]
    pub const fn blocker(&self) -> Option<&FluidTransferError> {
        self.blocker.as_ref()
    }

    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.blocker.is_none()
    }
}

/// Discover nonempty local sources and reachable lower vessels and springs.
/// Adjacent terraces and bounded constructed channels require the carried jar;
/// other remote custody is not enumerated.
pub fn player_fluid_transfer_routes(
    registries: &Registries,
    state: &AppState,
) -> Result<Vec<PlayerFluidRoute>, FluidTransferError> {
    validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => FluidTransferError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => FluidTransferError::PlayerDead,
    })?;
    let position = state
        .logistics()
        .player()
        .expect("validated player exists")
        .position();
    let below = position
        .y()
        .checked_sub(1)
        .map(|y| VoxelCoord::new(position.x(), y, position.z()));
    let mut destinations = state
        .available_local_fluid_stores()
        .map(|store| (store.id(), PlayerFluidTransferRoute::SameVoxel))
        .chain(below.into_iter().flat_map(|below| {
            state
                .logistics()
                .fluid_stores_at(below)
                .map(|store| (store, PlayerFluidTransferRoute::OneVoxelDown))
        }))
        .collect::<Vec<_>>();
    let carried = state.logistics().carried_water_jar();
    if let (Some(source), Some(below)) = (carried, below) {
        append_terrace_destinations(registries, state, source, below, &mut destinations);
        destinations.extend(
            super::channel::channel_destinations(registries, state, position)
                .into_iter()
                .map(|store| (store, PlayerFluidTransferRoute::ChannelDown)),
        );
    }
    destinations.sort_unstable_by_key(|(store, _)| *store);
    let mut routes = Vec::new();
    for source in state
        .available_local_fluid_stores()
        .filter(|s| s.contents().is_some())
    {
        for &(destination, route) in &destinations {
            if source.id() != destination
                && (!matches!(
                    route,
                    PlayerFluidTransferRoute::AdjacentTerraceDown
                        | PlayerFluidTransferRoute::ChannelDown
                ) || carried == Some(source.id()))
            {
                routes.push(PlayerFluidRoute {
                    source: source.id(),
                    destination,
                    route,
                });
            }
        }
    }
    if let Some(jar) = carried {
        for &(source, route) in &destinations {
            if route == PlayerFluidTransferRoute::AdjacentTerraceDown
                && state.fluid().is_natural_spring(source)
                && state
                    .fluid()
                    .get_store(source)
                    .is_some_and(|s| s.contents().is_some())
            {
                routes.push(PlayerFluidRoute {
                    source,
                    destination: jar,
                    route: PlayerFluidTransferRoute::AdjacentTerraceScoop,
                });
            }
        }
    }
    Ok(routes)
}

fn append_terrace_destinations(
    registries: &Registries,
    state: &AppState,
    source: FluidStoreId,
    below: VoxelCoord,
    destinations: &mut Vec<(FluidStoreId, PlayerFluidTransferRoute)>,
) {
    for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
        let (Some(x), Some(z)) = (below.x().checked_add(dx), below.z().checked_add(dz)) else {
            continue;
        };
        for destination in state
            .logistics()
            .fluid_stores_at(VoxelCoord::new(x, below.y(), z))
        {
            if validate_terrace_path(registries, state, source, destination).is_ok() {
                destinations.push((destination, PlayerFluidTransferRoute::AdjacentTerraceDown));
            }
        }
    }
}

/// Lists actual local/downhill transfers for the specified *exact* volume.
/// Exact-temperature arithmetic may admit one volume and reject a neighbor;
/// the executing caller must revalidate the observed choice.
pub fn player_fluid_transfer_options(
    registries: &Registries,
    state: &AppState,
    requested: Volume,
) -> Result<Vec<PlayerFluidTransferOption>, FluidTransferError> {
    let routes = player_fluid_transfer_routes(registries, state)?;
    if requested.is_zero() {
        return Err(FluidTransferError::ZeroVolume);
    }
    Ok(routes
        .into_iter()
        .map(|route| {
            let (source_after, destination_after, blocker) =
                match route.validate(registries, state, Some(requested)) {
                    Ok(validated) => (
                        validated.after_source,
                        Some(validated.after_destination),
                        None,
                    ),
                    Err(error) => (None, None, Some(error)),
                };
            PlayerFluidTransferOption {
                source: route.source,
                destination: route.destination,
                route: route.route,
                requested,
                source_after,
                destination_after,
                blocker,
            }
        })
        .collect())
}

/// Turns one observed choice into a current revision-bound transfer token.
///
/// Revalidation must not silently execute a resulting volume or temperature
/// different from the one shown to the player. A previously blocked choice
/// also requires a fresh observation before it can be executed after the
/// blocker disappears. Every physical rule remains in the canonical transfer
/// validators; this is only a consistency check on their predicted outcome.
pub fn validate_player_fluid_transfer_option(
    registries: &Registries,
    state: &AppState,
    option: &PlayerFluidTransferOption,
) -> Result<ValidatedFluidTransfer, FluidTransferError> {
    let validated = PlayerFluidRoute {
        source: option.source,
        destination: option.destination,
        route: option.route,
    }
    .validate(registries, state, Some(option.requested))?;
    if option.blocker.is_some()
        || option.source_after != validated.after_source
        || option.destination_after != Some(validated.after_destination)
    {
        return Err(FluidTransferError::ObservedOutcomeChanged {
            source: option.source,
            destination: option.destination,
        });
    }
    Ok(validated)
}
