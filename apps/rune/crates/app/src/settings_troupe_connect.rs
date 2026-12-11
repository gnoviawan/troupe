//! Settings → Troupe Connect state, host commands, cross-computer switching, and
//! Composer GitHub repository preparation (`TroupeConnectSettings.tsx`, `#2386`).

use std::collections::{BTreeMap, BTreeSet};

use client::http::{HttpError, HttpRequest, Method};
use model::connect::{
    self, ConnectEntitlement, ConnectFleetReply, ConnectMetaReply, ConnectRemoteRepo,
    ConnectSession, ConnectUserSummary, DEFAULT_CONNECT_URL, TroupeConnectModel,
    normalize_connect_url,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    ConnectLinkStatus, EnsureGithubRepoReply, GithubAccessibleRepo, GithubReposReply,
};

use crate::settings_troupe_connect_api::{
    ConnectApiError, ConnectControlAsk, ConnectInbox, OAUTH_POLL_INTERVAL_S, OAUTH_POLL_MAX_S,
    OAuthPollState, clear_persisted_session, encode_component, save_persisted_session,
};
use crate::State;
use crate::host::Fetch;

pub use crate::settings_troupe_connect_view::page;

pub const PAGE: &str = connect::PAGE;
pub const ADVANCED_DISCLOSURE: &str = "troupe-connect-advanced";

