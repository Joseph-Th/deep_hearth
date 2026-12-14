//! Bounded, deliberate cardinal travel using ordinary sampled body controls.
//! It follows only the next publicly observable foothold, never a remote route.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::{Session, view};
use deep_hearth::content::{FORM_LOG, FORM_ORE, MATERIAL_COPPER, MATERIAL_WOOD};
use deep_hearth::fluid::FluidStoreId;
use deep_hearth::geology::visible_weathered_copper_sites;
use deep_hearth::logistics::{
    HorizontalControlInput, MAX_LEDGE_CLIMB_METERS, PlayerControlInput, player_body_is_grounded,
    project_player_climb_target, project_player_descent_approach, project_player_jump_rise_bound,
    project_player_level_approach, project_player_standing_space,
};
use deep_hearth::material::CommodityKey;
use deep_hearth::simulation::PlayerDirectControlInput;
use deep_hearth::spatial::{HorizontalVelocity, VerticalVelocity, VoxelCoord, WorldPoint};
use deep_hearth::surface::{AdjacentSurfaceResource, available_visible_surface_landmarks};
use deep_hearth::survival::Vitality;
use deep_hearth::world::{
    ForageScentKind, assess_player_forage_scents, assess_player_local_natural_spring,
    available_visible_dry_spring_basins, available_visible_generated_trees,
    available_visible_generated_water, available_visible_mineral_faces,
    available_visible_water_landmarks,
};

const CENTER_TOLERANCE: i64 = 30_000_000;
const STEP_TICK_LIMIT: u64 = 240;
// Long-range landmarks inform route choice in 'look'. Interrupt a moving
// player only for discoveries near enough to act on without a major detour.
const DISCOVERY_ATTENTION_RADIUS: u64 = 12;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::text_play) enum TrekTerrain {
    Ordinary,
    Rugged,
    Descent,
}

fn route_command(legs: &[(&str, u128)]) -> String {
    let mut command = String::from("trek via");
    for (direction, cells) in legs {
        let _ = write!(command, " {direction} {cells}");
    }
    command.push_str(" rugged");
    command
}

/// Reverse the player's chosen horizontal legs without assessing unseen terrain.
fn reverse_trek_command(path: &[PlayerControlInput]) -> Option<String> {
    let mut legs = Vec::<(&str, u128)>::new();
    for movement in path.iter().rev() {
        let horizontal = movement.horizontal();
        let direction = match (horizontal.x_ppm().signum(), horizontal.z_ppm().signum()) {
            (1, 0) => "w",
            (-1, 0) => "e",
            (0, 1) => "n",
            (0, -1) => "s",
            _ => return None,
        };
        if let Some((previous, cells)) = legs.last_mut()
            && *previous == direction
        {
            *cells += 1;
        } else {
            legs.push((direction, 1));
        }
    }
    (!legs.is_empty()).then(|| route_command(&legs))
}

/// Coordinate arithmetic only: do not generate terrain or inspect a remote destination.
fn coordinate_route(origin: VoxelCoord, target: VoxelCoord) -> String {
    let dx = i128::from(target.x()) - i128::from(origin.x());
    let dy = i128::from(target.y()) - i128::from(origin.y());
    let dz = i128::from(target.z()) - i128::from(origin.z());
    let mut legs = Vec::new();
    if dx != 0 {
        legs.push((if dx > 0 { "e" } else { "w" }, dx.unsigned_abs()));
    }
    if dz != 0 {
        legs.push((if dz > 0 { "s" } else { "n" }, dz.unsigned_abs()));
    }
    let distance = dx.unsigned_abs() + dz.unsigned_abs();
    let mut out = format!(
        "Recorded destination: ({},{},{}) | {distance} horizontal cells | elevation difference {dy:+} m.\n",
        target.x(),
        target.y(),
        target.z()
    );
    if legs.is_empty() {
        out.push_str("Already in the destination column. Check actual elevation and footing.\n");
    } else if distance > 32 {
        let _ = writeln!(
            out,
            "Displacement: {dx:+} east, {dz:+} south. Beyond the 32-cell trek limit; choose an intermediate destination."
        );
    } else {
        let _ = writeln!(out, "Possible cardinal route: {}", route_command(&legs));
        if legs.len() > 1 {
            legs.reverse();
            let _ = writeln!(out, "Alternate leg order: {}", route_command(&legs));
        }
    }
    out.push_str("Coordinate arithmetic only; no terrain, access, or elevation guarantee. Recheck footing and position during travel.\n");
    out
}

#[derive(PartialEq, Eq)]
pub(in crate::text_play) enum TrekAttention {
    Discoveries,
    Steady,
    Prospecting,
    WaterSearch,
    BasinSearch,
    SpringSearch,
    QuarrySearch,
    ForageSearch,
    ResourceSearch(BTreeSet<CommodityKey>),
}

enum LegResult {
    Arrived,
    Interrupted,
    Blocked,
}

pub(in crate::text_play) struct TrekReport {
    pub(in crate::text_play) output: String,
    pub(in crate::text_play) arrived: bool,
    // None means an unsettled maneuver or a descent beyond the climb limit.
    reversible_prefix: Option<usize>,
}

struct TravelDiscoveries {
    observer: Option<VoxelCoord>,
    resources: BTreeSet<(VoxelCoord, CommodityKey)>,
    water: BTreeSet<(VoxelCoord, FluidStoreId)>,
    copper: BTreeSet<VoxelCoord>,
    minerals: BTreeSet<(VoxelCoord, CommodityKey)>,
    scents: BTreeSet<ForageScentKind>,
}

