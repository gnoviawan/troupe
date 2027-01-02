//! Starting a chat from the launcher's composer (`AgentLauncher.launch`): take the warm
//! session the launcher prepared in the project folder (`claimPreparedChat`), or else spawn the
//! picked agent and create a session, then open its tab and send the draft through
//! `model::acp` as a chat's composer does.

use model::log_ids::redact_session_id;
use model::acp::Event;
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};
use ui::composer::Send;
use ui::composer::field;

use crate::State;
use crate::composer::Host;
use crate::new_chat::{QUICK, QuickView};
use crate::sync::Pending;

pub(crate) use crate::launch_holds::LaunchHold;

/// The request id of a Send's claim of the launcher's warm session (`claimPreparedChat`).
const LAUNCH_CLAIM: u64 = 0x4C43_0000_0000;

/// The launcher's placeholder while its chat starts.
pub(crate) const STARTING: &str = "Starting the chat…";
/// The launcher's placeholder while another launcher's chat starts: one launch runs at a time.
pub(crate) const STARTING_ELSEWHERE: &str = "Another chat is starting…";
/// What a Send says while a launch runs.
pub(crate) const STILL_STARTING: &str = "A chat is still starting";

/// A launch in flight: the draft's send, waiting for its session.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub project_id: String,
    /// The stored config's id: the new chat's chip names it before its history says.
    pub config_id: String,
    pub cwd: String,
    pub send: Send,
    /// The pane the launcher covered: the new chat's tab lands there.
    pub pane: Option<String>,
    /// The `spawn_agent` payload, sent once the checkout is ready.
    pub spawn: Value,
    /// The progress id of the worktree this launch made: its chat shows the card.
    pub worktree_progress: Option<String>,
    /// The worktree the chat runs in (New or Existing worktree): `session/new` links it.
    pub worktree: Option<LaunchWorktree>,
    /// A GitHub hand-off's own part (`runGithubHandoff`); None for the launcher's Send.
    pub handoff: Option<Box<crate::github_handoff::HandoffLaunch>>,
    /// The empty chat this launch starts again in its picked place (`sendFromChatStart`): the
    /// new chat takes its tab once it opens.
    pub replaces: Option<String>,
    /// The agent's saved picks at the launcher's Send; None takes them once the chat opens.
    pub saved: Option<SavedAtSend>,
}

/// A pick made after Send, in another chat of the agent, is not for the chat that was sent.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedAtSend {
    /// Still being read, with this many picks waiting for it.
    Queued(usize),
    /// The record; None when it could not be read and nothing was picked.
    Record(Option<Value>),
}

/// A launch's worktree, sent as `worktreePath` and `worktreeBranch` (`PrepareLaunchWorktreeResult`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchWorktree {
    pub path: String,
    pub branch: String,
}

impl Launch {
    /// A quick chat: no project, a folder the host mints.
    pub fn quick(&self) -> bool {
        self.project_id == QUICK
    }
}

impl State {
    pub(crate) fn launch_from(&mut self, host: &Host) {
        self.note_explicit_send(host);
        let Host::Launcher(project_id) = host else { return };
        if self.session.composer.launching.is_some() {
            // One launch at a time: say so instead of dropping the Send.
            log::info!("[launch] a Send waits: another launch runs");
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, STILL_STARTING, Some("Send again once it opens."));
            return;
        }
        let target_host_id = (project_id != QUICK)
            .then(|| self.resolve_different_target_host_id())
            .flatten();
        let target_repo = (project_id != QUICK)
            .then(|| self.troupe_connect.model.composer_target_repo.clone())
            .flatten();
        if target_host_id.is_none() {
            if target_repo.is_some() {
                if !self.session.composer.picked_read && !self.launcher_ready(project_id) {
                    return;
                }
            } else if !self.launcher_ready(project_id) {
                return;
            }
        }
        if !self.typed_skills_ready(host) {
            return;
        }
        let token_text = self.draft(host).map(|d| field::doc_of(&d.edit).display_text()).unwrap_or_default();
        if !self.skills_ready_for(host, &token_text) {
            return;
        }
        if self.launch_target_moved(host) {
            // The agent or checkout changed while a read the Send waited on was out (a canvas
            // layer or a mentioned chat): the user sends again with the new pick.
            log::info!("[launch] the launcher's agent or checkout changed while its Send waited; dropped");
            self.drop_send_reads(host);
            return;
        }
        // The canvas first: its reads keep their result, while taking the mentioned chats'
        // contexts uses them up, so they must not be taken for a send that still waits.
        if self.canvas_waiting(host, &token_text) {
            return;
        }
        let chats = match self.mention_contexts(host, &token_text) {
            crate::composer_mention_contexts::MentionContexts::Ready(chats) => chats,
            crate::composer_mention_contexts::MentionContexts::Waiting => return,
        };
        let Some(chats) = self.with_canvas_contexts(host, &token_text, chats) else { return };
        let has_local_file_attachment = self.draft(host).is_some_and(|d| {
            d.attachments
                .iter()
                .any(|a| matches!(a, ui::composer::Attachment::FileRef { .. }))
        });
        let Some(draft) = self.draft(host) else { return };
        let mut doc = field::doc_of(&draft.edit);
        self.opencode_doc(host, &mut doc);
        // A skill pill keeps only its name in the field: its path comes from the skills list.
        let skills = self.skill_paths(host);
        let attachments = match self.attachments_for_send(host, &draft.attachments) {
            Ok(attachments) => attachments,
            Err(why) => return self.toast_error(why, ""),
        };
        let send = match ui::composer::compose(&doc, &skills, chats.as_ref(), &attachments) {
            Ok(Some(send)) => send,
            Ok(None) => return,
            Err(e) => {
                self.toast_error(&e.to_string(), "");
                return;
            }
        };

