//! `GET|PUT|DELETE /host/project-secrets` — one project environment secret
//! in the OS keychain.
//!
//! Non-secret variables stay in the `project-prefs` record. A secret's raw
//! value is stored here, and the record keeps `[REDACTED]`. The account name
//! is `project:<id>:env:<key>`, the same key the classic desktop uses.
//!
//! Every method uses the remote-write guard. A loopback peer (the Rune
//! desktop app, and a browser on this machine) is admitted. A view-only
//! shared-live peer and a remote peer without `--allow-remote-writes` are
//! refused, including reads: the value is a credential.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{ConnectInfo, Extension, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::secrets::{self, ProjectSecretStore, SecretError};
use crate::web::auth::principal::DevicePrincipal;
use crate::web::auth::registry::Access;
use crate::web::auth::WebAuth;
use crate::web::capabilities::{names_a_proxy, WriteFlags};
use crate::web::fs_api::{check_local_only_with_policy_and_proof, IpcBody};

const LOG_TARGET: &str = "termul::web::project_secrets";
const PATH: &str = "/host/project-secrets";

/// Store and flags for [`router`].
#[derive(Clone)]
pub struct RouteState {
    pub store: Arc<dyn ProjectSecretStore>,
    pub write_flags: WriteFlags,
    /// The host-local credential, when the server is token-gated. A loopback
    /// desktop request presents it and is admitted under a view-only policy.
    web_auth: Option<Arc<WebAuth>>,
    /// PUT and DELETE acquire this before the keychain call, so an older write
    /// finishes before a later one for any account.
    order: Arc<tokio::sync::Mutex<()>>,
}

impl RouteState {
    pub fn new(store: Arc<dyn ProjectSecretStore>, write_flags: WriteFlags) -> Self {
        Self {
            store,
            write_flags,
            web_auth: None,
            order: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn with_auth(mut self, web_auth: Option<Arc<WebAuth>>) -> Self {
        self.web_auth = web_auth;
        self
    }
}

#[derive(Debug, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSecretQuery {
    pub project_id: String,
    pub key: String,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSecretPut {
    pub project_id: String,
    pub key: String,
    pub value: String,
}

impl std::fmt::Debug for ProjectSecretPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectSecretPut")
            .field("project_id", &self.project_id)
            .field("key", &self.key)
            .field("value", &"<redacted>")
            .finish()
    }
}

pub fn router<S>(state: RouteState) -> Router<S> {
    Router::new()
        .route(PATH, get(get_secret).put(put_secret).delete(delete_secret))
        .with_state(state)
}

fn view_only(principal: &Extension<DevicePrincipal>) -> bool {
    matches!(
        principal.0,
        DevicePrincipal::Device {
            access: Access::ViewOnly,
            ..
        }
    )
}

fn forbidden() -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(IpcBody::<()>::err("view-only device", "FORBIDDEN")),
    )
        .into_response()
}

fn host_local_proof(
    peer: SocketAddr,
    headers: &HeaderMap,
    shared_live_writes_denied: bool,
    auth: Option<&WebAuth>,
) -> bool {
    peer.ip().is_loopback()
        && !shared_live_writes_denied
        && !names_a_proxy(headers)
        && auth.is_some_and(|gate| {
            headers
                .get(troupe_protocol::HOST_LOCAL_HEADER)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|presented| gate.accepts_host_local(presented))
        })
}

fn refused(peer: SocketAddr, state: &RouteState, headers: &HeaderMap) -> Option<Response> {
    let proof = host_local_proof(
        peer,
        headers,
        state.write_flags.shared_live_writes_denied,
        state.web_auth.as_deref(),
    );
    check_local_only_with_policy_and_proof::<()>(
        peer,
        state.write_flags.allow_remote_writes,
        state.write_flags.shared_live_writes_denied,
        crate::web::host_policy::current(),
        proof,
        PATH,
    )
    .map(|body| (StatusCode::FORBIDDEN, Json(body)).into_response())
}

