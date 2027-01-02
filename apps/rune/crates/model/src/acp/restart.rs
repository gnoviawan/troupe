//! Moving a chat onto a new agent process without closing its tab: "Reload this chat"
//! (`reloadAgentChat` and `reloadChatBlockedReason` in `stores/reload-chat.ts`, with the
//! confirm text of `ReloadChatConfirmDialog`) and the Retry of a crashed or stopped chat
//! (`retryCrashedSession` in `slices/session.ts`).
//!
//! Both release the old process first: they stop it, or close only this chat on it when other
//! chats still run there (`liveSiblingCount`). Then they reopen the chat from its history on a
//! new process (`openHistorySession` with `forceNewAgent`). A Retry then sends the last user
//! prompt again without a second bubble. While a restart runs, a close the old process
//! announces keeps the transcript (`reloadInFlight`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::agent_commands::Killer;
use super::history::{OpenHistoryOptions, OpenWaiter};
use super::host_error::HostError;
use super::older::is_persisted_twin;
use super::queries::{is_background_work_block, last_own_user_prompt, last_own_user_prompt_blocks};
use super::types::{ChatMessage, SessionStatus};
use super::{Effect, Env, State};

const SOURCE: &str = "acp.reloadChat";
const RETRY_SOURCE: &str = "acp.retryCrashedSession";

const CANNOT_REOPEN: &str = "This agent cannot reload a chat. Open a new chat to use the new settings.";
const BACKGROUND_AGENTS_RUNNING: &str = "Background agents are still running. Wait until they finish, or stop the reply.";

/// Which restart runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Reload,
    Retry,
    /// The agent lost the session before it took a prompt (`lost_session`).
    Recover,
}

#[derive(Clone, Debug, PartialEq)]
struct Restart {
    /// Names the restart's kill (`Killer::Restart`).
    id: u64,
    kind: Kind,
    /// When the restart began: the old process's subagents end then.
    started: f64,
    /// A Retry's wire for the last prompt, built by the client.
    wire: Option<RetryWire>,
    /// What the chat showed when a Retry began: its last own prompt is the one to send again.
    shown: Vec<ChatMessage>,
    /// Another device went on with the chat: nothing of it runs again.
    superseded: bool,
    /// The host continued the chat in this fresh session: the prompt to send there.
    moved: Option<Option<Vec<Value>>>,
}

/// The wire a client built for a chat's last prompt (`retryWireBlocks`), beside the display
/// blocks it built it from: a resend uses it only while that is still the last prompt.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct RetryWire {
    pub display: Vec<Value>,
    pub wire: Vec<Value>,
}

/// The restarts in flight, by session.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RestartBook {
    seq: u64,
    runs: BTreeMap<String, Restart>,
    /// Chats whose last prompt came from another device while they were stopped here.
    continued: BTreeSet<String>,
    /// Reopens that finished during the step, handled once it ends.
    pub(crate) done: Vec<(u64, Option<HostError>)>,
}

impl RestartBook {
    /// Runs for each new last prompt of a chat, and when its transcript goes. A prompt that lands
    /// while the chat is stopped here is another device's, not the one that failed
    /// (`chatsContinuedElsewhere`).
    pub(super) fn set_continued(&mut self, session_id: &str, continued: bool) {
        if continued {
            self.continued.insert(session_id.to_owned());
        } else {
            self.continued.remove(session_id);
        }
    }
}

/// `stoppedWorkText`: what a reload stops, as its confirm says it.
#[must_use]
pub fn reload_confirm_text(agents: usize, commands: usize) -> String {
    let agent_count = if agents == 1 { "1 background agent".to_owned() } else { format!("{agents} background agents") };
    let command_count = if commands == 1 { "1 command".to_owned() } else { format!("{commands} commands") };
    if commands == 0 {
        let verb = if agents == 1 { "is" } else { "are" };
        return format!(
            "{agent_count} {verb} still running. A reload starts a new agent process, and the running agents stop. Their reports do not come back to this chat."
        );
    }
    if agents == 0 {
        return if commands == 1 {
            format!(
                "{command_count} is still running in the background. A reload starts a new agent process, and the command stops. Its output does not come back to this chat."
            )
        } else {
            format!(
                "{command_count} are still running in the background. A reload starts a new agent process, and the commands stop. Their output does not come back to this chat."
            )
        };
    }
    format!(
        "{agent_count} and {command_count} are still running. A reload starts a new agent process, and they stop. Their results do not come back to this chat."
    )
}

