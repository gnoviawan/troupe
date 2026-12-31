//! A launch that did not start its chat keeps the chat (`finalizeChatLaunch`'s catch) and Retry
//! runs it again (`retryFailedLaunch`, `handleRetry`'s failed-launch branch): the placeholder
//! stays in its tab with the prompt the user sent and a banner that says why, and Retry spawns
//! the agent again from the recorded config, picks and first turn. The failure and the
//! placeholder's fields are the model's (`model::acp::launch_failed`); the launch is this file's.

use model::chats::{Chat, UNTITLED_HOST_TITLE};
use model::acp::Event;
use model::acp::launch_failed::{FailedLaunch, RetryRecord};
use model::acp::types::SessionStatus;
use serde_json::{Value, json};
use troupe_protocol::ws::WsError;
use ui::composer::Send;

use crate::State;
use crate::composer::Host;
use crate::launch::{Launch, LaunchWorktree, STILL_STARTING, spawn_config};
use crate::new_chat::{QUICK, QuickView};

/// What a retried launch says when it ended before the host answered either way.
const NOT_STARTED: &str = "The chat did not start.";

/// A launch's first prompt: the turn as sent and the blocks the bubble shows.
fn first_prompt(send: &Send) -> (Vec<Value>, Vec<Value>) {
    match send {
        Send::Text { text } => {
            let blocks = vec![json!({ "type": "text", "text": text })];
            (blocks.clone(), blocks)
        }
        Send::Blocks { wire, display } => (wire.clone(), display.clone().unwrap_or_else(|| wire.clone())),
    }
}

impl State {
    /// Whether a launch that failed keeps its chat: the launcher's own Send, or a Retry of a
    /// kept chat. A hand-off has its own flow, and an empty chat started again in its picked
    /// place already is the chat the user stays in.
    pub(crate) fn keeps_failed_launch(&self, launch: &Launch) -> bool {
        launch.handoff.is_none()
            && self.troupe_connect.intent_launch.is_none()
            && launch.replaces.as_ref().is_none_or(|old| self.is_retried_launch(old))
    }

    /// Failed launches have a row in the chat lists while they exist, so one whose tab was closed
    /// is still in reach. The host doesn't know them.
    pub(crate) fn failed_launch_rows_tick(&mut self) {
        let acp = &self.session.chat.acp;
        let rows = acp.sessions.iter().filter(|(id, _)| model::acp::launch_failed::is_launch_placeholder(id) && (acp.is_failed_launch(id) || self.is_retried_launch(id)));
        let rows = rows
            .map(|(id, session)| {
                let text = |key: &str| session.rest.get(key).and_then(Value::as_str).map(str::to_owned);
                let prompt = acp.messages.get(id).and_then(|all| all.iter().flat_map(|m| &m.blocks).find_map(|b| b.get("text").and_then(Value::as_str)));
                let title = session.title.clone().or_else(|| prompt.and_then(|p| p.lines().map(str::trim).find(|l| !l.is_empty())).map(|l| l.chars().take(80).collect()));
                let created_at = session.rest.get("createdAt").and_then(Value::as_f64).unwrap_or_default();
                Chat {
                    session_id: id.clone(),
                    project_id: text("projectId"),
                    title: title.unwrap_or_else(|| UNTITLED_HOST_TITLE.to_owned()),
                    last_activity_at: created_at,
                    cwd: text("cwd"),
                    created_at,
                    kind: text("kind"),
                    discovered: false,
                    model_name: None,
                    model_id: None,
                    worktree_path: text("worktreePath"),
                    worktree_branch: text("worktreeBranch"),
                    started_by: None,
                    continued_from: None,
                    title_source: None,
                    absorbed: Vec::new(),
                }
            })
            .collect();
        self.session.chats.set_local(rows);
    }

    /// Whether `session_id` is a failed chat a Retry is starting again.
    pub(crate) fn is_retried_launch(&self, session_id: &str) -> bool {
        self.session.chat.acp.sessions.get(session_id).is_some_and(|session| {
            session.status == SessionStatus::Initializing
                && model::acp::launch_failed::launch_config_id(session).is_some()
        })
    }

