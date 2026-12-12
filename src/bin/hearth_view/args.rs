//! Command-line options for the block-world viewer.

use std::path::PathBuf;

use crate::crafting::Menu;
use deep_hearth::core::time::Season;
use deep_hearth::meshing::ModelGallery;
use deep_hearth::world::HabitatKind;

pub const USAGE: &str = "\
hearth-view: render a generated or saved Deep Hearth world

Usage: hearth-view [options]

  --play                live first-person control through the simulation (default preview only)
  --load <file>         read a validated JSON save without modifying it
  --save-to <file>      publish a new save on normal exit in live mode (never overwrite)
  --browse-saves        open saved-world browser at live startup
  --compress-saves      gzip-compress new checkpoints and --save-to output
  --menu <name>         open inventory | recipes | catalog | handbook | assembly | gather | storage | garden | thermal | provisions | geology | power | powered-ore | powered-craft | structures at live startup
  --find <text>         initial catalog/handbook filter (requires --play --menu catalog or handbook)
  --seed <u64>          world seed (default 1)
  --habitat <name>      damp-grove | mixed-woodland | dry-scrub (default any)
  --radius <chunks>     generated chunk radius around the spawn, 1-16 (preview default 6, live default 1)
  --season <name>       spring | summer | autumn | winter (default summer)
  --hour <0-24>         hours since dawn on the simulation day cycle (default 4)
  --yaw <degrees>       initial camera heading, 0 looks toward +Z (default 35)
  --pitch <degrees>     initial camera pitch (preview default -18, live default 0)
  --rise <blocks>       initial camera height above the spawn eye (default 14)
  --offset-x <blocks>   initial camera offset east from spawn (default 0)
  --offset-z <blocks>   initial camera offset south from spawn (default 0)
  --screenshot <file>   render one frame to a PNG file and exit
  --animation-time <s> fixed visual animation time for a screenshot (default 0)
  --gallery <name>    isolated asset review: kobolds | tools | variants | machines-N | storage-N | energy-N | materials-N | structures | utilities\n  --size <W>x<H>        screenshot size (default 1600x900)
  --benchmark-frames <N>  measure N synchronized frames before a screenshot (0-120)

Window controls: click to capture the mouse, Esc to release, WASD to move, Space/C to rise
and sink, Shift to move faster, [ and ] to change the hour, T to let time run.\n\
Live --play: WASD walk, Space jump, C crouch, Shift sprint, Ctrl climb; mouse break/use,\n\
1-9 slots, Q drop, E inventory, F recipes, G assembly, H gather, T storage, J garden, K thermal, L provisions and den agreements, M geology, P power, O powered ore, U powered craft, N structures, R respawn. Hold V to accelerate scheduled work or a selected local watch while stationary.\n\
Menus: arrows select, Enter act, B settle to a work boundary, Escape close.\n\
Local menus: / searches visible labels, Enter confirms, Backspace clears, PageUp/PageDown and Home/End navigate.\n\
L provisions: Y on food sets an exact meal portion; Home then Enter serves the draft, Delete clears; X takes one exact portion.\n\
Storage: enable rain or connect a ground jar, select Watch jar (X for exact mL target), click to resume and hold V.\n\
K thermal: Enter starts one smelt charge; X on eligible Smelt rows queues an exact count. Resume or cancel the assigned order at the top.\n\
Power/thermal: select Watch H... empty for passive discharge or Watch #... cool for hot solids on open ground; click to resume and hold V.\n\
I opens the read-only recipe book; / searches, Enter confirms, Backspace clears, PageUp/PageDown scroll.\n\
F1 opens the material handbook; / filters names, Enter opens the selected entry, Backspace returns to the list.\n\
Combat outside menus: Z shove (empty hand), X strike, Y prepare, B release, Backspace cancel.\n\
F5 pauses and publishes a new checkpoint in saves/ (resume with --load); never overwrites.\n\
F8 browses saves; Enter twice restores the selection, Esc closes. F9 restores the last saved/restored checkpoint with confirmation.\n\
Escape releases mouse and pauses outside menus; click to resume.";

