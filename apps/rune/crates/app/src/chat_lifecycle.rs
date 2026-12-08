//! A chat's lifecycle controls, as `AgentChatPanel` wires them: Resume chat on a stopped chat
//! (`resumeStoppedChat`), the Retry of a crashed or stopped chat (`handleRetry`), Reload this
//! chat with its confirm (`useReloadChat`, `ReloadChatConfirmDialog`), the pending-restart
//! banner's new chat, and when the reconnect pill and the prompt re-check show.

use std::collections::BTreeMap;

use model::acp::Event;
use model::acp::types::SessionStatus;
use serde_json::Value;

use crate::State;

/// `AUTO_RESUME_FAILED_REASON`: a resume that ended with the chat still stopped.
pub const RESUME_FAILED_REASON: &str = "could not reconnect to the agent";
/// `CODEX_CLI_SIGNED_OUT_MESSAGE`: a stopped Codex chat signs in from the launcher.
pub const CODEX_SIGNED_OUT: &str = model::chat_activity::CODEX_SIGNED_OUT;
/// The overlay key of "Reload this chat?".
pub const RELOAD_CONFIRM: &str = "reload-chat-confirm";
/// `RECONNECT_GRACE_MS`: a reconnect shorter than this shows nothing.
pub const RECONNECT_GRACE_S: f64 = 1.5;
/// Resume request ids start here, apart from the launch holds.
const RESUME_BASE: u64 = 1 << 41;

/// The open "Reload this chat?" confirm (`ReloadConfirmRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReloadConfirm {
    pub session_id: String,
    pub agents: usize,
    pub commands: usize,
}

/// The lifecycle state the chat view keeps beside the model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lifecycle {
    /// Resumes in flight: the model's request id to the chat.
    resumes: BTreeMap<u64, String>,
    resume_seq: u64,
    pub reload_confirm: Option<ReloadConfirm>,
    /// Since when the link has been down, on the frame clock.
    pub down_since: Option<f64>,
    /// Per chat, since when a prompt has waited to be confirmed.
    pub unconfirmed_since: BTreeMap<String, f64>,
    /// Configs whose pending-restart "Open new chat" waits for the chat's project to show its
    /// launcher ("Opening…"); cleared once no launcher waits.
    /// Config → the project whose launcher it waits for.
    pub opening: BTreeMap<String, String>,
    /// What the last tick showed: the reconnect pill, and the chats with a prompt re-check.
    pill_shown: bool,
    reconcile_shown: std::collections::BTreeSet<String>,
}

impl State {
    /// `resumeStoppedChat`: reopen the chat from its history. An open that ends with the chat
    /// still stopped records a failed resume, so the dock says why.
    pub(crate) fn resume_stopped_chat(&mut self, session_id: &str) {
        let ui = &mut self.chat.lifecycle;
        ui.resume_seq += 1;
        let request = RESUME_BASE + ui.resume_seq;
        ui.resumes.insert(request, session_id.to_owned());
        log::info!("[chat] resume a stopped chat");
        self.acp_step(Event::OpenHistorySession(model::acp::OpenHistoryRequest(
            session_id.to_owned(),
            None,
            request,
        )));
    }

    /// Whether an action answer is a resume's.
    pub(crate) fn is_resume(&self, request: u64) -> bool {
        self.chat.lifecycle.resumes.contains_key(&request)
    }

    /// A resume's open finished: a chat still stopped records why.
    pub(crate) fn resume_settled(&mut self, request: u64) {
        let Some(session_id) = self.chat.lifecycle.resumes.remove(&request) else {
            return;
        };
        if self
            .chat
            .acp
            .sessions
            .get(&session_id)
            .is_some_and(|s| s.status == SessionStatus::Closed)
        {
            self.acp_step(Event::MarkResumeFailed(
                session_id,
                RESUME_FAILED_REASON.to_owned(),
            ));
        }
    }

