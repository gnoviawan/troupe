//! Troupe Connect cross-computer host switching, DPoP `POST /v1/grants` enrollment,
//! GitHub repository preparation (`POST /v1/github/repo-token` + `POST /projects/ensure-repo`),
//! and deferred workspace launch resumption (`#2386`).

use client::http::{HttpRequest, Method};
use model::connect::{ConnectRemoteRepo, normalize_connect_url};
use rune::Tx;
use serde_json::json;

use crate::new_chat::QUICK;
use crate::settings_troupe_connect::{
    ConnectFetch, PendingRepoPrep, WaitingWorkspaceLaunch,
};
use crate::settings_troupe_connect_api::{ConnectControlAsk, drain_inbox};
#[cfg(target_arch = "wasm32")]
use crate::settings_troupe_connect_api::{
    ConnectApiError, parse_connect_response, push_inbox,
};
use crate::{Route, State};

const LAUNCH_EXPIRED: &str = "The chat launch timed out and was not started.";
const LAUNCH_EXPIRED_KEPT: &str = "The chat launch timed out and was not started. Your prompt was kept.";
const LAUNCH_NO_AGENT: &str = "Configure an agent on this computer to start the chat.";
const LAUNCH_NO_PROJECT: &str = "Select a GitHub repository or open a folder on this computer first.";

/// The text a launch's prompt showed (`displayPromptText ?? promptText`).
fn send_display_text(send: &ui::composer::Send) -> String {
    match send {
        ui::composer::Send::Text { text } => text.clone(),
        ui::composer::Send::Blocks { wire, display } => {
            ui::composer::send::display_token_text(display.as_deref().unwrap_or(wire))
        }
    }
}

impl State {
    /// True target computer id only when the user picked a fleet computer different from this window's.
    pub(crate) fn resolve_different_target_host_id(&self) -> Option<String> {
        let target = self
            .troupe_connect
            .model
            .composer_target_host_id
            .as_deref()?
            .trim();
        if target.is_empty() {
            return None;
        }
        let current = self
            .remote_host
            .as_ref()
            .map(|h| h.id.as_str())
            .or_else(|| {
                self.troupe_connect
                    .model
                    .host_status
                    .as_ref()
                    .map(|h| h.host_id.as_str())
            });
        (current != Some(target)).then(|| target.to_owned())
    }

    /// Whether this window's route forwards plaintext workspace HTTP (React's `E2EE_ONLY`
    /// guard). Off a Connect relay it does. On one, the fleet list decides when it lists the
    /// computer; when it does not yet (a saved relay host right after start), the route is
    /// asked with a bare `/health` before workspace HTTP goes (`host_plaintext`).
    pub(crate) fn relay_plaintext_http(&self) -> crate::host_plaintext::PlaintextHttp {
        use crate::host_plaintext::PlaintextHttp;
        let Some(saved) = &self.remote_host else {
            return PlaintextHttp::Allowed;
        };
        let server = self.server.trim_end_matches('/');
        let on_relay = saved.routes.iter().any(|r| {
            r.kind == troupe_protocol::ws::RouteKind::Relay
                && model::remote::route_endpoint_base(r, &saved.id)
                    .is_some_and(|base| base.trim_end_matches('/') == server)
        });
        if !on_relay {
            return PlaintextHttp::Allowed;
        }
        match self.troupe_connect.model.fleet_hosts.iter().find(|h| h.host_id == saved.id) {
            Some(listed) if listed.e2ee_only => PlaintextHttp::Refused,
            Some(_) => PlaintextHttp::Allowed,
            None => PlaintextHttp::Unknown,
        }
    }

    /// The window talks to a computer the fleet lists as E2EE-only through its Connect relay.
    #[cfg(test)]
    pub(crate) fn relay_refuses_plaintext(&self) -> bool {
        self.relay_plaintext_http() == crate::host_plaintext::PlaintextHttp::Refused
    }

    pub(crate) fn troupe_connect_device_auth(&mut self) -> client::DeviceAuth {
        if let Some(device) = self
            .first_run
            .config
            .as_ref()
            .and_then(|c| c.device.clone())
            .or_else(|| self.troupe_connect.remote_device_auth.clone())
        {
            self.troupe_connect.remote_device_auth = Some(device.clone());
            return device;
        }
        #[cfg(target_arch = "wasm32")]
        let device = client::DeviceAuth::new(client::browser_device::BrowserDeviceStore::new());
        #[cfg(not(target_arch = "wasm32"))]
        let device = match crate::remote_hosts::config_dir() {
            Some(dir) => client::DeviceAuth::new(std::sync::Arc::new(
                client::device::native_file::FileDeviceStore::new(&dir),
            )),
            None => client::DeviceAuth::new(std::sync::Arc::new(
                client::device::MemoryDeviceStore::new(),
            )),
        };
        self.troupe_connect.remote_device_auth = Some(device.clone());
        device
    }

