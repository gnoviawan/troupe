//! Troupe Connect cross-computer host switching, DPoP `POST /v1/grants` enrollment,
//! GitHub repository preparation (`POST /v1/github/repo-token` + `POST /projects/ensure-repo`),
//! and deferred workspace launch resumption (`#2386`).

use client::http::{HttpRequest, Method};
use model::connect::{ConnectRemoteRepo, normalize_connect_url};
use rune::Tx;
use serde_json::json;

use crate::settings_troupe_connect::{
    ConnectFetch, PendingRepoPrep, WaitingWorkspaceLaunch,
};
use crate::settings_troupe_connect_api::{ConnectControlAsk, drain_inbox};
use crate::settings_troupe_connect_restore::{expired_launch_message, intent_had_context};
#[cfg(target_arch = "wasm32")]
use crate::settings_troupe_connect_api::{
    ConnectApiError, parse_connect_response, push_inbox,
};
use crate::{Route, State};

const LAUNCH_NOT_READY: &str = "The chat launch timed out and was not started.";
const LAUNCH_NO_AGENT: &str = "Configure an agent on this computer to start the chat.";
const LAUNCH_NO_PROJECT: &str = "Select a GitHub repository or open a folder on this computer first.";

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
            .session.remote_host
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
    /// guard). Off a Connect relay it does. On one, a computer the fleet lists as E2EE-only
    /// refuses it; any other relay computer is asked with a bare `/health` before workspace
    /// HTTP goes, and that answer lapses after `ALLOWED_TTL_MS` (`host_plaintext`). A fleet
    /// listing alone is never lasting evidence of admission: the owner can turn E2EE-only on.
    pub(crate) fn relay_plaintext_http(&self) -> crate::host_plaintext::PlaintextHttp {
        use crate::host_plaintext::PlaintextHttp;
        if !self.on_connect_relay() {
            return PlaintextHttp::Allowed;
        }
        let Some(saved) = &self.session.remote_host else {
            return PlaintextHttp::Allowed;
        };
        match self.troupe_connect.model.fleet_hosts.iter().find(|h| h.host_id == saved.id) {
            Some(listed) if listed.e2ee_only => PlaintextHttp::Refused,
            _ => PlaintextHttp::Unknown,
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
            self.troupe_connect_abort_switch("the switch failed");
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
                    self.troupe_connect_abort_switch("the switch failed");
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
                    generation: self.troupe_connect.model.sign_in_generation,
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
                generation: self.troupe_connect.model.sign_in_generation,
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
        let this_host_id = self.this_desktop_host_id();
        self.troupe_connect.model.sync_fleet_into_saved_hosts(
            &mut self.remote_hosts,
            now_ms,
            this_host_id.as_deref(),
        );
        // Fleet sync only upserts, so persisting each host covers native (whole file)
        // and web (per-host IndexedDB rows).
        for host in self.remote_hosts.hosts() {
            crate::remote_hosts::save_host(&self.remote_hosts, &host);
        }

        // The account lists this computer too, but its own app has no saved record to reach it by.
        if this_host_id.as_deref() == Some(host_id)
            && self.open_computer(model::remote_cache::LOCAL_HOST_ID)
        {
            // A grant still on its way must not take the window to the other computer.
            self.troupe_connect.switch_seq += 1;
            return;
        }

        if self.troupe_connect.orig_local_config.is_none()
            && self
                .first_run
                .config
                .as_ref()
                .is_some_and(|c| c.host_local.is_some())
        {
            self.troupe_connect.orig_local_config = self.first_run.config.clone();
            // A browser has no desktop id; its host's live status is the one to come back to.
            self.troupe_connect.orig_local_host_id = this_host_id
                .or_else(|| self.troupe_connect.model.host_status.as_ref().map(|h| h.host_id.clone()));
        }

        if self.troupe_connect.orig_local_host_id.as_deref() == Some(host_id)
            && let Some(local_cfg) = self.troupe_connect.orig_local_config.clone()
        {
            self.troupe_connect.switch_seq += 1;
            self.overlays.close(crate::settings_view::APP);
            self.route = Route::Workspace;
            self.reset_for_host_switch();
            self.session.server = local_cfg.base_url.clone();
            self.session.remote_host = None;
            self.first_run.config = Some(local_cfg.clone());
            if let Some(wake) = self.waker.clone() {
                self.session.terms.host = Some(crate::term_host::TermHost::connect(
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
            self.troupe_connect_abort_switch("the switch failed");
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
                self.troupe_connect_abort_switch("the switch failed");
                return;
            }
        };
        self.troupe_connect_mint_host_grant(seq, host_id, record);
    }

    /// Where a switch to `host_id` connects: the URL, and the saved host whose routes the
    /// route racer may try (`None`: no race, this one URL only).
    pub(crate) fn troupe_connect_switch_target(&self, host_id: &str) -> Option<SwitchTarget> {
        // A page served by host X talks to X over the page origin. Its saved routes (the relay,
        // the managed tunnel) would ride a detour to the server this page already is.
        if self.first_run_is_direct() && self.first_run.health_host_id.as_deref() == Some(host_id) {
            let base_url = self.first_run.config.as_ref()?.base_url.clone();
            return Some(SwitchTarget { base_url, remote_host: None });
        }
        let now_ms = crate::ids::now_ms() as u64;
        let saved = self.remote_hosts.get(host_id, now_ms)?;
        let page_proto = crate::remote_hosts::page_protocol();
        let last_ok =
            model::remote::last_successful_route_url(&saved, self.session.remote_epoch.current());
        let planned =
            model::remote::plan_route_race(&saved.routes, page_proto.as_deref(), last_ok.as_deref());
        let chosen_route = planned
            .candidates
            .first()
            .map(|c| &c.route)
            .or_else(|| saved.routes.first());
        let base_url = chosen_route.and_then(|r| {
            model::remote::route_endpoint_base(r, host_id).or_else(|| Some(r.url.clone()))
        })?;
        Some(SwitchTarget { base_url, remote_host: Some(saved) })
    }

    pub(crate) fn troupe_connect_finish_host_switch(
        &mut self,
        host_id: &str,
        device: client::DeviceAuth,
    ) {
        let Some(SwitchTarget { base_url, remote_host }) = self.troupe_connect_switch_target(host_id) else {
            let now_ms = crate::ids::now_ms() as u64;
            let why = if self.remote_hosts.get(host_id, now_ms).is_none() {
                "Computer unavailable"
            } else {
                "Computer has no reachable routes"
            };
            self.toast_error(why, "");
            self.troupe_connect_abort_switch("the switch failed");
            return;
        };
        if self.open_computer(host_id) {
            return;
        }
        if remote_host.is_none() {
            log::info!("[troupe-connect] {host_id} is this page's server; staying on the page origin, no route race");
        }

        self.overlays.close(crate::settings_view::APP);
        self.route = Route::Workspace;
        self.reset_for_host_switch();
        self.session.server = base_url.clone();
        let race_host = remote_host.as_ref().map(|h| h.id.clone());
        self.session.remote_host = remote_host;
        let device_id = self
            .first_run
            .config
            .as_ref()
            .map_or_else(|| self.session.device_id.clone(), |c| c.device_id.clone());
        let config = client::Config {
            base_url,
            token: None,
            device_id,
            client_instance_id: crate::ids::uuid(),
            seed: crate::seed(),
            expected_host_id: Some(host_id.to_owned()),
            host_local: None,
            device: Some(device),
        };
        self.first_run.config = Some(config.clone());
        if let Some(wake) = self.waker.clone() {
            self.session.terms.host = Some(crate::term_host::TermHost::connect(
                config.clone(),
                wake.clone(),
            ));
            let race = race_host.and_then(|id| self.route_race_config_for(Some(&id), &config));
            self.connect(crate::Host::connect_with_race(config, wake, race));
        }
    }

    pub(crate) fn reset_for_host_switch(&mut self) {
        self.cancel_launch("host-switch");
        self.end_opens_for_host_switch();
        self.first_run_leave_token_gate();
        self.session.projects = Default::default();
        self.session.chats = Default::default();
        self.session.workspace =
            ui::workspace::Workspace::new(Box::new(ui::workspace::Uuids::new(crate::seed())));
        self.session.composer.agents.clear();
        self.session.composer.agents_read = false;
        self.session.composer.picked = None;
        self.session.composer.picked_read = false;
        self.troupe_connect.local_host_repos.clear();
        self.troupe_connect.model.host_status = None;
        // The next computer's status seeds its own name and download folder.
        self.troupe_connect.workspace_edit = rune::TextEdit::new("");
        self.troupe_connect.name_edit = rune::TextEdit::new("");
        self.troupe_connect.model.merge_github_repos(
            self.troupe_connect.remote_connect_repos.clone(),
            &self.troupe_connect.local_host_repos,
        );
        self.session.sync = Default::default();
        // The sidebar layout's record, queued edits and read flags were the last host's: the
        // next host's first frame must not replay them (a same-host reconnect keeps them).
        self.session.sidebar = Default::default();
        self.unread_note_screens();
        self.device_approval_reset_for_host_switch();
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
                    computer: self.host_switcher.active_host_id.clone(),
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
        if waiting.seq != self.session.composer.launch_seq || self.session.composer.launching.is_none() {
            self.troupe_connect.waiting_workspace_launch = None;
            return;
        }
        if self.now >= waiting.deadline {
            log::warn!("[troupe-connect] the launch's project never became ready; ending it");
            self.troupe_connect.waiting_workspace_launch = None;
            if self.session.sync.select_when_listed.as_deref() == Some(waiting.project_id.as_str()) {
                self.session.sync.select_when_listed = None;
            }
            self.launch_ended_saying(Some(LAUNCH_NOT_READY));
            return;
        }
        if !self
            .session.projects
            .store
            .projects
            .iter()
            .any(|p| p.id == waiting.project_id)
        {
            self.session.sync.select_when_listed = Some(waiting.project_id);
            return;
        }
        if self.active_project().map(|p| p.id.as_str()) != Some(waiting.project_id.as_str()) {
            self.select_project(&waiting.project_id);
            // Activating a parked workspace runs this check again; if that run took the wait,
            // the launch already went on there.
            if self.troupe_connect.waiting_workspace_launch.as_ref().map(|w| w.seq) != Some(waiting.seq) {
                return;
            }
        }
        if !self.launcher_ready(&waiting.project_id) {
            return;
        }
        self.troupe_connect.waiting_workspace_launch = None;
        let mut is_replacement = false;
        if let Some(launch) = self.session.composer.launching.as_mut() {
            is_replacement = launch.replaces.is_some();
            if launch.pane.is_none() && !is_replacement {
                launch.pane = Some(
                    self.session.workspace
                        .launcher_pane()
                        .map_or_else(|| self.session.workspace.tree().active_pane_id.clone(), str::to_owned),
                );
            }
        }
        if waiting.make_worktree {
            let base = waiting
                .worktree_base
                .or_else(|| {
                    self.session.worktrees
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

    /// Open the GitHub sign-in start URL. Native: the system browser. Web: a new tab, which the
    /// browser blocks once the click's activation is spent (the ticket came back from the
    /// network after it); then "Continue to GitHub" offers the URL for a tap, and the poll
    /// keeps running. Continue is offered only for a blocked tab: the Connect worker spends the
    /// start ticket on its first open, so reopening it after a tab reached GitHub would fail.
    fn troupe_connect_open_sign_in_url(&mut self, url: &str, tx: &mut Tx) {
        if cfg!(target_arch = "wasm32") {
            if !blocked_tab_detectable() {
                // Without `navigator.userActivation` a blocked open still reports success, which
                // would leave no tab and no Continue. Keep the unused ticket for a tap instead.
                log::info!("[troupe-connect] cannot detect a blocked tab; offering Continue to GitHub");
                self.troupe_connect.oauth_continue_url = Some(url.to_owned());
                return;
            }
            let pending = url.to_owned();
            let asked = tx.open_url_then(url, move |s: &mut State, result, _tx| {
                if result.is_err() && s.troupe_connect.oauth_poll.is_some() {
                    log::info!("[troupe-connect] sign-in tab blocked; offering Continue to GitHub");
                    s.troupe_connect.oauth_continue_url = Some(pending);
                }
            });
            if asked.is_err() {
                self.troupe_connect.oauth_continue_url = Some(url.to_owned());
            }
            return;
        }
        if let Err(err) = tx.open_url(url) {
            log::warn!("[troupe-connect] failed to open GitHub OAuth sign-in URL in system browser");
            self.troupe_connect.oauth_poll = None;
            self.troupe_connect.model.error =
                Some(format!("Failed to open browser for GitHub sign-in: {err}"));
        }
    }

    /// "Continue to GitHub": open the blocked sign-in tab inside this tap's gesture.
    pub(crate) fn troupe_connect_continue_sign_in(&mut self, tx: &mut Tx) {
        // Taken at once: an opened tab spends the single-use start ticket, so a second tap could
        // only replay it. A reported failure puts it back.
        let Some(url) = self.troupe_connect.oauth_continue_url.take() else {
            return;
        };
        log::info!("[troupe-connect] Continue to GitHub pressed");
        let pending = url.clone();
        let asked = tx.open_url_then(&url, move |s: &mut State, result, _tx| {
            if result.is_err() && s.troupe_connect.oauth_poll.is_some() {
                log::warn!("[troupe-connect] Continue to GitHub could not open the sign-in tab");
                s.troupe_connect.oauth_continue_url = Some(pending);
            }
        });
        if let Err(err) = asked {
            log::warn!("[troupe-connect] Continue to GitHub could not open the sign-in tab");
            self.troupe_connect.oauth_continue_url = Some(url);
            self.troupe_connect.model.error = Some(format!("Failed to open browser for GitHub sign-in: {err}"));
        }
    }

    pub(crate) fn troupe_connect_tick(&mut self, now: f64, tx: &mut Tx) -> (bool, Option<f64>) {
        let mut changed = false;
        if let Some(url) = self.troupe_connect.pending_open_url.take() {
            changed = true;
            self.troupe_connect_open_sign_in_url(&url, tx);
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
        if let Some(text) = self.troupe_connect.pending_copy.take() {
            changed = true;
            log::info!("[troupe-connect] copied an unsaved launch prompt to the clipboard (Copy prompt)");
            tx.copy(text);
        }
        let next_wait = self.troupe_connect.waiting_workspace_launch.as_ref().map(|w| w.deadline);
        let next_token_fleet = self.first_run_token_fleet_tick(now);
        let next = [next_oauth, next_intent, next_wait, next_token_fleet].into_iter().flatten().reduce(f64::min);
        (changed, next)
    }

    /// `resolveLaunchProject`: where a received cross-computer launch runs. The active project
    /// when it has a folder, else the first project with one; id and path from that project.
    pub(crate) fn resolve_launch_project(&self) -> Option<(String, String)> {
        let has_folder = |p: &&model::projects::Project| p.path.as_deref().is_some_and(|d| !d.is_empty());
        self.active_project()
            .filter(has_folder)
            .or_else(|| self.session.projects.store.projects.iter().find(has_folder))
            .map(|p| (p.id.clone(), p.path.clone().unwrap_or_default()))
    }

    pub(crate) fn troupe_connect_cross_host_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let Some(intent) = self.troupe_connect.cross_host_intent.clone() else {
            return (false, None);
        };
        if now >= intent.expires_at {
            self.troupe_connect.cross_host_intent = None;
            log::warn!("[troupe-connect] cross-computer launch expired before the computer was ready");
            // A browser's one `State` is the destination by now, not the computer the Send left.
            let kept = if self.host_switcher.is_desktop {
                self.troupe_connect_put_back(&intent)
            } else {
                let project = self.troupe_connect_intent_restore_project(intent.repo.is_some());
                let attachments = intent.source.as_ref().map(|s| s.attachments.clone()).unwrap_or_default();
                self.troupe_connect_restore_intent_prompt(&intent.send, project, attachments)
            };
            let message = expired_launch_message(&kept, intent_had_context(&intent));
            self.troupe_connect_abort_toast(&message, &kept, true);
            return (true, None);
        }
        let on_dest = self
            .session.remote_host
            .as_ref()
            .is_some_and(|h| h.id == intent.target_host_id)
            || (self.session.remote_host.is_none()
                && self.troupe_connect.orig_local_host_id.as_deref()
                    == Some(intent.target_host_id.as_str()));
        let ready = on_dest
            && self.session.status == client::link::Status::Live
            && self.session.projects.store.is_loaded
            && self.session.composer.agents_read
            && self.session.composer.picked_read
            && self.session.composer.launching.is_none();
        if !ready {
            return (false, Some(intent.expires_at));
        }
        let Some(intent) = self.troupe_connect.cross_host_intent.take() else {
            return (false, None);
        };
        let agents = &self.session.composer.agents;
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
                self.session.composer
                    .picked
                    .as_deref()
                    .and_then(|id| agents.iter().find(|a| a.id == id))
            })
            .or_else(|| agents.first())
            .map(|a| (a.id.clone(), crate::launch::spawn_config(&a.raw)));
        let Some((config_id, config)) = chosen else {
            log::warn!("[troupe-connect] cross-computer launch found no agent on this computer");
            let project = self.troupe_connect_intent_restore_project(intent.repo.is_some());
            let attachments = intent.source.map(|s| s.attachments).unwrap_or_default();
            let kept = self.troupe_connect_restore_intent_prompt(&intent.send, project, attachments);
            self.troupe_connect_abort_toast(LAUNCH_NO_AGENT, &kept, false);
            return (true, None);
        };

        let project = self.resolve_launch_project();
        if intent.repo.is_none() && project.is_none() {
            log::warn!("[troupe-connect] cross-computer launch has no repo and no project folder here");
            let project = self.troupe_connect_intent_restore_project(false);
            let attachments = intent.source.map(|s| s.attachments).unwrap_or_default();
            let kept = self.troupe_connect_restore_intent_prompt(&intent.send, project, attachments);
            self.troupe_connect_abort_toast(LAUNCH_NO_PROJECT, &kept, false);
            return (true, None);
        }
        // The chat opens in the tabs of its project, which these views cover.
        self.leave_ssh_workspace_if_open();
        self.leave_quick_view("cross-computer-launch");
        self.session.composer.launch_seq += 1;
        let seq = self.session.composer.launch_seq;
        self.troupe_connect.intent_launch_seq = Some(seq);
        self.troupe_connect.intent_launch_repo_pending = intent.repo.is_some();
        self.troupe_connect.intent_launch_attachments =
            intent.source.as_ref().map(|s| s.attachments.clone()).unwrap_or_default();
        self.troupe_connect.launch_source_project_id = None;
        if let Some(repo) = intent.repo {
            let fallback_proj = project.map_or_else(String::new, |(id, _)| id);
            self.session.composer.launching = Some(crate::launch::Launch {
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
        self.session.composer.launching = Some(crate::launch::Launch {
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
            deadline: self.now + crate::settings_troupe_connect::WORKSPACE_WAIT_S,
        });
        self.troupe_connect_check_waiting_launch();
        (true, None)
    }
}

/// Whether the browser can tell a blocked `window.open` from an opened one. Pinned Rune reports
/// success when `navigator.userActivation` is missing (older Safari), blocked or not.
#[cfg(target_arch = "wasm32")]
fn blocked_tab_detectable() -> bool {
    web_sys::window()
        .and_then(|w| js_sys::Reflect::has(&w.navigator(), &"userActivation".into()).ok())
        .unwrap_or(false)
}

#[cfg(not(target_arch = "wasm32"))]
fn blocked_tab_detectable() -> bool {
    true
}

/// Where a host switch connects (`troupe_connect_switch_target`).
#[derive(Clone, Debug)]
pub(crate) struct SwitchTarget {
    pub(crate) base_url: String,
    /// The saved host the session talks to remotely, whose routes are raced. `None` when the
    /// target is the page's own server: the page origin only.
    pub(crate) remote_host: Option<model::remote::SavedHost>,
}
