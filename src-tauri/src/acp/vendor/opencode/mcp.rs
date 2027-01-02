//! The `troupe` MCP server. OpenCode keeps one server per name and folder, so
//! every session in a folder gets the same one, and the host routes each call
//! by the session that made it (`host_mcp::opencode`).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use super::{is_open, list, text, Asked, Ctx, Out, Stage};
use crate::acp::host_mcp::opencode::{self, Seen};
use crate::acp::host_mcp::parent::opencode::{issued, share};
use crate::acp::host_mcp::{CHILD_ARG, ENV_SESSION_ID, ENV_TOKEN};

const CHILD_META: &str = "opencode/child-session";

#[derive(Default)]
pub(super) struct Mcp {
    /// Folder to the server every session there gets.
    servers: HashMap<PathBuf, Value>,
    seen: Arc<Seen>,
}

fn opens(method: &str) -> bool {
    is_open(method) || method == "session/fork"
}

fn is_host(server: &Value) -> bool {
    text(server, "name") == Some("troupe")
        && list(server, "args").iter().any(|arg| arg.as_str() == Some(CHILD_ARG))
}

fn env<'a>(server: &'a Value, name: &str) -> Option<&'a str> {
    list(server, "env")
        .iter()
        .find(|var| text(var, "name") == Some(name))
        .and_then(|var| text(var, "value"))
}

fn set_env(server: &mut Value, name: &str, value: &str) {
    for var in server["env"].as_array_mut().into_iter().flatten() {
        if text(var, "name") == Some(name) {
            var["value"] = json!(value);
        }
    }
}

/// `cwd` as OpenCode keys its folders: without `.`, `..` or a trailing slash.
fn folder(cwd: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in Path::new(cwd).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

impl Mcp {
    fn share(&mut self, ctx: &Ctx, params: &mut Value) {
        let cwd = folder(text(params, "cwd").unwrap_or_default());
        let servers = params.get_mut("mcpServers").and_then(Value::as_array_mut);
        let Some(server) = servers.into_iter().flatten().find(|s| is_host(s)) else {
            return;
        };
        let (Some(token), Some(id)) = (env(server, ENV_TOKEN), env(server, ENV_SESSION_ID)) else {
            return;
        };
        if opencode::is_shared(id) {
            return;
        }
        if let Some(shared) = self.servers.get(&cwd) {
            // Only the host's own entry is swapped. Another one stays as it
            // came, and the host refuses it.
            if issued(&ctx.launch.agent_id, token, id) {
                *server = shared.clone();
            } else {
                log::warn!("[acp-opencode] a troupe server the host did not issue is left alone");
            }
            return;
        }
        let Some((token, id)) = share(&ctx.launch.agent_id, token, id, &self.seen) else {
            log::warn!("[acp-opencode] a troupe server the host did not issue is left alone");
            return;
        };
        set_env(server, ENV_TOKEN, &token);
        set_env(server, ENV_SESSION_ID, &id);
        self.servers.insert(cwd, server.clone());
    }

    fn learn(&self, session: &str, update: &Value) {
        let mark = &update["_meta"][CHILD_META];
        if let Some(child) = text(mark, "id") {
            self.seen.child(child, text(mark, "parentID").unwrap_or(session));
        }
        // The receipt of a `subagent` call.
        let receipt = &update["rawOutput"]["metadata"];
        if let (Some(child), Some(_)) = (text(receipt, "sessionID"), text(receipt, "status")) {
            self.seen.child(child, text(mark, "id").unwrap_or(session));
        }
    }
}

impl Stage for Mcp {
    fn host(&mut self, ctx: &mut Ctx, _out: &mut Out, method: &str, mut frame: Value) -> Option<Value> { if std::env::var("OC_OFF").is_ok() { return Some(frame); }
        if opens(method) {
            if frame["params"].is_object() {
                self.share(ctx, &mut frame["params"]);
            }
        } else if method == "session/prompt" && !self.servers.is_empty() {
            let blocks = frame.pointer_mut("/params/prompt").and_then(Value::as_array_mut);
            for block in blocks.into_iter().flatten() {
                if let Some(rewritten) = text(block, "text").and_then(opencode::briefing) {
                    block["text"] = json!(rewritten);
                }
            }
        } else if matches!(method, "session/close" | "session/delete") {
            if let Some(session) = text(&frame["params"], "sessionId") {
                self.seen.closed(session);
            }
        }
        Some(frame)
    }

    fn replied(&mut self, _ctx: &mut Ctx, _out: &mut Out, asked: &Asked, frame: Value) -> Option<Value> {
        if opens(&asked.method) && frame.get("error").is_none() {
            let session = text(&frame["result"], "sessionId").unwrap_or(&asked.session);
            if !session.is_empty() {
                self.seen.opened(session);
            }
        }
        Some(frame)
    }

    fn update(&mut self, _ctx: &mut Ctx, _out: &mut Out, session: &str, frame: Value) -> Option<Value> {
        self.learn(session, &frame["params"]["update"]);
        Some(frame)
    }

    fn notified(&mut self, _ctx: &mut Ctx, _out: &mut Out, method: &str, frame: Value) -> Option<Value> {
        if method.trim_start_matches('_') == "opencode/session/child_update" {
            let params = &frame["params"];
            if let (Some(child), Some(root)) = (text(params, "childSessionId"), text(params, "rootSessionId")) {
                self.seen.child(child, root);
            }
        }
        Some(frame)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        for server in self.servers.values() {
            opencode::forget(env(server, ENV_TOKEN).unwrap_or_default());
        }
    }
}

#[cfg(test)]
#[path = "mcp_tests.rs"]
mod tests;
