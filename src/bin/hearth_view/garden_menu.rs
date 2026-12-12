//! Actor-local stewardship of living shrubs and juvenile trees.

use super::{Action, CraftRow};
use crate::icons::Icon;
use crate::scene::Scene;
use deep_hearth::content::{FORM_LOG, MATERIAL_WOOD};
use deep_hearth::material::CommodityKey;
use deep_hearth::spatial::{CubeFace, VoxelCoord};
use deep_hearth::surface::{ShrubTransplantError, player_shrub_options, player_shrub_plots};
use deep_hearth::world::{
    ForageGrowthBlocker, SaplingTransplantError, player_sapling_transplant_options,
};

fn direction(player: VoxelCoord, site: VoxelCoord) -> String {
    if player == site {
        return "Here".to_owned();
    }
    let level = VoxelCoord::new(site.x(), player.y(), site.z());
    let label = [
        (CubeFace::North, "N"),
        (CubeFace::South, "S"),
        (CubeFace::East, "E"),
        (CubeFace::West, "W"),
    ]
    .into_iter()
    .find_map(|(face, label)| (face.adjacent_voxel(player) == Some(level)).then_some(label))
    .unwrap_or("?");
    match site.y().cmp(&player.y()) {
        std::cmp::Ordering::Greater => format!("{label}+1"),
        std::cmp::Ordering::Less => format!("{label}-1"),
        std::cmp::Ordering::Equal => label.to_owned(),
    }
}

fn growth_status(blocker: Option<ForageGrowthBlocker>, fungal: bool) -> String {
    use ForageGrowthBlocker::*;
    match blocker {
        None => "conditions suitable".to_owned(),
        Some(Recovery { remaining_ticks }) => {
            let minutes = remaining_ticks.saturating_mul(36).div_ceil(600);
            if minutes >= 1440 {
                format!(
                    "recover at least {}d {}h {}m",
                    minutes / 1440,
                    minutes / 60 % 24,
                    minutes % 60
                )
            } else {
                format!("recover at least {minutes} min")
            }
        }
        Some(Temperature { millikelvin }) => format!(
            "temperature {:.1} C outside {}",
            f64::from(millikelvin) / 1000.0 - 273.15,
            if fungal { "7-26" } else { "10-30" }
        ),
        Some(NoRootReserve) => "no remaining root biomass".to_owned(),
        Some(InsufficientYield) => "no yield at current soil, light and moisture".to_owned(),
        Some(Season) => "outside growing season".to_owned(),
        Some(Light) => "needs daylight".to_owned(),
        Some(SoilOrObstruction) => "needs clear rootable soil".to_owned(),
        Some(NoGeneratedTerrain | NotDormant) => "not ready".to_owned(),
    }
}

fn handling_status(error: ShrubTransplantError) -> &'static str {
    use ShrubTransplantError::*;
    match error {
        HarvestFirst => "harvest first",
        DestinationBlocked => "blocked or non-rootable soil",
        PlayerMoving => "stop moving",
        NeedGround => "stand on ground",
        PlayerBusy => "finish work",
        PreparedStrike => "cancel strike",
        _ => "unavailable",
    }
}

pub(super) fn tree_handling_status(error: &SaplingTransplantError) -> &'static str {
    use SaplingTransplantError::*;
    match error {
        PlayerNotAdmitted | PlayerDead => "no living player",
        PlayerBusy => "finish work",
        PlayerMoving => "stop moving",
        PlayerAirborne => "stand on ground",
        PreparedStrikeActive => "cancel strike",
        SourceUnavailable { .. } => "no tree at source",
        SourceSupportsFixedFooting { .. } => "tree supports an occupant",
        TooMature { .. } => "too mature",
        SourceRemote { .. } | DestinationRemote { .. } => "roots must be beside you",
        DestinationBlocked { .. } => "blocked or unsuitable soil",
        WorldRevisionExhausted => "world cannot reserve another change",
    }
}

fn tree_rows(scene: &Scene, player: VoxelCoord) -> impl Iterator<Item = CraftRow> + '_ {
    player_sapling_transplant_options(&scene.registries, &scene.state)
        .into_iter()
        .map(move |option| {
            let status = option.blocker().map_or("ready", tree_handling_status);
            CraftRow {
                label: format!(
                    "Move {} > {} | {} juvenile | {status}",
                    direction(player, option.from()),
                    direction(player, option.to()),
                    option.species().name()
                ),
                icon: Icon::Material(CommodityKey::new(MATERIAL_WOOD, FORM_LOG)),
                action: option
                    .blocker()
                    .is_none()
                    .then_some(Action::Sapling(option)),
            }
        })
}