fn invalid_name() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(IpcBody::<()>::err(
            "project id or env key is not a safe name",
            "INVALID_KEY",
        )),
    )
        .into_response()
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(IpcBody::<()>::err(
            "OS keychain unavailable",
            "KEYRING_ERROR",
        )),
    )
        .into_response()
}

fn not_found(key: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(IpcBody::<()>::err(
            format!("Secret not found for key: {key}"),
            "KEY_NOT_FOUND",
        )),
    )
        .into_response()
}

const MAX_SECRET_BYTES: usize = 16 * 1024;
/// A decoded secret of 16 KiB can expand to six bytes per character (`\u00XX`).
const MAX_BODY_BYTES: usize = MAX_SECRET_BYTES * 6 + 1024;

/// Read the three string fields. This does not call `serde_json::from_slice`.
/// A name the keychain account builder rejects is refused, and the decoded
/// value is capped.
fn parsed_put(body: &[u8]) -> Option<ProjectSecretPut> {
    if body.len() > MAX_BODY_BYTES {
        return None;
    }
    let text = std::str::from_utf8(body).ok()?;
    let mut parser = JsonObject::new(text);
    let fields = parser.strings()?;
    let project_id = fields.get("projectId")?.clone();
    let key = fields.get("key")?.clone();
    let stored = fields.get("value")?.clone();
    if stored.len() > MAX_SECRET_BYTES || secrets::account(&project_id, &key).is_none() {
        return None;
    }
    Some(ProjectSecretPut {
        project_id,
        key,
        value: stored,
    })
}

/// A JSON object whose values are strings. Other shapes are rejected.
struct JsonObject<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> JsonObject<'a> {
    fn new(text: &'a str) -> Self {
        Self { text, at: 0 }
    }

    fn strings(&mut self) -> Option<std::collections::BTreeMap<String, String>> {
        self.skip();
        self.eat(b'{')?;
        let mut fields = std::collections::BTreeMap::new();
        loop {
            self.skip();
            if self.eat(b'}').is_some() {
                break;
            }
            let name = self.string()?;
            self.skip();
            self.eat(b':')?;
            self.skip();
            let value = self.string()?;
            fields.insert(name, value);
            self.skip();
            if self.eat(b',').is_some() {
                self.skip();
                if self.text.as_bytes().get(self.at) == Some(&b'}') {
                    return None;
                }
                continue;
            }
            self.eat(b'}')?;
            break;
        }
        self.skip();
        if self.at != self.text.len() {
            return None;
        }
        Some(fields)
    }

    fn skip(&mut self) {
        while let Some(byte) = self.text.as_bytes().get(self.at).copied() {
            if !matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
                break;
            }
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> Option<()> {
        if self.text.as_bytes().get(self.at).copied() == Some(byte) {
            self.at += 1;
            Some(())
        } else {
            None
        }
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = String::new();
        while self.at < self.text.len() {
            let ch = self.text[self.at..].chars().next()?;
            self.at += ch.len_utf8();
            match ch {
                '"' => return Some(out),
                '\\' => out.push(self.escape()?),
                ch if (ch as u32) < 0x20 => return None,
                ch => out.push(ch),
            }
        }
        None
    }

    fn escape(&mut self) -> Option<char> {
        let ch = self.text[self.at..].chars().next()?;
        self.at += ch.len_utf8();
        match ch {
            '"' | '\\' | '/' => Some(ch),
            'b' => Some('\u{0008}'),
            'f' => Some('\u{000c}'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'u' => self.unicode(),
            _ => None,
        }
    }

    fn unicode(&mut self) -> Option<char> {
        let code = self.hex4()?;
        if (0xD800..=0xDBFF).contains(&code) {
            if self.eat(b'\\').is_none() || self.eat(b'u').is_none() {
                return None;
            }
            let low = self.hex4()?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return None;
            }
            let combined = 0x10000 + (((code - 0xD800) << 10) | (low - 0xDC00));
            return char::from_u32(combined);
        }
        if (0xDC00..=0xDFFF).contains(&code) {
            return None;
        }
        char::from_u32(code)
    }

    fn hex4(&mut self) -> Option<u32> {
        let hex = self.text.get(self.at..self.at + 4)?;
        if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let code = u32::from_str_radix(hex, 16).ok()?;
        self.at += 4;
        Some(code)
    }
}

