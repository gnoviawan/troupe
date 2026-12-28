//! Settings → Troupe Connect state, host commands, cross-computer switching, and
//! Composer GitHub repository preparation (`TroupeConnectSettings.tsx`, `#2386`).

use std::collections::{BTreeMap, BTreeSet};

use client::http::{HttpError, HttpRequest, Method};
use model::connect::{
    ConnectRemoteRepo, DEFAULT_CONNECT_URL, TroupeConnectModel, normalize_connect_url,
};
use rune::TextEdit;
use serde_json::{Value, json};
use troupe_protocol::ws::{
    ConnectLinkStatus, EnsureGithubRepoReply, GithubAccessibleRepo, GithubReposReply,
};

use crate::settings_troupe_connect_api::{
    ConnectControlAsk, ConnectInbox, OAuthPollState, clear_persisted_session,
};
use crate::State;
use crate::host::Fetch;

/// Why "Let my devices make changes" is disabled when the active host is not this desktop, or
/// this Rune web tab has no host-local credential (React `HOST_REMOTE_WRITES_HOST_ONLY`).
pub(crate) const FULL_CONTROL_HOST_ONLY: &str =
    "Change this from Troupe on the host computer. Only Troupe running there can change it.";
/// Host route that changes "Let my devices make changes" while the server runs (#2840 H1).
pub(crate) const HOST_REMOTE_WRITES_PATH: &str = "/server/remote-writes";

pub(crate) const CROSS_HOST_INTENT_TTL_S: f64 = 120.0;

/// Sign-out could not delete the saved session and the server has not confirmed the logout.
pub(crate) const SIGN_OUT_NOT_SAVED: &str =
    "Could not remove the Troupe Connect session from this device. Sign out again to retry.";
/// How long a launch waits for its project to be listed and active after the repository is
/// ready or the computer is reached, before it ends with its prompt kept.
pub(crate) const WORKSPACE_WAIT_S: f64 = 120.0;