    /// The launch failed (`finalizeChatLaunch`'s catch): its chat stays with the prompt, the
    /// launcher's draft goes into it, and the banner offers Retry.
    pub(crate) fn keep_failed_launch(&mut self, launch: Launch, error: &WsError) {
        let retried = launch.replaces.clone().filter(|old| self.is_retried_launch(old));
        let source_project = self
            .troupe_connect
            .launch_source_project_id
            .clone()
            .unwrap_or_else(|| launch.project_id.clone());
        let session_id = retried.clone().unwrap_or_else(|| format!("launch-{}", self.session.composer.launch_seq));
        let (first_turn, display_blocks) = first_prompt(&launch.send);
        // A retry keeps the picks and first turn its chat recorded; a first failure takes the
        // launcher's picks now, as `finalizeChatLaunch` captures them at the call.
        let pending = match retried {
            Some(_) => None,
            None => self.take_launcher_picks(&source_project, &launch.config_id),
        };
        let quick = launch.quick();
        let failed = FailedLaunch {
            session_id: session_id.clone(),
            config_id: launch.config_id.clone(),
            cwd: Some(launch.cwd.clone()).filter(|cwd| !cwd.is_empty()),
            project_id: (!quick).then(|| launch.project_id.clone()),
            quick,
            worktree_path: launch.worktree.as_ref().map(|w| w.path.clone()).filter(|p| !p.is_empty()),
            worktree_branch: launch.worktree.as_ref().map(|w| w.branch.clone()).filter(|b| !b.is_empty()),
            display_blocks,
            first_turn: Some(first_turn),
            pending,
            message: error.message.clone(),
            code: Some(error.code.clone()).filter(|code| !code.is_empty()),
        };
        self.acp_step(Event::FailChatLaunch(failed));
        self.troupe_connect_clear_pending_launch();
        self.session.composer.launching = None;
        self.session.composer.launch_chats = None;
        if retried.is_some() {
            self.session.composer.restart_shown.remove(&session_id);
            self.session.chat.reader.dismissed_error.remove(&session_id);
            log::warn!("[launch] a failed-launch retry failed; the chat keeps its Retry");
            return;
        }
        self.open_failed_launch_chat(&session_id, &launch, &source_project);
    }

    /// The failed chat opens where the launch's chat would have: its tab, or the quick chat
    /// view. It holds the prompt now, so the launcher's draft is cleared.
    fn open_failed_launch_chat(&mut self, session_id: &str, launch: &Launch, source_project: &str) {
        log::warn!("[launch] the chat stays as a failed launch with Retry");
        // Nothing is read from the host for it: the model made the chat.
        self.session.chat.requested.insert(session_id.to_owned());
        self.session.chat.loaded.insert(session_id.to_owned());
        self.session.composer.namespaces.insert(session_id.to_owned(), format!("config:{}", launch.config_id));
        let host = Host::Launcher(if launch.quick() { QUICK.to_owned() } else { source_project.to_owned() });
        let draft = self.draft_mut(&host);
        draft.edit.clear();
        let sent = std::mem::take(&mut draft.attachments);
        self.register_sent_temps(session_id, &sent);
        if launch.quick() {
            if self.new_chat.quick == Some(QuickView::Starting) {
                self.new_chat.quick = Some(QuickView::Chat(session_id.to_owned()));
            }
            return;
        }
        self.session.composer.launched.insert(
            session_id.to_owned(),
            crate::composer::Launched { project_id: launch.project_id.clone(), cwd: launch.cwd.clone() },
        );
        if self.session.workspace.project() != Some(launch.project_id.as_str()) {
            self.select_project(&launch.project_id);
        }
        if self.session.workspace.project() == Some(launch.project_id.as_str()) {
            self.session.workspace.step(model::workspace::Event::AddAgentChatTab(session_id.to_owned(), launch.pane.clone()));
        } else {
            log::warn!("[launch] {} is not on screen; the failed chat opens from the rail", launch.project_id);
        }
    }

    /// A retried launch ended with no host verdict (called off, or its agent could not take the
    /// prompt): the chat is failed again with `why`, so Retry is offered again.
    pub(crate) fn restamp_retried_launch(&mut self, session_id: &str, why: Option<&str>) {
        if self.is_retried_launch(session_id) {
            self.acp_step(Event::RestampFailedLaunch(session_id.to_owned(), why.unwrap_or(NOT_STARTED).to_owned()));
        }
    }

    /// Whether a failed chat offers Retry (`isFailedLaunch`): its launch failed and nothing runs.
    pub(crate) fn can_retry_failed_launch(&self, session_id: &str) -> bool {
        self.session.chat.acp.is_failed_launch(session_id) && self.session.chat.acp.sessions.get(session_id).is_some_and(|s| !s.turn_busy())
    }

