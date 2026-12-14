//! Visible, renderer-neutral readout only. Never inspect undiscovered world resources.

use std::fmt::Write as _;

mod actor_inventory;
mod attention;
mod condition;
mod provisions;
mod sensory;
mod targeting;

pub(super) use actor_inventory::stack_description;
pub use actor_inventory::{hand_label, inventory};
pub use attention::{CueScope, LocalCues, ResidentWatch, Urgency, local_cues, urgency};
pub use condition::status;
use deep_hearth::core::quantity::{Mass, Volume};
use deep_hearth::core::time::{CONTROL_TICK_DURATION, CONTROL_TICKS_PER_SIMULATION_TICK, TickSpan};
use deep_hearth::kobolds::{available_nearby_kobold_footfalls, available_nearby_kobold_tracks};
use deep_hearth::logistics::{
    HorizontalControlInput, PlayerOverheadCoverAssessment, PlayerStockpileProjection,
    assess_player_overhead_cover, player_body_is_grounded, project_player_climb_target,
    project_player_descent_approach, project_player_jump_rise_bound, project_player_level_approach,
    project_player_standing_space,
};
use deep_hearth::spatial::ViewDirection;
use deep_hearth::spatial::{VerticalVelocity, VoxelCoord};
use deep_hearth::structural::StructuralLifecycle;
use deep_hearth::surface::{
    AdjacentSurfaceResource, SurfaceResourceKind, available_visible_dormant_shrub_landmarks,
    available_visible_surface_landmarks, player_surface_gathering_options,
};
use deep_hearth::survival::{
    FoodFreshness, assess_player_resting_provision_runway, assess_player_unheated_comfort_runway,
    available_local_drink_sources,
};
use deep_hearth::world::{
    PlacedAssetKind, assess_player_forage_scents, available_placed_assets,
    available_visible_campfires, available_visible_generated_trees,
    available_visible_generated_water, available_visible_water_landmarks,
};
use deep_hearth::{AppState, Registries};
pub use provisions::{drink_options, food_options, gather_options};
use provisions::{drink_sources_report, natural_spring_report};

pub(super) fn name<'a>(
    registries: &'a Registries,
    commodity: deep_hearth::material::CommodityKey,
) -> &'a str {
    registries
        .materials()
        .commodity_name(commodity)
        .unwrap_or("unidentified material")
}

pub(super) fn haul_terms(
    registries: &Registries,
    terms: deep_hearth::kobolds::DenHaulTerms,
) -> String {
    use deep_hearth::kobolds::DenHaulStatus;
    let status = match terms.status() {
        DenHaulStatus::Waiting => "waiting for a clear route and intact parcel",
        DenHaulStatus::Delivered => "delivered; scout returning home",
        DenHaulStatus::Returned => "delivered; scout returned home",
        DenHaulStatus::Withdrawn => "withdrawn; parcel unavailable",
    };
    format!(
        "Hauling task: {} g {} to {}; {status}.\n",
        grams(terms.mass()),
        name(registries, terms.commodity()),
        pos(terms.destination())
    )
}

pub(super) fn forage_terms(
    registries: &Registries,
    terms: deep_hearth::kobolds::DenForageTerms,
) -> String {
    use deep_hearth::kobolds::DenForageStatus;
    let status = match terms.status() {
        DenForageStatus::Waiting => "waiting for a clear route and den space",
        DenForageStatus::AtPatch => "scout at the wild-food source",
        DenForageStatus::Delivered => "gathered and delivered",
        DenForageStatus::Withdrawn => "withdrawn without delivery",
    };
    format!(
        "Foraging task: {} g {} from {} to {}; {status}.\n",
        grams(terms.mass()),
        name(registries, terms.commodity()),
        pos(terms.source()),
        pos(terms.destination())
    )
}

pub(super) fn den_agreement_label(terms: deep_hearth::kobolds::DenPassageTerms) -> String {
    if terms.provisioned() {
        format!(
            "Den agreement: renewable provision, next meal at simulation tick {}. One task per paid meal; water and food must remain available.",
            terms.expires_at().value()
        )
    } else {
        format!(
            "Den agreement: stand-down through simulation tick {}.",
            terms.expires_at().value()
        )
    }
}

