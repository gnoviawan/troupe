//! The mode of a sub-agent that runs on an agent of its own (`subagent_start`)
//! while it works for a group that has its members ask first. Its profile may
//! name a mode that never asks; then it sends no request and no group could
//! hold it back. So before each prompt of such work it gets a mode that asks,
//! as a member does ([`super::asking`]), or the prompt is not sent.

use super::asking::switch;
use super::chat_modes::{decide, Modes, Needs};
use crate::acp::approval_reach::registry_id;
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::AskRules;
use crate::acp::AcpManager;

/// Put `session` of the sub-agent `agent` in a mode that asks. The error says
/// why it cannot be. It goes by what the agent reports now: an agent may have
/// refused a value of the profile, and an option may have changed since.
pub(crate) async fn ask_first(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<(), String> {
    let refused = |why: &str| {
        log::warn!("[crew-asking] a sub-agent of a group that asks first does not run");
        Err(format!("this work has to ask first, but {why}"))
    };
    let checked = acp.check_saved_permissions(agent, "a sub-agent that must ask");
    if let Err(why) = checked.await {
        return refused(&format!("{}; {}", why.cause(), why.remedy()));
    }
    let Ok(Some(controls)) = acp.reported_controls(agent, session.clone()).await else {
        return refused("the modes of the agent could not be read");
    };
    if crate::acp::vendor::opencode::safety::offers_ask(&agent.0)
        && !crate::acp::vendor::opencode::safety::strict(&agent.0)
    {
        return refused("this sub-agent was started for work that need not; start a new one");
    }
    let kind = acp.agent_config_id(agent).unwrap_or_default();
    let modes = Modes::read(
        acp.opencode_kind(agent).unwrap_or_else(|| registry_id(&kind)),
        controls.modes.as_ref(),
        controls.options.as_ref(),
    );
    if let Some(option) = &modes.never_asks {
        return refused(&format!("the option {option} turns every question off"));
    }
    // A session of an ordinary run is not reopened for this work: a new
    // sub-agent starts with the rules that make it ask.
    match acp.ask_rules_of(agent, session).await {
        Ok(None | Some(AskRules::All)) => {}
        Ok(Some(_)) => {
            return refused("this sub-agent was started for work that need not; start a new one")
        }
        Err(_) => return refused("its agent does not answer"),
    }
    let Ok(decision) = decide(&modes, None, None, Needs::AskingGroup, true) else {
        return refused("this agent has no mode that asks before it acts; use another agent");
    };
    let Some(mode) = decision.mode else {
        // It offers none the host knows, as for a member.
        return Ok(());
    };
    match switch(acp, agent, session, &modes, &mode, true).await {
        Ok(_) => Ok(()),
        Err(_) => refused(&format!("the agent did not switch to its {mode} mode")),
    }
}
