//! Host `/acp/catalog` + stored `acp/agents` projection into [`SupportedEntry`] rows
//! (`resolveSupportedAcpAgents` in `supported-acp-agents.ts`).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::aliases::{REGISTRY_PREFIX, is_legacy_agent_id, legacy_agent_ids, registry_config_id};
use super::tabs::{AgentStatus, StoredConfig, SupportedEntry};

/// The registry id of Pi's adapter, which runs the `pi` CLI the user installed.
pub const PI_AGENT_ID: &str = "pi-acp";

/// How the user installs the CLI that a `manual-install` agent needs, when Troupe knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallGuide {
    pub title: &'static str,
    /// One short line for a row.
    pub detail: &'static str,
    pub text: &'static str,
    /// The shell command `text` gives.
    pub command: &'static str,
    pub link_label: &'static str,
    pub url: &'static str,
}

const PI_GUIDE: InstallGuide = InstallGuide {
    title: "Pi is not installed",
    detail: "Needs Pi 0.99 or later",
    text: "Pi must be installed (version 0.99 or later). Run npm install -g --ignore-scripts @earendil-works/pi-coding-agent in a terminal, or see https://pi.dev. Then check again.",
    command: "npm install -g --ignore-scripts @earendil-works/pi-coding-agent",
    link_label: "Get Pi",
    url: "https://pi.dev",
};

fn guide_for(agent_id: &str) -> Option<&'static InstallGuide> {
    (agent_id == PI_AGENT_ID).then_some(&PI_GUIDE)
}

/// The guide of an entry that waits for the user to install its CLI.
#[must_use]
pub fn install_guide(entry: &SupportedEntry) -> Option<&'static InstallGuide> {
    guide_for(&entry.id).filter(|_| entry.status == AgentStatus::ManualInstall)
}

/// Whether a saved config still needs the CLI the host found missing: the registry's own npx
/// launch with no env of the user's, which could name another `pi`.
fn saved_needs_cli(id: &str, cfg: &StoredConfig, agent: &Value) -> bool {
    guide_for(id).is_some()
        && agent.get("status").and_then(Value::as_str) == Some("manual-install")
        && cfg.id == registry_config_id(id)
        && cfg.command == "npx"
        && cfg.env == env_map(agent.pointer("/distribution/npx/env"))
        && stock_npx_args(&cfg.args, agent.pointer("/distribution/npx"))
}

/// Whether `args` are the registry's npx launch, in any version of its package.
fn stock_npx_args(args: &[String], npx: Option<&Value>) -> bool {
    let Some(npx) = npx else { return false };
    let name = |package: &str| package.rsplit_once('@').filter(|(name, _)| !name.is_empty()).map_or(package, |(name, _)| name).to_owned();
    let [flag, package, rest @ ..] = args else { return false };
    let listed = npx.get("package").and_then(Value::as_str).unwrap_or_default();
    let extra = npx.get("args").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    flag == "-y" && name(package) == name(listed) && rest.iter().map(String::as_str).eq(extra)
}

