//! Host-side Troupe Connect linking, headless 6-digit approval polling,
//! heartbeat publishing, and live status (`#2386`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use parking_lot::Mutex;
use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use troupe_protocol::ws::{ConnectLinkStatus, Route};

use crate::github::clone::registered_repo_slugs;
use crate::web::auth::{
    connect_grant::{default_workspace_root, ConnectConfigFile, DEFAULT_CONNECT_URL},
    identity::HostIdentity,
    routes as advertised_routes,
};
use crate::web::project_registry::ProjectRegistry;

const HTTP_TIMEOUT: Duration = Duration::from_secs(12);

pub struct DaemonRuntimeState {
    pub relay_connected: AtomicBool,
    pub local_port: AtomicU16,
    pub last_error: Mutex<Option<String>>,
    pub wake: Arc<Notify>,
}

impl Default for DaemonRuntimeState {
    fn default() -> Self {
        Self {
            relay_connected: AtomicBool::new(false),
            local_port: AtomicU16::new(0),
            last_error: Mutex::new(None),
            wake: Arc::new(Notify::new()),
        }
    }
}

static DAEMON_STATES: OnceLock<Mutex<BTreeMap<PathBuf, Arc<DaemonRuntimeState>>>> = OnceLock::new();

fn normalized_key(dir: &Path) -> PathBuf {
    std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

pub fn runtime_for_dir(dir: &Path) -> Arc<DaemonRuntimeState> {
    let key = normalized_key(dir);
    let map = DAEMON_STATES.get_or_init(|| Mutex::new(BTreeMap::new()));
    map.lock()
        .entry(key)
        .or_insert_with(|| Arc::new(DaemonRuntimeState::default()))
        .clone()
}

pub fn notify_config_changed(dir: &Path) {
    runtime_for_dir(dir).wake.notify_waiters();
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

pub fn validate_connect_url(raw: &str) -> Result<String, (String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = reqwest::Url::parse(trimmed).map_err(|_| {
        (
            "INVALID_CONNECT_URL".to_string(),
            "Invalid Troupe Connect server URL.".to_string(),
        )
    })?;
    if !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err((
            "INVALID_CONNECT_URL".to_string(),
            "Troupe Connect server URL cannot include credentials or query parameters.".to_string(),
        ));
    }
    let host = parsed.host_str().unwrap_or_default();
    let is_loopback = host == "127.0.0.1" || host == "localhost" || host == "[::1]";
    match parsed.scheme() {
        "https" => Ok(parsed.origin().ascii_serialization()),
        "http" if is_loopback => Ok(parsed.origin().ascii_serialization()),
        _ => Err((
            "INVALID_CONNECT_URL".to_string(),
            "Troupe Connect requires an HTTPS URL (or localhost for local development)."
                .to_string(),
        )),
    }
}

pub fn sign_host_transcript(host: &HostIdentity, transcript: &str) -> Result<String, String> {
    let pkcs8 = B64
        .decode(host.private_pkcs8.as_bytes())
        .map_err(|_| "corrupt host private key".to_string())?;
    let rng = SystemRandom::new();
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &pkcs8, &rng)
        .map_err(|_| "cannot load host P-256 key".to_string())?;
    let sig = pair
        .sign(&rng, transcript.as_bytes())
        .map_err(|_| "host P-256 signature failed".to_string())?;
    Ok(B64.encode(sig.as_ref()))
}

pub fn sign_host_link_attestation(
    host: &HostIdentity,
    github_user_id: u64,
    timestamp_ms: u64,
) -> Result<String, String> {
    let transcript =
        format!("troupe-connect-host-v1\n{}\n{github_user_id}\n{timestamp_ms}", host.id);
    sign_host_transcript(host, &transcript)
}

pub fn sign_relay_host_auth(host: &HostIdentity, timestamp_ms: u64) -> Result<String, String> {
    let transcript = format!("troupe-connect-relay-host-v1\n{}\n{timestamp_ms}", host.id);
    sign_host_transcript(host, &transcript)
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
    let mut cfg = ConnectConfigFile::load_or_default(state_dir);
    let url = match input.connect_url.as_deref() {
        Some(u) if !u.trim().is_empty() => validate_connect_url(u)?,
        _ => validate_connect_url(&cfg.connect_url)
            .unwrap_or_else(|_| DEFAULT_CONNECT_URL.to_string()),
    };
    let token = input.session_token.trim();
    if token.is_empty() {
        return Err((
            "AUTH_REQUIRED".to_string(),
            "Sign in to Troupe Connect first.".to_string(),
        ));
    }

    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name()).map_err(|e| {
        (
            "HOST_IDENTITY_ERROR".to_string(),
            format!("Cannot load host identity: {e:?}"),
        )
    })?;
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
        .or_else(|| cfg.display_name.clone())
        .unwrap_or_else(default_host_display_name);
    let e2ee_only = input.e2ee_only.unwrap_or(cfg.e2ee_only);
    if let Some(ws_root) = input
        .workspace_root
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        cfg.workspace_root = ws_root.to_string();
    } else if cfg.workspace_root.trim().is_empty() {
        cfg.workspace_root = default_workspace_root();
    }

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

    cfg.linked = true;
    cfg.connect_url = url;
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
    cfg.managed_hostname = linked.managed_hostname;
    cfg.managed_tunnel_token = linked.managed_tunnel_token;
    cfg.plan = Some(linked.entitlement.plan);
    cfg.max_hosts = Some(linked.entitlement.max_hosts);
    cfg.active_hosts = Some(linked.entitlement.active_hosts.unwrap_or(me.active_hosts.max(1)));
    cfg.save(state_dir).map_err(|e| {
        (
            "CONNECT_SAVE_ERROR".to_string(),
            format!("Cannot save Troupe Connect configuration: {e:?}"),
        )
    })?;

    *rt.last_error.lock() = None;
    notify_config_changed(state_dir);
    log::info!("Computer linked to Troupe Connect");
    Ok(current_status(state_dir))
}

