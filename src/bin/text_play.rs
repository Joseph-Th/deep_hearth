//! Line-oriented, production-backed wilderness play adapter.

mod save_loading;
mod save_publication;

#[path = "text_play/mod.rs"]
mod text_play;

use std::hash::{BuildHasher, Hasher};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use deep_hearth::world::HabitatKind;
use text_play::Session;

struct Arguments {
    seed: Option<u64>,
    load: Option<String>,
    script: Option<PathBuf>,
    natural: bool,
    random: bool,
    habitat: Option<HabitatKind>,
}

fn usage() -> &'static str {
    "Deep Hearth text play\n\
     cargo run --locked --bin text-play -- [--seed NUMBER] [--natural] [--habitat dry|mixed|damp] [--script FILE]\n\
     cargo run --locked --bin text-play -- --random [--habitat dry|mixed|damp] [--script FILE]\n\
     cargo run --locked --bin text-play -- --load SLOT [--script FILE]\n\
     --natural uses seeded ecology, without guaranteed starter resources.\n\
     --random starts a natural world with a fresh, printed seed.\n\
     --habitat chooses a real region to test a specific resource/climate challenge.\n\
     Commands: help, look [direction], status, inventory, quarry, gather, gather N [decimal grams|max],\n\
     gather N [decimal grams|max] repeat COUNT (up to 32 batches; stops at interruptions), gather N total GRAMS [to CONTAINER] (target across up to 32 batches), gather N max to CONTAINER (local staging), cancel-gather (abandon unfinished gathering), cancel-work (stop interruptible personal work), sleep [MINUTES], wake,\n\
     eat, eat STACK|C:STACK|NAME [grams], meal STACK GRAMS [STACK GRAMS ...], drink [SOURCE [ML]], water, jar create [stone|travel|bank|basin] [from CONTAINER] [take for portable jars]|extend N [from CONTAINER]|reduce N [to CONTAINER]|take N|drop|recover N [to CONTAINER]|collect N|stop-rain N, wait collect N ML|fill, pour SOURCE DEST ML|fill, pour-down ROUTE ML|fill, scoop ROUTE ML|fill, grove, transplant FROM TO (n/s/e/w optionally +1/-1), garden, plant STACK SITE, recover-seed SITE, wait crop SITE [MINUTES], shrub|fungus|tuber FROM TO (source here/n/s/e/w; cardinal directions optionally +1/-1),\n\
     materials NAME, recipes [all|find NAME], craft PROCESS_ID [batches] [from STACK|C:STACK] [with TOOL | at STATION] [to pack|CONTAINER] [waste CONTAINER], resume-work JOB_ID (after wait boundary),\n\
     begin craft|gather|prospect|mine|dress|build-at|heat|generate|machine|crush|separate|screen|smelt|service ... (align to next work boundary),\n\
     begin eat STACK|C:STACK|NAME GRAMS, begin meal STACK GRAMS [STACK GRAMS ...], begin drink SOURCE ML (align exact intake),\n\
     work craft|gather|prospect|mine|dress|build-at|eat|meal|drink ... (align, start and wait for one personal task; stops at interruptions),\n\
     surveys [width], prospect MATERIAL METHOD [width] [with TOOL | at STATION], knowledge [width],\n\
     mine, mine MATERIAL GRAMS with TOOL [using METHOD] [to CONTAINER] [repeat COUNT], ore, dress PROCESS STACK|C:STACK GRAMS [with TOOL | at STATION] [to CONTAINER|pack] [waste CONTAINER|pack] [repeat COUNT],\n\
     gear [all|find NAME], assemble ID [from CONTAINER] [equip], take N, equip N, recover N [to CONTAINER],\n\
     service carried|local N [from CONTAINER], upgrade LOCAL_N DEFINITION_ID [from CONTAINER],\n\
     tray [pull STOCKPILE_ID], drag STOCKPILE_ID via DIRECTION CELLS ... (32 level cells), storage [all], ground, place-store ID [from CONTAINER], enclose TARGET ID [from SOURCE], dismantle-store CONTAINER [to CONTAINER], stash CONTAINER STACK|NAME [grams], withdraw CONTAINER STACK|NAME [grams], transfer FROM TO STACK|NAME [grams],\n\
     haul C:STACK|gather N|quarry at X Y Z TOTAL_GRAMS LOAD_GRAMS to STOCKPILE_ID via DIRECTION CELLS [DIRECTION CELLS ...] [rugged] (up to eight trips, 32 cells each way, 32 source batches per load), haul mine MATERIAL BATCH_GRAMS with TOOL [using METHOD] total TOTAL_GRAMS LOAD_GRAMS to STOCKPILE_ID via DIRECTION CELLS ... [rugged], haul water N TOTAL_ML LOAD_ML to FLUID_ID via DIRECTION CELLS ... [rugged] (empty carried jar),\n\
     plan-at [STACK|C:STACK X Y Z [wall-x|wall-z|span-x|span-z|gate-x|gate-z]], build-at STACK|C:STACK X Y Z [wall-x|wall-z|span-x|span-z|gate-x|gate-z] (grounded or supported members),\n\
     gate ID open|close (timber gate),\n\
     structures, support N [collapse], finish-member ID, dismantle-member ID [to CONTAINER], cancel-plan ID (reachable member work),\n\
     fire, build-fire [hearth] [from CONTAINER], upgrade-fire FIRE [from CONTAINER], plan-feed-fire FIRE STACK|C:STACK [grams], feed-fire FIRE STACK|C:STACK [grams|fill], tend-fire FIRE STACK|C:STACK MINUTES (1-60),\n\
     power, power switch ID open|close, power clutch ID engage|disengage, power shaft ID engage|disengage, build-power ID [from CONTAINER], upgrade-power STORE ID [from CONTAINER], generate METHOD STORE JOULES|fill|target JOULES with TOOL | at STATION, recover-energy [ID [to CONTAINER]], wait empty ID, wait charge ID JOULES|fill,\n\
     crush [find NAME | OPTION [grams] [repeat COUNT | queue COUNT]], separate [find NAME | OPTION [grams] [waste DEST] [repeat COUNT | queue COUNT]], screen [find NAME | OPTION [grams] [coarse DEST] [repeat COUNT | queue COUNT]], ore-order [resume|cancel [ORDER_ID]], workshop [find NAME], machine PROCESS STACK|C:STACK STATION STORE [batches] [to CONTAINER] [waste CONTAINER] [queue COUNT], machine-order [resume|cancel [ORDER_ID]], order-charge [ORDER_ID on|off],\n\
     smelt [lead|tin|iron] [ORE_STACK REDUCTANT_STACK STATION POWER PRODUCT RESIDUE [repeat COUNT | queue COUNT]], smelt order|resume [ORDER_ID]|cancel [ORDER_ID],\n\
     thermal [find NAME], cooling, wait cool CONTAINER, build-heat ID [from CONTAINER], feed-heat STORE STACK|C:STACK [grams], heat PROCESS STACK|C:STACK|auto STATION STORE [at K] [grams] [to CONTAINER] [queue COUNT], thermal-order [resume|cancel [ORDER_ID]], handoff [JOB STREAM PROCESS EQUIPMENT_ID ENERGY_ID STOCKPILE_ID [secondary STOCKPILE_ID] | resume JOB | cancel JOB],\n\
     n|s|e|w [ticks], trek DIRECTION [cells] [rugged] [steady|prospect|water|basin|spring|quarry|forage|find NAME], climb DIRECTION, descend DIRECTION, sprint|sneak DIRECTION [ticks], crouch [ticks],\n\
     For a known destination, use trek DIRECTION CELLS [rugged] steady; new discoveries do not interrupt it, but hazards and residents still do.\n\
     route X Y Z previews cardinal leg orders for a recorded coordinate without moving or inspecting remote terrain; a completed trek reports its reverse route.\n\
     trek toward X Y Z [cells] tries up to 32 local rugged steps toward a recorded coordinate; detours may fail, and hazards still stop travel.\n\
     trek beside X Y Z [cells] approaches a cardinal neighbor within one metre elevation of a landmark, not its occupied cell.\n\
     trek via DIRECTION CELLS [DIRECTION CELLS ...] [rugged] [steady|prospect|water|basin|spring|quarry|forage|find NAME] follows your chosen route (32 cells total); defaults to steady and stops at hazards or chosen discoveries, including at turns.\n\
     jump [direction] [ticks], center, wait [ticks|work|finish|personal|sleep|boundary|until PHASE],\n\
     use [direction|at X Y Z [top|bottom]], break [direction|at X Y Z [top|bottom]],\n\
     plan-backfill|backfill STACK|C:STACK GRAMS|max [direction|at X Y Z] (repair partially excavated terrain),\n\
     break [direction|at X Y Z] repeat COUNT|mass GRAMS [to CONTAINER] (terrain only, up to 32 cuts),\n\
     shove|strike|prepare|release [direction], cancel, slot N, select N,\n\
     empty, drop [STACK GRAMS|max], parley [haul|forage|provision], offer passage|haul|forage|provision,\n\
     parley request haul|forage, request haul|forage, parley supply, offer supply, end passage, respawn, save SLOT [compressed], quit.\n\
     Aim directly at a voxel centre with look/use/break at X Y Z; normal ray reach applies.\n\
     Directions for pointing: n, s, e, w, up, down, n-down, s-down, e-down, w-down,\n\
     n-shallow, s-shallow, e-shallow, w-shallow (aim downward),\n\
     n-up, s-up, e-up, w-up (aim at the side of raised framing).\n\
     Text play uses real 20 Hz control steps, never simulated turns."
}