impl TravelDiscoveries {
    fn capture(session: &Session) -> Self {
        let (registries, state) = (&session.registries, &session.state);
        // Remember every already visible landmark, even outside the attention radius.
        // Otherwise approaching a known distant site would masquerade as discovering it.
        let resources = visible_resource_sites(session).collect();
        let water = visible_water_sites(session);
        Self {
            observer: state.logistics().player().map(|player| player.position()),
            resources,
            water,
            copper: visible_weathered_copper_sites(registries, state)
                .into_iter()
                .collect(),
            minerals: visible_mineral_sites(session),
            scents: visible_forage_scents(session),
        }
    }

    fn close_to(&self, site: VoxelCoord) -> bool {
        self.observer.is_some_and(|at| {
            // The player travels cardinally. A diagonal sighting inside the
            // visibility square can still require a long off-route detour.
            let east_west = at.x().abs_diff(site.x());
            east_west <= DISCOVERY_ATTENTION_RADIUS
                && at.z().abs_diff(site.z()) <= DISCOVERY_ATTENTION_RADIUS - east_west
        })
    }

    fn attention(&self, next: &Self) -> Option<&'static str> {
        if next
            .resources
            .iter()
            .any(|site| next.close_to(site.0) && !self.resources.contains(site))
        {
            Some("A new loose resource is visible.")
        } else if next
            .water
            .iter()
            .any(|site| next.close_to(site.0) && !self.water.contains(site))
        {
            Some("A new water source is visible.")
        } else if next
            .copper
            .iter()
            .any(|site| next.close_to(*site) && !self.copper.contains(site))
        {
            Some("Newly visible copper-stained rock.")
        } else if next
            .minerals
            .iter()
            .any(|site| next.close_to(site.0) && !self.minerals.contains(site))
        {
            Some("A new mineral face is visible.")
        } else if !next.scents.is_subset(&self.scents) {
            Some("A new forage scent is noticeable.")
        } else {
            None
        }
    }

    /// A landmark that leaves sight remains known for this trek. Only scents
    /// describe a changing present-tense observation and may become new again
    /// after the wind stops carrying them.
    fn observe(&mut self, next: Self) -> Option<&'static str> {
        let attention = self.attention(&next);
        self.observer = next.observer;
        self.resources.extend(next.resources);
        self.water.extend(next.water);
        self.copper.extend(next.copper);
        self.minerals.extend(next.minerals);
        self.scents = next.scents;
        attention
    }
}

fn visible_resource_sites(
    session: &Session,
) -> impl Iterator<Item = (VoxelCoord, CommodityKey)> + '_ {
    let (registries, state) = (&session.registries, &session.state);
    AdjacentSurfaceResource::visible_in_generated_world(registries, state)
        .map(|site| (site.position(), site.commodity()))
        .chain(
            available_visible_surface_landmarks(registries, state)
                .into_iter()
                .map(|site| (site.position(), site.commodity())),
        )
}

fn matching_resource_sites(
    session: &Session,
    commodities: &BTreeSet<CommodityKey>,
) -> BTreeSet<(VoxelCoord, CommodityKey)> {
    let mut sites: BTreeSet<_> = visible_resource_sites(session)
        .filter(|(_, commodity)| commodities.contains(commodity))
        .collect();
    let copper_ore = CommodityKey::new(MATERIAL_COPPER, FORM_ORE);
    if commodities.contains(&copper_ore) {
        // The observation is only a stained-rock clue, not an assay or a
        // loose gathering option. Keep matching independent of acquisition.
        sites.extend(
            visible_weathered_copper_sites(&session.registries, &session.state)
                .into_iter()
                .map(|position| (position, copper_ore)),
        );
    }
    if commodities
        .iter()
        .any(|commodity| commodity.form() == FORM_ORE)
    {
        sites.extend(
            visible_mineral_sites(session)
                .into_iter()
                .filter(|(_, commodity)| commodities.contains(commodity)),
        );
    }
    sites
}

fn matching_sight_name(session: &Session, site: VoxelCoord, commodity: CommodityKey) -> &str {
    if commodity == CommodityKey::new(MATERIAL_COPPER, FORM_ORE)
        && visible_weathered_copper_sites(&session.registries, &session.state).contains(&site)
    {
        "copper-stained weathered rock"
    } else {
        view::name(&session.registries, commodity)
    }
}

// Standing timber is a clue to a distinct acquisition route, not a loose
// parcel. Juveniles are transplant opportunities, not mature timber sources.
fn matching_tree_sites(
    session: &Session,
    commodities: &BTreeSet<CommodityKey>,
) -> BTreeSet<VoxelCoord> {
    if !commodities.contains(&CommodityKey::new(MATERIAL_WOOD, FORM_LOG)) {
        return BTreeSet::new();
    }
    available_visible_generated_trees(&session.registries, &session.state)
        .filter(|tree| !tree.is_juvenile())
        .map(|tree| tree.root())
        .collect()
}

fn visible_mineral_sites(session: &Session) -> BTreeSet<(VoxelCoord, CommodityKey)> {
    available_visible_mineral_faces(&session.registries, &session.state)
        .into_iter()
        .collect()
}

fn visible_forage_scents(session: &Session) -> BTreeSet<ForageScentKind> {
    assess_player_forage_scents(&session.registries, &session.state)
        .into_iter()
        .map(|scent| scent.kind())
        .collect()
}

