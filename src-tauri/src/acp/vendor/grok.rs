//! The adapter for `grok agent stdio`.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{json, Value};

use super::grok_ask::{ask_questions, ask_trust, elicit, review_plan};
use super::grok_modes::Modes;
use super::shared::{self, Dispatches};
use super::*;

/// A request the adapter sent to Grok.
enum Own {
    AuthUrl,
    Ignore,
}

struct Child {
    parent: String,
    /// Grok's id for `x.ai/subagent/cancel`.
    id: String,
    wire: String,
    runs: u32,
    done: bool,
}

#[derive(Default)]
struct Chat {
    model: String,
    used: u64,
    retrying: bool,
}

pub(super) struct Grok {
    modes: Modes,
    own: HashMap<String, Own>,
    chats: HashMap<String, Chat>,
    /// Context window by model.
    windows: HashMap<String, u64>,
    children: HashMap<String, Child>,
    dispatches: Dispatches,
    /// Background task to its tool call.
    tasks: HashMap<String, String>,
    /// The `authenticate` request in flight.
    auth: Option<Value>,
    attempts: u32,
}

/// `x.ai/...` without the `_` ACP puts before extension methods.
fn ext(method: &str) -> Option<&str> {
    method
        .strip_prefix('_')
        .unwrap_or(method)
        .strip_prefix("x.ai/")
}

/// Some replies wrap their body in `result`.
fn body(frame: &Value) -> &Value {
    let result = &frame["result"];
    if result["result"].is_object() {
        &result["result"]
    } else {
        result
    }
}

impl Grok {
    pub(super) fn new(env: &Env, args: &[String], headless: bool) -> Self {
        let home = env
            .get("GROK_HOME")
            .map(PathBuf::from)
            .or_else(|| env.home().map(|home| home.join(".grok")));
        Self {
            modes: Modes::new(home, args, headless),
            own: HashMap::new(),
            chats: HashMap::new(),
            windows: HashMap::new(),
            children: HashMap::new(),
            dispatches: Dispatches::default(),
            tasks: HashMap::new(),
            auth: None,
            attempts: 0,
        }
    }

    fn send(&mut self, core: &mut Core, out: &mut Out, method: &str, params: Value, own: Own) {
        let id = core.id();
        self.own.insert(id.to_string(), own);
        out.agent.push(call(id, &format!("_x.ai/{method}"), params));
    }

    fn sessions(core: &Core) -> Vec<String> {
        core.sessions.keys().cloned().collect()
    }

    pub(super) fn host_sent(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        method: &str,
        mut frame: Value,
    ) {
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        match method {
            // A headless run keeps the host's refusal of file access.
            "initialize" if !core.headless => {
                let caps = object(&mut frame["params"], "clientCapabilities");
                // Through the host Grok cannot delete files or write binary ones.
                caps.insert(
                    "fs".into(),
                    json!({ "readTextFile": false, "writeTextFile": false }),
                );
                let caps = &mut frame["params"]["clientCapabilities"];
                object(caps, "_meta")
                    .insert("x.ai/folderTrust".into(), json!({ "interactive": true }));
            }
            m if is_open(m) => self.modes.pin(&mut frame["params"]),
            "session/set_mode" => {
                self.modes.switch(out, &mut frame, &Self::sessions(core));
            }
            "session/close" => {
                self.chats.remove(&session);
            }
            "_session/steering" => {
                let id = frame["id"].clone();
                let blocks = list(&frame["params"], "prompt").to_vec();
                let fits = blocks
                    .iter()
                    .all(|b| matches!(text(b, "type"), Some("text" | "image")));
                if !core.in_turn(&session) || !fits {
                    core.sent.remove(&id.to_string());
                    let reason = if fits {
                        "noRunningTurn"
                    } else {
                        "unsupportedContent"
                    };
                    out.host.push(reply(
                        id,
                        json!({ "outcome": "promptRequired", "reason": reason }),
                    ));
                    return;
                }
                let words: Vec<&str> = blocks.iter().filter_map(|b| text(b, "text")).collect();
                frame = call(
                    id,
                    "_x.ai/interject",
                    json!({ "sessionId": session, "text": words.join("\n\n"), "content": blocks }),
                );
            }
            "session/cancel" => {
                if let Some(child) = self.children.values().find(|c| c.wire == session) {
                    let params = json!({ "subagentId": child.id });
                    log::info!("[acp-vendor] stopping a grok subagent");
                    self.send(core, out, "subagent/cancel", params, Own::Ignore);
                    return;
                }
            }
            "authenticate" if text(&frame["params"], "methodId") == Some("grok.com") => {
                self.auth = Some(frame["id"].clone());
                self.attempts += 1;
                core.shim.hold();
                out.agent.push(frame);
                self.send(core, out, "auth/get_url", json!({}), Own::AuthUrl);
                return;
            }
            _ => {}
        }
        out.agent.push(frame);
    }

