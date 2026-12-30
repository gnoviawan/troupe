//! `connect_http_request` — one Troupe Connect control-plane HTTP request sent
//! from the desktop host instead of the Tauri webview.
//!
//! The webview's CSP `connect-src` is fixed at build time and does not list
//! the Connect origin (default or self-hosted), so a webview `fetch` fails
//! with "Failed to fetch" (#2806). The browser and hosted clients reach
//! Connect directly with `fetch` (Connect answers CORS for them), and Rune
//! sends these requests from its own Rust client, so this is a desktop-only
//! transport for a webview limitation, not a host capability: a
//! `troupe-server` route would only be an authenticated proxy no client needs.
//!
//! The owner approved this command as an explicit exception to the "no
//! `#[tauri::command]` without a server route" rule for that reason.
//!
//! The target origin is pinned on the host side, not taken from the renderer
//! alone: the default Connect origin, the origin in the host's own
//! `connect.json`, or any other `https` origin on port 443 whose host and
//! resolved addresses are public. Those addresses are resolved before
//! connecting and pinned so DNS rebinding cannot move the request to a
//! private address. `http` loopback is accepted only in debug builds.
//!
//! The request is restricted to Connect's `/v1/` API, an allow-listed set of
//! headers, no redirects, one deadline across DNS resolution, connection and
//! body read, and a capped response body (larger for the fleet and repository
//! list replies, which grow with a team's hosts and repositories).
//! Tokens, secrets and bodies are never logged.

use super::IpcResult;
use crate::web::auth::connect_grant::{
    validate_connect_url, ConnectConfigFile, DEFAULT_CONNECT_URL,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::time::Instant;

/// Request headers the renderer's Connect client sends; anything else is refused.
pub(crate) const ALLOWED_REQUEST_HEADERS: &[&str] = &[
    "authorization",
    "content-type",
    "x-troupe-dpop",
    "x-troupe-poll-secret",
];

/// Response headers handed back to the renderer (it reads none today).
const FORWARDED_RESPONSE_HEADERS: &[&str] = &["content-type"];

const ALLOWED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];

pub(crate) const DEFAULT_TIMEOUT_MS: u64 = 30_000;
/// The longest renderer deadline is the 240 s GitHub sign-in poll window.
pub(crate) const MAX_TIMEOUT_MS: u64 = 245_000;
pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
pub(crate) const MAX_RESPONSE_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Reply cap for the list endpoints in [`LIST_PATHS`]: a team account's fleet
/// (up to 50 hosts, each advertising its repository slugs) can pass 2 MiB.
pub(crate) const MAX_LIST_RESPONSE_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Connect API paths whose replies list the account's hosts or repositories.
const LIST_PATHS: &[&str] = &["/v1/fleet", "/v1/github/repos"];
const MAX_PATH_LEN: usize = 2048;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectHttpRequest {
    pub connect_url: String,
    pub path: String,
    pub method: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectHttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

/// A request that passed validation, ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValidatedConnectRequest {
    pub origin: String,
    pub url: url::Url,
    pub method: reqwest::Method,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout: Duration,
    /// When the caller stops waiting: validation time plus `timeout`. DNS
    /// resolution, connecting and reading the body all share it, and a
    /// request is not sent once it has passed.
    pub deadline: Instant,
    /// The largest reply body accepted for this path.
    pub max_response_bytes: usize,
    pub trust: OriginTrust,
    /// Addresses the request must connect to, set by
    /// [`pin_public_addresses`] for a [`OriginTrust::Public`] domain origin.
    pub pinned: Option<PinnedHost>,
}

/// Why an origin was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OriginTrust {
    /// The default Connect origin, the host's own configured origin, or (debug
    /// builds only) `http` loopback.
    Known,
    /// Any other `https` origin on port 443 with a public host; its resolved
    /// addresses must be public too.
    Public,
}

/// A domain and the checked addresses the request is pinned to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PinnedHost {
    pub domain: String,
    pub addrs: Vec<SocketAddr>,
}

/// The origins the host trusts without a public-address check.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ConnectOriginPolicy {
    /// The host's configured Connect origin (`connect.json`), canonical.
    pub linked_origin: Option<String>,
}