impl CraftRow {
    pub(crate) fn crop_watch_target(
        &self,
    ) -> Option<(deep_hearth::surface::SurfaceResourceId, VoxelCoord)> {
        match &self.action {
            Some(Action::WatchCrop(resource, position)) => Some((*resource, *position)),
            _ => None,
        }
    }
}

fn seepage_label(site: deep_hearth::world::ForageSiteConditions) -> String {
    site.seepage_ppm
        .map_or_else(|| "none".to_owned(), |ppm| format!("{}%", ppm / 10_000))
}

pub(super) fn rows(scene: &Scene) -> Vec<CraftRow> {
    let Some(player) = scene.state.logistics().player().map(|p| p.position()) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for option in
        deep_hearth::surface::player_annual_recovery_options(&scene.registries, &scene.state)
    {
        let name = scene
            .registries
            .materials()
            .commodity_name(option.commodity)
            .unwrap_or("seed");
        let status = option
            .blocker
            .map_or_else(|| "ready".to_owned(), |error| error.to_string());
        result.push(CraftRow {
            label: format!(
                "Recover 100 g {name} at {} | {status}",
                direction(player, option.position)
            ),
            icon: Icon::Material(option.commodity),
            action: option
                .blocker
                .is_none()
                .then_some(Action::RecoverAnnual(option.resource)),
        });
    }
    for option in
        deep_hearth::surface::player_annual_planting_options(&scene.registries, &scene.state)
    {
        let name = scene
            .registries
            .materials()
            .commodity_name(option.stack.commodity())
            .unwrap_or("seed");
        let status = option
            .blocker
            .map_or_else(|| "ready".to_owned(), |error| error.to_string());
        result.push(CraftRow {
            label: format!(
                "Plant 100 g {name} > {} | fertility {}% | {status}",
                direction(player, option.position),
                option.fertility_ppm / 10_000
            ),
            icon: Icon::Material(option.stack.commodity()),
            action: option
                .blocker
                .is_none()
                .then_some(Action::PlantAnnual(option.stack, option.position)),
        });
    }
    for plot in player_shrub_plots(&scene.registries, &scene.state) {
        let name = scene
            .registries
            .materials()
            .commodity_name(plot.commodity)
            .unwrap_or("shrub");
        let status = if plot.ripe {
            "ripe; gather".to_owned()
        } else {
            growth_status(
                plot.growth,
                plot.commodity.material() == deep_hearth::content::MATERIAL_EDIBLE_FUNGI,
            )
        };
        result.push(CraftRow {
            label: format!(
                "{} {name}{} | {status}",
                direction(player, plot.position),
                if plot.transplanted_at.is_some() {
                    " (moved)"
                } else {
                    ""
                }
            ),
            icon: Icon::Material(plot.commodity),
            action: None,
        });
        if let Some(forecast) = plot.forecast {
            result.push(CraftRow {
                label: format!(
                    "{} yield estimate ~{:.3} g | dry {:.3} g | water {:.3} ml",
                    direction(player, plot.position),
                    forecast.total_crop.milligrams() as f64 / 1000.0,
                    forecast.dry_crop.milligrams() as f64 / 1000.0,
                    forecast.water_uptake.microliters() as f64 / 1000.0
                ),
                icon: Icon::Material(plot.commodity),
                action: None,
            });
        }
        if plot.can_watch() {
            let blocker = crate::live::local_watch_start_blocker(scene);
            result.push(CraftRow {
                label: format!(
                    "Watch crop {} {name} | {}",
                    direction(player, plot.position),
                    blocker.unwrap_or("ready")
                ),
                icon: Icon::Material(plot.commodity),
                action: blocker
                    .is_none()
                    .then_some(Action::WatchCrop(plot.resource, plot.position)),
            });
        }
    }
    for option in player_shrub_options(&scene.registries, &scene.state) {
        let name = scene
            .registries
            .materials()
            .commodity_name(option.commodity)
            .unwrap_or("shrub");
        let status = option.blocker.map_or("ready", handling_status);
        result.push(CraftRow {
            label: format!(
                "Move {} > {} | {name}{} | {status}",
                direction(player, option.from),
                direction(player, option.to),
                option.sites.map_or_else(String::new, |(from, to)| format!(
                    " | soil {}>{}% | seepage {}>{}",
                    from.soil_ppm / 10_000,
                    to.soil_ppm / 10_000,
                    seepage_label(from),
                    seepage_label(to),
                ))
            ),
            icon: Icon::Material(option.commodity),
            action: option.blocker.is_none().then_some(Action::Shrub(option)),
        });
    }
    result.extend(tree_rows(scene, player));
    result
}