    /// A refusal of a resume's own open says so instead of the composer's "Could not send
    /// your message". True when `request` was a resume's.
    pub(crate) fn resume_rejected(&mut self, request: Option<u64>) -> bool {
        let Some(request) = request else { return false };
        if self.chat.lifecycle.resumes.remove(&request).is_none() {
            return false;
        }
        self.toasts.push(
            self.now,
            ui::overlay::ToastKind::Error,
            "Could not resume this chat. Try again.",
            None,
        );
        true
    }

    /// Whether a stopped chat offers Retry: its resume failed (Retry reopens it), or its last
    /// user turn can go again on a new process (`canOfferRetry` with `retryCrashedSession`).
    pub(crate) fn can_retry_stopped(&self, session_id: &str) -> bool {
        let Some(session) = self.chat.acp.sessions.get(session_id) else {
            return false;
        };
        if session.turn_busy() || self.chat.acp.is_retrying_crashed(session_id) {
            return false;
        }
        match session.status {
            SessionStatus::Closed
                if model::acp::queries::is_resume_failure_error(
                    session.last_error.as_ref().and_then(Option::as_deref),
                ) =>
            {
                true
            }
            SessionStatus::Closed | SessionStatus::Error => {
                self.last_user_blocks(session_id).is_some()
            }
            _ => false,
        }
    }

    /// The Retry of a stopped chat: a failed resume reopens; otherwise the chat starts again
    /// on a new process and its last prompt goes again.
    pub(crate) fn retry_stopped(&mut self, session_id: &str) {
        let Some(session) = self.chat.acp.sessions.get(session_id) else {
            return;
        };
        let resume_failed = session.status == SessionStatus::Closed
            && model::acp::queries::is_resume_failure_error(
                session.last_error.as_ref().and_then(Option::as_deref),
            );
        let error = session.last_error.clone().flatten();
        if resume_failed {
            self.chat.reader.dismissed_error.remove(session_id);
            return self.resume_stopped_chat(session_id);
        }
        // The prompt goes again: wait for its note record before touching the error notice, so
        // a not-ready return leaves the notice and its Retry in place.
        let last_prompt = self
            .chat
            .acp
            .messages
            .get(session_id)
            .and_then(|messages| model::acp::queries::last_own_user_prompt_blocks(messages))
            .map(ui::composer::send::display_token_text)
            .unwrap_or_default();
        if !self.notes_ready_for(session_id, &last_prompt) {
            return;
        }
        // The mentioned canvas layers are read again first; Retry runs once they are back.
        let display = self
            .chat
            .acp
            .messages
            .get(session_id)
            .and_then(|messages| model::acp::queries::last_own_user_prompt_blocks(messages))
            .map(<[serde_json::Value]>::to_vec)
            .unwrap_or_default();
        let Some(canvas) = self.retry_canvas(session_id, true, &display) else {
            return;
        };
        // The wire is built now from the last prompt; the model uses it if that prompt is still
        // the last one once the chat reopens.
        let wire = self
            .chat
            .acp
            .messages
            .get(session_id)
            .and_then(|messages| model::acp::queries::last_own_user_prompt_blocks(messages))
            .map(|display| model::acp::RetryWire {
                display: display.to_vec(),
                wire: ui::composer::retry_wire_blocks_with_notes(
                    display,
                    &[],
                    self.notes_of(session_id),
                    canvas.as_ref(),
                ),
            });
        // A prompt that was only a deleted note's pill leaves nothing to send: say so and keep
        // the error notice, as the live Retry does.
        if wire.as_ref().is_some_and(|retry| retry.wire.is_empty()) {
            self.toast_error(
                "Nothing left to retry",
                "The prompt only mentioned a note that was deleted.",
            );
            return;
        }
        self.chat.reader.dismissed_error.remove(session_id);
        if let Some(error) = error {
            self.chat
                .reader
                .dismissed_error
                .insert(session_id.to_owned(), error);
        }
        self.acp_step(Event::RetryCrashedSession(session_id.to_owned(), wire));
    }

