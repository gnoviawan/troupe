//! Session lifecycle and errors.

use std::collections::HashSet;

use serde_json::{json, Value};

use super::{text, Asked, Ctx, Out, Stage};

#[path = "sessions_fallback.rs"]
mod fallback;
#[path = "sessions_relink.rs"]
pub(crate) mod relink;

const INVALID_PARAMS: i64 = -32602;
/// ACP's `Resource not found`.
pub(crate) const NOT_FOUND: i64 = -32002;
/// `_meta` key on a listed session that a subagent ran in.
pub(crate) const CHILD_META: &str = "opencode/child-session";

fn invalid(message: &str) -> &str {
    message.strip_prefix("Invalid params: ").unwrap_or(message)
}

/// Whether OpenCode says with this error that it has no such session.
pub(crate) fn is_missing(code: i64, message: &str) -> bool {
    code == INVALID_PARAMS && invalid(message).starts_with("session not found")
}

/// Whether OpenCode says that it does not offer the model or mode asked for.
pub(crate) fn is_gone_choice(message: &str) -> bool {
    let message = invalid(message);
    [
        "model not found",
        "mode not found",
        "effort not found",
        "unknown config option",
    ]
    .iter()
    .any(|start| message.starts_with(start))
}

#[derive(Default)]
pub(super) struct Sessions {
    /// Sessions whose turn showed output.
    worked: HashSet<String>,
}

impl Stage for Sessions {
    fn host(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        method: &str,
        frame: Value,
    ) -> Option<Value> {
        if method == "session/prompt" {
            self.worked
                .remove(text(&frame["params"], "sessionId").unwrap_or_default());
        }
        Some(frame)
    }

    fn update(
        &mut self,
        ctx: &mut Ctx,
        _out: &mut Out,
        session: &str,
        frame: Value,
    ) -> Option<Value> {
        let kind = text(&frame["params"]["update"], "sessionUpdate").unwrap_or_default();
        let output = kind.ends_with("_chunk") || kind.starts_with("tool_call");
        if output && ctx.chats.get(session).is_some_and(|chat| chat.turn) {
            self.worked.insert(session.to_string());
        }
        Some(frame)
    }

    fn replied(
        &mut self,
        _ctx: &mut Ctx,
        _out: &mut Out,
        asked: &Asked,
        mut frame: Value,
    ) -> Option<Value> {
        let worked = asked.method == "session/prompt" && self.worked.remove(&asked.session);
        let Some(error) = frame.get_mut("error") else {
            return Some(frame);
        };
        let code = error["code"].as_i64().unwrap_or_default();
        let message = text(error, "message").unwrap_or_default();
        let missing = match asked.method.as_str() {
            "session/resume" | "session/load" => {
                is_missing(code, message)
                    || (code == INVALID_PARAMS && invalid(message) == "Invalid session ID")
            }
            // Only a prompt that did not run may go out again.
            "session/prompt" => !worked && is_missing(code, message),
            _ => false,
        };
        if missing {
            log::info!(
                "[acp-opencode] {} found no session {}",
                asked.method,
                crate::logging::redact_session_id(&asked.session)
            );
            error["code"] = json!(NOT_FOUND);
            error["message"] = json!(format!("Session not found: {}", asked.session));
        }
        Some(frame)
    }
}

#[cfg(test)]
#[path = "sessions_tests.rs"]
mod tests;