/// Visible food-type material is a clue, not a freshness or intake assessment.
fn visible_food_sites(session: &Session) -> BTreeSet<(VoxelCoord, CommodityKey)> {
    visible_resource_sites(session)
        .filter(|(_, commodity)| session.registries.survival().get_food(*commodity).is_some())
        .collect()
}

struct ForageWatch {
    sites: BTreeSet<(VoxelCoord, CommodityKey)>,
    scents: BTreeSet<ForageScentKind>,
}

impl ForageWatch {
    fn capture(session: &Session) -> Self {
        Self {
            sites: visible_food_sites(session),
            scents: visible_forage_scents(session),
        }
    }

    fn observe(&mut self, next: Self) -> Option<&'static str> {
        let new_site = !next.sites.is_subset(&self.sites);
        let new_scent = !next.scents.is_subset(&self.scents);
        self.sites.extend(next.sites);
        self.scents = next.scents;
        if new_site {
            Some("A new food source is visible.")
        } else if new_scent {
            Some("A new forage scent is noticeable.")
        } else {
            None
        }
    }
}

/// The sight owner excludes empty basins and does not disclose remote volume.
fn visible_water_sites(session: &Session) -> BTreeSet<(VoxelCoord, FluidStoreId)> {
    let (registries, state) = (&session.registries, &session.state);
    available_visible_generated_water(registries, state)
        .into_iter()
        .chain(available_visible_water_landmarks(registries, state))
        .map(|source| (source.position(), source.store()))
        .collect()
}

/// Dry basin geometry is a clue for potential recharge, not a water supply.
/// Include the local basin so arriving at it cannot erase a valid observation.
fn visible_dry_basins(session: &Session) -> BTreeSet<VoxelCoord> {
    let (registries, state) = (&session.registries, &session.state);
    let mut sites: BTreeSet<_> = available_visible_dry_spring_basins(registries, state)
        .into_iter()
        .collect();
    if assess_player_local_natural_spring(state).is_some_and(|volume| volume.is_zero()) {
        sites.extend(session.player_position());
    }
    sites
}

/// Natural spring geometry is visible in either water state. A change of
/// water level at a known site is not a new landmark discovery.
fn visible_spring_sites(session: &Session) -> BTreeMap<VoxelCoord, bool> {
    let mut sites: BTreeMap<_, _> = visible_dry_basins(session)
        .into_iter()
        .map(|position| (position, false))
        .collect();
    sites.extend(
        available_visible_generated_water(&session.registries, &session.state)
            .into_iter()
            .chain(available_visible_water_landmarks(
                &session.registries,
                &session.state,
            ))
            .filter(|source| source.is_natural_spring())
            .map(|source| (source.position(), true)),
    );
    if let Some(volume) = assess_player_local_natural_spring(&session.state)
        && let Ok(position) = session.player_position()
    {
        sites.insert(position, !volume.is_zero());
    }
    sites
}

struct SpringWatch {
    known: BTreeSet<VoxelCoord>,
}

impl SpringWatch {
    fn capture(session: &Session) -> Self {
        Self {
            known: visible_spring_sites(session).into_keys().collect(),
        }
    }

    fn observe(&mut self, session: &Session) -> Option<String> {
        let visible = visible_spring_sites(session);
        let new = visible
            .iter()
            .find(|entry| !self.known.contains(entry.0))
            .map(|(&position, &wet)| (position, wet));
        self.known.extend(visible.into_keys());
        new.map(|(position, wet)| {
            let detail = if wet {
                "standing water; inspect 'drink' when there"
            } else {
                "dry basin; recharge is not guaranteed"
            };
            format!(
                "A new natural spring is visible at {} ({detail}).",
                view::pos(position)
            )
        })
    }
}

fn spring_arrival_guidance(session: &Session) -> Option<&'static str> {
    assess_player_local_natural_spring(&session.state).map(|volume| {
        if volume.is_zero() {
            "A dry spring basin is at your destination; inspect 'water' for possible recharge. No standing water is available."
        } else {
            "A natural spring is at your destination; inspect 'drink' or 'water' for local options."
        }
    })
}

enum DiscoveryWatch {
    All(TravelDiscoveries),
    Prospecting {
        copper: BTreeSet<VoxelCoord>,
        minerals: BTreeSet<(VoxelCoord, CommodityKey)>,
    },
    Water(BTreeSet<(VoxelCoord, FluidStoreId)>),
    Basin(BTreeSet<VoxelCoord>),
    Spring(SpringWatch),
    Quarry,
    Forage(ForageWatch),
    Resource {
        commodities: BTreeSet<CommodityKey>,
        known: BTreeSet<(VoxelCoord, CommodityKey)>,
        trees: BTreeSet<VoxelCoord>,
    },
    None,
}

impl DiscoveryWatch {
    fn capture(session: &Session, attention: TrekAttention) -> Self {
        match attention {
            TrekAttention::Discoveries => Self::All(TravelDiscoveries::capture(session)),
            TrekAttention::Steady => Self::None,
            TrekAttention::WaterSearch => Self::Water(visible_water_sites(session)),
            TrekAttention::BasinSearch => Self::Basin(visible_dry_basins(session)),
            TrekAttention::SpringSearch => Self::Spring(SpringWatch::capture(session)),
            TrekAttention::QuarrySearch => Self::Quarry,
            TrekAttention::ForageSearch => Self::Forage(ForageWatch::capture(session)),
            TrekAttention::ResourceSearch(commodities) => {
                let known = matching_resource_sites(session, &commodities);
                let trees = matching_tree_sites(session, &commodities);
                Self::Resource {
                    commodities,
                    known,
                    trees,
                }
            }
            TrekAttention::Prospecting => Self::Prospecting {
                copper: visible_weathered_copper_sites(&session.registries, &session.state)
                    .into_iter()
                    .collect(),
                minerals: visible_mineral_sites(session),
            },
        }
    }

