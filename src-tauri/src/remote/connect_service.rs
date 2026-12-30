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
use crate::telemetry::catalog::{OwnerHash, TelemetryEvent, Tier};
use crate::telemetry::Telemetry;
use crate::web::auth::challenge::valid_spki;
pub(crate) use crate::web::auth::connect_grant::{allowed_app_origins_for_config, sign_relay_host_auth};
use crate::web::auth::connect_grant::{
    acquire_connect_file_lock, sign_host_link_attestation, validate_connect_url, PendingRemoteUnlink,
};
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

/// Error code Connect answers a heartbeat with when it has no record of this host.
pub(crate) const HOST_NOT_LINKED: &str = "HOST_NOT_LINKED";
pub(crate) const LINK_LOST_MESSAGE: &str =
    "Troupe Connect no longer has this computer linked. Link it again.";

/// Whether Connect still knows this host. `Lost` holds while Connect answers
/// heartbeats with `HOST_NOT_LINKED`; only a successful link or heartbeat, or
/// an unlink, clears it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinkHealth {
    #[default]
    Healthy,
    Lost { failed_beats: u32 },
}

/// Why one heartbeat failed.
#[derive(Debug, PartialEq, Eq)]
pub enum HeartbeatError {
    /// Connect has no record of this host (404 `HOST_NOT_LINKED`).
    HostNotLinked,
    Other(String),
}

impl std::fmt::Display for HeartbeatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::HostNotLinked => write!(f, "heartbeat returned HTTP 404 {HOST_NOT_LINKED}"),
            Self::Other(msg) => f.write_str(msg),
        }
    }
}

/// Marks a lost link on disk so `troupe-server connect status`, which runs in
/// its own process, sees it too. Only written while the config still holds the
/// link token the failing heartbeat sent, and removed by every relink or
/// unlink, so it always describes the current link.
const LINK_LOST_FILE: &str = "connect-link-lost";

fn link_lost_marked(state_dir: &Path) -> bool {
    crate::web::auth::persistence::remote_existing(state_dir)
        .is_ok_and(|dir| dir.join(LINK_LOST_FILE).exists())
}

fn set_link_lost_marker(state_dir: &Path, lost: bool) {
    let result = if lost {
        crate::web::auth::persistence::remote(state_dir)
            .map_err(|e| format!("{e:?}"))
            .and_then(|dir| std::fs::write(dir.join(LINK_LOST_FILE), b"").map_err(|e| e.to_string()))
    } else {
        match crate::web::auth::persistence::remote_existing(state_dir) {
            Ok(dir) => match std::fs::remove_file(dir.join(LINK_LOST_FILE)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                _ => Ok(()),
            },
            Err(_) => Ok(()),
        }
    };
    if let Err(err) = result {
        log::warn!("Cannot update the Troupe Connect link-lost marker: {err}");
    }
}

/// Clears the lost state. Callers hold the connect state lock.
fn mark_link_healthy(state_dir: &Path, rt: &DaemonRuntimeState) -> bool {
    let was_lost = std::mem::take(&mut *rt.link_health.lock()) != LinkHealth::Healthy;
    if was_lost || link_lost_marked(state_dir) {
        set_link_lost_marker(state_dir, false);
        return true;
    }
    was_lost
}

impl From<String> for HeartbeatError {
    fn from(msg: String) -> Self {
        Self::Other(msg)
    }
}

