//! `http.invoke`: replay one workspace HTTP request carried over `/ws`
//! through this host's own router, in-process.
//!
//! An end-to-end-encrypted-only Troupe Connect relay refuses plaintext HTTP,
//! so a client on it sends workspace requests inside the encrypted socket.
//! The request runs through the same router (`tower::ServiceExt::oneshot`),
//! so every layer and route guard runs unchanged: the host and origin checks,
//! the auth gate, route deadlines, the command ledger (`X-Command-Id` is
//! forwarded) and the handlers' own write admission. The socket's
//! authenticated principal rides along as an [`HttpBridgeOrigin`] extension,
//! which only in-process code can attach, and the auth gate admits it exactly
//! as it admits that device's HTTP session (`gate::bridged_request`). The peer
//! is the socket's effective peer, so a relayed client stays remote.

use std::net::SocketAddr;
use std::time::Duration;

use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{header::HOST, HeaderName, HeaderValue, Method, Request, Uri},
    Router,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use futures_util::StreamExt;
use tower::ServiceExt;
use troupe_protocol::ws::{
    http_invoke_path_allowed, HttpInvokeReply, HttpInvokeRequest, HTTP_INVOKE_MAX_REQUEST_BYTES,
    HTTP_INVOKE_MAX_RESPONSE_BYTES, HTTP_INVOKE_REQUEST_HEADERS, HTTP_INVOKE_RESPONSE_HEADERS,
};

use crate::web::auth::principal::DevicePrincipal;

/// Bound on one bridged request, response body included: the longest route
/// deadline (180 s for git and worktree writes) plus margin.
pub(crate) const HTTP_INVOKE_TIMEOUT: Duration = Duration::from_secs(190);

pub(crate) const INVALID_CODE: &str = "HTTP_INVOKE_INVALID";
pub(crate) const ROUTE_REFUSED_CODE: &str = "HTTP_INVOKE_ROUTE_REFUSED";
pub(crate) const TOO_LARGE_CODE: &str = "HTTP_INVOKE_TOO_LARGE";
pub(crate) const TIMED_OUT_CODE: &str = "HTTP_INVOKE_TIMED_OUT";
pub(crate) const FAILED_CODE: &str = "HTTP_INVOKE_FAILED";
pub(crate) const UNAVAILABLE_CODE: &str = "HTTP_INVOKE_UNAVAILABLE";

/// Who sent a bridged request: the `/ws` socket's authenticated principal
/// (`None` when the socket carries none) and whether its upgrade came through
/// a proxy. Attached as a request extension.
#[derive(Clone, Debug)]
pub(crate) struct HttpBridgeOrigin {
    pub(crate) principal: Option<DevicePrincipal>,
    pub(crate) proxied: bool,
    /// Whether the socket's device may not approve.
    pub(crate) approving_off: bool,
}

/// Why a bridged request did not reach, or did not come back from, a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BridgeRefusal {
    pub(crate) code: &'static str,
    pub(crate) message: String,
}

impl BridgeRefusal {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

/// The route part of `path`, without the query (file paths stay out of logs).
#[must_use]
pub(crate) fn route_of(path: &str) -> &str {
    path.split('?').next().unwrap_or_default()
}

/// Run `request` through `router` as `origin`, connected from `peer` (the
/// socket's effective peer), and return the route's response.
pub(crate) async fn invoke(
    router: Router,
    origin: HttpBridgeOrigin,
    peer: SocketAddr,
    request: HttpInvokeRequest,
) -> Result<HttpInvokeReply, BridgeRefusal> {
    let http_request = build_request(origin, peer, request)?;
    match tokio::time::timeout(HTTP_INVOKE_TIMEOUT, dispatch(router, http_request)).await {
        Ok(result) => result,
        Err(_) => Err(BridgeRefusal::new(
            TIMED_OUT_CODE,
            format!("the request did not finish within {}s", HTTP_INVOKE_TIMEOUT.as_secs()),
        )),
    }
}

async fn dispatch(router: Router, request: Request<Body>) -> Result<HttpInvokeReply, BridgeRefusal> {
    let response = match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    };
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter(|(name, _)| HTTP_INVOKE_RESPONSE_HEADERS.contains(&name.as_str()))
        .filter_map(|(name, value)| {
            value.to_str().ok().map(|value| (name.as_str().to_string(), value.to_string()))
        })
        .collect();
    let body = collect_body(response.into_body()).await?;
    Ok(HttpInvokeReply { status, headers, body_b64: B64.encode(body) })
}

