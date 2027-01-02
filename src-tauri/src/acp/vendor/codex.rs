//! Codex's ACP adapter (`@agentclientprotocol/codex-acp`). It speaks standard
//! ACP, so every frame passes as it is, in order, except for the few fields
//! rewritten here: MCP tool calls, permission requests, questions, steering,
//! skills and the name of the host's MCP server.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema::McpServer;
use serde_json::{json, Value};

use super::{fail, object, text, Out, INTERNAL};
use crate::acp::codex_agent::{CODEX_ACP_CONFIG_ID, CODEX_HOME_ENV};
use crate::acp::config::AgentConfig;

#[path = "codex_alias.rs"]
mod alias;
#[path = "codex_ask.rs"]
mod ask;
#[path = "codex_env.rs"]
mod env;
#[path = "codex_skills.rs"]
mod skills;
#[path = "codex_toml.rs"]
mod toml;
#[path = "codex_tools.rs"]
mod tools;

const PACKAGE: &str = "@agentclientprotocol/codex-acp";
const STEERING: &str = "_session/steering";
const STEER_FAILED: &str =
    "Codex could not add this message to the running turn. Send it again when the turn ends.";
/// Questions that wait for an answer. Codex may drop one without a word.
const MAX_ASKED: usize = 256;

/// Whether `config` launches Codex's adapter.
pub(super) fn launches(config: &AgentConfig) -> bool {
    config.config_id.as_deref() == Some(CODEX_ACP_CONFIG_ID)
        || std::iter::once(&config.command)
            .chain(&config.args)
            .any(|arg| names_package(arg))
}

fn names_package(arg: &str) -> bool {
    let arg = arg.strip_prefix("--package=").unwrap_or(arg);
    if let Some(rest) = arg.strip_prefix(PACKAGE) {
        return rest.is_empty() || rest.starts_with('@');
    }
    // An entry point inside an install of the package.
    let path = arg.replace('\\', "/");
    path.contains(&format!("/{PACKAGE}/")) || path.starts_with(&format!("{PACKAGE}/"))
}

enum Sent {
    Open {
        session: String,
        names: alias::Names,
    },
    Steer,
}

#[derive(Default)]
struct Session {
    names: alias::Names,
    skills: skills::Skills,
}

#[derive(Default)]
pub(super) struct Codex {
    configs: alias::Configs,
    sent: HashMap<String, Sent>,
    sessions: HashMap<String, Session>,
    /// Child session to the chat session it works for.
    children: HashMap<String, String>,
    calls: tools::Calls,
    asked: Vec<(Value, ask::Asked)>,
}

fn method_of(frame: &Value) -> Option<String> {
    frame.get("method")?.as_str().map(str::to_string)
}

fn session_of(frame: &Value) -> String {
    text(&frame["params"], "sessionId")
        .unwrap_or_default()
        .to_string()
}

impl Codex {
    pub(super) fn start(server: &mut McpServer) -> Self {
        let env = match server {
            McpServer::Stdio(stdio) => env::prepare(&mut stdio.env),
            _ => super::Env::default(),
        };
        Self::new(&env)
    }

    fn new(env: &super::Env) -> Self {
        let home = env
            .get(CODEX_HOME_ENV)
            .map(PathBuf::from)
            // Tests must not depend on the config of this machine.
            .or_else(|| {
                env.home()
                    .filter(|_| !cfg!(test))
                    .map(|home| home.join(".codex"))
            });
        Self {
            configs: alias::Configs {
                home,
                defined: env::defined_servers(env),
                unfiltered: env.get("DISABLE_MCP_CONFIG_FILTERING").as_deref() == Some("true"),
            },
            ..Self::default()
        }
    }

    fn root(&self, session: &str) -> String {
        self.children
            .get(session)
            .map_or(session, String::as_str)
            .to_string()
    }

    pub(super) fn host_sent(&mut self, mut frame: Value) -> Out {
        let id = frame.get("id").filter(|id| !id.is_null()).cloned();
        match (method_of(&frame), id) {
            (None, Some(id)) => {
                if let Some(at) = self.asked.iter().position(|(asked, _)| *asked == id) {
                    self.asked.remove(at).1.answer(&mut frame);
                }
            }
            (Some(method), Some(id)) if frame["params"].is_object() => {
                self.request(&method, id.to_string(), &mut frame["params"]);
            }
            _ => {}
        }
        Out {
            agent: vec![frame],
            ..Out::default()
        }
    }

