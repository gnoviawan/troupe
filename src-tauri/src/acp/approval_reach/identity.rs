//! Agents that are OpenCode under another id: a custom entry that runs
//! `opencode acp`, or one whose agent says that it is OpenCode.

use std::collections::HashSet;
use std::sync::LazyLock;

use parking_lot::RwLock;

use crate::acp::config::AgentConfig;

pub(super) const OPENCODE: &str = "opencode";

#[derive(Default)]
struct Known {
    /// Config ids.
    configs: HashSet<String>,
    /// Running agents.
    live: HashSet<String>,
}

static KNOWN: LazyLock<RwLock<Known>> = LazyLock::new(RwLock::default);

pub(super) fn is_known(id: &str) -> bool {
    !id.is_empty() && KNOWN.read().configs.contains(id)
}

fn learn(config: &AgentConfig) {
    let id = config.config_id.as_deref().unwrap_or_default().trim();
    if id.is_empty() || super::listed_by_id(id) {
        return;
    }
    if KNOWN.write().configs.insert(id.to_string()) {
        log::info!("[acp-opencode] a custom agent entry is OpenCode");
    }
}

/// Note `config` when it launches OpenCode.
pub(crate) fn learn_config(config: &AgentConfig) {
    if crate::acp::vendor::opencode::is_opencode(config) {
        learn(config);
    }
}

/// Note the running agent `agent` when its config or the name it gave itself
/// in `initialize` says that it is OpenCode.
pub(crate) fn learn_agent(agent: &str, config: &AgentConfig, name: Option<&str>) {
    let named = name.is_some_and(|n| n.trim().eq_ignore_ascii_case("opencode"));
    if named || crate::acp::vendor::opencode::is_opencode(config) {
        learn(config);
        KNOWN.write().live.insert(agent.to_string());
    }
}

/// Whether the running agent `agent` is OpenCode.
pub(crate) fn runs_opencode(agent: &str) -> bool {
    KNOWN.read().live.contains(agent)
}

pub(crate) fn forget_agent(agent: &str) {
    KNOWN.write().live.remove(agent);
}