        if let Some(dest_host_id) = target_host_id {
            if self.troupe_connect.cross_host_intent.is_some() {
                // Another Send is still on its way to a computer: it is not replaced.
                self.toast_error(crate::settings_troupe_connect::HANDOFF_PENDING, "");
                return;
            }
            if has_local_file_attachment || sends_block(&send, "resource_link") {
                self.toast_error(
                    "Remove local file attachments before switching computers",
                    "Inline images and pasted text snippets transfer across computers, but local file paths only exist on this computer.",
                );
                return;
            }
            let (preferred_agent_id, preferred_agent_name) = match self.shown_agent(host) {
                Some(agent) => (Some(agent.id.clone()), Some(agent.name.clone())),
                None => (None, None),
            };
            let (make_worktree, base_branch) = match &target_repo {
                Some(repo) => self.target_repo_checkout(project_id, repo),
                None => match self.launch_checkout(project_id) {
                    Ok(crate::worktree_launch::Checkout::New(base)) => (true, Some(base)),
                    _ => (false, None),
                },
            };
            let computer = self.host_switcher.active_host_id.clone();
            let draft = self.draft_mut(host);
            let source = crate::settings_troupe_connect::SourceDraft {
                computer,
                host: host.clone(),
                edit: draft.edit.clone(),
                attachments: draft.attachments.clone(),
            };
            draft.edit.clear();
            draft.attachments.clear();
            self.troupe_connect.model.composer_target_host_id = None;
            self.troupe_connect.model.composer_target_repo = None;
            self.troupe_connect.cross_host_intent =
                Some(crate::settings_troupe_connect::CrossHostLaunchIntent {
                    target_host_id: dest_host_id.clone(),
                    send,
                    source: Some(source),
                    repo: target_repo,
                    preferred_agent_id,
                    preferred_agent_name,
                    make_worktree,
                    base_branch,
                    expires_at: self.now + crate::settings_troupe_connect::CROSS_HOST_INTENT_TTL_S,
                });
            self.troupe_connect_switch_to_host(&dest_host_id);
            return;
        }

        let picked = self.session.composer.picked.clone();
        let agents = &self.session.composer.agents;
        let Some((config_id, config)) = picked
            .and_then(|id| agents.iter().find(|a| a.id == id))
            .or_else(|| agents.first())
            .map(|a| (a.id.clone(), spawn_config(&a.raw)))
        else {
            self.toast_error("No agent to start", "Add an agent in Settings first.");
            return;
        };

        if let Some(repo) = target_repo {
            let (make_worktree, worktree_base) = self.target_repo_checkout(project_id, &repo);
            self.clear_failed_launch_card(project_id);
            self.troupe_connect.model.composer_target_repo = None;
            self.session.composer.launch_seq += 1;
            let seq = self.session.composer.launch_seq;
            self.troupe_connect.launch_source_project_id = Some(project_id.clone());
            self.session.composer.launch_chats = chats;
            self.session.composer.launching = Some(Launch {
                project_id: project_id.clone(),
                config_id,
                cwd: String::new(),
                send,
                pane: None,
                spawn: json!({ "config": config, "projectId": project_id }),
                worktree_progress: None,
                worktree: None,
                handoff: None,
                replaces: None,
                saved: None,
            });
            log::info!(
                "[launch] preparing GitHub repository {} before launch (seq={seq})",
                repo.full_name
            );
            self.troupe_connect_begin_repo_prep(
                seq,
                &repo.full_name,
                Some(repo.default_branch.as_str()),
                make_worktree,
                worktree_base,
                Some(repo.clone()),
            );
            return;
        }

