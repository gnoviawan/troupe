//! Troupe Connect control-plane async HTTP transport, session persistence,
//! desktop browser-poll OAuth (`POST /v1/auth/poll` + `X-Troupe-Poll-Secret`),
//! DPoP `POST /v1/grants` device enrollment, and ephemeral repo clone token minting (`#2386`).
//!
//! Boundary logs record only endpoint actions and HTTP statuses — never session
//! tokens, poll secrets, start tickets, grants, or GitHub tokens.

use client::http::Method;
use model::connect::{
    ConnectFragment, ConnectSession, OAUTH_ISSUER_MISMATCH_MESSAGE, normalize_connect_url,
    take_connect_session_fragment, trusted_oauth_issuer,
};
use rune::Waker;
use serde_json::{Value, json};

use crate::State;

#[cfg(target_arch = "wasm32")]
const SESSION_STORAGE_KEY: &str = "troupe.connect.session.v1";
/// The issuer a web OAuth sign-in started against, kept across the redirect
/// (`OAUTH_ORIGIN_STORAGE_KEY` in `src/renderer/lib/troupe-connect/client.ts`).
#[cfg(target_arch = "wasm32")]
const OAUTH_ORIGIN_STORAGE_KEY: &str = "troupe.connect.oauthOrigin.v1";
pub(crate) const OAUTH_ISSUER_MISMATCH: &str = "OAUTH_ISSUER_MISMATCH";

pub(crate) const OAUTH_POLL_INTERVAL_S: f64 = 1.5;
pub(crate) const OAUTH_POLL_MAX_S: f64 = 240.0;
pub(crate) const OAUTH_TIMEOUT: &str = "OAUTH_TIMEOUT";
pub(crate) const OAUTH_TIMEOUT_MESSAGE: &str = "GitHub sign-in timed out in browser.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectControlAsk {
    Meta {
        connect_url: String,
    },
    Fleet {
        connect_url: String,
        /// Send order; a reply older than `TroupeConnectUi::fleet_floor` is stale.
        seq: u64,
        /// `TroupeConnectModel::sign_in_generation` at send: a reply for an older session
        /// (its token's 401 included) is dropped instead of touching the current one.
        generation: u64,
    },
    GithubRepos {
        connect_url: String,
        /// As `Fleet::generation`.
        generation: u64,
    },
    TokenLogin {
        connect_url: String,
        /// `TroupeConnectModel::sign_in_generation` at send; an older reply is dropped.
        generation: u64,
    },
    Logout,
    #[allow(dead_code)]
    StartOAuthPoll {
        connect_url: String,
        /// `TroupeConnectModel::sign_in_generation` at send; an older reply is dropped.
        generation: u64,
    },
    CheckOAuthPoll {
        poll_id: String,
    },
    ApproveHostRequest {
        request_id: String,
    },
    RemoveFleetHost {
        host_id: String,
    },
    MintHostGrant {
        seq: u64,
        host_id: String,
    },
    MintRepoToken {
        seq: u64,
        repo_full_name: String,
        base_branch: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConnectApiError {
    pub status: u16,
    pub code: Option<String>,
    pub message: String,
    pub details: Option<Value>,
}

pub type ConnectControlReply = (ConnectControlAsk, Result<Value, ConnectApiError>);

#[cfg(target_arch = "wasm32")]
pub(crate) type ConnectInbox = std::rc::Rc<std::cell::RefCell<Vec<ConnectControlReply>>>;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type ConnectInbox = std::sync::Arc<std::sync::Mutex<Vec<ConnectControlReply>>>;

#[derive(Clone)]
pub struct OAuthPollState {
    pub connect_url: String,
    pub poll_id: String,
    pub poll_secret: String,
    pub started_at: f64,
    pub expires_at: f64,
    pub next_poll_at: f64,
    pub in_flight: bool,
    /// `TroupeConnectModel::sign_in_generation` the poll started under.
    pub generation: u64,
}

impl OAuthPollState {
    /// When the sign-in gives up: the server's expiry or the client's own budget, whichever
    /// comes first.
    pub(crate) fn deadline(&self) -> f64 {
        self.expires_at.min(self.started_at + OAUTH_POLL_MAX_S)
    }

    pub(crate) fn expired(&self, now: f64) -> bool {
        now >= self.deadline()
    }
}

impl std::fmt::Debug for OAuthPollState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthPollState")
            .field("connect_url", &self.connect_url)
            .field("poll_id", &self.poll_id)
            .field("poll_secret", &"[REDACTED]")
            .field("in_flight", &self.in_flight)
            .finish()
    }
}

