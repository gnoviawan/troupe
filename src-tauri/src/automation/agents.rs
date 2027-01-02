//! Known agents: the launch config of every agent a client has spawned,
//! keyed by `config_id` (fallback `name`), so the engine can start an agent
//! node without a renderer. Wire views expose only `{ agent_id, name }`;
//! `command`, `args` and `env` never leave the host.
//!
//! A client's spawn carries its project's env, so env is kept per project
//! ([`scoped_env`]) and a launch resolves through
//! [`AgentRegistry::resolve_for`].

use std::collections::BTreeMap;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::acp::atomic_file;
use crate::acp::config::AgentConfig;

mod aliases;
mod scoped_env;

pub use scoped_env::EnvSplit;
use scoped_env::{scope, sorted, unsorted, ScopedEnv};

pub const FILE_NAME: &str = "automation-agents.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct KnownAgent {
    pub agent_id: String,
    pub name: String,
}

#[derive(Serialize, Deserialize)]
struct RegistryFile {
    schema_version: u32,
    agents: BTreeMap<String, AgentConfig>,
    /// Absent in a file an older host wrote. An older host that reads this
    /// file ignores it and finds only each agent's own env in `agents`.
    #[serde(default, skip_serializing_if = "ScopedEnv::is_empty")]
    scoped_env: ScopedEnv,
}

#[derive(Default)]
struct Known {
    agents: BTreeMap<String, AgentConfig>,
    scoped: ScopedEnv,
}

/// The agent's own env in the shared agent configs, which only a client
/// that may spawn can write.
fn stored_env(agent: &str) -> Option<scoped_env::Env> {
    let configs = crate::acp::orchestrator::stored_agent_configs()?;
    configs
        .into_iter()
        .find(|config| config.config_id.as_deref() == Some(agent))
        .map(|config| sorted(&config.env))
}

/// The id an automation's agent node names for `config`.
pub fn agent_key(config: &AgentConfig) -> String {
    match config.config_id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => config.name.clone(),
    }
}

