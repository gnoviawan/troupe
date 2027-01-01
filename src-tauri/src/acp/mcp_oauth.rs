//! MCP OAuth 2.1 authorization flow (RFC 9728 + PKCE + dynamic registration).
//!
//! When an HTTP/SSE MCP server returns 401 with WWW-Authenticate: Bearer
//! resource_metadata="...", the rmcp client surfaces AuthRequiredError.
//! This module detects that, runs the full OAuth flow, and persists tokens
//! as JSON files in the app data directory (the Windows Credential Manager
//! has a 2560-char limit that OAuth JWTs routinely exceed).

use std::collections::HashMap;
use std::sync::LazyLock;

use parking_lot::Mutex;
use rmcp::transport::auth::{
    AuthorizationManager, AuthorizationRequest, AuthorizationSession, CredentialStore,
    InMemoryCredentialStore, OAuthTokenResponse, StoredCredentials,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OAUTH_REDIRECT_PATH: &str = "/callback";
pub const OAUTH_FLOW_TIMEOUT_SECS: u64 = 300;

/// A web OAuth flow waiting for its authorization-server redirect, keyed by
/// its CSRF `state` in `AppState::pending_oauth_flows`. It holds the session
/// built at start, which carries the PKCE verifier and the registered client
/// id the code exchange needs.
pub struct PendingOAuthFlow {
    pub server_url: String,
    pub redirect_uri: String,
    pub session: AuthorizationSession,
    pub created_at: std::time::Instant,
}

impl PendingOAuthFlow {
    /// Whether the flow is older than [`OAUTH_FLOW_TIMEOUT_SECS`] at `now`.
    pub fn is_expired(&self, now: std::time::Instant) -> bool {
        now.saturating_duration_since(self.created_at).as_secs() >= OAUTH_FLOW_TIMEOUT_SECS
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<u64>,
    pub client_id: String,
    pub issuer: String,
    pub server_url: String,
}

#[derive(Debug)]
#[allow(dead_code)]
pub enum McpOAuthError {
    NotRequired,
    NoAuthorizationServers,
    DiscoveryFailed(String),
    RegistrationFailed(String),
    AuthUrlFailed(String),
    Denied(String),
    TokenExchangeFailed(String),
    /// The authorization server definitively rejected the refresh token
    /// (`invalid_grant`). No retry can succeed.
    RefreshRejected(String),
    Timeout,
    Keychain(String),
    Http(String),
    InvalidConfig(String),
    UnsafeUrl(crate::acp::safe_url::UnsafeUrl),
}

impl McpOAuthError {
    /// Stable wire error code shared by desktop Tauri and web HTTP transports.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsafeUrl(_) => crate::acp::safe_url::MCP_UNSAFE_URL,
            Self::DiscoveryFailed(_) | Self::NoAuthorizationServers => "OAUTH_DISCOVERY_FAILED",
            Self::RegistrationFailed(_) => "OAUTH_REGISTRATION_FAILED",
            Self::Denied(_) => "OAUTH_DENIED",
            Self::TokenExchangeFailed(_) | Self::RefreshRejected(_) => "OAUTH_EXCHANGE_FAILED",
            Self::Timeout => "OAUTH_TIMEOUT",
            _ => "OAUTH_START_FAILED",
        }
    }
}

impl std::fmt::Display for McpOAuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotRequired => write!(f, "OAuth not required"),
            Self::NoAuthorizationServers => write!(f, "No authorization servers"),
            Self::DiscoveryFailed(m) => write!(f, "Discovery failed: {m}"),
            Self::RegistrationFailed(m) => write!(f, "Registration failed: {m}"),
            Self::AuthUrlFailed(m) => write!(f, "Auth URL failed: {m}"),
            Self::Denied(m) => write!(f, "Authorization denied: {m}"),
            Self::TokenExchangeFailed(m) => write!(f, "Token exchange failed: {m}"),
            Self::RefreshRejected(m) => write!(f, "Refresh token rejected: {m}"),
            Self::Timeout => write!(f, "OAuth timed out"),
            Self::Keychain(m) => write!(f, "Keychain: {m}"),
            Self::Http(m) => write!(f, "HTTP: {m}"),
            Self::InvalidConfig(m) => write!(f, "Invalid config: {m}"),
            Self::UnsafeUrl(refused) => write!(f, "{refused}"),
        }
    }
}

