//! Speaks ACP v2 with one agent while the host keeps speaking v1.
//!
//! [`Bridge`] is a pure state machine: one JSON-RPC message in, the messages
//! it turns into out. [`wire`] owns the process side: it offers v2, falls back
//! to v1, and puts the bridge between the agent's lines and the v1 connection.
//!
//! What v1 has no words for is dropped with a debug log and never ends the
//! connection: the `background` list, notices, compaction, cursors, and every
//! update kind this file does not know. Notices and compaction pass when the
//! host asked for them in `initialize`: only the Claude filter does. Cursors
//! pass only in a `_session/read`.

mod config;
mod diff;
mod initialize;
mod mcp;
mod prompts;
mod session;
pub(crate) mod setting;
mod terminals;
mod tool_calls;
mod updates;
pub(crate) mod wire;

#[cfg(test)]
mod bridge_tests;
#[cfg(test)]
mod diff_tests;
#[cfg(test)]
mod prompts_tests;
#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod reopen_tests;
#[cfg(test)]
mod terminals_tests;
#[cfg(test)]
mod updates_tests;
#[cfg(all(test, unix))]
mod wire_tests;

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use crate::acp::manager::STEERING_METHOD;
pub(crate) use mcp::FindProgram;
use session::Session;

type Object = Map<String, Value>;

const PROTOCOL_VERSION: u64 = 2;
const INVALID_PARAMS: i64 = -32602;
const CLAUDE: &str = "@agentclientprotocol/claude-agent-acp";

/// The messages one message turned into.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Out {
    pub(crate) to_agent: Vec<Value>,
    pub(crate) to_host: Vec<Value>,
    /// A steer the agent got. Tell [`Bridge::steer_waited`] soon when it gave
    /// no answer.
    pub(crate) steer: Option<Value>,
}

impl Out {
    fn agent(message: Value) -> Self {
        Self {
            to_agent: vec![message],
            ..Self::default()
        }
    }

    fn host(to_host: Vec<Value>) -> Self {
        Self {
            to_host,
            ..Self::default()
        }
    }
}

/// A host request the agent has yet to answer, when its answer needs work.
enum Call {
    Open { resumed: Option<String> },
    Read { session: String },
    Options,
    SetOption { session: String },
    SetMode { session: String },
    Prompt { session: String },
    Steer { is_answered: bool },
    End { session: String },
}

pub(crate) struct Bridge {
    /// The agent's `initialize` result, as v1.
    initialized: Value,
    agent: Agent,
    calls: HashMap<String, Call>,
    sessions: HashMap<String, Session>,
    find_program: FindProgram,
    /// The host reads notices and compaction updates.
    reads_status: bool,
}

/// What the bridge must know about the agent it talks to.
#[derive(Debug, Clone, Copy)]
struct Agent {
    is_claude: bool,
    /// A prompt sent while it works joins that work, and it has no other way
    /// to take one.
    steers_by_prompt: bool,
    takes_stdio_mcp: bool,
    takes_http_mcp: bool,
}

impl Agent {
    fn of(result: &Value) -> Self {
        let is_claude = result["info"]["name"] == CLAUDE;
        let supports = |path: &str| {
            result
                .pointer(path)
                .is_some_and(|marker| !marker.is_null() && marker != &json!(false))
        };
        Self {
            is_claude,
            steers_by_prompt: is_claude && !supports("/_meta/steering/supported"),
            takes_stdio_mcp: supports("/capabilities/session/mcp/stdio"),
            takes_http_mcp: supports("/capabilities/session/mcp/http"),
        }
    }
}

impl Bridge {
    /// The bridge for an agent that answered the v2 offer with `result`, or
    /// `None` when it did not take protocol 2.
    pub(crate) fn for_agent(result: &Value, find_program: FindProgram) -> Option<Self> {
        if result["protocolVersion"].as_u64() != Some(PROTOCOL_VERSION) {
            return None;
        }
        let agent = Agent::of(result);
        Some(Self {
            initialized: initialize::result_to_v1(result, agent.steers_by_prompt),
            agent,
            calls: HashMap::new(),
            sessions: HashMap::new(),
            find_program,
            reads_status: false,
        })
    }

    /// The `initialize` params that offer v2, from the v1 ones of the host.
    pub(crate) fn offer(v1_params: &Value) -> Value {
        initialize::params_to_v2(v1_params)
    }