pub(super) fn den_work_terms(
    registries: &Registries,
    terms: deep_hearth::kobolds::DenPassageTerms,
) -> String {
    if let Some(haul) = terms.haul() {
        haul_terms(registries, haul)
    } else if let Some(forage) = terms.forage() {
        forage_terms(registries, forage)
    } else if terms.provisioned() {
        "One task available this meal cycle. 'parley request haul|forage' previews terms; 'request haul|forage' accepts.\n".to_owned()
    } else {
        String::new()
    }
}

/// Translate owner-reported construction constraints without exposing commodity IDs
/// or losing the exact represented material mass.
pub fn missing_construction_material(
    registries: &Registries,
    commodity: deep_hearth::material::CommodityKey,
    available: Mass,
    required: Mass,
) -> String {
    format!(
        "need {} g {} ({} g available in selected source)",
        grams(required),
        name(registries, commodity),
        grams(available),
    )
}

pub fn unsafe_handling_material(
    registries: &Registries,
    commodity: deep_hearth::material::CommodityKey,
    temperature: deep_hearth::core::quantity::Temperature,
    maximum: deep_hearth::core::quantity::Temperature,
    activity: &str,
) -> String {
    format!(
        "{} is too hot for {activity} ({} C; maximum {} C)",
        name(registries, commodity),
        celsius(temperature),
        celsius(maximum),
    )
}

pub(super) fn pos(position: VoxelCoord) -> String {
    format!("({},{},{})", position.x(), position.y(), position.z())
}

// Prioritize visible choices by cell distance, without implying a traversable
// route or changing the observation owner's stable identity ordering.
fn nearest_first<T>(
    landmarks: impl IntoIterator<Item = T>,
    from: Option<VoxelCoord>,
    position: impl Fn(&T) -> VoxelCoord,
) -> Vec<T> {
    let mut landmarks: Vec<_> = landmarks.into_iter().collect();
    if let Some(from) = from {
        landmarks.sort_by_key(|landmark| {
            let to = position(landmark);
            from.x()
                .abs_diff(to.x())
                .saturating_add(from.y().abs_diff(to.y()))
                .saturating_add(from.z().abs_diff(to.z()))
        });
    }
    landmarks
}

/// Preserve signed millidegrees at safety boundaries. Truncating toward zero
/// can report both a prohibited 60.001 C item and its 60 C limit as "60 C".
pub fn celsius(temperature: deep_hearth::core::quantity::Temperature) -> String {
    let millidegrees = i64::from(temperature.millikelvin()) - 273_150;
    let magnitude = millidegrees.unsigned_abs();
    let sign = if millidegrees < 0 { "-" } else { "" };
    let whole = magnitude / 1_000;
    let fractional = magnitude % 1_000;
    if fractional == 0 {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fractional:03}")
            .trim_end_matches('0')
            .to_owned()
    }
}

/// Inventory and receipts must not silently discard sub-gram material.
pub fn grams(mass: Mass) -> String {
    let milligrams = mass.milligrams();
    let whole = milligrams / 1_000;
    let remainder = milligrams % 1_000;
    if remainder == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{remainder:03}")
            .trim_end_matches('0')
            .to_owned()
    }
}

/// Distinguish physically different particulate cohorts without exposing private lot IDs or assay.
pub(super) fn particle_size_hint(
    stack: &deep_hearth::inventory::MaterialStackProjection,
) -> String {
    let Some(distribution) = stack.particle_size_distribution() else {
        return String::new();
    };
    let classes = distribution.classes();
    let mut label = String::from(" | grain sizes ");
    for (i, class) in classes.iter().enumerate() {
        if i != 0 {
            label.push_str(", ");
        }
        let range = class.range();
        let _ = write!(
            label,
            "{}-{} µm",
            range.minimum_diameter().micrometers(),
            range.maximum_diameter().micrometers()
        );
        if classes.len() > 1 {
            let _ = write!(label, " (weight {})", class.weight());
        }
    }
    label
}

/// Reservations occupy capacity without contributing to current carried weight.
pub(super) fn stockpile_capacity_label(stockpile: &PlayerStockpileProjection) -> String {
    format!(
        "{} g / {} g | {} g reserved inbound | {} g available",
        grams(stockpile.stored()),
        grams(stockpile.capacity()),
        grams(stockpile.reserved_inbound()),
        grams(stockpile.available()),
    )
}

