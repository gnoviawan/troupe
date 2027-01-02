//! What the host adds to the events of an OpenCode chat about its status:
//! how to read its usage, which chunks fold by `messageId`, and its goal.
//!
//! The fields ride on existing events, so they reach live clients, the
//! durable log and a replay alike. Events of other agents carry none.

use std::sync::Arc;

use agent_client_protocol::v1::schema::Meta;
use serde::Serialize;
use serde_json::{json, Value};

use crate::acp::config::{AgentId, SessionId};
use crate::acp::events::{self, MessageChunkEvent, UsageUpdateEvent};
use crate::acp::session_trace::bounded;
use crate::acp::vendor::opencode::{live, Role};
use crate::web::EventSink;

/// On a `usage_update`: the agent reports once per turn, so the first report
/// already holds conversation.
pub(crate) const PER_TURN: &str = "perTurn";
/// On a `usage_update`: the count is from before a compaction.
pub(crate) const STALE: &str = "stale";
/// On a `message_chunk`: the history fold splits where `messageId` changes.
pub(crate) const SPLIT_BY_ID: &str = "splitById";
/// On a `session_info_update` and a history payload: the chat's goal.
pub(crate) const GOAL: &str = "goal";
/// `_meta` key the adapter puts on a `usage_update` it knows to be stale.
pub(crate) const STALE_META: &str = "troupe/staleUsage";

/// Longest `messageId` the fold keeps, in bytes.
const MAX_ID: usize = 256;
/// OpenCode's own limit for an objective, in characters.
const MAX_OBJECTIVE: usize = 4_000;
const MAX_REASON: usize = 500;

/// Whether `agent_id` runs OpenCode chats behind the adapter.
fn marks(agent_id: &AgentId) -> bool {
    live(&agent_id.0).is_some_and(|live| live.role == Role::Chat)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Chunk<'a> {
    #[serde(flatten)]
    event: &'a MessageChunkEvent,
    split_by_id: bool,
}

fn usable_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID
}

/// Fan out an agent or thought chunk.
pub(crate) fn fan_out_chunk(sinks: &[Arc<dyn EventSink>], event: &MessageChunkEvent) {
    let sid = Some(event.session_id.0.as_str());
    let split = event.parent_tool_call_id.is_none()
        && event.message_id.as_deref().is_some_and(usable_id)
        && marks(&event.agent_id);
    if split {
        let chunk = Chunk {
            event,
            split_by_id: true,
        };
        events::fan_out(sinks, sid, events::EVENT_MESSAGE_CHUNK, &chunk);
    } else {
        events::fan_out(sinks, sid, events::EVENT_MESSAGE_CHUNK, event);
    }
}

/// How to read a usage report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageMarks {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub per_turn: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stale: bool,
}

impl UsageMarks {
    pub(crate) fn of(payload: &Value) -> Self {
        let set = |key: &str| payload.get(key) == Some(&Value::Bool(true));
        Self {
            per_turn: set(PER_TURN),
            stale: set(STALE),
        }
    }

    /// The marks of a report `agent_id` sent with `meta`.
    pub(crate) fn of_update(agent_id: &AgentId, meta: Option<&Meta>) -> Self {
        if !marks(agent_id) {
            return Self::default();
        }
        Self {
            per_turn: true,
            stale: meta.and_then(|meta| meta.get(STALE_META)) == Some(&Value::Bool(true)),
        }
    }
}

#[derive(Serialize)]
struct Usage<'a> {
    #[serde(flatten)]
    event: &'a UsageUpdateEvent,
    #[serde(flatten)]
    marks: UsageMarks,
}

pub(crate) fn fan_out_usage(
    sinks: &[Arc<dyn EventSink>],
    event: &UsageUpdateEvent,
    marks: UsageMarks,
) {
    let sid = Some(event.session_id.0.as_str());
    if marks == UsageMarks::default() {
        events::fan_out(sinks, sid, events::EVENT_USAGE_UPDATE, event);
    } else {
        events::fan_out(
            sinks,
            sid,
            events::EVENT_USAGE_UPDATE,
            &Usage { event, marks },
        );
    }
}

/// Whether a chat saved under `namespace` ran on OpenCode. Usage saved
/// before the marks existed is read by this.
pub(crate) fn saved_by_opencode(namespace: Option<&str>) -> bool {
    namespace
        .and_then(|namespace| namespace.strip_prefix("config:acp-registry:"))
        .is_some_and(|id| crate::acp::agent_aliases::canonical_agent_id(id) == "opencode")
}

/// The `messageId` a saved chunk folds by.
pub(crate) fn fold_id(payload: &Value) -> Option<&str> {
    if payload.get(SPLIT_BY_ID) != Some(&Value::Bool(true)) {
        return None;
    }
    payload
        .get("messageId")?
        .as_str()
        .filter(|id| usable_id(id))
}

/// A stable 64-bit FNV-1a digest of an id. Both folds compare digests, so
/// they always agree.
pub(crate) fn fold_key(payload: &Value) -> Option<u64> {
    fold_id(payload).map(|id| {
        id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    })
}

/// Whether a chunk with `next` may join the open run `open`. As in the live
/// client, a chunk without an id joins and a chunk with another id does not.
pub(crate) fn joins(open: Option<u64>, next: Option<u64>) -> bool {
    next.is_none() || open == next
}

/// The goal of a chat, as clients get it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub objective: String,
    /// `active`, `paused` or `complete`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub rounds: u64,
    pub max_rounds: u64,
}

impl Goal {
    /// Read a goal OpenCode reported or the log kept.
    pub(crate) fn of(value: &Value) -> Option<Self> {
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
        };
        let count = |key: &str| value.get(key).and_then(Value::as_u64).unwrap_or(0);
        let status = text("status").filter(|s| matches!(*s, "active" | "paused" | "complete"))?;
        Some(Self {
            id: bounded(text("id").unwrap_or_default(), MAX_ID),
            objective: bounded(text("objective")?, MAX_OBJECTIVE),
            status: status.to_string(),
            reason: text("reason").map(|reason| bounded(reason, MAX_REASON)),
            rounds: count("rounds"),
            max_rounds: count("maxRounds"),
        })
    }

    pub(crate) fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub(crate) fn paused(self, reason: &str) -> Self {
        Self {
            status: "paused".into(),
            reason: Some(reason.into()),
            ..self
        }
    }
}

/// Tell clients the chat's goal; `None` clears it. It carries no title.
pub(crate) fn fan_out_goal(
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session: &str,
    goal: Option<&Goal>,
) {
    let event = json!({
        "agentId": agent_id,
        "sessionId": SessionId::new(session.to_string()),
        GOAL: goal,
    });
    events::fan_out(
        sinks,
        Some(session),
        events::EVENT_SESSION_INFO_UPDATE,
        &event,
    );
}