impl ConnectOriginPolicy {
    /// Read the Connect origin from the host state dir, never from the caller.
    pub(crate) fn from_state_dir(dir: &Path) -> Self {
        let linked_origin = ConnectConfigFile::load(dir)
            .ok()
            .flatten()
            .and_then(|cfg| validate_connect_url(&cfg.connect_url).ok());
        Self { linked_origin }
    }

    #[cfg(test)]
    pub(crate) fn with_linked(origin: &str) -> Self {
        Self {
            linked_origin: validate_connect_url(origin).ok(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConnectHttpError {
    pub code: &'static str,
    pub message: String,
}

impl ConnectHttpError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

fn is_loopback_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(domain) => domain.eq_ignore_ascii_case("localhost"),
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    }
}

/// A publicly routable IPv4 address: not unspecified/`0.0.0.0/8`, loopback,
/// RFC 1918, CGNAT `100.64/10`, link-local (incl. `169.254.169.254`),
/// IETF `192.0.0/24`, documentation, benchmarking, multicast or reserved.
pub(crate) fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 240)
}

/// A publicly routable IPv6 address: not unspecified, loopback, unique-local
/// `fc00::/7`, link-local `fe80::/10`, multicast, documentation, or an
/// IPv4-mapped/compatible address whose IPv4 part is not public.
pub(crate) fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let seg = ip.segments();
    if seg[..6].iter().all(|s| *s == 0) {
        // `::`, `::1` and the deprecated IPv4-compatible `::a.b.c.d`.
        return false;
    }
    !(ip.is_multicast()
        || (seg[0] & 0xfe00) == 0xfc00
        || (seg[0] & 0xffc0) == 0xfe80
        || (seg[0] == 0x2001 && seg[1] == 0x0db8))
}

pub(crate) fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

/// A DNS name that is not `localhost`/`*.localhost`, or a public IP literal.
fn is_public_host(host: &url::Host<&str>) -> bool {
    match host {
        url::Host::Domain(domain) => {
            let name = domain.trim_end_matches('.').to_ascii_lowercase();
            !name.is_empty()
                && name != "localhost"
                && !name.ends_with(".localhost")
                && name.parse::<IpAddr>().is_err()
        }
        url::Host::Ipv4(ip) => is_public_ipv4(*ip),
        url::Host::Ipv6(ip) => is_public_ipv6(*ip),
    }
}

/// The Connect origin, checked against the host's policy. No credentials,
/// path, query or fragment beyond a bare `/`.
pub(crate) fn validate_connect_origin(
    raw: &str,
    policy: &ConnectOriginPolicy,
) -> Result<(url::Url, OriginTrust), ConnectHttpError> {
    let invalid =
        || ConnectHttpError::new("CONNECT_HTTP_INVALID_URL", "Invalid Troupe Connect URL");
    let refused = || {
        ConnectHttpError::new(
            "CONNECT_HTTP_ORIGIN_REFUSED",
            "This Troupe Connect address is not allowed",
        )
    };
    let parsed = url::Url::parse(raw.trim()).map_err(|_| invalid())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(invalid());
    }
    if !matches!(parsed.path(), "" | "/") {
        return Err(invalid());
    }
    let host = parsed.host().ok_or_else(invalid)?;
    match parsed.scheme() {
        "https" => {}
        "http" if cfg!(debug_assertions) && is_loopback_host(&host) => {
            return Ok((parsed, OriginTrust::Known));
        }
        "http" => return Err(refused()),
        _ => return Err(invalid()),
    }
    let origin = parsed.origin().ascii_serialization();
    if origin == DEFAULT_CONNECT_URL || policy.linked_origin.as_deref() == Some(origin.as_str()) {
        return Ok((parsed, OriginTrust::Known));
    }
    if parsed.port_or_known_default() != Some(443) || !is_public_host(&host) {
        return Err(refused());
    }
    Ok((parsed, OriginTrust::Public))
}