pub fn milliliters(volume: Volume) -> String {
    let microliters = volume.microliters();
    let whole = microliters / 1_000;
    let remainder = microliters % 1_000;
    if remainder == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{remainder:03}")
            .trim_end_matches('0')
            .to_owned()
    }
}

/// Relative displacement of a genuinely visible thing, not a reachable path.
fn bearing(from: VoxelCoord, toward: VoxelCoord) -> String {
    let axes = [
        (
            i128::from(toward.x()) - i128::from(from.x()),
            "east",
            "west",
        ),
        (
            i128::from(toward.z()) - i128::from(from.z()),
            "south",
            "north",
        ),
        (i128::from(toward.y()) - i128::from(from.y()), "up", "down"),
    ];
    let mut steps = Vec::new();
    for (offset, positive, negative) in axes {
        if offset > 0 {
            steps.push(format!("{offset} {positive}"));
        } else if offset < 0 {
            steps.push(format!("{} {negative}", -offset));
        }
    }
    if steps.is_empty() {
        "here".to_owned()
    } else {
        steps.join(", ")
    }
}

fn nearby_structure_report(registries: &Registries, state: &AppState) -> String {
    let mut output = String::new();
    let mut active_roof_nearby = false;
    for member in state.available_nearby_structural_members() {
        active_roof_nearby |= member.geometry().covers_horizontal_footprint()
            && member.lifecycle() == StructuralLifecycle::Active;
        let label =
            if member.profile() == deep_hearth::content::STRUCTURAL_PROFILE_TIMBER_DRIVE_COUPLING {
                "roller"
            } else if member.has_timber_gate() {
                if member.timber_gate_open() {
                    "open gate"
                } else {
                    "closed gate"
                }
            } else if member.wall_kind().is_some() {
                "wall"
            } else if member.geometry().covers_horizontal_footprint() {
                "panel"
            } else {
                "framing"
            };
        let profile = registries
            .structural()
            .get_profile(member.profile())
            .map_or("unidentified", |definition| definition.name());
        let _ = writeln!(
            output,
            "Nearby {label}: {profile} at {} | {:?} | {} g",
            pos(member.bounds().min()),
            member.lifecycle(),
            grams(member.embodied_mass()),
        );
    }
    if active_roof_nearby
        && assess_player_overhead_cover(registries, state)
            == Some(PlayerOverheadCoverAssessment::Open)
    {
        output.push_str(
            "Nearby roof does not cover your standing position. Shelter requires a reachable space directly beneath a panel, with clearance for your whole body footprint. Even inside its voxel, a body straddling the edge may be exposed; use 'center' to move toward the centre without teleporting.\n",
        );
    }
    output
}

/// The ground one pace away is already locally observable. Use actual standing
/// clearance and support rather than implying a generated hillside can always
/// be traversed with a level walk. A jump or descent is still a real movement
/// maneuver, not a pathfinding guarantee.
fn adjacent_footing(registries: &Registries, state: &AppState, dx: i64, dz: i64) -> &'static str {
    let Some(player) = state.logistics().player() else {
        return "unknown";
    };
    let foot = player.position();
    let Some((x, z)) = foot.x().checked_add(dx).zip(foot.z().checked_add(dz)) else {
        return "world edge";
    };
    let next = VoxelCoord::new(x, foot.y(), z);
    if state.world().block_at(next).is_none() {
        return "unseen";
    }
    if project_player_standing_space(registries, state, next) {
        return if project_player_level_approach(registries, state, next) {
            "level"
        } else {
            "level (approach obstructed)"
        };
    }
    for (depth, label) in [(1, "down 1m"), (2, "drop 2m"), (3, "drop 3m")] {
        if let Some(y) = foot.y().checked_sub(depth)
            && project_player_descent_approach(registries, state, VoxelCoord::new(x, y, z))
        {
            return label;
        }
    }
    let direction = HorizontalControlInput::new(dx as i32 * 1_000_000, dz as i32 * 1_000_000)
        .expect("cardinal footing input");
    let climb = project_player_climb_target(registries, state, direction);
    if let Some(y) = foot.y().checked_add(1)
        && project_player_standing_space(registries, state, VoxelCoord::new(x, y, z))
    {
        if project_player_jump_rise_bound(registries, state)
            .is_some_and(|height| height.micrometers() < 1_000_000)
        {
            return if climb.is_some() {
                "up 1m (climb)"
            } else {
                "up 1m (load prevents jump)"
            };
        }
        return if climb.is_some() {
            "up 1m (jump or climb)"
        } else {
            "up 1m (jump clearance unverified)"
        };
    }
    if climb.is_some_and(|target| target.y().checked_sub(foot.y()) == Some(2)) {
        return "up 2m (climb)";
    }
    "blocked/steep"
}