    pub(crate) fn troupe_connect_mint_host_grant(
        &mut self,
        seq: u64,
        host_id: &str,
        record: client::device::DeviceKeyRecord,
    ) {
        let Some(session) = self.troupe_connect.model.session.clone() else {
            self.troupe_connect.model.error =
                Some("Sign in to Troupe Connect first to open this computer.".into());
            self.toast_error(
                "Sign in required",
                "Sign in to Troupe Connect first to open this computer.",
            );
            self.troupe_connect.cross_host_intent = None;
            return;
        };
        let base = normalize_connect_url(&session.connect_url);
        let url = format!("{base}/v1/grants");
        let now_ms = crate::ids::now_ms() as u64;
        let nonce = crate::ids::uuid();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dpop = match client::e2ee::sign_connect_dpop_header(
                &record,
                "POST",
                "/v1/grants",
                now_ms,
                &nonce,
            ) {
                Ok(header) => header,
                Err(err) => {
                    log::warn!("[troupe-connect] failed to sign DPoP grant proof: {err:?}");
                    self.toast_error("Failed to sign device grant request", "");
                    self.troupe_connect.cross_host_intent = None;
                    return;
                }
            };
            let headers = vec![
                (
                    "Authorization".to_owned(),
                    format!("Bearer {}", session.session_token),
                ),
                ("X-Troupe-Dpop".to_owned(), dpop),
            ];
            self.troupe_connect_control_send(
                ConnectControlAsk::MintHostGrant {
                    seq,
                    host_id: host_id.to_owned(),
                },
                Method::Post,
                url,
                headers,
                Some(json!({ "hostId": host_id })),
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            let inbox = self.troupe_connect.inbox.clone();
            let wake = self.waker.clone();
            let host_id_owned = host_id.to_owned();
            let bearer = format!("Bearer {}", session.session_token);
            let ask = ConnectControlAsk::MintHostGrant {
                seq,
                host_id: host_id_owned.clone(),
            };
            wasm_bindgen_futures::spawn_local(async move {
                let dpop = match client::e2ee::sign_connect_dpop_header_browser(
                    &record,
                    "POST",
                    "/v1/grants",
                    now_ms,
                    &nonce,
                )
                .await
                {
                    Ok(header) => header,
                    Err(err) => {
                        push_inbox(
                            &inbox,
                            wake.as_ref(),
                            (
                                ask,
                                Err(ConnectApiError {
                                    status: 0,
                                    code: None,
                                    message: format!(
                                        "device key could not sign grant request ({err:?})"
                                    ),
                                    details: None,
                                }),
                            ),
                        );
                        return;
                    }
                };
                let headers = vec![
                    ("Authorization".to_owned(), bearer),
                    ("X-Troupe-Dpop".to_owned(), dpop),
                ];
                let body = json!({ "hostId": host_id_owned }).to_string();
                let outcome =
                    match client::web::http_send_raw(&url, Method::Post, &headers, Some(&body))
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

    pub(crate) fn troupe_connect_switch_to_host(&mut self, host_id: &str) {
        let now_ms = crate::ids::now_ms() as u64;
        self.troupe_connect
            .model
            .sync_fleet_into_saved_hosts(&mut self.remote_hosts, now_ms);
        // Fleet sync only upserts, so persisting each host covers native (whole file)
        // and web (per-host IndexedDB rows).
        for host in self.remote_hosts.hosts() {
            crate::remote_hosts::save_host(&self.remote_hosts, &host);
        }

        if self.troupe_connect.orig_local_config.is_none()
            && self
                .first_run
                .config
                .as_ref()
                .is_some_and(|c| c.host_local.is_some())
        {
            self.troupe_connect.orig_local_config = self.first_run.config.clone();
            self.troupe_connect.orig_local_host_id = self
                .troupe_connect
                .model
                .host_status
                .as_ref()
                .map(|h| h.host_id.clone());
        }

        if self.troupe_connect.orig_local_host_id.as_deref() == Some(host_id)
            && let Some(local_cfg) = self.troupe_connect.orig_local_config.clone()
        {
            self.troupe_connect.switch_seq += 1;
            self.overlays.close(crate::settings_view::APP);
            self.route = Route::Workspace;
            self.reset_for_host_switch();
            self.server = local_cfg.base_url.clone();
            self.remote_host = None;
            self.first_run.config = Some(local_cfg.clone());
            if let Some(wake) = self.waker.clone() {
                self.terms.host = Some(crate::term_host::TermHost::connect(
                    local_cfg.clone(),
                    wake.clone(),
                ));
                let race = self.route_race_config(&local_cfg);
                self.connect(crate::Host::connect_with_race(local_cfg, wake, race));
            }
            return;
        }

        let Some(saved) = self.remote_hosts.get(host_id, now_ms) else {
            self.toast_error(
                "Computer unavailable",
                "Refresh Troupe Connect and try opening the computer again.",
            );
            self.troupe_connect.cross_host_intent = None;
            return;
        };

        self.troupe_connect.switch_seq += 1;
        let seq = self.troupe_connect.switch_seq;
        let device = self.troupe_connect_device_auth();
        if device.can_authenticate_route(host_id) {
            self.troupe_connect_finish_host_switch(host_id, device);
            return;
        }

        let spki = (!saved.public_spki.is_empty()).then_some(saved.public_spki.as_str());
        let record = match device.ensure_key_record(host_id, spki) {
            Ok(record) => record,
            Err(err) => {
                log::warn!(
                    "[troupe-connect] could not initialize device key for {host_id}: {err:?}"
                );
                self.toast_error("Failed to prepare device key", "");
                self.troupe_connect.cross_host_intent = None;
                return;
            }
        };
        self.troupe_connect_mint_host_grant(seq, host_id, record);
    }

    pub(crate) fn troupe_connect_finish_host_switch(
        &mut self,
        host_id: &str,
        device: client::DeviceAuth,
    ) {
        let now_ms = crate::ids::now_ms() as u64;
        let Some(saved) = self.remote_hosts.get(host_id, now_ms) else {
            self.toast_error("Computer unavailable", "");
            self.troupe_connect.cross_host_intent = None;
            return;
        };
        let page_proto = crate::remote_hosts::page_protocol();
        let last_ok =
            model::remote::last_successful_route_url(&saved, self.remote_epoch.current());
        let planned =
            model::remote::plan_route_race(&saved.routes, page_proto.as_deref(), last_ok.as_deref());
        let chosen_route = planned
            .candidates
            .first()
            .map(|c| &c.route)
            .or_else(|| saved.routes.first());
        let Some(base_url) = chosen_route.and_then(|r| {
            model::remote::route_endpoint_base(r, host_id).or_else(|| Some(r.url.clone()))
        }) else {
            self.toast_error("Computer has no reachable routes", "");
            self.troupe_connect.cross_host_intent = None;
            return;
        };

        self.overlays.close(crate::settings_view::APP);
        self.route = Route::Workspace;
        self.reset_for_host_switch();
        self.server = base_url.clone();
        self.remote_host = Some(saved);
        let device_id = self
            .first_run
            .config
            .as_ref()
            .map_or_else(|| self.device_id.clone(), |c| c.device_id.clone());
        let config = client::Config {
            base_url,
            token: None,
            device_id,
            client_instance_id: crate::ids::uuid(),
            seed: crate::seed(),
            host_local: None,
            device: Some(device),
        };
        self.first_run.config = Some(config.clone());
        if let Some(wake) = self.waker.clone() {
            self.terms.host = Some(crate::term_host::TermHost::connect(
                config.clone(),
                wake.clone(),
            ));
            let race = self.route_race_config_for(Some(host_id), &config);
            self.connect(crate::Host::connect_with_race(config, wake, race));
        }
    }

    fn reset_for_host_switch(&mut self) {
        self.cancel_launch("host-switch");
        self.projects = Default::default();
        self.chats = Default::default();
        self.workspace =
            ui::workspace::Workspace::new(Box::new(ui::workspace::Uuids::new(crate::seed())));
        self.composer.agents.clear();
        self.composer.agents_read = false;
        self.composer.picked = None;
        self.composer.picked_read = false;
        self.troupe_connect.local_host_repos.clear();
        self.troupe_connect.model.host_status = None;
        self.troupe_connect.model.merge_github_repos(
            self.troupe_connect.remote_connect_repos.clone(),
            &self.troupe_connect.local_host_repos,
        );
        self.sync = Default::default();
    }

    pub(crate) fn troupe_connect_begin_repo_prep(
        &mut self,
        seq: u64,
        repo_full_name: &str,
        base_branch: Option<&str>,
        make_worktree: bool,
        worktree_base: Option<String>,
        composer_repo: Option<ConnectRemoteRepo>,
    ) {
        self.troupe_connect.pending_repo_prep = Some(PendingRepoPrep {
            seq,
            repo_full_name: repo_full_name.to_owned(),
            base_branch: base_branch.map(str::to_owned),
            make_worktree,
            worktree_base,
            composer_repo,
        });
        if let Some(session) = self.troupe_connect.model.session.clone() {
            let base = normalize_connect_url(&session.connect_url);
            let auth = vec![(
                "Authorization".to_owned(),
                format!("Bearer {}", session.session_token),
            )];
            self.troupe_connect_control_send(
                ConnectControlAsk::MintRepoToken {
                    seq,
                    repo_full_name: repo_full_name.to_owned(),
                    base_branch: base_branch.map(str::to_owned),
                },
                Method::Post,
                format!("{base}/v1/github/repo-token"),
                auth,
                Some(json!({ "repoFullName": repo_full_name })),
            );
            return;
        }
        self.troupe_connect_send_ensure_repo(seq, repo_full_name, base_branch, None);
    }

    pub(crate) fn troupe_connect_send_ensure_repo(
        &mut self,
        seq: u64,
        repo_full_name: &str,
        base_branch: Option<&str>,
        ephemeral_clone_token: Option<&str>,
    ) {
        let mut body = json!({
            "repoFullName": repo_full_name,
            "baseBranch": base_branch,
            "createWorktree": false,
        });
        if let Some(token) = ephemeral_clone_token.filter(|t| !t.is_empty()) {
            body["ephemeralCloneToken"] = json!(token);
        }
        self.troupe_connect_send(
            ConnectFetch::EnsureRepoLaunch { seq },
            HttpRequest {
                method: Method::Post,
                path: "/projects/ensure-repo".into(),
                body: Some(body),
                command_id: None,
            },
        );
    }

    /// The repository could not be downloaded: nothing opened, so the launch ends with the
    /// composer's text and attachments untouched, and its target repo picked again.
    pub(crate) fn troupe_connect_repo_prep_failed(&mut self, prep: PendingRepoPrep) {
        self.launch_ended();
        if let Some(repo) = prep.composer_repo
            && self.troupe_connect.model.composer_target_repo.is_none()
        {
            self.troupe_connect.model.composer_target_repo = Some(repo);
        }
    }

    pub(crate) fn troupe_connect_clear_pending_launch(&mut self) {
        self.troupe_connect.pending_repo_prep = None;
        self.troupe_connect.waiting_workspace_launch = None;
        self.troupe_connect.launch_source_project_id = None;
    }

    /// Resume a repo-prepared or cross-computer launch as soon as its target project is listed
    /// and its workspace tree + agent pick are active (`launcher_ready`).
    pub(crate) fn troupe_connect_check_waiting_launch(&mut self) {
        let Some(waiting) = self.troupe_connect.waiting_workspace_launch.clone() else {
            return;
        };
        if waiting.seq != self.composer.launch_seq || self.composer.launching.is_none() {
            self.troupe_connect.waiting_workspace_launch = None;
            return;
        }
        if !self
            .projects
            .store
            .projects
            .iter()
            .any(|p| p.id == waiting.project_id)
        {
            self.sync.select_when_listed = Some(waiting.project_id);
            return;
        }
        if self.active_project().map(|p| p.id.as_str()) != Some(waiting.project_id.as_str()) {
            self.select_project(&waiting.project_id);
        }
        if !self.launcher_ready(&waiting.project_id) {
            return;
        }
        self.troupe_connect.waiting_workspace_launch = None;
        let mut is_replacement = false;
        if let Some(launch) = self.composer.launching.as_mut() {
            is_replacement = launch.replaces.is_some();
            if launch.pane.is_none() && !is_replacement {
                launch.pane = Some(
                    self.workspace
                        .launcher_pane()
                        .map_or_else(|| self.workspace.tree().active_pane_id.clone(), str::to_owned),
                );
            }
        }
        if waiting.make_worktree {
            let base = waiting
                .worktree_base
                .or_else(|| {
                    self.worktrees
                        .picks
                        .get(&waiting.project_id)
                        .and_then(|p| p.info.as_ref())
                        .filter(|i| !i.is_detached)
                        .map(|i| i.default_base.clone())
                })
                .unwrap_or_else(|| "HEAD".to_owned());
            self.begin_launch_worktree(&waiting.project_path, &base, None);
            return;
        }
        if !is_replacement && self.try_claim_warm_for_active_launch() {
            return;
        }
        self.launch_spawn();
    }

    pub(crate) fn troupe_connect_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        if let Some(url) = self.troupe_connect.pending_open_url.take() {
            changed = true;
            if let Err(err) = tx.open_url(&url) {
                log::warn!("[troupe-connect] failed to open GitHub OAuth sign-in URL in system browser");
                self.troupe_connect.oauth_poll = None;
                self.troupe_connect.model.error =
                    Some(format!("Failed to open browser for GitHub sign-in: {err}"));
            }
        }
        let replies = drain_inbox(&self.troupe_connect.inbox);
        if !replies.is_empty() {
            changed = true;
            for (ask, outcome) in replies {
                self.troupe_connect_control_replied(ask, outcome);
            }
        }
        let next_oauth = self.troupe_connect_poll_oauth_tick(now);
        let (intent_changed, next_intent) = self.troupe_connect_cross_host_tick(now);
        changed |= intent_changed;
        self.troupe_connect_check_waiting_launch();
        let next = match (next_oauth, next_intent) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        (changed, next)
    }

    /// `resolveLaunchProject`: where a received cross-computer launch runs. The active project
    /// when it has a folder, else the first project with one; id and path from that project.
    pub(crate) fn resolve_launch_project(&self) -> Option<(String, String)> {
        let has_folder = |p: &&model::projects::Project| p.path.as_deref().is_some_and(|d| !d.is_empty());
        self.active_project()
            .filter(has_folder)
            .or_else(|| self.projects.store.projects.iter().find(has_folder))
            .map(|p| (p.id.clone(), p.path.clone().unwrap_or_default()))
    }

    /// Where an aborted cross-computer launch's prompt goes back: the project it launched in,
    /// or, for a repository whose project never resolved, no project (the quick chat
    /// launcher), never the unrelated fallback project.
    pub(crate) fn troupe_connect_intent_restore_project(&self, repo_targeted: bool) -> Option<String> {
        if repo_targeted {
            return None;
        }
        self.resolve_launch_project().map(|(id, _)| id)
    }

    /// `restorePromptOnAbort`: a cross-computer launch that opened nothing puts its prompt back
    /// in a launcher on this computer, `project`'s or else the quick chat's. The display tokens
    /// carry its attached context pills too. False when nothing was put back: the prompt was
    /// empty, or that launcher already holds text of its own.
    pub(crate) fn troupe_connect_restore_intent_prompt(
        &mut self,
        send: &ui::composer::Send,
        project: Option<String>,
    ) -> bool {
        let text = send_display_text(send);
        if text.trim().is_empty() {
            return false;
        }
        match project.as_deref() {
            Some(project) => self.open_new_chat(Some(project), None, "connect-launch-restore"),
            None => self.open_new_quick_chat("connect-launch-restore"),
        }
        let host = crate::composer::Host::Launcher(project.unwrap_or_else(|| QUICK.to_owned()));
        let restored = self.restore_saved_text(&host, text.trim());
        if restored {
            log::info!("[troupe-connect] restored the prompt of a cross-computer launch that did not start");
        } else {
            log::warn!("[troupe-connect] could not restore a cross-computer launch prompt: the launcher has text");
        }
        restored
    }

    /// The prompt of the current launch when a cross-computer intent started it, with the
    /// project it goes back to: if the launch ends without a chat, it goes back to a launcher
    /// here.
    pub(crate) fn troupe_connect_take_intent_launch_send(
        &mut self,
    ) -> Option<(ui::composer::Send, Option<String>)> {
        let seq = self.troupe_connect.intent_launch_seq.take()?;
        let repo_pending = std::mem::take(&mut self.troupe_connect.intent_launch_repo_pending);
        if seq != self.composer.launch_seq {
            return None;
        }
        let launch = self.composer.launching.as_ref()?;
        let project = if repo_pending {
            None
        } else if launch.project_id.is_empty() {
            self.troupe_connect_intent_restore_project(false)
        } else {
            Some(launch.project_id.clone())
        };
        Some((launch.send.clone(), project))
    }

    pub(crate) fn troupe_connect_cross_host_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let Some(intent) = self.troupe_connect.cross_host_intent.clone() else {
            return (false, None);
        };
        if now >= intent.expires_at {
            self.troupe_connect.cross_host_intent = None;
            log::warn!("[troupe-connect] cross-computer launch expired before the computer was ready");
            let project = self.troupe_connect_intent_restore_project(intent.repo.is_some());
            let kept = self.troupe_connect_restore_intent_prompt(&intent.send, project);
            self.toast_error(if kept { LAUNCH_EXPIRED_KEPT } else { LAUNCH_EXPIRED }, "");
            return (true, None);
        }
        let on_dest = self
            .remote_host
            .as_ref()
            .is_some_and(|h| h.id == intent.target_host_id)
            || (self.remote_host.is_none()
                && self.troupe_connect.orig_local_host_id.as_deref()
                    == Some(intent.target_host_id.as_str()));
        let ready = on_dest
            && self.status == client::link::Status::Live
            && self.projects.store.is_loaded
            && self.composer.agents_read
            && self.composer.picked_read
            && self.composer.launching.is_none();
        if !ready {
            return (false, Some(intent.expires_at));
        }
        let Some(intent) = self.troupe_connect.cross_host_intent.take() else {
            return (false, None);
        };
        let agents = &self.composer.agents;
        let chosen = intent
            .preferred_agent_id
            .as_deref()
            .and_then(|id| agents.iter().find(|a| a.id == id))
            .or_else(|| {
                intent.preferred_agent_name.as_deref().and_then(|name| {
                    agents.iter().find(|a| a.name.eq_ignore_ascii_case(name))
                })
            })
            .or_else(|| {
                self.composer
                    .picked
                    .as_deref()
                    .and_then(|id| agents.iter().find(|a| a.id == id))
            })
            .or_else(|| agents.first())
            .map(|a| (a.id.clone(), crate::launch::spawn_config(&a.raw)));
        let Some((config_id, config)) = chosen else {
            log::warn!("[troupe-connect] cross-computer launch found no agent on this computer");
            let project = self.troupe_connect_intent_restore_project(intent.repo.is_some());
            self.troupe_connect_restore_intent_prompt(&intent.send, project);
            self.toast_error(LAUNCH_NO_AGENT, "");
            return (true, None);
        };

        let project = self.resolve_launch_project();
        if intent.repo.is_none() && project.is_none() {
            log::warn!("[troupe-connect] cross-computer launch has no repo and no project folder here");
            let project = self.troupe_connect_intent_restore_project(false);
            self.troupe_connect_restore_intent_prompt(&intent.send, project);
            self.toast_error(LAUNCH_NO_PROJECT, "");
            return (true, None);
        }
        self.composer.launch_seq += 1;
        let seq = self.composer.launch_seq;
        self.troupe_connect.intent_launch_seq = Some(seq);
        self.troupe_connect.intent_launch_repo_pending = intent.repo.is_some();
        self.troupe_connect.launch_source_project_id = None;
        if let Some(repo) = intent.repo {
            let fallback_proj = project.map_or_else(String::new, |(id, _)| id);
            self.composer.launching = Some(crate::launch::Launch {
                project_id: fallback_proj.clone(),
                config_id,
                cwd: String::new(),
                send: intent.send,
                pane: None,
                spawn: json!({ "config": config, "projectId": fallback_proj }),
                worktree_progress: None,
                worktree: None,
                handoff: None,
                replaces: None,
            });
            self.troupe_connect_begin_repo_prep(
                seq,
                &repo.full_name,
                Some(&repo.default_branch),
                intent.make_worktree,
                intent.base_branch,
                None,
            );
            return (true, None);
        }

        let Some((proj_id, proj_path)) = project else {
            return (true, None);
        };
        self.composer.launching = Some(crate::launch::Launch {
            project_id: proj_id.clone(),
            config_id,
            cwd: proj_path.clone(),
            send: intent.send,
            pane: None,
            spawn: json!({ "config": config, "projectId": proj_id }),
            worktree_progress: None,
            worktree: None,
            handoff: None,
            replaces: None,
        });
        self.troupe_connect.waiting_workspace_launch = Some(WaitingWorkspaceLaunch {
            seq,
            project_id: proj_id,
            project_path: proj_path,
            make_worktree: intent.make_worktree,
            worktree_base: intent.base_branch,
        });
        self.troupe_connect_check_waiting_launch();
        (true, None)
    }
}
