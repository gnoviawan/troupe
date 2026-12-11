//! `GET /host/release-notes/{version}` — the GitHub release notes behind the desktop
//! client's What's New dialog. The host fetches them server-side so the Rune client does not
//! depend on a browser CSP exception for `api.github.com`.
//!
//! The route is best-effort like the React facade: a missing release, a network failure or a
//! malformed upstream answer is `success: true, data: null`; the client still records the
//! version as seen so a flaky GitHub request does not pin a stale popup on every launch.

use std::sync::OnceLock;
use std::time::Duration;

use axum::{
    extract::Path,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::Serialize;

use crate::web::fs_api::IpcBody;

const GITHUB_RELEASE_BY_TAG_URL: &str = "https://api.github.com/repos/gnoviawan/troupe/releases/tags";
const USER_AGENT: &str = "troupe-release-notes";
const REQUEST_TIMEOUT_SECS: u64 = 8;
pub(crate) const MAX_VERSION_LEN: usize = 64;

/// The release notes for one app version (`ReleaseNotes` in `tauri-release-notes.ts`).
#[derive(Clone, Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub version: String,
    pub notes: Option<String>,
    pub html_url: Option<String>,
}

fn client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
                .build()
                .map_err(|e| format!("network error: failed to build the release-notes client: {e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// `normalizeVersion`: strip a leading `v` and build/prerelease metadata, then compare and
/// fetch only the numeric release components.
pub(crate) fn normalize_version(version: &str) -> String {
    version.trim().trim_start_matches(['v', 'V']).split(['+', '-']).next().unwrap_or(version).to_owned()
}

pub(crate) fn valid_version(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= MAX_VERSION_LEN
        && version.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
}

/// Fetch one release by tag. `None` covers every failure shape; this dialog must never block
/// startup or surface an error.
pub async fn fetch_release_notes(version: &str) -> Option<ReleaseNotes> {
    let version = normalize_version(version);
    if !valid_version(&version) {
        return None;
    }
    let url = format!("{GITHUB_RELEASE_BY_TAG_URL}/v{version}");
    let response = client().ok()?.get(&url).header("Accept", "application/vnd.github+json").send().await.ok()?;
    if !response.status().is_success() {
        tracing::debug!(target: "termul::web::release_notes", status = %response.status(), "release notes fetch returned no release");
        return None;
    }
    let release: serde_json::Value = response.json().await.ok()?;
    let notes = release.get("body").and_then(serde_json::Value::as_str).map(str::trim).filter(|body| !body.is_empty()).map(str::to_owned);
    let html_url = release.get("html_url").and_then(serde_json::Value::as_str).filter(|url| url.starts_with("https://")).map(str::to_owned);
    Some(ReleaseNotes { version, notes, html_url })
}

pub async fn release_notes(Path(version): Path<String>) -> impl IntoResponse {
    let data = fetch_release_notes(&version).await;
    (StatusCode::OK, Json(IpcBody::<Option<ReleaseNotes>>::ok(data)))
}