fn adjacent_footing_report(registries: &Registries, state: &AppState) -> String {
    let Some(player) = state.logistics().player() else {
        return String::new();
    };
    if !player_body_is_grounded(registries, state)
        || player.body().vertical_velocity() != VerticalVelocity::ZERO
        || state.world().block_at(player.position()).is_none()
    {
        return String::new();
    }
    format!(
        "Nearby footing (not a guaranteed route): N {} | E {} | S {} | W {}\n",
        adjacent_footing(registries, state, 0, -1),
        adjacent_footing(registries, state, 1, 0),
        adjacent_footing(registries, state, 0, 1),
        adjacent_footing(registries, state, -1, 0),
    )
}

fn approach_hint(from: Option<VoxelCoord>, target: VoxelCoord) -> String {
    if from.is_none() || from == Some(target) {
        return String::new();
    }
    format!(
        " (approach with 'trek toward {} {} {}')",
        target.x(),
        target.y(),
        target.z(),
    )
}

fn surface_sight_report(registries: &Registries, state: &AppState, output: &mut String) {
    let from = state.logistics().player().map(|player| player.position());
    let has_local_drops = provisions::loose_drop_report(registries, state, output);
    let nearby = nearest_first(
        AdjacentSurfaceResource::visible_in_generated_world(registries, state).filter(|source| {
            source.kind() != SurfaceResourceKind::Drop || Some(source.position()) != from
        }),
        from,
        |source| source.position(),
    );
    if nearby.is_empty() {
        output.push_str(if has_local_drops {
            "No other surface resources in immediate sight.\n"
        } else {
            "No surface resources in immediate sight.\n"
        });
    } else {
        output.push_str("Visible surface resources (exact quantities require standing at them):\n");
        for source in nearby {
            let kind = match source.kind() {
                SurfaceResourceKind::Opportunity => "",
                SurfaceResourceKind::Drop => " (loose drop)",
            };
            let _ = writeln!(
                output,
                "  {}{kind} {} at {}{}",
                name(registries, source.commodity()),
                from.map_or_else(
                    || "unlocated".to_owned(),
                    |from| bearing(from, source.position())
                ),
                pos(source.position()),
                approach_hint(from, source.position()),
            );
        }
    }
    for source in nearest_first(
        available_visible_surface_landmarks(registries, state),
        from,
        |source| source.position(),
    ) {
        let _ = writeln!(
            output,
            "Distant visible resource: {} {} at {}{}",
            name(registries, source.commodity()),
            from.map_or_else(
                || "unlocated".to_owned(),
                |from| bearing(from, source.position())
            ),
            pos(source.position()),
            approach_hint(from, source.position()),
        );
    }
    for shrub in nearest_first(
        available_visible_dormant_shrub_landmarks(registries, state),
        from,
        |shrub| shrub.position(),
    ) {
        let _ = writeln!(
            output,
            "Dormant {} {} {} at {} (no harvestable crop; use garden when nearby){}",
            name(registries, shrub.commodity()),
            match shrub.commodity().material() {
                deep_hearth::content::MATERIAL_EDIBLE_FUNGI => "colony",
                deep_hearth::content::MATERIAL_WILD_TUBERS => "patch",
                deep_hearth::content::MATERIAL_GRAIN | deep_hearth::content::MATERIAL_LEGUMES =>
                    "seed plot",
                _ => "shrub",
            },
            from.map_or_else(
                || "unlocated".to_owned(),
                |from| bearing(from, shrub.position())
            ),
            pos(shrub.position()),
            approach_hint(from, shrub.position()),
        );
    }
}

