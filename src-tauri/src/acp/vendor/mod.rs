//! Cursor, Grok Build and OpenCode speak ACP and add methods of their own. An
//! [`Adapter`] sits on the wire between the host and such an agent and turns
//! those methods into the standard ACP the host already handles: elicitations,
//! subagent sessions, steering, plans, usage and modes. The driver and the
//! clients need no knowledge of either vendor.
//!
//! The adapter does no I/O on the wire itself. `agent_process::vendor_link`
//! feeds it frames and delivers what it returns.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agent_client_protocol::v1::schema::{EnvVariable, McpServer};
use serde_json::{json, Map, Value};

mod ask;
pub(crate) mod claude;
mod claude_payload;
mod claude_settings;
mod claude_status;
pub(crate) mod claude_trust;
mod codex;
mod cursor;
mod grok;
mod grok_ask;
mod grok_modes;
mod grok_tools;
pub(crate) mod installed;
pub(crate) mod opencode;
mod pi;
mod pi_ask;
mod pi_bridge;
mod pi_setup;
mod pi_wire;
mod shared;
pub(crate) mod trust;

use crate::acp::config::AgentConfig;
pub(crate) use pi::{launches as launches_pi, MARK as PI_MARK, NO_MCP_KEY};
pub(crate) use pi_bridge::{Heard, Inbox};
pub(crate) use pi_wire::BUILTIN as PI_COMMANDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Vendor {
    Cursor,
    Grok,
    OpenCode,
    Codex,
    Pi,
}

fn program_name(command: &str) -> String {
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let name = name.to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".ps1"] {
        if let Some(stem) = name.strip_suffix(suffix) {
            return stem.to_string();
        }
    }
    name
}

impl Vendor {
    pub(crate) fn of(config: &AgentConfig) -> Option<Self> {
        match config.config_id.as_deref() {
            Some("acp-registry:cursor") => return Some(Self::Cursor),
            Some("acp-registry:grok-build") => return Some(Self::Grok),
            _ => {}
        }
        if pi::launches(config) {
            return Some(Self::Pi);
        }
        if codex::launches(config) {
            return Some(Self::Codex);
        }
        let name = program_name(&config.command);
        let has = |arg: &str| config.args.iter().any(|a| a == arg);
        if name == "cursor-agent" && has("acp") {
            return Some(Self::Cursor);
        }
        let grok = name == "grok"
            || config
                .args
                .iter()
                .any(|a| a == "@xai-official/grok" || a.starts_with("@xai-official/grok@"));
        if grok && has("agent") && has("stdio") {
            return Some(Self::Grok);
        }
        opencode::is_opencode(config).then_some(Self::OpenCode)
    }

    /// Whether the adapter can sit in front of the ACP v2 bridge. Codex's
    /// only rewrites standard frames, one for one, and never starts the
    /// process again.
    pub(crate) fn takes_v2(self) -> bool {
        self == Self::Codex
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Cursor => "cursor",
            Self::Grok => "grok",
            Self::OpenCode => "opencode",
            Self::Codex => "codex",
            Self::Pi => "pi",
        }
    }
}

/// What the host knows about one launch of a vendor's agent.
pub struct Setup {
    vendor: Vendor,
    /// Nobody watches this agent's sessions (a one-shot run).
    headless: bool,
    shim: Arc<Shim>,
    shimmed: bool,
    launch: opencode::Launch,
}

impl Setup {
    pub(crate) fn of(config: &AgentConfig, headless: bool, shimmed: bool) -> Option<Self> {
        let vendor = Vendor::of(config)?;
        log::info!(
            "[acp-vendor] {} adapter on (headless={headless})",
            vendor.label()
        );
        Some(Self {
            vendor,
            headless,
            shim: Arc::default(),
            shimmed,
            launch: opencode::Launch {
                role: if headless { opencode::Role::Headless } else { opencode::Role::Chat },
                ..Default::default()
            },
        })
    }

    pub(crate) fn is_opencode(&self) -> bool {
        self.vendor == Vendor::OpenCode
    }

    pub(crate) fn with_launch(mut self, launch: opencode::Launch) -> Self {
        self.launch = launch;
        self
    }

    /// Whether the adapter sends `session_trace::SIGNAL`s.
    pub(crate) fn signals(&self) -> bool {
        self.vendor == Vendor::Pi
    }

