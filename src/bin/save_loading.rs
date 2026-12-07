//! Shared JSON save admission for the text and desktop adapters.

use std::path::Path;

use deep_hearth::persistence::{LoadedSaveEnvelope, SaveVersionHeader};
use deep_hearth::{AppState, Registries};

pub(crate) fn load_json_save(registries: &Registries, path: &Path) -> Result<AppState, String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot load {}: {error}", path.display()))?;
    decode_json_save(registries, &bytes)
        .map_err(|error| format!("cannot load {}: {error}", path.display()))
}

/// Inspect the version header before attempting to decode incompatible owner
/// types. Both passes read the same bytes; only the full strict envelope can
/// be promoted to runtime state.
fn decode_json_save(registries: &Registries, bytes: &[u8]) -> Result<AppState, String> {
    let header: SaveVersionHeader =
        serde_json::from_slice(bytes).map_err(|error| format!("save decoding failed: {error}"))?;
    header
        .validate(registries)
        .map_err(|error| error.to_string())?;
    let envelope: LoadedSaveEnvelope =
        serde_json::from_slice(bytes).map_err(|error| format!("save decoding failed: {error}"))?;
    envelope
        .into_state(registries)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "save_loading_tests.rs"]
mod tests;
