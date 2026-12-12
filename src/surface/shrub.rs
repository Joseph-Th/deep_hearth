//! Deliberate local movement of harvested shrubs and fungal colonies, preserving seeded provenance and live biomass.

use std::error::Error;
use std::fmt::{Display, Formatter};

use crate::content::{
    MATERIAL_BERRIES, MATERIAL_EDIBLE_FUNGI, MATERIAL_WILD_NUTS, MATERIAL_WILD_TUBERS,
};
use crate::core::state::AppState;
use crate::core::time::{ControlTick, SimulationTick};
use crate::material::CommodityKey;
use crate::player::{PlayerActionGuard, PlayerActionValidationError, validate_player_action};
use crate::registry::Registries;
use crate::spatial::{CubeFace, HorizontalVelocity, VoxelCoord};

use super::{SurfaceResourceId, SurfaceResourceLifecycle, SurfaceResourceRecord};

const FACES: [CubeFace; 4] = [
    CubeFace::North,
    CubeFace::South,
    CubeFace::East,
    CubeFace::West,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShrubTransplantError {
    PlayerNotAdmitted,
    PlayerDead,
    PlayerBusy,
    PreparedStrike,
    PlayerMoving,
    NeedGround,
    OutOfReach,
    NoLivingShrub,
    HarvestFirst,
    DestinationBlocked,
    RevisionExhausted,
    StaleAction,
}

impl Display for ShrubTransplantError {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::PlayerNotAdmitted | Self::PlayerDead => "a living admitted player is required",
            Self::PlayerBusy => "finish current work first",
            Self::PreparedStrike => "cancel the prepared strike first",
            Self::PlayerMoving => "stop moving before transplanting",
            Self::NeedGround => "stand on fixed ground",
            Self::OutOfReach => "source must be here or beside you; destination must be beside you within one metre of your footing",
            Self::NoLivingShrub => "no living shrub, tuber patch or fungal colony at the local source",
            Self::HarvestFirst => "gather the remaining ripe crop before transplanting",
            Self::DestinationBlocked => "destination needs clear, unoccupied rootable soil",
            Self::RevisionExhausted => "surface owner cannot reserve another change",
            Self::StaleAction => "plant or player conditions changed; inspect again",
        })
    }
}
impl Error for ShrubTransplantError {}

fn shrub(record: &SurfaceResourceRecord) -> bool {
    record.rooted_biomass_occupies_site()
        && (record.is_planted_annual()
            || matches!(
                record.commodity().material(),
                MATERIAL_BERRIES
                    | MATERIAL_WILD_NUTS
                    | MATERIAL_EDIBLE_FUNGI
                    | MATERIAL_WILD_TUBERS
            ))
}

fn at(state: &AppState, position: VoxelCoord) -> Option<&SurfaceResourceRecord> {
    state
        .surface()
        .perennial_resources_at(position)
        .find(|record| shrub(record))
}

fn horizontal_distance(from: VoxelCoord, to: VoxelCoord) -> Option<u64> {
    from.x()
        .abs_diff(to.x())
        .checked_add(from.z().abs_diff(to.z()))
}

fn beside(player: VoxelCoord, target: VoxelCoord) -> bool {
    horizontal_distance(player, target) == Some(1) && player.y().abs_diff(target.y()) <= 1
}

/// Historical root displacement must fit a single local reach from some
/// standing cell. One cardinal step can change height by one metre; two
/// cardinal steps across the actor can change height by at most two.
pub(super) fn is_local_shrub_step(from: VoxelCoord, to: VoxelCoord) -> bool {
    match horizontal_distance(from, to) {
        Some(distance @ (1 | 2)) => from.y().abs_diff(to.y()) <= distance,
        _ => false,
    }
}

