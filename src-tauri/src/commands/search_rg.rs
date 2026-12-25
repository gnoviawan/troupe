//! Whether this computer has a ripgrep that runs.
//!
//! The desktop packages ship one; the standalone `troupe-server` is a single
//! file and uses the computer's own `rg`. Without it every file and content
//! search fails, so the server says so once at startup and each search answers
//! [`RG_NOT_INSTALLED`] instead of a raw spawn error.

use std::io;
use std::process::{Command, Stdio};

use super::search::{configure_background_command, detect_rg_path};

/// Search error code: no ripgrep binary on this computer.
pub(crate) const RG_NOT_INSTALLED: &str = "RG_NOT_INSTALLED";

const RG_NOT_INSTALLED_MESSAGE: &str =
    "ripgrep is not installed on this computer. Install ripgrep (the rg command), then search again.";

/// The message and code for an `rg` that did not start. `code` is the caller's
/// own code for every reason but a missing binary.
pub(crate) fn rg_start_error(
    rg_path: &str,
    error: &io::Error,
    code: &'static str,
) -> (String, &'static str) {
    if error.kind() == io::ErrorKind::NotFound {
        return (RG_NOT_INSTALLED_MESSAGE.to_string(), RG_NOT_INSTALLED);
    }
    (format!("rg spawn failed (path: {rg_path}): {error}"), code)
}

/// What to log at startup when `rg_path` does not run, `None` when it does.
pub(crate) fn rg_startup_warning(rg_path: &str) -> Option<String> {
    let mut command = Command::new(rg_path);
    command.arg("--version").stdout(Stdio::null()).stderr(Stdio::null());
    configure_background_command(&mut command);
    let reason = match command.status() {
        Ok(status) if status.success() => return None,
        Ok(status) => format!("ripgrep does not run on this computer (path: {rg_path}, {status})"),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            format!("ripgrep is not installed on this computer (looked for: {rg_path})")
        }
        Err(error) => format!("ripgrep does not start on this computer (path: {rg_path}): {error}"),
    };
    Some(format!(
        "{reason}; file search, content search and @ mentions will fail. Install the ripgrep \
         package so rg is on this server's PATH, or set TROUPE_RG_PATH to the binary"
    ))
}

/// Log one warning when this computer has no working ripgrep. Runs `rg`, so
/// call it off the async threads.
pub fn warn_if_rg_missing() {
    if let Some(warning) = rg_startup_warning(&detect_rg_path()) {
        log::warn!("[Search] {warning}");
    }
}
