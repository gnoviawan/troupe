//! pi-acp, the adapter between ACP and the Pi coding agent.
//!
//! pi-acp drops MCP servers, sends thinking levels as modes and writes status
//! as reply text. This adapter rewrites those frames. Through a launcher of
//! its own (`pi_bridge`) it also gives each Pi session Troupe's MCP servers,
//! approval modes, folder trust and forks. Without the launcher the session
//! runs as plain Pi: no MCP servers, no instructions about them, and one mode
//! that never asks.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema::{EnvVariable, McpServer};
use serde_json::{json, Value};

use super::ask::{self, Action, Answered};
use super::pi_ask::{self, Read};
use super::pi_bridge::{Bridge, Heard, Inbox};
use super::pi_setup::{self, Found, Trust};
use super::pi_wire::{self as wire, Calls, Notices};
use super::*;

pub(crate) const ID: &str = "pi-acp";
/// On the `initialize` result: this adapter stands in front of pi-acp.
pub(crate) const MARK: &str = "troupe/pi";
/// On the capabilities: the agent takes no MCP servers.
pub(crate) const NO_MCP_KEY: &str = "troupe/noMcp";

const ASK: &str = "default";
const EDITS: &str = "acceptEdits";
const FULL: &str = "fullAccess";
const MODES: [(&str, &str, &str); 3] = [
    (
        ASK,
        "Ask first",
        "Ask before edits, commands and other tools",
    ),
    (
        EDITS,
        "Accept edits",
        "Edit project files without asking; ask before commands",
    ),
    (
        FULL,
        "Full access",
        "Run every tool without asking, as Pi does by itself",
    ),
];

pub(crate) fn launches(config: &AgentConfig) -> bool {
    if config.config_id.as_deref() == Some("acp-registry:pi-acp") {
        return true;
    }
    let named = |part: &str| {
        let part = part.replace('\\', "/");
        let name = program_name(&part);
        name == ID || name.starts_with("pi-acp@") || part.contains("/pi-acp/dist/")
    };
    named(&config.command) || config.args.iter().any(|a| named(a))
}

/// Who watches the sessions of this process.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Chat,
    /// A sub-agent: its approvals reach the parent chat.
    Child,
    /// Nobody watches.
    Headless,
}

#[derive(Clone, Default)]
struct Given {
    cwd: PathBuf,
    servers: Vec<Value>,
    prompt: Option<String>,
    strict: bool,
    /// The Pi tools a strict session may offer.
    tools: Vec<&'static str>,
    throwaway: bool,
    mode: &'static str,
    /// Opened only to read or fork.
    side: bool,
}

struct Opening {
    id: String,
    session: Option<String>,
    given: Given,
    /// The launcher that started for it.
    claimed: Option<u64>,
    /// Held back until an earlier new session in this folder has its process.
    queued: Option<Value>,
}

struct Link {
    given: Given,
    session: Option<String>,
    trust_open: bool,
}

#[derive(Default)]
struct Chat {
    given: Given,
    conn: Option<u64>,
    commands: HashSet<String>,
    listed: Vec<Value>,
    calls: Calls,
    notices: Notices,
    banner: Option<String>,
    /// The title pi-acp will make, and the one to show.
    title: Option<(String, Option<String>)>,
    untitled: bool,
    held: Vec<Value>,
    turn: bool,
    replaying: bool,
    trust_open: bool,
    waiting: Option<Value>,
}

enum Wait {
    Init,
    Open,
    Prompt(String),
    Steer,
    Options,
    Level(String),
    List,
    Other,
    /// A load the adapter made for a read or fork.
    SideLoad(String),
    Ignore,
}

enum Asked {
    Gate(u64, Value),
    Form(u64, Value, Value, Read),
    Fallback(u64, Value, Value),
    Trust(String),
}

enum Job {
    Read(Value, String),
    Fork(Value, String),
    Trust(String),
}