impl std::error::Error for McpOAuthError {}

#[allow(dead_code)]
fn keychain_key(server_url: &str) -> String {
    format!("mcp:{}", server_url.trim_end_matches('/'))
}

/// Per-server count of stored-token writes and deletes, keyed like the token
/// file. The MCP probe dedupe reads it so a probe that read the old token is
/// never joined after a sign-in or sign-out.
/// Each count has a lock of its own, held while that server's token file is
/// written with it, so slow file access holds up no other server. Only a write
/// adds one: a lookup can be for any URL a client names.
static TOKEN_GENERATIONS: LazyLock<Mutex<HashMap<String, std::sync::Arc<Mutex<u64>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn generation_lock(server_url: &str) -> std::sync::Arc<Mutex<u64>> {
    TOKEN_GENERATIONS
        .lock()
        .entry(server_url.trim_end_matches('/').to_string())
        .or_default()
        .clone()
}

pub fn token_generation(server_url: &str) -> u64 {
    let lock = TOKEN_GENERATIONS
        .lock()
        .get(server_url.trim_end_matches('/'))
        .cloned();
    lock.map_or(0, |generation| *generation.lock())
}

/// Run `write` on the stored token and count it, as one step. With `since`,
/// only when the token has not changed after that generation; returns whether
/// it ran.
fn change_token(
    server_url: &str,
    since: Option<u64>,
    write: impl FnOnce() -> Result<(), McpOAuthError>,
) -> Result<bool, McpOAuthError> {
    let lock = generation_lock(server_url);
    let mut generation = lock.lock();
    if since.is_some_and(|since| since != *generation) {
        return Ok(false);
    }
    write()?;
    *generation += 1;
    Ok(true)
}

/// What `read` returns with the token's generation, as one snapshot: read
/// apart, a sign-in in between would pair its token with the generation before
/// it. A write takes the lock before it touches the file, so one that overlaps
/// `read` shows as a new generation after it, and `read` runs again.
fn with_generation<T>(server_url: &str, mut read: impl FnMut() -> T) -> (T, u64) {
    let mut generation = token_generation(server_url);
    loop {
        let value = read();
        let after = token_generation(server_url);
        if after == generation {
            return (value, generation);
        }
        generation = after;
    }
}

fn load_token_and_generation(
    server_url: &str,
) -> Result<(Option<StoredToken>, u64), McpOAuthError> {
    let (stored, generation) = with_generation(server_url, || load_stored_token(server_url));
    Ok((stored?, generation))
}

/// The stored access token when it can be used as it is.
fn usable_token(server_url: &str) -> Result<Option<String>, McpOAuthError> {
    let (stored, _) = load_token_and_generation(server_url)?;
    Ok(stored
        .filter(|token| !is_token_expired(token))
        .map(|token| token.access_token))
}