/// Check resolved addresses: at least one, and every one public.
pub(crate) fn check_resolved_addrs(addrs: &[SocketAddr]) -> Result<(), ConnectHttpError> {
    if addrs.is_empty() {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_NETWORK",
            "Could not connect to Troupe Connect",
        ));
    }
    if addrs.iter().any(|addr| !is_public_ip(addr.ip())) {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_ORIGIN_REFUSED",
            "This Troupe Connect address is not allowed",
        ));
    }
    Ok(())
}

fn timeout_error() -> ConnectHttpError {
    ConnectHttpError::new(
        "CONNECT_HTTP_TIMEOUT",
        "Troupe Connect did not answer in time",
    )
}

/// Time left before `deadline`, or a timeout error once it has passed.
pub(crate) fn remaining_time(deadline: Instant) -> Result<Duration, ConnectHttpError> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(timeout_error());
    }
    Ok(remaining)
}

/// The reply cap for an API path: larger for the host and repository lists.
pub(crate) fn response_cap_for_path(path: &str) -> usize {
    if LIST_PATHS.contains(&path) {
        MAX_LIST_RESPONSE_BODY_BYTES
    } else {
        MAX_RESPONSE_BODY_BYTES
    }
}

/// For a [`OriginTrust::Public`] domain origin, resolve the host once, refuse
/// any non-public address and pin the rest so the connection cannot be
/// rebound to another address. IP literals were checked in validation.
pub(crate) async fn pin_public_addresses(
    request: &mut ValidatedConnectRequest,
) -> Result<(), ConnectHttpError> {
    if request.trust != OriginTrust::Public {
        return Ok(());
    }
    let Some(url::Host::Domain(domain)) = request.url.host() else {
        return Ok(());
    };
    let domain = domain.to_string();
    let port = request.url.port_or_known_default().unwrap_or(443);
    // The lookup spends the request's own time, not a fresh budget.
    let remaining = remaining_time(request.deadline)?;
    let lookup = tokio::time::timeout(
        remaining.min(CONNECT_TIMEOUT),
        tokio::net::lookup_host((domain.as_str(), port)),
    )
    .await
    .map_err(|_| timeout_error())?
    .map_err(|_| {
        ConnectHttpError::new(
            "CONNECT_HTTP_NETWORK",
            "Could not connect to Troupe Connect",
        )
    })?;
    let addrs: Vec<SocketAddr> = lookup.collect();
    check_resolved_addrs(&addrs)?;
    request.pinned = Some(PinnedHost { domain, addrs });
    Ok(())
}

/// An absolute `/v1/...` API path with no query, fragment, dot segments,
/// backslashes, control characters, `%25` (double encoding) or `%00`.
pub(crate) fn validate_connect_path(path: &str) -> Result<(), ConnectHttpError> {
    let invalid = || {
        ConnectHttpError::new(
            "CONNECT_HTTP_INVALID_PATH",
            "Invalid Troupe Connect API path",
        )
    };
    if !path.starts_with("/v1/") || path.len() > MAX_PATH_LEN {
        return Err(invalid());
    }
    if path
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '?' | '#' | '\\'))
    {
        return Err(invalid());
    }
    let lower = path.to_ascii_lowercase();
    if lower.contains("%25") || lower.contains("%00") {
        // Double encoding or an encoded NUL.
        return Err(invalid());
    }
    if path.split('/').any(|segment| {
        let decoded = segment.to_ascii_lowercase().replace("%2e", ".");
        decoded == "." || decoded == ".."
    }) {
        return Err(invalid());
    }
    Ok(())
}

/// Validate every input and build the request to send.
pub(crate) fn validate_connect_request(
    request: &ConnectHttpRequest,
    policy: &ConnectOriginPolicy,
) -> Result<ValidatedConnectRequest, ConnectHttpError> {
    let (base, trust) = validate_connect_origin(&request.connect_url, policy)?;
    build_validated_request(base, trust, request)
}

/// Build a request for socket tests against an `http://127.0.0.1` fixture,
/// which release builds refuse in [`validate_connect_origin`]. Every check
/// but the origin policy still runs.
#[cfg(test)]
pub(crate) fn validate_fixture_request(
    request: &ConnectHttpRequest,
) -> Result<ValidatedConnectRequest, ConnectHttpError> {
    let base = url::Url::parse(&request.connect_url).map_err(|_| {
        ConnectHttpError::new("CONNECT_HTTP_INVALID_URL", "Invalid Troupe Connect URL")
    })?;
    build_validated_request(base, OriginTrust::Known, request)
}

