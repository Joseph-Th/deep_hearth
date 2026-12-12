//! Local woodland stewardship over the world owner's existing transplant operation.

use std::fmt::Write as _;

use deep_hearth::content::{MATERIAL_EDIBLE_FUNGI, MATERIAL_WILD_TUBERS};
use deep_hearth::material::MaterialId;
use deep_hearth::spatial::{CubeFace, VoxelCoord};
use deep_hearth::surface::{
    player_shrub_options, player_shrub_plot, player_shrub_plots, validate_transplant_shrub,
};
use deep_hearth::survival::Vitality;
use deep_hearth::world::ForageGrowthBlocker;
use deep_hearth::world::{
    SaplingTransplantError, player_sapling_transplant_options, validate_transplant_juvenile,
};
use deep_hearth::{AppState, Registries};

use super::view;

const FACES: [(CubeFace, &str); 4] = [
    (CubeFace::North, "n"),
    (CubeFace::South, "s"),
    (CubeFace::East, "e"),
    (CubeFace::West, "w"),
];

fn direction(from: VoxelCoord, to: VoxelCoord) -> &'static str {
    FACES
        .iter()
        .find(|(face, _)| face.adjacent_voxel(from) == Some(to))
        .map_or("?", |(_, label)| label)
}

fn position(from: VoxelCoord, choice: &str) -> Result<VoxelCoord, String> {
    FACES
        .iter()
        .find(|(_, label)| *label == choice)
        .and_then(|(face, _)| face.adjacent_voxel(from))
        .ok_or_else(|| "choose n, s, e or w at your current standing cell".to_owned())
}

fn blocker(error: &SaplingTransplantError) -> &'static str {
    match error {
        SaplingTransplantError::PlayerNotAdmitted | SaplingTransplantError::PlayerDead => {
            "no living player"
        }
        SaplingTransplantError::PlayerBusy => "finish current work first",
        SaplingTransplantError::PlayerMoving => "stop moving; use wait 10",
        SaplingTransplantError::PlayerAirborne => "stand on fixed ground",
        SaplingTransplantError::PreparedStrikeActive => "cancel prepared strike first",
        SaplingTransplantError::SourceUnavailable { .. } => "no tree at the adjacent source",
        SaplingTransplantError::SourceSupportsFixedFooting { .. } => {
            "tree supports an existing physical occupant"
        }
        SaplingTransplantError::TooMature { .. } => "tree is too mature to transplant",
        SaplingTransplantError::SourceRemote { .. }
        | SaplingTransplantError::DestinationRemote { .. } => {
            "both roots must be beside you within one metre of your footing"
        }
        SaplingTransplantError::DestinationBlocked { .. } => {
            "destination needs clear, rootable soil and space without occupants"
        }
        SaplingTransplantError::WorldRevisionExhausted => "world cannot reserve another change",
    }
}

fn standing_position(state: &AppState) -> Result<VoxelCoord, String> {
    if state
        .survival()
        .player()
        .is_none_or(|player| player.vitality() == Vitality::ZERO)
    {
        return Err("no living player".to_owned());
    }
    state
        .logistics()
        .player()
        .map(|player| player.position())
        .ok_or_else(|| "no admitted player".to_owned())
}

pub(super) fn catalog(registries: &Registries, state: &AppState) -> Result<String, String> {
    let from = standing_position(state)?;
    let mut out = String::from(
        "Local woodland (transplant FROM TO; n/s/e/w, optionally +1 or -1 for height):\n",
    );
    let options = player_sapling_transplant_options(registries, state);
    if options.is_empty() {
        out.push_str(
            "  No adjacent juvenile tree. Find a visible juvenile and stand beside its root.\n",
        );
    }
    for option in options {
        let _ = writeln!(
            out,
            "  transplant {} {} | {} juvenile, {} g dry wood | {}",
            terrace_direction(from, option.from()),
            terrace_direction(from, option.to()),
            option.species().name(),
            view::grams(option.wood()),
            option.blocker().map_or("ready", blocker)
        );
    }
    Ok(out)
}

