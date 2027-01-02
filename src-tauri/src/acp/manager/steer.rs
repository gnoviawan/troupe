//! Mid-turn steering (`_session/steering`): user input the agent takes into
//! its running turn instead of a new one.
//!
//! An agent advertises it with `_meta.steering.supported: true` on its
//! `initialize` response (OpenCode 2.5+). That flag sits on the response, not
//! on `agentCapabilities`, so the host copies it into the capabilities'
//! `_meta` ([`merge_steering_meta`]); every client that reads capabilities
//! (spawn reply, `list_agents`, the agents watch) then sees it.
//!
//! The request is `{ sessionId, prompt: ContentBlock[] }` and the reply
//! `{ outcome: "injected" }` or `{ outcome: "promptRequired", reason }`. A
//! steer never starts a turn. The agent does not echo the steered text, so
//! the carrier records it as a `user_steer` event (`web::steer_turn`).
//!
//! Claude Agent ACP starts a turn of its own for a steer that comes too late,
//! unless the request asks for `promptRequired`. An older adapter ignores that
//! and answers `startedNewTurn`: it took the input, so the steer counts as
//! injected and is not sent a second time.

use agent_client_protocol::v1::schema::{AgentCapabilities, ContentBlock, Meta};
use serde_json::{json, Value};

use super::*;

/// The `_meta` key that carries steering support, on the `initialize`
/// response and (copied by the host) on the agent's capabilities.
pub(crate) const STEERING_META_KEY: &str = "steering";

/// The ACP extension method.
pub(crate) const STEERING_METHOD: &str = "_session/steering";

/// Error prefix for a steer sent to an agent that does not advertise it.
pub(crate) const STEERING_UNSUPPORTED: &str = "ACP_STEERING_UNSUPPORTED";

/// What the agent did with a steer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SteerResult {
    /// The input joined the running turn `turn_id` (the client turn id of
    /// that turn, `None` for a turnless prompt).
    Injected { turn_id: Option<String> },
    /// No turn was running (or it is being cancelled). The caller sends the
    /// input as a normal prompt instead.
    PromptRequired { reason: Option<String> },
}

/// Copy the response's `_meta.steering` into `capabilities._meta.steering`
/// and report whether it says steering is supported.
pub(super) fn merge_steering_meta(
    capabilities: &mut AgentCapabilities,
    response_meta: Option<&Meta>,
) -> bool {
    let Some(steering) = response_meta.and_then(|meta| meta.get(STEERING_META_KEY)) else {
        return supports_steering(capabilities);
    };
    capabilities
        .meta
        .get_or_insert_with(Meta::new)
        .insert(STEERING_META_KEY.to_string(), steering.clone());
    supports_steering(capabilities)
}