pub(super) struct Pi {
    env: Env,
    role: Role,
    bridge: Option<Bridge>,
    /// The `pi` found, for the sign-in terminal.
    program: Option<String>,
    next: u64,
    waits: HashMap<String, Wait>,
    openings: VecDeque<Opening>,
    links: HashMap<u64, Link>,
    chats: HashMap<String, Chat>,
    asked: HashMap<String, (String, Asked)>,
    jobs: HashMap<u64, (u64, Job)>,
    sides: HashMap<String, (Value, Value)>,
    /// Forks that were closed as soon as they were made.
    released: HashSet<String>,
}

fn set_env(env: &mut Vec<EnvVariable>, name: &str, value: &str) {
    env.retain(|v| v.name != name);
    env.push(EnvVariable::new(name, value));
}

fn mode_of(id: &str) -> Option<&'static str> {
    MODES.iter().map(|m| m.0).find(|m| *m == id)
}

fn same_dir(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

impl Pi {
    pub(super) fn start(server: &mut McpServer, role: Role) -> Self {
        let mut env = Env::default();
        let mut bridge = None;
        let mut program = None;
        if let McpServer::Stdio(stdio) = server {
            env = Env(stdio
                .env
                .iter()
                .map(|v| (v.name.clone(), v.value.clone()))
                .collect());
            for (name, value) in [
                ("PI_ACP_ENABLE_EMBEDDED_CONTEXT", "true"),
                ("PI_SKIP_VERSION_CHECK", "1"),
            ] {
                if env.get(name).is_none() {
                    set_env(&mut stdio.env, name, value);
                }
            }
            let key = stdio
                .env
                .iter()
                .map(|v| v.name.clone())
                .find(|n| n.eq_ignore_ascii_case("path"))
                .unwrap_or_else(|| "PATH".into());
            let given = env.get(&key).unwrap_or_default();
            let path = pi_setup::search_path(&env, &given);
            if path != given {
                set_env(&mut stdio.env, &key, &path);
            }
            match pi_setup::find(&env, &path, false) {
                Found::Usable(pi) => {
                    program = Some(pi.to_string_lossy().into_owned());
                    let node = crate::acp::config::resolve_runtime_executable("node", &path);
                    match node.map(|node| Bridge::start(&node, &pi)) {
                        Some(Ok(started)) => {
                            set_env(
                                &mut stdio.env,
                                "PI_ACP_PI_COMMAND",
                                &started.command.to_string_lossy(),
                            );
                            bridge = Some(started);
                        }
                        Some(Err(error)) => log::warn!("[acp-pi] no bridge: {error}"),
                        None => log::warn!("[acp-pi] no bridge: node is not on PATH"),
                    }
                    if bridge.is_none() && env.get("PI_ACP_PI_COMMAND").is_none() {
                        set_env(&mut stdio.env, "PI_ACP_PI_COMMAND", &pi.to_string_lossy());
                    }
                }
                Found::Old(pi) => {
                    log::warn!("[acp-pi] the installed pi is older than 0.99");
                    let pi = pi.to_string_lossy().into_owned();
                    set_env(&mut stdio.env, "PI_ACP_PI_COMMAND", &pi);
                    program = Some(pi);
                }
                Found::Missing => log::warn!("[acp-pi] pi is not installed"),
            }
        }
        let mut adapter = Self::new(env, role, bridge);
        adapter.program = program;
        adapter
    }

    pub(super) fn new(env: Env, role: Role, bridge: Option<Bridge>) -> Self {
        Self {
            env,
            role,
            bridge,
            program: None,
            next: 0,
            waits: HashMap::new(),
            openings: VecDeque::new(),
            links: HashMap::new(),
            chats: HashMap::new(),
            asked: HashMap::new(),
            jobs: HashMap::new(),
            sides: HashMap::new(),
            released: HashSet::new(),
        }
    }

    pub(super) fn inbox(&mut self) -> Option<Inbox> {
        self.bridge.as_mut()?.inbox()
    }

    fn id(&mut self) -> Value {
        self.next += 1;
        json!(format!("troupe-pi-{}", self.next))
    }

    fn send(&self, conn: u64, body: Value) {
        if let Some(bridge) = &self.bridge {
            bridge.send(conn, body);
        }
    }

    fn start_mode(&self) -> &'static str {
        match (self.bridge.is_some(), self.role) {
            (false, _) | (true, Role::Chat) => FULL,
            (true, _) => ASK,
        }
    }

    fn given(&self, params: &mut Value) -> Given {
        let prompt: Vec<&str> = list(&params["systemPrompt"], "content")
            .iter()
            .filter_map(|b| text(b, "text"))
            .collect();
        let allowed = params.pointer("/_meta/claudeCode/options/tools");
        let strict = allowed.is_some();
        let tools = pi_setup::strict_tools(allowed.unwrap_or(&Value::Null));
        let given = Given {
            cwd: PathBuf::from(text(params, "cwd").unwrap_or_default()),
            servers: list(params, "mcpServers").to_vec(),
            prompt: (!prompt.is_empty()).then(|| prompt.join("\n\n")),
            strict,
            tools,
            throwaway: params.pointer("/_meta/codex/ephemeral") == Some(&json!(true)),
            mode: self.start_mode(),
            side: false,
        };
        if let Some(map) = params.as_object_mut() {
            map.remove("systemPrompt");
            map.remove("_meta");
            map.insert("mcpServers".into(), json!([]));
        }
        given
    }

    pub(super) fn host_sent(&mut self, mut frame: Value) -> Out {
        let mut out = Out::default();
        let id = frame.get("id").cloned().unwrap_or(Value::Null);
        let Some(method) = text(&frame, "method").map(str::to_string) else {
            match self.asked.remove(&id.to_string()) {
                Some((_, asked)) => self.answered(&mut out, asked, &frame),
                None => out.agent.push(frame),
            }
            return out;
        };
        let session = text(&frame["params"], "sessionId")
            .unwrap_or_default()
            .to_string();
        let key = id.to_string();
        let wait = match method.as_str() {
            "initialize" => {
                // Dialogs come through the bridge, or as permission requests.
                if let Some(caps) = frame["params"]["clientCapabilities"].as_object_mut() {
                    caps.remove("elicitation");
                }
                Wait::Init
            }
            m if is_open(m) => {
                let mut given = self.given(&mut frame["params"]);
                if let Some(chat) = self.chats.get(&session) {
                    given.mode = chat.given.mode;
                }
                if !session.is_empty() {
                    let chat = self.chats.entry(session.clone()).or_default();
                    chat.replaying = m == "session/load";
                    chat.given = given.clone();
                }
                let waits = self.bridge.is_some() && session.is_empty() && self.busy(&given.cwd);
                self.openings.push_back(Opening {
                    id: key.clone(),
                    session: (!session.is_empty()).then(|| session.clone()),
                    given,
                    claimed: None,
                    queued: waits.then(|| frame.clone()),
                });
                if waits {
                    self.waits.insert(key, Wait::Open);
                    return out;
                }
                Wait::Open
            }
            "session/prompt" => {
                self.waits.insert(key, Wait::Prompt(session.clone()));
                let chat = self.chats.entry(session.clone()).or_default();
                chat.turn = true;
                if chat.trust_open && chat.conn.is_some() {
                    chat.waiting = Some(frame);
                    self.ask_trust(&mut out, &session);
                } else {
                    self.prompt(&mut out, &session, frame);
                }
                return out;
            }
            "_session/steering" => {
                let params = &mut frame["params"];
                let mut blocks = list(params, "prompt").to_vec();
                let chat = self.chats.get(&session);
                let command = blocks
                    .iter()
                    .find_map(|b| text(b, "text"))
                    .and_then(wire::command_of)
                    .is_some_and(|name| {
                        wire::BUILTIN.contains(&name)
                            || chat.is_some_and(|c| c.commands.contains(name))
                    });
                if command || !chat.is_some_and(|c| c.turn && c.waiting.is_none()) {
                    let reason = if command {
                        "commandNeedsTurn"
                    } else {
                        "noRunningTurn"
                    };
                    out.host.push(reply(
                        id,
                        json!({ "outcome": "promptRequired", "reason": reason }),
                    ));
                    return out;
                }
                wire::arrange(&mut blocks, &HashSet::new(), &mut Vec::new());
                params["prompt"] = json!(blocks);
                params["_meta"] = json!({ "steering": { "idleBehavior": "promptRequired" } });
                Wait::Steer
            }
            "session/set_mode" => {
                let wanted = text(&frame["params"], "modeId")
                    .unwrap_or_default()
                    .to_string();
                let bridged = self.bridge.is_some();
                match (mode_of(&wanted), self.chats.get_mut(&session)) {
                    (Some(mode), Some(chat)) if bridged || mode == FULL => {
                        if chat.given.strict && mode != ASK {
                            out.host.push(fail(
                                id,
                                -32602,
                                "This session has to ask before every tool.",
                            ));
                            return out;
                        }
                        chat.given.mode = mode;
                        let conn = chat.conn;
                        log::info!("[acp-pi] mode set to {mode}");
                        if let Some(conn) = conn {
                            if let Some(link) = self.links.get_mut(&conn) {
                                link.given.mode = mode;
                            }
                            self.send(conn, json!({ "t": "mode", "mode": mode }));
                        }
                        out.host.push(reply(id, json!({})));
                        return out;
                    }
                    // A thinking level saved while those were the modes.
                    (None, Some(chat)) if is_level(&wanted) => {
                        // The host records the mode it asked for unless told.
                        out.update(&session, json!({ "sessionUpdate": "current_mode_update", "currentModeId": chat.given.mode }));
                        frame = call(
                            id.clone(),
                            "session/set_config_option",
                            json!({ "sessionId": session, "configId": "thought_level", "value": wanted }),
                        );
                        Wait::Level(session.clone())
                    }
                    _ => {
                        out.host.push(fail(id, -32602, "Pi has no such mode."));
                        return out;
                    }
                }
            }
            "session/set_config_option" => Wait::Options,
            "session/list" => Wait::List,
            "_session/read" | "session/fork" if self.bridge.is_some() => {
                let cwd = text(&frame["params"], "cwd")
                    .unwrap_or_default()
                    .to_string();
                let own = self.id();
                let given = Given {
                    cwd: cwd.clone().into(),
                    mode: ASK,
                    side: true,
                    ..Given::default()
                };
                self.openings.push_back(Opening {
                    id: own.to_string(),
                    session: Some(session.clone()),
                    given,
                    claimed: None,
                    queued: None,
                });
                self.waits
                    .insert(own.to_string(), Wait::SideLoad(session.clone()));
                let mut params = frame["params"].take();
                params["method"] = json!(method);
                self.sides.insert(own.to_string(), (id, params));
                out.agent.push(call(
                    own,
                    "session/load",
                    json!({ "sessionId": session, "cwd": cwd, "mcpServers": [] }),
                ));
                return out;
            }
            "session/close" | "session/delete" => {
                if method == "session/close" && self.released.remove(&session) {
                    out.host.push(reply(id, json!({})));
                    return out;
                }
                self.forget(&session);
                Wait::Other
            }
            "session/cancel" => {
                self.drop_asked(&session);
                if let Some(held) = self.chats.get_mut(&session).and_then(|c| c.waiting.take()) {
                    self.waits.remove(&held["id"].to_string());
                    if let Some(chat) = self.chats.get_mut(&session) {
                        chat.turn = false;
                    }
                    out.host.push(reply(
                        held["id"].clone(),
                        json!({ "stopReason": "cancelled" }),
                    ));
                    return out;
                }
                out.agent.push(frame);
                return out;
            }
            _ if id.is_null() => {
                out.agent.push(frame);
                return out;
            }
            _ => Wait::Other,
        };
        self.waits.insert(key, wait);
        out.agent.push(frame);
        out
    }

    fn prompt(&mut self, out: &mut Out, session: &str, mut frame: Value) {
        let chat = self.chats.entry(session.to_string()).or_default();
        let mut blocks = list(&frame["params"], "prompt").to_vec();
        let shown = wire::title(&blocks);
        wire::native_skill(&chat.commands, &mut blocks);
        let arranged = wire::arrange(&mut blocks, &chat.commands, &mut chat.held);
        chat.held.extend(arranged.later);
        if chat.untitled && arranged.builtin.is_none() {
            if let Some(made) = wire::pi_title(&blocks) {
                chat.title = Some((made, shown));
                chat.untitled = false;
            }
        }
        let mut updates = Vec::new();
        chat.notices.begin(arranged.builtin, &mut updates);
        updates.into_iter().for_each(|u| out.update(session, u));
        frame["params"]["prompt"] = json!(blocks);
        out.agent.push(frame);
    }

    fn modes(&self, current: &str) -> Value {
        let bridged = self.bridge.is_some();
        let modes: Vec<Value> = MODES
            .iter()
            .filter(|m| bridged || m.0 == FULL)
            .map(|(id, name, about)| json!({ "id": id, "name": name, "description": about }))
            .collect();
        json!({ "currentModeId": current, "availableModes": modes })
    }

    pub(super) fn agent_sent(&mut self, mut frame: Value) -> Out {
        let mut out = Out::default();
        let method = text(&frame, "method").map(str::to_string);
        let id = frame.get("id").cloned().filter(|id| !id.is_null());
        match (method.as_deref(), id) {
            (None, Some(id)) => self.replied(&mut out, id, frame),
            (Some("session/update"), None) => self.update(&mut out, frame),
            (Some("session/request_permission"), Some(_)) => {
                // Only without the bridge. Its choices are questions.
                let call = &mut frame["params"]["toolCall"];
                if let Some(message) = text(&call["rawInput"], "message").map(str::to_string) {
                    call["content"] = json!([text_content(&message)]);
                }
                if let Some(map) = call.as_object_mut() {
                    map.remove("rawInput");
                }
                if let Some(options) = frame["params"]["options"].as_array_mut() {
                    options.push(json!({ "optionId": pi_ask::QUESTION, "name": "Skip", "kind": "reject_once" }));
                }
                out.host.push(frame);
            }
            _ => out.host.push(frame),
        }
        out
    }

    fn replied(&mut self, out: &mut Out, id: Value, mut frame: Value) {
        let key = id.to_string();
        let Some(wait) = self.waits.remove(&key) else {
            out.host.push(frame);
            return;
        };
        let opening = self
            .openings
            .iter()
            .position(|o| o.id == key)
            .and_then(|at| self.openings.remove(at));
        if opening.is_some() {
            self.next_opening(out);
        }
        let failed = frame.get("error").is_some();
        if failed && !matches!(wait, Wait::Prompt(_)) {
            wire::tidy_error(&mut frame["error"]);
        }
        match wait {
            Wait::Ignore => return,
            Wait::SideLoad(session) => {
                let Some((asked, params)) = self.sides.remove(&key) else {
                    return;
                };
                let conn = self
                    .links
                    .iter()
                    .find(|(_, l)| l.given.side && l.session.as_deref() == Some(&session))
                    .map(|(c, _)| *c);
                match conn.filter(|_| !failed) {
                    Some(conn) if params["method"] == "session/fork" => {
                        self.job(
                            conn,
                            json!({ "t": "fork", "before": params["cursorId"] }),
                            Job::Fork(asked, session),
                        );
                    }
                    Some(conn) => {
                        self.job(conn, json!({ "t": "entries" }), Job::Read(asked, session))
                    }
                    None => {
                        if !failed {
                            self.close_side(out, &session);
                        }
                        let why = text(&frame["error"], "message")
                            .unwrap_or("Pi did not open this chat.");
                        out.host.push(fail(asked, INTERNAL, why));
                    }
                }
                return;
            }
            Wait::Init if !failed => {
                let bridged = self.bridge.is_some();
                let result = &mut frame["result"];
                object(result, "_meta").insert(MARK.into(), json!({ "bridged": bridged }));
                // The sign-in terminal starts pi-acp without this adapter.
                if let Some(program) = &self.program {
                    let methods = result.get_mut("authMethods").and_then(Value::as_array_mut);
                    for method in methods.into_iter().flatten() {
                        if method["type"] == "terminal" {
                            object(method, "env")
                                .insert("PI_ACP_PI_COMMAND".into(), json!(program));
                        }
                    }
                }
                let caps = &mut result["agentCapabilities"];
                caps["mcpCapabilities"] = json!({ "http": bridged, "sse": false });
                if bridged {
                    let sessions = object(caps, "sessionCapabilities");
                    sessions.insert("systemPrompt".into(), json!({}));
                    sessions.insert("fork".into(), json!({}));
                } else {
                    object(caps, "_meta").insert(NO_MCP_KEY.into(), json!(true));
                }
            }
            Wait::Open => {
                let Some(open) = opening else { return };
                let session = text(&frame["result"], "sessionId")
                    .map(str::to_string)
                    .or(open.session.clone());
                let session = session.unwrap_or_default();
                if failed {
                    self.forget(&session);
                } else {
                    let link = self.link_of(open.claimed, &session);
                    let modes = self.modes(open.given.mode);
                    let chat = self.chats.entry(session).or_default();
                    chat.given = open.given;
                    chat.replaying = false;
                    chat.untitled = open.session.is_none();
                    if let Some((conn, trust_open)) = link {
                        chat.conn = Some(conn);
                        chat.trust_open = trust_open;
                    }
                    let result = &mut frame["result"];
                    chat.banner = result
                        .pointer("/_meta/piAcp/startupInfo")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    result["modes"] = modes;
                    if let Some(options) = result.get_mut("configOptions") {
                        wire::tidy_options(options);
                    }
                }
            }
            Wait::Prompt(session) => {
                self.drop_asked(&session);
                if let Some(chat) = self.chats.get_mut(&session) {
                    chat.turn = false;
                    let mut updates = Vec::new();
                    if failed {
                        let idle = (chat.notices.builtin.as_deref() == Some("compact"))
                            .then(|| wire::idle_compaction(&frame["error"]))
                            .flatten();
                        if let Some(why) = idle {
                            chat.notices.nothing_to_compact(why, &mut updates);
                            frame = reply(id, json!({ "stopReason": "end_turn" }));
                        } else {
                            wire::tidy_error(&mut frame["error"]);
                        }
                    }
                    chat.notices
                        .end(text(&frame["error"], "message"), &mut updates);
                    updates.into_iter().for_each(|u| out.update(&session, u));
                }
            }
            Wait::Steer => {
                let outcome = text(&frame["result"], "outcome").unwrap_or_default();
                if !matches!(outcome, "injected" | "promptRequired") {
                    log::info!("[acp-pi] a steer was not taken; it goes as a prompt");
                    frame = reply(
                        id,
                        json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }),
                    );
                }
            }
            Wait::Options if !failed => {
                if let Some(options) = frame["result"].get_mut("configOptions") {
                    wire::tidy_options(options);
                }
            }
            Wait::Level(session) if !failed => {
                if let Some(options) = frame["result"].get_mut("configOptions") {
                    wire::tidy_options(options);
                    out.update(&session, json!({ "sessionUpdate": "config_option_update", "configOptions": options }));
                }
                frame = reply(id, json!({}));
            }
            Wait::List if !failed => {
                for entry in frame["result"]["sessions"]
                    .as_array_mut()
                    .into_iter()
                    .flatten()
                {
                    if let Some(title) = text(entry, "title") {
                        entry["title"] = json!(wire::clean_title(title));
                    }
                }
            }
            _ => {}
        }
        out.host.push(frame);
    }
}

impl Chat {
    fn learn(&mut self, listed: &[Value]) {
        self.commands = listed
            .iter()
            .filter_map(|c| Some(text(c, "name")?.to_string()))
            .collect();
        self.listed = listed.to_vec();
    }
}

fn is_level(id: &str) -> bool {
    matches!(
        id,
        "off" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"
    )
}

#[path = "pi_link.rs"]
mod link;

#[cfg(test)]
#[path = "pi_tests.rs"]
mod tests;