fn terrace_direction(player: VoxelCoord, site: VoxelCoord) -> String {
    if player == site {
        return "here".to_owned();
    }
    let level = VoxelCoord::new(site.x(), player.y(), site.z());
    let label = direction(player, level);
    match site.y().cmp(&player.y()) {
        std::cmp::Ordering::Greater => format!("{label}+1"),
        std::cmp::Ordering::Less => format!("{label}-1"),
        std::cmp::Ordering::Equal => label.to_owned(),
    }
}

fn terrace_position(player: VoxelCoord, choice: &str) -> Result<VoxelCoord, String> {
    let (direction, dy) = if let Some(direction) = choice.strip_suffix("+1") {
        (direction, 1)
    } else if let Some(direction) = choice.strip_suffix("-1") {
        (direction, -1)
    } else {
        (choice, 0)
    };
    let level = position(player, direction)?;
    let y = level
        .y()
        .checked_add(dy)
        .ok_or("root coordinate overflow")?;
    Ok(VoxelCoord::new(level.x(), y, level.z()))
}

fn growth_label(blocker: Option<ForageGrowthBlocker>, fungal: bool) -> String {
    use ForageGrowthBlocker::*;
    match blocker {
        None => "current conditions allow ripening; check after the next weather front".to_owned(),
        Some(Recovery { remaining_ticks }) => format!(
            "recovering; at least {} more",
            super::activity::gathering_duration(remaining_ticks)
        ),
        Some(Temperature { millikelvin }) => format!(
            "outside ripening temperature ({} C; needs {} C)",
            view::celsius(deep_hearth::core::quantity::Temperature::from_millikelvin(
                millikelvin
            )),
            if fungal { "7-26" } else { "10-30" }
        ),
        Some(NoRootReserve) => "no remaining root biomass".to_owned(),
        Some(InsufficientYield) => {
            "no harvestable yield under current soil, light and moisture".to_owned()
        }
        Some(Season) => "outside the growing season".to_owned(),
        Some(SoilOrObstruction) => "needs intact rootable soil and clear ground".to_owned(),
        Some(Light) => "too shaded to ripen; needs daylight".to_owned(),
        Some(NoGeneratedTerrain | NotDormant) => "not currently able to ripen".to_owned(),
    }
}

fn seepage_label(site: deep_hearth::world::ForageSiteConditions) -> String {
    site.seepage_ppm
        .map_or_else(|| "no basin".to_owned(), |ppm| format!("{}%", ppm / 10_000))
}

fn transplant_verb(material: MaterialId) -> &'static str {
    match material {
        MATERIAL_EDIBLE_FUNGI => "fungus",
        MATERIAL_WILD_TUBERS => "tuber",
        _ => "shrub",
    }
}

