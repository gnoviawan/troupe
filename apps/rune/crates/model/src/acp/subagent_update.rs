//! The structured sub-agent wake payload the host records on a wake prompt's text block under
//! ACP `_meta["troupe.dev/subagentUpdate"]`. Port of `subagent-update.ts`: a wake prompt is a
//! user message on the wire, but it is not a user turn, and the transcript draws it as a
//! `SubagentUpdateEvent`.

use serde_json::{Map, Value};

use super::types::ChatMessage;

/// The `_meta` key the host writes the wake payload under (`SUBAGENT_UPDATE_META_KEY`).
pub const SUBAGENT_UPDATE_META_KEY: &str = "troupe.dev/subagentUpdate";

/// How a settled sub-agent ended (`SubagentSettledUpdateItem.state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettledState {
    Completed,
    Failed,
    Cancelled,
}

/// What one update says (`SubagentUpdateItem`'s kinds).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateKind {
    Settled { state: SettledState, excerpt: Option<String>, error: Option<String>, branch: Option<String>, diff_stat: Option<String> },
    Message { text: String },
    Question { question_id: String, question: String, options: Vec<String> },
}

/// One sub-agent's update in the batch (`SubagentUpdateItem`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateItem {
    pub run_id: String,
    pub title: String,
    pub agent_name: String,
    pub agent_id: Option<String>,
    pub config_id: Option<String>,
    pub kind: UpdateKind,
}

/// The batch the host recorded on one wake prompt (`SubagentUpdate`, version 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentUpdate {
    pub items: Vec<UpdateItem>,
}

/// `requiredString`.
fn required(raw: &Map<String, Value>, key: &str) -> Option<String> {
    raw.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// `optionalString`: absent is `Ok(None)`, a non-string is an error.
fn optional(raw: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match raw.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

enum Parsed {
    Item(Box<UpdateItem>),
    Unknown,
    Invalid,
}

/// `parseItem`: a known kind with a bad field spoils the batch; an unknown kind is skipped.
fn parse_item(raw: &Value) -> Parsed {
    let Some(raw) = raw.as_object() else { return Parsed::Invalid };
    let kind = raw.get("kind").and_then(Value::as_str);
    let known = matches!(kind, Some("settled" | "message" | "question"));
    let base = (|| {
        let run_id = required(raw, "runId")?;
        let title = required(raw, "title")?;
        let agent_name = required(raw, "agentName")?;
        let agent_id = optional(raw, "agentId").ok()?;
        let config_id = optional(raw, "configId").ok()?;
        Some((run_id, title, agent_name, agent_id, config_id))
    })();
    let Some((run_id, title, agent_name, agent_id, config_id)) = base else {
        return if known { Parsed::Invalid } else { Parsed::Unknown };
    };
    let kind = match kind {
        Some("settled") => {
            let state = match raw.get("state").and_then(Value::as_str) {
                Some("completed") => SettledState::Completed,
                Some("failed") => SettledState::Failed,
                Some("cancelled") => SettledState::Cancelled,
                _ => return Parsed::Invalid,
            };
            let fields = (|| Ok::<_, ()>((optional(raw, "excerpt")?, optional(raw, "error")?, optional(raw, "branch")?, optional(raw, "diffStat")?)))();
            let Ok((excerpt, error, branch, diff_stat)) = fields else { return Parsed::Invalid };
            UpdateKind::Settled { state, excerpt, error, branch, diff_stat }
        }
        Some("message") => match required(raw, "text") {
            Some(text) => UpdateKind::Message { text },
            None => return Parsed::Invalid,
        },
        Some("question") => {
            let options = raw.get("options").and_then(Value::as_array).and_then(|o| o.iter().map(|v| v.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>());
            match (required(raw, "questionId"), required(raw, "question"), options) {
                (Some(question_id), Some(question), Some(options)) => UpdateKind::Question { question_id, question, options },
                _ => return Parsed::Invalid,
            }
        }
        _ => return Parsed::Unknown,
    };
    Parsed::Item(Box::new(UpdateItem { run_id, title, agent_name, agent_id, config_id, kind }))
}

/// `parseUpdateValue`: version 1, every item valid or of an unknown kind, at least one known.
fn parse_value(raw: &Value) -> Option<SubagentUpdate> {
    let raw = raw.as_object()?;
    if raw.get("version").and_then(Value::as_f64) != Some(1.0) {
        return None;
    }
    let mut items = Vec::new();
    for item in raw.get("items")?.as_array()? {
        match parse_item(item) {
            Parsed::Invalid => return None,
            Parsed::Item(item) => items.push(*item),
            Parsed::Unknown => {}
        }
    }
    (!items.is_empty()).then_some(SubagentUpdate { items })
}

/// `parseSubagentUpdate(blocks)`: the first block whose `_meta` has the key decides; malformed
/// metadata is a plain prompt.
pub fn parse(blocks: &[Value]) -> Option<SubagentUpdate> {
    let decided = blocks.iter().find_map(|b| b.get("_meta")?.as_object()?.get(SUBAGENT_UPDATE_META_KEY))?;
    parse_value(decided)
}

/// Whether `blocks` carry a valid wake payload (`parseSubagentUpdate(blocks) !== null`).
pub fn is_subagent_update(blocks: &[Value]) -> bool {
    parse(blocks).is_some()
}

/// A user message that starts a turn: a user message that is not a subagent wake
/// (`role === 'user' && !message.subagentUpdate`).
pub fn is_user_turn(message: &ChatMessage) -> bool {
    message.role == super::types::Role::User && !is_subagent_update(&message.blocks)
}