fn parse_arguments() -> Result<Arguments, String> {
    parse_arguments_from(std::env::args().skip(1))
}

fn parse_arguments_from(args: impl IntoIterator<Item = String>) -> Result<Arguments, String> {
    let mut args = args.into_iter();
    let mut parsed = Arguments {
        seed: None,
        load: None,
        script: None,
        natural: false,
        random: false,
        habitat: None,
    };
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--seed" => {
                if parsed.seed.is_some() {
                    return Err("--seed can only be specified once".to_owned());
                }
                let value = args.next().ok_or("--seed needs a number")?;
                parsed.seed = Some(value.parse().map_err(|_| "invalid --seed number")?);
            }
            "--load" => {
                if parsed.load.is_some() {
                    return Err("--load can only be specified once".to_owned());
                }
                parsed.load = Some(args.next().ok_or("--load needs a save slot")?);
            }
            "--natural" => mark_once(&mut parsed.natural, "--natural")?,
            "--random" => mark_once(&mut parsed.random, "--random")?,
            "--habitat" => {
                set_habitat(&mut parsed.habitat, args.next())?;
            }
            "--script" => {
                if parsed.script.is_some() {
                    return Err("--script can only be specified once".to_owned());
                }
                parsed.script = Some(PathBuf::from(
                    args.next().ok_or("--script needs a file path")?,
                ));
            }
            "--help" | "-h" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            _ => return Err(format!("unrecognized argument: {flag}")),
        }
    }
    validate_startup_sources(&parsed)?;
    Ok(parsed)
}