    fn request(&mut self, method: &str, id: String, params: &mut Value) {
        let session = text(params, "sessionId").unwrap_or_default().to_string();
        match method {
            "session/new" | "session/load" | "session/resume" | "session/fork" => {
                let names = self.configs.open(params);
                let mut session = session;
                if method == "session/fork" {
                    session.clear();
                } else if !session.is_empty() {
                    // `session/load` replays before it answers.
                    self.sessions.entry(session.clone()).or_default().names = names.clone();
                }
                self.sent.insert(id, Sent::Open { session, names });
            }
            "session/prompt" => self.prompt(&session, params),
            STEERING => {
                self.prompt(&session, params);
                let mut meta = params.get("_meta").cloned().unwrap_or_default();
                if meta.is_null() || meta.is_object() {
                    let steering = meta.get("steering").cloned().unwrap_or_default();
                    if steering.is_null() || steering.is_object() {
                        object(&mut meta, "steering")
                            .entry("idleBehavior")
                            .or_insert(json!("promptRequired"));
                        params["_meta"] = meta;
                    }
                }
                self.sent.insert(id, Sent::Steer);
            }
            "session/close" => {
                self.sessions.remove(&session);
                self.children.retain(|_, root| *root != session);
                self.calls.forget(&session);
            }
            _ => {}
        }
    }

    fn prompt(&self, session: &str, params: &mut Value) {
        let home: Option<&Path> = self.configs.home.as_deref();
        match self.sessions.get(&self.root(session)) {
            Some(known) => {
                known.skills.send(params, home);
                known.names.outgoing(params, "prompt");
            }
            None => skills::Skills::default().send(params, home),
        }
    }

    pub(super) fn agent_sent(&mut self, mut frame: Value) -> Out {
        let id = frame.get("id").filter(|id| !id.is_null()).cloned();
        match (method_of(&frame).as_deref(), id) {
            (None, Some(id)) => match self.sent.remove(&id.to_string()) {
                Some(Sent::Open { session, names }) => {
                    if frame.get("error").is_none() {
                        let session =
                            text(&frame["result"], "sessionId").map_or(session, str::to_string);
                        self.sessions.entry(session).or_default().names = names;
                    }
                }
                Some(Sent::Steer) => frame = steered(id, frame),
                None => {}
            },
            (Some("session/update"), None) => self.update(&mut frame),
            (Some("session/request_permission"), Some(_)) => {
                let session = session_of(&frame);
                let names = names_of(&self.sessions, &self.children, &self.sent, &session);
                if let Some(params) = frame.get_mut("params") {
                    let mcp = self.calls.asks_for_mcp(params);
                    if let Some(call) = params.get_mut("toolCall") {
                        names.call(call, mcp);
                    }
                    self.calls.describe(params, mcp);
                }
            }
            (Some("elicitation/create"), Some(id)) => {
                self.asked.retain(|(asked, _)| *asked != id);
                if let Some(asked) = frame.get_mut("params").and_then(ask::translate) {
                    if self.asked.len() >= MAX_ASKED {
                        self.asked.remove(0);
                    }
                    self.asked.push((id, asked));
                }
            }
            _ => {}
        }
        Out {
            host: vec![frame],
            ..Out::default()
        }
    }

    fn update(&mut self, frame: &mut Value) {
        let session = session_of(frame);
        let Some(update) = frame.pointer_mut("/params/update") else {
            return;
        };
        let Self {
            sessions,
            children,
            sent,
            calls,
            ..
        } = self;
        let names = names_of(sessions, children, sent, &session);
        match text(update, "sessionUpdate") {
            Some("tool_call" | "tool_call_update") => {
                let mcp = calls.is_mcp(&session, update);
                names.call(update, mcp);
                if mcp {
                    calls.update(&session, update);
                }
            }
            Some("user_message_chunk") => names.replayed(update),
            Some("agent_message_chunk") => names.listing(update),
            Some("available_commands_update") => {
                sessions.entry(session).or_default().skills = skills::Skills::advertise(update);
            }
            Some("subagent_update") => {
                if let Some(child) = text(update, "sessionId") {
                    let root = children.get(&session).cloned().unwrap_or(session);
                    children.insert(child.to_string(), root);
                }
            }
            _ => {}
        }
    }
}

/// The names of `session`. One not known yet is being opened.
fn names_of<'a>(
    sessions: &'a HashMap<String, Session>,
    children: &HashMap<String, String>,
    sent: &'a HashMap<String, Sent>,
    session: &str,
) -> Cow<'a, alias::Names> {
    let root = children.get(session).map_or(session, String::as_str);
    if let Some(known) = sessions.get(root) {
        return Cow::Borrowed(&known.names);
    }
    let mut opening = sent.values().filter_map(|sent| match sent {
        Sent::Open { session, names } if session.is_empty() => Some(names),
        _ => None,
    });
    match (opening.next(), opening.next()) {
        (Some(names), None) => Cow::Borrowed(names),
        _ => Cow::Owned(alias::Names::default()),
    }
}

/// Codex's answer to a steer in the outcomes the host knows.
fn steered(id: Value, mut frame: Value) -> Value {
    match text(&frame["result"], "outcome") {
        Some("failed") => {
            log::warn!("[acp-vendor] codex failed to take a steer");
            fail(id, INTERNAL, STEER_FAILED)
        }
        // Adapters before 2.4 start a turn themselves. The input is taken.
        Some("startedNewTurn") => {
            log::info!("[acp-vendor] codex started a turn with a steer");
            frame["result"]["outcome"] = json!("injected");
            frame
        }
        _ => frame,
    }
}

#[cfg(test)]
#[path = "codex_tests.rs"]
mod tests;