    pub(super) fn own_reply(&mut self, core: &mut Core, out: &mut Out, frame: Value) {
        match self.own.remove(&frame["id"].to_string()) {
            Some(Own::AuthUrl) => self.auth_url(core, out, &frame),
            Some(Own::Ignore) => {
                if frame.get("error").is_some() {
                    log::warn!("[acp-vendor] grok refused a request of the adapter");
                }
            }
            None => out.host.push(frame),
        }
    }

    fn auth_url(&mut self, core: &mut Core, out: &mut Out, frame: &Value) {
        let Some(request) = self.auth.clone() else {
            return;
        };
        let found = body(frame);
        use crate::acp::safe_url::{check_safe_url, Opener};
        // The loopback flow needs the paste-back of the shim's dialog.
        let device = text(found, "mode") == Some("device");
        let url = text(found, "auth_url")
            .filter(|url| device && check_safe_url(url, Opener::Remote).is_ok());
        let Some(url) = url else {
            log::info!("[acp-vendor] grok sign-in stays with the browser dialog");
            core.shim.release(true);
            return;
        };
        let code = text(found, "short_code").map(str::to_string).or_else(|| {
            url::Url::parse(url)
                .ok()?
                .query_pairs()
                .find(|(key, _)| key == "user_code")
                .map(|(_, code)| code.into_owned())
        });
        let message = match code {
            Some(code) => format!("Sign in to Grok and confirm this code: {code}"),
            None => "Sign in to Grok in your browser.".to_string(),
        };
        log::info!("[acp-vendor] grok sign-in page shown");
        let id = core.id();
        let cancel = core.id();
        self.own.insert(cancel.to_string(), Own::Ignore);
        core.asked.insert(
            id.to_string(),
            Asked {
                id: cancel,
                origin: Value::Null,
                session: String::new(),
                again: None,
                refuse: Some("_x.ai/auth/cancel"),
                answer: Box::new(|_| Ok(Value::Null)),
            },
        );
        out.host.push(call(
            id,
            "elicitation/create",
            json!({ "mode": "url", "requestId": request,
                "elicitationId": format!("grok-sign-in-{}", self.attempts),
                "url": url, "message": message }),
        ));
    }

    fn learn_windows(&mut self, models: &Value) {
        for model in list(models, "availableModels") {
            if let (Some(id), Some(size)) = (
                text(model, "modelId"),
                model["_meta"]["totalContextTokens"].as_u64(),
            ) {
                self.windows.insert(id.to_string(), size);
            }
        }
    }

    fn usage(&mut self, out: &mut Out, session: &str, used: u64) {
        let chat = self.chats.entry(session.to_string()).or_default();
        let Some(size) = self.windows.get(&chat.model).copied().filter(|s| *s > 0) else {
            return;
        };
        if used == 0 || used == chat.used {
            return;
        }
        chat.used = used;
        out.update(
            session,
            json!({ "sessionUpdate": "usage_update", "used": used, "size": size }),
        );
    }

    fn clear_retry(&mut self, out: &mut Out, session: &str) {
        if let Some(chat) = self.chats.get_mut(session).filter(|c| c.retrying) {
            chat.retrying = false;
            notice(out, session, "opencode/retry", Value::Null);
        }
    }

