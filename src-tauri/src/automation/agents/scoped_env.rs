//! The env of known agents, kept apart per project.
//!
//! A client merges a project's env under the agent's own env before it
//! spawns, so the env of one spawn belongs to that project only. The host
//! cannot read a project's env from `project-prefs`: that record is per
//! device, and a view-only device may write its own. So the env is learned
//! from the spawns of clients that may spawn, and kept per project.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::acp::session_persistence::UNASSIGNED_PROJECT_ID;

pub(super) type Env = BTreeMap<String, String>;

/// How many projects one agent's records, and the project envs, are kept for.
const MAX_PROJECTS: usize = 256;

/// The two halves of a spawn's env, as a client that sends them apart gives
/// them (`agentEnv` and `projectEnv` of `spawn_agent`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct EnvSplit {
    /// The agent config's own env, `$NAME` references unresolved.
    pub agent: Option<Env>,
    /// The env of the spawn's project.
    pub project: Option<Env>,
}

impl std::fmt::Debug for EnvSplit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvSplit")
            .field("agent", &self.agent.as_ref().map(Env::len))
            .field("project", &self.project.as_ref().map(Env::len))
            .finish()
    }
}

impl EnvSplit {
    /// Read from a `spawn_agent` payload. A malformed half is ignored: it
    /// only helps later host spawns and never fails this one.
    pub fn from_payload(payload: &Value) -> Self {
        let half = |key: &str| {
            let value = payload.get(key).filter(|value| !value.is_null())?;
            let parsed = serde_json::from_value::<Env>(value.clone()).ok();
            if parsed.is_none() {
                log::warn!("[Automation] ignored a malformed {key} of a spawn");
            }
            parsed
        };
        Self {
            agent: half("agentEnv"),
            project: half("projectEnv"),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ScopedEnv {
    #[serde(default)]
    seq: u64,
    /// By agent key. An agent of the registry without an entry here was
    /// saved by an older host, and its env may be any project's.
    #[serde(default)]
    agents: BTreeMap<String, AgentEnv>,
    /// By project id.
    #[serde(default)]
    projects: BTreeMap<String, ProjectEnv>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct AgentEnv {
    /// The agent's own env; `None` while no spawn told it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own: Option<Env>,
    /// The merged env of the agent's last spawn per project.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    projects: BTreeMap<String, Stamped>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stamped {
    seq: u64,
    env: Env,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct ProjectEnv {
    seq: u64,
    /// A client sent it apart. Otherwise it is what a merged env held beyond
    /// the agent's own.
    exact: bool,
    env: Env,
}

/// The project a launch's env belongs to; `None` outside every project.
pub(super) fn scope(project_id: Option<&str>) -> Option<&str> {
    project_id
        .map(str::trim)
        .filter(|id| !id.is_empty() && *id != UNASSIGNED_PROJECT_ID)
}

pub(super) fn sorted(env: &HashMap<String, String>) -> Env {
    env.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

pub(super) fn unsorted(env: Env) -> HashMap<String, String> {
    env.into_iter().collect()
}

/// The value an agent's own `raw` value takes over `project`.
fn resolved<'a>(raw: &'a str, project: &'a Env) -> &'a str {
    match raw.strip_prefix('$') {
        Some(name) => project.get(name).map_or("", String::as_str),
        None => raw,
    }
}

/// `resolveAgentSpawnEnv`: the project's env with the agent's own on top.
pub(super) fn merge(project: &Env, own: &Env) -> Env {
    let mut env: Env = project
        .iter()
        .filter(|(key, _)| !key.trim().is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (key, raw) in own {
        if key.trim().is_empty() {
            continue;
        }
        let value = resolved(raw, project);
        if !value.is_empty() {
            env.insert(key.clone(), value.to_string());
        }
    }
    env
}

/// What `merged` holds beyond the agent's own env. A project value the
/// agent's own env hides stays as `before` had it.
fn infer(merged: &Env, own: &Env, before: Option<&Env>) -> Env {
    let mut env = Env::new();
    for (key, value) in merged {
        match own.get(key).filter(|raw| !raw.is_empty()) {
            None => {
                env.insert(key.clone(), value.clone());
            }
            Some(raw) => {
                if let Some(name) = raw.strip_prefix('$') {
                    env.insert(name.to_string(), value.clone());
                } else if let Some(kept) = before.and_then(|before| before.get(key)) {
                    env.insert(key.clone(), kept.clone());
                }
            }
        }
    }
    env
}

fn evict<T>(map: &mut BTreeMap<String, T>, seq: impl Fn(&T) -> u64) {
    while map.len() > MAX_PROJECTS {
        let Some(oldest) = map
            .iter()
            .min_by_key(|(_, value)| seq(value))
            .map(|(key, _)| key.clone())
        else {
            return;
        };
        map.remove(&oldest);
    }
}

impl ScopedEnv {
    pub(super) fn is_empty(&self) -> bool {
        self.agents.is_empty() && self.projects.is_empty()
    }

    pub(super) fn knows(&self, agent: &str) -> bool {
        self.agents.contains_key(agent)
    }

    fn next(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// `env` is the agent's own, and no project record of it stays.
    pub(super) fn set_own(&mut self, agent: &str, env: Env) {
        self.agents.insert(
            agent.to_string(),
            AgentEnv {
                own: Some(env),
                projects: BTreeMap::new(),
            },
        );
    }

    /// Learn from a client's spawn of `agent` with the merged env `merged`.
    /// `stored` is the agent's own env in the shared agent configs.
    pub(super) fn learn(
        &mut self,
        agent: &str,
        project: Option<&str>,
        merged: Env,
        split: EnvSplit,
        stored: Option<Env>,
    ) {
        let known = self.agents.get(agent).and_then(|entry| entry.own.clone());
        let own = match (split.agent, project) {
            (Some(own), _) => Some(own),
            // No client merges a project's env without naming the project.
            (None, None) => Some(stored.unwrap_or_else(|| merged.clone())),
            (None, Some(_)) => stored.or(known),
        };
        let seq = self.next();
        let entry = self.agents.entry(agent.to_string()).or_default();
        entry.own.clone_from(&own);
        let Some(project) = project else {
            return;
        };
        entry.projects.insert(
            project.to_string(),
            Stamped {
                seq,
                env: merged.clone(),
            },
        );
        evict(&mut entry.projects, |stamped| stamped.seq);
        let learned = match (split.project, &own) {
            (Some(env), _) => Some(ProjectEnv {
                seq,
                exact: true,
                env,
            }),
            (None, Some(own)) => {
                let before = self.projects.get(project).map(|known| &known.env);
                Some(ProjectEnv {
                    seq,
                    exact: false,
                    env: infer(&merged, own, before),
                })
            }
            (None, None) => None,
        };
        if let Some(learned) = learned {
            self.projects.insert(project.to_string(), learned);
            evict(&mut self.projects, |known| known.seq);
        }
    }

    /// The env `agent` gets in `project`. `stored` is the agent's own env in
    /// the shared agent configs.
    pub(super) fn resolve(&self, agent: &str, project: Option<&str>, stored: Option<Env>) -> Env {
        let entry = self.agents.get(agent);
        let own = stored.or_else(|| entry.and_then(|entry| entry.own.clone()));
        let Some(project) = project else {
            return merge(&Env::new(), &own.unwrap_or_default());
        };
        let recorded = entry.and_then(|entry| entry.projects.get(project));
        let learned = self.projects.get(project);
        match (recorded, learned, &own) {
            // A later spawn of another agent told this project's env anew.
            (Some(recorded), Some(learned), Some(own))
                if learned.exact && learned.seq > recorded.seq =>
            {
                merge(&learned.env, own)
            }
            (Some(recorded), _, _) => recorded.env.clone(),
            (None, learned, own) => merge(
                learned.map_or(&Env::new(), |learned| &learned.env),
                own.as_ref().unwrap_or(&Env::new()),
            ),
        }
    }

    /// Whether recording the same spawn again would change nothing.
    pub(super) fn same_content(&self, other: &Self) -> bool {
        fn strip(scoped: &ScopedEnv) -> ScopedEnv {
            let mut out = scoped.clone();
            out.seq = 0;
            for entry in out.agents.values_mut() {
                entry.projects.values_mut().for_each(|s| s.seq = 0);
            }
            out.projects.values_mut().for_each(|s| s.seq = 0);
            out
        }
        strip(self) == strip(other)
    }
}
