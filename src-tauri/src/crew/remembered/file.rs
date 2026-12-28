//! The saved changes as a start finds them.

use std::path::Path;

use super::{Saved, VERSION};
use crate::acp::atomic_file;

#[derive(Default)]
pub(super) struct Found {
    pub(super) saved: Saved,
    /// There was a file, and nothing of it is in `saved`.
    pub(super) is_lost: bool,
    /// That file has no copy, so it stays as it is and nothing is saved.
    pub(super) stays: bool,
}

/// A file that cannot be used never keeps the crew from opening.
pub(super) fn load(path: &Path) -> Found {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Found::default(),
        Err(error) => {
            log::warn!("[crew] what the members remembered could not be read: {error}");
            return Found {
                is_lost: true,
                stays: true,
                ..Found::default()
            };
        }
    };
    if let Ok(saved) = serde_json::from_slice::<Saved>(&bytes) {
        if saved.version == VERSION {
            return Found {
                saved,
                ..Found::default()
            };
        }
    }
    let copy = atomic_file::backup_corrupt(path, &bytes);
    match &copy {
        Ok(_) => log::warn!(
            "[crew] what the members remembered cannot be used; it was copied aside and starts anew"
        ),
        Err(error) => log::warn!(
            "[crew] what the members remembered cannot be used or copied aside, so nothing is saved: {error}"
        ),
    }
    Found {
        is_lost: true,
        stays: copy.is_err(),
        ..Found::default()
    }
}