/// Project the host's `/acp/catalog` response + stored `acp/agents` configs into
/// [`SupportedEntry`] rows (`resolveSupportedAcpAgents` in `supported-acp-agents.ts`).
#[must_use]
pub fn resolve_catalog_entries(
    catalog: Option<&Value>,
    persisted: &[StoredConfig],
) -> Vec<SupportedEntry> {
    let mut persisted_by_key: BTreeMap<String, &StoredConfig> = BTreeMap::new();
    for cfg in persisted {
        if cfg.id.is_empty() {
            continue;
        }
        let key = cfg
            .config_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&cfg.id)
            .to_owned();
        match persisted_by_key.get(&key) {
            None => {
                persisted_by_key.insert(key, cfg);
            }
            Some(existing) => {
                let existing_custom = !existing.id.starts_with(REGISTRY_PREFIX);
                let candidate_custom = !cfg.id.starts_with(REGISTRY_PREFIX);
                if candidate_custom && !existing_custom {
                    persisted_by_key.insert(key, cfg);
                }
            }
        }
    }

    let mut entries = Vec::new();
    let mut seen_config_ids = BTreeSet::new();

    if let Some(catalog) = catalog
        && let Some(agents) = catalog.get("agents").and_then(Value::as_array)
    {
        let host_unavailable = catalog
            .pointer("/host/runtimes/unavailableReason")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let platform = crate::settings::agents::platform_arch(catalog);
        for agent in agents {
            let Some(id) = agent.get("id").and_then(Value::as_str) else {
                continue;
            };
            let agent_name = agent
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_owned();
            let version = agent
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let description = agent
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let reg_id = registry_config_id(id);
            let persisted_cfg = persisted_by_key.get(&reg_id).copied().or_else(|| {
                legacy_agent_ids(id).into_iter().find_map(|alias| {
                    persisted_by_key
                        .get(&registry_config_id(alias))
                        .copied()
                })
            });
            let config_id = persisted_cfg
                .filter(|c| is_legacy_agent_id(&c.id))
                .map_or_else(|| reg_id.clone(), |c| c.id.clone());
            seen_config_ids.insert(config_id.clone());
            seen_config_ids.insert(reg_id.clone());
            if let Some(cfg) = persisted_cfg {
                seen_config_ids.insert(cfg.id.clone());
                if let Some(cid) = &cfg.config_id {
                    seen_config_ids.insert(cid.clone());
                }
            }
            let installed_version = agent
                .pointer("/installed/version")
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(cfg) = persisted_cfg {
                let mut cfg = cfg.clone();
                if is_legacy_agent_id(&cfg.id) {
                    cfg.name = agent_name.clone();
                    cfg.template_id = Some(id.to_owned());
                }
                super::external::follow_install(agent, &mut cfg);
                let guide = guide_for(id).filter(|_| saved_needs_cli(id, &cfg, agent));
                entries.push(SupportedEntry {
                    id: id.to_owned(),
                    config_id,
                    agent_name,
                    version,
                    description,
                    config: Some(cfg),
                    status: if guide.is_some() { AgentStatus::ManualInstall } else { AgentStatus::Ready },
                    installable: false,
                    runtime_launcher: None,
                    unavailable_reason: guide.map(|g| g.text.to_owned()),
                    installed_version,
                    external_version: None,
                });
                if let Some(entry) = entries.last_mut() {
                    super::external::mark(agent, entry);
                }
                continue;
            }

            let status = match agent.get("status").and_then(Value::as_str) {
                Some("ready") => AgentStatus::Ready,
                Some("install-required") => AgentStatus::InstallRequired,
                Some("needs-runtime") => AgentStatus::NeedsRuntime,
                Some("manual-install") => AgentStatus::ManualInstall,
                _ => AgentStatus::Unavailable,
            };
            let standalone = crate::settings::agents::is_standalone_claude(agent);
            let runtime_launcher = agent
                .pointer("/distribution/npx/package")
                .and_then(Value::as_str)
                .map(|_| if standalone { crate::settings::agents::STANDALONE_LAUNCHER } else { "npx" }.to_owned())
                .or_else(|| {
                    agent
                        .pointer("/distribution/uvx/package")
                        .and_then(Value::as_str)
                        .map(|_| "uvx".to_owned())
                });
            let config = if status == AgentStatus::Ready {
                derive_host_config(id, &agent_name, agent, platform.as_deref())
            } else {
                None
            };
            let installable = status == AgentStatus::InstallRequired;
            let unavailable_reason = host_unavailable.clone().or_else(|| match status {
                AgentStatus::Unavailable => {
                    Some("This agent is not available for your platform.".to_owned())
                }
                AgentStatus::NeedsRuntime => Some(
                    if runtime_launcher.as_deref() == Some("uvx") {
                        "Install uv so uvx is available on your PATH."
                    } else {
                        "Install Node.js so npx is available on your PATH."
                    }
                    .to_owned(),
                ),
                AgentStatus::ManualInstall => Some(guide_for(id).map_or_else(
                    || format!("Install {agent_name} from the vendor and ensure it is on your PATH."),
                    |guide| guide.text.to_owned(),
                )),
                _ => None,
            });
            entries.push(SupportedEntry {
                id: id.to_owned(),
                config_id,
                agent_name,
                version,
                description,
                config,
                status,
                installable,
                runtime_launcher,
                unavailable_reason,
                installed_version,
                external_version: None,
            });
            if let Some(entry) = entries.last_mut() {
                super::external::mark(agent, entry);
            }
        }
    }

    // Append custom (non-registry) persisted configs not already projected.
    for cfg in persisted {
        if cfg.id.is_empty() || cfg.id.starts_with(REGISTRY_PREFIX) {
            continue;
        }
        let cid = cfg
            .config_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&cfg.id)
            .to_owned();
        if !seen_config_ids.insert(cid.clone()) {
            continue;
        }
        entries.push(SupportedEntry {
            id: cfg.id.clone(),
            config_id: cid,
            agent_name: cfg.name.clone(),
            version: String::new(),
            description: String::new(),
            config: Some(cfg.clone()),
            status: AgentStatus::Ready,
            installable: false,
            runtime_launcher: None,
            unavailable_reason: None,
            installed_version: None,
            external_version: None,
        });
    }

    entries
}