    /// The stopped dock's action: Sign in for a signed-out Codex chat opens the launcher;
    /// Retry after a failed resume; otherwise Resume chat.
    pub(crate) fn stopped_action(&mut self, session_id: &str) {
        let Some(session) = self.chat.acp.sessions.get(session_id) else {
            return;
        };
        let error = session.last_error.as_ref().and_then(Option::as_deref);
        if error == Some(CODEX_SIGNED_OUT) {
            let project = self
                .chat
                .acp
                .session_project_id(session_id)
                .map(str::to_owned);
            return self.open_new_chat(project.as_deref(), None, "stopped-chat-sign-in");
        }
        self.resume_stopped_chat(session_id);
    }

    /// The stopped dock's New chat: a new chat in the chat's project.
    pub(crate) fn stopped_new_chat(&mut self, session_id: &str) {
        let project = self
            .chat
            .acp
            .session_project_id(session_id)
            .map(str::to_owned);
        self.open_new_chat(project.as_deref(), None, "stopped-chat");
    }

    /// `useReloadChat`'s reload: background agents or commands still running ask first.
    pub(crate) fn reload_chat(&mut self, session_id: &str) {
        if self.chat.acp.reload_blocked_reason(session_id).is_some() {
            return;
        }
        let (agents, commands) = self.chat.acp.reload_background_work(session_id);
        if agents > 0 || commands > 0 {
            log::info!(
                "[acp.reloadChat] Reload asks to confirm: {agents} background agents and {commands} background commands running"
            );
            self.chat.lifecycle.reload_confirm = Some(ReloadConfirm {
                session_id: session_id.to_owned(),
                agents,
                commands,
            });
            self.overlays.open(RELOAD_CONFIRM);
            return;
        }
        self.acp_step(Event::ReloadChat(session_id.to_owned()));
    }

    /// The confirm's answer: Reload anyway reloads; anything else drops the request.
    pub(crate) fn settle_reload_confirm(&mut self, reload: bool) {
        self.overlays.close(RELOAD_CONFIRM);
        let Some(request) = self.chat.lifecycle.reload_confirm.take() else {
            return;
        };
        let running = format!(
            "{} background agents and {} background commands running",
            request.agents, request.commands
        );
        if reload {
            log::info!("[acp.reloadChat] Reload confirmed with {running}");
            self.acp_step(Event::ReloadChat(request.session_id));
        } else {
            log::info!("[acp.reloadChat] Reload cancelled: {running}");
        }
    }

