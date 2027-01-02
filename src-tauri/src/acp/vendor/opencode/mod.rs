//! OpenCode 2 on the wire. [`OpenCode`] turns what `opencode acp` does its
//! own way into the ACP the driver knows. Each [`Stage`] handles one concern
//! and sees the frames the stages before it let through.
//!
//! OpenCode 1 and anything else behind this id pass untouched: the stages
//! run only after `initialize` named an OpenCode 2 or later.

#![allow(dead_code, unused_imports)] // SKELETON

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use agent_client_protocol::v1::schema::{EnvVariable, McpServerStdio};
use serde_json::{json, Value};

#[allow(unused_imports)]
use super::{
    call, fail, is_open, list, note, object, plain, reply, text, text_content, Core, Env, Out,
    Restart, Sent, INTERNAL,
};
use crate::acp::config::AgentConfig;
use crate::acp::session_persistence::SessionPersistence;
use crate::acp::session_trace::{self, Kind};

mod asks;
mod attach;
mod children;
mod commands;
mod errors;
pub(crate) mod launch;
mod live;
mod mcp;
mod modes;
mod prompt;
mod sessions;
mod status;
mod tools;
mod turns;

pub(crate) use launch as safety;
pub(crate) use live::{live, Live};
pub(crate) use prompt::leads_with_command;

/// `_meta` key on `agentCapabilities` that tells clients this adapter runs.
pub(crate) const CAPABILITY: &str = "troupe/opencode";
/// `_meta` key on a tool call: what the host read of an OpenCode tool.
pub(crate) const TOOL_META: &str = "troupe/opencodeTool";
/// `_meta` key on a `session/new` request: what the host asks of the adapter.
pub(crate) const OPEN_META: &str = "troupe/opencodeOpen";
/// `_meta` key on a text block of a prompt: context Troupe added.
pub(crate) const CONTEXT_META: &str = "troupe/context";
/// The mode in which OpenCode asks before it acts.
pub(crate) const ASK_MODE: &str = "troupe-ask";

/// Whether `capabilities` are those of an agent behind this adapter.
pub(crate) fn adapted(capabilities: &agent_client_protocol::v1::schema::AgentCapabilities) -> bool {
    capabilities
        .meta
        .as_ref()
        .is_some_and(|meta| meta.contains_key(CAPABILITY))
}

/// Whether `config` launches OpenCode.
pub(crate) fn is_opencode(config: &AgentConfig) -> bool {
    if let Some(id) = config.config_id.as_deref() {
        if let Some(id) = id.strip_prefix("acp-registry:") {
            if crate::acp::agent_aliases::canonical_agent_id(id) == "opencode" {
                return true;
            }
        }
    }
    config.args.iter().any(|a| a == "acp")
        && (matches!(
            super::program_name(&config.command).as_str(),
            "opencode" | "opencode2"
        ) || config
            .args
            .iter()
            .any(|a| a == "@opencode/cli" || a.starts_with("@opencode/cli@")))
}

/// Who the process serves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Chat,
    /// A one-shot run nobody watches.
    Headless,
    /// A sub-agent the host started. Its run ends with its prompt turn.
    Orchestrated,
}

/// What the driver knows of one launch.
#[derive(Clone, Default)]
pub(crate) struct Launch {
    pub agent_id: String,
    pub role: Role,
    pub store: Option<Arc<SessionPersistence>>,
    pub namespace: Option<String>,
    /// The tools a headless run may use.
    pub allowlist: Option<crate::acp::session::ToolAllowlist>,
}

/// One open session.
#[derive(Default)]
struct Chat {
    cwd: PathBuf,
    /// The params that opened it, for a later `session/resume`.
    open: Value,
    /// A prompt of the host is open.
    turn: bool,
    replaying: bool,
    /// Slash commands the agent lists, without `compact`.
    commands: Vec<String>,
    /// Skills the agent lists.
    skills: Vec<String>,
    /// Children and background shells that still run.
    children: usize,
    shells: usize,
    /// The agent works outside a prompt turn.
    working: bool,
    /// The mode the session runs in.
    mode: String,
}

/// What every stage shares.
struct Ctx {
    launch: Launch,
    live: Arc<Live>,
    env: Env,
    args: Vec<String>,
    version: String,
    /// The agent's `initialize` result.
    init: Value,
    chats: HashMap<String, Chat>,
    /// Child session to its chat.
    roots: HashMap<String, String>,
    next: u64,
    now: Instant,
}