    /// `retryFailedLaunch`: run the failed launch again from the recorded config, picks and first
    /// turn. The chat keeps its tab and transcript; its banner goes while the agent starts.
    pub(crate) fn retry_failed_launch(&mut self, session_id: &str) {
        if self.session.composer.launching.is_some() {
            // One launch at a time: say so instead of dropping the click.
            log::info!("[launch] a Retry waits: another launch runs");
            self.toasts.push(self.now, ui::overlay::ToastKind::Info, STILL_STARTING, Some("Retry once it opens."));
            return;
        }
        let Some(record) = self.session.chat.acp.failed_launch_record(session_id) else {
            log::warn!("[launch] no failed launch is recorded for this chat");
            return;
        };
        let Some(config) = self.session.composer.agents.iter().find(|a| a.id == record.config_id).map(|a| spawn_config(&a.raw)) else {
            self.toast_error("No agent to start", "Add an agent in Settings first.");
            return;
        };
        let Some(send) = retry_send(&record) else {
            log::warn!("[launch] the failed launch kept no prompt to send again");
            self.toast_error("Could not retry", "There is no message to send again.");
            return;
        };
        log::info!("[launch] retrying a failed launch");
        self.acp_step(Event::RetryFailedLaunch(session_id.to_owned()));
        self.session.chat.reader.dismissed_error.remove(session_id);
        if let Some(picks) = record.pending.clone() {
            // The chat's recorded picks apply to the new session once it opens, as an empty
            // chat started again applies its on-screen ones.
            self.session.composer.restart_shown.insert(session_id.to_owned(), picks);
        }
        let project_id = if record.quick { QUICK.to_owned() } else { record.project_id.clone().unwrap_or_default() };
        let spawn = if record.quick { json!({ "config": config }) } else { json!({ "config": config, "projectId": project_id }) };
        let worktree = record
            .worktree_path
            .clone()
            .map(|path| LaunchWorktree { path, branch: record.worktree_branch.clone().unwrap_or_default() });
        self.session.composer.launching = Some(Launch {
            project_id,
            config_id: record.config_id,
            cwd: record.cwd.unwrap_or_default(),
            send,
            pane: None,
            spawn,
            worktree_progress: None,
            worktree,
            handoff: None,
            replaces: Some(session_id.to_owned()),
            saved: None,
        });
        self.session.composer.launch_seq += 1;
        self.launch_spawn();
    }

    /// A retried launch's chat exists: it takes the failed chat's tab (or the quick chat view),
    /// the failed chat goes, the recorded picks apply and the first turn is sent again.
    pub(crate) fn launch_retried(&mut self, session_id: String, old: String, launch: Launch) {
        log::info!("[launch] a new chat replaces the failed launch");
        self.session.composer.namespaces.insert(session_id.clone(), format!("config:{}", launch.config_id));
        if launch.quick() {
            if self.new_chat.quick == Some(QuickView::Chat(old.clone())) {
                self.new_chat.quick = Some(QuickView::Chat(session_id.clone()));
            }
        } else {
            self.session.composer.launched.insert(
                session_id.clone(),
                crate::composer::Launched { project_id: launch.project_id.clone(), cwd: launch.cwd.clone() },
            );
            // Only a tab still open is remapped: the user may have closed it mid-retry, and the
            // remap's no-pane fallback would add a tab nobody asked for.
            if self.open_chat_tabs().contains(&old) {
                self.session.workspace.step(model::workspace::Event::RemapAgentChatSession(old.clone(), session_id.clone(), None));
            }
        }
        self.hand_on_typed(&old, &session_id);
        self.session.chat.loaded.remove(&old);
        self.session.chat.requested.remove(&old);
        self.session.chat.acp.move_prompt_queue(&old, &session_id);
        self.acp_step(Event::DiscardLaunchPlaceholder(old.clone()));
        if let Some(picks) = self.session.composer.restart_shown.remove(&old) {
            match serde_json::from_value(picks) {
                Ok(picks) => {
                    let request = self.hold_launch(&session_id);
                    self.acp_step(Event::ApplyPendingLauncherOptions(session_id.clone(), Some(picks), request));
                }
                Err(e) => log::warn!("[launch] unreadable recorded picks: {e}"),
            }
        }
        self.send_launch(session_id, launch.send);
    }

    /// The chat `old` goes on as `next`. React keeps the panel mounted across the remap (`mountKey`), so what the
    /// user has not sent yet goes along: the message, its files, a file still being read, and a half-typed note.
    pub(crate) fn hand_on_typed(&mut self, old: &str, next: &str) {
        let (from, to) = (Host::Chat(old.to_owned()), Host::Chat(next.to_owned()));
        self.session.composer.replaced.insert(old.to_owned(), next.to_owned());
        self.hand_on_note(old, next);
        let typed = self.draft(&from).map(|d| (d.edit.clone(), d.attachments.clone()));
        if let Some((edit, attachments)) = typed.filter(|(edit, attachments)| !edit.text.is_empty() || !attachments.is_empty()) {
            let draft = self.draft_mut(&to);
            draft.edit = edit;
            draft.attachments = attachments;
            let old_draft = self.draft_mut(&from);
            old_draft.edit.clear();
            old_draft.attachments.clear();
        }
    }

    pub(crate) fn hand_on_note(&mut self, old: &str, next: &str) {
        if let Some(note) = self.session.chat.notes.drafts.remove(old).filter(|note| !note.text.is_empty()) {
            self.session.chat.notes.drafts.insert(next.to_owned(), note);
        }
    }
}

/// The send a Retry runs: the recorded first turn, shown as the chat's own bubble. Without a
/// record the bubble itself is sent, as for an older index row.
fn retry_send(record: &RetryRecord) -> Option<Send> {
    let wire = record.first_turn.clone().filter(|blocks| !blocks.is_empty()).or_else(|| record.display.clone())?;
    Some(Send::Blocks { wire, display: record.display.clone() })
}
