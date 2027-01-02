//! Whether Claude may apply the settings of a folder.
//!
//! Claude Agent ACP runs the hooks and credential helpers of
//! `.claude/settings*.json` without asking. For a folder whose settings do
//! such a thing, a client's new chat is refused until the user trusts the
//! folder (`trust::grant`), and every other session runs without the folder's
//! settings. The host keeps the grants beside its chats.
//!
//! Only a client that can ask (`askFolderTrust` on `create_session`) meets
//! this. A client without the question opens its chats as before, and the
//! host holds back its own sessions only once such a client has used it.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::opencode::safety::Own;
use super::{claude_settings, plain, trust, Env};
use crate::acp::session_persistence::SessionPersistence;

const STORE_FILE: &str = "claude-trusted-folders.json";
const CLAUDE_NAMESPACE: &str = "config:acp-registry:claude-acp";
/// OpenCode shares this flow and keeps decisions of its own.
const OPENCODE_FILE: &str = "opencode-trusted-folders.json";
const OPENCODE_NAMESPACES: [&str; 2] = [
    "config:acp-registry:opencode",
    "config:acp-registry:opencode-v2",
];
const MAX_CONFIG_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    trusted: BTreeSet<String>,
    /// Folders in which a session ran without their settings. The chats that
    /// left there prove no trust.
    withheld: BTreeSet<String>,
    /// A client that can ask for trust has opened a Claude session here.
    asks: bool,
}

/// One writer at a time, and what a host without a store keeps.
static MEMORY: LazyLock<Mutex<Stored>> = LazyLock::new(Mutex::default);
static OPENCODE_MEMORY: LazyLock<Mutex<Stored>> = LazyLock::new(Mutex::default);

/// The trust decisions of the live Claude agents, by agent id.
static AGENTS: LazyLock<Mutex<HashMap<String, Arc<Gate>>>> = LazyLock::new(Mutex::default);

/// Folders refused lately, which a client may now trust.
static REFUSED: LazyLock<Mutex<HashMap<PathBuf, Instant>>> = LazyLock::new(Mutex::default);
const WINDOW: Duration = Duration::from_secs(10 * 60);

pub(super) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn load(file: &Path) -> Stored {
    match std::fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("[acp-claude] the list of trusted folders is unreadable: {error}");
            Stored::default()
        }),
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("[acp-claude] could not read the trusted folders: {error}");
            }
            Stored::default()
        }
    }
}

/// The trust decisions for one Claude agent.
pub(crate) struct Gate {
    store: Option<Arc<SessionPersistence>>,
    namespace: Option<String>,
    home: Option<PathBuf>,
    /// `.claude.json` files that may hold Claude Code's own trust.
    configs: Vec<PathBuf>,
    own_settings: Option<PathBuf>,
    /// Set for an OpenCode agent: the user's own OpenCode config.
    opencode: Option<Own>,
    /// New sessions of clients that cannot ask, by folder.
    unasked: Mutex<HashMap<PathBuf, usize>>,
}

impl Gate {
    pub(super) fn new(
        env: &Env,
        store: Option<Arc<SessionPersistence>>,
        namespace: Option<String>,
    ) -> Self {
        let home = env.home();
        let config = env.get("CLAUDE_CONFIG_DIR").map(PathBuf::from);
        let global = |config: Option<&PathBuf>| match (config, &home) {
            (Some(config), _) => vec![config.join(".claude.json"), config.join(".config.json")],
            (None, Some(home)) => vec![
                home.join(".claude.json"),
                home.join(".claude").join(".config.json"),
            ],
            (None, None) => Vec::new(),
        };
        let mut configs = global(config.as_ref());
        // A linked account keeps a `.claude.json` of its own; the trust the
        // user gave in a terminal is in the host's.
        if config.is_some() {
            let host = Env::default().get("CLAUDE_CONFIG_DIR").map(PathBuf::from);
            configs.extend(global(host.as_ref()));
        }
        configs.dedup();
        let own = config.or_else(|| home.as_ref().map(|home| home.join(".claude")));
        Self {
            store,
            namespace,
            own_settings: own.map(|dir| canonical(&dir.join("settings.json"))),
            opencode: None,
            home: home.map(|home| canonical(&home)),
            configs,
            unasked: Mutex::default(),
        }
    }