fn mark_once(used: &mut bool, name: &str) -> Result<(), String> {
    if std::mem::replace(used, true) {
        return Err(format!("{name} can only be specified once"));
    }
    Ok(())
}

fn set_habitat(slot: &mut Option<HabitatKind>, text: Option<String>) -> Result<(), String> {
    if slot.is_some() {
        return Err("--habitat can only be specified once".to_owned());
    }
    *slot = Some(match text.as_deref() {
        Some("dry") => HabitatKind::DryScrub,
        Some("mixed") => HabitatKind::MixedWoodland,
        Some("damp") => HabitatKind::DampGrove,
        _ => return Err("--habitat must be dry, mixed, or damp".to_owned()),
    });
    Ok(())
}

fn validate_startup_sources(parsed: &Arguments) -> Result<(), String> {
    if parsed.seed.is_some() && parsed.load.is_some() {
        return Err("--seed and --load cannot be used together".to_owned());
    }
    if parsed.load.is_some() && (parsed.natural || parsed.random) {
        return Err("world generation options cannot be combined with --load".to_owned());
    }
    if parsed.random && parsed.seed.is_some() {
        return Err(
            "--random generates its own seed; use --natural --seed NUMBER for replay".to_owned(),
        );
    }
    if parsed.random && parsed.natural {
        return Err("--random already uses the natural world; do not add --natural".to_owned());
    }
    if parsed.habitat.is_some() && !(parsed.natural || parsed.random) {
        return Err("--habitat requires --natural or --random".to_owned());
    }
    Ok(())
}

