//! Shared JSON loading compatibility and strict promotion regressions.

use super::*;
use deep_hearth::persistence::{CURRENT_SAVE_SCHEMA_VERSION, SaveEnvelope};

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