impl State {
    /// `liveSiblingCount`: other open chats on `agent_id`, those that this page has not loaded
    /// included. Releasing `session_id` may stop the process only when this is 0.
    #[must_use]
    pub fn live_sibling_count(&self, session_id: &str, agent_id: &str) -> usize {
        self.sessions
            .values()
            .filter(|other| {
                other.id != session_id
                    && other.agent_id == agent_id
                    && other.status != SessionStatus::Closed
                    && !self.book.ephemeral_sessions.contains(&other.id)
            })
            .count()
            + self.unloaded_sibling_count(session_id, agent_id)
    }

    /// Other chats that `agent_id` had when this page took it over from the host, and that this
    /// page has not loaded: one can run a turn for another device.
    #[must_use]
    pub fn unloaded_sibling_count(&self, session_id: &str, agent_id: &str) -> usize {
        let chats = self.book.adopted_chats.get(agent_id).into_iter().flatten();
        chats.filter(|id| *id != session_id && !self.sessions.contains_key(*id)).count()
    }

    /// A reload of the chat is running (`reloadingChatIds`).
    #[must_use]
    pub fn is_reloading(&self, session_id: &str) -> bool {
        self.book.restarts.runs.get(session_id).is_some_and(|run| run.kind == Kind::Reload)
    }

    /// A Retry of the crashed chat is running (`inFlightCrashedRetries`).
    #[must_use]
    pub fn is_retrying_crashed(&self, session_id: &str) -> bool {
        self.book.restarts.runs.get(session_id).is_some_and(|run| run.kind != Kind::Reload)
    }

    /// The background agents and commands still running in the chat, which a reload stops
    /// and so asks about first (`useReloadChat`).
    #[must_use]
    pub fn reload_background_work(&self, session_id: &str) -> (usize, usize) {
        let commands = self.sessions.get(session_id).map_or(0, super::switch::running_background_command_count);
        (self.running_background_subagent_count(session_id), commands)
    }

