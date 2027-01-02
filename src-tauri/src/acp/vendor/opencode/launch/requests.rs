//! Requests of the agent, as the launch setup wants them.

use serde_json::{json, Value};

use super::super::{list, object, reply, text, Ctx, Out, Role, TOOL_META};
use super::config::{Setup, HELPER_MODE};
use super::{Gate, ASK_META};

/// Carry the tool's name past the host, which drops `name`.
fn describe(call: &mut Value) {
    let name = text(call, "name").map(str::to_string);
    let meta = object(call, "_meta")
        .entry(TOOL_META)
        .or_insert_with(|| json!({}));
    *meta = match name {
        Some(name) => json!({ "name": name }),
        None => json!({}),
    };
}

/// Whether a form is one of OpenCode's `question` tool: fields `q0`, `q1`
/// and their `_custom` companions, none required.
fn is_question(schema: &Value) -> bool {
    let numbered = |key: &str| {
        let key = key.strip_suffix("_custom").unwrap_or(key);
        key.strip_prefix('q')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    };
    list(schema, "required").is_empty()
        && schema["properties"]
            .as_object()
            .is_some_and(|fields| !fields.is_empty() && fields.keys().all(|k| numbered(k)))
}

impl Gate {
    pub(super) fn request(
        &mut self,
        ctx: &mut Ctx,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) -> Option<Value> {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let helper = self
            .sessions
            .get(&session)
            .is_some_and(|h| h.pin == Some(HELPER_MODE) || h.mute);
        match method {
            "session/request_permission" => {
                if helper {
                    out.agent.push(reply(
                        frame["id"].clone(),
                        json!({ "outcome": { "outcome": "cancelled" } }),
                    ));
                    return None;
                }
                if matches!(self.prepared.running.setup, Some(Setup::Headless(_)))
                    && frame["params"]["toolCall"].is_object()
                {
                    describe(&mut frame["params"]["toolCall"]);
                }
            }
            "elicitation/create" => {
                if helper || (ctx.headless() && self.sessions.contains_key(&session)) {
                    // No answer lets the turn go on.
                    let answer = json!({ "action": "accept", "content": {} });
                    out.agent.push(reply(frame["id"].clone(), answer));
                    return None;
                }
                let params = &mut frame["params"];
                if ctx.launch.role == Role::Orchestrated
                    && self.sessions.contains_key(&session)
                    && is_question(&params["requestedSchema"])
                {
                    object(params, "_meta").insert(ASK_META.into(), json!(true));
                }
            }
            _ => {}
        }
        Some(frame)
    }
}