/// Every check after the origin: path, method, headers, body and timeout.
fn build_validated_request(
    base: url::Url,
    trust: OriginTrust,
    request: &ConnectHttpRequest,
) -> Result<ValidatedConnectRequest, ConnectHttpError> {
    validate_connect_path(&request.path)?;
    let url = base.join(&request.path).map_err(|_| {
        ConnectHttpError::new(
            "CONNECT_HTTP_INVALID_PATH",
            "Invalid Troupe Connect API path",
        )
    })?;
    if url.origin() != base.origin() || !url.path().starts_with("/v1/") {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_INVALID_PATH",
            "Invalid Troupe Connect API path",
        ));
    }

    let method_upper = request.method.trim().to_ascii_uppercase();
    if !ALLOWED_METHODS.contains(&method_upper.as_str()) {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_INVALID_METHOD",
            "Unsupported Troupe Connect request method",
        ));
    }
    let method = reqwest::Method::from_bytes(method_upper.as_bytes()).map_err(|_| {
        ConnectHttpError::new(
            "CONNECT_HTTP_INVALID_METHOD",
            "Unsupported Troupe Connect request method",
        )
    })?;

    let mut headers = Vec::with_capacity(request.headers.len());
    for (name, value) in &request.headers {
        let lower = name.trim().to_ascii_lowercase();
        if !ALLOWED_REQUEST_HEADERS.contains(&lower.as_str()) {
            return Err(ConnectHttpError::new(
                "CONNECT_HTTP_INVALID_HEADER",
                format!("Header '{lower}' is not allowed for Troupe Connect requests"),
            ));
        }
        if reqwest::header::HeaderValue::from_str(value).is_err() {
            return Err(ConnectHttpError::new(
                "CONNECT_HTTP_INVALID_HEADER",
                format!("Header '{lower}' has an invalid value"),
            ));
        }
        headers.push((lower, value.clone()));
    }

    if let Some(body) = &request.body {
        if body.len() > MAX_REQUEST_BODY_BYTES {
            return Err(ConnectHttpError::new(
                "CONNECT_HTTP_BODY_TOO_LARGE",
                "Troupe Connect request body is too large",
            ));
        }
    }

    let timeout_ms = request
        .timeout_ms
        .unwrap_or(DEFAULT_TIMEOUT_MS)
        .clamp(1, MAX_TIMEOUT_MS);
    let timeout = Duration::from_millis(timeout_ms);
    let max_response_bytes = response_cap_for_path(url.path());

    Ok(ValidatedConnectRequest {
        origin: base.origin().ascii_serialization(),
        url,
        method,
        headers,
        body: request.body.clone(),
        timeout,
        deadline: Instant::now() + timeout,
        max_response_bytes,
        trust,
        pinned: None,
    })
}

fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        // A redirect could carry the bearer token or poll secret to another
        // origin; Connect's API never redirects, so a 3xx is returned as is.
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("Troupe-Desktop/", env!("CARGO_PKG_VERSION")))
}

fn client_error() -> ConnectHttpError {
    ConnectHttpError::new(
        "CONNECT_HTTP_CLIENT",
        "Could not start the Troupe Connect client",
    )
}

fn connect_http_client() -> Result<&'static reqwest::Client, ConnectHttpError> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = client_builder().build().map_err(|_| client_error())?;
    Ok(CLIENT.get_or_init(|| client))
}

/// A one-request client that connects only to the pinned addresses. No proxy:
/// a proxy would resolve the name again and undo the pin.
fn pinned_client(pin: &PinnedHost) -> Result<reqwest::Client, ConnectHttpError> {
    client_builder()
        .no_proxy()
        .resolve_to_addrs(&pin.domain, &pin.addrs)
        .build()
        .map_err(|_| client_error())
}