impl Ctx {
    fn chat(&mut self, session: &str) -> &mut Chat {
        self.chats.entry(session.to_string()).or_default()
    }

    fn root(&self, session: &str) -> String {
        self.roots
            .get(session)
            .cloned()
            .unwrap_or_else(|| session.to_string())
    }

    /// Note that `child` works for the chat of `parent`.
    fn adopt(&mut self, child: &str, parent: &str) {
        let root = self.root(parent);
        self.live.child(child, &root);
        self.roots.insert(child.to_string(), root);
    }

    /// A request of the adapter's own. Its reply reaches [`Stage::own_reply`].
    fn ask(&mut self, out: &mut Out, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = json!(format!("troupe-opencode-{}", self.next));
        out.agent.push(call(id.clone(), method, params));
        id
    }

    fn headless(&self) -> bool {
        self.launch.role == Role::Headless
    }
}

/// Tell the driver something (`manager::claude_signals`).
fn signal(out: &mut Out, session: &str, body: Value) {
    out.update(
        session,
        json!({ "sessionUpdate": "session_info_update", "_meta": { session_trace::SIGNAL: body } }),
    );
}

/// Tell one area of the driver (`manager::opencode`). `kind` starts with
/// `safety.`, `sessions.`, `prompt.`, `turns.`, `status.` or `errors.`.
fn tell(out: &mut Out, session: &str, kind: &str, mut body: Value) {
    if !body.is_object() {
        body = json!({});
    }
    body["kind"] = json!(kind);
    signal(out, session, json!({ "opencode": body }));
}

/// Leave a notice in the transcript.
fn notice(out: &mut Out, session: &str, kind: Kind, title: &str, detail: &str) {
    let id = session_trace::id(kind, &uuid::Uuid::new_v4().simple().to_string());
    let failed = kind == Kind::Error;
    signal(
        out,
        session,
        json!({ "trace": session_trace::carrier(&id, title, detail, failed, false) }),
    );
}

/// The request a reply answers.
#[derive(Clone)]
struct Asked {
    method: String,
    session: String,
    /// Kept for opens, `initialize`, mode and option changes.
    params: Value,
}

/// One concern. A hook that returns `None` took the frame. Frames a hook
/// pushes to `out` go on through the later stages, ahead of the frame it
/// keeps. A reply a stage holds back reaches the later stages when it is
/// released. A request a stage holds back and sends on later with the host's
/// id is answered through [`Stage::replied`] as usual.
trait Stage: Send {
    /// Adjust `initialize` params.
    fn initialize(&mut self, _ctx: &mut Ctx, _params: &mut Value) {}
    /// The `initialize` params as the agent gets them.
    fn sent_init(&mut self, _params: &Value) {}
    /// The agent answered `initialize`. `result` goes to the host.
    fn initialized(&mut self, _ctx: &mut Ctx, _result: &mut Value) {}
    fn host(&mut self, _ctx: &mut Ctx, _out: &mut Out, _method: &str, frame: Value) -> Option<Value> {
        Some(frame)
    }
    fn replied(&mut self, _ctx: &mut Ctx, _out: &mut Out, _asked: &Asked, frame: Value) -> Option<Value> {
        Some(frame)
    }
    /// `true` when the reply was this stage's.
    fn own_reply(&mut self, _ctx: &mut Ctx, _out: &mut Out, _frame: &Value) -> bool {
        false
    }
    fn update(&mut self, _ctx: &mut Ctx, _out: &mut Out, _session: &str, frame: Value) -> Option<Value> {
        Some(frame)
    }
    fn request(&mut self, _ctx: &mut Ctx, _out: &mut Out, _method: &str, frame: Value) -> Option<Value> {
        Some(frame)
    }
    fn notified(&mut self, _ctx: &mut Ctx, _out: &mut Out, _method: &str, frame: Value) -> Option<Value> {
        Some(frame)
    }
    /// The host's answer to a request of the agent or of a stage.
    fn answered(&mut self, _ctx: &mut Ctx, _out: &mut Out, frame: Value) -> Option<Value> {
        Some(frame)
    }
    fn deadline(&self) -> Option<Instant> {
        None
    }
    fn tick(&mut self, _ctx: &mut Ctx, _out: &mut Out) {}
}

pub(super) struct OpenCode {
    ctx: Ctx,
    on: bool,
    stages: Vec<Box<dyn Stage>>,
    /// Replies the adapter holds back, by id.
    held: HashMap<String, Asked>,
    pub(super) relink: Option<relink::Relink>,
}

