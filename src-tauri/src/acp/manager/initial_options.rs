//! Option values sent with the request that opens a session (`configOptions`
//! of `session/new`, `session/load` and `session/resume`), for an agent that
//! advertises `sessionCapabilities.options`. The agent applies them in order
//! before it answers and skips those it cannot take. The answer says what the
//! session runs with, and the caller sets the rest one by one as before.

use agent_client_protocol::v1::schema::InitialSessionConfigOption;
use agent_client_protocol::{ErrorCode, JsonRpcRequest};
use serde_json::Value;

use super::briefing::send_briefed;
use super::*;
use crate::acp::approval_reach::{is_approval_option, is_mode_id, is_mode_option};
use crate::acp::legacy_models::WithLegacyModels;

/// The values a session is to open with, the model's first. Each is a string
/// or a boolean.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InitialOptions(Vec<(String, Value)>);

impl InitialOptions {
    pub(super) const fn none() -> Self {
        Self(Vec::new())
    }

    /// The saved values of a chat that reopens. Its mode and approval options
    /// stay out: whether they come back depends on what the agent reports.
    pub(super) fn of_saved(saved: &[Value]) -> Self {
        let mut options: Vec<&Value> = saved.iter().collect();
        options.sort_by_key(|option| option["category"] != "model");
        let mut initial = Self::default();
        for option in options {
            let Some(id) = option["id"].as_str() else {
                continue;
            };
            if is_mode_option(option) || is_mode_id(id) || is_approval_option(id) {
                continue;
            }
            initial.push(id, option["currentValue"].clone());
        }
        initial
    }

    /// A new session on `model` in the mode `mode`. The ids are those Claude
    /// Agent ACP uses; another agent skips ids it does not know.
    pub(crate) fn for_new(model: Option<&str>, mode: &str) -> Self {
        let mut initial = Self::default();
        if let Some(model) = model.filter(|model| !model.is_empty()) {
            initial.push("model", Value::from(model));
        }
        initial.push("mode", Value::from(mode));
        initial
    }

    fn push(&mut self, id: &str, value: Value) {
        // The agent refuses a request that names an option twice.
        let known = self.0.iter().any(|(known, _)| known == id);
        if !known && (value.is_string() || value.is_boolean()) {
            self.0.push((id.to_string(), value));
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Nothing for an agent that does not take them.
    pub(super) fn for_agent(self, capabilities: &AgentCapabilities) -> Self {
        if capabilities.session_capabilities.options.is_some() {
            self
        } else {
            Self::default()
        }
    }

    fn wire(&self) -> Vec<InitialSessionConfigOption> {
        self.0
            .iter()
            .filter_map(|(id, value)| match value {
                Value::String(text) => {
                    Some(InitialSessionConfigOption::new(id.clone(), text.as_str()))
                }
                Value::Bool(flag) => Some(InitialSessionConfigOption::new(id.clone(), *flag)),
                _ => None,
            })
            .collect()
    }

    /// How many of the values `reported` has.
    pub(super) fn applied(&self, reported: Option<&[SessionConfigOption]>) -> usize {
        let reported = serde_json::json!(reported.unwrap_or_default());
        let reported = reported.as_array().map(Vec::as_slice).unwrap_or_default();
        self.0
            .iter()
            .filter(|(id, value)| {
                reported
                    .iter()
                    .any(|now| now["id"] == id.as_str() && now["currentValue"] == *value)
            })
            .count()
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }
}

/// A request that opens a session.
pub(super) trait SetupRequest: JsonRpcRequest + Clone {
    fn with_options(self, options: Vec<InitialSessionConfigOption>) -> Self;
}

macro_rules! setup_request {
    ($($request:ty),*) => {$(
        impl SetupRequest for $request {
            fn with_options(self, options: Vec<InitialSessionConfigOption>) -> Self {
                self.config_options(options)
            }
        }
    )*};
}
setup_request!(NewSessionRequest, LoadSessionRequest, ResumeSessionRequest);

/// [`send_briefed`] with `initial`. An agent that refuses the request over
/// them gets it again without.
pub(super) fn send_with_options<'a, Req: SetupRequest>(
    cx: &'a ConnectionTo<Agent>,
    request: Req,
    briefing: Option<&'a Briefing>,
    initial: &InitialOptions,
) -> impl Future<Output = Result<WithLegacyModels<Req::Response>, agent_client_protocol::Error>> + 'a
{
    send_asked(cx, request, briefing, initial.clone())
}

async fn send_asked<Req: SetupRequest>(
    cx: &ConnectionTo<Agent>,
    request: Req,
    briefing: Option<&Briefing>,
    initial: InitialOptions,
) -> Result<WithLegacyModels<Req::Response>, agent_client_protocol::Error> {
    if initial.is_empty() {
        return send_briefed(cx, request, briefing).await;
    }
    let asked = request.clone().with_options(initial.wire());
    match send_briefed(cx, asked, briefing).await {
        Err(error) if error.code == ErrorCode::INVALID_PARAMS => {
            log::warn!(
                "[acp] session setup refused, sent again without its {} initial option(s): {}",
                initial.len(),
                error.message
            );
            send_briefed(cx, request, briefing).await
        }
        sent => {
            if sent.is_ok() {
                log::info!(
                    "[acp] session opened with {} initial option(s)",
                    initial.len()
                );
            }
            sent
        }
    }
}

#[cfg(test)]
#[path = "initial_options_tests.rs"]
mod tests;