    fn no_discovery_message(&self) -> Option<&'static str> {
        match self {
            Self::Prospecting { .. } => Some(
                "Prospecting search complete: no newly visible copper clue or mineral face along the sampled route.",
            ),
            Self::Water(_) => Some(
                "Water search complete: no newly visible water source along the sampled route.",
            ),
            Self::Basin(_) => Some(
                "Dry basin search complete: no newly visible dry spring basin along the sampled route.",
            ),
            Self::Spring(_) => Some(
                "Spring search complete: no newly visible natural spring (wet or dry) along the sampled route.",
            ),
            Self::Quarry => Some(
                "Quarry search complete: no exposed quarry rock visible along the sampled route.",
            ),
            Self::Forage(_) => Some(
                "Forage search complete: no newly visible food source or new forage scent along the sampled route.",
            ),
            Self::Resource { .. } => Some(
                "Material search complete: no newly visible matching resource or felling opportunity along the sampled route.",
            ),
            Self::All(_) | Self::None => None,
        }
    }

    // Reaching an already visible source is useful progress, not a discovery.
    // Consult current sight at the destination, not historical availability.
    fn arrival_guidance(&self, session: &Session, target: VoxelCoord) -> Option<&'static str> {
        match self {
            Self::Water(_)
                if visible_water_sites(session)
                    .iter()
                    .any(|site| site.0 == target) =>
            {
                Some("A water landmark is at your destination; inspect 'drink' for local options.")
            }
            Self::Basin(_) if visible_dry_basins(session).contains(&target) => Some(
                "A dry spring basin is at your destination; inspect 'water' for possible recharge. No standing water is available.",
            ),
            Self::Spring(_) => spring_arrival_guidance(session),
            Self::Forage(_)
                if visible_food_sites(session)
                    .iter()
                    .any(|site| site.0 == target) =>
            {
                Some("A food landmark is at your destination; inspect 'gather' for local options.")
            }
            Self::Resource { commodities, .. }
                if visible_resource_sites(session).any(|(site, commodity)| {
                    site == target && commodities.contains(&commodity)
                }) =>
            {
                Some(
                    "A matching resource is at your destination; inspect 'gather' for local options.",
                )
            }
            _ => None,
        }
    }

    fn observe(&mut self, session: &Session) -> Option<String> {
        match self {
            Self::All(history) => history.observe(TravelDiscoveries::capture(session)),
            Self::Prospecting { copper, minerals } => {
                let visible = visible_weathered_copper_sites(&session.registries, &session.state);
                let new_copper = visible.iter().any(|site| !copper.contains(site));
                copper.extend(visible);
                let visible = visible_mineral_sites(session);
                let new_mineral = !visible.is_subset(minerals);
                minerals.extend(visible);
                if new_copper {
                    Some("Newly visible copper-stained rock.")
                } else {
                    new_mineral.then_some("A new mineral face is visible.")
                }
            }
            Self::Water(known) => {
                let visible = visible_water_sites(session);
                let newly_visible = !visible.is_subset(known);
                known.extend(visible);
                newly_visible.then_some("A new water source is visible.")
            }
            Self::Basin(known) => {
                let visible = visible_dry_basins(session);
                let newly_visible = !visible.is_subset(known);
                known.extend(visible);
                newly_visible
                    .then_some("A new dry spring basin is visible; recharge is not guaranteed.")
            }
            Self::Spring(watch) => return watch.observe(session),
            Self::Quarry => {
                return deep_hearth::world::nearest_visible_quarry_face(&session.registries, &session.state)
                    .map(view::quarry_face_guidance);
            }
            Self::Forage(watch) => watch.observe(ForageWatch::capture(session)),
            Self::Resource {
                commodities,
                known,
                trees,
            } => {
                let visible = matching_resource_sites(session, commodities);
                let newly_visible = visible.difference(known).next().copied();
                known.extend(visible);
                let visible_trees = matching_tree_sites(session, commodities);
                let new_tree = visible_trees.difference(trees).next().copied();
                trees.extend(visible_trees);
                return if let Some(site) = new_tree {
                    Some(format!(
                        "A new mature tree is visible (timber felling). New tree at {}; inspect 'gear find adze' for the required tool.",
                        view::pos(site)
                    ))
                } else {
                    newly_visible.map(|(site, commodity)| {
                        format!(
                            "A new matching resource is visible. New matching sight: {} at {}.",
                            matching_sight_name(session, site, commodity),
                            view::pos(site)
                        )
                    })
                };
            }
            Self::None => None,
        }
        .map(str::to_owned)
    }
}

struct TravelObservations {
    residents: view::ResidentWatch,
    discoveries: DiscoveryWatch,
}

enum TravelAttention {
    Resident(&'static str),
    Discovery(String),
}

impl TravelObservations {
    fn capture(session: &Session, position: VoxelCoord, attention: TrekAttention) -> Self {
        Self {
            residents: view::ResidentWatch::capture(&session.registries, &session.state, position),
            discoveries: DiscoveryWatch::capture(session, attention),
        }
    }

