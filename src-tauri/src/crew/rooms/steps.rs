//! The tools a member used in one turn, from the records its chat keeps.
//! Those hold no arguments, results or titles, so a step is named after its
//! kind and the files it changed; only a title that was saved is shown.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use crate::acp::session_persistence::PersistedEventRecord;
use crate::acp::subagents::SUBAGENT_META_KEY;
use crate::crew::approvals::redact_title;

/// The most steps one answer holds; the newest stay.
pub const MAX_STEPS: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// The id of the tool call in the chat.
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// `pending`, `in_progress`, `completed` or `failed`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<u64>,
}

#[derive(Default)]
struct Call {
    title: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    paths: Vec<String>,
    subagent: bool,
    /// A write of the plan; clients show that as the plan.
    plan: bool,
    started_at: u64,
    finished_at: Option<u64>,
}

impl Call {
    fn note(&mut self, tool: &Value, at: u64) {
        let text = |key: &str| tool[key].as_str().map(str::to_string);
        self.title = text("title").or(self.title.take());
        self.kind = text("kind").or(self.kind.take());
        self.status = text("status").or(self.status.take());
        // A record that opens a call names its kind, so any other is an update.
        let claimed = crate::acp::session_persistence::tool_extras::keeps_claimed_paths_of(
            true,
            tool,
            self.kind.as_deref(),
            !self.paths.is_empty(),
        );
        if let Some(locations) = tool["locations"].as_array().filter(|_| !claimed) {
            let paths = locations.iter().filter_map(|at| at["path"].as_str());
            self.paths = paths.map(str::to_string).collect();
        }
        self.subagent |= tool["_meta"].get(SUBAGENT_META_KEY).is_some();
        self.plan |= tool["planTool"] == true;
        let over = matches!(self.status.as_deref(), Some("completed" | "failed"));
        self.finished_at = over.then(|| self.finished_at.unwrap_or(at));
    }

    fn step(self, id: String) -> Step {
        let title = self.title.unwrap_or_else(|| {
            let what = if self.subagent {
                "subagent"
            } else {
                self.kind.as_deref().unwrap_or("other")
            };
            let paths = self.paths.iter().map(String::as_str);
            let words: Vec<&str> = std::iter::once(what).chain(paths).collect();
            words.join(" ")
        });
        Step {
            id,
            title: redact_title(&title, None, self.kind.as_deref()),
            kind: self.kind,
            status: self.status.unwrap_or_else(|| "pending".to_string()),
            started_at: Some(self.started_at),
            finished_at: self.finished_at,
        }
    }
}

/// The steps in `records`, the records of one turn, in the order they began.
/// What a sub-agent did is left out; that it was started shows.
#[must_use]
pub fn steps(records: &[PersistedEventRecord]) -> Vec<Step> {
    let mut calls: Vec<(String, Call)> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for record in records {
        let (begins, tool) = match record.type_.as_str() {
            "tool_call" => (true, &record.payload["toolCall"]),
            "tool_call_update" => (false, &record.payload["update"]),
            _ => continue,
        };
        let Some(id) = tool["toolCallId"].as_str() else {
            continue;
        };
        if tool["_meta"]["claudeCode"]["parentToolUseId"].is_string()
            || crate::acp::session_trace::is_trace(id)
        {
            continue;
        }
        let place = match places.get(id) {
            Some(place) => *place,
            None if begins => {
                let call = Call {
                    started_at: record.recorded_at,
                    ..Call::default()
                };
                calls.push((id.to_string(), call));
                places.insert(id, calls.len() - 1);
                calls.len() - 1
            }
            // It began in an earlier turn.
            None => continue,
        };
        calls[place].1.note(tool, record.recorded_at);
    }
    calls.retain(|(_, call)| !call.plan);
    let older = calls.len().saturating_sub(MAX_STEPS);
    calls
        .into_iter()
        .skip(older)
        .map(|(id, call)| call.step(id))
        .collect()
}

#[cfg(test)]
#[path = "steps_tests.rs"]
mod tests;