#[derive(Clone, Debug)]
pub struct Options {
    pub seed: u64,
    pub play: bool,
    pub load: Option<PathBuf>,
    pub save_to: Option<PathBuf>,
    pub browse_saves: bool,
    pub compress_saves: bool,
    pub menu: Option<Menu>,
    pub reference_filter: Option<String>,
    pub habitat: Option<HabitatKind>,
    pub radius: i64,
    pub season: Option<Season>,
    pub hour: Option<f32>,
    pub yaw_degrees: f32,
    pub pitch_degrees: f32,
    pub rise: f32,
    pub offset_x: f32,
    pub offset_z: f32,
    pub screenshot: Option<PathBuf>,
    pub benchmark_frames: u32,
    pub animation_time: f32,
    pub gallery: Option<ModelGallery>,
    pub width: u32,
    pub height: u32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 1,
            play: false,
            load: None,
            save_to: None,
            browse_saves: false,
            compress_saves: false,
            menu: None,
            reference_filter: None,
            habitat: None,
            radius: 6,
            season: None,
            hour: None,
            yaw_degrees: 35.0,
            pitch_degrees: -18.0,
            rise: 14.0,
            offset_x: 0.0,
            offset_z: 0.0,
            screenshot: None,
            benchmark_frames: 0,
            animation_time: 0.0,
            gallery: None,
            width: 1600,
            height: 900,
        }
    }
}

pub enum Parsed {
    Run(Options),
    Help,
}

pub fn parse(mut args: impl Iterator<Item = String>) -> Result<Parsed, String> {
    let mut options = Options::default();
    let mut seed_given = false;
    let mut radius_given = false;
    let mut pitch_given = false;
    while let Some(flag) = args.next() {
        if flag == "--help" || flag == "-h" {
            return Ok(Parsed::Help);
        }
        if flag == "--play" {
            options.play = true;
            continue;
        }
        if flag == "--browse-saves" {
            options.browse_saves = true;
            continue;
        }
        if flag == "--compress-saves" {
            options.compress_saves = true;
            continue;
        }
        let value = args
            .next()
            .ok_or_else(|| format!("{flag} requires a value"))?;
        seed_given |= flag == "--seed";
        radius_given |= flag == "--radius";
        pitch_given |= flag == "--pitch";
        apply(&mut options, &flag, &value)?;
    }
    validate_options(&options, seed_given)?;
    if options.play {
        if !radius_given {
            options.radius = 1;
        }
        if !pitch_given {
            options.pitch_degrees = 0.0;
        }
    }
    Ok(Parsed::Run(options))
}

fn validate_options(options: &Options, seed_given: bool) -> Result<(), String> {
    if options.play
        && (options.gallery.is_some() || options.season.is_some() || options.hour.is_some())
    {
        return Err("--play uses the real world clock and cannot be combined with --gallery, --season or --hour".to_owned());
    }
    if !options.play && (options.save_to.is_some() || options.menu.is_some()) {
        return Err("--save-to and --menu require --play".to_owned());
    }
    if options.compress_saves && !options.play {
        return Err("--compress-saves requires --play".to_owned());
    }
    if options.browse_saves && (!options.play || options.menu.is_some()) {
        return Err("--browse-saves requires --play without --menu".to_owned());
    }
    if options.reference_filter.is_some()
        && (!options.play || !options.menu.is_some_and(Menu::is_reference))
    {
        return Err("--find requires --play --menu catalog or handbook".to_owned());
    }
    if options.benchmark_frames > 0 && options.screenshot.is_none() {
        return Err("--benchmark-frames requires --screenshot".to_owned());
    }
    if options.load.is_some()
        && (seed_given || options.habitat.is_some() || options.gallery.is_some())
    {
        return Err("--load cannot be combined with --seed, --habitat or --gallery".to_owned());
    }
    Ok(())
}