pub fn load_stored_token(server_url: &str) -> Result<Option<StoredToken>, McpOAuthError> {
    let path = token_file_path(server_url)?;
    match std::fs::read_to_string(&path) {
        Ok(json) => {
            let token: StoredToken = serde_json::from_str(&json)
                .map_err(|e| McpOAuthError::Keychain(format!("parse: {e}")))?;
            Ok(Some(token))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(McpOAuthError::Keychain(format!("read: {e}"))),
    }
}

pub fn store_token(server_url: &str, token: &StoredToken) -> Result<(), McpOAuthError> {
    change_token(server_url, None, || write_token_file(server_url, token)).map(|_| ())
}

fn write_token_file(server_url: &str, token: &StoredToken) -> Result<(), McpOAuthError> {
    let path = token_file_path(server_url)?;
    let json = serde_json::to_string(token)
        .map_err(|e| McpOAuthError::Keychain(format!("serialize: {e}")))?;
    // Owner-only (0600) on Unix so no other local account can read the bearer
    // token; elsewhere the default ACL restricts it to the creating user under
    // a typical profile dir. Replaced whole, so a reader never sees half of it.
    match crate::acp::atomic_file::replace_private_tracked(&path, json.as_bytes()) {
        // The token is stored and in use. Only a crash right now could undo it.
        Err(e) if e.landed => {
            log::warn!("[mcp-oauth] stored token not synced to disk: {}", e.source);
            Ok(())
        }
        Err(e) => Err(McpOAuthError::Keychain(format!("write: {}", e.source))),
        Ok(()) => Ok(()),
    }
}

pub fn delete_stored_token(server_url: &str) -> Result<(), McpOAuthError> {
    change_token(server_url, None, || remove_token_file(server_url)).map(|_| ())
}

fn remove_token_file(server_url: &str) -> Result<(), McpOAuthError> {
    match std::fs::remove_file(token_file_path(server_url)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(McpOAuthError::Keychain(format!("delete: {e}"))),
    }
}

/// Resolve the file path for storing an OAuth token. Tokens are stored as
/// JSON files in the app's data directory under `mcp-oauth/`, keyed by a
/// hash of the server URL. This avoids the Windows Credential Manager's
/// 2560-character limit (OAuth JWT access tokens routinely exceed it).
fn token_file_path(server_url: &str) -> Result<std::path::PathBuf, McpOAuthError> {
    // Store tokens as JSON files under the app data dir (avoids the Windows
    // Credential Manager's 2560-char limit — OAuth JWTs routinely exceed it).
    // Uses the same env-var resolution as `web/config.rs` (LOCALAPPDATA on
    // Windows, XDG_STATE_HOME/HOME on Linux, HOME on macOS).
    // Hash the normalized URL with a version-stable digest so filenames do
    // not change across Rust releases (DefaultHasher has no stability
    // guarantee) and trailing-slash variants (`https://x/mcp` vs
    // `https://x/mcp/`) map to one file.
    use sha2::{Digest, Sha256};
    let normalized = server_url.trim_end_matches('/');
    let file = format!("{:x}.json", Sha256::digest(normalized.as_bytes()));
    #[cfg(test)]
    if let Some(dir) = tests::TOKEN_DIR_OVERRIDE.with(|dir| dir.borrow().clone()) {
        return Ok(dir.join(file));
    }
    let base = token_base_dir(|name| std::env::var_os(name))
        .ok_or_else(|| McpOAuthError::Keychain("no data dir env var".to_string()))?;
    let dir = base.join("com.termul-manager.app").join("mcp-oauth");
    Ok(dir.join(file))
}

/// The folder the token files go under. An empty or relative value is skipped: it would put the
/// tokens in whatever folder the server was started from (#3296).
fn token_base_dir(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<std::path::PathBuf> {
    ["LOCALAPPDATA", "XDG_STATE_HOME", "HOME"]
        .into_iter()
        .filter_map(|name| var(name).map(std::path::PathBuf::from))
        .find(|dir| dir.is_absolute())
}

pub fn is_token_expired(token: &StoredToken) -> bool {
    match token.expires_at {
        Some(exp) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            exp <= now + 60
        }
        None => false,
    }
}

/// Longest a caller waits for a token refresh before it continues without one.
const REFRESH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// One lock per normalized server URL, so a server that rotates refresh tokens
/// sees one refresh at a time. A second POST with the rotated-out token draws
/// `invalid_grant` and used to delete the fresh token.
static REFRESH_LOCKS: LazyLock<Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn refresh_lock(server_url: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    REFRESH_LOCKS
        .lock()
        .entry(server_url.trim_end_matches('/').to_string())
        .or_default()
        .clone()
}

/// A usable access token for `server_url`, refreshing an expired one. Only a
/// definitive rejection of the refresh token deletes the stored token; a
/// connection error, a timeout or a server error keeps it for the next call
/// and the caller continues without a token.
pub async fn get_valid_token(server_url: &str) -> Result<Option<String>, McpOAuthError> {
    let (stored, generation) = load_token_and_generation(server_url)?;
    match stored {
        Some(t) if !is_token_expired(&t) => Ok(Some(t.access_token)),
        Some(t) if t.refresh_token.is_some() => {
            match tokio::time::timeout(REFRESH_TIMEOUT, refresh_expired(server_url)).await {
                Ok(result) => result,
                Err(_) => {
                    log::warn!("[mcp-oauth] token refresh timed out (url redacted)");
                    // The user may have signed in while it was waiting.
                    usable_token(server_url)
                }
            }
        }
        Some(_) => {
            let removed = change_token(server_url, Some(generation), || {
                remove_token_file(server_url)
            });
            match removed {
                Ok(false) => usable_token(server_url),
                _ => Ok(None),
            }
        }
        None => Ok(None),
    }
}

async fn refresh_expired(server_url: &str) -> Result<Option<String>, McpOAuthError> {
    let lock = refresh_lock(server_url);
    let _guard = lock.lock().await;
    // The user can sign in or out while the request is on its way. Its answer
    // is about the token it sent, so it only applies while that one is stored.
    let (stored, generation) = load_token_and_generation(server_url)?;
    // A caller ahead in the queue may have refreshed or removed the token.
    let Some(stored) = stored else {
        return Ok(None);
    };
    if !is_token_expired(&stored) {
        return Ok(Some(stored.access_token));
    }
    let applied = match refresh_token(&stored).await {
        Ok(new) => {
            if change_token(server_url, Some(generation), || {
                write_token_file(server_url, &new)
            })? {
                log::info!("[mcp-oauth] expired token refreshed (url redacted)");
                return Ok(Some(new.access_token));
            }
            false
        }
        Err(McpOAuthError::RefreshRejected(_)) => {
            log::warn!("[mcp-oauth] refresh token rejected (url redacted)");
            change_token(server_url, Some(generation), || {
                remove_token_file(server_url)
            })
            .unwrap_or(true)
        }
        Err(_) => {
            log::warn!("[mcp-oauth] token refresh failed, stored token kept (url redacted)");
            token_generation(server_url) == generation
        }
    };
    if applied {
        return Ok(None);
    }
    log::info!("[mcp-oauth] token changed during its refresh, answer dropped (url redacted)");
    usable_token(server_url)
}

/// Pick the `WWW-Authenticate` challenge from a `401` response, checking all
/// header values per RFC 9110 §11.6.1. When a `Bearer` challenge is present
/// (standalone or combined with other schemes in one header), returns only
/// that `Bearer` challenge with whitespace around `=` normalized outside
/// quoted values so `rmcp`'s parser reads its `resource_metadata` and `scope`
/// parameters accurately.
pub(crate) fn extract_www_authenticate(headers: &reqwest::header::HeaderMap) -> Option<String> {
    let mut fallback: Option<String> = None;
    for value in headers.get_all(reqwest::header::WWW_AUTHENTICATE) {
        let Ok(raw) = value.to_str() else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(bearer) = extract_bearer_challenge(trimmed) {
            return Some(normalize_auth_params(&bearer));
        }
        if fallback.is_none() {
            fallback = Some(trimmed.to_string());
        }
    }
    fallback
}

/// Probe `server_url` for a `401` `WWW-Authenticate` challenge header so
/// reactive OAuth discovery can follow custom `resource_metadata` URLs and
/// seed `scope` selection from the challenge (RFC 9728 + RFC 6750).
/// Forwards configured server headers (same as `mcp_probe::check_oauth_required`)
/// so tenant-scoped servers return the right `resource_metadata` challenge.
pub(crate) async fn probe_www_authenticate(
    server_url: &str,
    headers: &[crate::acp::mcp_probe::McpNameValuePair],
) -> Option<String> {
    let url = crate::acp::safe_url::check_safe_url(server_url, crate::acp::safe_url::Opener::Host)
        .ok()?;
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "initialize",
        "id": 0,
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "troupe-oauth", "version": "0.1" }
        }
    });
    let mut request = client
        .post(url)
        .header(
            reqwest::header::ACCEPT,
            "application/json, text/event-stream",
        )
        .json(&body);
    for pair in headers {
        if let (Ok(name), Ok(value)) = (
            reqwest::header::HeaderName::from_bytes(pair.name.as_bytes()),
            reqwest::header::HeaderValue::from_str(&pair.value),
        ) {
            request = request.header(name, value);
        }
    }
    let response = request.send().await.ok()?;
    if response.status() != reqwest::StatusCode::UNAUTHORIZED {
        return None;
    }
    extract_www_authenticate(response.headers())
}