    /// One message of the host.
    pub(crate) fn host_says(&mut self, mut message: Value) -> Out {
        let Some(method) = message["method"].as_str().map(str::to_owned) else {
            return Out::agent(message);
        };
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let session = message["params"]["sessionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        match method.as_str() {
            "initialize" => {
                let asked = &message["params"]["clientCapabilities"]["session"];
                self.reads_status = asked["notices"].is_object() && asked["compaction"].is_object();
                return Out::host(vec![result(&id, self.initialized.clone())]);
            }
            "session/new" | "session/fork" => {
                mcp::servers_to_v2(&mut message["params"], self.agent, &self.find_program);
                config::initial_to_v2(&mut message["params"]);
                self.expect(&id, Call::Open { resumed: None });
            }
            "session/load" | "session/resume" => {
                mcp::servers_to_v2(&mut message["params"], self.agent, &self.find_program);
                config::initial_to_v2(&mut message["params"]);
                let replays = method == "session/load";
                if replays {
                    message["method"] = json!("session/resume");
                    message["params"]["replayFrom"] = json!({ "type": "start" });
                }
                // A close that timed out can still be answered. It is not about
                // this session any more.
                self.calls.retain(
                    |_, call| !matches!(call, Call::End { session: closed } if *closed == session),
                );
                let known = self.sessions.entry(session.clone()).or_default();
                let to_host = known.reopen(replays);
                self.expect(
                    &id,
                    Call::Open {
                        resumed: Some(session),
                    },
                );
                return Out {
                    to_host,
                    ..Out::agent(message)
                };
            }
            "_session/read" => {
                self.sessions.insert(session.clone(), Session::reading());
                self.expect(&id, Call::Read { session });
            }
            "session/options" => self.expect(&id, Call::Options),
            "session/prompt" => {
                self.sessions
                    .entry(session.clone())
                    .or_default()
                    .prompts
                    .sent(id.clone());
                self.expect(&id, Call::Prompt { session });
            }
            "session/cancel" => {
                if let Some(session) = self.sessions.get_mut(&session) {
                    session.prompts.cancel();
                }
            }
            "session/close" | "session/delete" => self.expect(&id, Call::End { session }),
            "session/set_config_option" => {
                let kind = if message["params"]["value"].is_boolean() {
                    "boolean"
                } else {
                    "id"
                };
                message["params"]["type"] = json!(kind);
                self.expect(&id, Call::SetOption { session });
            }
            "session/set_mode" => {
                let option = self
                    .sessions
                    .get(&session)
                    .and_then(|session| session.mode_option())
                    .map(str::to_owned);
                let Some(option) = option else {
                    let text = "the agent has no mode to switch";
                    return Out::host(vec![error(&id, INVALID_PARAMS, text)]);
                };
                message["method"] = json!("session/set_config_option");
                message["params"] = json!({
                    "sessionId": session,
                    "configId": option,
                    "type": "id",
                    "value": message["params"]["modeId"],
                });
                self.expect(&id, Call::SetMode { session });
            }
            STEERING_METHOD if self.agent.steers_by_prompt => {
                let works = self
                    .sessions
                    .get(&session)
                    .is_some_and(|session| session.prompts.is_working());
                if !works {
                    let answer = json!({ "outcome": "promptRequired", "reason": "noRunningTurn" });
                    return Out::host(vec![result(&id, answer)]);
                }
                message["method"] = json!("session/prompt");
                if let Some(params) = message["params"].as_object_mut() {
                    params.remove("_meta");
                }
                self.expect(&id, Call::Steer { is_answered: false });
                return Out {
                    steer: Some(id),
                    ..Out::agent(message)
                };
            }
            "authenticate" => message["method"] = json!("auth/login"),
            "logout" => message["method"] = json!("auth/logout"),
            _ => {}
        }
        Out::agent(message)
    }

    /// One message of the agent: what the host reads instead.
    pub(crate) fn agent_says(&mut self, mut message: Value) -> Vec<Value> {
        match message["method"].as_str() {
            None => self.answered(message),
            Some("session/update") => self.updated(message),
            Some("session/request_permission") => {
                let params = message["params"].take();
                message["params"] = tool_calls::permission_to_v1(params, self.agent.is_claude);
                vec![message]
            }
            Some(_) => vec![message],
        }
    }

    /// The agent took steer `id` and has not answered. Claude answers only once
    /// its model reads the message, after the running command, and the host
    /// holds the chat's output until it knows. So this says what Claude's own
    /// v1 steering says at once.
    pub(crate) fn steer_waited(&mut self, id: &Value) -> Vec<Value> {
        match self.calls.get_mut(&id.to_string()) {
            Some(Call::Steer { is_answered }) if !*is_answered => {
                *is_answered = true;
                vec![injected(id)]
            }
            _ => Vec::new(),
        }
    }

    fn expect(&mut self, id: &Value, call: Call) {
        self.calls.insert(id.to_string(), call);
    }