    /// The decisions for an OpenCode agent.
    pub(super) fn opencode(
        own: Own,
        store: Option<Arc<SessionPersistence>>,
        namespace: Option<String>,
    ) -> Self {
        Self {
            store,
            namespace,
            home: None,
            configs: Vec::new(),
            own_settings: None,
            opencode: Some(own),
            unasked: Mutex::default(),
        }
    }

    fn tag(&self) -> &'static str {
        if self.opencode.is_some() {
            "[acp-opencode]"
        } else {
            "[acp-claude]"
        }
    }

    fn with_stored<T>(&self, change: bool, act: impl FnOnce(&mut Stored) -> T) -> T {
        let (memory, name) = match self.opencode {
            Some(_) => (&OPENCODE_MEMORY, OPENCODE_FILE),
            None => (&MEMORY, STORE_FILE),
        };
        let mut memory = memory.lock();
        let Some(store) = &self.store else {
            return act(&mut memory);
        };
        let file = store.root().join(name);
        let mut stored = load(&file);
        let result = act(&mut stored);
        if change {
            let written = serde_json::to_vec_pretty(&stored)
                .map_err(std::io::Error::other)
                .and_then(|bytes| crate::acp::atomic_file::replace(&file, &bytes));
            if let Err(error) = written {
                log::warn!("[acp-claude] could not save the trusted folders: {error}");
            }
        }
        result
    }

    fn grant(&self, cwd: &Path) {
        let key = plain(cwd);
        self.with_stored(true, |stored| {
            stored.withheld.remove(&key);
            stored.trusted.insert(key);
        });
        log::info!("{} the user trusted a folder", self.tag());
    }

    /// Whether the settings of `folder` may run or allow something.
    fn needs_trust(&self, folder: &Path) -> bool {
        match &self.opencode {
            Some(own) => super::opencode::safety::needs_trust(folder, own),
            None => claude_settings::needs_trust(folder, self.own_settings.as_deref()),
        }
    }

    /// Whether a session in `cwd` must not apply the folder's settings.
    pub(super) fn untrusted(&self, cwd: &Path) -> bool {
        if !cwd.is_absolute() {
            return false;
        }
        let given = cwd;
        let cwd = canonical(cwd);
        if !self.needs_trust(&cwd) {
            return false;
        }
        if crate::acp::quick_chat::chat_id_of_canonical(&cwd).is_some()
            || crate::crew::is_home(&cwd)
        {
            return false;
        }
        let mut places = vec![cwd.clone()];
        places.extend(trust::main_checkout(&cwd).map(|main| canonical(&main)));
        let stored = self.with_stored(false, |stored| stored.clone());
        if places.iter().any(|p| stored.trusted.contains(&plain(p))) {
            return false;
        }
        if self.claude_trusts(&places, given) {
            log::info!("[acp-claude] Claude Code already trusts this folder");
            return false;
        }
        let open: Vec<&PathBuf> = places
            .iter()
            .filter(|p| !stored.withheld.contains(&plain(p)))
            .collect();
        if self.has_chats(&open) {
            if self.opencode.is_some() {
                log::info!("[acp-opencode] this folder has earlier OpenCode chats");
            } else {
                log::info!("[acp-claude] this folder has earlier Claude chats");
            }
            return false;
        }
        true
    }

    /// From now on this host holds back sessions in untrusted folders.
    pub(crate) fn enforce(&self) {
        if !self.enforced() {
            self.with_stored(true, |stored| stored.asks = true);
            log::info!("{} folder trust is on for this host", self.tag());
        }
    }

    fn enforced(&self) -> bool {
        self.with_stored(false, |stored| stored.asks)
    }

    /// Whether the session about to open in `cwd` goes without its settings.
    pub(super) fn holds_back(&self, cwd: &Path, new: bool) -> bool {
        let folder = canonical(cwd);
        if self.opencode.is_some() && crate::crew::is_home(&folder) {
            // The host opens the chats in the home of a crew member, and nobody
            // is there to ask. Files can come there from anywhere.
            let trusted = |stored: &mut Stored| stored.trusted.contains(&plain(&folder));
            return self.needs_trust(&folder) && !self.with_stored(false, trusted);
        }
        if new && self.unasked.lock().contains_key(&canonical(cwd)) {
            return false;
        }
        self.enforced() && self.untrusted(cwd)
    }

    /// A session in `cwd` runs without the folder's settings.
    pub(super) fn withhold(&self, cwd: &Path) {
        let key = plain(&canonical(cwd));
        if !self.with_stored(false, |stored| stored.withheld.contains(&key)) {
            self.with_stored(true, |stored| stored.withheld.insert(key));
        }
        log::info!(
            "{} session runs without the settings of an untrusted folder",
            self.tag()
        );
    }

    /// Claude Code's own rule: the folder or a parent was accepted in its
    /// trust dialog. The home folder and those above it do not count.
    fn claude_trusts(&self, places: &[PathBuf], given: &Path) -> bool {
        let mut names = BTreeSet::new();
        for place in places.iter().map(PathBuf::as_path).chain([given]) {
            for dir in place.ancestors() {
                if self.home.as_ref().is_some_and(|home| home.starts_with(dir)) {
                    break;
                }
                let name = plain(dir);
                if cfg!(windows) {
                    names.insert(name.replace('\\', "/"));
                }
                names.insert(name);
            }
        }
        self.configs.iter().any(|config| {
            let small = std::fs::metadata(config).is_ok_and(|m| m.len() <= MAX_CONFIG_BYTES);
            let Some(config) = small
                .then(|| std::fs::read(config).ok())
                .flatten()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            else {
                return false;
            };
            let Some(projects) = config.get("projects").and_then(Value::as_object) else {
                return false;
            };
            names.iter().any(|name| {
                projects
                    .get(name)
                    .and_then(|p| p.get("hasTrustDialogAccepted"))
                    == Some(&Value::Bool(true))
            })
        })
    }

    fn has_chats(&self, places: &[&PathBuf]) -> bool {
        let Some(store) = self.store.as_ref().filter(|_| !places.is_empty()) else {
            return false;
        };
        let mut seen = HashMap::new();
        store.list_sessions().into_iter().any(|chat| {
            let namespace = chat.stable_agent_namespace.as_deref();
            let known = match self.opencode {
                Some(_) => namespace.is_some_and(|n| OPENCODE_NAMESPACES.contains(&n)),
                None => namespace == Some(CLAUDE_NAMESPACE),
            };
            let claude = known || (namespace.is_some() && namespace == self.namespace.as_deref());
            claude
                && !chat.discovered
                && *seen.entry(chat.cwd).or_insert_with_key(|cwd| {
                    let cwd = canonical(Path::new(cwd));
                    places.contains(&&cwd)
                })
        })
    }
}

