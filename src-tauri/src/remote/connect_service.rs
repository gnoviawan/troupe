//! Host-side Troupe Connect linking, headless 6-digit approval polling,
//! heartbeat publishing, and live status (`#2386`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(test)]
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use troupe_protocol::ws::{ConnectLinkStatus, Route};

use crate::github::clone::registered_repo_slugs;
pub(crate) use crate::web::auth::connect_grant::{allowed_app_origins_for_config, sign_relay_host_auth};
use crate::web::auth::connect_grant::{sign_host_link_attestation, validate_connect_url};
use crate::web::auth::{
    connect_grant::{
        default_workspace_root, validate_workspace_root, ConnectConfigFile, PendingHeadlessRequest,
        DEFAULT_CONNECT_URL,
    },
    identity::HostIdentity,
    routes as advertised_routes,
};
use crate::web::project_registry::ProjectRegistry;

const HTTP_TIMEOUT: Duration = Duration::from_secs(12);

pub struct DaemonRuntimeState {
    pub relay_connected: AtomicBool,
    pub local_port: AtomicU16,
    pub last_error: Mutex<Option<String>>,
    pub wake: watch::Sender<u64>,
    pub config_lock: Mutex<()>,
    pub linked_app_origins: Mutex<Vec<String>>,
}

impl Default for DaemonRuntimeState {
    fn default() -> Self {
        let (wake, _) = watch::channel(0u64);
        Self {
            relay_connected: AtomicBool::new(false),
            local_port: AtomicU16::new(0),
            last_error: Mutex::new(None),
            wake,
            config_lock: Mutex::new(()),
            linked_app_origins: Mutex::new(Vec::new()),
        }
    }
}

static DAEMON_STATES: OnceLock<Mutex<BTreeMap<PathBuf, Arc<DaemonRuntimeState>>>> = OnceLock::new();

pub(crate) fn normalized_key(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

pub fn runtime_for_dir(dir: &Path) -> Arc<DaemonRuntimeState> {
    let key = normalized_key(dir);
    let map = DAEMON_STATES.get_or_init(|| Mutex::new(BTreeMap::new()));
    map.lock()
        .entry(key)
        .or_insert_with(|| {
            let rt = Arc::new(DaemonRuntimeState::default());
            if let Ok(Some(cfg)) = ConnectConfigFile::load(dir) {
                *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&cfg);
            }
            rt
        })
        .clone()
}

pub fn notify_config_changed(dir: &Path) {
    let rt = runtime_for_dir(dir);
    *rt.linked_app_origins.lock() = ConnectConfigFile::load(dir)
        .ok()
        .flatten()
        .as_ref()
        .map(allowed_app_origins_for_config)
        .unwrap_or_default();
    rt.wake.send_modify(|rev| *rev = rev.wrapping_add(1));
}

#[allow(dead_code)]
pub(crate) fn is_linked_connect_app_origin(origin: &str) -> bool {
    let trimmed = origin.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed
        .split_once("://")
        .is_none_or(|(_, rest)| rest.is_empty() || rest.contains('/'))
    {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return false;
    }
    let canonical = parsed.origin().ascii_serialization();
    if canonical == "null" {
        return false;
    }
    let Some(map) = DAEMON_STATES.get() else {
        return false;
    };
    map.lock()
        .values()
        .any(|rt| rt.linked_app_origins.lock().iter().any(|a| a == &canonical))
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn default_host_display_name() -> String {
    for var in ["TROUPE_HOST_NAME", "HOSTNAME", "COMPUTERNAME"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(64).collect();
            }
        }
    }
    #[cfg(unix)]
    if let Ok(raw) = std::fs::read_to_string("/etc/hostname") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(64).collect();
        }
    }
    "This computer".to_string()
}

