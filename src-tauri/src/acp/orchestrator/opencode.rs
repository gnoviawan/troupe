//! OpenCode sub-agent runs. OpenCode's own modes do not ask, so a run whose
//! profile says "Ask in chat" starts in the asking mode Troupe adds. A mode
//! the user chose for the profile then takes its place.

use crate::acp::approval_reach::{is_mode_id, mode_option_value, runs_opencode};
use crate::acp::config::{AgentConfig, AgentId, SessionId};
use crate::acp::manager::AcpManager;
use crate::acp::orchestrator::profiles::{SubagentApprovals, SubagentProfile};
use crate::acp::vendor::opencode::{safety, ASK_MODE};
use crate::acp::work_turn::WorkTurn;

/// `config` ready to start a run of `profile`. Keep the second value until it
/// started.
pub(super) fn planned(
    mut config: AgentConfig,
    profile: &SubagentProfile,
    work: &WorkTurn,
) -> (AgentConfig, impl Sized) {
    let asks = profile.approvals == SubagentApprovals::Ask || work.asking().is_some();
    let ticket = safety::plan(&mut config, safety::Plan::Run { asks });
    (config, ticket)
}

fn chosen(profile: &SubagentProfile) -> Option<&str> {
    let option = profile.config_options.iter().find(|(id, _)| is_mode_id(id));
    option
        .map(|(_, mode)| mode.as_str())
        .or(profile.mode.as_deref())
        .filter(|mode| !mode.is_empty())
}

async fn now(manager: &AcpManager, agent: &AgentId, session: &SessionId) -> Option<String> {
    let controls = manager
        .reported_controls(agent, session.clone())
        .await
        .ok()??;
    // A switch by `set_mode` updates only the first.
    let mode = controls
        .modes
        .as_ref()
        .and_then(|m| m["currentModeId"].as_str());
    let option = controls.options.as_ref().and_then(mode_option_value);
    mode.or(option).map(str::to_string)
}

/// After the profile was applied: a run that asks is in the mode chosen for
/// it, or else in the asking one.
pub(crate) async fn hold(
    manager: &AcpManager,
    agent: &AgentId,
    session: &SessionId,
    profile: &SubagentProfile,
) -> Result<(), String> {
    if profile.approvals != SubagentApprovals::Ask || !runs_opencode(&agent.0) {
        return Ok(());
    }
    let current = now(manager, agent, session).await;
    if chosen(profile).is_some_and(|mode| mode != ASK_MODE && current.as_deref() == Some(mode)) {
        log::info!("[acp-opencode] sub-agent runs in the mode chosen for its profile");
        return Ok(());
    }
    let refused = |why: &str| {
        log::warn!("[acp-opencode] sub-agent refused: {why}");
        Err(format!(
            "this OpenCode cannot ask before it acts ({why}). Update OpenCode to 2.6 or later, or choose a mode for its sub-agent profile."
        ))
    };
    if !safety::offers_ask(&agent.0) {
        return refused("no asking mode");
    }
    if current.as_deref() == Some(ASK_MODE) {
        return Ok(());
    }
    let set = manager
        .set_mode(agent, session.clone(), ASK_MODE.to_string())
        .await;
    if set.is_err() || now(manager, agent, session).await.as_deref() != Some(ASK_MODE) {
        return refused("the switch to the asking mode failed");
    }
    Ok(())
}
