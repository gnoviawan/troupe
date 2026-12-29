//! The call of an app's tool, the way Codex's adapter reports it.
//!
//! Claude's adapter has the tool's whole name in `_meta`, `mcp__mail__send_email`,
//! and the arguments of the call in `rawInput`. Codex's adapter (codex-acp 2.17)
//! reports the same call like a command: kind `execute`, in `rawInput` a server, a
//! tool and the arguments, and a mark in `_meta`. Its request for a yes says only
//! the kind. When two calls of one app run at once, it can't tell which of them
//! the request is for, and then has the server and one sentence of Codex.
//!
//! Only the adapter writes `_meta`, so an AI can't have a command pass for an app.

use agent_client_protocol::schema::v1::{Meta, ToolCallUpdate};
use serde_json::Value;

use crate::crew::approvals::exposed_name;

/// Marks the first report of an app's call. Later ones may be without it.
const CALL: &str = "is_mcp_tool_call";
/// Marks a request for a yes to one.
const REQUEST: &str = "is_mcp_tool_approval";

fn has(meta: Option<&Meta>, mark: &str) -> bool {
    meta.and_then(|meta| meta.get(mark)) == Some(&Value::Bool(true))
}

pub(super) fn is_marked(meta: Option<&Meta>) -> bool {
    has(meta, CALL)
}

/// The name Claude would have for the tool in `raw`, and the arguments, if the
/// call has any.
pub(super) fn read(raw: &Value) -> Option<(String, Option<&Value>)> {
    let said = |key: &str| {
        let name = raw.get(key)?.as_str()?.trim();
        (!name.is_empty()).then(|| exposed_name(name))
    };
    let name = format!("mcp__{}__{}", said("server")?, said("tool")?);
    let arguments = raw
        .get("arguments")
        .filter(|arguments| !arguments.is_null());
    Some((name, arguments))
}

/// Whether the request with this `meta` is for the call of an app's tool.
pub(super) fn is_request(meta: Option<&Meta>) -> bool {
    has(meta, REQUEST)
}

/// What Codex asks in a request that says it in words.
pub(super) fn question(call: &ToolCallUpdate) -> Option<&str> {
    let said = call.fields.raw_input.as_ref()?.get("description")?;
    said.as_str()
}

#[cfg(test)]
#[path = "app_call_tests.rs"]
mod tests;