pub(super) fn matching_surface_sight_report(
    registries: &Registries,
    state: &AppState,
    matches: impl Fn(deep_hearth::material::CommodityKey) -> bool,
    label: &str,
    output: &mut String,
) {
    let from = state.logistics().player().map(|player| player.position());
    let nearby = AdjacentSurfaceResource::visible_in_generated_world(registries, state)
        .map(|source| (source.commodity(), source.position()));
    let distant = available_visible_surface_landmarks(registries, state)
        .into_iter()
        .map(|source| (source.commodity(), source.position()));
    let resources = nearby
        .chain(distant)
        .filter(|(commodity, _)| matches(*commodity));
    for (commodity, position) in nearest_first(resources, from, |(_, position)| *position) {
        let _ = writeln!(
            output,
            "{label}: {} {} at {}{}",
            name(registries, commodity),
            from.map_or_else(|| "unlocated".to_owned(), |from| bearing(from, position)),
            pos(position),
            approach_hint(from, position),
        );
    }
}

pub(super) fn campfire_fuel_sight_report(
    registries: &Registries,
    state: &AppState,
    definition: &deep_hearth::energy::EnergyStoreDefinition,
    output: &mut String,
) {
    matching_surface_sight_report(
        registries,
        state,
        |commodity| definition.combustion_profile_for(commodity).is_some(),
        "Visible campfire fuel",
        output,
    );
    output.push_str("Stand at a visible fuel source and inspect 'gather', or search with 'trek DIRECTION CELLS [rugged] find timber log'. That search also recognizes mature standing trees; inspect 'gear find adze' for the felling tool and 'materials timber log' for acquisition routes. Return to the fire and refresh 'fire' before fueling.\n");
}

pub(super) const KNOWN_DESTINATION_GUIDANCE: &str = "For a known destination, use 'trek DIRECTION CELLS [rugged] steady' to continue past new discoveries; physical hazards and residents still interrupt. Recheck your position after each leg.\n";

pub(super) fn campfire_sight_report(
    registries: &Registries,
    state: &AppState,
    output: &mut String,
) {
    let from = state.logistics().player().map(|player| player.position());
    for fire in nearest_first(
        available_visible_campfires(registries, state),
        from,
        |fire| fire.position,
    ) {
        let Some(definition) = registries.energy().get_store(fire.definition) else {
            continue;
        };
        let _ = writeln!(
            output,
            "Visible {} {} at {} | {} (stand there to inspect or fuel){}",
            definition.name(),
            from.map_or_else(
                || "unlocated".to_owned(),
                |from| bearing(from, fire.position)
            ),
            pos(fire.position),
            if fire.burning { "lit" } else { "extinguished" },
            approach_hint(from, fire.position),
        );
    }
}

fn placed_asset_report(registries: &Registries, state: &AppState, output: &mut String) {
    let Some(from) = state.logistics().player().map(|player| player.position()) else {
        return;
    };
    for asset in nearest_first(
        available_placed_assets(registries, state),
        Some(from),
        |asset| asset.position,
    ) {
        let (name, command) = match asset.kind {
            PlacedAssetKind::Equipment(id) => (
                registries
                    .equipment()
                    .get_equipment(id)
                    .map(|definition| definition.name()),
                "gear",
            ),
            PlacedAssetKind::Storage(id) => (
                registries
                    .storage()
                    .get(id)
                    .map(|definition| definition.name()),
                "storage",
            ),
            PlacedAssetKind::EnergyStore(id) => {
                let Some(definition) = registries.energy().get_store(id) else {
                    continue;
                };
                let command = if definition.is_campfire() {
                    "fire"
                } else if definition.carrier() == deep_hearth::energy::EnergyCarrier::Thermal {
                    "thermal"
                } else {
                    "power"
                };
                (Some(definition.name()), command)
            }
            PlacedAssetKind::OpenGround => (Some("open ground stockpile"), "storage"),
            PlacedAssetKind::WaterJar => (Some("ceramic water jar"), "water"),
            PlacedAssetKind::TravelWaterJar => (Some("stone travel water jar"), "water"),
            PlacedAssetKind::StoneWaterJar => (Some("stone water jar"), "water"),
            PlacedAssetKind::RainBasin => (Some("stationary stone rain basin"), "water"),
            PlacedAssetKind::StoneWaterBank => (Some("stationary stone water bank"), "water"),
        };
        let Some(name) = name else {
            continue;
        };
        if asset.position == from {
            let _ = writeln!(output, "Placed {name} here (use '{command}')");
        } else {
            let _ = writeln!(
                output,
                "Visible {name} {} at {} (stand there and use '{command}'){}",
                bearing(from, asset.position),
                pos(asset.position),
                approach_hint(Some(from), asset.position),
            );
        }
    }
}