pub(super) fn adjacent_sites(player: VoxelCoord) -> impl Iterator<Item = VoxelCoord> {
    FACES
        .into_iter()
        .filter_map(move |face| face.adjacent_voxel(player))
        .flat_map(|site| {
            [0, -1, 1].into_iter().filter_map(move |dy| {
                site.y()
                    .checked_add(dy)
                    .map(|y| VoxelCoord::new(site.x(), y, site.z()))
            })
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Snapshot {
    control: ControlTick,
    surface: u64,
    world: u64,
    logistics: u64,
    work: u64,
    combat: u64,
    structure: u64,
    inventory: u64,
}

impl Snapshot {
    fn capture(state: &AppState) -> Self {
        Self {
            control: state.control_tick(),
            surface: state.surface().revision(),
            world: state.world().revision(),
            logistics: state.logistics().revision(),
            work: state.player_work().revision(),
            combat: state.combat().revision(),
            structure: state.structures().revision(),
            inventory: state.inventory().revision(),
        }
    }
}

#[must_use]
pub struct ValidatedShrubTransplant {
    source: SurfaceResourceId,
    commodity: CommodityKey,
    from: VoxelCoord,
    to: VoxelCoord,
    expected: Snapshot,
    guard: PlayerActionGuard,
}

impl ValidatedShrubTransplant {
    #[must_use]
    pub const fn commodity(&self) -> CommodityKey {
        self.commodity
    }

    pub fn commit(
        self,
        registries: &Registries,
        state: &mut AppState,
    ) -> Result<(), ShrubTransplantError> {
        if self.expected != Snapshot::capture(state) || self.guard.precheck(state).is_err() {
            return Err(ShrubTransplantError::StaleAction);
        }
        let current = validate_transplant_shrub(registries, state, self.from, self.to)
            .map_err(|_| ShrubTransplantError::StaleAction)?;
        if current.source != self.source {
            return Err(ShrubTransplantError::StaleAction);
        }
        let tick = state.tick();
        state.surface_state_mut().apply_shrub_transplant(
            self.source,
            self.from,
            self.to,
            tick,
            self.expected.surface + 1,
        );
        Ok(())
    }
}

pub fn validate_transplant_shrub(
    registries: &Registries,
    state: &AppState,
    from: VoxelCoord,
    to: VoxelCoord,
) -> Result<ValidatedShrubTransplant, ShrubTransplantError> {
    let guard = validate_player_action(state).map_err(|error| match error {
        PlayerActionValidationError::PlayerNotAdmitted => ShrubTransplantError::PlayerNotAdmitted,
        PlayerActionValidationError::PlayerDead => ShrubTransplantError::PlayerDead,
    })?;
    if state.player_work().active().is_some() || state.logistics().has_pending_direct_action() {
        return Err(ShrubTransplantError::PlayerBusy);
    }
    if state.combat().has_prepared_strike() {
        return Err(ShrubTransplantError::PreparedStrike);
    }
    let player = state.logistics().player().expect("admitted player");
    if !crate::logistics::player_body_is_grounded(registries, state) {
        return Err(ShrubTransplantError::NeedGround);
    }
    if player.body().horizontal_velocity() != HorizontalVelocity::ZERO
        || player.body().vertical_velocity().nanometers_per_second() != 0
    {
        return Err(ShrubTransplantError::PlayerMoving);
    }
    if !is_local_shrub_step(from, to)
        || (player.position() != from && !beside(player.position(), from))
        || !beside(player.position(), to)
    {
        return Err(ShrubTransplantError::OutOfReach);
    }
    let plant = at(state, from).ok_or(ShrubTransplantError::NoLivingShrub)?;
    if plant.is_planted_annual() {
        return Err(ShrubTransplantError::NoLivingShrub);
    }
    if plant.lifecycle() != SurfaceResourceLifecycle::Depleted {
        return Err(ShrubTransplantError::HarvestFirst);
    }
    if !crate::world::rooted_transplant_destination_clear(registries, state, to) {
        return Err(ShrubTransplantError::DestinationBlocked);
    }
    if !state.can_spend_surface_revisions(1) {
        return Err(ShrubTransplantError::RevisionExhausted);
    }
    Ok(ValidatedShrubTransplant {
        source: plant.id(),
        commodity: plant.commodity(),
        from,
        to,
        expected: Snapshot::capture(state),
        guard,
    })
}

/// Immediate adjacent transplant choices. No subterranean biomass amounts are exposed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerShrubOption {
    source: SurfaceResourceId,
    pub from: VoxelCoord,
    pub to: VoxelCoord,
    pub commodity: CommodityKey,
    pub blocker: Option<ShrubTransplantError>,
    /// Observed source and destination soil conditions, only for an admissible move.
    pub sites: Option<(
        crate::world::ForageSiteConditions,
        crate::world::ForageSiteConditions,
    )>,
}

pub fn player_shrub_options(registries: &Registries, state: &AppState) -> Vec<PlayerShrubOption> {
    let Some(player) = state.player_observation_position() else {
        return Vec::new();
    };
    let neighbors: Vec<_> = adjacent_sites(player).collect();
    // Keep ordinary same-level choices and their blockers. Only add raised
    // or lowered destinations when there is actually standing space over soil.
    let destinations = neighbors
        .iter()
        .copied()
        .filter(|site| {
            site.y() == player.y()
                || (state.world().has_rootable_soil_floor(*site)
                    && state
                        .world()
                        .has_standing_clearance(registries.world(), *site))
        })
        .collect::<Vec<_>>();
    let mut result = Vec::new();
    for from in std::iter::once(player).chain(neighbors.iter().copied()) {
        let Some(plant) = at(state, from) else {
            continue;
        };
        if plant.is_planted_annual() {
            continue;
        }
        for &to in &destinations {
            if !is_local_shrub_step(from, to) {
                continue;
            }
            result.push(PlayerShrubOption {
                source: plant.id(),
                from,
                to,
                commodity: plant.commodity(),
                blocker: validate_transplant_shrub(registries, state, from, to).err(),
                sites: None,
            });
        }
    }
    let sites = crate::world::assess_forage_sites(
        registries,
        state,
        result
            .iter()
            .filter(|option| option.blocker.is_none())
            .flat_map(|option| [option.from, option.to])
            .collect::<std::collections::BTreeSet<_>>(),
    );
    for option in &mut result {
        if option.blocker.is_none() {
            option.sites = sites
                .get(&option.from)
                .zip(sites.get(&option.to))
                .map(|(from, to)| (*from, *to));
        }
    }
    result
}

/// Revalidate a projected row without redirecting it to a different plant.
pub fn validate_player_shrub_option(
    registries: &Registries,
    state: &AppState,
    option: PlayerShrubOption,
) -> Result<ValidatedShrubTransplant, ShrubTransplantError> {
    let plan = validate_transplant_shrub(registries, state, option.from, option.to)?;
    if option.blocker.is_some() || plan.source != option.source {
        return Err(ShrubTransplantError::StaleAction);
    }
    Ok(plan)
}

/// Read-only local orchard observation. Recovery state is evaluated by the same
/// ecology gate as the actual seasonal cycle; it is not a guaranteed harvest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerShrubPlot {
    pub resource: SurfaceResourceId,
    pub position: VoxelCoord,
    pub commodity: CommodityKey,
    pub ripe: bool,
    pub growth: Option<crate::world::ForageGrowthBlocker>,
    /// Current-conditions yield; the catalog also estimates recovering plots.
    pub forecast: Option<crate::world::ForageCropForecast>,
    pub transplanted_at: Option<SimulationTick>,
}

impl PlayerShrubPlot {
    /// A recovery timer or presently viable dormant crop is worth watching.
    /// A changed climate, soil or other growth blocker requires reassessment.
    pub fn can_watch(self) -> bool {
        !self.ripe
            && matches!(
                self.growth,
                None | Some(crate::world::ForageGrowthBlocker::Recovery { .. })
            )
    }
}

fn project_plot(
    registries: &Registries,
    state: &AppState,
    plant: &SurfaceResourceRecord,
    catalog: bool,
) -> PlayerShrubPlot {
    let ripe = plant.lifecycle() == SurfaceResourceLifecycle::Available;
    let assessment = (!ripe).then(|| crate::world::assess_forage_growth(registries, state, plant));
    let growth = assessment.and_then(Result::err);
    let forecast = assessment.and_then(Result::ok).or_else(|| {
        if catalog
            && matches!(
                growth,
                Some(crate::world::ForageGrowthBlocker::Recovery { .. })
            )
        {
            crate::world::assess_recovering_forage_yield(registries, state, plant)
        } else {
            None
        }
    });
    PlayerShrubPlot {
        resource: plant.id(),
        position: plant.position(),
        commodity: plant.commodity(),
        ripe,
        growth,
        forecast,
        transplanted_at: plant.last_shrub_transplant_at(),
    }
}

pub fn player_shrub_plots(registries: &Registries, state: &AppState) -> Vec<PlayerShrubPlot> {
    let Some(player) = state.player_observation_position() else {
        return Vec::new();
    };
    std::iter::once(player)
        .chain(adjacent_sites(player))
        .filter_map(|position| at(state, position))
        .map(|plant| project_plot(registries, state, plant, true))
        .collect()
}

/// Reobserve the same local living plant, never a replacement at its old site
/// or the original plant after it has been moved elsewhere. Frequent watch
/// observations omit the catalog's conditional recovery yield estimate.
pub fn player_shrub_plot(
    registries: &Registries,
    state: &AppState,
    resource: SurfaceResourceId,
    position: VoxelCoord,
) -> Option<PlayerShrubPlot> {
    let player = state.player_observation_position()?;
    if player != position && !adjacent_sites(player).any(|site| site == position) {
        return None;
    }
    let plant = at(state, position)?;
    (plant.id() == resource).then(|| project_plot(registries, state, plant, false))
}