/// Read at most `cap` bytes of the body.
async fn read_capped_body(
    mut response: reqwest::Response,
    cap: usize,
) -> Result<String, ConnectHttpError> {
    if response
        .content_length()
        .is_some_and(|len| len > cap as u64)
    {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_RESPONSE_TOO_LARGE",
            "Troupe Connect reply is too large",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_send_error)? {
        if bytes.len() + chunk.len() > cap {
            return Err(ConnectHttpError::new(
                "CONNECT_HTTP_RESPONSE_TOO_LARGE",
                "Troupe Connect reply is too large",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn map_send_error(err: reqwest::Error) -> ConnectHttpError {
    if err.is_timeout() {
        ConnectHttpError::new(
            "CONNECT_HTTP_TIMEOUT",
            "Troupe Connect did not answer in time",
        )
    } else if err.is_connect() {
        ConnectHttpError::new(
            "CONNECT_HTTP_NETWORK",
            "Could not connect to Troupe Connect",
        )
    } else {
        ConnectHttpError::new("CONNECT_HTTP_NETWORK", "Troupe Connect request failed")
    }
}

pub(crate) async fn send_connect_request(
    request: ValidatedConnectRequest,
) -> Result<ConnectHttpResponse, ConnectHttpError> {
    let pinned_client = match &request.pinned {
        Some(pin) => Some(pinned_client(pin)?),
        None => None,
    };
    let client = match &pinned_client {
        Some(client) => client,
        None => connect_http_client()?,
    };
    // Whatever DNS resolution spent is gone; never send past the deadline.
    let remaining = remaining_time(request.deadline)?;
    let mut builder = client
        .request(request.method.clone(), request.url.clone())
        .timeout(remaining);
    for (name, value) in &request.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    if let Some(body) = request.body {
        builder = builder.body(body);
    }
    let response = builder.send().await.map_err(map_send_error)?;
    let status = response.status().as_u16();
    let mut headers = BTreeMap::new();
    for name in FORWARDED_RESPONSE_HEADERS {
        if let Some(value) = response.headers().get(*name).and_then(|v| v.to_str().ok()) {
            headers.insert((*name).to_string(), value.to_string());
        }
    }
    let body = read_capped_body(response, request.max_response_bytes).await?;
    Ok(ConnectHttpResponse {
        status,
        headers,
        body,
    })
}

/// Send one Connect control-plane request for the desktop renderer.
#[tauri::command]
pub async fn connect_http_request(
    app: tauri::AppHandle,
    request: ConnectHttpRequest,
) -> Result<IpcResult<ConnectHttpResponse>, String> {
    use tauri::Manager;
    // The host's own Connect origin comes from its state dir, not the caller.
    let policy = match app.path().app_data_dir() {
        Ok(dir) => ConnectOriginPolicy::from_state_dir(&dir),
        Err(_) => ConnectOriginPolicy::default(),
    };
    let mut validated = match validate_connect_request(&request, &policy) {
        Ok(validated) => validated,
        Err(err) => {
            // Never echo a caller-supplied method that is not on the list.
            let method = request.method.trim().to_ascii_uppercase();
            let method = ALLOWED_METHODS
                .iter()
                .find(|allowed| **allowed == method)
                .copied()
                .unwrap_or("unsupported");
            log::warn!("[connect-http] refused {method} request: {}", err.code);
            return Ok(IpcResult::error(err.message, err.code));
        }
    };
    if let Err(err) = pin_public_addresses(&mut validated).await {
        log::warn!(
            "[connect-http] refused {} {}: {}",
            validated.method,
            validated.origin,
            err.code
        );
        return Ok(IpcResult::error(err.message, err.code));
    }
    let origin = validated.origin.clone();
    let method = validated.method.clone();
    // The path may carry ids but never a credential; the query is refused.
    let path = validated.url.path().to_string();
    match send_connect_request(validated).await {
        Ok(response) => {
            if response.status >= 400 {
                log::warn!(
                    "[connect-http] {method} {origin}{path} answered HTTP {}",
                    response.status
                );
            } else {
                log::debug!(
                    "[connect-http] {method} {origin}{path} answered HTTP {}",
                    response.status
                );
            }
            Ok(IpcResult::success(response))
        }
        Err(err) => {
            log::warn!(
                "[connect-http] {method} {origin}{path} failed: {}",
                err.code
            );
            Ok(IpcResult::error(err.message, err.code))
        }
    }
}