    fn attention(&mut self, session: &Session, target: VoxelCoord) -> Option<TravelAttention> {
        if let Some(description) = self.residents.observe(view::ResidentWatch::capture(
            &session.registries,
            &session.state,
            target,
        )) {
            return Some(TravelAttention::Resident(description));
        }
        self.discoveries
            .observe(session)
            .map(TravelAttention::Discovery)
    }

    fn report_leg(
        &mut self,
        session: &Session,
        target: VoxelCoord,
        complete: bool,
        output: &mut String,
    ) -> bool {
        if let Some(attention) = self.attention(session, target) {
            report_travel_attention(output, complete, attention);
            return true;
        }
        if complete && let Some(message) = self.discoveries.no_discovery_message() {
            let _ = writeln!(
                output,
                "{message} Previously visible sites are not new discoveries; this does not establish absence beyond the sampled observations."
            );
            if let Some(guidance) = self.discoveries.arrival_guidance(session, target) {
                let _ = writeln!(output, "{guidance}");
            } else if let DiscoveryWatch::Resource { commodities, .. } = &self.discoveries {
                for &commodity in commodities {
                    crate::text_play::handbook::append_habitat_guidance(
                        output,
                        &session.registries,
                        commodity,
                    );
                    crate::text_play::handbook::append_mineral_guidance(
                        output,
                        &session.registries,
                        commodity,
                    );
                }
            }
        }
        false
    }
}

/// Convert a physical centering error to a bounded ordinary movement input.
fn centering_input(dx: i64, dz: i64, cap: i64) -> Result<HorizontalControlInput, String> {
    let component = |delta: i64| {
        if delta.abs() <= CENTER_TOLERANCE {
            0
        } else {
            (delta / 1_000).clamp(-cap, cap) as i32
        }
    };
    HorizontalControlInput::new(component(dx), component(dz)).map_err(|error| error.to_string())
}

fn report_travel_attention(output: &mut String, arrived: bool, attention: TravelAttention) {
    let description = match &attention {
        TravelAttention::Resident(description) => *description,
        TravelAttention::Discovery(description) => description.as_str(),
    };
    if arrived {
        let _ = writeln!(output, "Trek complete; arrival observation: {description}");
    } else {
        let _ = writeln!(output, "Trek stopped: {description}");
        match attention {
            TravelAttention::Resident(_) => output.push_str(
                "Check nearby residents before choosing your next move. 'steady' cannot suppress resident interruptions.\n",
            ),
            TravelAttention::Discovery(_) => output.push_str(
                "To continue toward a known destination, use 'trek DIRECTION CELLS [rugged] steady' (retain rugged if needed; still stops for physical hazards and residents).\n",
            ),
        }
    }
}

impl Session {
    /// Move toward the centre of the current grounded cell with sampled
    /// low-amplitude input. Never snap, teleport, or bypass the motion owner.
    pub(in crate::text_play) fn center_in_cell(&mut self) -> Result<String, String> {
        if self
            .state
            .survival()
            .player()
            .is_none_or(|player| player.vitality() == Vitality::ZERO)
        {
            return Err("a living admitted player is required to center".to_owned());
        }
        let origin = self.player_position()?;
        let body = self
            .state
            .logistics()
            .player()
            .ok_or("no player admitted")?
            .body();
        if self.state.player_work().active().is_some()
            || body.horizontal_velocity() != HorizontalVelocity::ZERO
            || body.vertical_velocity() != VerticalVelocity::ZERO
            || !player_body_is_grounded(&self.registries, &self.state)
        {
            return Err("finish work and settle movement before centering".to_owned());
        }
        let center = WorldPoint::centered_on_voxel_floor(origin)
            .ok_or("cell centre is outside the continuous world")?;
        if center.y_nanometers() != body.foot_position().y_nanometers()
            || !project_player_standing_space(&self.registries, &self.state, origin)
        {
            return Err("no grounded standing space at the centre of this cell".to_owned());
        }
        let initial = view::urgency(&self.registries, &self.state);
        let mut output = String::new();
        for _ in 0..STEP_TICK_LIMIT {
            let body = self
                .state
                .logistics()
                .player()
                .ok_or("no player admitted")?
                .body();
            let foot = body.foot_position();
            let dx = center.x_nanometers() - foot.x_nanometers();
            let dz = center.z_nanometers() - foot.z_nanometers();
            let settled = body.horizontal_velocity() == HorizontalVelocity::ZERO
                && body.vertical_velocity() == VerticalVelocity::ZERO
                && player_body_is_grounded(&self.registries, &self.state);
            if dx.abs() <= CENTER_TOLERANCE && dz.abs() <= CENTER_TOLERANCE && settled {
                output.push_str("Centred in the current cell (within 3 cm).\n");
                output.push_str(&view::look(&self.registries, &self.state, None));
                return Ok(output);
            }
            let horizontal = centering_input(dx, dz, 150_000)?;
            let input = PlayerDirectControlInput::new(PlayerControlInput::new(horizontal));
            let report = self.step(input, &mut output)?;
            if report.noteworthy
                || view::urgency(&self.registries, &self.state) != initial
                || self.player_position()? != origin
            {
                output.push_str("Centering interrupted by a physical event or condition change.\n");
                output.push_str(&view::look(&self.registries, &self.state, None));
                return Ok(output);
            }
            let next = self
                .state
                .logistics()
                .player()
                .ok_or("no player admitted")?
                .body();
            if !horizontal.is_neutral()
                && next.foot_position() == foot
                && next.horizontal_velocity() == HorizontalVelocity::ZERO
            {
                break;
            }
        }
        output.push_str(
            "Centering stopped: could not reach the centre with the current clearance.\n",
        );
        output.push_str(&view::look(&self.registries, &self.state, None));
        Ok(output)
    }