    /// The sinks the browser shim reports to.
    #[cfg(unix)]
    pub(crate) fn shim_sinks(
        &self,
        sinks: &[Arc<dyn crate::web::EventSink>],
    ) -> Vec<Arc<dyn crate::web::EventSink>> {
        if matches!(self.vendor, Vendor::Codex | Vendor::Pi) {
            return sinks.to_vec();
        }
        self.shim.0.lock().sinks = sinks.to_vec();
        vec![self.shim.clone()]
    }

    pub(crate) fn takes_v2(&self) -> bool {
        self.vendor.takes_v2()
    }

    /// Adjust the launch environment and return the adapter.
    pub(crate) fn start(self, server: &mut McpServer) -> Adapter {
        let mut env = Env::default();
        let mut args = Vec::new();
        if let McpServer::Stdio(stdio) = server {
            env = Env(stdio
                .env
                .iter()
                .map(|var| (var.name.clone(), var.value.clone()))
                .collect());
            let mut set = |name: &str, value: &str| {
                if !env.0.contains_key(name) {
                    stdio.env.push(EnvVariable::new(name, value));
                }
            };
            match self.vendor {
                // Cursor refuses to open a browser in an SSH session. The shim
                // only records the address, so that refusal helps nobody.
                Vendor::Cursor if self.shimmed => set("CURSOR_AGENT_CLI_ASSUME_SSH", "0"),
                Vendor::Cursor => {}
                // The pinned `npx` package is Troupe's to update.
                Vendor::Grok
                    if stdio
                        .args
                        .iter()
                        .any(|a| a.starts_with("@xai-official/grok")) =>
                {
                    set("GROK_DISABLE_AUTOUPDATER", "1");
                }
                Vendor::Grok | Vendor::OpenCode | Vendor::Codex | Vendor::Pi => {}
            }
            if self.vendor == Vendor::Cursor && installed::is_managed(&stdio.command, &stdio.args) {
                cursor::insert_flags(&mut stdio.args, &["--disable-auto-update".to_string()]);
            }
            args.clone_from(&stdio.args);
        }
        let side = match self.vendor {
            Vendor::Cursor => Side::Cursor(Box::new(cursor::Cursor::new(&env, args))),
            Vendor::Grok => Side::Grok(Box::new(grok::Grok::new(&env, &args, self.headless))),
            Vendor::OpenCode => Side::OpenCode(Box::new(opencode::OpenCode::new(
                self.launch,
                match server {
                    McpServer::Stdio(stdio) => Some(stdio),
                    _ => None,
                },
            ))),
            Vendor::Codex => Side::Codex(Box::new(codex::Codex::start(server))),
            Vendor::Pi => {
                let role = match (self.headless, matches!(self.launch.role, opencode::Role::Orchestrated)) {
                    (true, _) => pi::Role::Headless,
                    (_, true) => pi::Role::Child,
                    _ => pi::Role::Chat,
                };
                Side::Pi(Box::new(pi::Pi::start(server, role)))
            }
        };
        Adapter {
            core: Core {
                headless: self.headless,
                shim: self.shim,
                ..Core::default()
            },
            side,
        }
    }
}

/// What the browser shim catches. While the adapter may show the sign-in page
/// itself, the shim's report waits, so the page does not show twice.
#[derive(Default)]
struct Shim(parking_lot::Mutex<ShimState>);

#[derive(Default)]
struct ShimState {
    sinks: Vec<Arc<dyn crate::web::EventSink>>,
    held: Option<Vec<crate::web::sink::AcpEvent>>,
}

impl Shim {
    fn hold(&self) {
        self.0.lock().held = Some(Vec::new());
    }

    /// Let reports through again, with or without those held.
    fn release(&self, deliver: bool) {
        let mut state = self.0.lock();
        let held = state.held.take().unwrap_or_default();
        if deliver {
            for event in &held {
                state.sinks.iter().for_each(|sink| sink.emit(event));
            }
        }
    }
}

impl crate::web::EventSink for Shim {
    fn emit(&self, event: &crate::web::sink::AcpEvent) {
        let mut state = self.0.lock();
        match &mut state.held {
            Some(held) => held.push(event.clone()),
            None => state.sinks.iter().for_each(|sink| sink.emit(event)),
        }
    }
}

/// Whether an answer to a translated form trusts a folder or approves a plan.
pub(crate) fn approves(content: &Value) -> bool {
    // Read as the answer itself is read, so padding cannot slip past.
    let answered =
        ask::Answered::of(&json!({ "result": { "action": "accept", "content": content } }));
    ask::trusts(&answered) || ask::verdict(&answered) == ask::Verdict::Approve
}

const TRANSLATED: &str = "troupe/vendor";