    /// `reloadChatBlockedReason`: why Reload this chat is unavailable, `None` when it is enabled.
    #[must_use]
    pub fn reload_blocked_reason(&self, session_id: &str) -> Option<&'static str> {
        let Some(session) = self.sessions.get(session_id) else {
            return Some("This chat is not open.");
        };
        if self.book.ephemeral_sessions.contains(session_id) || self.is_failed_launch(session_id) {
            return Some("This chat cannot be reloaded.");
        }
        if !matches!(session.status, SessionStatus::Active | SessionStatus::Error) {
            return Some("This chat is not ready to reload.");
        }
        // Background agents and commands alone do not block: the reload asks to stop them.
        let blocked = self.switch_blocked_reason(session_id);
        if blocked.is_some() && !is_background_work_block(blocked) {
            return Some(if self.runs_background_subagents(session_id) {
                BACKGROUND_AGENTS_RUNNING
            } else {
                "Wait until this reply finishes."
            });
        }
        // A Retry's release or reopen is a restart too; a reload now would start a second one.
        if self.book.restarts.runs.contains_key(session_id) {
            return Some("This chat is reloading.");
        }
        let capabilities = self.agents.get(&session.agent_id).and_then(|agent| agent.get("capabilities")).filter(|caps| !caps.is_null());
        if capabilities.is_some_and(|capabilities| !can_reopen(capabilities)) {
            return Some(CANNOT_REOPEN);
        }
        None
    }

    /// `reloadAgentChat`: release the chat's process, then reopen the chat on a new one. The
    /// tab and the transcript stay, and the last prompt is not sent again.
    pub(crate) fn reload_chat(&mut self, session_id: String, env: &Env<'_>, fx: &mut Vec<Effect>) {
        if let Some(blocked) = self.reload_blocked_reason(&session_id) {
            return fx.push(Effect::Toast { level: "error".into(), message: blocked.to_owned(), detail: None });
        }
        let agent_id = self.sessions[&session_id].agent_id.clone();
        let siblings = self.live_sibling_count(&session_id, &agent_id);
        fx.push(Effect::info(SOURCE, format!("Reloading a chat on a new agent process (other chats {siblings})")));
        self.release(session_id, agent_id, siblings, Kind::Reload, env, fx);
    }

    /// `retryCrashedSession`: a crashed, stopped or retired chat starts again on a new process
    /// and gets its last user prompt again. A second Retry while one runs does nothing.
    pub(crate) fn retry_crashed_session(&mut self, session_id: String, wire: Option<RetryWire>, env: &Env<'_>, fx: &mut Vec<Effect>) {
        if self.book.restarts.runs.contains_key(&session_id) {
            return;
        }
        let Some(session) = self.sessions.get(&session_id) else {
            return fx.push(Effect::Toast { level: "error".into(), message: "Could not retry. Try again.".into(), detail: None });
        };
        let agent_id = session.agent_id.clone();
        // A turn error retired the agent, but the process still runs and owns the chat.
        let retired = !matches!(session.status, SessionStatus::Error | SessionStatus::Closed)
            && (self.agent_status.get(&agent_id).and_then(Value::as_str) == Some("error") || self.opencode_needs_new_process(&session_id));
        // Another device's turn runs on that agent: a release would stop it.
        if retired && session.turn_busy() && self.book.restarts.continued.contains(&session_id) {
            return fx.push(Effect::Toast { level: "error".into(), message: "Could not retry. Try again.".into(), detail: None });
        }
        fx.push(Effect::info(RETRY_SOURCE, "Retrying a stopped chat on a new agent process".into()));
        if retired {
            let siblings = self.live_sibling_count(&session_id, &agent_id);
            self.release(session_id.clone(), agent_id, siblings, Kind::Retry, env, fx);
            return self.set_retry_prompt(&session_id, wire);
        }
        self.begin_restart(&session_id, Kind::Retry, env);
        self.set_retry_prompt(&session_id, wire);
        self.reopen_restarted(session_id, fx);
    }

    fn begin_restart(&mut self, session_id: &str, kind: Kind, env: &Env<'_>) -> u64 {
        let book = &mut self.book.restarts;
        book.seq += 1;
        book.runs.insert(session_id.to_owned(), Restart { id: book.seq, kind, started: env.now, wire: None, shown: Vec::new(), superseded: false, moved: None });
        book.seq
    }

    /// The last prompt of a restarting chat may be another device's: nothing is sent again.
    pub(super) fn supersede_restart(&mut self, session_id: &str) {
        if let Some(run) = self.book.restarts.runs.get_mut(session_id) {
            run.superseded = true;
        }
    }

    /// The host continued a restarting chat in the fresh session `to`.
    pub(super) fn move_restart(&mut self, from: &str, to: &str, before: &[ChatMessage]) {
        let Some(mut run) = self.book.restarts.runs.remove(from) else { return };
        self.move_signed_in_reload(from, to);
        if run.kind != Kind::Reload {
            let prompt = last_own_user_prompt_blocks(before).or_else(|| last_own_user_prompt_blocks(&run.shown));
            run.moved = Some(match &run.wire {
                Some(wire) if run.kind == Kind::Recover => Some(wire.display.clone()),
                _ => prompt.filter(|blocks| !blocks.is_empty()).map(<[Value]>::to_vec),
            });
            self.suppress_queue_flush.remove(from);
            self.suppress_queue_flush.insert(to.to_owned(), Value::Bool(true));
        }
        self.book.restarts.runs.insert(to.to_owned(), run);
    }

    fn set_retry_prompt(&mut self, session_id: &str, wire: Option<RetryWire>) {
        let shown = self.messages.get(session_id).cloned().unwrap_or_default();
        let restarts = &mut self.book.restarts;
        if let Some(run) = restarts.runs.get_mut(session_id) {
            run.wire = wire;
            run.shown = shown;
            run.superseded |= restarts.continued.contains(session_id);
        }
    }

    /// `withFailedPromptLast`: the prompt that failed, the last one the chat showed, is its last
    /// one again. A full disk can keep it out of the saved history, which then ends on older work:
    /// it goes back in at the end. False when the history ends on something the chat never showed:
    /// the chat went on elsewhere.
    pub(super) fn restore_failed_prompt(&mut self, session_id: &str, shown: &[ChatMessage]) -> bool {
        // A chat that was closed meanwhile has no transcript to put the prompt in.
        let (Some(failed), Some(messages)) = (last_own_user_prompt(shown), self.messages.get_mut(session_id)) else {
            return true;
        };
        // A long turn leaves no prompt in the tail that the chat reopens with.
        if let Some(end) = last_own_user_prompt(messages).or(messages.last()) {
            let resent_from = |row: &ChatMessage| row.rest.get("resentFrom").and_then(Value::as_str) == Some(end.id.as_str());
            // Another device can send the same text: two turns are two prompts.
            let two_turns = |row: &ChatMessage| row.id.starts_with("turn:") && end.id.starts_with("turn:");
            let same_id = shown.iter().rfind(|row| row.id == end.id || resent_from(row));
            let known = same_id.or_else(|| shown.iter().rfind(|row| !two_turns(row) && is_persisted_twin(end, row, false)));
            match known {
                None => return false,
                Some(known) if known.id == failed.id => return true,
                Some(_) => {}
            }
        }
        let mut failed = failed.clone();
        failed.seq = Some(self.book.next_seq());
        failed.host_seq = None;
        messages.push(failed);
        true
    }

    fn release(&mut self, session_id: String, agent_id: String, siblings: usize, kind: Kind, env: &Env<'_>, fx: &mut Vec<Effect>) {
        let id = self.begin_restart(&session_id, kind, env);
        if siblings == 0 {
            self.kill_agent(agent_id, Killer::Restart(id), fx);
        } else {
            fx.push(Effect::CloseAgentSession { agent_id, session_id });
        }
    }

    /// The close of a restarting chat on its old process was answered: the restart goes on,
    /// as it does when the close fails. False when no restart owns the chat.
    pub(crate) fn on_restart_close(&mut self, session_id: &str, failure: Option<&str>, fx: &mut Vec<Effect>) -> bool {
        if !self.book.restarts.runs.contains_key(session_id) {
            return false;
        }
        if let Some(message) = failure {
            fx.push(Effect::warn(SOURCE, format!("Could not close a chat on its old process before the restart: {message}")));
        }
        self.reopen_restarted(session_id.to_owned(), fx);
        true
    }

    /// The old process of a restarting chat was stopped, or could not be: a Reload stops there
    /// and says why; a Retry goes on.
    pub(crate) fn on_restart_kill(&mut self, id: u64, failure: Option<String>, fx: &mut Vec<Effect>) {
        let Some((session_id, run)) = self.book.restarts.runs.iter().find(|(_, run)| run.id == id) else {
            return;
        };
        let session_id = session_id.clone();
        if let (Kind::Reload, Some(message)) = (run.kind, failure) {
            self.book.restarts.runs.remove(&session_id);
            self.drop_signed_in_reload(&session_id);
            fx.push(Effect::warn(SOURCE, format!("Reload of a chat failed: {message}")));
            return fx.push(Effect::Toast { level: "error".into(), message, detail: None });
        }
        self.reopen_restarted(session_id, fx);
    }

    /// The old process let go: the chat closes and reopens on a new process. A Retry holds the
    /// queue so the failed prompt keeps its place ahead of it.
    fn reopen_restarted(&mut self, session_id: String, fx: &mut Vec<Effect>) {
        let Some(run) = self.book.restarts.runs.get(&session_id).cloned() else {
            return;
        };
        if let Some(session) = self.sessions.get_mut(&session_id) {
            session.status = SessionStatus::Closed;
            session.active_turn = false;
            session.open_turn_id = None;
            session.last_error = Some(None);
            session.last_error_code = Some(None);
            session.last_error_data = None;
        }
        match run.kind {
            Kind::Reload => self.cancel_running_subagents(std::slice::from_ref(&session_id), run.started, fx),
            Kind::Retry | Kind::Recover => {
                self.suppress_queue_flush.insert(session_id.clone(), Value::Bool(true));
            }
        }
        let options = OpenHistoryOptions { force_new_agent: true, ..Default::default() };
        self.open_history_for(session_id, Some(options), OpenWaiter::Restart(run.id), fx);
    }

    /// A close from the old process of a restarting chat: the chat stays, closed, for the
    /// reopen that follows (`reloadInFlight` in `_onSessionClosed`). True when it was one.
    pub(crate) fn on_restarting_session_closed(&mut self, session_id: &str, agent_id: Option<&str>) -> bool {
        if !self.book.restarts.runs.contains_key(session_id) {
            return false;
        }
        if let Some(session) = self.sessions.get_mut(session_id)
            && agent_id.is_none_or(|agent| agent == session.agent_id)
        {
            if session.status != SessionStatus::Error {
                session.status = SessionStatus::Closed;
            }
            session.active_turn = false;
            session.open_turn_id = None;
            session.replaying = Some(None);
        }
        true
    }

    /// The reopens of restarting chats that finished: a Reload is done; a Retry sends the last
    /// user prompt again on the reopened chat, then lets the queue go.
    pub(crate) fn after_restarts(&mut self, env: &mut Env<'_>, fx: &mut Vec<Effect>) {
        for (id, error) in std::mem::take(&mut self.book.restarts.done) {
            let runs = &mut self.book.restarts.runs;
            let Some(session_id) = runs.iter().find(|(_, run)| run.id == id).map(|(session, _)| session.clone()) else {
                continue;
            };
            let Some(run) = runs.remove(&session_id) else {
                continue;
            };
            let reopened = error.is_none()
                && !run.superseded
                && self.sessions.get(&session_id).is_some_and(|session| session.status == SessionStatus::Active);
            match run.kind {
                Kind::Reload => {
                    match &error {
                        Some(error) => fx.push(Effect::warn(SOURCE, format!("Reload of a chat failed: {}", error.message))),
                        None if reopened => fx.push(Effect::info(SOURCE, "Reloaded a chat".into())),
                        None => {}
                    }
                    self.signed_in_reload_ended(&session_id, reopened, run.superseded, fx);
                }
                Kind::Retry | Kind::Recover if let Some(prompt) = run.moved.clone() => {
                    self.suppress_queue_flush.remove(&session_id);
                    if let (true, Some(display)) = (reopened, prompt) {
                        match run.wire.filter(|wire| wire.display == display) {
                            Some(wire) => self.queue_first(&session_id, &wire.wire, Some(&display), env),
                            None if has_pill_tokens(&display) => fx.push(Effect::Toast {
                                level: "error".into(),
                                message: "Could not retry. Try again.".into(),
                                detail: None,
                            }),
                            None => self.queue_first(&session_id, &display, None, env),
                        }
                    }
                    self.flush_next_queued_prompt(&session_id, env, fx);
                }
                Kind::Recover => {
                    self.recovered(&session_id, run, error.map(|error| error.message), env, fx);
                }
                Kind::Retry => {
                    let continued = run.superseded || self.book.restarts.continued.contains(&session_id);
                    // Also when the reopen failed: the prompt must not leave the screen.
                    let went_on = continued
                        || (self.sessions.contains_key(&session_id) && !self.restore_failed_prompt(&session_id, &run.shown));
                    if error.is_some() || went_on {
                        fx.push(Effect::Toast { level: "error".into(), message: "Could not retry. Try again.".into(), detail: None });
                    }
                    let blocks = self
                        .messages
                        .get(&session_id)
                        .and_then(|messages| last_own_user_prompt_blocks(messages))
                        .filter(|blocks| !blocks.is_empty())
                        .map(<[Value]>::to_vec);
                    if let (true, Some(display)) = (reopened && !went_on, blocks) {
                        match run.wire.filter(|wire| wire.display == display) {
                            Some(wire) => self.resend_last_prompt(&session_id, wire.wire, display, env, fx),
                            // Pill tokens are private-use characters the agent cannot read:
                            // without a wire built for this prompt, nothing goes.
                            None if has_pill_tokens(&display) => fx.push(Effect::Toast {
                                level: "error".into(),
                                message: "Could not retry. Try again.".into(),
                                detail: None,
                            }),
                            None => self.resend_last_prompt(&session_id, display.clone(), display, env, fx),
                        }
                    }
                    self.suppress_queue_flush.remove(&session_id);
                    self.flush_next_queued_prompt(&session_id, env, fx);
                }
            }
        }
    }
}

/// Whether display blocks carry composer pill tokens (private-use characters U+E000-U+E00F).
fn has_pill_tokens(display: &[Value]) -> bool {
    display.iter().any(|block| {
        block.get("type").and_then(Value::as_str) == Some("text")
            && block.get("text").and_then(Value::as_str).is_some_and(|text| text.chars().any(|c| ('\u{E000}'..='\u{E00F}').contains(&c)))
    })
}

/// `agentCanReopenChat`: the agent can resume or load a session (`decideResume` on a
/// connected agent is not `local`).
fn can_reopen(capabilities: &Value) -> bool {
    capabilities.pointer("/sessionCapabilities/resume").is_some_and(|resume| !resume.is_null())
        || capabilities.get("loadSession") == Some(&Value::Bool(true))
}

#[path = "lost_session.rs"]
pub(crate) mod lost_session;

#[cfg(test)]
impl super::Book {
    /// The id of the restart running for `session_id`.
    pub(crate) fn restarts_for_test(&self, session_id: &str) -> u64 {
        self.restarts.runs[session_id].id
    }
}