fn apply(options: &mut Options, flag: &str, value: &str) -> Result<(), String> {
    match flag {
        "--seed" => options.seed = number(flag, value)?,
        "--load" => options.load = Some(PathBuf::from(value)),
        "--save-to" => options.save_to = Some(PathBuf::from(value)),
        "--find" => {
            if value.trim().is_empty()
                || value.len() > crate::live::REFERENCE_QUERY_MAX_LEN
                || !value.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            {
                return Err(
                    "--find requires 1-48 printable ASCII characters (not all spaces)".to_owned(),
                );
            }
            options.reference_filter = Some(value.to_owned());
        }
        "--menu" => {
            options.menu = Some(match value {
                "inventory" => Menu::Inventory,
                "recipes" => Menu::Recipes,
                "catalog" => Menu::Catalog,
                "handbook" => Menu::Handbook,
                "assembly" => Menu::Assembly,
                "gather" => Menu::Gather,
                "storage" => Menu::Storage,
                "garden" => Menu::Garden,
                "thermal" => Menu::Thermal,
                "provisions" => Menu::Provisions,
                "geology" => Menu::Geology,
                "power" => Menu::Power,
                "powered-ore" => Menu::PoweredOre,
                "powered-craft" => Menu::PoweredCraft,
                "structures" => Menu::Structures,
                _ => return Err(format!("unknown live menu {value:?}")),
            })
        }
        "--habitat" => {
            options.habitat = Some(match value {
                "damp-grove" => HabitatKind::DampGrove,
                "mixed-woodland" => HabitatKind::MixedWoodland,
                "dry-scrub" => HabitatKind::DryScrub,
                _ => return Err(format!("unknown habitat {value:?}")),
            })
        }
        "--radius" => {
            options.radius = number(flag, value)?;
            if !(1..=16).contains(&options.radius) {
                return Err("--radius must be between 1 and 16 chunks".to_owned());
            }
        }
        "--season" => options.season = Some(season(value)?),
        "--hour" => {
            let hour = finite_number(flag, value)?;
            if !(0.0..=24.0).contains(&hour) {
                return Err("--hour must be between 0 and 24".to_owned());
            }
            options.hour = Some(hour);
        }
        "--yaw" => options.yaw_degrees = finite_number(flag, value)?.rem_euclid(360.0),
        "--pitch" => options.pitch_degrees = finite_number(flag, value)?.clamp(-89.0, 89.0),
        "--rise" => options.rise = finite_number(flag, value)?,
        "--offset-x" => options.offset_x = finite_number(flag, value)?,
        "--offset-z" => options.offset_z = finite_number(flag, value)?,
        "--screenshot" => options.screenshot = Some(PathBuf::from(value)),
        "--size" => (options.width, options.height) = size(value)?,
        "--gallery" => {
            options.gallery = Some(match value {
                "kobolds" => ModelGallery::Kobolds,
                "tools" => ModelGallery::Tools,
                "variants" => ModelGallery::Variants,
                "structures" => ModelGallery::Structures,
                "utilities" => ModelGallery::Utilities,
                _ => paged_gallery(value)?,
            })
        }
        "--animation-time" => {
            options.animation_time = finite_number(flag, value)?;
            if !(0.0..=3600.0).contains(&options.animation_time) {
                return Err("--animation-time must be between 0 and 3600".to_owned());
            }
        }
        "--benchmark-frames" => {
            options.benchmark_frames = number(flag, value)?;
            if options.benchmark_frames > 120 {
                return Err("--benchmark-frames must be 0-120".to_owned());
            }
        }
        _ => return Err(format!("unknown option {flag}; see --help")),
    }
    Ok(())
}

fn paged_gallery(value: &str) -> Result<ModelGallery, String> {
    let (name, page) = value
        .rsplit_once('-')
        .ok_or_else(|| format!("unknown gallery {value:?}"))?;
    let page = page
        .parse::<u8>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .ok_or_else(|| format!("invalid gallery page {value:?}"))?;
    match name {
        "machines" => Ok(ModelGallery::Machines(page)),
        "storage" => Ok(ModelGallery::Storage(page)),
        "energy" => Ok(ModelGallery::Energy(page)),
        "materials" => Ok(ModelGallery::Materials(page)),
        _ => Err(format!("unknown gallery {value:?}")),
    }
}

fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value
        .parse()
        .map_err(|_| format!("{flag} expects a number, got {value:?}"))
}

fn finite_number(flag: &str, value: &str) -> Result<f32, String> {
    let parsed = number::<f32>(flag, value)?;
    if !parsed.is_finite() {
        return Err(format!("{flag} requires a finite number"));
    }
    Ok(parsed)
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;

fn season(value: &str) -> Result<Season, String> {
    match value.to_ascii_lowercase().as_str() {
        "spring" => Ok(Season::Spring),
        "summer" => Ok(Season::Summer),
        "autumn" | "fall" => Ok(Season::Autumn),
        "winter" => Ok(Season::Winter),
        _ => Err(format!("unknown season {value:?}")),
    }
}

fn size(value: &str) -> Result<(u32, u32), String> {
    let (width, height) = value
        .split_once('x')
        .ok_or_else(|| format!("--size expects WxH, got {value:?}"))?;
    let width: u32 = number("--size", width)?;
    let height: u32 = number("--size", height)?;
    if !(64..=8192).contains(&width) || !(64..=8192).contains(&height) {
        return Err("--size dimensions must be between 64 and 8192".to_owned());
    }
    Ok((width, height))
}