/// Discover OAuth authorization server metadata for `server_url`, preferring
/// reactive `401 WWW-Authenticate` challenge discovery and falling back to
/// well-known / legacy endpoint discovery.
pub async fn discover_authorization_manager(
    server_url: &str,
    headers: &[crate::acp::mcp_probe::McpNameValuePair],
) -> Result<AuthorizationManager, McpOAuthError> {
    let mut manager = AuthorizationManager::new(server_url)
        .await
        .map_err(|e| McpOAuthError::DiscoveryFailed(e.to_string()))?;
    let challenge = probe_www_authenticate(server_url, headers).await;
    let resolution = manager
        .resolve_metadata_from_challenge(challenge.as_deref())
        .await
        .map_err(|e| McpOAuthError::DiscoveryFailed(e.to_string()))?;
    manager.set_metadata(resolution.metadata);
    Ok(manager)
}

/// Shared start path for desktop and web OAuth: discover metadata (challenge-
/// aware), register a PKCE public client, and build the authorization session.
pub async fn start_authorization_session(
    server_url: &str,
    redirect_uri: &str,
    headers: &[crate::acp::mcp_probe::McpNameValuePair],
) -> Result<AuthorizationSession, McpOAuthError> {
    let manager = discover_authorization_manager(server_url, headers).await?;
    let request = AuthorizationRequest::new(redirect_uri).with_client_name("Troupe");
    AuthorizationSession::new(manager, request)
        .await
        .map_err(|(_manager, e)| McpOAuthError::RegistrationFailed(e.to_string()))
}

