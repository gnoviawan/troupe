//! Pure Troupe Connect account, fleet, entitlement, and Composer target state (`#2386`).
//!
//! Mirrors `src/renderer/lib/troupe-connect/store.ts` and
//! `src/renderer/components/settings/troupe-connect/troupe-connect-copy.ts` 1:1
//! so the Rune client renders identical copy, 3-computer Free plan limits,
//! 6-digit headless approvals, fleet status badges, and Composer target picks.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use troupe_protocol::ws::{AuthHost, ConnectLinkStatus, GithubAccessibleRepo, Route, RouteKind};

use crate::remote::SavedHosts;

pub const PAGE: &str = "troupe-connect";
pub const DEFAULT_CONNECT_URL: &str = "https://connect.usetroupe.dev";
pub const DEFAULT_MAX_HOSTS: u32 = 3;
pub const PRO_MAX_HOSTS: u32 = 15;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectUserSummary {
    pub github_user_id: u64,
    pub github_login: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectEntitlement {
    pub plan: String,
    pub max_hosts: u32,
    pub active_hosts: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectSession {
    pub connect_url: String,
    pub session_token: String,
    pub issuer_public_spki: String,
    #[serde(default)]
    pub user: Option<ConnectUserSummary>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetHostRecord {
    pub host_id: String,
    pub display_name: String,
    pub public_spki: String,
    #[serde(default)]
    pub e2ee_only: bool,
    #[serde(default)]
    pub online: bool,
    #[serde(default)]
    pub relay_connected: bool,
    #[serde(default)]
    pub last_seen_at_ms: u64,
    #[serde(default)]
    pub managed_hostname: Option<String>,
    #[serde(default)]
    pub routes: Vec<Route>,
    #[serde(default)]
    pub repos: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingHeadlessHostRequest {
    pub request_id: String,
    #[serde(default)]
    pub code: String,
    pub host_id: String,
    pub display_name: String,
    #[serde(default)]
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectFleetReply {
    pub user: ConnectUserSummary,
    pub entitlement: ConnectEntitlement,
    pub issuer_public_spki: String,
    #[serde(default)]
    pub hosts: Vec<FleetHostRecord>,
    #[serde(default)]
    pub pending_requests: Vec<PendingHeadlessHostRequest>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectRemoteRepo {
    pub full_name: String,
    pub owner: String,
    pub name: String,
    pub default_branch: String,
    #[serde(default, rename = "private")]
    pub is_private: bool,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectMetaReply {
    pub connect_public_url: String,
    pub app_public_url: String,
    pub issuer_public_spki: String,
    pub default_max_hosts: u32,
    pub pro_max_hosts: u32,
    #[serde(default)]
    pub dev_auth_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaExceededState {
    pub plan: String,
    pub max_hosts: u32,
    pub active_hosts: u32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TroupeConnectModel {
    pub initialized: bool,
    pub loading: bool,
    pub linking_host: bool,
    pub connect_url: String,
    pub meta: Option<ConnectMetaReply>,
    pub session: Option<ConnectSession>,
    pub entitlement: Option<ConnectEntitlement>,
    pub fleet_hosts: Vec<FleetHostRecord>,
    pub pending_requests: Vec<PendingHeadlessHostRequest>,
    pub github_repos: Vec<ConnectRemoteRepo>,
    pub host_status: Option<ConnectLinkStatus>,
    pub error: Option<String>,
    pub quota_exceeded: Option<QuotaExceededState>,
    pub composer_target_host_id: Option<String>,
    pub composer_target_repo: Option<ConnectRemoteRepo>,
    pub advanced_open: bool,
    /// Sign-in generation: sign-out and an issuer change bump it, and a sign-in reply sent
    /// under an older generation is dropped instead of restoring the session.
    pub sign_in_generation: u64,
}

impl Default for TroupeConnectModel {
    fn default() -> Self {
        Self {
            initialized: false,
            loading: false,
            linking_host: false,
            connect_url: DEFAULT_CONNECT_URL.to_owned(),
            meta: None,
            session: None,
            entitlement: None,
            fleet_hosts: Vec::new(),
            pending_requests: Vec::new(),
            github_repos: Vec::new(),
            host_status: None,
            error: None,
            quota_exceeded: None,
            composer_target_host_id: None,
            composer_target_repo: None,
            advanced_open: false,
            sign_in_generation: 0,
        }
    }
}

#[must_use]
pub fn normalize_connect_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return DEFAULT_CONNECT_URL.to_owned();
    }
    url::Url::parse(trimmed)
        .ok()
        .and_then(|mut parsed| {
            if parsed.scheme() != "http" && parsed.scheme() != "https" {
                return None;
            }
            parsed.set_path("");
            parsed.set_query(None);
            parsed.set_fragment(None);
            Some(parsed.as_str().trim_end_matches('/').to_owned())
        })
        .unwrap_or_else(|| DEFAULT_CONNECT_URL.to_owned())
}

/// Plain-language fleet computer status (`troupe-connect-copy.ts` `humanFleetStatus`).
#[must_use]
pub fn human_fleet_status(host: &FleetHostRecord, is_http_origin: bool) -> &'static str {
    if !host.online {
        return "Offline";
    }
    if is_http_origin && host.routes.iter().any(|r| r.kind == RouteKind::Lan) {
        return "Online · Same Wi-Fi";
    }
    let has_usable_tailnet = host.routes.iter().any(|r| {
        r.kind == RouteKind::Tailnet
            && (is_http_origin || r.url.starts_with("https:") || r.url.starts_with("wss:"))
    });
    if has_usable_tailnet {
        return "Online · Tailnet";
    }
    if host.e2ee_only {
        "Online · Encrypted relay"
    } else {
        "Online · Cloud"
    }
}

/// The status line of "This computer", in the same words as "Your computers"
/// ([`human_fleet_status`]): the end-to-end encrypted relay reads "Encrypted relay" in both
/// places (React `thisComputerStatusLabel`, #2840).
#[must_use]
pub const fn this_computer_status_label(linked: bool, relay_connected: bool, e2ee_only: bool) -> &'static str {
    if !linked {
        "Not linked"
    } else if !relay_connected {
        "Linked · Connecting"
    } else if e2ee_only {
        "Online · Encrypted relay"
    } else {
        "Online · Cloud"
    }
}

/// Retryable sign-in error shown when the OAuth redirect names another issuer than the one the
/// sign-in started with (`consumeConnectSessionFragment` rejects it the same way).
pub const OAUTH_ISSUER_MISMATCH_MESSAGE: &str =
    "Sign-in came back from a different Troupe Connect server than the one it started with. Sign in again.";

/// What a launch fragment carried for Troupe Connect web sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectFragment {
    /// No `connect_session` in the fragment.
    None,
    /// A session token issued by the trusted issuer.
    Session {
        session_token: String,
        connect_url: String,
    },
    /// A session token whose `connect_url` is not the trusted issuer: discarded.
    IssuerMismatch { fragment_url: String },
}

/// The issuer an OAuth redirect may come back from: the one remembered before navigating,
/// else the saved session's, else the default (`consumeConnectSessionFragment`).
#[must_use]
pub fn trusted_oauth_issuer(remembered: Option<&str>, saved_session_url: Option<&str>) -> String {
    normalize_connect_url(
        remembered
            .filter(|u| !u.trim().is_empty())
            .or(saved_session_url)
            .unwrap_or(DEFAULT_CONNECT_URL),
    )
}

/// Consume `connect_session` (and optional `connect_url`) from a URL fragment, returning what
/// it carried and the cleaned hash. The token is stripped from the hash either way; it is
/// accepted only when the fragment names no issuer or names `trusted_issuer`.
#[must_use]
pub fn take_connect_session_fragment(hash: &str, trusted_issuer: &str) -> (ConnectFragment, String) {
    let prefixed = hash.starts_with('#');
    let body = hash.strip_prefix('#').unwrap_or(hash);
    if !body.contains("connect_session=") {
        return (ConnectFragment::None, hash.to_owned());
    }
    let mut token = None;
    let mut connect_url = None;
    let mut kept = Vec::new();
    for part in body.split('&') {
        if let Some(val) = part.strip_prefix("connect_session=") {
            if token.is_none() {
                let decoded = percent_decode_lossy(val);
                if !decoded.trim().is_empty() {
                    token = Some(decoded.trim().to_owned());
                }
            }
            continue;
        }
        if let Some(val) = part.strip_prefix("connect_url=") {
            if connect_url.is_none() {
                let decoded = percent_decode_lossy(val);
                if !decoded.trim().is_empty() {
                    connect_url = Some(normalize_connect_url(decoded.trim()));
                }
            }
            continue;
        }
        if !part.is_empty() {
            kept.push(part);
        }
    }
    let Some(token) = token else {
        return (ConnectFragment::None, hash.to_owned());
    };
    let mut cleaned = kept.join("&");
    if prefixed && !cleaned.is_empty() {
        cleaned.insert(0, '#');
    }
    let trusted = normalize_connect_url(trusted_issuer);
    if let Some(fragment_url) = connect_url
        && fragment_url != trusted
    {
        return (ConnectFragment::IssuerMismatch { fragment_url }, cleaned);
    }
    (
        ConnectFragment::Session {
            session_token: token,
            connect_url: trusted,
        },
        cleaned,
    )
}

fn percent_decode_lossy(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(b) = u8::from_str_radix(hex, 16)
            {
                out.push(b);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_owned())
}

/// Plan summary header (`troupe-connect-copy.ts` `planSummaryLabel`).
#[must_use]
pub fn plan_summary_label(plan: &str, active_hosts: u32, max_hosts: u32) -> String {
    let tier = match plan {
        "pro" => "Pro",
        "team" => "Team",
        _ => "Free",
    };
    format!("{tier} · {active_hosts} of {max_hosts} computers")
}

/// True when `repo_full_name` (`owner/repo`) matches one of the active host's project paths.
#[must_use]
pub fn is_repo_registered(repo_full_name: &str, project_paths: &[Option<String>]) -> bool {
    let needle = format!("/{}", repo_full_name.to_ascii_lowercase());
    project_paths.iter().flatten().any(|path| {
        let normalized = path
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        normalized.ends_with(&needle)
    })
}

/// Extracts `QuotaExceededState` when a link or approval error carries `HOST_LIMIT_EXCEEDED`.
#[must_use]
pub fn extract_error_state(
    code: Option<&str>,
    message: &str,
    details: Option<&Value>,
) -> (String, Option<QuotaExceededState>) {
    if code == Some("HOST_LIMIT_EXCEEDED") {
        let plan = details
            .and_then(|d| d.get("plan"))
            .and_then(Value::as_str)
            .unwrap_or("free")
            .to_owned();
        let max_hosts = details
            .and_then(|d| d.get("maxHosts"))
            .and_then(Value::as_u64)
            .map_or(DEFAULT_MAX_HOSTS, |v| v as u32);
        let active_hosts = details
            .and_then(|d| d.get("activeHosts"))
            .and_then(Value::as_u64)
            .map_or(max_hosts, |v| v as u32);
        return (
            message.to_owned(),
            Some(QuotaExceededState {
                plan,
                max_hosts,
                active_hosts,
                message: message.to_owned(),
            }),
        );
    }
    (message.to_owned(), None)
}

impl TroupeConnectModel {
    pub fn set_connect_url(&mut self, raw: &str) {
        let normalized = normalize_connect_url(raw);
        let changed = normalized != self.connect_url;
        self.connect_url = normalized.clone();
        if changed {
            self.bump_sign_in_generation();
            self.composer_target_host_id = None;
            self.composer_target_repo = None;
            if self
                .session
                .as_ref()
                .is_some_and(|s| normalize_connect_url(&s.connect_url) != normalized)
            {
                self.session = None;
                self.entitlement = None;
                self.fleet_hosts.clear();
                self.pending_requests.clear();
            }
        }
        if let Some(session) = &mut self.session {
            session.connect_url = normalized;
        }
    }

    /// Invalidates sign-in replies still in flight (sign-out, issuer change).
    pub fn bump_sign_in_generation(&mut self) {
        self.sign_in_generation = self.sign_in_generation.wrapping_add(1);
    }

    pub fn apply_fleet(
        &mut self,
        fleet: ConnectFleetReply,
        saved_hosts: &mut SavedHosts,
        now: u64,
        this_host_id: Option<&str>,
    ) {
        self.entitlement = Some(fleet.entitlement);
        self.fleet_hosts = fleet.hosts;
        self.pending_requests = fleet.pending_requests;
        if self
            .composer_target_host_id
            .as_deref()
            .is_some_and(|id| !self.fleet_hosts.iter().any(|h| h.host_id == id))
        {
            self.composer_target_host_id = None;
        }
        if let Some(session) = &mut self.session {
            session.issuer_public_spki = fleet.issuer_public_spki;
            session.user = Some(fleet.user);
        }
        self.sync_fleet_into_saved_hosts(saved_hosts, now, this_host_id);
    }

    /// Save the Connect computers as remote hosts. `this_host_id` is this desktop computer's
    /// own id: the host switcher already lists it as "This computer", so its Connect record is
    /// never saved as a remote host (it would list this PC twice and route it to itself through
    /// the relay, #2840). Browsers pass `None`: they have no "This computer" row.
    pub fn sync_fleet_into_saved_hosts(&self, saved_hosts: &mut SavedHosts, now: u64, this_host_id: Option<&str>) {
        for host in self.fleet_hosts.iter().filter(|h| Some(h.host_id.as_str()) != this_host_id) {
            let identity = AuthHost {
                id: host.host_id.clone(),
                display_name: host.display_name.clone(),
                public_spki: host.public_spki.clone(),
                generation: 1,
            };
            let _ = saved_hosts.upsert_host(&identity, &host.routes, now);
        }
    }

    pub fn merge_github_repos(
        &mut self,
        remote: Vec<ConnectRemoteRepo>,
        local_host_repos: &[GithubAccessibleRepo],
    ) {
        let mut seen = std::collections::BTreeSet::new();
        let mut merged = Vec::new();
        for repo in remote {
            if seen.insert(repo.full_name.to_ascii_lowercase()) {
                merged.push(repo);
            }
        }
        for hr in local_host_repos {
            if seen.insert(hr.full_name.to_ascii_lowercase()) {
                merged.push(ConnectRemoteRepo {
                    full_name: hr.full_name.clone(),
                    owner: hr.owner.clone(),
                    name: hr.name.clone(),
                    default_branch: hr.default_branch.clone(),
                    is_private: hr.is_private,
                    description: hr.description.clone(),
                });
            }
        }
        self.github_repos = merged;
    }

    pub fn record_failure(&mut self, code: Option<&str>, message: &str, details: Option<&Value>) {
        let (err, quota) = extract_error_state(code, message, details);
        self.error = Some(err);
        self.quota_exceeded = quota;
    }

    pub fn clear_error(&mut self) {
        self.error = None;
        self.quota_exceeded = None;
    }

    #[must_use]
    pub fn has_composer_pickers(&self) -> bool {
        !self.fleet_hosts.is_empty()
            || !self.github_repos.is_empty()
            || self.composer_target_host_id.is_some()
            || self.composer_target_repo.is_some()
    }
}

#[cfg(test)]
#[path = "connect_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "connect_props_tests.rs"]
mod props_tests;