pub(super) fn garden(registries: &Registries, state: &AppState) -> Result<String, String> {
    let player = standing_position(state)?;
    let mut out = String::from(
        "Local garden (plant STACK SITE; recover-seed SITE; shrub, fungus or tuber FROM TO; source here/n/s/e/w, destination n/s/e/w; append +1 or -1 for height; wait crop SITE [MINUTES] watches a recovering plot):\n",
    );
    out.push_str("Plant 100 g of fresh carried grain or legumes into an adjacent clear soil plot. Choose its stack number from inventory. Annual crops need at least ten days and suitable growing conditions; save seed from the harvest to sow again.\n");
    let plots = player_shrub_plots(registries, state);
    for option in deep_hearth::surface::player_annual_recovery_options(registries, state) {
        let name = view::name(registries, option.commodity);
        let status = option
            .blocker
            .map_or_else(|| "ready".to_owned(), |error| error.to_string());
        let _ = writeln!(
            out,
            "  recover-seed {} | 100 g {name} | {status}",
            terrace_direction(player, option.position)
        );
    }
    for option in deep_hearth::surface::player_annual_planting_options(registries, state) {
        let name = view::name(registries, option.stack.commodity());
        let status = option
            .blocker
            .map_or_else(|| "ready".to_owned(), |error| error.to_string());
        let _ = writeln!(
            out,
            "  plant {} {} | 100 g {name} | fertility {}% | {status}",
            option.stack_index,
            terrace_direction(player, option.position),
            option.fertility_ppm / 10_000
        );
    }
    if plots.is_empty() {
        out.push_str("  No living crop here or beside you. Gather wild seed to sow, or find a depleted shrub, tuber patch or fungal colony to move.\n");
    }
    for plot in plots {
        let name = registries
            .materials()
            .commodity_name(plot.commodity)
            .unwrap_or("shrub");
        let site = terrace_direction(player, plot.position);
        let status = if plot.ripe {
            "ripe crop; stand on the patch and gather".to_owned()
        } else {
            growth_label(
                plot.growth,
                plot.commodity.material() == MATERIAL_EDIBLE_FUNGI,
            )
        };
        let _ = writeln!(
            out,
            "  {site}: {name}{} | {status}{}",
            if plot.transplanted_at.is_some() {
                " (transplanted)"
            } else {
                ""
            },
            if plot.can_watch() {
                " | wait crop available"
            } else {
                ""
            }
        );
        if let Some(forecast) = plot.forecast {
            let _ = writeln!(
                out,
                "    Isolated yield estimate after recovery at current conditions: {} g (dry {} g; {} ml temporary root-water uptake). Not reserved; weather and competing roots may change yield.",
                view::grams(forecast.total_crop),
                view::grams(forecast.dry_crop),
                view::milliliters(forecast.water_uptake),
            );
        }
    }
    for option in player_shrub_options(registries, state) {
        let name = registries
            .materials()
            .commodity_name(option.commodity)
            .unwrap_or("shrub");
        let status = option
            .blocker
            .map_or_else(|| "ready".to_owned(), |error| error.to_string());
        let _ = writeln!(
            out,
            "  {} {} {} | {name} | {status}",
            transplant_verb(option.commodity.material()),
            terrace_direction(player, option.from),
            terrace_direction(player, option.to)
        );
        if let Some((from, to)) = option.sites {
            let _ = writeln!(
                out,
                "    soil {}% -> {}%; basin seepage {} -> {}",
                from.soil_ppm / 10_000,
                to.soil_ppm / 10_000,
                seepage_label(from),
                seepage_label(to)
            );
        }
    }
    out.push_str("Seepage compares current soil-connected basin potential, not soil water content. Returning water to a connected natural basin can improve yield; inspect 'water' at the basin to pour from a jar.\n");
    out.push_str("Moving a stripped shrub, harvested tuber patch or fungal colony retains its finite living biomass and restarts recovery. Tubers need at least one day; fungi can replenish from soil-connected exposed organic waste. Transplanting creates no new biomass.\n");
    Ok(out)
}

/// Watch the selected living crop, with the same bounded safety attention
/// as other passive local watches. No growth or water is reserved.
pub(super) fn wait_crop(
    session: &mut super::Session,
    site: &str,
    minutes: Option<&str>,
) -> Result<String, String> {
    use super::stepping::{TimedStop, TimedWaitMode};
    use deep_hearth::simulation::PlayerDirectControlInput;
    let minutes = match minutes {
        None => 60,
        Some(raw) => raw
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=720).contains(n))
            .ok_or("crop watch duration must be 1 to 720 minutes")?,
    };
    let limit = minutes * (super::activity::COMPLETION_WAIT_LIMIT / 60);
    let player = standing_position(&session.state)?;
    let position = if site == "here" {
        player
    } else {
        terrace_position(player, site)?
    };
    let plot = player_shrub_plots(&session.registries, &session.state)
        .into_iter()
        .find(|plot| plot.position == position)
        .ok_or("Select a living local plot from 'garden'")?;
    if plot.ripe {
        return Ok("Selected crop is already ripe; stand on the patch and gather.\n".to_owned());
    }
    let fungal = plot.commodity.material() == MATERIAL_EDIBLE_FUNGI;
    if !plot.can_watch() {
        return Err(format!(
            "Crop watch blocked: {}",
            growth_label(plot.growth, fungal)
        ));
    }
    if session.state.player_work().active().is_some()
        || session.state.logistics().has_pending_direct_action()
    {
        return Err("finish active or queued work before a crop watch".to_owned());
    }
    if view::urgency(&session.registries, &session.state)
        .is_none_or(view::Urgency::requires_provisions_or_warmth)
    {
        return Err("resolve current survival warnings before a crop watch".to_owned());
    }
    let report = session.advance_many_with_report(
        PlayerDirectControlInput::NEUTRAL,
        limit,
        false,
        TimedWaitMode::Crop(plot.resource, position),
    )?;
    let mut out = report.output;
    let Some(updated) =
        player_shrub_plot(&session.registries, &session.state, plot.resource, position)
    else {
        out.push_str("Crop watch interrupted: selected plot no longer locally observable.\n");
        return Ok(out);
    };
    if updated.ripe {
        out.push_str("Selected crop is now ripe; stand on the patch and gather.\n");
    } else {
        let reason = if report.stop == TimedStop::Interrupted {
            "Crop watch interrupted".to_owned()
        } else if minutes == 60 {
            "Crop watch reached its one-hour limit".to_owned()
        } else {
            format!("Crop watch reached its {minutes}-minute limit")
        };
        let _ = writeln!(
            out,
            "{reason}: {}. Reassess with 'garden'.",
            growth_label(updated.growth, fungal)
        );
    }
    Ok(out)
}

