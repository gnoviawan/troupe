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
//! The request is restricted to Connect's `/v1/` API on an `https` origin
//! (or `http` loopback for local development), an allow-listed set of
//! headers, no redirects, a bounded timeout and a capped response body.
//! Tokens, secrets and bodies are never logged.

use super::IpcResult;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

/// Request headers the renderer's Connect client sends; anything else is refused.
pub(crate) const ALLOWED_REQUEST_HEADERS: &[&str] = &[
    "authorization",
    "content-type",
    "x-troupe-dpop",
    "x-troupe-poll-secret",
];

/// Response headers handed back to the renderer.
const FORWARDED_RESPONSE_HEADERS: &[&str] = &["content-type", "retry-after"];

const ALLOWED_METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE"];

pub(crate) const DEFAULT_TIMEOUT_MS: u64 = 30_000;
/// The longest renderer deadline is the 240 s GitHub sign-in poll window.
pub(crate) const MAX_TIMEOUT_MS: u64 = 245_000;
pub(crate) const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
pub(crate) const MAX_RESPONSE_BODY_BYTES: usize = 2 * 1024 * 1024;
const MAX_PATH_LEN: usize = 2048;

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

/// The Connect origin: `https://host[:port]`, or `http://` on loopback only.
/// No credentials, path, query or fragment beyond a bare `/`.
pub(crate) fn validate_connect_origin(raw: &str) -> Result<url::Url, ConnectHttpError> {
    let invalid =
        || ConnectHttpError::new("CONNECT_HTTP_INVALID_URL", "Invalid Troupe Connect URL");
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
        "http" if is_loopback_host(&host) => {}
        _ => return Err(invalid()),
    }
    Ok(parsed)
}

/// An absolute `/v1/...` API path with no query, fragment, dot segments,
/// backslashes or control characters.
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
) -> Result<ValidatedConnectRequest, ConnectHttpError> {
    let base = validate_connect_origin(&request.connect_url)?;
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

    Ok(ValidatedConnectRequest {
        origin: base.origin().ascii_serialization(),
        url,
        method,
        headers,
        body: request.body.clone(),
        timeout: Duration::from_millis(timeout_ms),
    })
}

fn connect_http_client() -> Result<&'static reqwest::Client, ConnectHttpError> {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        // A redirect could carry the bearer token or poll secret to another
        // origin; Connect's API never redirects, so a 3xx is returned as is.
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("Troupe-Desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| {
            ConnectHttpError::new(
                "CONNECT_HTTP_CLIENT",
                "Could not start the Troupe Connect client",
            )
        })?;
    Ok(CLIENT.get_or_init(|| client))
}

/// Read at most `MAX_RESPONSE_BODY_BYTES` of the body.
async fn read_capped_body(mut response: reqwest::Response) -> Result<String, ConnectHttpError> {
    if response
        .content_length()
        .is_some_and(|len| len > MAX_RESPONSE_BODY_BYTES as u64)
    {
        return Err(ConnectHttpError::new(
            "CONNECT_HTTP_RESPONSE_TOO_LARGE",
            "Troupe Connect reply is too large",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_send_error)? {
        if bytes.len() + chunk.len() > MAX_RESPONSE_BODY_BYTES {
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
    let client = connect_http_client()?;
    let mut builder = client
        .request(request.method.clone(), request.url.clone())
        .timeout(request.timeout);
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
    let body = read_capped_body(response).await?;
    Ok(ConnectHttpResponse {
        status,
        headers,
        body,
    })
}

/// Send one Connect control-plane request for the desktop renderer.
#[tauri::command]
pub async fn connect_http_request(
    request: ConnectHttpRequest,
) -> Result<IpcResult<ConnectHttpResponse>, String> {
    let validated = match validate_connect_request(&request) {
        Ok(validated) => validated,
        Err(err) => {
            log::warn!(
                "[connect-http] refused {} request: {}",
                request.method.trim().to_ascii_uppercase(),
                err.code
            );
            return Ok(IpcResult::error(err.message, err.code));
        }
    };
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