async fn refresh_token(stored: &StoredToken) -> Result<StoredToken, McpOAuthError> {
    let discovery_url = if stored.server_url.is_empty() {
        stored.issuer.as_str()
    } else {
        stored.server_url.as_str()
    };
    let mut manager = discover_authorization_manager(discovery_url, &[]).await?;
    let config = rmcp::transport::auth::OAuthClientConfig::new(
        stored.client_id.clone(),
        "http://127.0.0.1/callback",
    );
    manager.configure_client(config).ok();
    // The manager refreshes from its credential store, which starts empty.
    let credentials: OAuthTokenResponse = serde_json::from_value(serde_json::json!({
        "access_token": stored.access_token,
        "token_type": "bearer",
        "refresh_token": stored.refresh_token,
    }))
    .map_err(|e| McpOAuthError::TokenExchangeFailed(format!("stored token: {e}")))?;
    let store = InMemoryCredentialStore::new();
    store
        .save(StoredCredentials::new(
            stored.client_id.clone(),
            Some(credentials),
            Vec::new(),
            None,
        ))
        .await
        .map_err(|e| McpOAuthError::TokenExchangeFailed(e.to_string()))?;
    manager.set_credential_store(store);
    let tr = manager.refresh_token().await.map_err(|e| match e {
        rmcp::transport::auth::AuthError::TokenRefreshRejected(m) => {
            McpOAuthError::RefreshRejected(m)
        }
        e => McpOAuthError::TokenExchangeFailed(e.to_string()),
    })?;
    use oauth2::TokenResponse;
    Ok(StoredToken {
        access_token: tr.access_token().secret().to_string(),
        refresh_token: tr
            .refresh_token()
            .map(|t| t.secret().to_string())
            .or_else(|| stored.refresh_token.clone()),
        expires_at: tr.expires_in().map(|d| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|n| n.as_secs() + d.as_secs())
                .unwrap_or(0)
        }),
        client_id: stored.client_id.clone(),
        issuer: stored.issuer.clone(),
        server_url: stored.server_url.clone(),
    })
}