    pub(super) fn replied(&mut self, core: &mut Core, out: &mut Out, sent: Sent, mut frame: Value) {
        let ok = frame.get("result").is_some_and(Value::is_object);
        let mut after = Out::default();
        match sent.method.as_str() {
            "initialize" if ok => {
                let result = &mut frame["result"];
                self.learn_windows(&result["_meta"]["modelState"]);
                let meta = object(result, "_meta");
                meta.insert("steering".into(), json!({ "supported": true }));
                meta.insert("troupe/rules".into(), json!(true));
            }
            m if is_open(m) && ok => {
                let result = &mut frame["result"];
                let session = text(result, "sessionId")
                    .unwrap_or(&sent.session)
                    .to_string();
                self.learn_windows(&result["models"]);
                if let Some(model) = text(&result["models"], "currentModelId") {
                    self.chats.entry(session.clone()).or_default().model = model.to_string();
                }
                if !core.headless {
                    self.modes.opened(&session, m != "session/new", result);
                }
            }
            "session/set_config_option" if ok => {
                let model = list(&frame["result"], "configOptions")
                    .iter()
                    .find(|o| o["category"] == "model" || o["id"] == "model")
                    .and_then(|o| text(o, "currentValue"));
                if let (Some(model), Some(chat)) = (model, self.chats.get_mut(&sent.session)) {
                    if chat.model != model {
                        chat.model = model.to_string();
                        let used = std::mem::take(&mut chat.used);
                        self.usage(&mut after, &sent.session, used);
                    }
                }
            }
            "session/prompt" => {
                self.dispatches.release_all(out, &sent.session);
                self.clear_retry(out, &sent.session);
                if ok {
                    let meta = frame["result"]["_meta"].clone();
                    if let Some(model) = text(&meta, "modelId") {
                        self.chats.entry(sent.session.clone()).or_default().model =
                            model.to_string();
                    }
                    self.usage(
                        out,
                        &sent.session,
                        meta["totalTokens"].as_u64().unwrap_or(0),
                    );
                    if let Some(usage) = turn_usage(&meta["usage"]) {
                        frame["result"]["usage"] = usage;
                    }
                }
            }
            "_session/steering" if ok => {
                frame["result"] = if text(body(&frame), "status") == Some("queued") {
                    json!({ "outcome": "injected" })
                } else {
                    json!({ "outcome": "promptRequired", "reason": "refused" })
                };
            }
            "authenticate" => {
                self.auth = None;
                core.shim.release(false);
                core.asked.retain(|_, asked| asked.refuse.is_none());
            }
            _ => {}
        }
        super::cursor::surface_detail(&mut frame);
        out.host.push(frame);
        out.host.extend(after.host);
    }

    /// The id the chat knows a session by.
    fn wire(&self, session: &str) -> String {
        self.children
            .get(session)
            .map_or_else(|| session.to_string(), |c| c.wire.clone())
    }

    pub(super) fn update(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        session: &str,
        mut frame: Value,
    ) {
        let child = self.children.contains_key(session);
        let wire = self.wire(session);
        if child {
            frame["params"]["sessionId"] = json!(wire);
        }
        let kind = text(&frame["params"]["update"], "sessionUpdate")
            .unwrap_or_default()
            .to_string();
        let used = frame["params"]["_meta"]["totalTokens"]
            .as_u64()
            .unwrap_or(0);
        let update = &mut frame["params"]["update"];
        let work = matches!(
            kind.as_str(),
            "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "tool_call_update"
        );
        if work && !child {
            self.clear_retry(out, session);
        }
        match kind.as_str() {
            "current_mode_update" if !child && !core.headless => {
                self.modes.reported(session, update)
            }
            // The prompt of a subagent is on its card already.
            "user_message_chunk" if child => return,
            "tool_call" | "tool_call_update" => {
                grok_tools::name_mcp(update);
                grok_tools::show_output(update, &core.cwd(&wire));
                let call = text(update, "toolCallId").unwrap_or_default().to_string();
                let dispatch = grok_tools::kind(update) == Some("task")
                    || text(&update["rawInput"], "variant") == Some("Task");
                if !core.headless
                    && !core.replaying(&wire)
                    && (dispatch || self.dispatches.knows(&wire, &call))
                {
                    let status = text(update, "status").unwrap_or_default().to_string();
                    self.dispatches.hold(&wire, &call, frame);
                    // A background subagent shows after its call ended.
                    let later = self.dispatches.input(&wire, &call).is_some_and(|i| {
                        i["run_in_background"] == json!(true) || i["background"] == json!(true)
                    });
                    if status == "failed" || (status == "completed" && !later) {
                        self.dispatches.release(out, &wire, &call);
                    }
                    return;
                }
            }
            _ => {}
        }
        out.host.push(frame);
        if work && !child && core.in_turn(session) {
            self.usage(out, session, used);
        }
    }