#[cfg(test)]
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectControlSent {
    pub ask: ConnectControlAsk,
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
}

pub(crate) fn parse_connect_response(
    status: u16,
    bytes: &[u8],
) -> Result<Value, ConnectApiError> {
    let parsed = if bytes.is_empty() {
        Some(Value::Null)
    } else {
        serde_json::from_slice::<Value>(bytes).ok()
    };
    if (200..300).contains(&status) {
        let Some(val) = parsed else {
            return Err(ConnectApiError {
                status,
                code: None,
                message: "invalid JSON response from Troupe Connect".into(),
                details: None,
            });
        };
        if val.get("success") == Some(&Value::Bool(false)) {
            return Err(extract_api_error(status, &val));
        }
        if val.get("success") == Some(&Value::Bool(true))
            && let Some(data) = val.get("data")
        {
            return Ok(data.clone());
        }
        return Ok(val);
    }
    match parsed {
        Some(val) => Err(extract_api_error(status, &val)),
        None => Err(ConnectApiError {
            status,
            code: None,
            message: format!("Troupe Connect request failed (HTTP {status})"),
            details: None,
        }),
    }
}

fn extract_api_error(status: u16, val: &Value) -> ConnectApiError {
    let nested = val.get("error").filter(|e| e.is_object());
    let src = nested.unwrap_or(val);
    let code = src
        .get("code")
        .or_else(|| val.get("code"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let message = src
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| val.get("error").and_then(Value::as_str))
        .or_else(|| val.get("message").and_then(Value::as_str))
        .map_or_else(|| format!("Troupe Connect request failed (HTTP {status})"), str::to_owned);
    let details = src
        .get("details")
        .cloned()
        .or_else(|| val.get("details").cloned())
        .or_else(|| Some(val.clone()));
    ConnectApiError {
        status,
        code,
        message,
        details,
    }
}

mod session_store {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load() -> Option<ConnectSession> {
        let dir = crate::remote_hosts::config_dir()?;
        let path = dir.join("remote").join("connect-session.json");
        let meta = std::fs::symlink_metadata(&path).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            log::warn!("[troupe-connect] refusing symlinked or non-regular connect-session.json");
            return None;
        }
        let bytes = std::fs::read(&path).ok()?;
        serde_json::from_slice::<ConnectSession>(&bytes).ok().filter(|s| !s.session_token.is_empty())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(session: &ConnectSession) {
        let Some(dir) = crate::remote_hosts::config_dir() else {
            return;
        };
        let parent = dir.join("remote");
        if std::fs::create_dir_all(&parent).is_err() {
            log::warn!("[troupe-connect] could not create remote config directory");
            return;
        }
        if std::fs::symlink_metadata(&parent)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true)
        {
            log::warn!("[troupe-connect] refusing symlinked remote config directory");
            return;
        }
        let dest = parent.join("connect-session.json");
        if let Ok(meta) = std::fs::symlink_metadata(&dest)
            && meta.file_type().is_symlink()
        {
            log::warn!("[troupe-connect] refusing to overwrite symlinked connect-session.json");
            return;
        }
        let Ok(bytes) = serde_json::to_vec(session) else {
            return;
        };
        let tmp = parent.join(format!(".connect-session.{}.tmp", crate::ids::uuid()));
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let wrote = opts.open(&tmp).and_then(|mut file| {
            use std::io::Write;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
            }
            file.write_all(&bytes)?;
            file.sync_all()
        });
        if wrote.is_err() || std::fs::rename(&tmp, &dest).is_err() {
            let _ = std::fs::remove_file(&tmp);
            log::warn!("[troupe-connect] could not persist connect-session.json");
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn clear() {
        let Some(dir) = crate::remote_hosts::config_dir() else {
            return;
        };
        let _ = std::fs::remove_file(dir.join("remote").join("connect-session.json"));
    }

    #[cfg(target_arch = "wasm32")]
    fn browser_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn load() -> Option<ConnectSession> {
        let text = browser_storage()?.get_item(SESSION_STORAGE_KEY).ok().flatten()?;
        serde_json::from_str::<ConnectSession>(&text)
            .ok()
            .filter(|s| !s.session_token.is_empty())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn save(session: &ConnectSession) {
        let Ok(text) = serde_json::to_string(session) else {
            return;
        };
        if let Some(storage) = browser_storage()
            && storage.set_item(SESSION_STORAGE_KEY, &text).is_err()
        {
            log::warn!("[troupe-connect] could not write Connect session to browser storage");
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn clear() {
        if let Some(storage) = browser_storage() {
            let _ = storage.remove_item(SESSION_STORAGE_KEY);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn tab_storage() -> Option<web_sys::Storage> {
        web_sys::window()?.session_storage().ok().flatten()
    }

    /// Remembers the issuer before the OAuth redirect; false when the browser would not keep it.
    #[cfg(target_arch = "wasm32")]
    pub fn remember_oauth_issuer(issuer: &str) -> bool {
        let Some(storage) = tab_storage() else {
            return false;
        };
        storage.set_item(OAUTH_ORIGIN_STORAGE_KEY, issuer).is_ok()
            && storage.get_item(OAUTH_ORIGIN_STORAGE_KEY).ok().flatten().as_deref() == Some(issuer)
    }

    /// Reads and forgets the issuer remembered before the OAuth redirect.
    #[cfg(target_arch = "wasm32")]
    pub fn take_oauth_issuer() -> Option<String> {
        let storage = tab_storage()?;
        let value = storage.get_item(OAUTH_ORIGIN_STORAGE_KEY).ok().flatten();
        let _ = storage.remove_item(OAUTH_ORIGIN_STORAGE_KEY);
        value
    }

    /// Native sign-in polls instead of redirecting, so there is no issuer to carry over.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn take_oauth_issuer() -> Option<String> {
        None
    }
}

pub(crate) fn load_persisted_session() -> Option<ConnectSession> {
    session_store::load()
}

pub(crate) fn save_persisted_session(session: &ConnectSession) {
    session_store::save(session);
}

pub(crate) fn clear_persisted_session() {
    session_store::clear();
}

pub(crate) fn drain_inbox(inbox: &ConnectInbox) -> Vec<ConnectControlReply> {
    #[cfg(target_arch = "wasm32")]
    {
        std::mem::take(&mut *inbox.borrow_mut())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        inbox
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }
}

pub(crate) fn push_inbox(inbox: &ConnectInbox, wake: Option<&Waker>, reply: ConnectControlReply) {
    #[cfg(target_arch = "wasm32")]
    {
        inbox.borrow_mut().push(reply);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Ok(mut guard) = inbox.lock() {
            guard.push(reply);
        }
    }
    if let Some(wake) = wake {
        wake();
    }
}

#[cfg(not(test))]
fn dispatch_http(
    inbox: ConnectInbox,
    wake: Option<Waker>,
    ask: ConnectControlAsk,
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Value>,
) {
    let body_text = body.map(|v| v.to_string());
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::thread::spawn(move || {
            let outcome = match client::native::http_send_raw(
                &url,
                method,
                &headers,
                body_text.as_deref(),
            ) {
                Ok((status, bytes)) => parse_connect_response(status, &bytes),
                Err(message) => Err(ConnectApiError {
                    status: 0,
                    code: None,
                    message,
                    details: None,
                }),
            };
            push_inbox(&inbox, wake.as_ref(), (ask, outcome));
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        wasm_bindgen_futures::spawn_local(async move {
            let outcome = match client::web::http_send_raw(
                &url,
                method,
                &headers,
                body_text.as_deref(),
            )
            .await
            {
                Ok((status, bytes)) => parse_connect_response(status, &bytes),
                Err(message) => Err(ConnectApiError {
                    status: 0,
                    code: None,
                    message,
                    details: None,
                }),
            };
            push_inbox(&inbox, wake.as_ref(), (ask, outcome));
        });
    }
}

pub(crate) fn encode_component(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

impl State {
    pub(crate) fn troupe_connect_control_send(
        &mut self,
        ask: ConnectControlAsk,
        method: Method,
        url: String,
        headers: Vec<(String, String)>,
        body: Option<Value>,
    ) {
        #[cfg(test)]
        {
            self.troupe_connect.sent_control.push(ConnectControlSent {
                ask,
                method,
                url,
                headers,
                body,
            });
        }
        #[cfg(not(test))]
        {
            dispatch_http(
                self.troupe_connect.inbox.clone(),
                self.waker.clone(),
                ask,
                method,
                url,
                headers,
                body,
            );
        }
    }

    /// Restore persisted `ConnectSession` on startup and consume `#connect_session=...` fragment
    /// on web OAuth redirect, stripping the token from the browser URL bar immediately.
    pub(crate) fn troupe_connect_boot(&mut self, launch_hash: &str) -> String {
        let remembered = session_store::take_oauth_issuer();
        self.troupe_connect_boot_with(launch_hash, remembered.as_deref())
    }

    /// `troupe_connect_boot` with the issuer remembered before the OAuth redirect, if any. The
    /// fragment's session is accepted only from that issuer (else the saved session's, else
    /// the default), never from whatever server the fragment names.
    pub(crate) fn troupe_connect_boot_with(
        &mut self,
        launch_hash: &str,
        remembered_issuer: Option<&str>,
    ) -> String {
        if let Some(saved) = load_persisted_session() {
            self.troupe_connect.model.set_connect_url(&saved.connect_url);
            self.troupe_connect.url_edit =
                rune::TextEdit::new(&self.troupe_connect.model.connect_url);
            self.troupe_connect.url_customized = true;
            self.troupe_connect.model.session = Some(saved);
        }
        let saved_url = self
            .troupe_connect
            .model
            .session
            .as_ref()
            .map(|s| s.connect_url.clone());
        let trusted = trusted_oauth_issuer(remembered_issuer, saved_url.as_deref());
        let (taken, cleaned_hash) = take_connect_session_fragment(launch_hash, &trusted);
        match taken {
            ConnectFragment::None => {}
            ConnectFragment::Session {
                session_token,
                connect_url,
            } => {
                log::info!("[troupe-connect] consumed Connect OAuth session from launch fragment");
                let existing = self.troupe_connect.model.session.clone();
                self.troupe_connect.model.set_connect_url(&connect_url);
                self.troupe_connect.url_edit =
                    rune::TextEdit::new(&self.troupe_connect.model.connect_url);
                self.troupe_connect.url_customized = true;
                // The saved session's issuer key and account carry over from the same issuer
                // until the next fleet read (`consumeConnectSessionFragment`).
                let same_issuer = existing.filter(|e| {
                    normalize_connect_url(&e.connect_url) == self.troupe_connect.model.connect_url
                });
                let session = ConnectSession {
                    connect_url: self.troupe_connect.model.connect_url.clone(),
                    session_token,
                    issuer_public_spki: same_issuer
                        .as_ref()
                        .map(|e| e.issuer_public_spki.clone())
                        .unwrap_or_default(),
                    user: same_issuer.and_then(|e| e.user),
                };
                save_persisted_session(&session);
                self.troupe_connect.model.session = Some(session);
                #[cfg(target_arch = "wasm32")]
                strip_browser_hash(&cleaned_hash);
            }
            ConnectFragment::IssuerMismatch { fragment_url } => {
                log::warn!(
                    "[troupe-connect] discarded OAuth fragment from {fragment_url}; sign-in started against {trusted}"
                );
                self.troupe_connect.model.record_failure(
                    Some(OAUTH_ISSUER_MISMATCH),
                    OAUTH_ISSUER_MISMATCH_MESSAGE,
                    None,
                );
                #[cfg(target_arch = "wasm32")]
                strip_browser_hash(&cleaned_hash);
            }
        }
        if self.troupe_connect.model.session.is_some() {
            self.troupe_connect_fetch_control_plane();
        }
        cleaned_hash
    }

    pub(crate) fn troupe_connect_fetch_control_plane(&mut self) {
        let connect_url = self.troupe_connect.model.connect_url.clone();
        self.troupe_connect_control_send(
            ConnectControlAsk::Meta {
                connect_url: connect_url.clone(),
            },
            Method::Get,
            format!("{connect_url}/v1/meta"),
            Vec::new(),
            None,
        );
        if let Some(session) = self.troupe_connect.model.session.clone() {
            let base = normalize_connect_url(&session.connect_url);
            let auth = vec![(
                "Authorization".to_owned(),
                format!("Bearer {}", session.session_token),
            )];
            self.troupe_connect.fleet_seq += 1;
            let generation = self.troupe_connect.model.sign_in_generation;
            self.troupe_connect_control_send(
                ConnectControlAsk::Fleet {
                    connect_url: base.clone(),
                    seq: self.troupe_connect.fleet_seq,
                    generation,
                },
                Method::Get,
                format!("{base}/v1/fleet"),
                auth.clone(),
                None,
            );
            self.troupe_connect_control_send(
                ConnectControlAsk::GithubRepos {
                    connect_url: base.clone(),
                    generation,
                },
                Method::Get,
                format!("{base}/v1/github/repos"),
                auth,
                None,
            );
        }
    }

    pub(crate) fn troupe_connect_start_token_login(&mut self, body: Value) {
        let connect_url = self.troupe_connect.model.connect_url.clone();
        self.troupe_connect.model.loading = true;
        self.troupe_connect.model.clear_error();
        self.troupe_connect_control_send(
            ConnectControlAsk::TokenLogin {
                connect_url: connect_url.clone(),
                generation: self.troupe_connect.model.sign_in_generation,
            },
            Method::Post,
            format!("{connect_url}/v1/auth/token-login"),
            Vec::new(),
            Some(body),
        );
    }

    pub(crate) fn troupe_connect_start_oauth_flow(&mut self) {
        self.troupe_connect.model.clear_error();
        #[cfg(target_arch = "wasm32")]
        {
            let issuer = self.troupe_connect.model.connect_url.clone();
            if !session_store::remember_oauth_issuer(&issuer) {
                // The redirect back is trusted only from the remembered issuer, else the saved
                // session's, else the default (`buildGithubOAuthStartUrl`).
                let saved_url = self
                    .troupe_connect
                    .model
                    .session
                    .as_ref()
                    .map(|s| s.connect_url.clone());
                if trusted_oauth_issuer(None, saved_url.as_deref()) != issuer {
                    log::warn!("[troupe-connect] session storage unavailable; OAuth to {issuer} not started");
                    self.troupe_connect.model.record_failure(
                        Some("OAUTH_ORIGIN_UNAVAILABLE"),
                        &format!(
                            "This browser blocked session storage, so sign-in to {issuer} could not finish. Allow site storage and try again."
                        ),
                        None,
                    );
                    return;
                }
            }
            if let Some(window) = web_sys::window() {
                let raw_href = window
                    .location()
                    .href()
                    .or_else(|_| window.location().origin())
                    .unwrap_or_default();
                let base_href = raw_href.split('#').next().unwrap_or(&raw_href);
                let target = format!(
                    "{}/v1/auth/github/start?redirect_uri={}",
                    self.troupe_connect.model.connect_url,
                    encode_component(base_href),
                );
                let _ = window.location().assign(&target);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let connect_url = self.troupe_connect.model.connect_url.clone();
            self.troupe_connect.model.loading = true;
            self.troupe_connect.oauth_poll = None;
            self.troupe_connect_control_send(
                ConnectControlAsk::StartOAuthPoll {
                    connect_url: connect_url.clone(),
                    generation: self.troupe_connect.model.sign_in_generation,
                },
                Method::Post,
                format!("{connect_url}/v1/auth/poll"),
                Vec::new(),
                Some(json!({})),
            );
        }
    }

    pub(crate) fn troupe_connect_approve_pending(&mut self, request_id: &str) {
        let Some(session) = self.troupe_connect.model.session.clone() else {
            return;
        };
        if self.troupe_connect.approving_requests.contains(request_id) {
            return;
        }
        let code = self
            .troupe_connect
            .approval_codes
            .get(request_id)
            .map(|e| e.text.trim().to_owned())
            .unwrap_or_default();
        if code.len() != 6 {
            return;
        }
        self.troupe_connect.model.clear_error();
        self.troupe_connect
            .approving_requests
            .insert(request_id.to_owned());
        let base = normalize_connect_url(&session.connect_url);
        let auth = vec![(
            "Authorization".to_owned(),
            format!("Bearer {}", session.session_token),
        )];
        self.troupe_connect_control_send(
            ConnectControlAsk::ApproveHostRequest {
                request_id: request_id.to_owned(),
            },
            Method::Post,
            format!("{base}/v1/host-requests/{}/approve", encode_component(request_id)),
            auth,
            Some(json!({ "code": code })),
        );
    }

    pub(crate) fn troupe_connect_remove_fleet_host(&mut self, host_id: &str) {
        let Some(session) = self.troupe_connect.model.session.clone() else {
            return;
        };
        if self.troupe_connect.removing_hosts.contains(host_id) {
            return;
        }
        self.troupe_connect.model.clear_error();
        self.troupe_connect
            .removing_hosts
            .insert(host_id.to_owned());
        let base = normalize_connect_url(&session.connect_url);
        let auth = vec![(
            "Authorization".to_owned(),
            format!("Bearer {}", session.session_token),
        )];
        self.troupe_connect_control_send(
            ConnectControlAsk::RemoveFleetHost {
                host_id: host_id.to_owned(),
            },
            Method::Delete,
            format!("{base}/v1/hosts/{}", encode_component(host_id)),
            auth,
            None,
        );
    }

    pub(crate) fn troupe_connect_poll_oauth_tick(&mut self, now: f64) -> Option<f64> {
        let Some(poll) = self.troupe_connect.oauth_poll.clone() else {
            return None;
        };
        if poll.expired(now) {
            self.troupe_connect_oauth_timed_out();
            return None;
        }
        if !poll.in_flight && now >= poll.next_poll_at {
            let deadline = poll.deadline();
            if let Some(active) = self.troupe_connect.oauth_poll.as_mut() {
                active.in_flight = true;
            }
            let url = format!(
                "{}/v1/auth/poll/{}",
                poll.connect_url,
                encode_component(&poll.poll_id)
            );
            let headers = vec![("X-Troupe-Poll-Secret".to_owned(), poll.poll_secret)];
            self.troupe_connect_control_send(
                ConnectControlAsk::CheckOAuthPoll {
                    poll_id: poll.poll_id,
                },
                Method::Get,
                url,
                headers,
                None,
            );
            return Some(deadline);
        }
        // A poll in flight still wakes at the deadline: a request that never answers must not
        // keep the sign-in waiting forever (`pollDesktopGithubSignIn` aborts it then).
        Some(if poll.in_flight { poll.deadline() } else { poll.next_poll_at.min(poll.deadline()) })
    }

    /// The sign-in ran out of time (`OAUTH_TIMEOUT`): polling stops, and a reply still in
    /// flight is dropped when it lands.
    pub(crate) fn troupe_connect_oauth_timed_out(&mut self) {
        log::warn!("[troupe-connect] GitHub sign-in poll reached its deadline");
        self.troupe_connect.oauth_poll = None;
        self.troupe_connect.model.loading = false;
        self.troupe_connect
            .model
            .record_failure(Some(OAUTH_TIMEOUT), OAUTH_TIMEOUT_MESSAGE, None);
    }
}

#[cfg(target_arch = "wasm32")]
fn strip_browser_hash(cleaned_hash: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(history) = window.history() else {
        return;
    };
    let pathname = window.location().pathname().unwrap_or_else(|_| "/".into());
    let search = window.location().search().unwrap_or_default();
    let new_url = format!("{pathname}{search}{cleaned_hash}");
    let _ = history.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&new_url));
}