/// Exchange an authorization code with the session that built the
/// authorization URL (same PKCE verifier and client id), validate the RFC 9207
/// `iss` when given, and persist the resulting token for `server_url`.
pub async fn finish_session(
    server_url: &str,
    session: AuthorizationSession,
    code: &str,
    csrf_token: &str,
    issuer: Option<&str>,
) -> Result<StoredToken, McpOAuthError> {
    use oauth2::TokenResponse;
    session
        .handle_callback_with_issuer(code, csrf_token, issuer)
        .await
        .map_err(|e| McpOAuthError::TokenExchangeFailed(e.to_string()))?;
    let manager = &session.auth_manager;
    let access_token = manager
        .get_access_token()
        .await
        .map_err(|e| McpOAuthError::TokenExchangeFailed(format!("access token: {e}")))?;
    let (client_id, token_response) = manager
        .get_credentials()
        .await
        .map_err(|e| McpOAuthError::TokenExchangeFailed(format!("credentials: {e}")))?;
    let refresh_token = token_response
        .as_ref()
        .and_then(|tr| tr.refresh_token().map(|t| t.secret().to_string()));
    let expires_at = token_response
        .as_ref()
        .and_then(|tr| tr.expires_in())
        .map(|d| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|n| n.as_secs() + d.as_secs())
                .unwrap_or(0)
        });
    let stored = StoredToken {
        access_token,
        refresh_token,
        expires_at,
        client_id,
        issuer: server_url.to_string(),
        server_url: server_url.to_string(),
    };
    store_token(server_url, &stored)?;
    Ok(stored)
}

#[allow(dead_code)]
struct KeychainCredentialStore {
    server_url: String,
}

#[allow(dead_code)]
impl KeychainCredentialStore {
    fn new(server_url: &str) -> Self {
        Self {
            server_url: server_url.to_string(),
        }
    }
}

#[async_trait::async_trait]
impl CredentialStore for KeychainCredentialStore {
    async fn load(&self) -> Result<Option<StoredCredentials>, rmcp::transport::auth::AuthError> {
        match load_stored_token(&self.server_url) {
            Ok(Some(t)) => Ok(Some(StoredCredentials::new(
                t.client_id,
                None,
                vec![],
                None,
            ))),
            Ok(None) => Ok(None),
            Err(e) => Err(rmcp::transport::auth::AuthError::InternalError(
                e.to_string(),
            )),
        }
    }
    async fn save(&self, _: StoredCredentials) -> Result<(), rmcp::transport::auth::AuthError> {
        Ok(())
    }
    async fn clear(&self) -> Result<(), rmcp::transport::auth::AuthError> {
        let _ = delete_stored_token(&self.server_url);
        Ok(())
    }
}

#[allow(dead_code)]
pub async fn fetch_resource_metadata(header: &str) -> Result<Option<Value>, McpOAuthError> {
    match extract_resource_metadata_url(header) {
        Some(url) => {
            let resp = reqwest::Client::new()
                .get(&url)
                .timeout(std::time::Duration::from_secs(10))
                .send()
                .await
                .map_err(|e| McpOAuthError::Http(e.to_string()))?;
            let json: Value = resp
                .json()
                .await
                .map_err(|e| McpOAuthError::Http(e.to_string()))?;
            Ok(Some(json))
        }
        None => Ok(None),
    }
}