fn water_sight_report(registries: &Registries, state: &AppState, output: &mut String) {
    let from = state.logistics().player().map(|player| player.position());
    // The world visibility query includes placed water vessels as well as
    // natural springs. Sight alone does not establish a natural source.
    let local_water = nearest_first(
        available_visible_generated_water(registries, state),
        from,
        |water| water.position(),
    )
    .into_iter()
    .map(|water| ("Visible water", water));
    let landmarks = nearest_first(
        available_visible_water_landmarks(registries, state),
        from,
        |water| water.position(),
    )
    .into_iter()
    .map(|water| ("Distant visible water", water));
    for basin in nearest_first(
        deep_hearth::world::available_visible_dry_spring_basins(registries, state),
        from,
        |position| *position,
    ) {
        let _ = writeln!(
            output,
            "Visible dry spring basin {} at {} (no surface water; potential recharge, not guaranteed){}",
            from.map_or_else(|| "unlocated".to_owned(), |from| bearing(from, basin)),
            pos(basin),
            approach_hint(from, basin),
        );
    }
    for (label, water) in local_water.chain(landmarks) {
        let _ = writeln!(
            output,
            "{label} {} at {}{}",
            from.map_or_else(
                || "unlocated".to_owned(),
                |from| bearing(from, water.position())
            ),
            pos(water.position()),
            approach_hint(from, water.position()),
        );
    }
}

pub(super) fn quarry_face_guidance(site: VoxelCoord) -> String {
    format!(
        "Visible quarry rock at {} (approach safely; 'look at {} {} {}' previews the actual target). Excavation needs suitable gear; inspect 'gear find pick'. Sort recovered stone chips with 'recipes find quarry'.",
        pos(site),
        site.x(),
        site.y(),
        site.z(),
    )
}

pub(super) fn quarry_report(registries: &Registries, state: &AppState) -> String {
    match deep_hearth::world::nearest_visible_quarry_face(registries, state) {
        Some(site) => format!("{}\n", quarry_face_guidance(site)),
        None => "No exposed quarry rock visible within the sampled sight bounds. Search with 'trek DIRECTION CELLS [rugged] quarry' or 'trek via DIRECTION CELLS ... rugged quarry'; this does not establish that nearby rock is absent.\n".to_owned(),
    }
}

pub(super) fn mineral_sight_report(
    registries: &Registries,
    state: &AppState,
    from: Option<VoxelCoord>,
    output: &mut String,
) {
    append_mineral_faces(
        registries,
        from,
        deep_hearth::world::available_visible_mineral_faces(registries, state),
        output,
    );
}

fn append_mineral_faces(
    registries: &Registries,
    from: Option<VoxelCoord>,
    faces: Vec<(VoxelCoord, deep_hearth::material::CommodityKey)>,
    output: &mut String,
) {
    for (site, commodity) in nearest_first(faces, from, |(site, _)| *site) {
        let _ = writeln!(
            output,
            "Visible mineral face: {} {} at {} (approach and aim: 'look at {} {} {}'; excavate with suitable gear)",
            name(registries, commodity),
            from.map_or_else(|| "unlocated".to_owned(), |from| bearing(from, site)),
            pos(site),
            site.x(),
            site.y(),
            site.z(),
        );
    }
}

pub(super) fn mineral_scan_report(
    registries: &Registries,
    state: &AppState,
    filter: &str,
) -> String {
    let mut output = String::from(
        "Deliberate mineral scan: up to 24 m horizontally and 16 m vertically. Only lit, unobstructed faces in generated terrain; no reserves or grade.\n",
    );
    let from = state.logistics().player().map(|player| player.position());
    if from.is_none()
        || !state
            .survival()
            .player()
            .is_some_and(|player| player.vitality() != deep_hearth::survival::Vitality::ZERO)
    {
        output.push_str("A living admitted player is required.\n");
        return output;
    }
    let filter = filter.to_ascii_lowercase();
    let faces = deep_hearth::world::scan_visible_mineral_faces(registries, state)
        .into_iter()
        .filter(|(_, commodity)| {
            name(registries, *commodity)
                .to_ascii_lowercase()
                .contains(&filter)
        })
        .collect::<Vec<_>>();
    if faces.is_empty() {
        output.push_str("No matching exposed face is visible. Try another slope or vantage point; absence is not established.\n");
    } else {
        append_mineral_faces(registries, from, faces, &mut output);
    }
    output
}

