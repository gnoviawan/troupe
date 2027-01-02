//! Hands the contract (`host_mcp::contract`) to an agent on `session/new`,
//! `session/load` and `session/resume`, in the way its client takes it. An
//! agent without such a place gets it with its first prompt
//! (`session::briefings`).

use std::sync::atomic::{AtomicBool, Ordering};

use agent_client_protocol::v1::schema::McpServer;
use agent_client_protocol::{Agent, ConnectionTo, ErrorCode, JsonRpcRequest};
use serde_json::{json, Value};

use crate::acp::host_mcp::contract::{contract, Told};
use crate::acp::host_mcp::{CHILD_ARG, ENV_CARDS};
use crate::acp::legacy_models::{send_with_legacy_models, WithLegacyModels};

/// Where a client takes text for the system prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    /// ACP's `systemPrompt`. An agent that does not advertise it must not get it.
    SystemPrompt,
    /// Antigravity's own field, from before ACP had one.
    AntigravityMeta,
    /// Grok's `_meta.rules`, which only a new session takes. A reopened one
    /// may be older than this and gets the contract with a prompt.
    GrokRules,
    FirstPrompt,
    /// The agent cannot reach the host's tools.
    Silent,
}

impl Channel {
    /// Read from the raw `initialize` result: the typed one drops Antigravity's key.
    pub(super) fn of(initialized: &Value) -> Self {
        let caps = &initialized["agentCapabilities"];
        if caps["_meta"][crate::acp::vendor::NO_MCP_KEY] == true {
            return Self::Silent;
        }
        if caps["sessionCapabilities"]["systemPrompt"].is_object() {
            Self::SystemPrompt
        } else if caps["_meta"]["antigravity"]["systemPrompt"]["append"] == true {
            Self::AntigravityMeta
        } else if initialized["_meta"]["troupe/rules"] == true {
            Self::GrokRules
        } else {
            Self::FirstPrompt
        }
    }
}

/// The contract for one session.
#[derive(Debug)]
pub(super) struct Briefing {
    channel: Channel,
    cards: bool,
    /// Whether it went with the request that opened the session.
    went: AtomicBool,
}

impl Briefing {
    /// `None` for a session without the host's tools, which the contract is about.
    pub(super) fn of(channel: Channel, servers: &[McpServer]) -> Option<Self> {
        if channel == Channel::Silent {
            return None;
        }
        let host = servers.iter().find_map(|server| match server {
            McpServer::Stdio(server) if server.args.iter().any(|arg| arg == CHILD_ARG) => {
                Some(server)
            }
            _ => None,
        })?;
        let cards = host.env.iter().any(|var| var.name == ENV_CARDS);
        Some(Self {
            channel,
            cards,
            went: AtomicBool::new(false),
        })
    }

    /// What the agent knows once it opened a new session.
    pub(super) fn told_by_new(&self) -> Told {
        if self.went.load(Ordering::Relaxed) {
            Told::Contract { cards: self.cards }
        } else {
            Told::Nothing
        }
    }

    /// The same for a session it opened again.
    pub(super) fn told_by_reopen(&self) -> Told {
        if self.went.load(Ordering::Relaxed) {
            Told::Reopened
        } else {
            Told::Nothing
        }
    }

    fn add_to(&self, params: &mut Value) {
        let text = contract(self.cards);
        match self.channel {
            Channel::SystemPrompt => {
                params["systemPrompt"] = json!({
                    "mode": "append",
                    "content": [{ "type": "text", "text": text }],
                });
            }
            Channel::AntigravityMeta => {
                params["_meta"]["antigravity"]["systemPrompt"]["append"] = json!(text);
            }
            Channel::GrokRules => params["_meta"]["rules"] = json!(text),
            Channel::FirstPrompt | Channel::Silent => {}
        }
    }
}

/// Send a request that opens a session, with the contract where the client
/// takes it. Codex refuses a changed one while the session still works; the
/// session matters more, so it is then opened without.
pub(super) async fn send_briefed<Req: JsonRpcRequest>(
    cx: &ConnectionTo<Agent>,
    request: Req,
    briefing: Option<&Briefing>,
) -> Result<WithLegacyModels<Req::Response>, agent_client_protocol::Error> {
    let plain = request.to_untyped_message()?;
    let Some(briefing) = briefing.filter(|briefing| match briefing.channel {
        Channel::FirstPrompt | Channel::Silent => false,
        Channel::GrokRules => plain.method == "session/new",
        _ => true,
    }) else {
        return send_with_legacy_models::<Req::Response>(cx, plain).await;
    };
    let mut briefed = plain.clone();
    briefing.add_to(&mut briefed.params);
    match send_with_legacy_models::<Req::Response>(cx, briefed).await {
        Err(error) if error.code == ErrorCode::INVALID_PARAMS => {
            log::warn!(
                "[acp] {} refused, sent again without the system prompt: {}",
                plain.method,
                error.message
            );
            send_with_legacy_models::<Req::Response>(cx, plain).await
        }
        sent => {
            briefing.went.store(sent.is_ok(), Ordering::Relaxed);
            sent
        }
    }
}

#[cfg(test)]
#[path = "briefing_tests.rs"]
mod tests;
