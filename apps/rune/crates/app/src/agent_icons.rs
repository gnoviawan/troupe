//! Agent identity for the shared `ui::agent_icon` resolver, from stored configs
//! and persisted chat rows.

use rune::El;
use theme::Tokens;
use ui::agent_icon::AgentIconData;

use crate::State;
use crate::composer::AgentConfig;

/// `useAgentTemplateId`/`useAgentIcon` over one stored config.
pub(crate) fn config_data(config: &AgentConfig) -> AgentIconData {
    let text = |key: &str| config.raw.get(key).and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    AgentIconData {
        agent_id: Some(config.id.clone()),
        template_id: text("templateId"),
        name: Some(config.name.clone()),
        icon: text("icon"),
        definition_icon: None,
    }
}

/// The config behind a chat: the live session/index answer, or the namespace
/// its persisted row carried when the chat list landed (`config:<id>`), so a
/// rail row has a logo before its transcript loads.
pub(crate) fn chat_data(s: &State, session_id: &str) -> AgentIconData {
    let config = s
        .chat_config_id(session_id)
        .and_then(|id| s.session.composer.agents.iter().find(|agent| agent.id == id));
    config.map(config_data).unwrap_or_default()
}

/// A profile/provider reference: exact config id first, then the canonical
/// registry id behind it (`agentId` in sub-agent settings).
pub(crate) fn agent_ref_data(s: &State, agent_id: &str, name: Option<&str>) -> AgentIconData {
    // A running agent's id names no config: `selectAgentIdentity` finds the config it was
    // started from, so a native subagent wears its chat's icon rather than `Bot`.
    if let Some(config) = live_config_id(s, agent_id).and_then(|id| s.session.composer.agents.iter().find(|config| config.id == id)) {
        return config_data(config);
    }
    let canonical = model::selector::aliases::canonical_agent_id(agent_id);
    let registry = model::selector::aliases::registry_config_id(canonical);
    let config = s.session.composer.agents.iter().find(|config| {
        config.id == agent_id
            || config.id == registry
            || config.raw.get("templateId").and_then(serde_json::Value::as_str) == Some(canonical)
    });
    config.map(config_data).unwrap_or_else(|| AgentIconData {
        agent_id: Some(agent_id.to_owned()),
        template_id: Some(canonical.to_owned()),
        name: name.map(str::to_owned),
        icon: None,
        definition_icon: None,
    })
}

/// `selectAgentIdentity`: the config a live agent was started from, by its reuse key, else by
/// a chat index row it runs.
pub(crate) fn live_config_id(s: &State, agent_id: &str) -> Option<String> {
    if agent_id.is_empty() {
        return None;
    }
    let acp = &s.session.chat.acp;
    acp.config_to_live_agent
        .iter()
        .find(|(_, live)| live.as_str() == Some(agent_id))
        .and_then(|(key, _)| key.split('\0').next())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            acp.session_index
                .iter()
                .filter(|row| row.get("agentId").and_then(serde_json::Value::as_str) == Some(agent_id))
                .find_map(|row| row.get("agentConfigId").and_then(serde_json::Value::as_str).filter(|id| !id.is_empty()))
                .map(str::to_owned)
        })
}

/// A launcher/chat composer chip's current agent. An armed switch advertises
/// its target (`useComposerAgent`), and a live chat whose config is not loaded
/// still resolves by its running agent id.
pub(crate) fn shown_data(s: &State, host: &crate::composer::Host) -> Option<AgentIconData> {
    if let crate::composer::Host::Chat(session_id) = host {
        if let Some(target) = s.armed_config(session_id) {
            if let Some(config) = s.session.composer.agents.iter().find(|agent| agent.id == target) {
                return Some(config_data(config));
            }
            return Some(AgentIconData { agent_id: Some(target), template_id: None, name: None, icon: None, definition_icon: None });
        }
        if let Some(config) = s.shown_agent(host) {
            return Some(config_data(config));
        }
        let session = s.session.chat.acp.sessions.get(session_id)?;
        return (!session.agent_id.is_empty()).then(|| AgentIconData {
            agent_id: Some(session.agent_id.clone()),
            template_id: None,
            name: None,
            icon: None,
            definition_icon: None,
        });
    }
    s.shown_agent(host).map(config_data)
}

/// Rasterize at 2× once; Rune's mip chain keeps smaller or lower-scale draws crisp.
pub(crate) fn view(s: &State, t: &Tokens, data: &AgentIconData, size: f32) -> El {
    s.agent_icons.view(t, data.input(), size, 2.0, t.colors.foreground.alpha(0.8), t.dark)
}

/// `AgentGlyph`: `view`, ending at `Bot` instead of the letter tile when the agent has no icon.
pub(crate) fn glyph(s: &State, t: &Tokens, data: &AgentIconData, size: f32) -> El {
    s.agent_icons.view_or_bot(t, data.input(), size, 2.0, t.colors.foreground.alpha(0.8), t.dark)
}