pub(super) fn copper_sight_report(
    registries: &Registries,
    state: &AppState,
    from: Option<VoxelCoord>,
    output: &mut String,
) {
    for site in nearest_first(
        deep_hearth::geology::visible_weathered_copper_sites(registries, state),
        from,
        |site| *site,
    ) {
        let _ = write!(
            output,
            "Copper-stained weathered rock {} at {}{} (stand at the site and use 'begin prospect copper METHOD'; inspect 'surveys' for methods)",
            from.map_or_else(|| "unlocated".to_owned(), |from| bearing(from, site)),
            pos(site),
            approach_hint(from, site),
        );
        if from == Some(site) {
            super::geology::append_local_survey_guidance(
                output,
                registries,
                state,
                deep_hearth::content::MATERIAL_COPPER,
            );
        }
        output.push('\n');
    }
}

fn tree_approach_hint(root: VoxelCoord, from: Option<VoxelCoord>, juvenile: bool) -> String {
    let adjacent = from.is_some_and(|at| {
        at.x()
            .abs_diff(root.x())
            .saturating_add(at.z().abs_diff(root.z()))
            == 1
            && at.y().abs_diff(root.y()) <= 1
    });
    match (juvenile, adjacent) {
        (true, true) => " (juvenile; use grove when beside it)".to_owned(),
        (true, false) => format!(
            " (juvenile; use grove when beside it; approach with 'trek beside {} {} {}')",
            root.x(),
            root.y(),
            root.z()
        ),
        (false, true) => format!(
            " (aim at trunk: 'look at {} {} {}' to preview felling)",
            root.x(),
            root.y(),
            root.z()
        ),
        (false, false) => format!(
            " (approach with 'trek beside {} {} {}')",
            root.x(),
            root.y(),
            root.z()
        ),
    }
}

pub fn look(registries: &Registries, state: &AppState, aim: Option<ViewDirection>) -> String {
    let mut output = status(registries, state);
    output.push_str(&adjacent_footing_report(registries, state));
    surface_sight_report(registries, state, &mut output);
    campfire_sight_report(registries, state, &mut output);
    placed_asset_report(registries, state, &mut output);
    let from = state.logistics().player().map(|player| player.position());
    copper_sight_report(registries, state, from, &mut output);
    mineral_sight_report(registries, state, from, &mut output);
    water_sight_report(registries, state, &mut output);
    // Exact-local access is not a sight ray. A roof or darkness can hide
    // a spring that the actor is physically standing at and can drink from.
    if let Some(report) = drink_sources_report(
        registries,
        state,
        &available_local_drink_sources(registries, state).collect::<Vec<_>>(),
    ) {
        output.push_str(&report);
    }
    output.push_str(&natural_spring_report(registries, state));
    for tree in nearest_first(
        available_visible_generated_trees(registries, state),
        from,
        |tree| tree.root(),
    ) {
        let root = tree.root();
        let hint = tree_approach_hint(root, from, tree.is_juvenile());
        let _ = writeln!(
            output,
            "Visible {} {} at {}{}",
            tree.species().name(),
            from.map_or_else(|| "unlocated".to_owned(), |from| bearing(from, root)),
            pos(root),
            hint,
        );
    }
    sensory::resident_report(registries, state, &mut output);
    output.push_str(&nearby_structure_report(registries, state));
    for scent in assess_player_forage_scents(registries, state) {
        let _ = writeln!(
            output,
            "Scent: {} (no exact location)",
            sensory::scent(scent),
        );
    }
    for footfall in available_nearby_kobold_footfalls(registries, state) {
        let _ = writeln!(output, "Heard: {}", sensory::footfall(footfall));
    }
    // The same patrol leg may leave multiple impressions. Keep its location,
    // heading and activity observable without flooding every 'look' with repeats.
    let tracks = group_track_descriptions(
        available_nearby_kobold_tracks(registries, state)
            .into_iter()
            .map(sensory::track),
    );
    for (track, count) in tracks {
        if count == 1 {
            let _ = writeln!(output, "Track: {track}");
        } else {
            let _ = writeln!(output, "Track: {track} ({count} impressions)");
        }
    }
    if let Some(aim) = aim {
        targeting::pointed_report(registries, state, aim, &mut output);
    }
    if let Ok(options) = player_surface_gathering_options(registries, state)
        && !options.is_empty()
    {
        output.push_str(&gather_options(registries, state, &options));
    }
    if let Some(runway) = assess_player_resting_provision_runway(registries, state) {
        let _ = writeln!(
            output,
            "At rest, hunger warning {}, thirst warning {}",
            runway_forecast(runway.hungry_in()),
            runway_forecast(runway.thirsty_in())
        );
        let _ = writeln!(
            output,
            "At rest without intake, reserve exhaustion: food {}, water {} (work and travel spend reserves faster; provision before exhaustion).",
            runway_forecast(runway.starving_in()),
            runway_forecast(runway.dehydrated_in()),
        );
    }
    if let Some(runway) = assess_player_unheated_comfort_runway(registries, state) {
        let heated = !deep_hearth::energy::project_player_nearby_warmth_sources(registries, state)
            .is_empty();
        let prefix = if heated {
            "If nearby heat is lost, at rest from current warmth"
        } else {
            "At rest without local heat"
        };
        let _ = writeln!(
            output,
            "{prefix}, cold warning {}; cover: {:?}{}",
            runway_forecast(runway.current()),
            runway.overhead_cover(),
            weather_forecast_notice(runway.current(), runway.weather_changes_in()),
        );
        if runway.current().is_some() && !heated {
            output.push_str("Inspect 'fire' for local campfire construction and fuel choices.\n");
        }
    }
    output
}