/// Set `name` in the launch env, whatever it was.
fn force_env(stdio: &mut McpServerStdio, name: &str, value: &str) {
    stdio.env.retain(|var| var.name != name);
    stdio.env.push(EnvVariable::new(name, value));
}

impl OpenCode {
    pub(super) fn new(launch: Launch, stdio: Option<&mut McpServerStdio>) -> Self {
        let mut env = Env::default();
        let mut args = Vec::new();
        let mut prepared = launch::Prepared::default();
        if let Some(stdio) = stdio {
            let read = |stdio: &McpServerStdio| {
                Env(stdio
                    .env
                    .iter()
                    .map(|v| (v.name.clone(), v.value.clone()))
                    .collect())
            };
            prepared = launch::prepare(&launch, &read(stdio), stdio);
            env = read(stdio);
            args.clone_from(&stdio.args);
        }
        let live = live::register(&launch);
        let relink = relink::Relink::new(&launch, &live);
        Self {
            ctx: Ctx {
                launch,
                live,
                env,
                args,
                version: String::new(),
                init: Value::Null,
                chats: HashMap::new(),
                roots: HashMap::new(),
                next: 0,
                now: Instant::now(),
            },
            on: false,
            stages: vec![
                Box::new(launch::Gate::new(prepared)),
                Box::new(sessions::Sessions::default()),
                Box::new(mcp::Mcp::default()),
                Box::new(attach::Attach::default()),
                Box::new(prompt::Prompt::default()),
                Box::new(children::Children::default()),
                Box::new(turns::Turns::default()),
                Box::new(modes::Modes::default()),
                Box::new(status::Status::default()),
                Box::new(errors::Errors::default()),
                Box::new(tools::Tools::default()),
                Box::new(asks::Asks::default()),
            ],
            held: HashMap::new(),
            relink,
        }
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.stages.iter().filter_map(|s| s.deadline()).min()
    }

    pub(super) fn tick(&mut self, out: &mut Out, now: Instant) {
        self.ctx.now = now;
        for at in 0..self.stages.len() {
            if self.stages[at].deadline().is_some_and(|d| d <= now) {
                let mut made = Out::default();
                self.stages[at].tick(&mut self.ctx, &mut made);
                self.pass(at, made, out);
            }
        }
    }

    /// Hand on what stage `at` made.
    fn pass(&mut self, at: usize, made: Out, out: &mut Out) {
        if made.restart.is_some() {
            out.restart = made.restart;
        }
        for frame in made.agent {
            if turns::is_direct(&frame) {
                out.agent.push(frame);
                continue;
            }
            self.to_agent(at + 1, frame, out);
        }
        for frame in made.host {
            self.to_host(at + 1, frame, out);
        }
    }

    fn run(
        &mut self,
        at: usize,
        out: &mut Out,
        hook: impl FnOnce(&mut dyn Stage, &mut Ctx, &mut Out) -> Option<Value>,
    ) -> Option<Value> {
        let mut made = Out::default();
        let kept = hook(self.stages[at].as_mut(), &mut self.ctx, &mut made);
        self.pass(at, made, out);
        kept
    }

    fn to_agent(&mut self, from: usize, mut frame: Value, out: &mut Out) {
        let Some(method) = text(&frame, "method").map(str::to_string) else {
            for at in from..self.stages.len() {
                match self.run(at, out, |s, c, o| s.answered(c, o, frame)) {
                    Some(kept) => frame = kept,
                    None => return,
                }
            }
            out.agent.push(frame);
            return;
        };
        for at in from..self.stages.len() {
            match self.run(at, out, |s, c, o| s.host(c, o, &method, frame)) {
                Some(kept) => frame = kept,
                None => return,
            }
        }
        out.agent.push(frame);
    }

    fn to_host(&mut self, from: usize, mut frame: Value, out: &mut Out) {
        let method = text(&frame, "method").map(str::to_string);
        let id = frame.get("id").filter(|id| !id.is_null()).map(Value::to_string);
        match (method, id) {
            (Some(method), None) if method == "session/update" => {
                let session = text(&frame["params"], "sessionId")
                    .unwrap_or_default()
                    .to_string();
                for at in from..self.stages.len() {
                    match self.run(at, out, |s, c, o| s.update(c, o, &session, frame)) {
                        Some(kept) => frame = kept,
                        None => return,
                    }
                }
            }
            (Some(method), Some(_)) => {
                for at in from..self.stages.len() {
                    match self.run(at, out, |s, c, o| s.request(c, o, &method, frame)) {
                        Some(kept) => frame = kept,
                        None => return,
                    }
                }
            }
            (Some(method), None) => {
                for at in from..self.stages.len() {
                    match self.run(at, out, |s, c, o| s.notified(c, o, &method, frame)) {
                        Some(kept) => frame = kept,
                        None => return,
                    }
                }
            }
            (None, Some(id)) => {
                if let Some(asked) = self.held.remove(&id) {
                    return self.answer(from, asked, frame, out);
                }
            }
            (None, None) => {}
        }
        out.host.push(frame);
    }