/// Whether negotiated capabilities say the agent takes `_session/steering`.
#[must_use]
pub(crate) fn supports_steering(capabilities: &AgentCapabilities) -> bool {
    capabilities
        .meta
        .as_ref()
        .and_then(|meta| meta.get(STEERING_META_KEY))
        .and_then(|steering| steering.get("supported"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The `_session/steering` request params.
pub(super) fn steering_params(session_id: &SessionId, content: &[ContentBlock]) -> Value {
    json!({ "sessionId": session_id, "prompt": content })
}

/// The same for Claude Agent ACP, which leaves a late steer to the host only
/// when asked to.
pub(super) fn claude_steering_params(session_id: &SessionId, content: &[ContentBlock]) -> Value {
    let mut params = steering_params(session_id, content);
    params["_meta"] = json!({ "steering": { "idleBehavior": "promptRequired" } });
    params
}

/// Read the agent's `_session/steering` reply.
pub(super) fn parse_steering_reply(
    reply: &Value,
    turn_id: Option<String>,
) -> Result<SteerResult, String> {
    match reply.get("outcome").and_then(Value::as_str) {
        Some("injected") => Ok(SteerResult::Injected { turn_id }),
        Some("promptRequired") => Ok(SteerResult::PromptRequired {
            reason: reply
                .get("reason")
                .and_then(Value::as_str)
                .map(str::to_string),
        }),
        Some(other) => Err(format!(
            "agent answered steering with unknown outcome `{other}`"
        )),
        None => Err("agent answered steering without an outcome".to_string()),
    }
}

/// The driver side of [`AcpCommand::Steer`]: answer `promptRequired` locally
/// when no steerable turn is open, or another one than `only`, otherwise send
/// `_session/steering`.
pub(super) fn run_steer(
    cx: &ConnectionTo<Agent>,
    driver_state: &Arc<Mutex<DriverState>>,
    session_id: SessionId,
    only: Option<String>,
    mut content: Vec<ContentBlock>,
    reply: oneshot::Sender<Result<SteerResult, String>>,
) {
    let (steerable, turn_id, claude) = {
        let mut state = driver_state.lock();
        (
            state.is_turn_steerable(&session_id.0)
                || super::opencode_prompt::steers_unprompted(&mut state, &session_id.0),
            state.active_turn_id(&session_id.0),
            state.claude().is_claude(),
        )
    };
    let refusal = if !steerable {
        Some("noRunningTurn")
    } else if only.is_some() && only != turn_id {
        Some("anotherTurn")
    } else {
        None
    };
    if let Some(reason) = refusal {
        log::debug!(
            "[acp] session {} steer not sent, prompt required ({reason})",
            crate::logging::redact_session_id(&session_id.0)
        );
        let _ = reply.send(Ok(SteerResult::PromptRequired {
            reason: Some(reason.to_string()),
        }));
        return;
    }
    let mut params = steering_params(&session_id, &content);
    if claude {
        use super::claude_commands::{arrange_now, needs_own_turn, Arranged};
        let arranged = arrange_now(&mut driver_state.lock(), &session_id.0, &mut content);
        if arranged == Arranged::Alone
            || needs_own_turn(&mut driver_state.lock(), &session_id.0, &content)
        {
            log::info!(
                "[acp] session {} steer: the command needs a turn of its own, prompt required",
                crate::logging::redact_session_id(&session_id.0)
            );
            let _ = reply.send(Ok(SteerResult::PromptRequired {
                reason: Some("commandNeedsTurn".to_string()),
            }));
            return;
        }
        params = claude_steering_params(&session_id, &content);
    }
    let message = match UntypedMessage::new(STEERING_METHOD, params) {
        Ok(message) => message,
        Err(error) => {
            let _ = reply.send(Err(error.to_string()));
            return;
        }
    };
    let slot = reply_slot(reply);
    let task_slot = slot.clone();
    let req_cx = cx.clone();
    spawn_request(cx, slot, async move {
        let result = req_cx
            .send_request(message)
            .block_task()
            .await
            .map_err(|error| error.to_string())
            .and_then(|value| {
                if claude && value.get("outcome").and_then(Value::as_str) == Some("startedNewTurn") {
                    log::warn!(
                        "[acp] session {} steer came after its turn and Claude started one of its own; counted as injected",
                        crate::logging::redact_session_id(&session_id.0)
                    );
                    return Ok(SteerResult::Injected { turn_id });
                }
                parse_steering_reply(&value, turn_id)
            });
        match &result {
            Ok(SteerResult::Injected { .. }) => log::info!(
                "[acp] session {} steer injected into the running turn",
                crate::logging::redact_session_id(&session_id.0)
            ),
            Ok(SteerResult::PromptRequired { reason }) => log::info!(
                "[acp] session {} steer refused: prompt required ({})",
                crate::logging::redact_session_id(&session_id.0),
                reason.as_deref().unwrap_or("no reason")
            ),
            Err(error) => log::warn!(
                "[acp] session {} steer failed: {error}",
                crate::logging::redact_session_id(&session_id.0)
            ),
        }
        send_reply(&task_slot, result);
    });
}

impl AcpManager {
    /// Send `content` into the running turn of `session_id`. Errors with
    /// [`STEERING_UNSUPPORTED`] when the agent does not advertise steering. The
    /// driver compares `only`, so a turn that began meanwhile does not take it.
    pub(crate) async fn steer_prompt(
        &self,
        agent_id: &AgentId,
        session_id: SessionId,
        only: Option<String>,
        content: Vec<ContentBlock>,
    ) -> Result<SteerResult, String> {
        if !supports_steering(&self.capabilities(agent_id)?) {
            return Err(format!(
                "{STEERING_UNSUPPORTED}: agent {agent_id} does not take input mid-turn"
            ));
        }
        let tx = self.command_tx(agent_id)?;
        send_command(&tx, |reply| AcpCommand::Steer {
            session_id,
            turn_id: only,
            content,
            reply,
        })
        .await
    }
}
