//! Hands the contract (`host_mcp::contract`) to an agent on `session/new`,
//! `session/load` and `session/resume`, in the way its client takes it. An
//! agent without such a place gets it with its first prompt
//! (`session::briefings`).

use agent_client_protocol::schema::v1::McpServer;
use agent_client_protocol::{Agent, ConnectionTo, JsonRpcRequest};
use serde_json::{json, Value};

use crate::acp::host_mcp::contract::{contract, Told};
use crate::acp::host_mcp::{CHILD_ARG, ENV_CARDS};
use crate::acp::legacy_models::{send_untyped_with_legacy_models, WithLegacyModels};

/// Where a client takes text for the system prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Channel {
    /// ACP's `systemPrompt`. An agent that does not advertise it must not get it.
    SystemPrompt,
    /// Antigravity's own field, from before ACP had one.
    AntigravityMeta,
    FirstPrompt,
}

impl Channel {
    /// Read from the raw `initialize` result: the pinned schema knows neither.
    pub(super) fn of(initialized: &Value) -> Self {
        let caps = &initialized["agentCapabilities"];
        if caps["sessionCapabilities"]["systemPrompt"].is_object() {
            Self::SystemPrompt
        } else if caps["_meta"]["antigravity"]["systemPrompt"]["append"] == true {
            Self::AntigravityMeta
        } else {
            Self::FirstPrompt
        }
    }
}

/// The contract for one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Briefing {
    channel: Channel,
    cards: bool,
}

impl Briefing {
    /// `None` for a session without the host's tools, which the contract is about.
    pub(super) fn of(channel: Channel, servers: &[McpServer]) -> Option<Self> {
        let host = servers.iter().find_map(|server| match server {
            McpServer::Stdio(server) if server.args.iter().any(|arg| arg == CHILD_ARG) => {
                Some(server)
            }
            _ => None,
        })?;
        let cards = host.env.iter().any(|var| var.name == ENV_CARDS);
        Some(Self { channel, cards })
    }

    /// What the agent knows once it opened a new session.
    pub(super) fn told_by_new(self) -> Told {
        match self.channel {
            Channel::FirstPrompt => Told::Nothing,
            _ => Told::Contract { cards: self.cards },
        }
    }

    /// The same for a session it opened again.
    pub(super) fn told_by_reopen(self) -> Told {
        match self.channel {
            Channel::FirstPrompt => Told::Nothing,
            _ => Told::Reopened,
        }
    }

    fn add_to(self, params: &mut Value) {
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
            Channel::FirstPrompt => {}
        }
    }
}

/// Send a request that opens a session, with the contract where the client
/// takes it. Codex refuses a changed one while the session still works; the
/// session matters more, so it is then opened without.
pub(super) async fn send_briefed<Req: JsonRpcRequest>(
    cx: &ConnectionTo<Agent>,
    request: Req,
    briefing: Option<Briefing>,
) -> Result<WithLegacyModels<Req::Response>, agent_client_protocol::Error> {
    let plain = request.to_untyped_message()?;
    let mut briefed = plain.clone();
    if let Some(briefing) = briefing {
        briefing.add_to(&mut briefed.params);
    }
    if briefed.params == plain.params {
        return send_untyped_with_legacy_models::<Req::Response>(cx, plain).await;
    }
    match send_untyped_with_legacy_models::<Req::Response>(cx, briefed).await {
        Err(error) if refuses_system_prompt(&error) => {
            log::warn!(
                "[acp] {} refused the system prompt, sent again without it: {}",
                plain.method,
                error.message
            );
            send_untyped_with_legacy_models::<Req::Response>(cx, plain).await
        }
        sent => sent,
    }
}

fn refuses_system_prompt(error: &agent_client_protocol::Error) -> bool {
    let data = error
        .data
        .as_ref()
        .map(Value::to_string)
        .unwrap_or_default();
    let words = format!("{} {data}", error.message).to_lowercase();
    words.contains("systemprompt") || words.contains("system prompt")
}

#[cfg(test)]
#[path = "briefing_tests.rs"]
mod tests;
