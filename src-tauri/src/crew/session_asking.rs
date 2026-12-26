//! The mode of a session that has to ask and belongs to no member's chat. An
//! agent may start in a mode that never asks, or be put in one; then it sends
//! no request, and nothing can hold it back. Such a session gets a mode that
//! asks, picked and checked as for a member ([`super::asking`]), or it gets no
//! prompt:
//!
//! - a sub-agent on an agent of its own (`subagent_start`), before each prompt
//!   while it works for a group that has its members ask first ([`ask_first`]);
//! - a headless session, before each prompt, whatever it is for: the tools it
//!   may use are only checked when its agent asks ([`ask_about_all`]).
//!
//! What counts is what the agent reports, not what it was asked for.

use super::asking::switch;
use super::chat_modes::{decide, Modes, Needs};
use crate::acp::approval_reach::{option_that_never_asks, rating, registry_id, ASKS};
use crate::acp::config::{AgentId, SessionId};
use crate::acp::manager::AskRules;
use crate::acp::AcpManager;

/// Put `session` of the sub-agent `agent` in a mode that asks, or else in the
/// one that acts least on its own. A mode of its profile stays if it asks. The
/// error says why it cannot be: also when it never asks in any mode, or when
/// what its user allowed in settings files runs unasked.
pub(crate) async fn ask_first(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<(), String> {
    let asking = async {
        let modes = modes_that_may_ask(acp, agent, session).await?;
        has_ask_rules(acp, agent, session).await?;
        set_mode_that_asks(acp, agent, session, &modes, Needs::AskingGroup, |_| true).await
    };
    asking.await.map(drop).map_err(|why| {
        log::warn!("[crew-asking] a sub-agent of a group that asks first does not run");
        format!("this work has to ask first, but {why}")
    })
}

/// A session of an ordinary run is not reopened for work that has to ask: a new
/// sub-agent starts with the rules that make it ask.
async fn has_ask_rules(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<(), String> {
    match acp.ask_rules_of(agent, session).await {
        Ok(None | Some(AskRules::All)) => Ok(()),
        Ok(Some(_)) => {
            Err("this sub-agent was started for work that need not; start a new one".to_string())
        }
        Err(_) => Err("its agent does not answer".to_string()),
    }
}

/// Put the headless `session` of `agent` in the best mode that asks about
/// everything, whatever mode it started in. One that asks about some things
/// only, or that the host does not know, will not do. The error says why it
/// cannot be. Answers the mode when the agent only answers in it.
///
/// It needs no [`AskRules`]: a headless session of Claude loads no settings file
/// of the user and has only the tools it may use, so nothing the user allowed
/// there can run unasked.
pub(crate) async fn ask_about_all(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<Option<String>, String> {
    let asks = |reach: Option<u8>| reach == Some(ASKS);
    let modes = modes_that_may_ask(acp, agent, session).await?;
    set_mode_that_asks(acp, agent, session, &modes, Needs::Own { asks: true }, asks).await
}

/// What the agent reports about `session` now, unless an option there turns
/// every question off.
async fn modes_that_may_ask(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<Modes, String> {
    let controls = acp.reported_controls(agent, session.clone()).await;
    let controls = controls.ok().flatten().ok_or_else(unreadable)?;
    let kind = acp.agent_config_id(agent).unwrap_or_default();
    let modes = Modes::read(
        registry_id(&kind),
        controls.modes.as_ref(),
        controls.options.as_ref(),
    );
    match &modes.never_asks {
        Some(option) => Err(never_asks(option)),
        None => Ok(modes),
    }
}

fn unreadable() -> String {
    "the modes of the agent could not be read".to_string()
}

fn never_asks(option: &str) -> String {
    format!("the option {option} turns every question off")
}

/// `will_do` tells for the reach of a mode, `None` when it is not known,
/// whether the session may run in it. Answers the mode when the agent only
/// answers in it.
async fn set_mode_that_asks(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
    modes: &Modes,
    needs: Needs,
    will_do: impl Fn(Option<u8>) -> bool,
) -> Result<Option<String>, String> {
    let no_mode =
        || "this agent has no mode that asks before it acts; use another agent".to_string();
    let decision = decide(modes, None, None, needs, true).map_err(|_| no_mode())?;
    let Some(mode) = decision.mode else {
        // It offers none the host knows, as for a member.
        return (modes.is_empty() || will_do(None))
            .then_some(None)
            .ok_or_else(no_mode);
    };
    if !will_do(modes.reach(&mode)) {
        return Err(no_mode());
    }
    let now = switch(acp, agent, session, modes, &mode, true)
        .await
        .map_err(|_| format!("the agent did not switch to its {mode} mode"))?;
    match option_after_switch(acp, agent, session).await {
        Ok(None) => Ok(rating(&modes.agent, &now)
            .is_some_and(|rating| rating.read_only)
            .then_some(now)),
        Ok(Some(option)) => Err(never_asks(&option)),
        Err(_) => Err(unreadable()),
    }
}

/// The option of `session` that turns every question off now that its mode was
/// set, which an agent may do with the switch.
pub(super) async fn option_after_switch(
    acp: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
) -> Result<Option<String>, String> {
    let controls = acp.reported_controls(agent, session.clone()).await?;
    let options = controls.and_then(|controls| controls.options);
    let option = options.as_ref().and_then(option_that_never_asks);
    Ok(option.map(str::to_string))
}
