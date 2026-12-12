//! The host-wide "Allow full control" setting (`--allow-remote-writes`),
//! changeable while the server runs (`#2840`).
//!
//! `--allow-remote-writes` is read once at startup and copied into every
//! router state, so the owner could not change it without restarting the
//! server, and Rune had no control for it at all. The owner now sets it from
//! Settings > Troupe Connect: [`set`] persists the choice in
//! `<state dir>/remote/remote-writes.json` and applies it to the process at
//! once. [`effective`] is consulted by the one write predicate
//! (`capabilities::write_decision_with_policy`), so every listener of this
//! process (loopback, LAN, tunnel and the Troupe Connect relay) follows the
//! live value. Until the owner sets it, the startup flag stands.
//!
//! Administrator policy still wins: the predicate refuses before this value
//! is read under a view-only or off policy, and the route refuses to change it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::web::auth::persistence;

/// File under `<state dir>/remote/` that keeps the owner's choice.
pub const REMOTE_WRITES_FILE: &str = "remote-writes.json";

const UNSET: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;

#[cfg(not(test))]
static LIVE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(UNSET);

#[cfg(not(test))]
fn live() -> u8 {
    LIVE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(not(test))]
fn store(value: u8) {
    LIVE.store(value, std::sync::atomic::Ordering::Relaxed);
}

// Tests run in parallel in one process: a per-thread value keeps one test's
// setting out of another test's write decisions.
#[cfg(test)]
thread_local! {
    static LIVE: std::cell::Cell<u8> = const { std::cell::Cell::new(UNSET) };
}

#[cfg(test)]
fn live() -> u8 {
    LIVE.with(std::cell::Cell::get)
}

#[cfg(test)]
fn store(value: u8) {
    LIVE.with(|cell| cell.set(value));
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Persisted {
    version: u8,
    allow_remote_writes: bool,
}

/// The host's remote-writes setting: the owner's live choice when set, else
/// the startup `--allow-remote-writes` value (`configured`).
#[must_use]
pub fn effective(configured: bool) -> bool {
    match live() {
        ON => true,
        OFF => false,
        _ => configured,
    }
}

/// Load the owner's saved choice from `state_dir` and apply it to the
/// process. `None` when nothing was saved (the startup flag stands) or the
/// file is unreadable (logged; the startup flag stands).
pub fn load(state_dir: &Path) -> Option<bool> {
    let path = persistence::remote_existing(state_dir).ok()?.join(REMOTE_WRITES_FILE);
    if !path.exists() {
        return None;
    }
    match persistence::read::<Persisted>(&path) {
        Ok(saved) => {
            store(if saved.allow_remote_writes { ON } else { OFF });
            tracing::info!(
                target: "termul::web::remote_writes",
                allow = saved.allow_remote_writes,
                "host remote-writes setting loaded"
            );
            Some(saved.allow_remote_writes)
        }
        Err(_) => {
            tracing::warn!(
                target: "termul::web::remote_writes",
                "saved host remote-writes setting unreadable; the startup flag stands"
            );
            None
        }
    }
}

/// Save the owner's choice in `state_dir` and apply it to the process at once.
///
/// # Errors
/// The setting could not be written; the live value is left unchanged.
pub fn set(state_dir: &Path, allow: bool) -> Result<(), String> {
    let dir = persistence::remote(state_dir).map_err(|_| "cannot open the host state folder".to_string())?;
    persistence::write(&dir.join(REMOTE_WRITES_FILE), &Persisted { version: 1, allow_remote_writes: allow }, false)
        .map_err(|_| "cannot save the host remote-writes setting".to_string())?;
    store(if allow { ON } else { OFF });
    tracing::info!(target: "termul::web::remote_writes", allow, "host remote-writes setting changed");
    Ok(())
}

/// Forget the live choice (tests only).
#[cfg(test)]
pub(crate) fn reset_for_test() {
    store(UNSET);
}

#[cfg(test)]
#[path = "remote_writes_tests.rs"]
mod tests;
