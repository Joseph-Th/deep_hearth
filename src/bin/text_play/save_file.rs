//! Text-play save slot names and shared atomic publication.

use std::path::PathBuf;

pub(super) use crate::save_publication::publish_new_save;

pub(super) fn slot_path(slot: &str) -> Result<PathBuf, String> {
    if slot.is_empty()
        || slot.len() > 48
        || !slot
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(
            "save slots must be 1-48 ASCII letters, digits, hyphens, or underscores".to_owned(),
        );
    }
    Ok(PathBuf::from("saves").join(format!("{slot}.sav")))
}

#[cfg(test)]
#[path = "save_file_tests.rs"]
mod tests;