    fn answered(&mut self, mut message: Value) -> Vec<Value> {
        let Some(call) = self.calls.remove(&message["id"].to_string()) else {
            return vec![message];
        };
        let failed = message.get("error").is_some_and(|error| !error.is_null());
        if !failed && !message["result"].is_object() {
            message["result"] = json!({});
        }
        match call {
            Call::Open { resumed } => {
                let id = match (&resumed, message["result"]["sessionId"].as_str()) {
                    (Some(id), _) => id.clone(),
                    (None, Some(id)) => id.to_owned(),
                    (None, None) => return vec![message],
                };
                let session = self.sessions.entry(id.clone()).or_default();
                session.opened();
                if failed {
                    return vec![message];
                }
                let commands = session.setup_to_v1(&mut message["result"], resumed.is_some());
                let mut out = vec![message];
                out.extend(commands.map(|update| notification(&id, update, None)));
                out
            }
            Call::Read { session } => {
                if self.sessions.get(&session).is_some_and(Session::is_reading) {
                    self.sessions.remove(&session);
                }
                vec![message]
            }
            Call::Options if !failed => {
                Session::default().setup_to_v1(&mut message["result"], false);
                vec![message]
            }
            Call::SetOption { session: id } if !failed => {
                let session = self.sessions.entry(id.clone()).or_default();
                let options = config::options_to_v1(&message["result"]["configOptions"]);
                let mode = session.took_options(&options);
                message["result"]["configOptions"] = options;
                let mut out: Vec<Value> = mode
                    .map(|update| notification(&id, update, None))
                    .into_iter()
                    .collect();
                out.push(message);
                out
            }
            Call::SetMode { session: id } if !failed => {
                let session = self.sessions.entry(id.clone()).or_default();
                let options = config::options_to_v1(&message["result"]["configOptions"]);
                let mode = session.took_options(&options);
                let options =
                    json!({ "sessionUpdate": "config_option_update", "configOptions": options });
                let mut out: Vec<Value> = mode
                    .into_iter()
                    .chain([options])
                    .map(|update| notification(&id, update, None))
                    .collect();
                out.push(result(&message["id"], json!({})));
                out
            }
            Call::Prompt { session } => {
                let prompts = &mut self.sessions.entry(session).or_default().prompts;
                if failed {
                    prompts.refused(message).into_iter().collect()
                } else {
                    let inserted = message["result"]["messageId"].as_str().unwrap_or_default();
                    prompts
                        .inserted(&message["id"], inserted)
                        .into_iter()
                        .collect()
                }
            }
            Call::Steer { is_answered: true } => {
                if failed {
                    log::warn!(
                        "[acp-v2] the agent dropped a steer before its model read it: code {}",
                        message["error"]["code"]
                    );
                }
                Vec::new()
            }
            Call::Steer { .. } if !failed => vec![injected(&message["id"])],
            Call::End { session } if !failed => {
                let mut out = self
                    .sessions
                    .remove(&session)
                    .map(|mut session| session.prompts.end_all())
                    .unwrap_or_default();
                out.push(message);
                out
            }
            Call::Options
            | Call::SetOption { .. }
            | Call::SetMode { .. }
            | Call::End { .. }
            | Call::Steer { .. } => vec![message],
        }
    }

    fn updated(&mut self, mut message: Value) -> Vec<Value> {
        let Some(id) = message["params"]["sessionId"].as_str().map(str::to_owned) else {
            log::debug!("[acp-v2] session/update without a session dropped");
            return Vec::new();
        };
        let Value::Object(update) = message["params"]["update"].take() else {
            log::debug!("[acp-v2] session/update without an update dropped");
            return Vec::new();
        };
        let meta = message["params"].get("_meta").cloned();
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        if self.reads_status
            && matches!(
                kind,
                Some("notice" | "compaction_update" | "compaction_summary_chunk")
            )
        {
            return vec![notification(&id, Value::Object(update), meta.as_ref())];
        }
        let session = self.sessions.entry(id.clone()).or_default();
        if update.get("sessionUpdate") == Some(&json!("state_update")) {
            return session.state(&update);
        }
        session
            .update(update, self.agent.is_claude)
            .into_iter()
            .map(|update| notification(&id, update, meta.as_ref()))
            .collect()
    }
}

fn notification(session: &str, update: Value, meta: Option<&Value>) -> Value {
    let mut params = json!({ "sessionId": session, "update": update });
    if let Some(meta) = meta {
        params["_meta"] = meta.clone();
    }
    json!({ "jsonrpc": "2.0", "method": "session/update", "params": params })
}

fn injected(id: &Value) -> Value {
    result(id, json!({ "outcome": "injected" }))
}

fn result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