pub struct DaemonRuntimeState {
    pub relay_connected: AtomicBool,
    pub local_port: AtomicU16,
    pub last_error: Mutex<Option<String>>,
    pub link_health: Mutex<LinkHealth>,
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
            link_health: Mutex::new(LinkHealth::Healthy),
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
    if trimmed.is_empty()
        || trimmed
            .split_once("://")
            .is_none_or(|(_, rest)| rest.is_empty() || rest.contains('/'))
    {
        return false;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else { return false };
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
    DAEMON_STATES.get().is_some_and(|map| {
        map.lock()
            .values()
            .any(|rt| rt.linked_app_origins.lock().iter().any(|a| a == &canonical))
    })
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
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
struct MeUser { github_user_id: u64 }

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
struct ConnectErrorWire { error: Option<String>, code: Option<String> }

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectMetaWire { app_public_url: Option<String> }

/// Records which account this computer is linked to, once per link. The marker
/// is saved before the event is recorded, so an unwritable disk cannot repeat
/// it. Nothing is stored while there is no sender or usage stats may not leave.
fn report_owner_link(
    state_dir: &Path,
    sent_token: &str,
    sent_url: &str,
    owner_hash: Option<&str>,
    telemetry: Option<&Telemetry>,
) {
    let Some(telemetry) = telemetry.filter(|t| t.allows(Tier::Usage)) else { return };
    let Some(owner) = owner_hash.and_then(OwnerHash::parse) else { return };
    let marked = with_connect_state_lock(state_dir, || {
        let mut cfg = load_for_update(state_dir)?;
        let same_link =
            cfg.linked && cfg.host_link_token.as_deref() == Some(sent_token) && cfg.connect_url == sent_url;
        if !same_link || cfg.owner_link_reported {
            return Ok(false);
        }
        cfg.owner_link_reported = true;
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        Ok(true)
    });
    match marked {
        Ok(true) => {
            telemetry.record(TelemetryEvent::InstallOwnerObserved(owner));
            telemetry.send_soon();
            log::info!("Troupe Connect owner link recorded for usage stats");
        }
        Ok(false) => {}
        Err((code, _)) => log::warn!("Troupe Connect owner link not recorded: {code}"),
    }
}

/// Counts a link that a process without telemetry made. As for a link made
/// here, consent is asked once: with usage stats off it is never counted.
fn count_cli_link(state_dir: &Path, telemetry: Option<&Telemetry>) {
    let Some(telemetry) = telemetry else { return };
    let taken = with_connect_state_lock(state_dir, || {
        let mut cfg = load_for_update(state_dir)?;
        if !std::mem::take(&mut cfg.link_uncounted) {
            return Ok(false);
        }
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        Ok(true)
    });
    match taken {
        Ok(true) => {
            telemetry.record(TelemetryEvent::ConnectLinked);
            telemetry.send_soon();
        }
        Ok(false) => {}
        Err((code, _)) => log::warn!("Troupe Connect link not counted: {code}"),
    }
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

/// Load the configuration for a read-modify-write. Only an absent file falls
/// back to defaults; an unreadable one is an error so it is never overwritten.
fn load_for_update(state_dir: &Path) -> Result<ConnectConfigFile, (String, String)> {
    ConnectConfigFile::load(state_dir)
        .map(Option::unwrap_or_default)
        .map_err(|e| {
            log::warn!("Troupe Connect configuration is unreadable: {e:?}");
            (
                "CONNECT_CONFIG_UNREADABLE".into(),
                "The Troupe Connect configuration (remote/connect.json) is unreadable; repair or remove it, then retry.".into(),
            )
        })
}

fn with_connect_state_lock<T>(
    state_dir: &Path,
    f: impl FnOnce() -> Result<T, (String, String)>,
) -> Result<T, (String, String)> {
    let rt = runtime_for_dir(state_dir);
    let _mem = rt.config_lock.lock();
    let _file = acquire_connect_file_lock(state_dir).map_err(|e| save_err("state lock", e))?;
    f()
}

pub(crate) fn clear_pending_headless_if_matching(state_dir: &Path, request_id: &str) -> bool {
    let rt = runtime_for_dir(state_dir);
    let _mem = rt.config_lock.lock();
    let _file = acquire_connect_file_lock(state_dir).ok();
    if PendingHeadlessRequest::load(state_dir)
        .as_ref()
        .is_some_and(|p| p.request_id == request_id)
    {
        match PendingHeadlessRequest::remove(state_dir) {
            Ok(()) => true,
            Err(err) => {
                log::warn!("Cannot remove the pending Troupe Connect link request: {err:?}");
                false
            }
        }
    } else {
        false
    }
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

async fn decode_connect_err(resp: reqwest::Response, fallback_code: &str, fallback_msg: &str) -> (String, String) {
    let body = resp.json::<ConnectErrorWire>().await.ok();
    let code = body.as_ref().and_then(|b| b.code.clone()).unwrap_or_else(|| fallback_code.into());
    let msg = body.and_then(|b| b.error).unwrap_or_else(|| fallback_msg.into());
    (code, msg)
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
    let initial = load_for_update(state_dir)?;
    let url = match input.connect_url.as_deref() {
        Some(u) if !u.trim().is_empty() => validate_connect_url(u)?,
        _ => validate_connect_url(&initial.connect_url).unwrap_or_else(|_| DEFAULT_CONNECT_URL.into()),
    };
    let validated_ws = resolve_valid_workspace(input.workspace_root.as_deref(), &initial.workspace_root, state_dir)?;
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
        .map_err(|e| ("CONNECT_UNREACHABLE".into(), format!("Could not reach Troupe Connect at {url}: {e}")))?;
    if !me_resp.status().is_success() {
        return Err(decode_connect_err(me_resp, "UNAUTHORIZED", "Troupe Connect session expired. Sign in again.").await);
    }
    let me: MeResponse = me_resp
        .json()
        .await
        .map_err(|e| ("CONNECT_PROTOCOL_ERROR".into(), format!("Unexpected Troupe Connect /v1/me response: {e}")))?;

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
        .map_err(|e| ("CONNECT_UNREACHABLE".into(), format!("Failed to link computer to Troupe Connect: {e}")))?;
    if !link_resp.status().is_success() {
        return Err(decode_connect_err(link_resp, "LINK_FAILED", "Troupe Connect refused to link this computer.").await);
    }

    let linked: HostLinkResponseWire = link_resp
        .json()
        .await
        .map_err(|e| ("CONNECT_PROTOCOL_ERROR".into(), format!("Unexpected Troupe Connect link reply: {e}")))?;
    let host_link_token = linked.host_link_token.trim().to_string();
    let issuer_public_spki = [linked.issuer_public_spki.trim(), me.issuer_public_spki.trim()]
        .into_iter()
        .find(|spki| valid_spki(spki).is_ok())
        .map(str::to_string);
    let Some(issuer_public_spki) = issuer_public_spki.filter(|_| !host_link_token.is_empty()) else {
        log::warn!("Troupe Connect link rejected: missing host link token or invalid issuer key");
        return Err((
            "CONNECT_PROTOCOL_ERROR".into(),
            "Troupe Connect returned an incomplete or invalid link reply.".into(),
        ));
    };
    let app_public_url = fetch_app_public_url(&client, &url).await;

    with_connect_state_lock(state_dir, || {
        let mut cfg = load_for_update(state_dir)?;
        cfg.linked = true;
        cfg.pending_unlinks.retain(|p| !(p.connect_url == url && p.host_id == host.id));
        cfg.connect_url = url;
        cfg.app_public_url = app_public_url;
        cfg.workspace_root = validated_ws;
        cfg.issuer_public_spki = issuer_public_spki;
        cfg.display_name = Some(display_name.clone());
        cfg.github_user_id = Some(linked.github_user_id);
        cfg.github_login = Some(linked.github_login);
        cfg.host_link_token = Some(host_link_token);
        cfg.e2ee_only = e2ee_only;
        cfg.managed_hostname = if e2ee_only { None } else { linked.managed_hostname };
        cfg.managed_tunnel_token = if e2ee_only { None } else { linked.managed_tunnel_token };
        cfg.plan = Some(linked.entitlement.plan);
        cfg.max_hosts = Some(linked.entitlement.max_hosts);
        cfg.active_hosts = Some(linked.entitlement.active_hosts.unwrap_or(me.active_hosts.max(1)));
        cfg.owner_link_reported = false;
        cfg.link_uncounted = crate::telemetry::installed().is_none();
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        PendingHeadlessRequest::clear(state_dir);
        mark_link_healthy(state_dir, &rt);
        *rt.last_error.lock() = None;
        Ok(())
    })?;

    rename_host_identity(state_dir, &display_name);
    notify_config_changed(state_dir);
    log::info!("Computer linked to Troupe Connect");
    crate::telemetry::record(TelemetryEvent::ConnectLinked);
    Ok(current_status(state_dir))
}

async fn perform_remote_unlink_http(target: &PendingRemoteUnlink) -> bool {
    let Ok(client) = http_client() else { return false };
    let url = format!("{}/v1/hosts/{}", target.connect_url.trim_end_matches('/'), target.host_id);
    match client.delete(url).bearer_auth(&target.host_link_token).send().await {
        Ok(resp) => {
            resp.status().is_success()
                || matches!(resp.status(), reqwest::StatusCode::NOT_FOUND | reqwest::StatusCode::GONE)
        }
        Err(err) => {
            log::warn!("Troupe Connect remote unlink request failed: {err}");
            false
        }
    }
}

/// Drop `pending` from the deferred revocations once its control plane has
/// confirmed the removal.
fn forget_deferred_unlink(state_dir: &Path, pending: &PendingRemoteUnlink) -> Result<(), (String, String)> {
    with_connect_state_lock(state_dir, || {
        let mut latest = load_for_update(state_dir)?;
        let before = latest.pending_unlinks.len();
        latest.pending_unlinks.retain(|p| p != pending);
        if latest.pending_unlinks.len() != before {
            latest.save(state_dir).map_err(|e| save_err("configuration", e))?;
        }
        Ok(())
    })
}

/// Retry every deferred revocation against its own control plane and host
/// identity. Returns `true` when none is left outstanding.
async fn revoke_deferred(state_dir: &Path, targets: &[PendingRemoteUnlink]) -> bool {
    let mut all_done = true;
    for pending in targets {
        if !perform_remote_unlink_http(pending).await {
            all_done = false;
            continue;
        }
        if let Err((_, msg)) = forget_deferred_unlink(state_dir, pending) {
            log::warn!("Troupe Connect remote unlink confirmed, but the record was not removed: {msg}");
            all_done = false;
        } else {
            log::info!("Troupe Connect deferred remote unlink completed");
        }
    }
    all_done
}

pub(crate) async fn retry_pending_unlink(state_dir: &Path) -> bool {
    match ConnectConfigFile::load(state_dir) {
        Ok(Some(cfg)) => revoke_deferred(state_dir, &cfg.pending_unlinks).await,
        Ok(None) => true,
        Err(_) => false,
    }
}

pub async fn unlink_host(state_dir: &Path) -> Result<ConnectLinkStatus, (String, String)> {
    let rt = runtime_for_dir(state_dir);
    let (targets, cancelled) = with_connect_state_lock(state_dir, || {
        let mut cfg = load_for_update(state_dir)?;
        if cfg.linked {
            if let Some(tok) = cfg.host_link_token.take().filter(|t| !t.trim().is_empty()) {
                let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
                    .map_err(|e| ("HOST_IDENTITY_ERROR".into(), format!("Cannot load host identity: {e:?}")))?;
                let record = PendingRemoteUnlink {
                    connect_url: cfg.connect_url.clone(),
                    host_id: host.id,
                    host_link_token: tok,
                };
                if !cfg.pending_unlinks.contains(&record) {
                    cfg.pending_unlinks.push(record);
                }
            }
        }
        cfg.linked = false;
        // Both clients only let a linked computer turn it on; a leftover switch would refuse
        // every public address with no way to clear it.
        cfg.e2ee_only = false;
        cfg.app_public_url = None;
        cfg.host_link_token = None;
        cfg.managed_hostname = None;
        cfg.managed_tunnel_token = None;
        cfg.github_user_id = None;
        cfg.github_login = None;
        cfg.active_hosts = None;
        cfg.owner_link_reported = false;
        cfg.link_uncounted = false;
        cfg.save(state_dir).map_err(|e| save_err("configuration", e))?;
        mark_link_healthy(state_dir, &rt);
        *rt.last_error.lock() = None;
        Ok((cfg.pending_unlinks.clone(), PendingHeadlessRequest::remove(state_dir)))
    })?;

    rt.relay_connected.store(false, Ordering::Relaxed);
    notify_config_changed(state_dir);

    let remote_done = revoke_deferred(state_dir, &targets).await;
    if let Err(err) = cancelled {
        log::warn!("Troupe Connect unlink could not cancel the pending link request: {err:?}");
        return Err((
            "CONNECT_PENDING_CANCEL_INCOMPLETE".into(),
            "Disconnected locally, but the pending link request could not be removed; run unlink again to retry.".into(),
        ));
    }
    if !remote_done {
        return Err((
            "CONNECT_REMOTE_UNLINK_INCOMPLETE".into(),
            "Disconnected locally, but remote removal failed; run unlink again to retry.".into(),
        ));
    }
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
    let renamed_to = input
        .display_name
        .as_deref()
        .and_then(crate::web::auth::identity::clean_display_name);
    let is_linked = with_connect_state_lock(state_dir, || {
        let mut cfg = load_for_update(state_dir)?;
        if let Some(url) = validated_url {
            if cfg.linked {
                let current_origin = validate_connect_url(&cfg.connect_url)
                    .unwrap_or_else(|_| cfg.connect_url.trim().trim_end_matches('/').to_string());
                if url != current_origin {
                    return Err((
                        "CONNECT_RELINK_REQUIRED".into(),
                        "Unlink or relink this host before changing the Troupe Connect URL.".into(),
                    ));
                }
            }
            cfg.connect_url = url;
        }
        if let Some(name) = renamed_to.clone() {
            cfg.display_name = Some(name);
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
        Ok(cfg.linked)
    })?;
    if let Some(name) = renamed_to.as_deref() {
        rename_host_identity(state_dir, name);
    }
    notify_config_changed(state_dir);
    if is_linked {
        let _ = send_heartbeat(state_dir, registry).await;
    }
    Ok(current_status(state_dir))
}

/// One name per computer (#2840 H1): the device-trust identity follows the
/// Connect computer name. The open auth service renames in memory and on
/// disk; without one, only the file changes. A host with no identity yet
/// creates it later under the saved Connect name.
pub fn rename_host_identity(state_dir: &Path, name: &str) {
    let result = match crate::web::auth::principal::RemoteAuth::shared_open(state_dir) {
        Some(auth) => auth.rename_host(name).map(|_| ()),
        None => HostIdentity::rename(state_dir, name).map(|_| ()),
    };
    match result {
        Ok(()) => log::info!("[connect] computer name saved for device trust"),
        Err(crate::web::auth::persistence::Error::Io(e))
            if e.kind() == std::io::ErrorKind::NotFound =>
        {
            log::info!("[connect] no host identity yet; it takes the computer name when created");
        }
        Err(_) => log::warn!("[connect] computer name not saved for device trust"),
    }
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
    #[serde(default)]
    owner_hash: Option<String>,
}

/// Publish a heartbeat and apply its reply. Failures are logged here so
/// callers that only schedule the next beat still leave a record.
/// A `HOST_NOT_LINKED` reply marks the link lost (logged once per loss);
/// a successful beat clears it.
pub async fn send_heartbeat(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
) -> Result<(), HeartbeatError> {
    let result = send_heartbeat_inner(state_dir, registry, crate::telemetry::installed().as_deref()).await;
    match &result {
        Ok(()) => {}
        // Logged where the loss is recorded, once per loss.
        Err(HeartbeatError::HostNotLinked) => {}
        Err(err) => log::warn!("Troupe Connect heartbeat failed: {err}"),
    }
    result
}

/// Records a `HOST_NOT_LINKED` answer, but only while the config still holds
/// the token that heartbeat sent. The check and the write share the connect
/// state lock with `link_host`, so a relink racing the 404 cannot be marked lost.
fn record_host_not_linked(state_dir: &Path, sent_token: &str, sent_url: &str) -> bool {
    let rt = runtime_for_dir(state_dir);
    with_connect_state_lock(state_dir, || {
        let current = ConnectConfigFile::load(state_dir).ok().flatten();
        let still_same_link = current.is_some_and(|c| {
            c.linked && c.host_link_token.as_deref() == Some(sent_token) && c.connect_url == sent_url
        });
        if !still_same_link {
            return Ok(false);
        }
        let first = {
            let mut health = rt.link_health.lock();
            let failed_beats = match *health {
                LinkHealth::Healthy => 0,
                LinkHealth::Lost { failed_beats } => failed_beats,
            };
            *health = LinkHealth::Lost { failed_beats: failed_beats.saturating_add(1) };
            failed_beats == 0
        };
        // Retried on every lost beat so a failed first write still reaches the status CLI.
        if !link_lost_marked(state_dir) {
            set_link_lost_marker(state_dir, true);
        }
        if first {
            log::warn!(
                "Troupe Connect heartbeat failed: {HOST_NOT_LINKED}; Connect has no record of this computer. \
                 Marking the link lost; link it again from Remote access"
            );
        }
        *rt.last_error.lock() = Some(LINK_LOST_MESSAGE.to_string());
        Ok(true)
    })
    .unwrap_or_else(|(code, msg)| {
        log::warn!("Cannot record the lost Troupe Connect link ({code}): {msg}");
        false
    })
}

/// Clears a lost link after a heartbeat that still matches the current config succeeds.
fn record_heartbeat_ok(state_dir: &Path, sent_token: &str) {
    let rt = runtime_for_dir(state_dir);
    if *rt.link_health.lock() == LinkHealth::Healthy && !link_lost_marked(state_dir) {
        return;
    }
    let _ = with_connect_state_lock(state_dir, || {
        let current = ConnectConfigFile::load(state_dir).ok().flatten();
        if current.is_some_and(|c| c.host_link_token.as_deref() == Some(sent_token)) && mark_link_healthy(state_dir, &rt) {
            *rt.last_error.lock() = None;
            log::info!("Troupe Connect knows this computer again; link restored");
        }
        Ok(())
    });
}

async fn send_heartbeat_inner(
    state_dir: &Path,
    registry: Option<&ProjectRegistry>,
    telemetry: Option<&Telemetry>,
) -> Result<(), HeartbeatError> {
    let Some(cfg) = ConnectConfigFile::load(state_dir).ok().flatten() else { return Ok(()) };
    if !cfg.linked {
        return Ok(());
    }
    let Some(sent_token) = cfg.host_link_token.clone() else {
        return Err(HeartbeatError::Other("missing host link token".into()));
    };
    let sent_url = cfg.connect_url.clone();
    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map_err(|_| "cannot load host identity".to_string())?;
    let rt = runtime_for_dir(state_dir);
    let port = rt.local_port.load(Ordering::Relaxed);
    let routes = advertised_routes::current(state_dir);
    let repos = registry.map(registered_repo_slugs).unwrap_or_default();
    let display_name = cfg.display_name.clone().unwrap_or_else(default_host_display_name);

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
        let status = resp.status();
        let code = resp.json::<ConnectErrorWire>().await.ok().and_then(|b| b.code);
        if status == reqwest::StatusCode::NOT_FOUND && code.as_deref() == Some(HOST_NOT_LINKED) {
            if record_host_not_linked(state_dir, &sent_token, &sent_url) {
                return Err(HeartbeatError::HostNotLinked);
            }
            return Ok(());
        }
        return Err(match code {
            Some(code) => format!("heartbeat returned HTTP {status} {code}"),
            None => format!("heartbeat returned HTTP {status}"),
        }
        .into());
    }
    record_heartbeat_ok(state_dir, &sent_token);
    if cfg.link_uncounted {
        count_cli_link(state_dir, telemetry);
    }
    if let Ok(reply) = resp.json::<HeartbeatReplyWire>().await {
        with_connect_state_lock(state_dir, || {
            let latest = ConnectConfigFile::load(state_dir).map_err(|e| save_err("configuration", e))?;
            if let Some(mut latest) = latest {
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
                        latest.save(state_dir).map_err(|e| save_err("configuration", e))?;
                        *rt.linked_app_origins.lock() = allowed_app_origins_for_config(&latest);
                    }
                }
            }
            Ok(())
        })
        .map_err(|(_, msg)| msg)?;
        if !cfg.owner_link_reported {
            report_owner_link(state_dir, &sent_token, &sent_url, reply.owner_hash.as_deref(), telemetry);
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
    /// Absent from Connect servers that predate one-click links.
    #[serde(default)]
    pub link_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PollHeadlessWire {
    status: String,
    host_link_token: Option<String>,
    issuer_public_spki: Option<String>,
    github_user_id: Option<u64>,
    github_login: Option<String>,
    #[serde(default)]
    managed_hostname: Option<String>,
    #[serde(default)]
    managed_tunnel_token: Option<String>,
}

/// Start a headless link request. With `target_github_login`, only that
/// account may approve it (6-digit code or link); without one, Connect issues
/// a 15-minute one-click link any signed-in account can confirm.
pub async fn start_headless_link_request(
    state_dir: &Path,
    connect_url: Option<&str>,
    target_github_login: Option<&str>,
    display_name: Option<&str>,
) -> Result<(String, HeadlessHostRequestTicket), (String, String)> {
    let cfg = ConnectConfigFile::load_or_default(state_dir);
    let url = match connect_url {
        Some(u) if !u.trim().is_empty() => validate_connect_url(u)?,
        _ => validate_connect_url(&cfg.connect_url).unwrap_or_else(|_| DEFAULT_CONNECT_URL.into()),
    };
    let login = match target_github_login {
        Some(raw) => {
            let login = raw.trim().trim_start_matches('@');
            if login.is_empty() {
                return Err(("INVALID_GITHUB_LOGIN".into(), "GitHub username cannot be empty.".into()));
            }
            Some(login.to_string())
        }
        None => None,
    };
    let host = HostIdentity::load_or_create(state_dir, &default_host_display_name())
        .map_err(|e| ("HOST_IDENTITY_ERROR".into(), format!("Cannot load host identity: {e:?}")))?;
    let name = display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or(cfg.display_name)
        .unwrap_or_else(default_host_display_name);

    let mut body = serde_json::json!({
        "hostId": host.id,
        "displayName": name,
        "publicSpki": host.public_spki,
    });
    if let Some(login) = &login {
        body["targetGithubLogin"] = serde_json::Value::String(login.clone());
    }
    let client = http_client()?;
    let resp = client
        .post(format!("{url}/v1/host-requests"))
        .json(&body)
        .send()
        .await
        .map_err(|e| ("CONNECT_UNREACHABLE".to_string(), e.to_string()))?;
    if login.is_none() && resp.status() == reqwest::StatusCode::BAD_REQUEST {
        return Err((
            "CONNECT_NEEDS_TARGET".into(),
            "This Troupe Connect server predates one-click links. Run `troupe-server connect --for <github_login>` instead.".into(),
        ));
    }
    if !resp.status().is_success() {
        return Err(("REQUEST_FAILED".into(), format!("Troupe Connect returned HTTP {}", resp.status())));
    }
    let mut ticket: HeadlessHostRequestTicket = resp
        .json()
        .await
        .map_err(|e| ("CONNECT_PROTOCOL_ERROR".to_string(), e.to_string()))?;
    ticket.link_url = ticket.link_url.filter(|u| is_printable_link_url(u));
    if login.is_none() && ticket.link_url.is_none() {
        return Err((
            "CONNECT_PROTOCOL_ERROR".into(),
            "Troupe Connect did not return a link for this computer.".into(),
        ));
    }
    let pending = PendingHeadlessRequest {
        version: 1,
        connect_url: url.clone(),
        request_id: ticket.request_id.clone(),
        code: ticket.code.clone(),
        target_github_login: login.clone(),
        link_url: ticket.link_url.clone(),
        display_name: Some(name),
        expires_at_ms: ticket.expires_at_ms,
    };
    with_connect_state_lock(state_dir, || {
        pending.save(state_dir).map_err(|e| save_err("pending link request", e))
    })?;
    log::info!(
        "Troupe Connect link request started (targeted: {}, expires in {}s)",
        login.is_some(),
        ticket.expires_at_ms.saturating_sub(now_ms()) / 1000
    );
    notify_config_changed(state_dir);
    Ok((url, ticket))
}

/// Only an http(s) URL with no control characters reaches the terminal or a QR code.
fn is_printable_link_url(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|u| matches!(u.scheme(), "https" | "http"))
        && !raw.chars().any(char::is_control)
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
        .get(format!("{}/v1/host-requests/{}", connect_url.trim_end_matches('/'), request_id))
        .send()
        .await
        .map_err(|e| ("CONNECT_TRANSIENT".to_string(), e.to_string()))?;
    let http_status = resp.status();
    if http_status == reqwest::StatusCode::TOO_MANY_REQUESTS || http_status.is_server_error() {
        return Err((
            "CONNECT_TRANSIENT".into(),
            format!("Troupe Connect temporarily unavailable (HTTP {http_status})."),
        ));
    }
    if !http_status.is_success() {
        return if clear_pending_headless_if_matching(state_dir, request_id) {
            Err(("REQUEST_EXPIRED".into(), "Link request expired or was not found.".into()))
        } else {
            Err(("CONNECT_REQUEST_SUPERSEDED".into(), "Link request was superseded or cancelled.".into()))
        };
    }
    let body: PollHeadlessWire = resp
        .json()
        .await
        .map_err(|e| ("CONNECT_TRANSIENT".to_string(), e.to_string()))?;
    match body.status.as_str() {
        "pending" => Ok(None),
        "approved" => {
            let token = body.host_link_token.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
            let spki = body.issuer_public_spki.as_deref().map(str::trim).filter(|s| valid_spki(s).is_ok()).map(str::to_string);
            let login = body.github_login.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
            let (Some(token), Some(spki), Some(uid), Some(login)) = (token, spki, body.github_user_id, login) else {
                log::warn!("Troupe Connect headless approval rejected: incomplete or invalid credentials");
                return Err((
                    "CONNECT_PROTOCOL_ERROR".into(),
                    "Troupe Connect returned an incomplete or invalid approval payload.".into(),
                ));
            };
            let app_public_url = fetch_app_public_url(&client, connect_url).await;
            let host_id = HostIdentity::load_or_create(state_dir, &default_host_display_name())
                .map_err(|e| ("HOST_IDENTITY_ERROR".to_string(), format!("Cannot load host identity: {e:?}")))?
                .id;
            with_connect_state_lock(state_dir, || {
                if !PendingHeadlessRequest::load(state_dir)
                    .as_ref()
                    .is_some_and(|p| p.request_id == request_id)
                {
                    return Err((
                        "CONNECT_REQUEST_SUPERSEDED".into(),
                        "Link request was superseded or cancelled.".into(),
                    ));
                }
                let mut cfg = load_for_update(state_dir)?;
                cfg.linked = true;
                cfg.pending_unlinks.retain(|p| !(p.connect_url == connect_url && p.host_id == host_id));
                cfg.connect_url = connect_url.to_string();
                cfg.app_public_url = app_public_url;
                cfg.issuer_public_spki = spki;
                cfg.host_link_token = Some(token);
                cfg.github_user_id = Some(uid);
                cfg.github_login = Some(login);
                cfg.owner_link_reported = false;
                cfg.link_uncounted = crate::telemetry::installed().is_none();
                if cfg.e2ee_only {
                    cfg.managed_hostname = None;
                    cfg.managed_tunnel_token = None;
                } else {
                    if body.managed_hostname.is_some() {
                        cfg.managed_hostname = body.managed_hostname;
                    }
                    if body.managed_tunnel_token.is_some() {
                        cfg.managed_tunnel_token = body.managed_tunnel_token;
                    }
                }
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
                let rt = runtime_for_dir(state_dir);
                mark_link_healthy(state_dir, &rt);
                *rt.last_error.lock() = None;
                Ok(())
            })?;
            notify_config_changed(state_dir);
            crate::telemetry::record(TelemetryEvent::ConnectLinked);
            Ok(Some(current_status(state_dir)))
        }
        other => {
            if clear_pending_headless_if_matching(state_dir, request_id) {
                Err(("REQUEST_EXPIRED".into(), format!("Link request ended with status '{other}'.")))
            } else {
                Err(("CONNECT_REQUEST_SUPERSEDED".into(), "Link request was superseded or cancelled.".into()))
            }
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
        link_lost: cfg.linked
            && (matches!(*rt.link_health.lock(), LinkHealth::Lost { .. }) || link_lost_marked(state_dir)),
    }
}

#[cfg(test)]
#[path = "connect_service_tests.rs"]
mod tests;