    fn answer(&mut self, from: usize, asked: Asked, mut frame: Value, out: &mut Out) {
        for at in from..self.stages.len() {
            let id = frame["id"].to_string();
            let mut made = Out::default();
            match self.stages[at].replied(&mut self.ctx, &mut made, &asked, frame) {
                Some(kept) => {
                    self.pass(at, made, out);
                    frame = kept;
                }
                None => {
                    self.held.insert(id, asked);
                    self.pass(at, made, out);
                    return;
                }
            }
        }
        if asked.method == "session/prompt" {
            if let Some(chat) = self.ctx.chats.get_mut(&asked.session) {
                chat.turn = false;
            }
        }
        out.host.push(frame);
    }

    pub(super) fn host_sent(&mut self, _core: &mut Core, out: &mut Out, method: &str, mut frame: Value) {
        self.ctx.now = Instant::now();
        if method == "initialize" {
            for stage in &mut self.stages {
                stage.initialize(&mut self.ctx, &mut frame["params"]);
            }
            self.stages[0].sent_init(&frame["params"]);
            out.agent.push(frame);
            return;
        }
        if !self.on {
            if let Some(meta) = frame
                .pointer_mut("/params/_meta")
                .and_then(Value::as_object_mut)
            {
                meta.remove(OPEN_META);
            }
            out.agent.push(frame);
            return;
        }
        let session = text(&frame["params"], "sessionId").unwrap_or_default().to_string();
        match method {
            m if is_open(m) && !session.is_empty() => {
                let params = frame["params"].clone();
                let chat = self.ctx.chat(&session);
                chat.cwd = PathBuf::from(text(&params, "cwd").unwrap_or_default());
                chat.open = params;
                chat.replaying = m == "session/load";
            }
            "session/prompt" => self.ctx.chat(&session).turn = true,
            _ => {}
        }
        let id = frame.get("id").map(Value::to_string);
        let mut made = Out::default();
        if let Some(id) = &id {
            let keep = is_open(method)
                || matches!(method, "session/set_mode" | "session/set_config_option");
            let params = if keep { frame["params"].clone() } else { Value::Null };
            let asked = Asked { method: method.to_string(), session: session.clone(), params };
            self.held.insert(id.clone(), asked);
        }
        self.to_agent(0, frame, &mut made);
        if let Some(id) = id {
            if made.agent.iter().any(|f| f.get("id").is_some_and(|i| i.to_string() == id)) {
                self.held.remove(&id);
            }
        }
        out.host.append(&mut made.host);
        out.agent.append(&mut made.agent);
        if made.restart.is_some() {
            out.restart = made.restart;
        }
        if method == "session/close" {
            self.ctx.live.closed(&session);
            self.ctx.chats.remove(&session);
            self.ctx.roots.retain(|_, root| *root != session);
        }
    }

    pub(super) fn replied(&mut self, _core: &mut Core, out: &mut Out, sent: Sent, mut frame: Value) {
        self.ctx.now = Instant::now();
        if sent.method == "initialize" {
            if let Some(result) = frame.get_mut("result") {
                let version = text(&result["agentInfo"], "version").unwrap_or_default().to_string();
                let named = text(&result["agentInfo"], "name")
                    .is_some_and(|n| n.eq_ignore_ascii_case("opencode"));
                let major = crate::acp::opencode_version::parse_opencode_major(&version);
                self.on = named && major.is_some_and(|m| m >= 2);
                if self.on {
                    log::info!("[acp-opencode] adapter on for OpenCode {version}");
                    self.ctx.version.clone_from(&version);
                    self.ctx.live.set_version(&version);
                    self.ctx.init = result.clone();
                    let caps = object(result, "agentCapabilities");
                    let meta = caps.entry("_meta").or_insert_with(|| json!({}));
                    if !meta.is_object() {
                        *meta = json!({});
                    }
                    meta[CAPABILITY] = json!({ "version": version });
                    for stage in &mut self.stages {
                        stage.initialized(&mut self.ctx, result);
                    }
                } else {
                    log::info!("[acp-opencode] adapter off: not OpenCode 2");
                }
            }
            out.host.push(frame);
            return;
        }
        if !self.on {
            out.host.push(frame);
            return;
        }
        let asked = Asked {
            method: sent.method,
            session: sent.session,
            params: sent.params,
        };
        self.settle(&asked, &frame);
        self.answer(0, asked, frame, out);
    }