#[allow(dead_code)]
pub fn extract_resource_metadata_url(header: &str) -> Option<String> {
    let marker = "resource_metadata=\"";
    if let Some(start) = header.find(marker) {
        let rest = &header[start + marker.len()..];
        if let Some(end) = rest.find('"') {
            return Some(rest[..end].to_string());
        }
    }
    let marker = "resource_metadata=";
    if let Some(start) = header.find(marker) {
        let rest = &header[start + marker.len()..];
        let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
        let url = &rest[..end];
        if !url.is_empty() && url != "Bearer" {
            return Some(url.to_string());
        }
    }
    None
}

mod callback;
pub use callback::complete_desktop_flow;

pub fn is_auth_required(header: &str) -> bool {
    extract_bearer_challenge(header).is_some()
}

/// Split an HTTP `WWW-Authenticate` header on commas outside quoted strings.
fn split_header_segments(header: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut start = 0;
    for (idx, &byte) in header.as_bytes().iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if byte == b'\\' && in_quotes {
            escaped = true;
            continue;
        }
        if byte == b'"' {
            in_quotes = !in_quotes;
            continue;
        }
        if byte == b',' && !in_quotes {
            segments.push(&header[start..idx]);
            start = idx + 1;
        }
    }
    segments.push(&header[start..]);
    segments
}

/// Return the leading auth-scheme token if `segment` starts a new challenge
/// (either a bare scheme with no `=`, or `<scheme> <rest>` where whitespace
/// precedes any `=`). Returns `None` for a `name = value` auth-param segment.
fn leading_auth_scheme(segment: &str) -> Option<&str> {
    let trimmed = segment.trim();
    if trimmed.is_empty() {
        return None;
    }
    let first_sep = trimmed.find(|c: char| c.is_whitespace() || c == '=');
    match first_sep {
        None => Some(trimmed),
        Some(pos) if trimmed.as_bytes()[pos] == b'=' => None,
        Some(pos) => {
            let after_ws = trimmed[pos..].trim_start();
            if after_ws.starts_with('=') {
                None
            } else {
                Some(&trimmed[..pos])
            }
        }
    }
}

/// Extract only the `Bearer` challenge and its own auth-params from a single
/// `WWW-Authenticate` header value, excluding parameters of other schemes.
fn extract_bearer_challenge(header: &str) -> Option<String> {
    let mut collected: Vec<&str> = Vec::new();
    let mut in_bearer = false;
    for segment in split_header_segments(header) {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(scheme) = leading_auth_scheme(trimmed) {
            if in_bearer {
                break;
            }
            if scheme.eq_ignore_ascii_case("bearer") {
                in_bearer = true;
                collected.push(trimmed);
            }
        } else if in_bearer {
            collected.push(trimmed);
        }
    }
    (!collected.is_empty()).then(|| collected.join(", "))
}

/// Remove optional whitespace around `=` outside quoted strings (RFC 9110
/// allows `BWS "=" BWS`, whereas `rmcp`'s parser looks for compact `key=`).
fn normalize_auth_params(challenge: &str) -> String {
    let mut out = String::with_capacity(challenge.len());
    let mut in_quotes = false;
    let mut escaped = false;
    let mut skip_after_eq = false;
    for ch in challenge.chars() {
        if in_quotes {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
            continue;
        }
        if skip_after_eq && ch.is_whitespace() {
            continue;
        }
        skip_after_eq = false;
        if ch == '"' {
            in_quotes = true;
            out.push(ch);
        } else if ch == '=' {
            while out.ends_with(|c: char| c.is_whitespace()) {
                out.pop();
            }
            out.push('=');
            skip_after_eq = true;
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn bearer_header(token: &str) -> String {
    token.to_string()
}

#[cfg(test)]
mod refresh_props_tests;
#[cfg(test)]
pub(crate) mod tests;
