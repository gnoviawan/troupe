//! The part of a chat's log that its fork takes along.

use serde_json::{json, Value};

use crate::acp::session_payload::SessionControls;
use crate::acp::session_persistence::{
    last_unmatched_user_prompt, normalize_durable_payload, PersistedEventRecord,
    SESSION_SCHEMA_VERSION,
};
use crate::acp::subagents::SUBAGENT_META_KEY;

/// What the transcript shows. Titles, switch markers, limit actions and
/// questions belong to the chat they happened in.
const KEPT: [&str; 8] = [
    "user_prompt",
    "user_steer",
    "message_chunk",
    "tool_call",
    "tool_call_update",
    "prompt_complete",
    "plan_update",
    "usage_update",
];

/// The log of the fork `session_id`: the transcript of `records` before
/// `before` (all of it for `None`), numbered anew. `controls` are those the
/// source runs with now, wherever the cut is, so a reopen restores them.
pub(crate) fn forked_log(
    records: &[PersistedEventRecord],
    before: Option<u64>,
    session_id: &str,
    controls: Option<&SessionControls>,
    now: u64,
) -> Vec<PersistedEventRecord> {
    let mut log = Log {
        session_id,
        records: Vec::new(),
    };
    let kept: Vec<&PersistedEventRecord> = records
        .iter()
        .take_while(|record| before.is_none_or(|cut| record.seq < cut))
        .filter(|record| KEPT.contains(&record.type_.as_str()))
        .collect();
    let agent = records
        .iter()
        .rev()
        .find_map(|record| record.payload.get("agentId").and_then(Value::as_str))
        .unwrap_or_default();
    let start = kept.first().map_or(now, |record| record.recorded_at);
    if let Some(controls) = controls {
        let mut created = json!({ "agentId": agent, "sessionId": session_id });
        for (key, value) in [
            ("modes", &controls.modes),
            ("models", &controls.models),
            ("configOptions", &controls.config_options),
        ] {
            if let Some(value) = value {
                created[key] = value.clone();
            }
        }
        log.push("session_created", start, created);
    }
    let commands = records
        .iter()
        .rev()
        .find(|record| record.type_ == "commands_update");
    if let Some(commands) = commands {
        log.copy(commands, start);
    }
    for record in kept {
        log.copy(record, record.recorded_at);
    }
    let end = log.records.last().map_or(now, |record| record.recorded_at);
    // A turn that never ended in the source does not run in the fork.
    if let Some(open) = last_unmatched_user_prompt(&log.records) {
        let mut done =
            json!({ "agentId": agent, "sessionId": session_id, "stopReason": "cancelled" });
        if let Some(turn) = open {
            done["turnId"] = turn.clone();
        }
        log.push("prompt_complete", end, done);
    }
    log.records
}

struct Log<'a> {
    session_id: &'a str,
    records: Vec<PersistedEventRecord>,
}

impl Log<'_> {
    fn push(&mut self, type_: &str, at: u64, payload: Value) {
        let payload = normalize_durable_payload(type_, &payload);
        self.add(type_, at, payload);
    }

    /// A saved record is in its saved form already: reducing a tool call
    /// again would lose what that form holds.
    fn copy(&mut self, record: &PersistedEventRecord, at: u64) {
        let mut payload = record.payload.clone();
        if let Some(id) = payload.get_mut("sessionId") {
            *id = Value::from(self.session_id);
        }
        for key in ["toolCall", "update"] {
            let root = payload
                .get_mut(key)
                .and_then(|call| call.get_mut("_meta"))
                .and_then(|meta| meta.get_mut(SUBAGENT_META_KEY))
                .and_then(|subagent| subagent.get_mut("rootSessionId"));
            if let Some(root) = root {
                *root = Value::from(self.session_id);
            }
        }
        self.add(&record.type_, at, payload);
    }

    fn add(&mut self, type_: &str, at: u64, payload: Value) {
        self.records.push(PersistedEventRecord {
            schema_version: SESSION_SCHEMA_VERSION,
            session_id: self.session_id.to_string(),
            seq: self.records.len() as u64 + 1,
            type_: type_.to_string(),
            recorded_at: at,
            payload,
        });
    }
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;
