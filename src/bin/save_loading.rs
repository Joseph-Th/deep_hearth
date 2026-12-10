//! Shared save encoding and strict admission for the text and desktop adapters.

use std::io::{Read as _, Write as _};
use std::path::Path;

use deep_hearth::persistence::{
    LoadedSaveEnvelope, SaveEnvelope, SaveVersionHeader, validate_persistable_state,
};
use deep_hearth::{AppState, Registries};
use flate2::{Compression, bufread::GzDecoder, write::GzEncoder};

// Bound compressed expansion independently of the compressed file size. Plain JSON
// saves retain their existing behavior, and a larger campaign can still use JSON.
const MAX_COMPRESSED_JSON_BYTES: u64 = 512 * 1024 * 1024;
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

pub(crate) fn encode_save(
    registries: &Registries,
    state: &AppState,
    compressed: bool,
) -> Result<Vec<u8>, String> {
    validate_persistable_state(registries, state)
        .map_err(|error| format!("cannot save invalid state: {error}"))?;
    let bytes = serde_json::to_vec(&SaveEnvelope::new(registries, state))
        .map_err(|error| format!("save encoding failed: {error}"))?;
    if compressed {
        compress_json(&bytes)
    } else {
        Ok(bytes)
    }
}

fn compress_json(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 > MAX_COMPRESSED_JSON_BYTES {
        return Err(
            "campaign exceeds the 512 MiB compressed-save JSON limit; save as plain JSON"
                .to_owned(),
        );
    }
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(bytes)
        .map_err(|error| format!("save compression failed: {error}"))?;
    encoder
        .finish()
        .map_err(|error| format!("save compression failed: {error}"))
}

fn decompress_json(bytes: &[u8], limit: u64) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(bytes);
    let mut json = Vec::new();
    decoder
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut json)
        .map_err(|error| format!("compressed save decoding failed: {error}"))?;
    if json.len() as u64 > limit {
        return Err(format!(
            "compressed save exceeds the decoded size limit of {limit} bytes"
        ));
    }
    // A single complete member is the format. A valid first member must not
    // mask corrupt appended data or additional members.
    if !decoder.into_inner().is_empty() {
        return Err("compressed save contains trailing data".to_owned());
    }
    Ok(json)
}

fn decode_save(registries: &Registries, bytes: &[u8]) -> Result<AppState, String> {
    if bytes.starts_with(&GZIP_MAGIC) {
        let json = decompress_json(bytes, MAX_COMPRESSED_JSON_BYTES)?;
        decode_json_save(registries, &json)
    } else {
        decode_json_save(registries, bytes)
    }
}

pub(crate) fn load_save(registries: &Registries, path: &Path) -> Result<AppState, String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("cannot load {}: {error}", path.display()))?;
    decode_save(registries, &bytes)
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
