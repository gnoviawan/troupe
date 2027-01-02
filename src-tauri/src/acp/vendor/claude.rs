//! Claude Agent ACP on the wire. [`Claude`] rewrites single lines in both
//! directions of the plain connection:
//!
//! - `initialize` declares `session.notices` and `session.compaction`;
//! - each session asks for a few raw SDK messages and, in an untrusted
//!   folder, loads no project settings;
//! - notices, compaction, retries and the end of a turn become updates the
//!   driver knows (`claude_status`), and repeated file bytes go
//!   (`claude_payload`).
//!
//! Every other line passes untouched and mostly unparsed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};

use super::claude_home;
use super::claude_payload::Payloads;
use super::claude_status::{raw_filters, Status};
use super::claude_trust::{canonical, Gate, Registered};
use super::{is_open, list, note, object, text, Env};
use crate::acp::config::AgentConfig;
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::session_trace;
use crate::acp::slash;

const RAW: &str = "_claude/sdkMessage";
/// Tool updates shorter than this hold no bytes worth removing.
const SMALL_TOOL_UPDATE: usize = 1024;

/// What one line becomes.
#[derive(Debug, PartialEq)]
pub(crate) enum Lines {
    Same(String),
    Changed(Vec<String>),
}

#[derive(Default)]
struct Chat {
    status: Status,
    /// The raw messages the host itself asked for.
    asked: Value,
    /// What the next prompt has to tell, see [`claude_home::tell`].
    untold: Option<String>,
}

/// A request that opens a session or runs a turn.
struct Sent {
    method: String,
    session: String,
    /// See [`Chat::asked`].
    asked: Value,
    /// See [`Chat::untold`]. Of a prompt, what it told.
    untold: Option<String>,
}

pub(crate) struct Claude {
    gate: Arc<Gate>,
    _registered: Registered,
    chats: HashMap<String, Chat>,
    /// Requests that open a session or run a turn, by id.
    sent: HashMap<String, Sent>,
    payloads: Payloads,
    /// Sessions whose retry line shows.
    retrying: usize,
}

fn has(line: &str, needle: &str) -> bool {
    memchr::memmem::find(line.as_bytes(), needle.as_bytes()).is_some()
}

fn parse(line: &str) -> Option<Value> {
    serde_json::from_str::<Value>(line)
        .ok()
        .filter(Value::is_object)
}

fn frame(session: &str, update: Value) -> String {
    note(
        "session/update",
        json!({ "sessionId": session, "update": update }),
    )
    .to_string()
}

fn matches(filter: &Value, message: &Value) -> bool {
    let same = |key: &str, value: Option<&Value>| match filter.get(key) {
        None => true,
        Some(want) => Some(want) == value,
    };
    filter.get("type") == message.get("type")
        && same("subtype", message.get("subtype"))
        && same("origin", message.pointer("/origin/kind"))
}

fn asked_for(asked: &Value, message: &Value) -> bool {
    match asked {
        Value::Bool(all) => *all,
        Value::Array(filters) => filters.iter().any(|f| matches(f, message)),
        _ => false,
    }
}

/// Add this adapter's filters to those `claude` already has. Returns the
/// filters the host asked for.
fn ask_raw(claude: &mut serde_json::Map<String, Value>) -> Value {
    let asked = claude
        .get("emitRawSDKMessages")
        .cloned()
        .unwrap_or(Value::Null);
    let mut filters = match &asked {
        Value::Bool(true) => return asked,
        Value::Array(filters) => filters.clone(),
        _ => Vec::new(),
    };
    for filter in raw_filters() {
        if !filters.contains(&filter) {
            filters.push(filter);
        }
    }
    claude.insert("emitRawSDKMessages".into(), Value::Array(filters));
    asked
}

impl Claude {
    pub(crate) fn of(
        config: &AgentConfig,
        agent: &str,
        store: Option<Arc<SessionPersistence>>,
        namespace: Option<String>,
    ) -> Option<Self> {
        if !crate::acp::manager::is_claude_agent_acp(config) {
            return None;
        }
        let env = Env(config.env.clone().into_iter().collect());
        log::info!("[acp-claude] wire translation on for agent {agent}");
        Some(Self::new(agent, Gate::new(&env, store, namespace)))
    }

    fn new(agent: &str, gate: Gate) -> Self {
        let gate = Arc::new(gate);
        Self {
            _registered: Registered::new(agent, gate.clone()),
            gate,
            chats: HashMap::new(),
            sent: HashMap::new(),
            payloads: Payloads::default(),
            retrying: 0,
        }
    }