/// Keeps an agent's gate known while its connection lives.
pub(super) struct Registered(String);

impl Registered {
    pub(super) fn new(agent: &str, gate: Arc<Gate>) -> Self {
        AGENTS.lock().insert(agent.to_string(), gate);
        Self(agent.to_string())
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        AGENTS.lock().remove(&self.0);
    }
}

fn gate(agent: &str) -> Option<Arc<Gate>> {
    AGENTS.lock().get(agent).cloned()
}

/// What a client's `create_session` may do.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    Open,
    /// A warm session: it opens without the folder's settings, and the client
    /// must not turn it into a chat.
    HeldBack,
}

/// Decide on a client's `create_session` before it reaches the agent.
/// `granted`: the user just trusted the folder. An error is the refusal the
/// client answers with `trustWorkspace`.
pub(crate) fn admit(
    agent: &str,
    cwd: &str,
    ephemeral: bool,
    promotable: bool,
    granted: bool,
) -> Result<Admission, String> {
    let Some(gate) = gate(agent) else {
        return Ok(Admission::Open);
    };
    let path = Path::new(cwd);
    let key = canonical(path);
    if granted && !ephemeral {
        let refused = REFUSED.lock().remove(&key);
        if refused.is_some_and(|at| at.elapsed() < WINDOW) {
            gate.grant(&key);
        }
    }
    if (ephemeral && !promotable) || !gate.untrusted(path) {
        return Ok(Admission::Open);
    }
    if ephemeral {
        return Ok(Admission::HeldBack);
    }
    log::info!("{} asking for trust in a folder", gate.tag());
    let mut refused = REFUSED.lock();
    refused.retain(|_, at| at.elapsed() < WINDOW);
    refused.insert(key, Instant::now());
    if gate.opencode.is_some() {
        return Err(format!(
            "{}: OpenCode needs your permission to use the config in {}. Start a new OpenCode chat in this folder in Troupe to allow it.",
            trust::REQUIRED,
            plain(path)
        ));
    }
    Err(format!(
            "{}: Claude needs your permission to use the settings in {}. Start a new Claude chat in this folder in Troupe to allow it, or trust the folder once in Claude Code.",
            trust::REQUIRED,
            plain(path)
    ))
}

