//! The Codex CLI bundled with codex-acp, for a host that has neither
//! `CODEX_PATH` nor `codex` on `PATH`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::RwLock;

use super::install::CodexInstalls;

/// The installs of this process's host. `resolve_codex_program` has no
/// service handle, and one process serves one state directory.
static HOST_INSTALLS: RwLock<Option<CodexInstalls>> = RwLock::new(None);
static FALLBACK_LOGGED: AtomicBool = AtomicBool::new(false);

pub(super) fn register(installs: &CodexInstalls) {
    *HOST_INSTALLS.write() = Some(installs.clone());
}

/// The bundled Codex executable to use when `codex` is not on `search_path`.
pub(crate) fn fallback_for(search_path: &str) -> Option<String> {
    let installs = HOST_INSTALLS.read().clone()?;
    let found = fallback_in(&installs, search_path)?;
    if !FALLBACK_LOGGED.swap(true, Ordering::Relaxed) {
        log::info!("[acp-codex] codex is not on PATH; using the Codex bundled with codex-acp");
    }
    found.to_str().map(str::to_string)
}

/// Whether `program` is the bundled Codex that [`fallback_for`] chose.
pub(crate) fn is_fallback(program: &std::ffi::OsStr) -> bool {
    FALLBACK_LOGGED.load(Ordering::Relaxed)
        && HOST_INSTALLS
            .read()
            .as_ref()
            .and_then(CodexInstalls::bundled_codex)
            .is_some_and(|bundled| bundled.as_os_str() == program)
}

pub(super) fn fallback_in(installs: &CodexInstalls, search_path: &str) -> Option<PathBuf> {
    if crate::acp::config::resolve_runtime_executable("codex", search_path).is_some() {
        return None;
    }
    installs.bundled_codex()
}

/// Whether no Codex CLI can be found: no host `CODEX_PATH`, no `codex` on
/// `PATH` and no bundled one.
pub(super) fn cli_missing(installs: &CodexInstalls) -> bool {
    let explicit = std::env::var("CODEX_PATH").is_ok_and(|value| !value.trim().is_empty());
    !explicit
        && !crate::acp::config::is_registry_launcher_on_path("codex")
        && installs.bundled_codex().is_none()
}
