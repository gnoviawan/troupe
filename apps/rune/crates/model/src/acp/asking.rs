//! `askingOrchestratedSubagent`: which orchestrated child of a chat a pending approval
//! belongs to. The join is client-side: the request's `agentId` is the child host agent's,
//! and the chat's dispatch cards carry the child's record (`subagent`, lifted by ingest).

use serde_json::Value;

use super::State;

/// The asking child as the permission card names it (`AskingChild`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskingChild {
    /// The child agent's display name ("Codex").
    pub name: String,
    /// The child agent's host id and persisted config id, for its glyph.
    pub agent_id: String,
    pub config_id: Option<String>,
    /// The dispatch's title ("Explore the router").
    pub title: String,
    /// The child runs in its own worktree (`workspace.mode === 'worktree'`).
    pub worktree: bool,
}

impl State {
    /// The first running (or waiting) dispatch of `session_id` whose child agent is
    /// `agent_id`; None for the chat's own agent or a settled child.
    pub fn asking_subagent(&self, session_id: &str, agent_id: &str) -> Option<AskingChild> {
        let calls = self.tool_calls.get(session_id)?;
        calls.iter().find_map(|call| {
            let record = call.get("subagent").filter(|r| !r.is_null())?;
            let agent = record.get("agent").filter(|a| !a.is_null())?;
            let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
            if text(agent, "agentId").as_deref() != Some(agent_id) {
                return None;
            }
            if !super::session::is_active(record) {
                return None;
            }
            Some(AskingChild {
                name: shown(&text(agent, "name").unwrap_or_default()),
                agent_id: agent_id.to_owned(),
                config_id: text(agent, "configId"),
                title: shown(&text(record, "title").unwrap_or_default()),
                worktree: record.pointer("/workspace/mode").and_then(Value::as_str) == Some("worktree"),
            })
        })
    }
}

/// The agent-supplied name or title as the approval shows it: without the bidi controls,
/// zero-width marks and control characters that could make the asking identity read as
/// something else.
pub(crate) fn shown(raw: &str) -> String {
    let hidden = |c: char| {
        c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{061C}')
    };
    raw.chars().filter(|c| !hidden(*c)).collect()
}