/// The unheated forecast assumes the current weather and airflow persist.
/// A new weather front or daylight phase can change the cooling rate on its
/// first authoritative tick; do not present a longer estimate as a promise.
fn weather_forecast_notice(cold_in: Option<TickSpan>, changes_in: Option<TickSpan>) -> String {
    let Some(change) = changes_in else {
        return String::new();
    };
    if cold_in.is_some_and(|cold| cold.value() < change.value()) {
        return String::new();
    }
    format!(
        "; weather may change in {} here (reassess then or after moving)",
        runway_label(Some(change.value()))
    )
}

/// Combine identical physical traces while retaining first-observed route order.
fn group_track_descriptions(tracks: impl IntoIterator<Item = String>) -> Vec<(String, usize)> {
    let mut grouped: Vec<(String, usize)> = Vec::new();
    for description in tracks {
        if let Some((_, count)) = grouped.iter_mut().find(|(label, _)| *label == description) {
            *count += 1;
        } else {
            grouped.push((description, 1));
        }
    }
    grouped
}

/// A missing finite estimate is not a promise that a warning will never occur.
fn runway_forecast(remaining: Option<TickSpan>) -> String {
    match remaining {
        Some(span) if span.value() > 0 => format!("in {}", runway_label(Some(span.value()))),
        Some(_) => "now".to_owned(),
        None => "not projected".to_owned(),
    }
}

pub(super) fn runway_label(slow_ticks: Option<u64>) -> String {
    let Some(ticks) = slow_ticks else {
        return "not projected".to_owned();
    };
    if ticks == 0 {
        return "now".to_owned();
    }
    let microseconds = u128::from(ticks)
        * u128::from(CONTROL_TICKS_PER_SIMULATION_TICK)
        * u128::from(CONTROL_TICK_DURATION.microseconds());
    let seconds = microseconds.div_ceil(1_000_000);
    if seconds >= 3_600 {
        format!("{}h {}m", seconds / 3_600, (seconds % 3_600) / 60)
    } else if seconds >= 60 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

/// Render one survival-owned freshness assessment consistently for loose
/// gathering opportunities and stored food cohorts.
fn freshness_label(freshness: FoodFreshness) -> String {
    match freshness {
        FoodFreshness::Fresh { remaining, .. } => format!(
            "fresh; estimated spoilage in {}",
            runway_label(Some(remaining.value()))
        ),
        FoodFreshness::Spoiled { .. } => "spoiled".to_owned(),
    }
}

#[cfg(test)]
#[path = "view_tests.rs"]
mod tests;