fn build_request(
    origin: HttpBridgeOrigin,
    peer: SocketAddr,
    request: HttpInvokeRequest,
) -> Result<Request<Body>, BridgeRefusal> {
    let method = match request.method.to_ascii_uppercase().as_str() {
        "GET" => Method::GET,
        "HEAD" => Method::HEAD,
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "DELETE" => Method::DELETE,
        _ => return Err(BridgeRefusal::new(INVALID_CODE, "unsupported method")),
    };
    if !http_invoke_path_allowed(&request.path) {
        return Err(BridgeRefusal::new(
            ROUTE_REFUSED_CODE,
            "only workspace routes (files, git, worktrees, projects, search, GitHub, skills), connector checks and sign-ins, and card tool calls can be sent over the socket",
        ));
    }
    let uri: Uri = request
        .path
        .parse()
        .map_err(|_| BridgeRefusal::new(INVALID_CODE, "invalid path"))?;
    let encoded = request.body_b64.as_deref().unwrap_or_default();
    // Refuse before decoding: base64 is 4 bytes per 3.
    if encoded.len() > HTTP_INVOKE_MAX_REQUEST_BYTES.div_ceil(3) * 4 {
        return Err(too_large("request", HTTP_INVOKE_MAX_REQUEST_BYTES));
    }
    let body = B64
        .decode(encoded.as_bytes())
        .map_err(|_| BridgeRefusal::new(INVALID_CODE, "the body is not valid base64"))?;
    if body.len() > HTTP_INVOKE_MAX_REQUEST_BYTES {
        return Err(too_large("request", HTTP_INVOKE_MAX_REQUEST_BYTES));
    }
    let mut builder = Request::builder().method(method).uri(uri);
    // An IP literal passes the host allow-list; no `Origin` header, like any
    // non-browser client.
    builder = builder.header(HOST, HeaderValue::from_static("127.0.0.1"));
    for (name, value) in &request.headers {
        let lower = name.to_ascii_lowercase();
        if !HTTP_INVOKE_REQUEST_HEADERS.contains(&lower.as_str()) {
            continue;
        }
        let (Ok(name), Ok(value)) = (HeaderName::try_from(lower), HeaderValue::try_from(value.as_str())) else {
            return Err(BridgeRefusal::new(INVALID_CODE, "invalid header"));
        };
        builder = builder.header(name, value);
    }
    // A proxied socket keeps its proxy marker, so the route sees the same
    // forwarded posture as an HTTP request that came the same way.
    if origin.proxied {
        builder = builder.header("x-forwarded-for", peer.ip().to_string());
    }
    let mut http_request = builder
        .body(Body::from(body))
        .map_err(|_| BridgeRefusal::new(INVALID_CODE, "invalid request"))?;
    http_request.extensions_mut().insert(ConnectInfo(peer));
    http_request.extensions_mut().insert(origin);
    Ok(http_request)
}

async fn collect_body(body: Body) -> Result<Vec<u8>, BridgeRefusal> {
    let mut stream = body.into_data_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| BridgeRefusal::new(FAILED_CODE, "the response body failed to stream"))?;
        if out.len() + chunk.len() > HTTP_INVOKE_MAX_RESPONSE_BYTES {
            return Err(too_large("response", HTTP_INVOKE_MAX_RESPONSE_BYTES));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn too_large(what: &str, cap: usize) -> BridgeRefusal {
    BridgeRefusal::new(
        TOO_LARGE_CODE,
        format!("the {what} body is larger than the {} MiB socket limit", cap / (1024 * 1024)),
    )
}

#[cfg(test)]
#[path = "http_bridge_tests.rs"]
mod tests;