pub(crate) const CROSS_HOST_INTENT_TTL_S: f64 = 120.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectFetch {
    HostStatus,
    HostGithubRepos,
    LinkHost,
    UnlinkHost,
    SaveHostSettings,
    EnsureRepoLaunch { seq: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRepoPrep {
    pub seq: u64,
    pub repo_full_name: String,
    pub base_branch: Option<String>,
    pub make_worktree: bool,
    pub worktree_base: Option<String>,
    /// The composer's target repo this launch took: a failed download puts it back, so the
    /// kept draft sends to the same repo again (`provisionSelectedComposerRepo` clears it
    /// only once the project is registered).
    pub composer_repo: Option<ConnectRemoteRepo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingWorkspaceLaunch {
    pub seq: u64,
    pub project_id: String,
    pub project_path: String,
    pub make_worktree: bool,
    pub worktree_base: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrossHostLaunchIntent {
    pub target_host_id: String,
    pub send: ui::composer::Send,
    pub repo: Option<ConnectRemoteRepo>,
    pub preferred_agent_id: Option<String>,
    pub preferred_agent_name: Option<String>,
    pub make_worktree: bool,
    pub base_branch: Option<String>,
    pub expires_at: f64,
}

pub struct TroupeConnectUi {
    pub model: TroupeConnectModel,
    pub url_edit: TextEdit,
    pub url_dirty: bool,
    pub url_customized: bool,
    pub workspace_edit: TextEdit,
    pub name_edit: TextEdit,
    pub token_edit: TextEdit,
    pub dev_login_edit: TextEdit,
    pub approval_codes: BTreeMap<String, TextEdit>,
    pub approving_requests: BTreeSet<String>,
    pub removing_hosts: BTreeSet<String>,
    pub remote_connect_repos: Vec<ConnectRemoteRepo>,
    pub local_host_repos: Vec<GithubAccessibleRepo>,
    pub oauth_poll: Option<OAuthPollState>,
    pub pending_open_url: Option<String>,
    pub pending_repo_prep: Option<PendingRepoPrep>,
    pub waiting_workspace_launch: Option<WaitingWorkspaceLaunch>,
    pub launch_source_project_id: Option<String>,
    /// The launch a cross-computer intent started: if it ends without a chat, its prompt goes
    /// back to a launcher here (`restorePromptOnAbort`).
    pub intent_launch_seq: Option<u64>,
    /// The intent launch targets a repository whose project is not resolved yet: until the
    /// ensure-repo reply names it, the launch's project id is only the fallback project's,
    /// and an aborted launch must not put the prompt in that unrelated launcher.
    pub intent_launch_repo_pending: bool,
    pub cross_host_intent: Option<CrossHostLaunchIntent>,
    pub switch_seq: u64,
    /// Send order of fleet reads (`ConnectControlAsk::Fleet`).
    pub fleet_seq: u64,
    /// Fleet replies sent before this are stale: a newer read applied, or a removal made what
    /// they read out of date (the lobby refreshes while older reads are still out).
    pub fleet_floor: u64,
    pub(crate) remote_device_auth: Option<client::DeviceAuth>,
    pub(crate) orig_local_config: Option<client::Config>,
    pub(crate) orig_local_host_id: Option<String>,
    pub(crate) inbox: ConnectInbox,
    #[cfg(test)]
    pub sent: Vec<(ConnectFetch, HttpRequest)>,
    #[cfg(test)]
    pub sent_control: Vec<crate::settings_troupe_connect_api::ConnectControlSent>,
}

impl Default for TroupeConnectUi {
    fn default() -> Self {
        Self {
            model: TroupeConnectModel::default(),
            url_edit: TextEdit::new(DEFAULT_CONNECT_URL),
            url_dirty: false,
            url_customized: false,
            workspace_edit: TextEdit::new(""),
            name_edit: TextEdit::new(""),
            token_edit: TextEdit::new(""),
            dev_login_edit: TextEdit::new("gnoviawan"),
            approval_codes: BTreeMap::new(),
            approving_requests: BTreeSet::new(),
            removing_hosts: BTreeSet::new(),
            remote_connect_repos: Vec::new(),
            local_host_repos: Vec::new(),
            oauth_poll: None,
            pending_open_url: None,
            pending_repo_prep: None,
            waiting_workspace_launch: None,
            launch_source_project_id: None,
            intent_launch_seq: None,
            intent_launch_repo_pending: false,
            cross_host_intent: None,
            switch_seq: 0,
            fleet_seq: 0,
            fleet_floor: 0,
            remote_device_auth: None,
            orig_local_config: None,
            orig_local_host_id: None,
            inbox: ConnectInbox::default(),
            #[cfg(test)]
            sent: Vec::new(),
            #[cfg(test)]
            sent_control: Vec::new(),
        }
    }
}

impl State {
    pub(crate) fn troupe_connect_send(&mut self, tag: ConnectFetch, request: HttpRequest) {
        #[cfg(test)]
        self.troupe_connect.sent.push((tag.clone(), request.clone()));
        if let Some(host) = &mut self.host {
            host.request(request, Fetch::TroupeConnect(tag));
        }
    }

    pub(crate) fn troupe_connect_opened(&mut self) {
        self.troupe_connect_refresh();
    }

    pub(crate) fn troupe_connect_refresh(&mut self) {
        self.troupe_connect.model.initialized = true;
        self.troupe_connect.model.loading = true;
        self.troupe_connect_send(ConnectFetch::HostStatus, HttpRequest::get("/connect/status"));
        self.troupe_connect_send(
            ConnectFetch::HostGithubRepos,
            HttpRequest {
                method: Method::Post,
                path: "/github/repos".into(),
                body: Some(json!({})),
                command_id: None,
            },
        );
        self.troupe_connect_fetch_control_plane();
    }

    pub(crate) fn troupe_connect_save_url(&mut self) {
        let prev_url = self.troupe_connect.model.connect_url.clone();
        let raw = self.troupe_connect.url_edit.text.trim().to_owned();
        self.troupe_connect.url_dirty = false;
        self.troupe_connect.url_customized = true;
        self.troupe_connect.model.set_connect_url(&raw);
        let normalized = self.troupe_connect.model.connect_url.clone();
        self.troupe_connect.url_edit = TextEdit::new(&normalized);
        if normalized != prev_url {
            self.troupe_connect.oauth_poll = None;
            self.troupe_connect.remote_connect_repos.clear();
            self.troupe_connect
                .model
                .merge_github_repos(Vec::new(), &self.troupe_connect.local_host_repos);
            if self.troupe_connect.model.session.is_none() {
                clear_persisted_session();
            }
        }
        if self.troupe_connect.model.host_status.is_some() {
            self.troupe_connect_update_settings(json!({ "connectUrl": normalized }));
        }
        self.troupe_connect_fetch_control_plane();
    }

    pub(crate) fn troupe_connect_link(&mut self) {
        let Some(session) = self.troupe_connect.model.session.clone() else {
            self.troupe_connect.model.error =
                Some("Sign in with GitHub first to link this computer.".into());
            return;
        };
        self.troupe_connect.model.linking_host = true;
        self.troupe_connect.model.clear_error();
        let display_name = {
            let trimmed = self.troupe_connect.name_edit.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let body = json!({
            "sessionToken": session.session_token,
            "connectUrl": session.connect_url,
            "displayName": display_name,
        });
        self.troupe_connect_send(
            ConnectFetch::LinkHost,
            HttpRequest {
                method: Method::Post,
                path: "/connect/link".into(),
                body: Some(body),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_unlink(&mut self) {
        self.troupe_connect.model.linking_host = true;
        self.troupe_connect.model.clear_error();
        self.troupe_connect_send(
            ConnectFetch::UnlinkHost,
            HttpRequest {
                method: Method::Post,
                path: "/connect/unlink".into(),
                body: Some(json!({})),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_update_settings(&mut self, patch: Value) {
        self.troupe_connect.model.clear_error();
        self.troupe_connect_send(
            ConnectFetch::SaveHostSettings,
            HttpRequest {
                method: Method::Post,
                path: "/connect/settings".into(),
                body: Some(patch),
                command_id: None,
            },
        );
    }

    pub(crate) fn troupe_connect_sign_in_oauth(&mut self) {
        if self
            .troupe_connect
            .model
            .meta
            .as_ref()
            .is_some_and(|m| m.dev_auth_enabled)
        {
            let login = {
                let raw = self.troupe_connect.dev_login_edit.text.trim();
                if raw.is_empty() {
                    "gnoviawan".to_owned()
                } else {
                    raw.to_owned()
                }
            };
            self.troupe_connect_start_token_login(json!({ "devLogin": login }));
            return;
        }
        self.troupe_connect_start_oauth_flow();
    }

    pub(crate) fn troupe_connect_sign_in_token(&mut self) {
        let token = self.troupe_connect.token_edit.text.trim().to_owned();
        if token.is_empty() {
            return;
        }
        self.troupe_connect.token_edit = TextEdit::new("");
        self.troupe_connect_start_token_login(json!({ "githubToken": token }));
    }

    pub(crate) fn troupe_connect_clear_session_state(&mut self) {
        clear_persisted_session();
        self.troupe_connect.model.session = None;
        self.troupe_connect.model.entitlement = None;
        self.troupe_connect.model.fleet_hosts.clear();
        self.troupe_connect.model.pending_requests.clear();
        self.troupe_connect.model.composer_target_host_id = None;
        self.troupe_connect.model.composer_target_repo = None;
        self.troupe_connect.oauth_poll = None;
        self.troupe_connect.approving_requests.clear();
        self.troupe_connect.removing_hosts.clear();
        self.troupe_connect.remote_connect_repos.clear();
        self.troupe_connect
            .model
            .merge_github_repos(Vec::new(), &self.troupe_connect.local_host_repos);
    }

    pub(crate) fn troupe_connect_sign_out(&mut self) {
        if let Some(session) = self.troupe_connect.model.session.clone() {
            let base = normalize_connect_url(&session.connect_url);
            let auth = vec![(
                "Authorization".to_owned(),
                format!("Bearer {}", session.session_token),
            )];
            self.troupe_connect_control_send(
                ConnectControlAsk::Logout,
                Method::Post,
                format!("{base}/v1/auth/logout"),
                auth,
                Some(json!({})),
            );
        }
        // A token-login or OAuth reply still in flight belongs to the signed-out attempt.
        self.troupe_connect.model.bump_sign_in_generation();
        self.troupe_connect.model.loading = false;
        self.troupe_connect_clear_session_state();
        self.troupe_connect.model.clear_error();
    }

    pub(crate) fn troupe_connect_fetched(
        &mut self,
        tag: ConnectFetch,
        result: Result<Value, HttpError>,
    ) {
        match tag {
            ConnectFetch::HostStatus
            | ConnectFetch::LinkHost
            | ConnectFetch::UnlinkHost
            | ConnectFetch::SaveHostSettings => {
                self.troupe_connect.model.loading = false;
                self.troupe_connect.model.linking_host = false;
                match result {
                    Ok(value) => {
                        if let Ok(status) = serde_json::from_value::<ConnectLinkStatus>(value) {
                            if self.troupe_connect.workspace_edit.text.is_empty() {
                                self.troupe_connect.workspace_edit =
                                    TextEdit::new(&status.workspace_root);
                            }
                            if self.troupe_connect.name_edit.text.is_empty() {
                                self.troupe_connect.name_edit = TextEdit::new(&status.display_name);
                            }
                            let preserve_url = self.troupe_connect.url_dirty
                                || self.troupe_connect.url_customized
                                || self.troupe_connect.model.session.is_some();
                            if !preserve_url {
                                let prev = self.troupe_connect.model.connect_url.clone();
                                self.troupe_connect
                                    .model
                                    .set_connect_url(&status.connect_url);
                                self.troupe_connect.url_edit =
                                    TextEdit::new(&self.troupe_connect.model.connect_url);
                                if self.troupe_connect.model.connect_url != prev {
                                    self.troupe_connect_fetch_control_plane();
                                }
                            }
                            let first_status = self.troupe_connect.model.host_status.is_none();
                            self.troupe_connect.model.host_status = Some(status);
                            if first_status {
                                // This computer and the encrypted-relay row draw only now.
                                self.settings_row_arrived();
                            }
                            if matches!(tag, ConnectFetch::LinkHost | ConnectFetch::UnlinkHost)
                                && self.troupe_connect.model.session.is_some()
                            {
                                self.troupe_connect_fetch_control_plane();
                            }
                        }
                    }
                    Err(err) => {
                        let (code, msg) = http_error_parts(&err);
                        self.troupe_connect
                            .model
                            .record_failure(code.as_deref(), &msg, None);
                    }
                }
            }
            ConnectFetch::HostGithubRepos => {
                self.troupe_connect.model.loading = false;
                if let Ok(value) = result
                    && let Ok(reply) = serde_json::from_value::<GithubReposReply>(value)
                {
                    self.troupe_connect.local_host_repos = reply.repos;
                    self.troupe_connect.model.merge_github_repos(
                        self.troupe_connect.remote_connect_repos.clone(),
                        &self.troupe_connect.local_host_repos,
                    );
                }
            }
            ConnectFetch::EnsureRepoLaunch { seq } => {
                if seq != self.composer.launch_seq || self.composer.launching.is_none() {
                    return;
                }
                let Some(prep) = self
                    .troupe_connect
                    .pending_repo_prep
                    .take()
                    .filter(|p| p.seq == seq)
                else {
                    return;
                };
                match result {
                    Ok(value) => {
                        let reply = match serde_json::from_value::<EnsureGithubRepoReply>(value) {
                            Ok(reply) => reply,
                            Err(err) => {
                                log::warn!("[troupe-connect] invalid ensure-repo reply: {err}");
                                self.troupe_connect_repo_prep_failed(prep);
                                self.toast_error(
                                    "Failed to prepare GitHub repository",
                                    "Invalid server response.",
                                );
                                return;
                            }
                        };
                        let same_project = self
                            .troupe_connect
                            .launch_source_project_id
                            .as_deref()
                            == Some(reply.project_id.as_str());
                        self.troupe_connect.intent_launch_repo_pending = false;
                        if let Some(launch) = self.composer.launching.as_mut() {
                            launch.project_id = reply.project_id.clone();
                            launch.cwd = reply.project_path.clone();
                            launch.spawn["projectId"] = json!(reply.project_id);
                            if !same_project {
                                launch.pane = None;
                            }
                        }
                        if self
                            .projects
                            .store
                            .projects
                            .iter()
                            .any(|p| p.id == reply.project_id)
                        {
                            self.select_project(&reply.project_id);
                        } else {
                            self.sync.select_when_listed = Some(reply.project_id.clone());
                        }
                        self.troupe_connect.waiting_workspace_launch =
                            Some(WaitingWorkspaceLaunch {
                                seq,
                                project_id: reply.project_id,
                                project_path: reply.project_path,
                                make_worktree: prep.make_worktree,
                                worktree_base: prep.worktree_base,
                            });
                        self.troupe_connect_check_waiting_launch();
                    }
                    Err(err) => {
                        let (_, msg) = http_error_parts(&err);
                        log::warn!("[troupe-connect] ensure-repo failed; the draft stays");
                        self.troupe_connect_repo_prep_failed(prep);
                        self.toast_error("Failed to prepare GitHub repository", &msg);
                    }
                }
            }
        }
    }

    pub(crate) fn troupe_connect_control_replied(
        &mut self,
        ask: ConnectControlAsk,
        result: Result<Value, ConnectApiError>,
    ) {
        match ask {
            ConnectControlAsk::Meta { connect_url } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                self.troupe_connect.model.loading = false;
                if let Ok(value) = result
                    && let Ok(meta) = serde_json::from_value::<ConnectMetaReply>(value)
                {
                    self.troupe_connect.model.meta = Some(meta);
                }
            }
            ConnectControlAsk::Fleet { connect_url, seq } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if seq < self.troupe_connect.fleet_floor {
                    log::info!("[troupe-connect] dropped a stale fleet reply (seq={seq})");
                    return;
                }
                self.troupe_connect.fleet_floor = seq;
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        if let Ok(fleet) = serde_json::from_value::<ConnectFleetReply>(value) {
                            let now_ms = crate::ids::now_ms() as u64;
                            self.troupe_connect
                                .model
                                .apply_fleet(fleet, &mut self.remote_hosts, now_ms);
                            // The fleet carries the computer's current E2EE-only setting: a
                            // switch made since this route connected applies from here on.
                            let verdict = self.relay_plaintext_http();
                            if let Some(host) = &mut self.host
                                && host.plaintext_http() != verdict
                            {
                                log::info!(
                                    "[troupe-connect] relay plaintext HTTP now {verdict:?} from the fleet list"
                                );
                                host.set_plaintext_http(verdict);
                            }
                            // Fleet sync only upserts, so persisting each host covers native (whole file)
                            // and web (per-host IndexedDB rows).
                            for host in self.remote_hosts.hosts() {
                                crate::remote_hosts::save_host(&self.remote_hosts, &host);
                            }
                            if let Some(session) = &self.troupe_connect.model.session {
                                save_persisted_session(session);
                            }
                        }
                    }
                    Err(err) if err.status == 401 => {
                        log::info!("[troupe-connect] Connect session expired (401); clearing session");
                        self.troupe_connect_clear_session_state();
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::GithubRepos { connect_url } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        let repos_val = value.get("repos").cloned().unwrap_or(value);
                        if let Ok(repos) = serde_json::from_value::<Vec<ConnectRemoteRepo>>(repos_val) {
                            self.troupe_connect.remote_connect_repos = repos.clone();
                            self.troupe_connect
                                .model
                                .merge_github_repos(repos, &self.troupe_connect.local_host_repos);
                        }
                    }
                    Err(err) if err.status == 401 => self.troupe_connect_clear_session_state(),
                    Err(_) => {}
                }
            }
            ConnectControlAsk::TokenLogin {
                connect_url,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped a token-login reply from before sign-out");
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        if let Some((session, entitlement)) =
                            extract_authenticated_session(&connect_url, &value)
                        {
                            save_persisted_session(&session);
                            self.troupe_connect.model.session = Some(session);
                            if let Some(ent) = entitlement {
                                self.troupe_connect.model.entitlement = Some(ent);
                            }
                            self.troupe_connect.model.clear_error();
                            self.troupe_connect_refresh();
                        } else {
                            self.troupe_connect.model.error = Some(
                                "Troupe Connect login response did not include a session token."
                                    .into(),
                            );
                        }
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::Logout => {
                // Local sign-out already happened; record the failure without the token or body.
                if let Err(err) = result {
                    log::warn!(
                        "[troupe-connect] logout request failed: status={} code={}",
                        err.status,
                        err.code.as_deref().unwrap_or("none")
                    );
                }
            }
            ConnectControlAsk::StartOAuthPoll {
                connect_url,
                generation,
            } => {
                if normalize_connect_url(&connect_url) != self.troupe_connect.model.connect_url {
                    return;
                }
                if generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped an OAuth poll start from before sign-out");
                    return;
                }
                self.troupe_connect.model.loading = false;
                match result {
                    Ok(value) => {
                        let poll_id = value.get("pollId").and_then(Value::as_str);
                        let poll_secret = value.get("pollSecret").and_then(Value::as_str);
                        let start_ticket = value.get("startTicket").and_then(Value::as_str);
                        let Some(((poll_id, poll_secret), start_ticket)) =
                            poll_id.zip(poll_secret).zip(start_ticket)
                        else {
                            self.troupe_connect.model.error = Some(
                                "Troupe Connect server returned an incomplete OAuth poll ticket."
                                    .into(),
                            );
                            return;
                        };
                        let now_ms = crate::ids::now_ms() as u64;
                        let server_ttl_s = value
                            .get("expiresAtMs")
                            .and_then(Value::as_u64)
                            .and_then(|exp| exp.checked_sub(now_ms))
                            .map(|ms| (ms as f64 / 1_000.0).clamp(5.0, OAUTH_POLL_MAX_S))
                            .unwrap_or(OAUTH_POLL_MAX_S);
                        let base = normalize_connect_url(&connect_url);
                        self.troupe_connect.pending_open_url = Some(format!(
                            "{base}/v1/auth/github/start?poll_ticket={}",
                            encode_component(start_ticket)
                        ));
                        self.troupe_connect.oauth_poll = Some(OAuthPollState {
                            connect_url: base,
                            poll_id: poll_id.to_owned(),
                            poll_secret: poll_secret.to_owned(),
                            started_at: self.now,
                            expires_at: self.now + server_ttl_s,
                            next_poll_at: self.now + OAUTH_POLL_INTERVAL_S,
                            in_flight: false,
                            generation,
                        });
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::CheckOAuthPoll { poll_id } => {
                let Some(active) = self.troupe_connect.oauth_poll.as_mut() else {
                    return;
                };
                if active.poll_id != poll_id {
                    return;
                }
                if active.generation != self.troupe_connect.model.sign_in_generation {
                    log::info!("[troupe-connect] dropped an OAuth poll reply from an older sign-in");
                    self.troupe_connect.oauth_poll = None;
                    return;
                }
                if active.expired(self.now) {
                    // The deadline passed while this request was out: its answer is too late.
                    self.troupe_connect_oauth_timed_out();
                    return;
                }
                active.in_flight = false;
                let connect_url = active.connect_url.clone();
                match result {
                    Ok(value) => match value.get("status").and_then(Value::as_str).unwrap_or("pending") {
                        "pending" => {
                            if let Some(poll) = self.troupe_connect.oauth_poll.as_mut() {
                                poll.next_poll_at = self.now + OAUTH_POLL_INTERVAL_S;
                            }
                        }
                        "authenticated" => {
                            self.troupe_connect.oauth_poll = None;
                            if let Some((session, entitlement)) =
                                extract_authenticated_session(&connect_url, &value)
                            {
                                save_persisted_session(&session);
                                self.troupe_connect.model.session = Some(session);
                                if let Some(ent) = entitlement {
                                    self.troupe_connect.model.entitlement = Some(ent);
                                }
                                self.troupe_connect.model.clear_error();
                                self.troupe_connect_refresh();
                            } else {
                                self.troupe_connect.model.error = Some(
                                    "GitHub sign-in finished without returning a session token."
                                        .into(),
                                );
                            }
                        }
                        _ => {
                            self.troupe_connect.oauth_poll = None;
                            let msg = value
                                .get("message")
                                .or_else(|| value.get("error"))
                                .and_then(Value::as_str)
                                .unwrap_or("GitHub sign-in failed or expired.");
                            self.troupe_connect.model.error = Some(msg.to_owned());
                        }
                    },
                    Err(err) if (400..500).contains(&err.status) => {
                        self.troupe_connect.oauth_poll = None;
                        self.troupe_connect.model.record_failure(
                            err.code.as_deref(),
                            &err.message,
                            err.details.as_ref(),
                        );
                    }
                    Err(_) => {
                        if let Some(poll) = self.troupe_connect.oauth_poll.as_mut() {
                            poll.next_poll_at = self.now + OAUTH_POLL_INTERVAL_S;
                        }
                    }
                }
            }
            ConnectControlAsk::ApproveHostRequest { request_id } => {
                self.troupe_connect.approving_requests.remove(&request_id);
                match result {
                    Ok(_) => {
                        self.troupe_connect
                            .model
                            .pending_requests
                            .retain(|r| r.request_id != request_id);
                        self.troupe_connect.approval_codes.remove(&request_id);
                        self.troupe_connect.model.clear_error();
                        self.troupe_connect_fetch_control_plane();
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::RemoveFleetHost { host_id } => {
                self.troupe_connect.removing_hosts.remove(&host_id);
                match result {
                    Ok(_) => {
                        // Fleet reads still out were taken before the removal.
                        self.troupe_connect.fleet_floor = self.troupe_connect.fleet_seq + 1;
                        self.troupe_connect
                            .model
                            .fleet_hosts
                            .retain(|h| h.host_id != host_id);
                        if self.troupe_connect.model.composer_target_host_id.as_deref()
                            == Some(host_id.as_str())
                        {
                            self.troupe_connect.model.composer_target_host_id = None;
                        }
                        self.troupe_connect.model.clear_error();
                        self.troupe_connect_fetch_control_plane();
                    }
                    Err(err) => self.troupe_connect.model.record_failure(
                        err.code.as_deref(),
                        &err.message,
                        err.details.as_ref(),
                    ),
                }
            }
            ConnectControlAsk::MintHostGrant { seq, host_id } => {
                if seq != self.troupe_connect.switch_seq {
                    return;
                }
                match result {
                    Ok(value) => {
                        let grant = value
                            .get("grant")
                            .or_else(|| value.get("connectGrant"))
                            .or_else(|| value.get("token"))
                            .and_then(Value::as_str)
                            .filter(|g| !g.is_empty());
                        let Some(grant) = grant else {
                            self.toast_error(
                                "Failed to connect to computer",
                                "Troupe Connect did not return a valid enrollment grant.",
                            );
                            self.troupe_connect.cross_host_intent = None;
                            return;
                        };
                        let device = self.troupe_connect_device_auth();
                        device.set_connect_grant(&host_id, Some(grant.to_owned()));
                        self.troupe_connect_finish_host_switch(&host_id, device);
                    }
                    Err(err) => {
                        self.troupe_connect.model.record_failure(
                            err.code.as_deref(),
                            &err.message,
                            err.details.as_ref(),
                        );
                        self.toast_error("Failed to connect to computer", &err.message);
                        self.troupe_connect.cross_host_intent = None;
                    }
                }
            }
            ConnectControlAsk::MintRepoToken {
                seq,
                repo_full_name,
                base_branch,
            } => {
                if seq != self.composer.launch_seq || self.composer.launching.is_none() {
                    return;
                }
                let clone_token = result.ok().and_then(|v| {
                    v.get("token")
                        .or_else(|| v.get("ephemeralCloneToken"))
                        .and_then(Value::as_str)
                        .filter(|t| !t.is_empty())
                        .map(str::to_owned)
                });
                self.troupe_connect_send_ensure_repo(
                    seq,
                    &repo_full_name,
                    base_branch.as_deref(),
                    clone_token.as_deref(),
                );
            }
        }
    }
}

fn extract_authenticated_session(
    connect_url: &str,
    value: &Value,
) -> Option<(ConnectSession, Option<ConnectEntitlement>)> {
    let token = value
        .get("sessionToken")
        .or_else(|| value.get("token"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())?;
    let issuer = value
        .get("issuerPublicSpki")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let user = value
        .get("user")
        .cloned()
        .and_then(|u| serde_json::from_value::<ConnectUserSummary>(u).ok());
    let entitlement = value
        .get("entitlement")
        .cloned()
        .and_then(|e| serde_json::from_value::<ConnectEntitlement>(e).ok());
    Some((
        ConnectSession {
            connect_url: normalize_connect_url(connect_url),
            session_token: token.to_owned(),
            issuer_public_spki: issuer,
            user,
        },
        entitlement,
    ))
}

fn http_error_parts(err: &HttpError) -> (Option<String>, String) {
    match err {
        HttpError::Refused { code, message, .. } => (Some(code.clone()), message.clone()),
        other => (None, other.to_string()),
    }
}
