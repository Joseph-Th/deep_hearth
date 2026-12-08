//! Player-facing names for observable weather, scent, and resident activity.
//! Typed observations remain authoritative; debug records are not player text.

use std::fmt::Write as _;

use deep_hearth::kobolds::{
    KoboldFootfall, KoboldFootfallBearing, KoboldFootfallKind, KoboldJunkRigKind,
    KoboldPryHeadKind, KoboldRole, KoboldSighting, KoboldStature, KoboldTrack, KoboldTrailKind,
    available_nearby_kobold_junk_relay, available_nearby_kobold_junk_rig,
    available_nearby_kobold_pry_work, available_nearby_kobold_scouts,
    available_nearby_kobold_scrap_lever,
};
use deep_hearth::spatial::VoxelCoord;
use deep_hearth::world::{
    ForageScent, ForageScentIntensity, ForageScentKind, PlayerWeather, WindCondition, WindDirection,
};
use deep_hearth::{AppState, Registries};

pub(super) fn weather(weather: PlayerWeather) -> String {
    let celsius = super::celsius(weather.ambient_temperature());
    let wind = match weather.wind() {
        WindCondition::Calm => "calm".to_owned(),
        WindCondition::Breeze => wind_heading("breeze", weather.wind_direction()),
        WindCondition::Gusting => wind_heading("gusting wind", weather.wind_direction()),
    };
    format!(
        "{:?} {:?}, {celsius} C, {wind}, {}",
        weather.season(),
        weather.phase(),
        weather.precipitation().name()
    )
}

fn wind_heading(strength: &str, direction: Option<WindDirection>) -> String {
    match direction {
        Some(WindDirection::North) => format!("{strength} toward north"),
        Some(WindDirection::South) => format!("{strength} toward south"),
        Some(WindDirection::East) => format!("{strength} toward east"),
        Some(WindDirection::West) => format!("{strength} toward west"),
        None => strength.to_owned(),
    }
}

pub(super) fn scent(scent: ForageScent) -> String {
    let intensity = match scent.intensity() {
        ForageScentIntensity::Faint => "faint",
        ForageScentIntensity::Distinct => "distinct",
    };
    let kind = match scent.kind() {
        ForageScentKind::SweetFruit => "sweet fruit",
        ForageScentKind::WildNuts => "wild nuts",
    };
    format!("{intensity} {kind}")
}

pub(super) fn role(role: KoboldRole) -> &'static str {
    match role {
        KoboldRole::Scout => "scout",
        KoboldRole::Watchman => "watchman",
        KoboldRole::TempleWarden => "temple warden",
        KoboldRole::TempleArchivist => "temple archivist",
    }
}

fn sighting_condition(registries: &Registries, sighting: KoboldSighting) -> String {
    let stature = match sighting.stature() {
        KoboldStature::Small => "small",
        KoboldStature::Heavy => "heavy",
        KoboldStature::Massive => "massive",
    };
    let mut description = format!("; {stature} stature");
    if sighting.is_wary() {
        description.push_str(", wary");
    }
    if sighting.is_escorting() {
        description.push_str(", escorting");
    }
    if sighting.is_defending() {
        description.push_str(", defending");
    }
    if sighting.is_staggered() {
        description.push_str(", staggered");
    } else if sighting
        .balance_ppm()
        .is_some_and(|balance| balance < 1_000_000)
    {
        description.push_str(", unsteady");
    }
    if let Some(head) = sighting.carried_pry_head() {
        let _ = write!(description, ", carrying {}", lever_name(head));
    }
    if let Some((commodity, mass)) = sighting.scavenged_material() {
        let _ = write!(
            description,
            ", hauling {} g {}",
            super::grams(mass),
            super::name(registries, commodity)
        );
    }
    description
}