    /// Travel one to 32 cells in a chosen cardinal direction. Stop before
    /// a cliff, an obstructed step, an unexpected fall, or a new discovery.
    pub(in crate::text_play) fn trek(
        &mut self,
        movement: PlayerControlInput,
        cells: u64,
        attention: TrekAttention,
        terrain: TrekTerrain,
    ) -> Result<String, String> {
        self.trek_path(
            std::iter::repeat_n(movement, cells as usize),
            attention,
            terrain,
        )
    }

    pub(in crate::text_play) fn trek_path(
        &mut self,
        movements: impl ExactSizeIterator<Item = PlayerControlInput>,
        attention: TrekAttention,
        terrain: TrekTerrain,
    ) -> Result<String, String> {
        let origin = self.player_position()?;
        let path: Vec<_> = movements.collect();
        let mut report = self.trek_path_report(path.iter().copied(), attention, terrain)?;
        if let Some(prefix) = report.reversible_prefix
            && let Some(reverse) = reverse_trek_command(&path[..prefix])
        {
            let detail = if report.arrived {
                "reverse of the completed route"
            } else {
                "reverse of the traversed prefix only"
            };
            let _ = writeln!(
                report.output,
                "Return toward ({},{},{}): {reverse} ({detail}; recheck footing).",
                origin.x(),
                origin.y(),
                origin.z()
            );
        }
        Ok(report.output)
    }

