//! WebKitGTK DMABUF renderer opt-out for the NVIDIA + Wayland combination
//! that leaves the window black (issue #2400).
//!
//! With the proprietary NVIDIA kernel module loaded and a Wayland session,
//! the WebKitGTK DMABUF renderer can fail to paint the whole webview: the
//! app keeps running behind a fully black window (agents initialize,
//! commands process) until the renderer is disabled. WebKitGTK ships an
//! opt-out, `WEBKIT_DISABLE_DMABUF_RENDERER=1`, and the Linux conformance
//! runner already uses it (`.github/workflows/browser-conformance-run.yml`).
//! [`apply`] sets the same opt-out before any webview exists, only when the
//! combination matches and the user did not choose a value themselves.

use std::ffi::{OsStr, OsString};

/// The WebKitGTK opt-out this module sets.
pub(crate) const DISABLE_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

const WAYLAND_DISPLAY_VAR: &str = "WAYLAND_DISPLAY";
const SESSION_TYPE_VAR: &str = "XDG_SESSION_TYPE";

/// The proprietary NVIDIA kernel module appears here once loaded; the open
/// kernel modules keep the same `nvidia` names, nouveau does not.
const NVIDIA_MODULE_DIR: &str = "/sys/module/nvidia";

/// True for the Linux + Wayland + NVIDIA combination of issue #2400.
/// `linux` is `cfg!(target_os = "linux")` in production and a parameter so
/// tests can decide every combination on any host.
fn needed(linux: bool, wayland_session: bool, nvidia_module: bool) -> bool {
    linux && wayland_session && nvidia_module
}

/// A Wayland session, declared either by the compositor connection or by
/// the session manager.
pub(crate) fn wayland_session(read: impl Fn(&str) -> Option<OsString>) -> bool {
    read(WAYLAND_DISPLAY_VAR).is_some()
        || read(SESSION_TYPE_VAR).is_some_and(|value| value == "wayland")
}

/// The opt-out may only be added, never changed: an explicit value, even
/// `0`, is the user's choice.
pub(crate) fn should_set(
    existing: Option<&OsStr>,
    linux: bool,
    wayland_session: bool,
    nvidia_module: bool,
) -> bool {
    existing.is_none() && needed(linux, wayland_session, nvidia_module)
}

/// Called before any webview exists; WebKitGTK reads the variable when the
/// first view is created. Returns true when it set [`DISABLE_VAR`].
pub(crate) fn apply() -> bool {
    let wayland = wayland_session(|key| std::env::var_os(key));
    let nvidia = std::path::Path::new(NVIDIA_MODULE_DIR).exists();
    let set = should_set(
        std::env::var_os(DISABLE_VAR).as_deref(),
        cfg!(target_os = "linux"),
        wayland,
        nvidia,
    );
    if set {
        std::env::set_var(DISABLE_VAR, "1");
    }
    set
}