pub(super) fn resident_report(registries: &Registries, state: &AppState, output: &mut String) {
    let Some(from) = state.logistics().player().map(|player| player.position()) else {
        return;
    };
    for sighting in available_nearby_kobold_scouts(registries, state) {
        let _ = writeln!(
            output,
            "Visible {} {} at {}{}",
            role(sighting.role()),
            super::bearing(from, sighting.position()),
            super::pos(sighting.position()),
            sighting_condition(registries, sighting),
        );
    }
    if let Some(terms) = deep_hearth::kobolds::available_den_passage(registries, state) {
        let _ = writeln!(
            output,
            "Den agreement: stand-down through simulation tick {}.",
            terms.expires_at().value()
        );
        if let Some(haul) = terms.haul() {
            output.push_str(&super::haul_terms(registries, haul));
        }
    } else if available_nearby_kobold_scouts(registries, state)
        .any(|sighting| sighting.role() == KoboldRole::Scout)
    {
        let _ = writeln!(
            output,
            "Use 'parley' for possible food-backed passage terms."
        );
    }
    worksite_report(registries, state, from, output);
}

fn alarm_name(kind: KoboldJunkRigKind) -> &'static str {
    match kind {
        KoboldJunkRigKind::TimberRatchet => "timber ratchet",
        KoboldJunkRigKind::StoneClatter => "stone clapper",
        KoboldJunkRigKind::IronChime => "iron chime",
    }
}

fn lever_name(kind: KoboldPryHeadKind) -> &'static str {
    match kind {
        KoboldPryHeadKind::StoneWedge => "stone-wedge pry lever",
        KoboldPryHeadKind::CopperFulcrum => "fitted copper pry lever",
        KoboldPryHeadKind::IronShoe => "fitted iron pry lever",
        KoboldPryHeadKind::IronScrapTooth => "fitted iron-scrap pry lever",
    }
}

fn worksite_report(
    registries: &Registries,
    state: &AppState,
    from: VoxelCoord,
    output: &mut String,
) {
    for (rig, label) in [
        (
            available_nearby_kobold_junk_rig(registries, state),
            "den alarm",
        ),
        (
            available_nearby_kobold_junk_relay(registries, state),
            "alarm repeater",
        ),
    ] {
        if let Some(rig) = rig {
            let _ = writeln!(
                output,
                "Visible kobold {label}: {} {} at {} (exposed core and striker; recovering either interrupts this arrangement)",
                alarm_name(rig.kind()),
                super::bearing(from, rig.position()),
                super::pos(rig.position()),
            );
        }
    }
    if let Some(lever) = available_nearby_kobold_scrap_lever(registries, state) {
        let _ = writeln!(
            output,
            "Visible kobold worksite: {} {} at {} (exposed handle and head; recovering either interrupts this arrangement)",
            lever_name(lever.kind()),
            super::bearing(from, lever.position()),
            super::pos(lever.position()),
        );
    }
    if let Some(work) = available_nearby_kobold_pry_work(registries, state) {
        let _ = writeln!(
            output,
            "Visible kobold work: scout fitting a metal pry head {} at {} (not yet fitted)",
            super::bearing(from, work.position()),
            super::pos(work.position()),
        );
    }
}

pub(super) fn footfall(footfall: KoboldFootfall) -> String {
    let sound = match footfall.kind() {
        KoboldFootfallKind::Footsteps => "footsteps",
        KoboldFootfallKind::Dragging => "something dragging",
        KoboldFootfallKind::Foraging => "foraging noises",
        KoboldFootfallKind::Splashing => "splashing",
        KoboldFootfallKind::Hurrying => "hurried footsteps",
    };
    let bearing = match footfall.bearing() {
        KoboldFootfallBearing::Nearby => "nearby",
        KoboldFootfallBearing::North => "to the north",
        KoboldFootfallBearing::South => "to the south",
        KoboldFootfallBearing::East => "to the east",
        KoboldFootfallBearing::West => "to the west",
        KoboldFootfallBearing::Above => "above",
        KoboldFootfallBearing::Below => "below",
    };
    format!("{sound} {bearing}")
}

pub(super) fn track(track: KoboldTrack) -> String {
    let activity = match track.observed_activity() {
        KoboldTrailKind::Walking => "footprints",
        KoboldTrailKind::Hauling => "drag marks",
        KoboldTrailKind::Foraging => "foraging traces",
        KoboldTrailKind::Drinking => "water-side footprints",
        KoboldTrailKind::Fleeing => "hurried footprints",
    };
    format!(
        "{} {activity} at {}, heading {}",
        role(track.role()),
        super::pos(track.position()),
        super::bearing(track.position(), track.toward()),
    )
}