/// The only nondeterministic operation is choosing a new seed. HashMap's
/// randomly initialized state obtains operating-system seed entropy; printing
/// the seed makes the resulting world fully reproducible with --natural.
fn random_world_seed() -> u64 {
    let state = std::collections::hash_map::RandomState::new();
    let mut hasher = state.build_hasher();
    hasher.write_u64(0x4445_4550_5F48_4541);
    hasher.finish()
}

fn play_input(session: &mut Session, line: &str, echo_command: bool) -> Result<bool, String> {
    if line.trim().is_empty() || line.trim_start().starts_with('#') {
        return Ok(true);
    }
    if echo_command {
        println!("> {line}");
    }
    let (output, keep_playing) = session.command(line)?;
    print!("{output}");
    Ok(keep_playing)
}

fn play_script(session: &mut Session, path: &PathBuf) -> Result<(), String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("cannot open script {}: {error}", path.display()))?;
    for (index, line) in io::BufReader::new(file).lines().enumerate() {
        let line_number = index + 1;
        let line = line.map_err(|error| {
            format!(
                "cannot read script {}:{line_number}: {error}",
                path.display()
            )
        })?;
        if !play_input(session, &line, true)
            .map_err(|error| format!("script {}:{line_number}: {error}", path.display()))?
        {
            break;
        }
    }
    Ok(())
}

fn run(args: Arguments) -> Result<(), String> {
    let natural = args.natural || args.random;
    let chosen_seed = args.load.is_none().then(|| {
        args.seed
            .unwrap_or_else(|| if natural { random_world_seed() } else { 24_318 })
    });
    let mut session = if let Some(slot) = args.load {
        Session::load(&slot)?
    } else {
        let seed = chosen_seed.ok_or("missing seed for new wilderness")?;
        if natural {
            if args.habitat.is_some() {
                Session::new_natural_in_habitat(seed, args.habitat)?
            } else {
                Session::new_natural(seed)?
            }
        } else {
            Session::new(seed)?
        }
    };
    if natural {
        let seed = chosen_seed.ok_or("missing seed for natural wilderness")?;
        let habitat_flag = match args.habitat {
            Some(HabitatKind::DryScrub) => " --habitat dry",
            Some(HabitatKind::MixedWoodland) => " --habitat mixed",
            Some(HabitatKind::DampGrove) => " --habitat damp",
            None => "",
        };
        println!(
            "Natural wilderness | no authored starter trail | replay with --natural --seed {seed}{habitat_flag}"
        );
    }
    print!("{}", session.opening());
    if let Some(script) = args.script {
        return play_script(&mut session, &script);
    }
    println!("Enter a command, or help for available actions.");
    let stdin = io::stdin();
    loop {
        print!("> ");
        io::stdout()
            .flush()
            .map_err(|error| format!("terminal output failed: {error}"))?;
        let mut line = String::new();
        if stdin
            .read_line(&mut line)
            .map_err(|error| format!("terminal input failed: {error}"))?
            == 0
        {
            break;
        }
        match play_input(&mut session, line.trim_end(), false) {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => println!("Rejected: {error}"),
        }
    }
    Ok(())
}

fn main() {
    let args = parse_arguments().unwrap_or_else(|error| {
        eprintln!("text-play: {error}\n{}", usage());
        std::process::exit(2);
    });
    if let Err(error) = run(args) {
        eprintln!("text-play: {error}");
        std::process::exit(2);
    }
}

#[cfg(test)]
#[path = "text_play/script_tests.rs"]
mod tests;