/// Whether an adapter made this elicitation of a request of the agent's own.
/// A session that shows no elicitations refuses it with an error, and the
/// adapter then hands on the agent's request as it came.
pub(crate) fn translated(meta: Option<&Map<String, Value>>) -> bool {
    meta.is_some_and(|meta| meta.contains_key(TRANSLATED))
}

/// The environment of the agent process.
#[derive(Default)]
struct Env(HashMap<String, String>);

impl Env {
    fn get(&self, name: &str) -> Option<String> {
        self.0
            .get(name)
            .cloned()
            .or_else(|| std::env::var(name).ok())
            .filter(|value| !value.trim().is_empty())
    }

    fn home(&self) -> Option<PathBuf> {
        self.get(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
    }
}

/// Start the agent again with other arguments.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Restart {
    pub args: Vec<String>,
    /// Variables to set for the new process.
    pub env: Vec<(String, String)>,
}

/// What one frame leads to.
#[derive(Debug, Default)]
pub(crate) struct Out {
    pub host: Vec<Value>,
    pub agent: Vec<Value>,
    /// Do this before `agent` is written.
    pub restart: Option<Restart>,
}

impl Out {
    fn update(&mut self, session: &str, update: Value) {
        self.host.push(note(
            "session/update",
            json!({ "sessionId": session, "update": update }),
        ));
    }
}

