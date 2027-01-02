//! OpenCode errors and token use in the driver. The `prompt_complete` of an
//! OpenCode turn carries the adapter's verdict on a failure and the tokens
//! the turn used (`acp::opencode_turn`).

use serde_json::json;

use super::*;
use crate::acp::opencode_turn::{ERROR_KEY, Failure, FailureKind, TurnUsage, USAGE_KEY};
use crate::acp::vendor::opencode::{Role, live};
use crate::web::sink::AcpEvent;

/// Take a signal of this area.
pub(super) async fn deliver(
    _state: &Mutex<DriverState>,
    _persistence: Option<&Arc<SessionPersistence>>,
    _sinks: &[Arc<dyn EventSink>],
    _agent_id: &AgentId,
    _session: &str,
    _body: &Value,
) -> Result<bool, agent_client_protocol::Error> {
    Ok(true)
}

/// The tokens a turn used, from its `response`.
pub(super) fn turn_usage(agent_id: &AgentId, response: &Value) -> Option<TurnUsage> {
    live(&agent_id.0)?;
    TurnUsage::of_response(response)
}

/// [`emit_turn_outcome`], with what OpenCode said of the turn.
pub(super) fn emit_outcome(
    usage: Option<TurnUsage>,
    sinks: &[Arc<dyn EventSink>],
    agent_id: &AgentId,
    session_id: &SessionId,
    turn_id: Option<String>,
    outcome: &Result<StopReason, events::AcpErrorDetail>,
) {
    let failure = outcome
        .as_ref()
        .err()
        .filter(|detail| !detail.connection_closed && live(&agent_id.0).is_some())
        .and_then(|detail| Failure::of_data(detail.data.as_ref()));
    let usage = usage.filter(|_| outcome.is_ok());
    if usage.is_none() && failure.is_none() {
        return emit_turn_outcome(sinks, agent_id, session_id, turn_id, outcome);
    }
    log::debug!(
        "[acp-opencode] session {} turn end carries usage={} failure={}",
        crate::logging::redact_session_id(&session_id.0),
        usage.is_some(),
        failure.is_some()
    );
    let extra: Vec<Arc<dyn EventSink>> = vec![Arc::new(Extra {
        sinks: sinks.to_vec(),
        usage: usage.map(|usage| json!(usage)),
        failure: failure.map(|failure| json!(failure)),
    })];
    emit_turn_outcome(&extra, agent_id, session_id, turn_id, outcome);
}

/// Adds the extras to the terminator on its way to `sinks`.
struct Extra {
    sinks: Vec<Arc<dyn EventSink>>,
    usage: Option<Value>,
    failure: Option<Value>,
}

impl EventSink for Extra {
    fn emit(&self, event: &AcpEvent) {
        let mut event = event.clone();
        if event.type_ == events::EVENT_PROMPT_COMPLETE {
            if let Some(usage) = &self.usage {
                event.payload[USAGE_KEY] = usage.clone();
            }
            if let (Some(failure), Some(error)) = (&self.failure, event.payload.get_mut("error")) {
                error[ERROR_KEY] = failure.clone();
            }
        }
        for sink in &self.sinks {
            sink.emit(&event);
        }
    }

    fn as_ws_relay(&self) -> Option<&crate::web::WsRelaySink> {
        self.sinks.iter().find_map(|sink| sink.as_ws_relay())
    }
}

/// The reply to a failed turn. A refused sign-in gets the tag the relay maps
/// to `agent_auth_required`. Sub-agent records and one-shot runs show the
/// reply as it is.
pub(super) fn reply_error(agent_id: &AgentId, detail: &events::AcpErrorDetail) -> String {
    let message = crate::acp::provider_errors::tag_provider_error(detail);
    let sign_in = Failure::of_data(detail.data.as_ref())
        .is_some_and(|failure| failure.kind == FailureKind::SignIn);
    if sign_in && live(&agent_id.0).is_some_and(|live| live.role == Role::Chat) {
        return format!("{ACP_AUTH_REQUIRED_PREFIX}: {message}");
    }
    message
}

#[cfg(test)]
#[path = "opencode_errors_tests.rs"]
mod tests;