    /// One line from the host to the agent.
    pub(crate) fn host_sent(&mut self, line: String) -> String {
        let opens = [
            "\"session/new\"",
            "\"session/load\"",
            "\"session/resume\"",
            "\"session/fork\"",
        ]
        .iter()
        .any(|m| has(&line, m));
        let other = ["\"initialize\"", "\"session/prompt\"", "\"session/close\""]
            .iter()
            .any(|m| has(&line, m));
        if !opens && !other {
            return line;
        }
        let Some(mut frame) = parse(&line) else {
            return line;
        };
        let method = text(&frame, "method").unwrap_or_default().to_string();
        let id = frame.get("id").map(Value::to_string);
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        match method.as_str() {
            "initialize" => {
                let caps = object(&mut frame["params"], "clientCapabilities");
                let caps = caps.entry("session").or_insert_with(|| json!({}));
                if !caps.is_object() {
                    *caps = json!({});
                }
                caps["notices"] = json!({});
                caps["compaction"] = json!({});
                frame.to_string()
            }
            m if is_open(m) || m == "session/fork" => {
                let (asked, untold) = self.prepare(&mut frame["params"], m == "session/new");
                if !session.is_empty() {
                    let chat = self.chats.entry(session.clone()).or_default();
                    chat.asked = asked.clone();
                    chat.status.replaying = m == "session/load";
                    if m != "session/fork" {
                        chat.untold = untold.clone();
                    }
                }
                if let Some(id) = id {
                    let sent = Sent {
                        method,
                        session,
                        asked,
                        untold,
                    };
                    self.sent.insert(id, sent);
                }
                frame.to_string()
            }
            "session/prompt" => {
                // The host moves a command after the blocks that came with it.
                let blocks = list(&frame["params"], "prompt");
                let ends: Vec<&str> = [blocks.first(), blocks.last()]
                    .into_iter()
                    .flatten()
                    .filter_map(|block| text(block, "text"))
                    .collect();
                let manual = ends
                    .iter()
                    .any(|prompt| slash::trim_start(prompt).starts_with("/compact"));
                // With a note beside it a command would not run.
                let is_command = ends.iter().any(|prompt| slash::is_command(prompt));
                let chat = self.chats.entry(session.clone()).or_default();
                chat.status.manual = manual;
                let untold = chat.untold.take_if(|_| !is_command);
                let told = untold.as_ref().and_then(|note| {
                    let blocks = frame["params"]["prompt"].as_array_mut()?;
                    blocks.push(json!({ "type": "text", "text": note }));
                    Some(frame.to_string())
                });
                if let Some(id) = id {
                    let sent = Sent {
                        method,
                        session,
                        asked: Value::Null,
                        untold,
                    };
                    self.sent.insert(id, sent);
                }
                told.unwrap_or(line)
            }
            "session/close" => {
                self.chats.remove(&session);
                self.count_retries();
                line
            }
            _ => line,
        }
    }

    /// Returns the raw messages the host asked for, and what a prompt has to tell.
    fn prepare(&self, params: &mut Value, new: bool) -> (Value, Option<String>) {
        let cwd = Path::new(text(params, "cwd").unwrap_or_default()).to_path_buf();
        let meta = object(params, "_meta");
        let claude = meta.entry("claudeCode").or_insert_with(|| json!({}));
        if !claude.is_object() {
            *claude = json!({});
        }
        let Value::Object(claude) = claude else {
            return (Value::Null, None);
        };
        let asked = ask_raw(claude);
        let sources = claude
            .get("options")
            .and_then(|o| o.get("settingSources"))
            .and_then(Value::as_array);
        let loads_project =
            sources.is_none_or(|sources| sources.iter().any(|s| s == "project" || s == "local"));
        let held_back = loads_project && self.gate.holds_back(&cwd, new);
        if held_back {
            let kept: Vec<Value> = match sources {
                Some(sources) => sources.iter().filter(|s| *s == "user").cloned().collect(),
                None => vec![json!("user")],
            };
            self.gate.withhold(&cwd);
            let options = claude.entry("options").or_insert_with(|| json!({}));
            if !options.is_object() {
                *options = json!({});
            }
            options["settingSources"] = Value::Array(kept);
        }
        let untold = (held_back && crate::crew::is_home(&canonical(&cwd)))
            .then(|| claude_home::tell(params, &cwd))
            .flatten();
        (asked, untold)
    }

    fn count_retries(&mut self) {
        self.retrying = self.chats.values().filter(|c| c.status.busy()).count();
    }