/// Lets the new sessions of one agent in one folder load its settings while
/// a client that cannot ask for trust opens one there.
pub(crate) struct Unasked(Arc<Gate>, PathBuf);

impl Drop for Unasked {
    fn drop(&mut self) {
        let mut unasked = self.0.unasked.lock();
        if let Some(count) = unasked.get_mut(&self.1) {
            *count -= 1;
            if *count == 0 {
                unasked.remove(&self.1);
            }
        }
    }
}

/// [`admit`] for any client. `asks`: the client can ask the user for trust.
pub(crate) fn admit_client(
    agent: &str,
    cwd: &str,
    ephemeral: bool,
    promotable: bool,
    granted: bool,
    asks: bool,
) -> Result<(Admission, Option<Unasked>), String> {
    let Some(gate) = gate(agent) else {
        return Ok((Admission::Open, None));
    };
    if asks || granted {
        gate.enforce();
        return admit(agent, cwd, ephemeral, promotable, granted).map(|a| (a, None));
    }
    if ephemeral && !promotable {
        return Ok((Admission::Open, None));
    }
    let key = canonical(Path::new(cwd));
    *gate.unasked.lock().entry(key.clone()).or_default() += 1;
    Ok((Admission::Open, Some(Unasked(gate, key))))
}

/// The reply for a held-back session.
pub(crate) fn held_back(outcome: &impl serde::Serialize) -> Value {
    let mut reply = serde_json::to_value(outcome).unwrap_or_default();
    if reply.is_object() {
        reply["folderTrustPending"] = Value::Bool(true);
    }
    reply
}

/// Before an import registers a session in `cwd`: that session is no earlier
/// chat of Troupe's.
pub(crate) fn before_import(agent: &str, cwd: &str) {
    if let Some(gate) = gate(agent) {
        let path = Path::new(cwd);
        if gate.holds_back(path, false) {
            gate.withhold(path);
        }
    }
}

#[cfg(test)]
pub(crate) fn enforce_for_test(agent: &str) {
    gate(agent).unwrap().enforce();
}

#[cfg(test)]
#[path = "claude_trust_tests.rs"]
mod tests;