/// The registry file's agents, or `None` when the file could not be read.
/// A missing file is empty. Corrupt bytes are copied aside once and read
/// as `None`; `backed_up` holds the last bytes copied, so reloading the same
/// corrupt file never piles up backups.
fn load(path: &std::path::Path, backed_up: &mut Option<Vec<u8>>) -> Option<Known> {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<RegistryFile>(&bytes) {
            Ok(file) => Some(Known {
                agents: file.agents,
                scoped: file.scoped_env,
            }),
            Err(_) if backed_up.as_deref() == Some(bytes.as_slice()) => None,
            Err(error) => {
                let backup = atomic_file::backup_corrupt(path, &bytes);
                log::warn!(
                    "[Automation] known-agents file is corrupt ({error}); ignored (backup: {})",
                    backup.is_ok()
                );
                if backup.is_ok() {
                    *backed_up = Some(bytes);
                }
                None
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(Known::default()),
        Err(error) => {
            log::warn!("[Automation] known-agents file unreadable: {error}");
            None
        }
    }
}

pub struct AgentRegistry {
    /// `None` keeps the registry in memory only (tests).
    path: Option<PathBuf>,
    agents: Mutex<Known>,
    /// The corrupt bytes last copied aside, so `reload` copies them once.
    backed_up: Mutex<Option<Vec<u8>>>,
    /// Whether `open` read the file (a missing file reads as empty).
    loaded: bool,
}

impl AgentRegistry {
    /// Loads `path`. A missing file is an empty registry; an unreadable one is
    /// copied aside and the registry starts empty, so a corrupt file never
    /// blocks boot.
    pub fn open(path: PathBuf) -> Self {
        let mut backed_up = None;
        let read = load(&path, &mut backed_up);
        let loaded = read.is_some();
        let agents = read.unwrap_or_default();
        agents.agents.values().for_each(crate::acp::approval_reach::learn_config);
        log::info!("[Automation] known agents loaded: {}", agents.agents.len());
        Self {
            path: Some(path),
            agents: Mutex::new(agents),
            backed_up: Mutex::new(backed_up),
            loaded,
        }
    }

    /// Re-read the file, for a reader whose copy another registry on the
    /// same file writes to (the subagent orchestrator reads what the spawn
    /// path records). In-memory registries keep their entries, and a file
    /// that cannot be read keeps the last good copy.
    pub fn reload(&self) {
        let Some(path) = &self.path else {
            return;
        };
        // Read under the cache lock, so an older read never lands after a
        // newer one.
        let mut agents = self.agents.lock();
        if let Some(loaded) = load(path, &mut self.backed_up.lock()) {
            loaded.agents.values().for_each(crate::acp::approval_reach::learn_config);
            *agents = loaded;
        }
    }

    pub fn in_memory() -> Self {
        Self {
            path: None,
            agents: Mutex::new(Known::default()),
            backed_up: Mutex::new(None),
            loaded: true,
        }
    }

    /// Remembers the latest launch config for its agent id, whose env is the
    /// agent's own. Writes only when the config changed.
    pub fn record(&self, config: &AgentConfig) {
        let key = agent_key(config);
        let mut known = self.agents.lock();
        let mut scoped = known.scoped.clone();
        scoped.set_own(&key, sorted(&config.env));
        self.save(&mut known, key, config, scoped);
    }

    /// Remembers the launch config a client spawned in `project_id`. Its env
    /// is used again only in that project. Writes only when something
    /// changed, so a respawn of the same agent costs no IO.
    pub fn record_spawn(&self, config: &AgentConfig, project_id: Option<&str>, split: EnvSplit) {
        let key = agent_key(config);
        let stored = stored_env(&key);
        self.record_spawn_with(config, project_id, split, stored);
    }

    fn record_spawn_with(
        &self,
        config: &AgentConfig,
        project_id: Option<&str>,
        split: EnvSplit,
        stored: Option<scoped_env::Env>,
    ) {
        let key = agent_key(config);
        let mut known = self.agents.lock();
        let mut scoped = known.scoped.clone();
        scoped.learn(
            &key,
            scope(project_id),
            sorted(&config.env),
            split,
            stored.clone(),
        );
        let mut shared = config.clone();
        shared.env = unsorted(scoped.resolve(&key, None, stored));
        self.save(&mut known, key, &shared, scoped);
    }

    fn save(&self, known: &mut Known, key: String, config: &AgentConfig, scoped: ScopedEnv) {
        crate::acp::approval_reach::learn_config(config);
        let unchanged = known.agents.get(&key).is_some_and(|held| {
            serde_json::to_value(held).ok() == serde_json::to_value(config).ok()
        }) && known.scoped.same_content(&scoped);
        if unchanged {
            return;
        }
        known.agents.insert(key.clone(), config.clone());
        known.scoped = scoped;
        let Some(path) = &self.path else {
            return;
        };
        let file = RegistryFile {
            schema_version: SCHEMA_VERSION,
            agents: known.agents.clone(),
            scoped_env: known.scoped.clone(),
        };
        let written = serde_json::to_vec_pretty(&file)
            .map_err(std::io::Error::other)
            .and_then(|bytes| atomic_file::replace_private(path, &bytes));
        match written {
            Ok(()) => log::info!("[Automation] recorded known agent {key:?}"),
            Err(error) => log::warn!("[Automation] could not save known agent {key:?}: {error}"),
        }
    }

    /// The config as saved, to read its identity. Its env may be another
    /// project's in a file an older host wrote: launch with
    /// [`Self::resolve_for`].
    pub fn resolve(&self, agent_id: &str) -> Option<AgentConfig> {
        let known = self.agents.lock();
        let key = aliases::record_key(&known, agent_id, None);
        let config = known.agents.get(&key)?.clone();
        Some(aliases::served(config, &key, agent_id, None))
    }

    /// The config to launch `agent_id` with in `project_id`: the agent's own
    /// env over that project's, and never another project's.
    pub fn resolve_for(&self, agent_id: &str, project_id: Option<&str>) -> Option<AgentConfig> {
        if crate::acp::opencode_launch::is_opencode_config(agent_id) {
            return self.resolve_saved(agent_id, project_id, aliases::saved_for(agent_id).as_ref());
        }
        let stored = stored_env(agent_id);
        self.resolve_with(agent_id, project_id, stored)
    }

    /// [`Self::resolve_for`] for an agent with aliases: the record may sit
    /// under another id, and `saved` gives the current command.
    pub(crate) fn resolve_saved(
        &self,
        agent_id: &str,
        project_id: Option<&str>,
        saved: Option<&AgentConfig>,
    ) -> Option<AgentConfig> {
        let key = aliases::record_key(&self.agents.lock(), agent_id, saved);
        let config = self.resolve_with(&key, project_id, aliases::saved_env(saved))?;
        Some(aliases::served(config, &key, agent_id, saved))
    }

    /// [`Self::resolve_for`] with the agent's own env the caller read.
    pub(crate) fn resolve_in(
        &self,
        agent_id: &str,
        project_id: Option<&str>,
        own: Option<&std::collections::HashMap<String, String>>,
    ) -> Option<AgentConfig> {
        self.resolve_with(agent_id, project_id, own.map(sorted))
    }

    fn resolve_with(
        &self,
        agent_id: &str,
        project_id: Option<&str>,
        stored: Option<scoped_env::Env>,
    ) -> Option<AgentConfig> {
        let known = self.agents.lock();
        let mut config = known.agents.get(agent_id)?.clone();
        if !known.scoped.knows(agent_id) && stored.is_none() && !config.env.is_empty() {
            log::warn!(
                "[Automation] known agent {agent_id:?} was saved without its project; \
                 starting it without its {} env var(s) until a client starts it again",
                config.env.len()
            );
        }
        config.env = unsorted(known.scoped.resolve(agent_id, scope(project_id), stored));
        Some(config)
    }

    /// `config`, whose env is the agent's own, with the env of `project_id`
    /// under it.
    pub fn with_project_env(
        &self,
        mut config: AgentConfig,
        project_id: Option<&str>,
    ) -> AgentConfig {
        let Some(project) = scope(project_id) else {
            return config;
        };
        let key = agent_key(&config);
        let known = self.agents.lock();
        config.env = unsorted(
            known
                .scoped
                .resolve(&key, Some(project), Some(sorted(&config.env))),
        );
        config
    }

    /// Whether `open` read the file, so an empty registry means no agents
    /// rather than an unreadable or corrupt file.
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub fn contains(&self, agent_id: &str) -> bool {
        let known = self.agents.lock();
        let key = aliases::record_key(&known, agent_id, None);
        known.agents.contains_key(&key)
    }

    pub fn list(&self) -> Vec<KnownAgent> {
        self.agents
            .lock()
            .agents
            .iter()
            .map(|(agent_id, config)| KnownAgent {
                agent_id: agent_id.clone(),
                name: config.name.clone(),
            })
            .collect()
    }
}