fn bad_json() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(IpcBody::<()>::err(
            "Invalid project secret request",
            "INVALID_KEY",
        )),
    )
        .into_response()
}

/// `GET /host/project-secrets?projectId=&key=`
pub async fn get_secret(
    State(state): State<RouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    principal: Option<Extension<DevicePrincipal>>,
    Query(query): Query<ProjectSecretQuery>,
) -> Response {
    if let Some(response) = refused(peer, &state, &headers) {
        return response;
    }
    if principal.as_ref().is_some_and(view_only) {
        return forbidden();
    }
    let Some(account) = secrets::account(&query.project_id, &query.key) else {
        return invalid_name();
    };
    let store = state.store.clone();
    let key = query.key.clone();
    let project_id = query.project_id.clone();
    let result = match tokio::task::spawn_blocking(move || store.get(&account)).await {
        Ok(result) => result,
        Err(_) => return unavailable(),
    };
    match result {
        Ok(Some(value)) => {
            tracing::debug!(target: LOG_TARGET, project_id, env_key = key, "read a project env secret");
            (StatusCode::OK, Json(IpcBody::ok(value))).into_response()
        }
        Ok(None) => not_found(&key),
        Err(SecretError::NotFound) => not_found(&key),
        Err(SecretError::Unavailable) => {
            tracing::warn!(target: LOG_TARGET, project_id, env_key = key, "project env secret read failed");
            unavailable()
        }
    }
}

/// `PUT /host/project-secrets` — store a value, then read it back.
pub async fn put_secret(
    State(state): State<RouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Some(response) = refused(peer, &state, &headers) {
        return response;
    }
    let Some(request) = parsed_put(&body) else {
        return bad_json();
    };
    let Some(account) = secrets::account(&request.project_id, &request.key) else {
        return invalid_name();
    };
    let store = state.store.clone();
    let value = request.value.clone();
    let project_id = request.project_id.clone();
    let key = request.key.clone();
    let guard = state.order.clone().lock_owned().await;
    let result = match tokio::task::spawn_blocking(move || {
        let _guard = guard;
        store.set(&account, &value)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => return unavailable(),
    };
    match result {
        Ok(()) => {
            tracing::info!(target: LOG_TARGET, project_id, env_key = key, "stored a project env secret");
            (StatusCode::OK, Json(IpcBody::ok(()))).into_response()
        }
        Err(_) => {
            tracing::warn!(target: LOG_TARGET, project_id, env_key = key, "project env secret write failed");
            unavailable()
        }
    }
}

/// `DELETE /host/project-secrets?projectId=&key=` — remove one secret. A missing
/// entry succeeds. The names are in the query because the Rune HTTP transports
/// do not send a DELETE body.
pub async fn delete_secret(
    State(state): State<RouteState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<ProjectSecretQuery>,
) -> Response {
    if let Some(response) = refused(peer, &state, &headers) {
        return response;
    }
    let Some(account) = secrets::account(&query.project_id, &query.key) else {
        return invalid_name();
    };
    let store = state.store.clone();
    let project_id = query.project_id.clone();
    let key = query.key.clone();
    let guard = state.order.clone().lock_owned().await;
    let result = match tokio::task::spawn_blocking(move || {
        let _guard = guard;
        store.delete(&account)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => return unavailable(),
    };
    match result {
        Ok(()) => {
            tracing::info!(target: LOG_TARGET, project_id, env_key = key, "deleted a project env secret");
            (StatusCode::OK, Json(IpcBody::ok(()))).into_response()
        }
        Err(_) => {
            tracing::warn!(target: LOG_TARGET, project_id, env_key = key, "project env secret delete failed");
            unavailable()
        }
    }
}

#[cfg(test)]
#[path = "project_secrets_api_tests.rs"]
mod tests;