    /// Choose only among immediate footholds, using the same projections as ordinary trekking.
    fn toward_step(
        &self,
        origin: VoxelCoord,
        goal: VoxelCoord,
        visited: &BTreeSet<VoxelCoord>,
        beside: bool,
    ) -> Option<PlayerControlInput> {
        [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .into_iter()
            .filter_map(|(x, z)| {
                let horizontal = HorizontalControlInput::new(x * 1_000_000, z * 1_000_000).ok()?;
                let movement = PlayerControlInput::new(horizontal);
                let (next, _) =
                    self.plan_trek_leg(origin, movement, TrekTerrain::Rugged, &mut String::new())?;
                if visited.contains(&next)
                    || (next.y() == origin.y()
                        && !project_player_level_approach(&self.registries, &self.state, next))
                {
                    return None;
                }
                Some((Self::destination_score(next, goal, beside), movement))
            })
            .min_by_key(|(score, _)| *score)
            .map(|(_, movement)| movement)
    }

    fn destination_score(at: VoxelCoord, goal: VoxelCoord, beside: bool) -> (u128, u64) {
        let horizontal =
            u128::from(at.x().abs_diff(goal.x())) + u128::from(at.z().abs_diff(goal.z()));
        let elevation = at.y().abs_diff(goal.y());
        if beside {
            (horizontal.abs_diff(1), elevation.saturating_sub(1))
        } else {
            (horizontal, elevation)
        }
    }

    pub(in crate::text_play) fn trek_toward(
        &mut self,
        goal: VoxelCoord,
        cells: usize,
        beside: bool,
    ) -> Result<String, String> {
        self.validate_trek_start(&PlayerControlInput::NEUTRAL)?;
        let origin = self.player_position()?;
        let start = self.state.control_tick().value();
        let mut visited = BTreeSet::from([origin]);
        let mut path = Vec::new();
        let mut output = String::new();
        let mut reversible = true;
        let mut interrupted = false;
        for _ in 0..cells {
            let at = self.player_position()?;
            if Self::destination_score(at, goal, beside) == (0, 0) {
                break;
            }
            let Some(movement) = self.toward_step(at, goal, &visited, beside) else {
                output.push_str("No unvisited nearby foothold; choose a manual route.\n");
                break;
            };
            let report = self.trek_path_report_inner(
                std::iter::once(movement),
                TrekAttention::Steady,
                TrekTerrain::Rugged,
                false,
            )?;
            output.push_str(&report.output);
            reversible &= report.reversible_prefix.is_some();
            if report.reversible_prefix == Some(1) {
                path.push(movement);
            }
            if !report.arrived {
                interrupted = true;
                break;
            }
            visited.insert(self.player_position()?);
        }
        let arrived = !interrupted
            && Self::destination_score(self.player_position()?, goal, beside) == (0, 0);
        let result = match (beside, arrived) {
            (false, true) => "Destination reached",
            (false, false) => "Destination not reached",
            (true, true) => "Beside destination",
            (true, false) => "Beside destination not reached",
        };
        let elapsed = self.state.control_tick().value() - start;
        let _ = writeln!(
            output,
            "{result}: {}. {} settled cells in {elapsed} control ticks (budget {cells}); local footing only, no route guarantee.",
            view::pos(goal),
            path.len()
        );
        output.push_str(&view::look(&self.registries, &self.state, None));
        if reversible && let Some(reverse) = reverse_trek_command(&path) {
            let _ = writeln!(
                output,
                "Return toward {}: {reverse} (reverse of the traversed route; recheck footing).",
                view::pos(origin)
            );
        }
        Ok(output)
    }

    pub(in crate::text_play) fn route_preview(&self, target: VoxelCoord) -> Result<String, String> {
        Ok(coordinate_route(self.player_position()?, target))
    }

    /// A delivery caller must distinguish clean arrival from an interrupted final cell.
    pub(in crate::text_play) fn trek_path_report(
        &mut self,
        movements: impl ExactSizeIterator<Item = PlayerControlInput>,
        attention: TrekAttention,
        terrain: TrekTerrain,
    ) -> Result<TrekReport, String> {
        self.trek_path_report_inner(movements, attention, terrain, true)
    }

    fn trek_path_report_inner(
        &mut self,
        movements: impl ExactSizeIterator<Item = PlayerControlInput>,
        attention: TrekAttention,
        terrain: TrekTerrain,
        show_summary: bool,
    ) -> Result<TrekReport, String> {
        let mut movements = movements.peekable();
        let cells = movements.len();
        let first = movements.peek().ok_or("trek path is empty")?;
        self.validate_trek_start(first)?;
        if attention == TrekAttention::QuarrySearch
            && let Some(site) =
                deep_hearth::world::nearest_visible_quarry_face(&self.registries, &self.state)
        {
            return Ok(TrekReport {
                output: format!(
                    "Quarry search stopped before movement: {}\nTrekked 0 of {cells} cells in 0 control ticks.\n",
                    view::quarry_face_guidance(site)
                ),
                arrived: false,
                reversible_prefix: Some(0),
            });
        }
        let mut output = String::new();
        let start = self.state.control_tick().value();
        let urgency = view::urgency(&self.registries, &self.state);
        let mut observations =
            TravelObservations::capture(self, self.player_position()?, attention);
        let mut steps = 0;
        let mut reversible_prefix = Some(0);
        let mut interrupted = false;
        for movement in movements {
            let origin = self.player_position()?;
            let Some((target, climb)) = self.plan_trek_leg(origin, movement, terrain, &mut output)
            else {
                break;
            };
            match self.trek_leg(origin, target, climb, urgency, &mut output)? {
                LegResult::Arrived => {
                    steps += 1;
                    if origin.y().saturating_sub(target.y()) > MAX_LEDGE_CLIMB_METERS {
                        reversible_prefix = None;
                    } else if reversible_prefix.is_some() {
                        reversible_prefix = Some(steps);
                    }
                }
                LegResult::Interrupted => {
                    reversible_prefix = None;
                    interrupted = true;
                    if self.player_position()? == target {
                        steps += 1;
                        output.push_str("Entered target cell; movement may still need settling.\n");
                    }
                    output.push_str("Trek interrupted by an event or changed condition.\n");
                    break;
                }
                LegResult::Blocked => {
                    reversible_prefix = None;
                    output.push_str("Trek stopped: physical approach could not be completed.\n");
                    if target.y() > origin.y() && climb.is_none() {
                        if project_player_climb_target(
                            &self.registries,
                            &self.state,
                            movement.horizontal(),
                        ) == Some(target)
                        {
                            output.push_str("A fixed-ledge climb is currently projected. Try 'climb' in the same direction after settling.\n");
                        } else {
                            output.push_str("No clear climb is projected from this position. Check headroom (especially under roofs), center if possible, or take a different exit.\n");
                        }
                    }
                    break;
                }
            }
            if observations.report_leg(self, target, steps == cells, &mut output) {
                interrupted = true;
                break;
            }
        }
        let actual = self.state.control_tick().value() - start;
        self.append_trek_summary(&mut output, steps, cells, actual, show_summary);
        Ok(TrekReport {
            output,
            arrived: steps == cells && !interrupted,
            reversible_prefix,
        })
    }

    fn append_trek_summary(
        &self,
        output: &mut String,
        steps: usize,
        cells: usize,
        actual: u64,
        show_summary: bool,
    ) {
        if show_summary {
            let _ = writeln!(
                output,
                "Trekked {steps} of {cells} cells in {actual} control ticks."
            );
            output.push_str(&view::look(&self.registries, &self.state, None));
        }
    }

    fn validate_trek_start(&self, first: &PlayerControlInput) -> Result<(), String> {
        let body = self
            .state
            .logistics()
            .player()
            .ok_or("no player admitted")?
            .body();
        if self.state.player_work().active().is_some()
            || body.horizontal_velocity() != HorizontalVelocity::ZERO
            || (!first.climb()
                && (body.vertical_velocity() != VerticalVelocity::ZERO
                    || !player_body_is_grounded(&self.registries, &self.state)))
        {
            return Err("finish active work with 'wait finish' and settle movement with 'wait 10' before trekking".to_owned());
        }
        if self
            .state
            .survival()
            .player()
            .is_none_or(|p| p.vitality() == Vitality::ZERO)
        {
            return Err("a living player is required to trek".to_owned());
        }
        Ok(())
    }

    /// Choose a reachable foothold and the control maneuver appropriate to the
    /// current carried load, without altering the canonical motion owner.
    fn plan_trek_leg(
        &self,
        origin: VoxelCoord,
        movement: PlayerControlInput,
        terrain: TrekTerrain,
        output: &mut String,
    ) -> Option<(VoxelCoord, Option<HorizontalControlInput>)> {
        let Some(target) = self.trek_foothold(origin, movement, terrain) else {
            output.push_str(if movement.climb() {
                "Climb stopped: no reachable fixed ledge with clear lift and landing space (up to two metres).\n"
            } else if terrain == TrekTerrain::Descent {
                "Descent stopped: no clear one-, two- or three-metre landing; use trek for level ground or climb for ledges.\n"
            } else if terrain == TrekTerrain::Rugged {
                "Rugged trek stopped: no clear foothold or reachable ledge within two metres; inspect look for another route or a deliberate deeper descent.\n"
            } else {
                "Trek stopped: no clear level or one-metre foothold; inspect look for a possible climb or descent, or choose another route.\n"
            });
            return None;
        };
        if origin.y().saturating_sub(target.y()) > MAX_LEDGE_CLIMB_METERS {
            output.push_str("Warning: this drop exceeds the short-ledge climbing limit; returning this way may be impossible.\n");
        }
        if movement.climb() || target.y().saturating_sub(origin.y()) > 1 {
            return Some((target, Some(movement.horizontal())));
        }
        let jump_too_low = target.y() > origin.y()
            && project_player_jump_rise_bound(&self.registries, &self.state)
                .is_some_and(|height| height.micrometers() < 1_000_000);
        if !jump_too_low {
            return Some((target, None));
        }
        if project_player_climb_target(&self.registries, &self.state, movement.horizontal())
            != Some(target)
        {
            output.push_str("Trek stopped: the carried load prevents clearing this jump and there is no clear climb.\n");
            return None;
        }
        output.push_str("The current load limits the jump height; climbing the ledge instead.\n");
        Some((target, Some(movement.horizontal())))
    }

    fn trek_foothold(
        &self,
        origin: VoxelCoord,
        movement: PlayerControlInput,
        terrain: TrekTerrain,
    ) -> Option<VoxelCoord> {
        if movement.climb() {
            return project_player_climb_target(
                &self.registries,
                &self.state,
                movement.horizontal(),
            );
        }
        let x = origin
            .x()
            .checked_add(i64::from(movement.horizontal().x_ppm().signum()))?;
        let z = origin
            .z()
            .checked_add(i64::from(movement.horizontal().z_ppm().signum()))?;
        if terrain == TrekTerrain::Rugged {
            // Prefer the ordinary foothold; only opt into an extended
            // maneuver if normal travel cannot find one.
            return self
                .trek_foothold(origin, movement, TrekTerrain::Ordinary)
                .or_else(|| {
                    project_player_climb_target(
                        &self.registries,
                        &self.state,
                        movement.horizontal(),
                    )
                })
                .or_else(|| {
                    let point = VoxelCoord::new(x, origin.y().checked_sub(2)?, z);
                    project_player_descent_approach(&self.registries, &self.state, point)
                        .then_some(point)
                });
        }
        let offsets: &[i64] = if terrain == TrekTerrain::Descent {
            &[-1, -2, -3]
        } else {
            &[0, -1, 1]
        };
        // A conscious drop must not bypass a level or uphill standing surface.
        if terrain == TrekTerrain::Descent
            && self
                .trek_foothold(origin, movement, TrekTerrain::Ordinary)
                .is_some_and(|point| point.y() >= origin.y())
        {
            return None;
        }
        offsets
            .iter()
            .copied()
            .filter_map(|dy| Some(VoxelCoord::new(x, origin.y().checked_add(dy)?, z)))
            .find(|&point| {
                if point.y() < origin.y() {
                    project_player_descent_approach(&self.registries, &self.state, point)
                } else {
                    project_player_standing_space(&self.registries, &self.state, point)
                }
            })
    }

    fn trek_leg(
        &mut self,
        origin: VoxelCoord,
        target: VoxelCoord,
        climb: Option<HorizontalControlInput>,
        urgency: Option<view::Urgency>,
        output: &mut String,
    ) -> Result<LegResult, String> {
        let center = WorldPoint::centered_on_voxel_floor(target)
            .ok_or("foothold outside continuous world")?;
        let uphill = target.y() > origin.y();
        let downhill = target.y() < origin.y();
        for tick in 0..STEP_TICK_LIMIT {
            let body = self
                .state
                .logistics()
                .player()
                .ok_or("no player admitted")?
                .body();
            let foot = body.foot_position();
            let dx = center.x_nanometers() - foot.x_nanometers();
            let dz = center.z_nanometers() - foot.z_nanometers();
            let settled = body.horizontal_velocity() == HorizontalVelocity::ZERO
                && body.vertical_velocity() == VerticalVelocity::ZERO
                && player_body_is_grounded(&self.registries, &self.state);
            if dx.abs() <= CENTER_TOLERANCE && dz.abs() <= CENTER_TOLERANCE && settled {
                return Ok(if foot.y_nanometers() == center.y_nanometers() {
                    LegResult::Arrived
                } else {
                    LegResult::Blocked
                });
            }
            let position = self.player_position()?;
            if (position.x(), position.z()) != (origin.x(), origin.z())
                && (position.x(), position.z()) != (target.x(), target.z())
            {
                return Ok(LegResult::Blocked);
            }
            // Modest horizontal speed on descents limits overshoot while
            // gravity acts. Jump starts once; subsequent input simply steers.
            let cap = if downhill {
                150_000
            } else if uphill && tick < 12 {
                650_000
            } else {
                300_000
            };
            let horizontal = centering_input(dx, dz, cap)?;
            let input = if let Some(direction) = climb
                && (position.x(), position.z()) == (origin.x(), origin.z())
            {
                PlayerControlInput::new(direction).with_climb(true)
            } else {
                PlayerControlInput::new(horizontal)
                    .with_jump(climb.is_none() && uphill && tick == 0)
            };
            let report = self.step(PlayerDirectControlInput::new(input), output)?;
            if report.travel_interrupt || view::urgency(&self.registries, &self.state) != urgency {
                return Ok(LegResult::Interrupted);
            }
        }
        Ok(LegResult::Blocked)
    }
}

#[cfg(test)]
#[path = "travel_tests.rs"]
mod tests;
