//! The goal an OpenCode chat works toward. The host sends it as `goal` on a
//! `session_info_update` (`null` clears it) and in the history payload. Only the host's
//! OpenCode adapter writes that field, so its presence is the gate: a reopened chat shows
//! its goal before an agent runs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::{Session, SessionStatus};
use super::{Effect, SessionInfoUpdateEvent, State};

const SOURCE: &str = "acp.opencodeGoal";
/// Where the chat's record keeps its goal.
const KEY: &str = "goal";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GoalStatus {
    Active,
    Paused,
    Complete,
}

impl GoalStatus {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Paused => "Paused",
            Self::Complete => "Done",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    #[serde(default)]
    pub id: String,
    pub objective: String,
    pub status: GoalStatus,
    /// Why the goal last changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default)]
    pub rounds: u64,
    #[serde(default)]
    pub max_rounds: u64,
}

/// What the user can do with a goal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalControl {
    Pause,
    Resume,
    Clear,
}

impl GoalControl {
    pub const ALL: [Self; 3] = [Self::Pause, Self::Resume, Self::Clear];

    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Clear => "clear",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::Clear => "Clear",
        }
    }

    /// The prompt that runs it.
    #[must_use]
    pub fn command(self) -> String {
        format!("/goal {}", self.word())
    }

    fn of(blocks: &[Value]) -> Option<Self> {
        let [block] = blocks else { return None };
        let word = block.get("text")?.as_str()?.trim().strip_prefix("/goal ")?.trim();
        Self::ALL.into_iter().find(|control| control.word().eq_ignore_ascii_case(word))
    }
}

impl Goal {
    fn read(value: &Value) -> Option<Self> {
        Self::deserialize(value).ok().filter(|goal| !goal.objective.trim().is_empty())
    }

    /// "Round 3 of 50".
    #[must_use]
    pub fn rounds_label(&self) -> String {
        if self.max_rounds > 0 { format!("Round {} of {}", self.rounds, self.max_rounds) } else { format!("Round {}", self.rounds) }
    }

    /// The controls OpenCode accepts in this state.
    #[must_use]
    pub fn controls(&self) -> &'static [GoalControl] {
        match self.status {
            GoalStatus::Active => &[GoalControl::Pause, GoalControl::Clear],
            GoalStatus::Paused => &[GoalControl::Resume, GoalControl::Clear],
            GoalStatus::Complete => &[GoalControl::Clear],
        }
    }
}

/// How the compactions of each chat ended, so the Compact button learns of one that began
/// and ended between two frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Compactions(BTreeMap<String, crate::compact::Outcome>);

impl State {
    /// The goal of the chat. Nothing drives the goal of a stopped chat: OpenCode pauses it
    /// when the chat opens again.
    #[must_use]
    pub fn goal(&self, session_id: &str) -> Option<Goal> {
        let session = self.sessions.get(session_id)?;
        let mut goal = Goal::read(session.rest.get(KEY)?)?;
        let stopped = matches!(session.status, SessionStatus::Closed | SessionStatus::Error) && !session.active_turn;
        if stopped && goal.status == GoalStatus::Active {
            goal.status = GoalStatus::Paused;
            goal.reason = Some("The chat stopped while the goal was active".into());
        }
        Some(goal)
    }

    /// The last compaction that ended in the chat.
    #[must_use]
    pub fn compaction_outcome(&self, session_id: &str) -> Option<crate::compact::Outcome> {
        self.book.compactions.0.get(session_id).copied()
    }

    /// A goal control waits in the queue or runs.
    #[must_use]
    pub fn goal_control_pending(&self, session_id: &str) -> bool {
        let queued = self.prompt_queues.get(session_id).is_some_and(|queue| {
            queue.iter().any(|item| item.get("blocks").and_then(Value::as_array).is_some_and(|blocks| GoalControl::of(blocks).is_some()))
        });
        queued
            || (self.sessions.get(session_id).is_some_and(turn_open)
                && self.messages.get(session_id).and_then(|list| list.iter().rev().find(|m| m.role == super::types::Role::User)).is_some_and(|m| GoalControl::of(&m.blocks).is_some()))
    }

    /// Whether `blocks` stop or steer a goal. OpenCode runs a goal outside a prompt turn and
    /// takes these commands while it works, so they do not wait for that work to end.
    pub(crate) fn is_goal_control(&self, session_id: &str, blocks: &[Value]) -> bool {
        GoalControl::of(blocks).is_some() && self.is_opencode(session_id)
    }

    pub(crate) fn note_opencode_status(&mut self, event: &SessionInfoUpdateEvent, fx: &mut Vec<Effect>) {
        let id = event.session_id.as_str();
        if let Some(notice) = &event.compaction
            && matches!(notice.status.as_str(), "completed" | "failed")
            && self.is_opencode(id)
        {
            let count = self.compaction_outcome(id).map_or(1, |last| last.count + 1);
            self.book.compactions.0.insert(id.to_owned(), crate::compact::Outcome { count, failed: notice.status == "failed" });
        }
        if let Some(goal) = &event.goal {
            self.set_goal(id, goal.as_ref(), fx);
        }
    }

    pub(crate) fn install_goal(&mut self, session_id: &str, payload: &Value, fx: &mut Vec<Effect>) {
        if let Some(goal) = payload.get(KEY).filter(|goal| !goal.is_null()) {
            self.set_goal(session_id, Some(goal), fx);
        }
    }

    fn set_goal(&mut self, session_id: &str, goal: Option<&Value>, fx: &mut Vec<Effect>) {
        let Some(session) = self.sessions.get_mut(session_id) else { return };
        let Some(goal) = goal else {
            if session.rest.remove(KEY).is_some() {
                fx.push(Effect::info(SOURCE, format!("[acp-opencode] goal cleared in session {session_id}")));
            }
            return;
        };
        match Goal::read(goal) {
            Some(goal) => {
                fx.push(Effect::info(SOURCE, format!("[acp-opencode] goal {} in session {session_id}", goal.status.label())));
                session.rest.insert(KEY.into(), serde_json::to_value(goal).unwrap_or(Value::Null));
            }
            None => fx.push(Effect::warn(SOURCE, format!("[acp-opencode] ignored an unreadable goal in session {session_id}"))),
        }
    }
}

/// Whether only a prompt turn holds the chat busy.
#[must_use]
pub fn turn_open(session: &Session) -> bool {
    session.active_turn || session.open_turn_id.as_deref().is_some_and(|id| !id.is_empty())
}

/// Whether the chat can take a goal control now.
#[must_use]
pub fn controllable(session: &Session) -> bool {
    session.status == SessionStatus::Active
}

#[cfg(test)]
#[path = "opencode_goal_tests.rs"]
mod tests;
