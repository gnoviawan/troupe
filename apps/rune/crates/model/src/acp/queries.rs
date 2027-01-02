//! The store's read-only helpers that views call: one-line predicates over
//! `State` or a value the view already holds.

use serde_json::Value;

use super::State;
use super::create::QUICK_CHAT_PROJECT;
use super::reuse_key::parse_reuse_key;
use super::session::RESUME_FAILED_PREFIX;
use super::splice::SPLICE_PREFIX;
use super::switch::{COMMANDS_BLOCK, SUBAGENTS_BLOCK};
use super::types::{ChatMessage, Role};

/// `isBackgroundWorkBlock`: only background subagents or commands block the
/// switch.
pub fn is_background_work_block(reason: Option<&str>) -> bool {
    matches!(reason, Some(SUBAGENTS_BLOCK | COMMANDS_BLOCK))
}

/// `isResumeFailureError`: `lastError` records a failed resume, not a turn
/// note.
pub fn is_resume_failure_error(last_error: Option<&str>) -> bool {
    last_error.is_some_and(|error| error.starts_with(RESUME_FAILED_PREFIX))
}

/// `hasModelRelevantOptionsCache`: the cached options list models, or a
/// model config option with choices.
pub fn has_model_relevant_options_cache(entry: Option<&Value>) -> bool {
    let Some(entry) = entry else {
        return false;
    };
    let listed = |value: Option<&Value>| {
        value
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
    };
    if listed(entry.pointer("/models/availableModels")) {
        return true;
    }
    entry["configOptions"].as_array().is_some_and(|options| {
        options
            .iter()
            .any(|option| option["category"] == "model" && listed(option.get("options")))
    })
}

/// `configIdFromReuseKey`.
pub fn config_id_from_reuse_key(key: &str) -> &str {
    parse_reuse_key(key).config_id
}

/// The `rest` key under which a restored or echoed prompt keeps the skills its wire framing
/// named, as `[{ "name", "path" }]`.
pub(crate) const WIRE_SKILLS_KEY: &str = "wireSkills";

/// The skills (name, `SKILL.md` path) a restored or echoed user prompt was framed with. The
/// display blocks show them as chips without a path, so a Retry takes the paths from here and
/// sends the original skills header again.
#[must_use]
pub fn wire_skills(message: &ChatMessage) -> Vec<(String, String)> {
    message
        .rest
        .get(WIRE_SKILLS_KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|skill| {
            Some((
                skill.get("name")?.as_str()?.to_owned(),
                skill.get("path")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// A user message that opened its turn: not a subagent wake and not steered (a steer joined a
/// running turn instead of opening one, so Retry re-sends the turn's prompt, as
/// `useLastUserBlocks` does).
#[must_use]
pub fn opens_turn(message: &ChatMessage) -> bool {
    super::subagent_update::is_user_turn(message) && message.rest.get("steered").and_then(Value::as_bool) != Some(true)
}

/// A user prompt of this chat's own: one that opened its turn, not spliced pre-switch history.
pub(super) fn own_prompt(message: &ChatMessage) -> bool {
    opens_turn(message) && !message.id.starts_with(SPLICE_PREFIX)
}

/// The chat's last user prompt that is neither a subagent wake nor spliced pre-switch history.
#[must_use]
pub fn last_own_user_prompt(messages: &[ChatMessage]) -> Option<&ChatMessage> {
    messages
        .iter()
        .rev()
        .find(|message| own_prompt(message))
}

/// `lastOwnUserPromptBlocks`: the blocks of the chat's last user prompt that
/// is neither a subagent wake nor spliced pre-switch history.
pub fn last_own_user_prompt_blocks(messages: &[ChatMessage]) -> Option<&[Value]> {
    last_own_user_prompt(messages).map(|message| message.blocks.as_slice())
}

/// The id of the chat's last own user prompt (the turn a stopped chat's Retry sends again).
pub fn last_own_user_prompt_id(messages: &[ChatMessage]) -> Option<&str> {
    messages
        .iter()
        .rev()
        .find(|message| own_prompt(message))
        .map(|message| message.id.as_str())
}

impl State {
    /// `isEphemeralAcpSession`: a warm-pool or other backend session that is
    /// not a saved chat.
    pub fn is_ephemeral_session(&self, session_id: &str) -> bool {
        self.book.ephemeral_sessions.contains(session_id)
    }

    /// `isAnyAgentAuthInFlight`.
    pub fn is_any_agent_auth_in_flight(&self) -> bool {
        !self.book.auth_flights.is_empty()
    }

    /// `sessionProjectId`: the live record's project, else its index entry's.
    /// An empty id and the unassigned sentinel name no project.
    pub fn session_project_id(&self, session_id: &str) -> Option<&str> {
        fn project(value: Option<&Value>) -> Option<&str> {
            value.and_then(Value::as_str).filter(|id| !id.is_empty())
        }
        let live = self
            .sessions
            .get(session_id)
            .and_then(|session| project(session.rest.get("projectId")));
        let project_id = live.or_else(|| {
            self.session_index
                .iter()
                .find(|entry| entry.get("id").and_then(Value::as_str) == Some(session_id))
                .and_then(|entry| project(entry.get("projectId")))
        })?;
        (project_id != QUICK_CHAT_PROJECT).then_some(project_id)
    }
}

/// The switch gate as the composer's agent menu shows it (`useSwitchGate`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SwitchGate {
    /// The busy gate refuses a switch now.
    pub blocked: bool,
    /// A turn runs (`sessionTurnBusy`).
    pub turn_running: bool,
    /// The running turn is all that blocks, so cancel-then-switch can clear it.
    pub turn_busy: bool,
}

impl State {
    /// `useSwitchGate`.
    pub fn switch_gate(&self, session_id: &str) -> SwitchGate {
        let turn_running = self.sessions.get(session_id).is_some_and(|s| s.turn_busy());
        let besides = self.switch_blocked_besides_turn(session_id).is_some();
        SwitchGate {
            blocked: turn_running || besides,
            turn_running,
            turn_busy: turn_running && !besides,
        }
    }

    /// `runsProjectAccount`: the chat's agent was spawned with the launch its
    /// config and Project resolve to now (an agent the model did not spawn
    /// counts as current).
    pub fn runs_project_account(&self, session_id: &str, config_id: &str) -> bool {
        let Some(session) = self.sessions.get(session_id) else { return false };
        let cwd = session.rest.get("cwd").and_then(Value::as_str).unwrap_or_default();
        let project = session.rest.get("projectId").and_then(Value::as_str);
        self.runs_current_account(&session.agent_id, config_id, cwd, project)
    }

    /// The warm session an armed switch prepared for its target
    /// (`preparedSessions[prepareChatKey(toConfigId, cwd)]`), whose models
    /// the composer shows until the switch runs.
    pub fn switch_target_session(&self, session_id: &str) -> Option<&super::types::Session> {
        let session = self.sessions.get(session_id)?;
        let target = session.rest.get("switching")?.get("toConfigId")?.as_str()?;
        let cwd = session.rest.get("cwd").and_then(Value::as_str).unwrap_or_default();
        let key = super::warm::prepare_chat_key(target, cwd, None);
        self.sessions.get(self.prepared_sessions.get(&key)?)
    }
}
