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
    let has_direct = host
        .routes
        .iter()
        .any(|r| matches!(r.kind, RouteKind::Lan | RouteKind::Tailnet));
    if has_direct && is_http_origin {
        return "Online · Same Wi-Fi";
    }
    if host.e2ee_only {
        "Online · Encrypted relay"
    } else {
        "Online · Cloud"
    }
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
        self.connect_url = normalized.clone();
        if let Some(session) = &mut self.session {
            session.connect_url = normalized;
        }
    }

    pub fn apply_fleet(
        &mut self,
        fleet: ConnectFleetReply,
        saved_hosts: &mut SavedHosts,
        now: u64,
    ) {
        self.entitlement = Some(fleet.entitlement);
        self.fleet_hosts = fleet.hosts;
        self.pending_requests = fleet.pending_requests;
        if let Some(session) = &mut self.session {
            session.issuer_public_spki = fleet.issuer_public_spki;
            session.user = Some(fleet.user);
        }
        self.sync_fleet_into_saved_hosts(saved_hosts, now);
    }

    pub fn sync_fleet_into_saved_hosts(&self, saved_hosts: &mut SavedHosts, now: u64) {
        for host in &self.fleet_hosts {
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