    /// Whether a line of the agent may concern this adapter.
    fn concerns(&self, line: &str) -> bool {
        if self.retrying > 0 || has(line, "\"_claude/sdkMessage\"") {
            return true;
        }
        if has(line, "\"session/update\"") {
            return has(line, "\"notice\"")
                || has(line, "\"compaction_")
                || has(line, session_trace::SIGNAL)
                || (has(line, "\"toolCallId\"")
                    && (line.len() > SMALL_TOOL_UPDATE
                        || has(line, "\"toolResponse\"")
                        || has(line, "\"diff\"")
                        || has(line, "\"image\"")
                        || has(line, "\"document\"")
                        || has(line, "\"Read\"")));
        }
        !self.sent.is_empty() && has(line, "\"id\"") && !has(line, "\"method\"")
    }

    /// One line from the agent to the host.
    pub(crate) fn agent_sent(&mut self, line: String) -> Lines {
        if !self.concerns(&line) {
            return Lines::Same(line);
        }
        let Some(mut parsed) = parse(&line) else {
            return Lines::Same(line);
        };
        let method = text(&parsed, "method").map(str::to_string);
        let out = match method.as_deref() {
            None => self.replied(&parsed),
            Some(RAW) => self.raw(&parsed),
            Some("session/update") => self.update(&mut parsed),
            Some(_) => None,
        };
        match out {
            None => Lines::Same(line),
            Some((mut before, keep)) => {
                if keep {
                    before.push(line);
                }
                Lines::Changed(before)
            }
        }
    }

    /// Lines to send, and whether the original follows them.
    fn replied(&mut self, reply: &Value) -> Option<(Vec<String>, bool)> {
        let Sent {
            method,
            session,
            asked,
            untold,
        } = self.sent.remove(&reply.get("id")?.to_string())?;
        let mut out = Vec::new();
        if method == "session/prompt" {
            let chat = self.chats.get_mut(&session)?;
            chat.status.turn_over(&mut out);
            if reply.get("error").is_some() && chat.untold.is_none() {
                // The agent may not have read it.
                chat.untold = untold;
            }
            self.count_retries();
        } else {
            let id = text(&reply["result"], "sessionId").unwrap_or(&session);
            if !id.is_empty() {
                let chat = self.chats.entry(id.to_string()).or_default();
                chat.asked = asked;
                chat.status.replaying = false;
                if id != session {
                    chat.untold = untold;
                }
            }
        }
        (!out.is_empty()).then(|| (out.into_iter().map(|u| frame(&session, u)).collect(), true))
    }

    fn raw(&mut self, parsed: &Value) -> Option<(Vec<String>, bool)> {
        let params = &parsed["params"];
        let session = text(params, "sessionId")?;
        let message = params.get("message")?;
        let chat = self.chats.entry(session.to_string()).or_default();
        let mut out = Vec::new();
        chat.status.raw(message, &mut out);
        // What only this adapter asked for stays here.
        let keep =
            asked_for(&chat.asked, message) || !raw_filters().iter().any(|f| matches(f, message));
        self.count_retries();
        if keep && out.is_empty() {
            return None;
        }
        Some((out.into_iter().map(|u| frame(session, u)).collect(), keep))
    }

    fn update(&mut self, parsed: &mut Value) -> Option<(Vec<String>, bool)> {
        let session = text(&parsed["params"], "sessionId")?.to_string();
        let update = parsed.get_mut("params")?.get_mut("update")?;
        let kind = text(update, "sessionUpdate")?.to_string();
        let mut out = Vec::new();
        match kind.as_str() {
            "notice" | "compaction_update" | "compaction_summary_chunk" => {
                let status = &mut self.chats.entry(session.clone()).or_default().status;
                match kind.as_str() {
                    "notice" => status.notice(update, &mut out),
                    "compaction_update" => {
                        let mut ended = Vec::new();
                        status.clear_retry(&mut ended);
                        status.compaction(update, &mut out);
                        ended.append(&mut out);
                        out = ended;
                    }
                    _ => status.summary_chunk(update),
                }
                self.count_retries();
                Some((out.into_iter().map(|u| frame(&session, u)).collect(), false))
            }
            "session_info_update" => {
                let forged = update
                    .get("_meta")
                    .is_some_and(|meta| meta.get(session_trace::SIGNAL).is_some());
                if forged {
                    log::warn!("[acp-claude] dropped an agent-sent host signal");
                }
                forged.then(|| (Vec::new(), false))
            }
            "tool_call" | "tool_call_update" | "agent_message_chunk" | "agent_thought_chunk" => {
                if self.retrying > 0 {
                    if let Some(chat) = self.chats.get_mut(&session) {
                        chat.status.clear_retry(&mut out);
                    }
                    self.count_retries();
                }
                let mut lines: Vec<String> = out.into_iter().map(|u| frame(&session, u)).collect();
                if kind.starts_with("tool_call") && self.payloads.trim(update) {
                    lines.push(parsed.to_string());
                    return Some((lines, false));
                }
                (!lines.is_empty()).then_some((lines, true))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