fn env_map(v: Option<&Value>) -> BTreeMap<String, String> {
    v.and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, val)| val.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn derive_host_config(
    id: &str,
    name: &str,
    agent: &Value,
    platform: Option<&str>,
) -> Option<StoredConfig> {
    let reg_id = registry_config_id(id);
    if let Some(installed) = agent.get("installed").filter(|v| v.is_object())
        && let Some(command) = installed.get("command").and_then(Value::as_str)
    {
        let args: Vec<String> = installed
            .get("args")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let mut env = env_map(installed.get("env"));
        if env.is_empty()
            && !crate::settings::agents::is_managed_npm(id)
            && let Some(plat) = platform
        {
            env = env_map(agent.pointer(&format!("/distribution/binary/{plat}/env")));
        }
        return Some(StoredConfig {
            id: reg_id.clone(),
            config_id: Some(reg_id),
            name: name.to_owned(),
            template_id: Some(id.to_owned()),
            command: command.to_owned(),
            args,
            env,
            allow_terminal: false,
            icon: None,
            raw: Value::Null,
        });
    }
    if let Some(npx) = agent.pointer("/distribution/npx").filter(|v| v.is_object())
        && let Some(pkg) = npx.get("package").and_then(Value::as_str)
    {
        let mut args = vec!["-y".to_owned(), pkg.to_owned()];
        if let Some(extra) = npx.get("args").and_then(Value::as_array) {
            args.extend(extra.iter().filter_map(|v| v.as_str().map(str::to_owned)));
        }
        return Some(StoredConfig {
            id: reg_id.clone(),
            config_id: Some(reg_id),
            name: name.to_owned(),
            template_id: Some(id.to_owned()),
            command: "npx".to_owned(),
            args,
            env: env_map(npx.get("env")),
            allow_terminal: false,
            icon: None,
            raw: Value::Null,
        });
    }
    if let Some(uvx) = agent.pointer("/distribution/uvx").filter(|v| v.is_object())
        && let Some(pkg) = uvx.get("package").and_then(Value::as_str)
    {
        let mut args = vec![pkg.to_owned()];
        if let Some(extra) = uvx.get("args").and_then(Value::as_array) {
            args.extend(extra.iter().filter_map(|v| v.as_str().map(str::to_owned)));
        }
        return Some(StoredConfig {
            id: reg_id.clone(),
            config_id: Some(reg_id),
            name: name.to_owned(),
            template_id: Some(id.to_owned()),
            command: "uvx".to_owned(),
            args,
            env: env_map(uvx.get("env")),
            allow_terminal: false,
            icon: None,
            raw: Value::Null,
        });
    }
    None
}

#[cfg(test)]
#[path = "entries_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "entries_props_tests.rs"]
mod props_tests;
