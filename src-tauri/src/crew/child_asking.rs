//! The mode of a sub-agent that runs on an agent of its own (`subagent_start`)
//! while it works for a group that has its members ask first. Its profile may
//! name a mode that never asks; then it sends no request and no group could
//! hold it back. So before each prompt of such work it gets a mode that asks,
//! as a member does ([`super::asking`]), or the prompt is not sent.

use agent_client_protocol::schema::v1::{SessionConfigOption, SessionModeState};
use serde_json::{json, Value};

use super::asking::switch;
use super::chat_modes::{decide, Modes, Needs};
use crate::acp::approval_reach::{is_mode_id, registry_id};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::AskRules;
use crate::acp::orchestrator::SubagentProfile;
use crate::acp::AcpManager;

/// The modes a sub-agent's session offers, and the one it is in.
pub(crate) struct ChildModes(Modes);

impl ChildModes {
    /// `modes` and `options` as the agent reported them when the session was
    /// opened, before `profile` was applied to it.
    pub(crate) fn read(
        profile: &SubagentProfile,
        modes: Option<&SessionModeState>,
        options: Option<&[SessionConfigOption]>,
    ) -> Self {
        let options = with_values_of(profile, options);
        let agent = registry_id(&profile.agent_id);
        let mut read = Modes::read(agent, modes.map(|m| json!(m)).as_ref(), Some(&options));
        let set_by = |id: &str| is_mode_id(id) || read.option.as_deref() == Some(id);
        let by_option = profile.config_options.iter().find(|(id, _)| set_by(id));
        let chosen = by_option.map(|(_, mode)| mode).or(profile.mode.as_ref());
        if let Some(mode) = chosen.cloned() {
            read.current = vec![mode];
        }
        Self(read)
    }

    /// Put the session in a mode that asks. The error says why it cannot be.
    pub(crate) async fn ask_first(
        &self,
        acp: &AcpManager,
        agent: &AgentId,
        session: &SessionId,
    ) -> Result<(), String> {
        let refused = |why: &str| {
            log::warn!("[crew-asking] a sub-agent of a group that asks first does not run");
            Err(format!("this work has to ask first, but {why}"))
        };
        if let Some(option) = &self.0.never_asks {
            return refused(&format!("the option {option} turns every question off"));
        }
        // A session of an ordinary run is not reopened for this work: a new
        // sub-agent starts with the rules that make it ask.
        match acp.ask_rules_of(agent, session).await {
            Ok(None | Some(AskRules::All)) => {}
            Ok(Some(_)) => {
                return refused(
                    "this sub-agent was started for work that need not; start a new one",
                )
            }
            Err(_) => return refused("its agent does not answer"),
        }
        let Ok(decision) = decide(&self.0, None, None, Needs::AskingGroup, true) else {
            return refused("this agent has no mode that asks before it acts; use another agent");
        };
        let Some(mode) = decision.mode else {
            // It offers none the host knows, as for a member.
            return Ok(());
        };
        match switch(acp, agent, session, &self.0, &mode, true).await {
            Ok(()) => Ok(()),
            Err(_) => refused(&format!("the agent did not switch to its {mode} mode")),
        }
    }
}

/// `options` with the values `profile` sets.
fn with_values_of(profile: &SubagentProfile, options: Option<&[SessionConfigOption]>) -> Value {
    let mut options: Vec<Value> = options
        .into_iter()
        .flatten()
        .map(|option| json!(option))
        .collect();
    for (id, value) in &profile.config_options {
        match options.iter_mut().find(|option| option["id"] == *id) {
            Some(option) => option["currentValue"] = json!(value),
            None => options.push(json!({ "id": id, "currentValue": value })),
        }
    }
    Value::Array(options)
}