    /// Note what the agent's reply to `asked` says of its session.
    fn settle(&mut self, asked: &Asked, frame: &Value) {
        if is_open(&asked.method) {
            let session = text(&frame["result"], "sessionId")
                .map_or_else(|| asked.session.clone(), str::to_string);
            if frame.get("error").is_none() {
                self.ctx.live.opened(&session);
                let chat = self.ctx.chat(&session);
                chat.cwd = PathBuf::from(text(&asked.params, "cwd").unwrap_or_default());
                chat.open = asked.params.clone();
                chat.replaying = false;
                if let Some(mode) = mode_in(&frame["result"]) {
                    chat.mode = mode;
                }
            } else {
                self.ctx.chats.remove(&session);
            }
        } else if frame.get("error").is_none() {
            let mode = match asked.method.as_str() {
                "session/set_mode" => text(&asked.params, "modeId").map(str::to_string),
                "session/set_config_option" => mode_in(&frame["result"]),
                _ => None,
            };
            if let (Some(mode), Some(chat)) = (mode, self.ctx.chats.get_mut(&asked.session)) {
                chat.mode = mode;
            }
        }
    }

    pub(super) fn answered(&mut self, out: &mut Out, frame: Value) {
        self.ctx.now = Instant::now();
        if self.on {
            self.to_agent(0, frame, out);
        } else {
            out.agent.push(frame);
        }
    }

    pub(super) fn own_reply(&mut self, _core: &mut Core, out: &mut Out, frame: Value) {
        self.ctx.now = Instant::now();
        let held = frame.get("id").and_then(|id| self.held.remove(&id.to_string()));
        if let Some(asked) = held {
            self.settle(&asked, &frame);
            return self.answer(0, asked, frame, out);
        }
        for at in 0..self.stages.len() {
            let mut made = Out::default();
            if self.stages[at].own_reply(&mut self.ctx, &mut made, &frame) {
                self.pass(at, made, out);
                return;
            }
        }
    }

    pub(super) fn update(&mut self, _core: &mut Core, out: &mut Out, session: &str, frame: Value) {
        self.ctx.now = Instant::now();
        if !self.on {
            out.host.push(frame);
            return;
        }
        let update = &frame["params"]["update"];
        if text(update, "sessionUpdate") == Some("available_commands_update") {
            let commands = list(update, "availableCommands")
                .iter()
                .filter_map(|c| text(c, "name").map(str::to_string))
                .collect();
            self.ctx.chat(session).learn(commands);
        }
        if let (Some(mode), Some(chat)) = (mode_in(update), self.ctx.chats.get_mut(session)) {
            chat.mode = mode;
        }
        self.to_host(0, frame, out);
    }

    pub(super) fn request(&mut self, _core: &mut Core, out: &mut Out, _method: &str, _id: Value, frame: Value) {
        self.ctx.now = Instant::now();
        if self.on {
            self.to_host(0, frame, out);
        } else {
            out.host.push(frame);
        }
    }

    pub(super) fn notified(&mut self, _core: &mut Core, out: &mut Out, _method: &str, frame: Value) {
        self.ctx.now = Instant::now();
        if self.on {
            self.to_host(0, frame, out);
        } else {
            out.host.push(frame);
        }
    }
}

impl Drop for OpenCode {
    fn drop(&mut self) {
        live::forget(&self.ctx.launch.agent_id);
    }
}

/// The mode a reply or an update names.
fn mode_in(value: &Value) -> Option<String> {
    text(value, "currentModeId")
        .or_else(|| text(&value["modes"], "currentModeId"))
        .or_else(|| {
            list(value, "configOptions")
                .iter()
                .find(|o| text(o, "id") == Some("mode"))
                .and_then(|o| text(o, "currentValue"))
        })
        .map(str::to_string)
}

pub(crate) use sessions::{is_gone_choice, is_missing, relink, CHILD_META, NOT_FOUND};

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use live::live_for_test;