fn http_client() -> Result<reqwest::Client, (String, String)> {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| ("CONNECT_HTTP_ERROR".to_string(), e.to_string()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MeUser {
    github_user_id: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EntitlementWire {
    plan: String,
    max_hosts: u32,
    #[serde(default)]
    active_hosts: Option<u32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MeResponse {
    user: MeUser,
    active_hosts: u32,
    issuer_public_spki: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HostLinkRequestWire {
    host_id: String,
    display_name: String,
    public_spki: String,
    timestamp_ms: u64,
    signature: String,
    e2ee_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_port: Option<u16>,
    routes: Vec<Route>,
    repos: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostLinkResponseWire {
    host_link_token: String,
    issuer_public_spki: String,
    github_user_id: u64,
    github_login: String,
    managed_hostname: Option<String>,
    managed_tunnel_token: Option<String>,
    entitlement: EntitlementWire,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectErrorWire {
    error: Option<String>,
    code: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectMetaWire {
    app_public_url: Option<String>,
}

async fn fetch_app_public_url(client: &reqwest::Client, connect_url: &str) -> Option<String> {
    let resp = client
        .get(format!("{}/v1/meta", connect_url.trim_end_matches('/')))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<ConnectMetaWire>()
        .await
        .ok()
        .and_then(|m| m.app_public_url)
        .and_then(|u| validate_connect_url(&u).ok())
}

fn save_err(ctx: &str, e: impl std::fmt::Debug) -> (String, String) {
    ("CONNECT_SAVE_ERROR".into(), format!("Cannot save Troupe Connect {ctx}: {e:?}"))
}

fn resolve_valid_workspace(
    explicit: Option<&str>,
    existing: &str,
    state_dir: &Path,
) -> Result<String, (String, String)> {
    if let Some(ws) = explicit {
        return validate_workspace_root(ws, state_dir);
    }
    if !existing.trim().is_empty() {
        if let Ok(valid) = validate_workspace_root(existing, state_dir) {
            return Ok(valid);
        }
    }
    validate_workspace_root(&default_workspace_root(), state_dir)
}

pub struct LinkHostInput {
    pub session_token: String,
    pub connect_url: Option<String>,
    pub display_name: Option<String>,
    pub e2ee_only: Option<bool>,
    pub workspace_root: Option<String>,
}

pub async fn link_host(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
    input: LinkHostInput,
) -> Result<ConnectLinkStatus, (String, String)> {
    let initial = ConnectConfigFile::load_or_default(state_dir);
    let url = match input.connect_url.as_deref() {
        Some(u) if !u.trim().is_empty() => validate_connect_url(u)?,
        _ => validate_connect_url(&initial.connect_url)
            .unwrap_or_else(|_| DEFAULT_CONNECT_URL.to_string()),
    };
    let validated_ws = resolve_valid_workspace(
        input.workspace_root.as_deref(),
        &initial.workspace_root,
        state_dir,
    )?;
    let token = input.session_token.trim();
    if token.is_empty() {
        return Err(("AUTH_REQUIRED".into(), "Sign in to Troupe Connect first.".into()));
    }

    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map_err(|e| ("HOST_IDENTITY_ERROR".into(), format!("Cannot load host identity: {e:?}")))?;
    let client = http_client()?;

    let me_resp = client
        .get(format!("{url}/v1/me"))
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| {
            (
                "CONNECT_UNREACHABLE".to_string(),
                format!("Could not reach Troupe Connect at {url}: {e}"),
            )
        })?;
    if !me_resp.status().is_success() {
        let err_body = me_resp.json::<ConnectErrorWire>().await.ok();
        return Err((
            err_body
                .as_ref()
                .and_then(|b| b.code.clone())
                .unwrap_or_else(|| "UNAUTHORIZED".to_string()),
            err_body
                .and_then(|b| b.error)
                .unwrap_or_else(|| "Troupe Connect session expired. Sign in again.".to_string()),
        ));
    }
    let me: MeResponse = me_resp.json().await.map_err(|e| {
        (
            "CONNECT_PROTOCOL_ERROR".to_string(),
            format!("Unexpected Troupe Connect /v1/me response: {e}"),
        )
    })?;

    let display_name = input
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| initial.display_name.clone())
        .unwrap_or_else(default_host_display_name);
    let e2ee_only = input.e2ee_only.unwrap_or(initial.e2ee_only);

    let rt = runtime_for_dir(state_dir);
    let port = rt.local_port.load(Ordering::Relaxed);
    let origin_port = (port > 0).then_some(port);
    let routes = advertised_routes::current(state_dir);
    let repos = registry.map(registered_repo_slugs).unwrap_or_default();
    let ts_ms = now_ms();
    let signature = sign_host_link_attestation(&host, me.user.github_user_id, ts_ms)
        .map_err(|e| ("HOST_SIGN_ERROR".to_string(), e))?;

    let link_resp = client
        .post(format!("{url}/v1/hosts/link"))
        .bearer_auth(token)
        .json(&HostLinkRequestWire {
            host_id: host.id.clone(),
            display_name: display_name.clone(),
            public_spki: host.public_spki.clone(),
            timestamp_ms: ts_ms,
            signature,
            e2ee_only,
            origin_port,
            routes,
            repos,
        })
        .send()
        .await
        .map_err(|e| {
            (
                "CONNECT_UNREACHABLE".to_string(),
                format!("Failed to link computer to Troupe Connect: {e}"),
            )
        })?;

    if !link_resp.status().is_success() {
        let err_body = link_resp.json::<ConnectErrorWire>().await.ok();
        let code = err_body
            .as_ref()
            .and_then(|b| b.code.clone())
            .unwrap_or_else(|| "LINK_FAILED".to_string());
        let message = err_body
            .and_then(|b| b.error)
            .unwrap_or_else(|| "Troupe Connect refused to link this computer.".to_string());
        return Err((code, message));
    }

    let linked: HostLinkResponseWire = link_resp.json().await.map_err(|e| {
        (
            "CONNECT_PROTOCOL_ERROR".to_string(),
            format!("Unexpected Troupe Connect link reply: {e}"),
        )
    })?;
    let app_public_url = fetch_app_public_url(&client, &url).await;

    {
        let _guard = rt.config_lock.lock();
        let mut cfg = ConnectConfigFile::load_or_default(state_dir);
        cfg.linked = true;
        cfg.connect_url = url;
        cfg.app_public_url = app_public_url;
        cfg.workspace_root = validated_ws;
        cfg.issuer_public_spki = if linked.issuer_public_spki.is_empty() {
            me.issuer_public_spki
        } else {
            linked.issuer_public_spki
        };
        cfg.display_name = Some(display_name);
        cfg.github_user_id = Some(linked.github_user_id);
        cfg.github_login = Some(linked.github_login);
        cfg.host_link_token = Some(linked.host_link_token);
        cfg.e2ee_only = e2ee_only;
        cfg.managed_hostname = if e2ee_only { None } else { linked.managed_hostname };
        cfg.managed_tunnel_token = if e2ee_only { None } else { linked.managed_tunnel_token };
        cfg.plan = Some(linked.entitlement.plan);
        cfg.max_hosts = Some(linked.entitlement.max_hosts);
        cfg.active_hosts = Some(linked.entitlement.active_hosts.unwrap_or(me.active_hosts.max(1)));
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        PendingHeadlessRequest::clear(state_dir);
    }

    *rt.last_error.lock() = None;
    notify_config_changed(state_dir);
    log::info!("Computer linked to Troupe Connect");
    Ok(current_status(state_dir))
}

pub async fn unlink_host(state_dir: &Path) -> Result<ConnectLinkStatus, (String, String)> {
    let initial = ConnectConfigFile::load_or_default(state_dir);
    if let (true, Some(token), Ok(host)) = (
        initial.linked,
        initial.host_link_token.clone(),
        HostIdentity::load_or_create(state_dir, &default_host_display_name()),
    ) {
        if let Ok(client) = http_client() {
            let _ = client
                .delete(format!(
                    "{}/v1/hosts/{}",
                    initial.connect_url.trim_end_matches('/'),
                    host.id
                ))
                .bearer_auth(token)
                .send()
                .await;
        }
    }
    let rt = runtime_for_dir(state_dir);
    {
        let _guard = rt.config_lock.lock();
        let mut cfg = ConnectConfigFile::load_or_default(state_dir);
        cfg.linked = false;
        cfg.app_public_url = None;
        cfg.host_link_token = None;
        cfg.managed_hostname = None;
        cfg.managed_tunnel_token = None;
        cfg.github_user_id = None;
        cfg.github_login = None;
        cfg.active_hosts = None;
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        PendingHeadlessRequest::clear(state_dir);
    }

    rt.relay_connected.store(false, Ordering::Relaxed);
    *rt.last_error.lock() = None;
    notify_config_changed(state_dir);
    log::info!("Computer unlinked from Troupe Connect");
    Ok(current_status(state_dir))
}

#[derive(Default, serde::Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConnectSettingsInput {
    pub display_name: Option<String>,
    pub e2ee_only: Option<bool>,
    pub workspace_root: Option<String>,
    pub connect_url: Option<String>,
}

pub async fn update_settings(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
    input: UpdateConnectSettingsInput,
) -> Result<ConnectLinkStatus, (String, String)> {
    let validated_url = match input.connect_url.as_deref() {
        Some(u) if !u.trim().is_empty() => Some(validate_connect_url(u)?),
        _ => None,
    };
    let validated_ws = match input.workspace_root.as_deref() {
        Some(ws) => Some(validate_workspace_root(ws, state_dir)?),
        None => None,
    };
    let rt = runtime_for_dir(state_dir);
    let is_linked = {
        let _guard = rt.config_lock.lock();
        let mut cfg = ConnectConfigFile::load_or_default(state_dir);
        if let Some(url) = validated_url {
            cfg.connect_url = url;
        }
        if let Some(name) = input.display_name {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                cfg.display_name = Some(trimmed.chars().take(64).collect());
            }
        }
        if let Some(e2ee) = input.e2ee_only {
            cfg.e2ee_only = e2ee;
            if e2ee {
                cfg.managed_hostname = None;
                cfg.managed_tunnel_token = None;
            }
        }
        if let Some(ws) = validated_ws {
            cfg.workspace_root = ws;
        }
        cfg.save(state_dir).map_err(|e| save_err("settings", e))?;
        cfg.linked
    };
    notify_config_changed(state_dir);
    if is_linked {
        let _ = send_heartbeat(state_dir, registry).await;
    }
    Ok(current_status(state_dir))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeartbeatWire {
    host_id: String,
    display_name: String,
    e2ee_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin_port: Option<u16>,
    routes: Vec<Route>,
    repos: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HeartbeatReplyWire {
    managed_hostname: Option<String>,
    managed_tunnel_token: Option<String>,
    #[serde(default)]
    app_public_url: Option<String>,
}

pub async fn send_heartbeat(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
) -> Result<(), String> {
    let Some(cfg) = ConnectConfigFile::load(state_dir).ok().flatten() else {
        return Ok(());
    };
    if !cfg.linked {
        return Ok(());
    }
    let Some(sent_token) = cfg.host_link_token.clone() else {
        return Err("missing host link token".into());
    };
    let sent_url = cfg.connect_url.clone();
    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map_err(|_| "cannot load host identity".to_string())?;
    let rt = runtime_for_dir(state_dir);
    let port = rt.local_port.load(Ordering::Relaxed);
    let routes = advertised_routes::current(state_dir);
    let repos = registry.map(registered_repo_slugs).unwrap_or_default();
    let display_name = cfg
        .display_name
        .clone()
        .unwrap_or_else(default_host_display_name);

    let client = http_client().map_err(|(_, m)| m)?;
    let resp = client
        .post(format!("{}/v1/hosts/heartbeat", sent_url.trim_end_matches('/')))
        .bearer_auth(&sent_token)
        .json(&HeartbeatWire {
            host_id: host.id,
            display_name,
            e2ee_only: cfg.e2ee_only,
            origin_port: (port > 0).then_some(port),
            routes,
            repos,
        })
        .send()
        .await
        .map_err(|e| format!("heartbeat request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("heartbeat returned HTTP {}", resp.status()));
    }
    if let Ok(reply) = resp.json::<HeartbeatReplyWire>().await {
        let _guard = rt.config_lock.lock();
        if let Ok(Some(mut latest)) = ConnectConfigFile::load(state_dir) {
            if latest.linked
                && latest.host_link_token.as_deref() == Some(sent_token.as_str())
                && latest.connect_url == sent_url
            {
                let (next_host, next_tok) = if latest.e2ee_only {
                    (None, None)
                } else {
                    (reply.managed_hostname, reply.managed_tunnel_token)
                };
                let next_app_url = reply
                    .app_public_url
                    .as_deref()
                    .and_then(|u| validate_connect_url(u).ok())
                    .or_else(|| latest.app_public_url.clone());
                if next_host != latest.managed_hostname
                    || next_tok != latest.managed_tunnel_token
                    || next_app_url != latest.app_public_url
                {
                    latest.managed_hostname = next_host;
                    latest.managed_tunnel_token = next_tok;
                    latest.app_public_url = next_app_url;
                    let _ = latest.save(state_dir);
                    *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&latest);
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadlessHostRequestTicket {
    pub request_id: String,
    pub code: String,
    pub expires_at_ms: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PollHeadlessWire {
    status: String,
    host_link_token: Option<String>,
    issuer_public_spki: Option<String>,
    github_user_id: Option<u64>,
    github_login: Option<String>,
}

pub async fn start_headless_link_request(
    state_dir: &Path,
    connect_url: Option<&str>,
    target_github_login: &str,
    display_name: Option<&str>,
) -> Result<(String, HeadlessHostRequestTicket), (String, String)> {
    let cfg = ConnectConfigFile::load_or_default(state_dir);
    let url = match connect_url {
        Some(u) if !u.trim().is_empty() => validate_connect_url(u)?,
        _ => validate_connect_url(&cfg.connect_url)
            .unwrap_or_else(|_| DEFAULT_CONNECT_URL.to_string()),
    };
    let login = target_github_login.trim().trim_start_matches('@');
    if login.is_empty() {
        return Err(("INVALID_GITHUB_LOGIN".into(), "GitHub username cannot be empty.".into()));
    }
    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map_err(|e| ("HOST_IDENTITY_ERROR".into(), format!("Cannot load host identity: {e:?}")))?;
    let name = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(cfg.display_name)
        .unwrap_or_else(default_host_display_name);

    let client = http_client()?;
    let resp = client
        .post(format!("{url}/v1/host-requests"))
        .json(&serde_json::json!({
            "targetGithubLogin": login,
            "hostId": host.id,
            "displayName": name,
            "publicSpki": host.public_spki,
        }))
        .send()
        .await
        .map_err(|e| ("CONNECT_UNREACHABLE".to_string(), e.to_string()))?;
    if !resp.status().is_success() {
        return Err((
            "REQUEST_FAILED".to_string(),
            format!("Troupe Connect returned HTTP {}", resp.status()),
        ));
    }
    let ticket: HeadlessHostRequestTicket = resp
        .json()
        .await
        .map_err(|e| ("CONNECT_PROTOCOL_ERROR".to_string(), e.to_string()))?;
    PendingHeadlessRequest {
        version: 1,
        connect_url: url.clone(),
        request_id: ticket.request_id.clone(),
        code: ticket.code.clone(),
        target_github_login: login.to_string(),
        display_name: Some(name),
        expires_at_ms: ticket.expires_at_ms,
    }
    .save(state_dir)
    .map_err(|e| save_err("pending link request", e))?;
    notify_config_changed(state_dir);
    Ok((url, ticket))
}

/// Poll once for headless link approval. Returns `Ok(Some(status))` when
/// approved and saved, `Ok(None)` while still pending, `Err(("CONNECT_TRANSIENT", ..))`
/// on HTTP 429/5xx or transient network errors, and `Err(("REQUEST_EXPIRED", ..))` on expiry.
pub async fn poll_headless_link_once(
    state_dir: &Path,
    connect_url: &str,
    request_id: &str,
    display_name: Option<&str>,
) -> Result<Option<ConnectLinkStatus>, (String, String)> {
    let client = http_client()?;
    let resp = client
        .get(format!(
            "{}/v1/host-requests/{}",
            connect_url.trim_end_matches('/'),
            request_id
        ))
        .send()
        .await
        .map_err(|e| ("CONNECT_TRANSIENT".to_string(), e.to_string()))?;
    let http_status = resp.status();
    if http_status == reqwest::StatusCode::TOO_MANY_REQUESTS || http_status.is_server_error() {
        return Err((
            "CONNECT_TRANSIENT".to_string(),
            format!("Troupe Connect temporarily unavailable (HTTP {http_status})."),
        ));
    }
    if !http_status.is_success() {
        PendingHeadlessRequest::clear(state_dir);
        return Err((
            "REQUEST_EXPIRED".to_string(),
            "Link request expired or was not found.".to_string(),
        ));
    }
    let body: PollHeadlessWire = resp
        .json()
        .await
        .map_err(|e| ("CONNECT_TRANSIENT".to_string(), e.to_string()))?;
    match body.status.as_str() {
        "pending" => Ok(None),
        "approved" => {
            let app_public_url = fetch_app_public_url(&client, connect_url).await;
            let rt = runtime_for_dir(state_dir);
            {
                let _guard = rt.config_lock.lock();
                let mut cfg = ConnectConfigFile::load_or_default(state_dir);
                cfg.linked = true;
                cfg.connect_url = connect_url.to_string();
                cfg.app_public_url = app_public_url;
                cfg.issuer_public_spki = body.issuer_public_spki.unwrap_or_default();
                cfg.host_link_token = body.host_link_token;
                cfg.github_user_id = body.github_user_id;
                cfg.github_login = body.github_login;
                if let Ok(valid_ws) = resolve_valid_workspace(None, &cfg.workspace_root, state_dir) {
                    cfg.workspace_root = valid_ws;
                }
                if let Some(name) = display_name.filter(|s| !s.trim().is_empty()) {
                    cfg.display_name = Some(name.trim().to_string());
                } else if cfg.display_name.is_none() {
                    cfg.display_name = Some(default_host_display_name());
                }
                cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
                PendingHeadlessRequest::clear(state_dir);
            }
            notify_config_changed(state_dir);
            Ok(Some(current_status(state_dir)))
        }
        other => {
            PendingHeadlessRequest::clear(state_dir);
            Err((
                "REQUEST_EXPIRED".to_string(),
                format!("Link request ended with status '{other}'."),
            ))
        }
    }
}

pub fn current_status(state_dir: &Path) -> ConnectLinkStatus {
    let cfg = ConnectConfigFile::load_or_default(state_dir);
    let host_id = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map(|h| h.id)
        .unwrap_or_default();
    let rt = runtime_for_dir(state_dir);
    let last_error = rt.last_error.lock().clone();
    ConnectLinkStatus {
        linked: cfg.linked,
        connect_url: cfg.connect_url,
        host_id,
        display_name: cfg.display_name.unwrap_or_else(default_host_display_name),
        e2ee_only: cfg.e2ee_only,
        workspace_root: cfg.workspace_root,
        relay_connected: cfg.linked && rt.relay_connected.load(Ordering::Relaxed),
        github_user_id: cfg.github_user_id,
        github_login: cfg.github_login,
        managed_hostname: cfg.managed_hostname,
        plan: cfg.plan,
        max_hosts: cfg.max_hosts,
        active_hosts: cfg.active_hosts,
        last_error,
    }
}

#[cfg(test)]
#[path = "connect_service_tests.rs"]
mod tests;