pub(super) fn recover_seed(
    registries: &Registries,
    state: &mut AppState,
    site: &str,
) -> Result<String, String> {
    let player = standing_position(state)?;
    let position = if site == "here" {
        player
    } else {
        terrace_position(player, site)?
    };
    let option = deep_hearth::surface::player_annual_recovery_options(registries, state)
        .into_iter()
        .find(|option| option.position == position)
        .ok_or("no dormant annual seed at that local plot")?;
    deep_hearth::surface::recover_annual_seed(registries, state, option.resource)
        .map_err(|error| error.to_string())?;
    Ok(format!(
        "Recovered 100 g of original seed at {site}; plot cleared.\n{}",
        garden(registries, state)?
    ))
}

pub(super) fn plant(
    registries: &Registries,
    state: &mut AppState,
    stack: &str,
    site: &str,
) -> Result<String, String> {
    let player = standing_position(state)?;
    let destination = terrace_position(player, site)?;
    let inventory = deep_hearth::logistics::project_player_inventory(registries, state)
        .map_err(|e| e.to_string())?;
    let index = stack
        .parse::<usize>()
        .ok()
        .and_then(|index| index.checked_sub(1))
        .ok_or("choose a carried seed stack number from inventory")?;
    let stack = inventory
        .carried()
        .stacks()
        .get(index)
        .ok_or("no such carried stack")?;
    let name = view::name(registries, stack.commodity());
    deep_hearth::surface::plant_annual_crop(registries, state, stack, destination)
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "Planted 100 g {name} at {site}.\n{}",
        garden(registries, state)?
    ))
}

pub(super) fn transplant_shrub(
    registries: &Registries,
    state: &mut AppState,
    source: &str,
    destination: &str,
    verb: &str,
) -> Result<String, String> {
    let player = standing_position(state)?;
    let from = if source == "here" {
        player
    } else {
        terrace_position(player, source)?
    };
    let to = terrace_position(player, destination)?;
    let plan = validate_transplant_shrub(registries, state, from, to)
        .map_err(|error| error.to_string())?;
    if transplant_verb(plan.commodity().material()) != verb {
        return Err(
            "Use the shrub, fungus or tuber command matching the source shown in garden."
                .to_owned(),
        );
    }
    plan.commit(registries, state)
        .map_err(|error| error.to_string())?;
    let kind = match verb {
        "fungus" => "harvested fungal colony",
        "tuber" => "harvested tuber patch",
        _ => "stripped shrub",
    };
    Ok(format!(
        "Transplanted {kind} from {source} to {destination}. Living biomass is retained; recovery restarts.\n{}",
        garden(registries, state)?
    ))
}

pub(super) fn transplant(
    registries: &Registries,
    state: &mut AppState,
    source: &str,
    destination: &str,
) -> Result<String, String> {
    let player = standing_position(state)?;
    let from = terrace_position(player, source)?;
    let to = terrace_position(player, destination)?;
    let outcome = validate_transplant_juvenile(registries, state, from, to)
        .map_err(|e| blocker(&e).to_owned())?
        .commit(registries, state)
        .map_err(|e| format!("transplant could not commit: {e:?}"))?;
    Ok(format!(
        "Transplanted juvenile from {source} to {destination} ({} g living dry wood). Growth continues at the new site.\n",
        view::grams(outcome.wood())
    ))
}