    pub(super) fn request(
        &mut self,
        core: &mut Core,
        out: &mut Out,
        method: &str,
        id: Value,
        mut frame: Value,
    ) {
        let session = self.wire(text(&frame["params"], "sessionId").unwrap_or_default());
        let Some(name) = ext(method) else {
            if method == "session/request_permission" {
                if !session.is_empty() {
                    frame["params"]["sessionId"] = json!(session);
                }
                if let Some(call) = frame["params"].get_mut("toolCall") {
                    self.dispatches.describe(&session, call);
                    grok_tools::name_mcp(call);
                }
            }
            out.host.push(frame);
            return;
        };
        let params = &frame["params"];
        if session.is_empty() || core.headless {
            out.host.push(frame);
            return;
        }
        match name {
            "ask_user_question" => ask_questions(core, out, id, &session, params),
            "exit_plan_mode" => review_plan(core, out, id, &session, params),
            "mcp/elicit" => elicit(core, out, id, &session, params),
            "folder_trust/request" => {
                // It comes as the session opens, often before anybody looks.
                let root = core.root(&session);
                if core.in_turn(&root) {
                    ask_trust(core, out, id, params.clone());
                } else {
                    core.parked.push((root, id, params.clone()));
                }
            }
            _ => out.host.push(frame),
        }
    }

