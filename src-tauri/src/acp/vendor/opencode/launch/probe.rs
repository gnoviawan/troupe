//! Which OpenCode a launch starts. OpenCode 1 refuses to start with the
//! config of OpenCode 2, so the config goes in before the start only when the
//! binary is known to take it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use parking_lot::Mutex;

/// The oldest release whose rules were checked.
const OLDEST: (u64, u64) = (2, 6);

/// Whether Troupe's agents hold in this version of OpenCode.
pub(crate) fn supported(version: &str) -> bool {
    let Some(line) = version.lines().find(|l| !l.trim().is_empty()) else {
        return false;
    };
    let token = line.split_whitespace().next_back().unwrap_or_default();
    let mut parts = token.trim_start_matches('v').split(['.', '-', '+']);
    let mut next = || parts.next().and_then(|p| p.parse::<u64>().ok());
    match (next(), next()) {
        (Some(major), Some(minor)) => major == OLDEST.0 && minor >= OLDEST.1,
        _ => false,
    }
}

type Seen = HashMap<PathBuf, (Option<SystemTime>, bool)>;
static SEEN: LazyLock<Mutex<Seen>> = LazyLock::new(Mutex::default);

/// Whether `command` is a binary of a supported OpenCode. Asked once per file.
pub(super) fn known(command: &Path, args: &[String]) -> bool {
    let name = crate::acp::vendor::program_name(&command.to_string_lossy());
    if !matches!(name.as_str(), "opencode" | "opencode2")
        || args != ["acp"]
        || !command.is_absolute()
    {
        return false;
    }
    let changed = std::fs::metadata(command).and_then(|m| m.modified()).ok();
    if let Some((at, known)) = SEEN.lock().get(command) {
        if *at == changed {
            return *known;
        }
    }
    let known = match crate::acp::opencode_version::read_version(command) {
        Ok(version) => supported(&version),
        Err(reason) => {
            log::warn!("[acp-opencode] could not read the version before the start: {reason}");
            return false;
        }
    };
    SEEN.lock().insert(command.to_path_buf(), (changed, known));
    known
}
