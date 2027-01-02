//! `NO_BROWSER=1` for agents of a headless `troupe-server` on Windows, where
//! there is no browser-open shim. The server the Rune desktop app starts with
//! `--desktop` runs on the user's own desktop, so its agents may open a
//! browser.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

static DESKTOP: AtomicBool = AtomicBool::new(false);

/// This `troupe-server` serves the desktop app on this machine.
pub fn serve_desktop() {
    DESKTOP.store(true, Ordering::Relaxed);
    log::info!("[acp] desktop server: agents may open a browser to sign in");
}

/// Set `NO_BROWSER=1` in an agent's env when this host has no browser.
pub(crate) fn apply(env: &mut HashMap<String, String>) {
    if cfg!(windows) {
        apply_for(
            env,
            crate::brand_env::var("SERVER").is_some(),
            DESKTOP.load(Ordering::Relaxed),
        );
    }
}

/// A user override of any case wins.
fn apply_for(env: &mut HashMap<String, String>, server: bool, desktop: bool) {
    if server && !desktop && !env.keys().any(|key| key.eq_ignore_ascii_case("NO_BROWSER")) {
        env.insert("NO_BROWSER".to_string(), "1".to_string());
    }
}

#[cfg(test)]
#[path = "no_browser_tests.rs"]
mod tests;