    pub(super) fn notified(&mut self, core: &mut Core, out: &mut Out, method: &str, frame: Value) {
        let Some(name) = ext(method) else {
            out.host.push(frame);
            return;
        };
        let params = &frame["params"];
        if name == "sessions/changed" {
            if !core.headless {
                self.modes.observed(out, params, &Self::sessions(core));
            }
            return;
        }
        let session = self.wire(text(params, "sessionId").unwrap_or_default());
        let update = &params["update"];
        let kind = text(update, "sessionUpdate").unwrap_or_default();
        if session.is_empty() || core.replaying(&session) {
            return;
        }
        let top = core.sessions.contains_key(&session);
        match kind {
            "subagent_spawned" if !core.headless => self.spawned(core, out, &session, update),
            "subagent_finished" if !core.headless => self.finished(out, update),
            _ if !top => {}
            "model_changed" => {
                if let Some(model) = text(update, "model_id") {
                    self.chats.entry(session).or_default().model = model.to_string();
                }
            }
            "retry_state" => {
                if text(update, "type") == Some("retrying") {
                    self.chats.entry(session.clone()).or_default().retrying = true;
                    let mut retry = json!({ "attempt": update["attempt"].as_u64().unwrap_or(1) });
                    if let Some(reason) = text(update, "reason") {
                        retry["error"] = json!({ "message": reason });
                    }
                    notice(out, &session, "opencode/retry", retry);
                } else {
                    self.clear_retry(out, &session);
                }
            }
            "auto_compact_started" => {
                let mut body = json!({ "status": "started" });
                if let Some(reason) = text(update, "reason") {
                    body["reason"] = json!(reason);
                }
                notice(out, &session, "opencode/compaction", body);
            }
            "auto_compact_completed" => {
                notice(
                    out,
                    &session,
                    "opencode/compaction",
                    json!({ "status": "completed" }),
                );
                self.usage(out, &session, update["tokens_after"].as_u64().unwrap_or(0));
            }
            "auto_compact_failed" | "auto_compact_cancelled" => {
                let why = text(update, "error").unwrap_or("Compaction was cancelled");
                notice(
                    out,
                    &session,
                    "opencode/compaction",
                    json!({ "status": "failed", "error": { "message": why } }),
                );
            }
            "task_backgrounded" => {
                if let (Some(task), Some(call)) =
                    (text(update, "task_id"), text(update, "tool_call_id"))
                {
                    self.tasks.insert(task.to_string(), call.to_string());
                    out.update(
                        &session,
                        json!({ "sessionUpdate": "tool_call_update", "toolCallId": call,
                            "_meta": { "terminal_info": { "terminal_id": task } } }),
                    );
                }
            }
            "task_completed" => {
                let task = &update["task_snapshot"];
                if let Some((id, call)) =
                    text(task, "task_id").and_then(|id| self.tasks.remove_entry(id))
                {
                    let mut exit = json!({ "terminal_id": id });
                    if let Some(code) = task["exit_code"].as_i64() {
                        exit["exit_code"] = json!(code);
                    }
                    let mut done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": call,
                        "status": "completed", "_meta": { "terminal_exit": exit } });
                    if let Some(output) = text(task, "output") {
                        done["content"] = json!([text_content(output)]);
                    }
                    out.update(&session, done);
                }
            }
            _ => {}
        }
    }

    fn spawned(&mut self, core: &mut Core, out: &mut Out, session: &str, update: &Value) {
        let Some(child) = text(update, "child_session_id").or_else(|| text(update, "subagent_id"))
        else {
            return;
        };
        let parent =
            text(update, "parent_session_id").map_or_else(|| session.to_string(), |p| self.wire(p));
        let description = text(update, "description");
        let input = self
            .dispatches
            .find(&parent, description)
            .map(|call| self.dispatches.merge(&parent, &call))
            .unwrap_or_default();
        // A resumed subagent keeps its session; the chat gets a new card.
        let runs = self.children.get(child).map_or(1, |c| c.runs + 1);
        let wire = if runs == 1 {
            child.to_string()
        } else {
            format!("{child}.{runs}")
        };
        let role = text(update, "subagent_type");
        let root = core.root(&parent);
        core.children.insert(wire.clone(), root);
        shared::announce(
            out,
            &parent,
            &wire,
            description.or(role).unwrap_or("Subagent"),
            text(&input, "prompt").or(role),
            true,
            text(update, "model"),
        );
        self.children.insert(
            child.to_string(),
            Child {
                parent,
                id: text(update, "subagent_id").unwrap_or(child).to_string(),
                wire,
                runs,
                done: false,
            },
        );
    }

    fn finished(&mut self, out: &mut Out, update: &Value) {
        let key = text(update, "child_session_id").or_else(|| text(update, "subagent_id"));
        let Some(child) = key
            .and_then(|key| self.children.get_mut(key))
            .filter(|c| !c.done)
        else {
            return;
        };
        child.done = true;
        if let Some(output) = text(update, "output") {
            out.update(
                &child.parent,
                json!({ "sessionUpdate": "session_message", "senderSessionId": child.wire,
                    "recipientSessionId": child.parent,
                    "content": [{ "type": "text", "text": output }] }),
            );
        }
        let mut state = shared::ended(
            text(update, "status").unwrap_or_default(),
            text(update, "error"),
        );
        if let Some(tokens) = update["tokens_used"].as_u64().filter(|t| *t > 0) {
            state["usage"] = json!({ "totalTokens": tokens });
        }
        shared::settle(out, &child.parent, &child.wire, state);
    }
}

fn notice(out: &mut Out, session: &str, key: &str, body: Value) {
    out.update(
        session,
        json!({ "sessionUpdate": "session_info_update", "_meta": { key: body } }),
    );
}

/// Grok counts cached tokens in its input; the host counts them apart.
fn turn_usage(usage: &Value) -> Option<Value> {
    let count = |key: &str| usage[key].as_u64().unwrap_or(0);
    let total = usage["totalTokens"].as_u64()?;
    let (read, write) = (count("cachedReadTokens"), count("cacheCreationTokens"));
    Some(json!({
        "totalTokens": total,
        "inputTokens": count("inputTokens").saturating_sub(read).saturating_sub(write),
        "outputTokens": count("outputTokens"),
        "cachedReadTokens": read,
        "cachedWriteTokens": write,
        "thoughtTokens": count("reasoningTokens"),
    }))
}
