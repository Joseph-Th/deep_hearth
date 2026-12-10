//! Shared save encoding, compatibility and strict promotion regressions.

use super::*;
use deep_hearth::persistence::{CURRENT_SAVE_SCHEMA_VERSION, SaveEnvelope};

#[test]
fn compressed_save_is_lossless_and_strictly_validated() {
    let registries = deep_hearth::build_registries();
    let state = AppState::new();
    let plain = encode_save(&registries, &state, false).unwrap();
    let compressed = encode_save(&registries, &state, true).unwrap();
    assert!(compressed.starts_with(&GZIP_MAGIC));
    assert_eq!(compressed, encode_save(&registries, &state, true).unwrap());
    assert_eq!(
        decompress_json(&compressed, plain.len() as u64).unwrap(),
        plain
    );
    assert!(
        decompress_json(&compressed, plain.len() as u64 - 1)
            .unwrap_err()
            .contains("size limit")
    );
    let restored = decode_save(&registries, &compressed).unwrap();
    assert_eq!(encode_save(&registries, &restored, false).unwrap(), plain);
    assert!(decode_save(&registries, &compressed[..compressed.len() - 1]).is_err());
    let mut corrupt = compressed.clone();
    let crc_offset = corrupt.len() - 8;
    corrupt[crc_offset] ^= 1;
    assert!(decode_save(&registries, &corrupt).is_err());
    let mut trailing = compressed.clone();
    trailing.push(0);
    assert!(
        decode_save(&registries, &trailing)
            .unwrap_err()
            .contains("trailing data")
    );
    let mut concatenated = compressed.clone();
    concatenated.extend_from_slice(&compressed);
    assert!(
        decode_save(&registries, &concatenated)
            .unwrap_err()
            .contains("trailing data")
    );

    let mut encoded: serde_json::Value = serde_json::from_slice(&plain).unwrap();
    encoded["schema_version"] = serde_json::json!(CURRENT_SAVE_SCHEMA_VERSION - 1);
    let invalid_version = compress_json(&serde_json::to_vec(&encoded).unwrap()).unwrap();
    assert!(
        decode_save(&registries, &invalid_version)
            .unwrap_err()
            .contains("unsupported save schema")
    );
    encoded["schema_version"] = serde_json::json!(CURRENT_SAVE_SCHEMA_VERSION);
    encoded["state"]["clock"]["control_tick"] = serde_json::json!(72);
    let invalid_state = compress_json(&serde_json::to_vec(&encoded).unwrap()).unwrap();
    assert!(decode_save(&registries, &invalid_state).is_err());
}

#[test]
fn incompatible_save_header_is_reported_before_typed_payload_decoding() {
    let registries = deep_hearth::build_registries();
    let state = AppState::new();
    let mut encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    encoded["state"] = serde_json::json!({"obsolete_payload": true});
    let previous = CURRENT_SAVE_SCHEMA_VERSION - 1;
    encoded["schema_version"] = serde_json::json!(previous);
    let error = decode_json_save(&registries, &serde_json::to_vec(&encoded).unwrap()).unwrap_err();
    assert_eq!(
        error,
        format!(
            "unsupported save schema version {previous}; this build supports {CURRENT_SAVE_SCHEMA_VERSION}"
        )
    );

    encoded["schema_version"] = serde_json::json!(CURRENT_SAVE_SCHEMA_VERSION);
    encoded["registry_schema_version"] = serde_json::json!(0);
    let error = decode_json_save(&registries, &serde_json::to_vec(&encoded).unwrap()).unwrap_err();
    assert!(error.contains("registry schema"), "{error}");
}

#[test]
fn compatible_save_header_never_bypasses_full_decode_or_validation() {
    let registries = deep_hearth::build_registries();
    let state = AppState::new();
    let encoded = serde_json::to_value(SaveEnvelope::new(&registries, &state)).unwrap();
    let restored = decode_json_save(&registries, &serde_json::to_vec(&encoded).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(SaveEnvelope::new(&registries, &restored)).unwrap(),
        encoded
    );
    let mut unknown = encoded.clone();
    unknown["state"]["unexpected"] = serde_json::json!(true);
    assert!(decode_json_save(&registries, &serde_json::to_vec(&unknown).unwrap()).is_err());
    let mut invalid = encoded;
    invalid["state"]["clock"]["control_tick"] = serde_json::json!(72);
    assert!(decode_json_save(&registries, &serde_json::to_vec(&invalid).unwrap()).is_err());
}
