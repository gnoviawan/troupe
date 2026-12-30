//! Where the Troupe Connect session is saved: a 0600 file natively, `localStorage` on the
//! web, and the issuer remembered across a web OAuth redirect (split from
//! `settings_troupe_connect_api`).

use super::*;

#[cfg(not(target_arch = "wasm32"))]
pub fn load() -> Option<ConnectSession> {
    let dir = crate::remote_hosts::config_dir()?;
    let path = dir.join("remote").join("connect-session.json");
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        log::warn!("[troupe-connect] refusing symlinked or non-regular connect-session.json");
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    serde_json::from_slice::<ConnectSession>(&bytes).ok().filter(|s| !s.session_token.is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save(session: &ConnectSession) {
    let Some(dir) = crate::remote_hosts::config_dir() else {
        return;
    };
    let parent = dir.join("remote");
    if std::fs::create_dir_all(&parent).is_err() {
        log::warn!("[troupe-connect] could not create remote config directory");
        return;
    }
    if std::fs::symlink_metadata(&parent)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(true)
    {
        log::warn!("[troupe-connect] refusing symlinked remote config directory");
        return;
    }
    let dest = parent.join("connect-session.json");
    if let Ok(meta) = std::fs::symlink_metadata(&dest)
        && meta.file_type().is_symlink()
    {
        log::warn!("[troupe-connect] refusing to overwrite symlinked connect-session.json");
        return;
    }
    let Ok(bytes) = serde_json::to_vec(session) else {
        return;
    };
    let tmp = parent.join(format!(".connect-session.{}.tmp", crate::ids::uuid()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let wrote = opts.open(&tmp).and_then(|mut file| {
        use std::io::Write;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(&bytes)?;
        file.sync_all()
    });
    if wrote.is_err() || std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_file(&tmp);
        log::warn!("[troupe-connect] could not persist connect-session.json");
    }
}

#[cfg(test)]
thread_local! {
    /// Tests make the next deletes fail, as a read-only config directory does.
    pub static FAIL_CLEAR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Deletes the saved session; an absent record counts as deleted.
#[cfg(not(target_arch = "wasm32"))]
pub fn clear() -> Result<(), String> {
    #[cfg(test)]
    if FAIL_CLEAR.with(std::cell::Cell::get) {
        return Err("permission denied (test)".into());
    }
    let Some(dir) = crate::remote_hosts::config_dir() else {
        return Ok(());
    };
    match std::fs::remove_file(dir.join("remote").join("connect-session.json")) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

#[cfg(target_arch = "wasm32")]
pub fn load() -> Option<ConnectSession> {
    let text = browser_storage()?.get_item(SESSION_STORAGE_KEY).ok().flatten()?;
    serde_json::from_str::<ConnectSession>(&text)
        .ok()
        .filter(|s| !s.session_token.is_empty())
}

#[cfg(target_arch = "wasm32")]
pub fn save(session: &ConnectSession) {
    let Ok(text) = serde_json::to_string(session) else {
        return;
    };
    if let Some(storage) = browser_storage()
        && storage.set_item(SESSION_STORAGE_KEY, &text).is_err()
    {
        log::warn!("[troupe-connect] could not write Connect session to browser storage");
    }
}

/// Deletes the saved session; no storage at all means nothing was saved.
#[cfg(target_arch = "wasm32")]
pub fn clear() -> Result<(), String> {
    match browser_storage() {
        Some(storage) => storage
            .remove_item(SESSION_STORAGE_KEY)
            .map_err(|e| format!("{e:?}")),
        None => Ok(()),
    }
}

#[cfg(target_arch = "wasm32")]
fn tab_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

/// The tab-scoped slot the OAuth issuer is kept in across the redirect.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) trait OAuthIssuerSlot {
    fn read(&self) -> Option<String>;
    fn write(&self, issuer: &str) -> bool;
    fn remove(&self) -> bool;
}

#[cfg(target_arch = "wasm32")]
impl OAuthIssuerSlot for web_sys::Storage {
    fn read(&self) -> Option<String> {
        self.get_item(OAUTH_ORIGIN_STORAGE_KEY).ok().flatten()
    }

    fn write(&self, issuer: &str) -> bool {
        self.set_item(OAUTH_ORIGIN_STORAGE_KEY, issuer).is_ok()
    }

    fn remove(&self) -> bool {
        self.remove_item(OAUTH_ORIGIN_STORAGE_KEY).is_ok()
    }
}

/// Stores `issuer` for the OAuth callback and returns what the callback will read back
/// (`buildGithubOAuthStartUrl`). A failed write can leave an older sign-in's issuer behind,
/// which the callback would trust over this one, so it is dropped.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn remember_oauth_issuer_in(slot: &impl OAuthIssuerSlot, issuer: &str) -> Option<String> {
    let _ = slot.write(issuer);
    if slot.read().as_deref() != Some(issuer) && !slot.remove() {
        log::warn!("[troupe-connect] could not drop a stale pending OAuth issuer");
    }
    slot.read()
}

/// Remembers the issuer before the OAuth redirect; returns the issuer the callback will read.
#[cfg(target_arch = "wasm32")]
pub fn remember_oauth_issuer(issuer: &str) -> Option<String> {
    remember_oauth_issuer_in(&tab_storage()?, issuer)
}

/// Reads and forgets the issuer remembered before the OAuth redirect.
#[cfg(target_arch = "wasm32")]
pub fn take_oauth_issuer() -> Option<String> {
    let storage = tab_storage()?;
    let value = storage.get_item(OAUTH_ORIGIN_STORAGE_KEY).ok().flatten();
    let _ = storage.remove_item(OAUTH_ORIGIN_STORAGE_KEY);
    value
}

/// Native sign-in polls instead of redirecting, so there is no issuer to carry over.
#[cfg(not(target_arch = "wasm32"))]
pub fn take_oauth_issuer() -> Option<String> {
    None
}