        let root = self
            .session.projects
            .store
            .projects
            .iter()
            .find(|p| &p.id == project_id)
            .and_then(|p| p.path.clone())
            .unwrap_or_default();
        // The Workspace pick: the project folder, a listed worktree, or a new one made first.
        let checkout = match self.launch_checkout(project_id) {
            Ok(checkout) => checkout,
            Err(why) => {
                self.toast_error(&why, "");
                return;
            }
        };
        let (cwd, worktree) = match &checkout {
            crate::worktree_launch::Checkout::Existing { path, branch } => {
                (path.clone(), Some(LaunchWorktree { path: path.clone(), branch: branch.clone() }))
            }
            _ => (root.clone(), None),
        };
        // A new launch replaces the failed worktree card the launcher showed.
        self.clear_failed_launch_card(project_id);
        log::info!("[launch] starting {config_id} in {project_id}");
        // The new chat takes the agent's saved picks. A quick launcher never read them (it
        // restores no worktree choice), so they are read while the agent starts.
        if matches!(self.session.chat.saved_picks.get(&config_id), None | Some(crate::controls::SavedPicks::Unread(_))) {
            self.read_saved_picks(config_id.clone());
        }
        let quick = project_id == QUICK;
        let pane = (!quick).then(|| {
            self.session.workspace
                .launcher_pane()
                .map_or_else(|| self.session.workspace.tree().active_pane_id.clone(), str::to_owned)
        });
        // A quick chat's agent is keyed by no project (`QUICK_CHAT_AGENT_CWD`).
        let spawn = if quick {
            json!({ "config": config })
        } else {
            json!({ "config": config, "projectId": project_id })
        };
        self.troupe_connect.launch_source_project_id = None;
        let saved = Some(self.saved_at_send(&config_id));
        let launch = Launch { project_id: project_id.clone(), config_id, cwd, send, pane, spawn, worktree_progress: None, worktree, handoff: None, replaces: None, saved };
        self.session.composer.launch_chats = chats;
        // The project folder's warm session becomes the chat, as `AgentLauncher` claims it
        // before `launchChat`: starting another agent would leave the warm one idle.
        if !quick
            && matches!(checkout, crate::worktree_launch::Checkout::Current)
            && let Some((session_id, agent_id)) = self.claim_warm_chat(&launch)
        {
            log::info!("[launch] chat {session_id} on warm agent {agent_id}", session_id = redact_session_id(&session_id));
            self.install_claimed_chat(&session_id, &launch);
            // The send already carries the contexts; a later relink must not reuse them.
            self.session.composer.launch_chats = None;
            return self.open_launched_chat(session_id, launch);
        }
        self.session.composer.launching = Some(launch);
        if quick && self.new_chat.quick == Some(QuickView::Launcher) {
            // The quick view moves to the starting chat, as `launchChat` opens its placeholder.
            self.new_chat.quick = Some(QuickView::Starting);
        }
        self.session.composer.launch_seq += 1;
        if let crate::worktree_launch::Checkout::New(base) = checkout {
            return self.begin_launch_worktree(&root, &base, None);
        }
        self.launch_spawn();
    }

    pub(crate) fn try_claim_warm_for_active_launch(&mut self) -> bool {
        let Some(launch) = self.session.composer.launching.clone() else {
            return false;
        };
        if launch.quick() || launch.worktree.is_some() || launch.replaces.is_some() {
            return false;
        }
        let Some((session_id, agent_id)) = self.claim_warm_chat(&launch) else {
            return false;
        };
        log::info!("[launch] chat {session_id} on warm agent {agent_id}", session_id = redact_session_id(&session_id));
        let Some(launch) = self.session.composer.launching.take() else {
            return false;
        };
        self.install_claimed_chat(&session_id, &launch);
        self.session.composer.launch_chats = None;
        self.open_launched_chat(session_id, launch);
        true
    }

    /// `launchBaseBranch`: a launch into a GitHub target repo makes a worktree when the
    /// Workspace pick says New worktree, based on the target's default branch. The branch
    /// picker lists the open project's branches, so its pick belongs to another repository.
    pub(crate) fn target_repo_checkout(
        &self,
        project_id: &str,
        repo: &model::connect::ConnectRemoteRepo,
    ) -> (bool, Option<String>) {
        if project_id == QUICK || self.effective_pick(project_id).0 != ui::composer::view::Mode::New {
            return (false, None);
        }
        (true, Some(repo.default_branch.clone()).filter(|b| !b.is_empty()))
    }

    /// Starts the launch's agent once its checkout is ready.
    pub(crate) fn launch_spawn(&mut self) {
        let Some(spawn) = self.session.composer.launching.as_ref().map(|l| l.spawn.clone()) else { return };
        let spawn = self.with_project_env(spawn, true);
        self.command(WsRequestType::SpawnAgent, spawn, Pending::LaunchSpawn(self.session.composer.launch_seq));
    }

    /// The user called the launch off before its chat started (`LaunchAbort`): its draft stays,
    /// and its late replies are dropped, the agent they name killed
    /// ([`Self::cancelled_launch_replied`]).
    pub(crate) fn cancel_launch(&mut self, reason: &str) {
        self.session.composer.launch_chats = None;
        // A launch another computer handed over left no draft anywhere: keep its Send.
        let handed_off = self.troupe_connect_take_intent_launch_send();
        self.troupe_connect_clear_pending_launch();
        let Some(launch) = self.session.composer.launching.take() else {
            return;
        };
        if let Some((send, _, attachments)) = handed_off {
            self.troupe_connect_keep_cancelled_handoff(&send, attachments);
        }
        // `launch_ended` drops these only while `launching` is still set. A cancel has already
        // taken it, so the on-screen picks would stay and a later restart with none would
        // apply them.
        if let Some(old) = &launch.replaces {
            self.session.composer.restart_shown.remove(old);
            self.restamp_retried_launch(old, None);
        }
        if let Some(c) = self.session.worktrees.launch.take() {
            self.session.worktrees.ops.remove(&c.progress);
            match c.path {
                // Made, its `.worktree-include` copy in flight: it goes (`removeLaunchWorktree`).
                Some(path) => self.remove_launch_worktree(&c.project, &c.root, &path),
                // Still being made: its late reply removes it.
                None => {
                    self.session.worktrees.abandoned.insert(c.progress, (c.project, c.root));
                }
            }
        } else if let (Some(_), Some(w)) = (&launch.worktree_progress, &launch.worktree) {
            // The launch made this worktree and its agent had not started a chat in it.
            let root = self.project_by_id(&launch.project_id).and_then(|p| p.path.clone()).unwrap_or_default();
            self.remove_launch_worktree(&launch.project_id, &root, &w.path);
        }
        self.session.composer.launch_seq += 1;
        log::info!("[launch] reason={reason} cancelled a launch that had not started");
    }

    /// A reply of a cancelled launch: the agent it spawned, or the one its session was created
    /// on, is killed so it does not keep running with no chat.
    pub(crate) fn cancelled_launch_replied(&mut self, agent_id: Option<String>, result: Result<Option<Value>, WsError>) {
        let agent_id = agent_id.or_else(|| {
            result
                .as_ref()
                .ok()
                .and_then(|reply| reply.as_ref()?.get("agentId")?.as_str().map(str::to_owned))
        });
        match agent_id {
            Some(agent_id) => {
                log::info!("[launch] killed the agent of a cancelled launch");
                self.acp_step(Event::KillAgent(agent_id));
            }
            None => log::info!("[launch] dropped the reply of a cancelled launch"),
        }
    }

    /// A launch needs the saved agent read, and `project_id`'s own workspace tree showing, so
    /// the new tab lands in that project.
    pub(crate) fn launcher_ready(&self, project_id: &str) -> bool {
        self.session.composer.picked_read && (project_id == QUICK || self.session.workspace.project() == Some(project_id))
    }

    fn launch_failed(&mut self, step: &str, e: &WsError) {
        log::warn!("[launch] {step} failed: {}: {}", e.code, e.message);
        self.note_claude_signed_out(e);
        // The chat stays with a banner and Retry (`finalizeChatLaunch`'s catch); only a launch
        // with nowhere to keep it (a hand-off, a chat started again in place) rolls back.
        if let Some(launch) = self.session.composer.launching.clone()
            && self.keeps_failed_launch(&launch)
        {
            return self.keep_failed_launch(launch, e);
        }
        self.launch_ended();
        self.toast_error("Could not start the chat", &e.message);
    }

    /// A launch that did not start a chat: a quick chat's placeholder goes back to its
    /// launcher, where the draft still is (`rollbackLaunchPlaceholder`).
    pub(crate) fn launch_ended(&mut self) {
        self.launch_ended_saying(None);
    }

    /// `launch_ended`, with `error` as the one toast that explains why: a handed-over prompt
    /// that found no launcher gets it together with the Copy prompt hint.
    pub(crate) fn launch_ended_saying(&mut self, error: Option<&str>) {
        let handed_off = self.troupe_connect_take_intent_launch_send();
        self.troupe_connect_clear_pending_launch();
        let mut away = None;
        if let Some(old) = self.session.composer.launching.as_ref().and_then(|launch| launch.replaces.clone()) {
            self.session.composer.restart_shown.remove(&old);
            // A retried launch that ends with no host verdict leaves its chat failed again.
            self.restamp_retried_launch(&old, error);
            away = self.launch_left_its_chat(&old).map(|own| (old, own));
        }
        self.session.composer.launching = None;
        self.session.composer.launch_chats = None;
        if self.new_chat.quick == Some(QuickView::Starting) {
            self.new_chat.quick = Some(QuickView::Launcher);
        }
        // A launch another computer handed over left no draft here: its prompt comes back.
        let kept = handed_off.map(|(send, project, attachments)| {
            self.troupe_connect_restore_intent_prompt(&send, project, attachments)
        });
        match (kept, error) {
            (Some(kept), Some(error)) => self.troupe_connect_abort_toast(error, &kept, false),
            (Some(kept), None) if kept.recovery.is_some() => {
                self.troupe_connect_abort_toast(crate::settings_troupe_connect_restore::COPY_HINT, &kept, true)
            }
            (None, Some(error)) => self.toast_error(error, ""),
            _ => {}
        }
        if let Some((old, own)) = away {
            log::info!("[launch] back to the chat whose launch in another project ended");
            // First the project: `show_chat` goes by the tree on screen, and the other
            // project's can still be loading.
            self.select_project(&own);
            self.show_chat(&old);
        }
    }

    /// The project of `old` when the launch that takes its place went to another one, which is
    /// on screen now: `old` still holds the message in its own (`openAgentChatInOwnProject`).
    fn launch_left_its_chat(&self, old: &str) -> Option<String> {
        let launch = self.session.composer.launching.as_ref()?;
        let own = self.session.chat.acp.session_project_id(old).filter(|own| *own != launch.project_id)?;
        // Snapshots, a quick chat or Crew opened meanwhile leave the project active, and stay.
        let in_front = self.route == crate::Route::Workspace && self.new_chat.quick.is_none() && !self.in_crew();
        (in_front && self.active_project().is_some_and(|p| p.id == launch.project_id)).then(|| own.to_owned())
    }

    pub(crate) fn launch_spawned(&mut self, result: Result<Option<Value>, WsError>) {
        let reply = match result {
            Ok(reply) => reply.unwrap_or(Value::Null),
            Err(e) => return self.launch_failed("spawning the agent", &e),
        };
        let (Some(agent_id), Some(launch)) = (
            reply.get("agentId").and_then(Value::as_str).map(str::to_owned),
            self.session.composer.launching.clone(),
        ) else {
            self.launch_ended();
            return log::warn!("[launch] the spawn reply names no agent");
        };
        // The spawn reply is the agent's registration (CAP-4): its capabilities decide images.
        match serde_json::from_value::<model::acp::agents::AgentSpawnedEvent>(reply.clone()) {
            Ok(spawned) => self.acp_step(Event::AgentSpawned(spawned)),
            Err(e) => log::warn!("[launch] unreadable spawn reply for {agent_id}: {e}"),
        }
        let takes = |name: &str| reply.pointer(&format!("/capabilities/promptCapabilities/{name}")).and_then(Value::as_bool) == Some(true);
        let mut launch = launch;
        if sends_block(&launch.send, "image") && !takes("image") {
            // The desktop links the images by path, as `addFiles` stages them for this agent.
            match self.relink_launch_images(&launch) {
                Ok(Some(send)) => {
                    launch.send = send.clone();
                    if let Some(l) = self.session.composer.launching.as_mut() {
                        l.send = send;
                    }
                }
                Ok(None) => {}
                Err(()) => {
                    self.acp_step(Event::KillAgent(agent_id));
                    self.launch_ended();
                    self.toast_error(ui::composer::attach::READ_FAILED, "");
                    return;
                }
            }
        }
        let refusal = if sends_block(&launch.send, "image") && !takes("image") {
            Some(crate::composer_agents::NO_IMAGES)
        } else if sends_block(&launch.send, "resource") && !takes("embeddedContext") {
            Some(crate::composer_agents::NO_EMBED)
        } else {
            ui::composer::attach_opencode::launch_refusal(&launch.send, &launch.config_id, launch.spawn.get("config"), reply.get("capabilities"))
        };
        if let Some(refusal) = refusal {
            log::warn!("[launch] {agent_id} takes none of the draft's attachments; the draft stays");
            // The agent was spawned for this chat only: it does not stay running with none.
            self.acp_step(Event::KillAgent(agent_id));
            self.launch_ended();
            self.toast_error(refusal, "");
            return;
        }
        // The chat starts with the registry's enabled servers, as `createSession` picks them.
        let (servers, skipped) = self.session.chat.acp.registry_mcp_servers(&agent_id);
        log::info!("[launch] {agent_id} starts with {} registry MCP servers", servers.len());
        if !skipped.is_empty() {
            log::warn!("[launch] the agent can't take {} enabled MCP servers", skipped.len());
            let detail = format!("{} require HTTP or SSE support from this agent.", skipped.join(", "));
            self.toasts.push(self.now, ui::overlay::ToastKind::Warning, model::acp::MCP_SKIPPED, Some(&detail));
        }
        // `kind: "quick"` asks the host for the chat's folder; the client sends none.
        let mut create = create_payload(&agent_id, &launch, &servers);
        self.offer_trust_question(&mut create, Some(&launch.config_id));
        self.command(WsRequestType::CreateSession, create, Pending::LaunchSession(agent_id, self.session.composer.launch_seq, servers));
    }

    pub(crate) fn launch_created(&mut self, agent_id: String, servers: Vec<Value>, result: Result<Option<Value>, WsError>) {
        let reply = match result {
            Ok(reply) => {
                self.end_launch_trust_retry(&agent_id);
                reply.unwrap_or(Value::Null)
            }
            Err(e) => {
                if self.hold_launch_for_trust(&agent_id, &servers, &e) {
                    return;
                }
                // The agent was spawned for this chat only: it does not stay running with none.
                self.acp_step(Event::KillAgent(agent_id));
                return self.launch_failed("creating the session", &e);
            }
        };
        let Some(session_id) = reply.get("sessionId").and_then(Value::as_str).map(str::to_owned) else {
            self.acp_step(Event::KillAgent(agent_id));
            self.launch_ended();
            return log::warn!("[launch] the session reply names no session");
        };
        self.session.composer.launch_chats = None;
        let Some(launch) = self.session.composer.launching.take() else {
            return;
        };
        log::info!("[launch] chat {session_id} on agent {agent_id}", session_id = redact_session_id(&session_id));
        self.install_launched_chat(&session_id, &agent_id, &launch);
        // The modes, models and options the agent advertised with the session.
        let created = json!({
            "agentId": agent_id,
            "sessionId": session_id,
            "modes": reply.get("modes"),
            "models": reply.get("models"),
            "configOptions": reply.get("configOptions"),
            "registryMcpServers": servers,
        });
        match serde_json::from_value(created) {
            Ok(created) => self.acp_step(model::acp::Event::SessionCreated(created)),
            Err(e) => log::warn!("[launch] the session reply's options are unreadable: {e}"),
        }
        self.open_launched_chat(session_id, launch);
    }

    /// The launch's warm session, when the model hands it over (`claimPreparedChat`) and its
    /// agent takes every block the draft sends. Anything else starts the agent as before.
    fn claim_warm_chat(&mut self, launch: &Launch) -> Option<(String, String)> {
        let key = model::acp::State::prepare_key(&launch.config_id, &launch.cwd);
        let warm = self.session.chat.acp.prepared_sessions.get(&key)?;
        if !self.agent_auth.trust.none_held_back() {
            let warm = warm.clone();
            if self.pass_over_held_back(&key, &warm) {
                return None;
            }
        }
        let warm = self.session.chat.acp.prepared_sessions.get(&key)?;
        let agent_id = self.session.chat.acp.sessions.get(warm)?.agent_id.clone();
        let takes = |name: &str| {
            self.session.chat
                .acp
                .agents
                .get(&agent_id)
                .and_then(|a| a.pointer(&format!("/capabilities/promptCapabilities/{name}")))
                .and_then(Value::as_bool)
                == Some(true)
        };
        if (sends_block(&launch.send, "image") && !takes("image"))
            || (sends_block(&launch.send, "resource") && !takes("embeddedContext"))
            || ui::composer::attach_opencode::launch_refusal(&launch.send, &launch.config_id, launch.spawn.get("config"), self.session.chat.acp.agents.get(&agent_id).and_then(|a| a.get("capabilities"))).is_some()
        {
            log::info!("[launch] the warm agent {agent_id} takes none of the draft's attachments; starting another");
            return None;
        }
        self.session.composer.launch_claim = Some(None);
        self.acp_step(Event::ClaimPreparedChat(key, launch.project_id.clone(), LAUNCH_CLAIM));
        let claimed = self.session.composer.launch_claim.take().flatten()?;
        Some((claimed, agent_id))
    }

    /// A launch's chat exists: the launcher's picks apply, its tab opens and the first prompt goes.
    fn open_launched_chat(&mut self, session_id: String, launch: Launch) {
        // A Send from another computer used no launcher here: this one keeps its picks and draft.
        let used_launcher = self.troupe_connect_take_intent_launch().is_none();
        let source_project = self
            .troupe_connect
            .launch_source_project_id
            .take()
            .unwrap_or_else(|| launch.project_id.clone());
        self.troupe_connect_clear_pending_launch();
        if let Some(progress) = launch.worktree_progress.clone() {
            self.session.worktrees.session_cards.insert(session_id.clone(), progress);
        }
        if let Some(handoff) = launch.handoff.clone() {
            return self.handoff_opened(session_id, launch, *handoff);
        }
        if let Some(old) = launch.replaces.clone().filter(|old| self.is_retried_launch(old)) {
            return self.launch_retried(session_id, old, launch);
        }
        if let Some(old) = launch.replaces.clone() {
            // An empty chat started again in its picked place: the new chat takes its tab.
            self.session.composer.namespaces.insert(session_id.clone(), format!("config:{}", launch.config_id));
            self.session.composer.launched.insert(session_id.clone(), crate::composer::Launched { project_id: launch.project_id.clone(), cwd: launch.cwd.clone() });
            if self.session.workspace.project() != Some(launch.project_id.as_str()) {
                // The target project's tree must be on screen so the replacement tab lands there.
                self.select_project(&launch.project_id);
            }
            self.chat_start_replaced(&old, &session_id, &source_project, &launch.project_id);
            if let Some(picks) = self.session.composer.restart_shown.remove(&old) {
                match serde_json::from_value(picks) {
                    Ok(picks) => {
                        let request = self.hold_launch(&session_id);
                        self.acp_step(Event::ApplyPendingLauncherOptions(session_id.clone(), Some(picks), request));
                    }
                    Err(e) => log::warn!("[chat-start] unreadable on-screen picks: {e}"),
                }
            }
            return self.send_launch(session_id, launch.send);
        }
        // The model and options the launcher shows: its own picks over the agent's saved record.
        // A saved-picks read still out holds them, and the first prompt, until it lands; React
        // would start on the launcher's displayed model instead (`launchPending`).
        let pending = if used_launcher { self.take_launcher_picks(&source_project, &launch.config_id) } else { None };
        let request = self.hold_launch(&session_id);
        let saved = launch.saved.clone().unwrap_or_else(|| self.saved_at_send(&launch.config_id));
        match saved {
            SavedAtSend::Queued(queued) => {
                log::info!("[launch] the launcher's picks wait for the agent's saved picks");
                if let Some(hold) = self.session.composer.launch_holds.get_mut(&request) {
                    hold.awaiting = Some(crate::launcher_saved_picks::AwaitingSaved { config_id: launch.config_id.clone(), pending, queued });
                }
            }
            SavedAtSend::Record(saved) => self.apply_launch_picks(request, saved.as_ref(), pending),
        }
        if launch.quick() {
            self.session.composer.namespaces.insert(session_id.clone(), format!("config:{}", launch.config_id));
            return self.quick_launched(session_id, launch);
        }
        // One chat per project carries the shared id, so the newest launch is the one matched.
        self.session.composer.morphed.retain(|_, project| *project != launch.project_id);
        self.session.composer
            .morphed
            .insert(session_id.clone(), launch.project_id.clone());
        self.session.composer
            .namespaces
            .insert(session_id.clone(), format!("config:{}", launch.config_id));
        self.session.composer.launched.insert(
            session_id.clone(),
            crate::composer::Launched { project_id: launch.project_id.clone(), cwd: launch.cwd.clone() },
        );
        if self.session.workspace.project() != Some(launch.project_id.as_str()) {
            // Another project came on screen while the agent spawned: open the chat in its own
            // project, as the web client's route to the new chat does.
            self.select_project(&launch.project_id);
        }
        if used_launcher {
            let draft = self.draft_mut(&Host::Launcher(source_project));
            draft.edit.clear();
            let sent = std::mem::take(&mut draft.attachments);
            self.register_sent_temps(&session_id, &sent);
        }
        if self.session.workspace.project() == Some(launch.project_id.as_str()) {
            self.session.workspace
                .step(model::workspace::Event::AddAgentChatTab(session_id.clone(), launch.pane.clone()));
        } else {
            log::warn!("[launch] {} is not on screen; chat {session_id} opens from the rail", launch.project_id, session_id = redact_session_id(&session_id));
        }
        self.request_launch_focus(&session_id);
        self.send_launch(session_id, launch.send);
    }

    /// A quick chat started: it opens in the quick chat view, where its launcher was.
    fn quick_launched(&mut self, session_id: String, launch: Launch) {
        let draft = self.draft_mut(&Host::Launcher(QUICK.to_owned()));
        draft.edit.clear();
        let sent = std::mem::take(&mut draft.attachments);
        self.register_sent_temps(&session_id, &sent);
        if self.new_chat.quick == Some(QuickView::Starting) {
            self.new_chat.quick = Some(QuickView::Chat(session_id.clone()));
            self.request_launch_focus(&session_id);
        } else {
            log::info!("[launch] the quick chat view closed; quick chat {session_id} opens from the rail", session_id = redact_session_id(&session_id));
        }
        self.send_launch(session_id, launch.send);
    }

    /// The launch's send again, after the launcher's images were linked by path: None where
    /// nothing changed (the web), Err when a temp file could not be written.
    fn relink_launch_images(&mut self, launch: &Launch) -> Result<Option<Send>, ()> {
        // An empty chat starting again relinks its own draft's images, never the launcher's. Its
        // send stays the one captured at Send (notes, skills and mentioned chats as they were):
        // only each image block becomes its link.
        if let Some(old) = &launch.replaces {
            let host = Host::Chat(old.clone());
            let blocks = |s: &Self| s.draft(&host).map(|d| d.attachments.iter().map(ui::composer::Attachment::block).collect::<Vec<_>>()).unwrap_or_default();
            let before = blocks(self);
            if !self.link_launcher_images(&host)? {
                return Ok(None);
            }
            let after = blocks(self);
            let swap = |list: &[Value]| -> Vec<Value> {
                list.iter().map(|b| before.iter().position(|x| x == b).and_then(|i| after.get(i)).unwrap_or(b).clone()).collect()
            };
            return Ok(match &launch.send {
                Send::Blocks { wire, display } => Some(Send::Blocks { wire: swap(wire), display: display.as_deref().map(swap) }),
                Send::Text { .. } => None,
            });
        }
        if self.troupe_connect.intent_launch.is_some() {
            // A Send from another computer is in no launcher here.
            return Ok(None);
        }
        let source_project = self
            .troupe_connect
            .launch_source_project_id
            .clone()
            .unwrap_or_else(|| launch.project_id.clone());
        let host = Host::Launcher(source_project);
        if !self.link_launcher_images(&host)? {
            return Ok(None);
        }
        let Some(draft) = self.draft(&host) else { return Ok(None) };
        let mut doc = field::doc_of(&draft.edit);
        self.opencode_doc(&host, &mut doc);
        let chats = self.session.composer.launch_chats.as_ref();
        let skills = self.skill_paths(&host);
        let attachments = self.attachments_for_send(&host, &draft.attachments).map_err(|_| ())?;
        Ok(ui::composer::compose(&doc, &skills, chats, &attachments).ok().flatten())
    }
}