    /// The agent config whose applied update this chat still waits on, and the new version
    /// (`PendingRestartBanner`): the index row's config, else the live reuse key's.
    pub(crate) fn pending_restart(&self, session_id: &str) -> Option<(String, String)> {
        let acp = &self.chat.acp;
        let session = acp.sessions.get(session_id)?;
        session.rest.get("cwd").and_then(Value::as_str)?;
        let indexed = acp
            .session_index
            .iter()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(session_id))
            .and_then(|e| e.get("agentConfigId").and_then(Value::as_str))
            .map(str::to_owned);
        let config = indexed.or_else(|| {
            acp.config_to_live_agent
                .iter()
                .find(|(_, live)| live.as_str() == Some(session.agent_id.as_str()))
                .map(|(key, _)| key.split('\0').next().unwrap_or_default().to_owned())
        })?;
        let version = acp
            .pending_restart_versions
            .get(&config)
            .and_then(Value::as_str)?
            .to_owned();
        Some((config, version))
    }

    /// The banner's Open new chat: a new chat with the same agent in the chat's folder.
    pub(crate) fn open_pending_restart_chat(&mut self, session_id: &str) {
        let Some((config, _)) = self.pending_restart(session_id) else {
            return;
        };
        if self.pending_restart_opening(&config) {
            return;
        }
        let project = self
            .chat
            .acp
            .session_project_id(session_id)
            .map(str::to_owned);
        self.open_new_chat(project.as_deref(), None, "pending-restart");
        // The launcher shows at once for the project on screen; another project shows it once
        // that project is on screen, and the banner says "Opening…" until then.
        if let Some(waiting) = self.new_chat.when_shown.clone() {
            self.chat.lifecycle.opening.insert(config, waiting);
        }
    }

    /// Whether the banner's Open new chat for `config` is still waiting on its launcher: a
    /// launcher another New chat replaced no longer counts.
    pub(crate) fn pending_restart_opening(&self, config: &str) -> bool {
        self.chat
            .lifecycle
            .opening
            .get(config)
            .is_some_and(|project| self.new_chat.when_shown.as_ref() == Some(project))
    }

    /// Notes when the link went down and when each chat's prompt started waiting, for the
    /// grace before the reconnect pill and the re-check show. Answers whether what shows
    /// changed, and when the next grace runs out.
    pub(crate) fn lifecycle_tick(&mut self, now: f64) -> (bool, Option<f64>) {
        let live = self.status == client::link::Status::Live;
        let ui = &mut self.chat.lifecycle;
        match (live, ui.down_since) {
            (true, _) => ui.down_since = None,
            (false, None) => ui.down_since = Some(now),
            (false, Some(_)) => {}
        }
        let waiting: Vec<String> = self
            .chat
            .acp
            .prompt_command_states
            .keys()
            .filter(|id| {
                self.chat
                    .acp
                    .sessions
                    .get(*id)
                    .is_some_and(|s| s.active_turn)
            })
            .cloned()
            .collect();
        let ui = &mut self.chat.lifecycle;
        ui.unconfirmed_since.retain(|id, _| waiting.contains(id));
        for id in waiting {
            ui.unconfirmed_since.entry(id).or_insert(now);
        }
        let pill = self.transport_pill_shown().is_some();
        let reconcile: std::collections::BTreeSet<String> = self
            .chat
            .lifecycle
            .unconfirmed_since
            .keys()
            .filter(|id| self.reconcile_shown(id).is_some())
            .cloned()
            .collect();
        let waiting = self.new_chat.when_shown.clone();
        let ui = &mut self.chat.lifecycle;
        let before = ui.opening.len();
        ui.opening
            .retain(|_, project| waiting.as_ref() == Some(project));
        let opened = ui.opening.len() != before;
        let changed = opened || pill != ui.pill_shown || reconcile != ui.reconcile_shown;
        ui.pill_shown = pill;
        ui.reconcile_shown = reconcile;
        let next = ui
            .down_since
            .into_iter()
            .chain(ui.unconfirmed_since.values().copied())
            .map(|since| since + RECONNECT_GRACE_S)
            .filter(|due| *due > now)
            .reduce(f64::min);
        (changed, next)
    }

    /// The reconnect pill: the link has been down past the grace, or the host is offline.
    pub(crate) fn transport_pill_shown(&self) -> Option<bool> {
        let since = self.chat.lifecycle.down_since?;
        let host_offline = matches!(
            self.status,
            client::link::Status::Halted { .. } | client::link::Status::Stopped
        );
        (host_offline || self.now - since >= RECONNECT_GRACE_S).then_some(host_offline)
    }

    /// The prompt re-check of the chat, once its prompt has waited past the grace:
    /// (checking, outcome unknown).
    pub(crate) fn reconcile_shown(&self, session_id: &str) -> Option<(bool, bool)> {
        let since = *self.chat.lifecycle.unconfirmed_since.get(session_id)?;
        if self.now - since < RECONNECT_GRACE_S {
            return None;
        }
        let state = self.chat.acp.prompt_command_states.get(session_id)?;
        let flag = |key: &str| state.get(key).and_then(Value::as_bool).unwrap_or(false);
        Some((flag("checking"), flag("outcomeUnknown")))
    }

    /// The prompt notice's re-check: ask the host about the same turn again.
    pub(crate) fn recheck_prompt(&mut self, session_id: &str) {
        self.acp_step(Event::RecheckPromptCommand(session_id.to_owned()));
    }
}

#[cfg(test)]
impl crate::chat::ChatUi {
    /// The request of the resume in flight for `session_id`.
    pub(crate) fn lifecycle_resume_for_test(&self, session_id: &str) -> Option<u64> {
        self.lifecycle
            .resumes
            .iter()
            .find(|(_, s)| *s == session_id)
            .map(|(r, _)| *r)
    }
}
