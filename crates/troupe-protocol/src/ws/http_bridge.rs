//! `http.invoke`: one workspace HTTP request carried over `/ws`.
//!
//! A Troupe Connect host in end-to-end-encrypted-only mode refuses plaintext
//! HTTP at the relay edge, so a client on that relay sends its workspace
//! requests (files, git, worktrees, projects, search, skills) inside the
//! encrypted `/ws` channel instead. The host replays each one through its own HTTP
//! router in-process, with the socket's authenticated device attached, so the
//! route guards and the command ledger run exactly as for a direct request.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The request body cap, in bytes before base64: the whole JSON body, where each newline and quote
/// of a file takes a byte more. The same limit as for a direct request, so a file saves over the
/// relay when it saves directly. The host's budget for one channel has to fit it
/// (`CHANNEL_IN_BUDGET_BYTES`).
pub const HTTP_INVOKE_MAX_REQUEST_BYTES: usize = 2 * 1024 * 1024;
/// The response body cap, in bytes before base64.
pub const HTTP_INVOKE_MAX_RESPONSE_BYTES: usize = 3 * 1024 * 1024;

/// Route prefixes `http.invoke` serves: the workspace routes the web client
/// calls over HTTP. Everything else (host control, auth, devices, server
/// administration, agents, logs) is refused before dispatch.
/// `/skills` holds only `GET` routes (`/skills` and `/skills/{name}`), and the
/// `/mcp-servers` routes are named one by one, so a new route under either
/// stays closed or fails a host test. A route that is reached keeps its own
/// guards: of the `/mcp-servers` ones, a view-only device may use only
/// `/mcp-servers/oauth/status`.
pub const HTTP_INVOKE_ROUTE_PREFIXES: &[&str] = &[
    "/fs/",
    "/git/",
    "/worktree/",
    "/projects",
    "/project/",
    "/search/",
    "/github/",
    "/skills",
    "/mcp-servers/call",
    "/mcp-servers/probe",
    "/mcp-servers/icons",
    "/mcp-servers/oauth/start",
    "/mcp-servers/oauth/complete",
    "/mcp-servers/oauth/status",
    "/mcp-servers/oauth/disconnect",
];

/// Request headers `http.invoke` forwards; every other header is dropped.
pub const HTTP_INVOKE_REQUEST_HEADERS: &[&str] = &[
    "accept",
    "content-type",
    "if-match",
    "if-none-match",
    "range",
    "x-command-id",
];

/// Response headers `http.invoke` returns; every other header is dropped.
pub const HTTP_INVOKE_RESPONSE_HEADERS: &[&str] = &[
    "accept-ranges",
    "cache-control",
    "content-disposition",
    "content-range",
    "content-type",
    "etag",
    "last-modified",
];

/// The `http.invoke` request payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HttpInvokeRequest {
    /// `GET`, `HEAD`, `POST`, `PUT` or `DELETE`.
    pub method: String,
    /// Path and query, e.g. `/fs/read?path=%2Ftmp%2Fa.txt`.
    pub path: String,
    /// Lower-case header names; only [`HTTP_INVOKE_REQUEST_HEADERS`] are used.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// The body, standard base64. Absent or empty: no body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_b64: Option<String>,
}

/// The `http.invoke` reply payload: the route's own response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HttpInvokeReply {
    pub status: u16,
    /// Lower-case header names from [`HTTP_INVOKE_RESPONSE_HEADERS`].
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The body, standard base64 (empty for no body).
    #[serde(default)]
    pub body_b64: String,
}

/// Whether `path` (path and query) names a route `http.invoke` serves. The
/// path must be absolute, without dot segments, empty segments, backslashes,
/// encoded separators or a fragment.
#[must_use]
pub fn http_invoke_path_allowed(path: &str) -> bool {
    let route = path.split('?').next().unwrap_or_default();
    if !route.starts_with('/')
        || path.contains('#')
        || route.contains('\\')
        || route.contains("//")
        || route.to_ascii_lowercase().contains('%')
        || route.split('/').any(|segment| segment == "." || segment == "..")
    {
        return false;
    }
    HTTP_INVOKE_ROUTE_PREFIXES.iter().any(|prefix| {
        route.starts_with(prefix)
            && (prefix.ends_with('/') || route.len() == prefix.len() || route.as_bytes()[prefix.len()] == b'/')
    })
}