pub async fn unlink_host(state_dir: &Path) -> Result<ConnectLinkStatus, (String, String)> {
    let mut cfg = ConnectConfigFile::load_or_default(state_dir);
    if let (true, Some(token), Ok(host)) = (
        cfg.linked,
        cfg.host_link_token.clone(),
        HostIdentity::load_or_create(state_dir, &default_host_display_name()),
    ) {
        if let Ok(client) = http_client() {
            let _ = client
                .delete(format!(
                    "{}/v1/hosts/{}",
                    cfg.connect_url.trim_end_matches('/'),
                    host.id
                ))
                .bearer_auth(token)
                .send()
                .await;
        }
    }
    cfg.linked = false;
    cfg.host_link_token = None;
    cfg.managed_hostname = None;
    cfg.managed_tunnel_token = None;
    cfg.github_user_id = None;
    cfg.github_login = None;
    cfg.active_hosts = None;
    cfg.save(state_dir).map_err(|e| {
        (
            "CONNECT_SAVE_ERROR".to_string(),
            format!("Cannot save Troupe Connect configuration: {e:?}"),
        )
    })?;

    let rt = runtime_for_dir(state_dir);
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
    let mut cfg = ConnectConfigFile::load_or_default(state_dir);
    if let Some(url) = input.connect_url.as_deref() {
        if !url.trim().is_empty() {
            cfg.connect_url = validate_connect_url(url)?;
        }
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
    if let Some(root) = input.workspace_root {
        let trimmed = root.trim();
        if !trimmed.is_empty() {
            cfg.workspace_root = trimmed.to_string();
        }
    }
    cfg.save(state_dir).map_err(|e| {
        (
            "CONNECT_SAVE_ERROR".to_string(),
            format!("Cannot save Troupe Connect settings: {e:?}"),
        )
    })?;
    if cfg.linked {
        let _ = send_heartbeat(state_dir, registry).await;
    }
    notify_config_changed(state_dir);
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
}

pub async fn send_heartbeat(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
) -> Result<(), String> {
    let mut cfg = ConnectConfigFile::load_or_default(state_dir);
    if !cfg.linked {
        return Ok(());
    }
    let Some(token) = cfg.host_link_token.clone() else {
        return Err("missing host link token".into());
    };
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
        .post(format!(
            "{}/v1/hosts/heartbeat",
            cfg.connect_url.trim_end_matches('/')
        ))
        .bearer_auth(token)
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
        if reply.managed_hostname != cfg.managed_hostname
            || reply.managed_tunnel_token != cfg.managed_tunnel_token
        {
            cfg.managed_hostname = reply.managed_hostname;
            cfg.managed_tunnel_token = reply.managed_tunnel_token;
            let _ = cfg.save(state_dir);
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
        return Err((
            "INVALID_GITHUB_LOGIN".to_string(),
            "GitHub username cannot be empty.".to_string(),
        ));
    }
    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name()).map_err(|e| {
        (
            "HOST_IDENTITY_ERROR".to_string(),
            format!("Cannot load host identity: {e:?}"),
        )
    })?;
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
    Ok((url, ticket))
}

/// Poll once for headless link approval. Returns `Ok(Some(status))` when
/// approved and saved, `Ok(None)` while still pending, and `Err` when expired.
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
        .map_err(|e| ("CONNECT_UNREACHABLE".to_string(), e.to_string()))?;
    if !resp.status().is_success() {
        return Err((
            "REQUEST_EXPIRED".to_string(),
            "Link request expired or was not found.".to_string(),
        ));
    }
    let body: PollHeadlessWire = resp
        .json()
        .await
        .map_err(|e| ("CONNECT_PROTOCOL_ERROR".to_string(), e.to_string()))?;
    match body.status.as_str() {
        "pending" => Ok(None),
        "approved" => {
            let mut cfg = ConnectConfigFile::load_or_default(state_dir);
            cfg.linked = true;
            cfg.connect_url = connect_url.to_string();
            cfg.issuer_public_spki = body.issuer_public_spki.unwrap_or_default();
            cfg.host_link_token = body.host_link_token;
            cfg.github_user_id = body.github_user_id;
            cfg.github_login = body.github_login;
            if let Some(name) = display_name.filter(|s| !s.trim().is_empty()) {
                cfg.display_name = Some(name.trim().to_string());
            } else if cfg.display_name.is_none() {
                cfg.display_name = Some(default_host_display_name());
            }
            cfg.save(state_dir).map_err(|e| {
                (
                    "CONNECT_SAVE_ERROR".to_string(),
                    format!("Cannot save Troupe Connect configuration: {e:?}"),
                )
            })?;
            notify_config_changed(state_dir);
            Ok(Some(current_status(state_dir)))
        }
        other => Err((
            "REQUEST_EXPIRED".to_string(),
            format!("Link request ended with status '{other}'."),
        )),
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