/// Whether `request` is a Send's claim of the warm session.
pub(crate) fn is_launch_claim(request: u64) -> bool {
    request == LAUNCH_CLAIM
}

/// The `session/new` payload of a launch, with the MCP servers it starts: a quick chat asks the
/// host for its folder (`kind: "quick"`); a worktree launch links the chat to its worktree
/// (`worktreePath`, `worktreeBranch`), as `newSession` sends them.
pub(crate) fn create_payload(agent_id: &str, launch: &Launch, mcp_servers: &[Value]) -> Value {
    if launch.quick() {
        return json!({ "agentId": agent_id, "kind": "quick", "mcpServers": mcp_servers });
    }
    let mut create =
        json!({ "agentId": agent_id, "cwd": launch.cwd, "projectId": launch.project_id, "mcpServers": mcp_servers });
    if let Some(w) = &launch.worktree {
        if !w.path.is_empty() {
            create["worktreePath"] = json!(w.path);
        }
        if !w.branch.is_empty() {
            create["worktreeBranch"] = json!(w.branch);
        }
    }
    create
}

/// Whether the send carries a block of `kind` (`image`, `resource_link`, or an embedded `resource`).
pub(crate) fn sends_block(send: &Send, kind: &str) -> bool {
    match send {
        Send::Text { .. } => false,
        Send::Blocks { wire, .. } => wire.iter().any(|b| b.get("type").and_then(Value::as_str) == Some(kind)),
    }
}

/// The `spawn_agent` config of a stored agent (`StoredAgentConfig` to `AgentConfig`): the host
/// takes `configId`, `name`, `command`, `args`, `env` and `allowTerminal`, nothing else.
pub(crate) fn spawn_config(stored: &Value) -> Value {
    let mut config = serde_json::Map::new();
    config.insert("configId".into(), stored.get("id").cloned().unwrap_or(Value::Null));
    for field in ["name", "command", "args", "env", "allowTerminal"] {
        if let Some(v) = stored.get(field) {
            config.insert(field.into(), v.clone());
        }
    }
    Value::Object(config)
}