/// A second cross-computer Send while one is still on its way.
pub(crate) const HANDOFF_PENDING: &str =
    "A chat is still on its way to another computer. Send again once it starts.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectFetch {
    HostStatus,
    HostGithubRepos,
    LinkHost,
    UnlinkHost,
    SaveHostSettings,
    EnsureRepoLaunch { seq: u64 },
    /// `/health` for the view-only notice's administrator policy (`remotePolicy`).
    NoticePolicy,
    /// `/server/tunnel/status` for the view-only notice's host remote-writes setting.
    NoticeHostWrites,
    /// `POST /server/remote-writes`: "Let my devices make changes" (Remote access > Devices).
    SetHostWrites,
    /// `GET /server/config` for "Require approval for new devices", sent at that setting's
    /// change `generation`.
    DeviceApproval { generation: u64 },
    /// `POST /server/device-approval`: "Require approval for new devices".
    SetDeviceApproval,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRepoPrep {
    /// Unique, unlike `seq`: every computer counts its own launches, and starts over when it
    /// is linked again.
    pub id: String,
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

#[derive(Clone, Debug, PartialEq)]
pub struct WaitingWorkspaceLaunch {
    pub seq: u64,
    pub project_id: String,
    pub project_path: String,
    pub make_worktree: bool,
    pub worktree_base: Option<String>,
    /// Past this (app clock seconds) the launch ends with its prompt kept.
    pub deadline: f64,
}

/// The composer a cross-computer Send left, as it was: put back when the switch fails before
/// the destination takes the launch, and the source of the attachments an aborted launch
/// restores.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceDraft {
    /// The computer the composer is on, by the id it is shown under.
    pub computer: String,
    pub host: crate::composer::Host,
    pub edit: TextEdit,
    pub attachments: Vec<ui::composer::Attachment>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CrossHostLaunchIntent {
    pub target_host_id: String,
    pub send: ui::composer::Send,
    pub source: Option<SourceDraft>,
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
    /// Web poll sign-in whose GitHub tab the browser blocked (the ticket arrived outside the
    /// click): the start URL "Continue to GitHub" opens on a tap (React `signInContinueUrl`).
    pub oauth_continue_url: Option<String>,
    pub pending_repo_prep: Option<PendingRepoPrep>,
    pub waiting_workspace_launch: Option<WaitingWorkspaceLaunch>,
    pub launch_source_project_id: Option<String>,
    /// The number of the launch a cross-computer intent started, and that intent: if the launch
    /// ends without a chat, its prompt and attachments go back to a launcher here
    /// (`restorePromptOnAbort`).
    pub intent_launch: Option<(u64, CrossHostLaunchIntent)>,
    /// The intent launch targets a repository whose project is not resolved yet: until the
    /// ensure-repo reply names it, the launch's project id is only the fallback project's,
    /// and an aborted launch must not put the prompt in that unrelated launcher.
    pub intent_launch_repo_pending: bool,
    pub cross_host_intent: Option<CrossHostLaunchIntent>,
    /// The computer the next tick shows (`open_computer`). It goes with the window: a Send that
    /// waited for a read can ask for it after its own computer left the screen.
    pub(crate) show_next: Option<String>,
    /// The message that goes along to the computer picked in a composer's menu. It goes with the
    /// window, as `show_next` does.
    pub(crate) draft_move: Option<crate::composer_move::DraftMove>,
    /// A prompt whose Copy prompt action was pressed: copied to the clipboard on the next
    /// tick (`settings_troupe_connect_restore`).
    pub pending_copy: Option<String>,
    /// Abort toasts holding a prompt that found no launcher, by toast id.
    pub recovery_toasts: BTreeMap<u64, String>,
    pub switch_seq: u64,
    /// Send order of fleet reads (`ConnectControlAsk::Fleet`).
    pub fleet_seq: u64,
    /// Fleet replies sent before this are stale: a newer read applied, or a removal made what
    /// they read out of date (the lobby refreshes while older reads are still out).
    pub fleet_floor: u64,
    /// The sign-in generation the last fleet reply that landed was for. Until it matches the
    /// current one the list has not been read for this session (a failed read does not count),
    /// so the lobby shows a loading row instead of "No computers linked yet".
    pub fleet_read_generation: Option<u64>,
    /// Sign-out could not delete the saved session: it stays until the server confirms the
    /// logout, so a retained token is never left valid.
    pub sign_out_unconfirmed: bool,
    /// The host's remote-writes setting (`/server/tunnel/status` `remoteWrites`) for the
    /// view-only notice; `None` until read or when unreadable, which hides the notice.
    pub notice_host_writes: Option<bool>,
    /// "Let my devices make changes" is being changed on the host.
    pub full_control_saving: bool,
    /// The host refused or failed the last "Let my devices make changes" change.
    pub full_control_error: Option<String>,
    /// Reads of the host's remote-writes setting sent and not yet answered.
    pub(crate) host_writes_reads: u32,
    /// Of those, how many were sent before the last change the host confirmed: their answers
    /// are older than it and must not undo the switch.
    pub(crate) stale_host_writes_reads: u32,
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
            oauth_continue_url: None,
            pending_repo_prep: None,
            waiting_workspace_launch: None,
            launch_source_project_id: None,
            intent_launch: None,
            intent_launch_repo_pending: false,
            cross_host_intent: None,
            show_next: None,
            draft_move: None,
            pending_copy: None,
            recovery_toasts: BTreeMap::new(),
            switch_seq: 0,
            fleet_seq: 0,
            fleet_floor: 0,
            fleet_read_generation: None,
            sign_out_unconfirmed: false,
            notice_host_writes: None,
            full_control_saving: false,
            host_writes_reads: 0,
            stale_host_writes_reads: 0,
            full_control_error: None,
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
    /// Whether this client can change "Let my devices make changes": the active host is
    /// this desktop's own server, or this Rune web tab holds its host-local
    /// credential. The host refuses `/server/remote-writes` without it.
    pub(crate) fn full_control_changeable(&self) -> bool {
        self.first_run
            .config
            .as_ref()
            .and_then(|config| config.host_local.as_ref())
            .and_then(client::HostLocalCredential::read)
            .is_some()
    }

    /// Remote access's "Let my devices make changes": ask the host to change its remote-writes
    /// setting live (`POST /server/remote-writes`, host-local only). Refused here when this
    /// client is not the host, while the administrator policy is not unrestricted, or while a
    /// change is already out.
    pub(crate) fn troupe_connect_set_full_control(&mut self, allow: bool) {
        if !self.full_control_changeable() {
            log::info!("[troupe-connect] Let my devices make changes not changed: the active host is not this desktop");
            return;
        }
        if self.device_trust_policy() != model::device_trust::RemotePolicy::Unrestricted
            || self.troupe_connect.full_control_saving
        {
            return;
        }
        log::info!("[troupe-connect] changing Let my devices make changes (allow={allow})");
        self.troupe_connect.full_control_saving = true;
        self.troupe_connect.full_control_error = None;
        self.troupe_connect_send(
            ConnectFetch::SetHostWrites,
            HttpRequest {
                method: Method::Post,
                path: HOST_REMOTE_WRITES_PATH.into(),
                body: Some(json!({ "allowWrites": allow })),
                command_id: None,
            },
        );
    }

    /// Load the view-only notice's inputs, the administrator policy and the host's
    /// remote-writes setting, so the notice resolves without visiting About first.
    fn troupe_connect_load_notice_inputs(&mut self) {
        self.troupe_connect_send(ConnectFetch::NoticePolicy, HttpRequest::get("/health"));
        self.troupe_connect_send(
            ConnectFetch::NoticeHostWrites,
            HttpRequest {
                method: Method::Post,
                path: "/server/tunnel/status".into(),
                body: Some(json!({})),
                command_id: None,
            },
        );
    }

    /// A read of the host's remote-writes setting goes out (only one that reaches a host is
    /// answered, so only those count).
    pub(crate) fn host_writes_read_sent(&mut self) {
        if self.session.host.is_some() {
            self.troupe_connect.host_writes_reads += 1;
        }
    }

    /// A read of the host's remote-writes setting came back. False when its answer must not be
    /// applied: a change is being saved, or the read went out before the last confirmed change.
    pub(crate) fn host_writes_read_fresh(&mut self) -> bool {
        let tc = &mut self.troupe_connect;
        tc.host_writes_reads = tc.host_writes_reads.saturating_sub(1);
        if tc.stale_host_writes_reads > 0 {
            tc.stale_host_writes_reads -= 1;
            log::info!("[troupe-connect] ignored a remote-writes read older than the last change");
            return false;
        }
        !tc.full_control_saving
    }

    pub(crate) fn troupe_connect_send(&mut self, tag: ConnectFetch, request: HttpRequest) {
        #[cfg(test)]
        self.troupe_connect.sent.push((tag.clone(), request.clone()));
        if tag == ConnectFetch::NoticeHostWrites {
            self.host_writes_read_sent();
        }
        if let Some(host) = &mut self.session.host {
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
        self.troupe_connect_load_notice_inputs();
    }

    pub(crate) fn troupe_connect_save_url(&mut self) {
        let prev_url = self.troupe_connect.model.connect_url.clone();
        let raw = self.troupe_connect.url_edit.text.trim().to_owned();
        self.troupe_connect.url_dirty = false;
        self.troupe_connect.url_customized = true;
        self.troupe_connect.model.set_connect_url(&raw);
        let normalized = self.troupe_connect.model.connect_url.clone();
        self.troupe_connect.url_edit.replace_text(&normalized);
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
        self.troupe_connect_sync_relay_auth();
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
        self.troupe_connect.token_edit.clear();
        self.troupe_connect_start_token_login(json!({ "githubToken": token }));
    }

    /// Ends the session here. False when its saved copy could not be deleted.
    pub(crate) fn troupe_connect_clear_session_state(&mut self) -> bool {
        let removed = clear_persisted_session();
        self.troupe_connect.model.session = None;
        self.troupe_connect.model.entitlement = None;
        self.troupe_connect.model.fleet_hosts.clear();
        self.troupe_connect.model.pending_requests.clear();
        self.troupe_connect.model.composer_target_host_id = None;
        self.troupe_connect.model.composer_target_repo = None;
        // A parked computer holds what was picked in its composer.
        for parked in self.fleet.parked.values_mut() {
            parked.troupe_connect.model.composer_target_host_id = None;
            parked.troupe_connect.model.composer_target_repo = None;
        }
        self.troupe_connect.oauth_poll = None;
        self.troupe_connect.approving_requests.clear();
        self.troupe_connect.removing_hosts.clear();
        self.troupe_connect.remote_connect_repos.clear();
        self.troupe_connect
            .model
            .merge_github_repos(Vec::new(), &self.troupe_connect.local_host_repos);
        self.troupe_connect_sync_relay_auth();
        removed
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
        // A pending computer switch belonged to the session that is ending.
        self.troupe_connect.show_next = None;
        self.troupe_connect_abort_switch("signed out");
        if !clear_persisted_session() {
            // The token would sign in again on restart: keep the session until the server
            // confirms the logout, and say so (retry with Sign out).
            self.troupe_connect.sign_out_unconfirmed = true;
            self.troupe_connect.model.error = Some(SIGN_OUT_NOT_SAVED.into());
            return;
        }
        self.troupe_connect.sign_out_unconfirmed = false;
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
                                self.troupe_connect.workspace_edit.replace_text(&status.workspace_root);
                            }
                            if self.troupe_connect.name_edit.text.is_empty() {
                                self.troupe_connect.name_edit.replace_text(&status.display_name);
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
                            // A sheet already on Sign in with GitHub draws the QR once the link exists.
                            self.remote_access_sync_github_qr();
                            // Linking or the relay can give Pair without GitHub its route (H3).
                            self.device_trust_reconcile();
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
            ConnectFetch::NoticePolicy => {
                // The same `/health` `remotePolicy` About reads; a failed read leaves it as is.
                if let Some(policy) = result.ok().and_then(|data| data["remotePolicy"].as_str().map(str::to_owned))
                    && self.first_run.remote_policy.as_deref() != Some(policy.as_str())
                {
                    self.first_run.remote_policy = Some(policy);
                    self.device_trust_reconcile();
                }
            }
            ConnectFetch::NoticeHostWrites => {
                if !self.host_writes_read_fresh() {
                    return;
                }
                let writes = result.as_ref().ok().and_then(|data| data["remoteWrites"].as_bool());
                if writes.is_none() {
                    log::warn!("[troupe-connect] host remote-writes setting unreadable");
                }
                self.troupe_connect.notice_host_writes = writes;
            }
            ConnectFetch::DeviceApproval { .. } | ConnectFetch::SetDeviceApproval => {
                self.device_approval_fetched(tag, result);
            }
            ConnectFetch::SetHostWrites => {
                self.troupe_connect.full_control_saving = false;
                match result {
                    Ok(data) => {
                        // Reads already on their way answer for the setting before this change.
                        self.troupe_connect.stale_host_writes_reads = self.troupe_connect.host_writes_reads;
                        let writes = data["remoteWrites"].as_bool();
                        log::info!("[troupe-connect] Let my devices make changes changed (allow={writes:?})");
                        self.troupe_connect.notice_host_writes = writes;
                        if let Some(writes) = writes {
                            self.about.allow_writes = writes;
                            self.device_trust_host_writes_updated(writes);
                        }
                    }
                    Err(error) => {
                        log::warn!("[troupe-connect] changing Let my devices make changes failed");
                        self.troupe_connect.full_control_error = Some(match error {
                            HttpError::Refused { message, .. } => message,
                            other => other.to_string(),
                        });
                    }
                }
            }
            ConnectFetch::EnsureRepoLaunch { seq } => {
                if seq != self.session.composer.launch_seq || self.session.composer.launching.is_none() {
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
                        if let Some(launch) = self.session.composer.launching.as_mut() {
                            launch.project_id = reply.project_id.clone();
                            launch.cwd = reply.project_path.clone();
                            launch.spawn["projectId"] = json!(reply.project_id);
                            if !same_project {
                                launch.pane = None;
                            }
                        }
                        if self
                            .session.projects
                            .store
                            .projects
                            .iter()
                            .any(|p| p.id == reply.project_id)
                        {
                            self.select_project(&reply.project_id);
                        } else {
                            self.session.sync.select_when_listed = Some(reply.project_id.clone());
                        }
                        self.troupe_connect.waiting_workspace_launch =
                            Some(WaitingWorkspaceLaunch {
                                seq,
                                project_id: reply.project_id,
                                project_path: reply.project_path,
                                make_worktree: prep.make_worktree,
                                worktree_base: prep.worktree_base,
                                deadline: self.now
                                    + crate::settings_troupe_connect::WORKSPACE_WAIT_S,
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
}

fn http_error_parts(err: &HttpError) -> (Option<String>, String) {
    match err {
        HttpError::Refused { code, message, .. } => (Some(code.clone()), message.clone()),
        other => (None, other.to_string()),
    }
}
