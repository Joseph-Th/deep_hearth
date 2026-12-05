//! Local woodland stewardship over the world owner's existing transplant operation.

use std::fmt::Write as _;

use deep_hearth::spatial::{CubeFace, VoxelCoord};
use deep_hearth::survival::Vitality;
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
            "both roots must be beside you at the same level"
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
    let mut out = String::from("Local woodland (transplant FROM TO; both directions n/s/e/w):\n");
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
            direction(from, option.from()),
            direction(from, option.to()),
            option.species().name(),
            view::grams(option.wood()),
            option.blocker().map_or("ready", blocker)
        );
    }
    Ok(out)
}

pub(super) fn transplant(
    registries: &Registries,
    state: &mut AppState,
    source: &str,
    destination: &str,
) -> Result<String, String> {
    let player = standing_position(state)?;
    let from = position(player, source)?;
    let to = position(player, destination)?;
    let outcome = validate_transplant_juvenile(registries, state, from, to)
        .map_err(|e| blocker(&e).to_owned())?
        .commit(registries, state)
        .map_err(|e| format!("transplant could not commit: {e:?}"))?;
    Ok(format!(
        "Transplanted juvenile from {source} to {destination} ({} g living dry wood). Growth continues at the new site.\n",
        view::grams(outcome.wood())
    ))
}