fn note(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

fn call(id: Value, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

fn reply(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn fail(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

const INTERNAL: i64 = -32603;
const METHOD_NOT_FOUND: i64 = -32601;
const AUTH_REQUIRED: i64 = -32000;

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// `value[key]` as an object, made one when it is not.
fn object<'a>(value: &'a mut Value, key: &str) -> &'a mut Map<String, Value> {
    if !value.is_object() {
        *value = json!({});
    }
    let slot = &mut value[key];
    if !slot.is_object() {
        *slot = json!({});
    }
    match slot {
        Value::Object(map) => map,
        _ => unreachable!("just made an object"),
    }
}

fn text_content(text: &str) -> Value {
    json!({ "type": "content", "content": { "type": "text", "text": text } })
}

/// A request of the host that waits for the agent.
#[derive(Debug, Clone)]
struct Sent {
    method: String,
    session: String,
    /// Kept for the requests an adapter may need again.
    params: Value,
}

#[derive(Default)]
struct Session {
    cwd: PathBuf,
    turn: bool,
    /// `session/load` replays history.
    replaying: bool,
    /// Slash commands the agent offers, with the skill file behind each.
    commands: HashMap<String, Option<String>>,
}

/// Turns the host's answer to an elicitation into the agent's answer.
type Answer = Box<dyn FnOnce(&ask::Answered) -> Result<Value, ()> + Send>;

struct Asked {
    id: Value,
    session: String,
    answer: Answer,
    /// The agent's request.
    origin: Value,
    /// A folder trust question: unanswered, it is asked again.
    again: Option<Value>,
    /// The sign-in page: only a refusal goes to the agent, as this request.
    refuse: Option<&'static str>,
}

const MAX_TRACKED_CALLS: usize = 4096;

/// State both vendors share.
#[derive(Default)]
struct Core {
    headless: bool,
    shim: Arc<Shim>,
    next: u64,
    sent: HashMap<String, Sent>,
    asked: HashMap<String, Asked>,
    /// The vendor request being handled.
    origin: Value,
    sessions: HashMap<String, Session>,
    /// Tool call id to its chat session.
    calls: HashMap<String, String>,
    /// Child session to its chat session.
    children: HashMap<String, String>,
    /// Trust questions that wait for a turn of their session.
    parked: Vec<(String, Value, Value)>,
    /// Questions that wait behind a trust question of their session.
    behind: Vec<(String, Value)>,
}

impl Core {
    fn id(&mut self) -> Value {
        self.next += 1;
        json!(format!("troupe-vendor-{}", self.next))
    }

    fn root(&self, session: &str) -> String {
        self.children
            .get(session)
            .cloned()
            .unwrap_or_else(|| session.to_string())
    }

    fn bind(&mut self, call: &str, session: &str) {
        if self.calls.len() >= MAX_TRACKED_CALLS {
            self.calls.clear();
        }
        let root = self.root(session);
        self.calls.insert(call.to_string(), root);
    }

    /// The chat a request without a session id belongs to.
    fn session_of(&self, call: Option<&str>) -> Option<String> {
        if let Some(session) = call.and_then(|call| self.calls.get(call)) {
            return Some(session.clone());
        }
        let mut running = self.sessions.iter().filter(|(_, s)| s.turn);
        match (running.next(), running.next()) {
            (Some((id, _)), None) => Some(id.clone()),
            (None, _) if self.sessions.len() == 1 => self.sessions.keys().next().cloned(),
            _ => None,
        }
    }

    fn in_turn(&self, session: &str) -> bool {
        self.sessions.get(session).is_some_and(|s| s.turn)
    }

    fn replaying(&self, session: &str) -> bool {
        self.sessions
            .get(&self.root(session))
            .is_some_and(|s| s.replaying)
    }

    fn cwd(&self, session: &str) -> PathBuf {
        self.sessions
            .get(&self.root(session))
            .map(|s| s.cwd.clone())
            .unwrap_or_default()
    }

    /// Show `form` in the chat of `session`.
    fn ask(&mut self, out: &mut Out, id: Value, session: &str, mut form: Value, answer: Answer) {
        let root = self.root(session);
        form["sessionId"] = json!(session);
        object(&mut form, "_meta").insert(TRANSLATED.into(), json!(true));
        let waits = self
            .asked
            .values()
            .any(|a| a.again.is_some() && a.session == root);
        let key = self.id();
        let shown = call(key.clone(), "elicitation/create", form);
        if waits {
            self.behind.push((root.clone(), shown));
        } else {
            out.host.push(shown);
        }
        self.asked.insert(
            key.to_string(),
            Asked {
                id,
                origin: self.origin.clone(),
                session: root,
                answer,
                again: None,
                refuse: None,
            },
        );
    }

    fn answered(&mut self, out: &mut Out, asked: Asked, frame: &Value) {
        let answered = ask::Answered::of(frame);
        if let Some(method) = asked.refuse {
            if answered.action != ask::Action::Accept {
                out.agent.push(call(asked.id, method, json!({})));
            }
            return;
        }
        if let Some(params) = asked.again {
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.behind)
                .into_iter()
                .partition(|(s, _)| *s == asked.session);
            self.behind = later;
            let refused = frame.get("error").is_some();
            for (_, shown) in now {
                if refused || answered.action != ask::Action::Cancel {
                    out.host.push(shown);
                } else if let Some(next) = self.asked.remove(&shown["id"].to_string()) {
                    self.answered(out, next, frame);
                }
            }
            if !refused && answered.action == ask::Action::Cancel {
                // The turn ended first. Ask in the next one.
                self.parked.push((asked.session, asked.id, params));
                return;
            }
        }
        if frame.get("error").is_some() && !asked.origin.is_null() {
            log::info!(
                "[acp-vendor] this session shows no questions; the request goes on as it came"
            );
            out.host.push(asked.origin);
            return;
        }
        match (asked.answer)(&answered) {
            Ok(result) => out.agent.push(reply(asked.id, result)),
            Err(()) => out
                .agent
                .push(fail(asked.id, -32800, "The request was cancelled")),
        }
    }
}

enum Side {
    Cursor(Box<cursor::Cursor>),
    Grok(Box<grok::Grok>),
    OpenCode(Box<opencode::OpenCode>),
    Codex(Box<codex::Codex>),
    Pi(Box<pi::Pi>),
}

pub(crate) struct Adapter {
    core: Core,
    side: Side,
}

fn is_open(method: &str) -> bool {
    matches!(method, "session/new" | "session/load" | "session/resume")
}

impl Adapter {
    /// What reaches the adapter beside the agent's output.
    pub(crate) fn inbox(&mut self) -> Option<Inbox> {
        match &mut self.side {
            Side::Pi(side) => side.inbox(),
            _ => None,
        }
    }

    /// When [`Self::tick`] is due.
    pub(crate) fn deadline(&self) -> Option<std::time::Instant> {
        match &self.side {
            Side::OpenCode(side) => side.deadline(),
            _ => None,
        }
    }

    pub(crate) fn heard(&mut self, heard: Heard) -> Out {
        match &mut self.side {
            Side::Pi(side) => side.heard(heard),
            _ => Out::default(),
        }
    }

    pub(crate) fn tick(&mut self, now: std::time::Instant) -> Out {
        let mut out = Out::default();
        if let Side::OpenCode(side) = &mut self.side {
            side.tick(&mut out, now);
        }
        self.relinked(out)
    }

    /// One frame from the host to the agent.
    pub(crate) fn host_sent(&mut self, frame: Value) -> Out {
        let out = self.host_frame(frame);
        self.relinked(out)
    }

    /// One frame from the agent to the host.
    pub(crate) fn agent_sent(&mut self, frame: Value) -> Out {
        let (frame, more) = match &mut self.side {
            Side::OpenCode(side) => match side.relink.as_mut() {
                Some(relink) => relink.take(frame),
                None => (Some(frame), Vec::new()),
            },
            _ => (Some(frame), Vec::new()),
        };
        let out = frame.map(|frame| self.agent_frame(frame)).unwrap_or_default();
        let mut out = self.relinked(out);
        out.agent.extend(more);
        out
    }

    fn relinked(&mut self, mut out: Out) -> Out {
        if let Side::OpenCode(side) = &mut self.side {
            for frame in out.host.iter().filter(|f| f.get("method").is_none()) {
                if let Some(id) = frame.get("id") {
                    self.core.sent.remove(&id.to_string());
                }
            }
            if let Some(relink) = &mut side.relink {
                relink.out(&mut out);
            }
        }
        out
    }

    fn host_frame(&mut self, mut frame: Value) -> Out {
        if let Side::Codex(side) = &mut self.side {
            return side.host_sent(frame);
        }
        if let Side::Pi(side) = &mut self.side {
            return side.host_sent(frame);
        }
        let mut out = Out::default();
        let id = frame.get("id").cloned();
        let Some(method) = frame
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            match id.and_then(|id| self.core.asked.remove(&id.to_string())) {
                Some(asked) => self.core.answered(&mut out, asked, &frame),
                None => match &mut self.side {
                    Side::OpenCode(side) => side.answered(&mut out, frame),
                    _ => out.agent.push(frame),
                },
            }
            return out;
        };
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        match method.as_str() {
            m if is_open(m) => {
                if !session.is_empty() {
                    let entry = self.core.sessions.entry(session.clone()).or_default();
                    entry.cwd = PathBuf::from(text(&frame["params"], "cwd").unwrap_or_default());
                    entry.replaying = m == "session/load";
                }
            }
            "session/prompt" => {
                let entry = self.core.sessions.entry(session.clone()).or_default();
                entry.turn = true;
                let vendor = self.side.vendor();
                shared::native_skills(vendor, &entry.commands, &mut frame["params"]);
                let (now, later) = std::mem::take(&mut self.core.parked)
                    .into_iter()
                    .partition(|(s, ..)| *s == session);
                self.core.parked = later;
                for (_, id, params) in now {
                    grok_ask::ask_trust(&mut self.core, &mut out, id, params);
                }
            }
            "session/close" => {
                self.core.sessions.remove(&session);
                self.core.parked.retain(|(s, ..)| *s != session);
            }
            _ => {}
        }
        if let Some(id) = &id {
            let keep = is_open(&method)
                || matches!(
                    method.as_str(),
                    "initialize"
                        | "authenticate"
                        | "session/set_mode"
                        | "session/set_config_option"
                );
            self.core.sent.insert(
                id.to_string(),
                Sent {
                    method: method.clone(),
                    session: session.clone(),
                    params: if keep {
                        frame["params"].clone()
                    } else {
                        Value::Null
                    },
                },
            );
        }
        match &mut self.side {
            Side::Cursor(side) => side.host_sent(&mut self.core, &mut out, &method, frame),
            Side::Grok(side) => side.host_sent(&mut self.core, &mut out, &method, frame),
            Side::OpenCode(side) => side.host_sent(&mut self.core, &mut out, &method, frame),
            Side::Codex(_) | Side::Pi(_) => out.agent.push(frame),
        }
        out
    }

    fn agent_frame(&mut self, frame: Value) -> Out {
        if let Side::Codex(side) = &mut self.side {
            return side.agent_sent(frame);
        }
        if let Side::Pi(side) = &mut self.side {
            return side.agent_sent(frame);
        }
        let mut out = Out::default();
        let method = frame
            .get("method")
            .and_then(Value::as_str)
            .map(str::to_string);
        let id = frame.get("id").filter(|id| !id.is_null()).cloned();
        match (method, id) {
            (None, Some(id)) => {
                let Some(sent) = self.core.sent.remove(&id.to_string()) else {
                    match &mut self.side {
                        Side::Cursor(side) => side.own_reply(&mut self.core, &mut out, frame),
                        Side::Grok(side) => side.own_reply(&mut self.core, &mut out, frame),
                        Side::OpenCode(side) => side.own_reply(&mut self.core, &mut out, frame),
                        Side::Codex(_) | Side::Pi(_) => out.host.push(frame),
                    }
                    return out;
                };
                let ok = frame.get("error").is_none();
                match sent.method.as_str() {
                    "session/prompt" => {
                        if let Some(s) = self.core.sessions.get_mut(&sent.session) {
                            s.turn = false;
                        }
                    }
                    m if is_open(m) => {
                        let session = text(&frame["result"], "sessionId")
                            .map_or_else(|| sent.session.clone(), str::to_string);
                        if ok {
                            let entry = self.core.sessions.entry(session).or_default();
                            entry.cwd =
                                PathBuf::from(text(&sent.params, "cwd").unwrap_or_default());
                            entry.replaying = false;
                        } else {
                            self.core.sessions.remove(&session);
                        }
                    }
                    _ => {}
                }
                match &mut self.side {
                    Side::Cursor(side) => side.replied(&mut self.core, &mut out, sent, frame),
                    Side::Grok(side) => side.replied(&mut self.core, &mut out, sent, frame),
                    Side::OpenCode(side) => side.replied(&mut self.core, &mut out, sent, frame),
                    Side::Codex(_) | Side::Pi(_) => out.host.push(frame),
                }
            }
            (Some(method), None) if method == "session/update" => {
                let session = text(&frame["params"], "sessionId")
                    .unwrap_or_default()
                    .to_string();
                let update = &frame["params"]["update"];
                match text(update, "sessionUpdate") {
                    Some("tool_call" | "tool_call_update") => {
                        if let Some(call) = text(update, "toolCallId") {
                            self.core.bind(call, &session);
                        }
                    }
                    Some("available_commands_update") => {
                        let commands = list(update, "availableCommands")
                            .iter()
                            .filter_map(|c| {
                                let path = text(&c["_meta"], "path").map(str::to_string);
                                Some((text(c, "name")?.to_string(), path))
                            })
                            .collect();
                        // They may come before the reply that names the session.
                        if !self.core.children.contains_key(&session) {
                            self.core
                                .sessions
                                .entry(session.clone())
                                .or_default()
                                .commands = commands;
                        }
                    }
                    _ => {}
                }
                match &mut self.side {
                    Side::Cursor(side) => side.update(&mut self.core, &mut out, &session, frame),
                    Side::Grok(side) => side.update(&mut self.core, &mut out, &session, frame),
                    Side::OpenCode(side) => side.update(&mut self.core, &mut out, &session, frame),
                    Side::Codex(_) | Side::Pi(_) => out.host.push(frame),
                }
            }
            (Some(method), Some(id)) => {
                if method == "session/request_permission" {
                    let params = &frame["params"];
                    if let (Some(call), Some(session)) = (
                        text(&params["toolCall"], "toolCallId"),
                        text(params, "sessionId"),
                    ) {
                        self.core.bind(call, session);
                    }
                }
                if method.starts_with("cursor/") || method.contains("x.ai/") {
                    self.core.origin = frame.clone();
                }
                match &mut self.side {
                    Side::Cursor(side) => {
                        side.request(&mut self.core, &mut out, &method, id, frame);
                    }
                    Side::Grok(side) => side.request(&mut self.core, &mut out, &method, id, frame),
                    Side::OpenCode(side) => {
                        side.request(&mut self.core, &mut out, &method, id, frame);
                    }
                    Side::Codex(_) | Side::Pi(_) => out.host.push(frame),
                }
                self.core.origin = Value::Null;
            }
            (Some(method), None) => match &mut self.side {
                Side::Cursor(_) | Side::Codex(_) | Side::Pi(_) => out.host.push(frame),
                Side::Grok(side) => side.notified(&mut self.core, &mut out, &method, frame),
                Side::OpenCode(side) => side.notified(&mut self.core, &mut out, &method, frame),
            },
            (None, None) => out.host.push(frame),
        }
        out
    }
}

impl Side {
    fn vendor(&self) -> Vendor {
        match self {
            Self::Cursor(_) => Vendor::Cursor,
            Self::Grok(_) => Vendor::Grok,
            Self::OpenCode(_) => Vendor::OpenCode,
            Self::Codex(_) => Vendor::Codex,
            Self::Pi(_) => Vendor::Pi,
        }
    }
}

/// `path` without the `\\?\` prefix Windows puts on canonical paths.
fn plain(path: &Path) -> String {
    crate::path_validation::strip_verbatim_prefix(&path.to_string_lossy()).into_owned()
}

#[cfg(test)]
mod edge_tests;
#[cfg(test)]
mod tests;
