//! Finding the `pi` that pi-acp needs, and what a Pi session is given: its
//! MCP servers and the trust in its folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::Mutex;
use serde_json::{json, Map, Value};

use super::{list, text, Env};
use crate::acp::catalog::{AcpCatalog, SupportedAcpAgentStatus};
use crate::acp::config::{resolve_runtime_executable, runtime_resolution_path};

/// The oldest Pi that pi-acp supports, and the first with MCP support.
const FLOOR: (u64, u64, u64) = (0, 99, 0);
const KEEP: Duration = Duration::from_secs(300);

type Version = (u64, u64, u64);
type Seen = HashMap<PathBuf, (Option<SystemTime>, Instant, Option<Version>)>;
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Found {
    Usable(PathBuf),
    Old(PathBuf),
    Missing,
}

pub(super) fn version_of(output: &str) -> Option<Version> {
    // Other programs are called `pi` too. This one prints a bare version.
    let word = output.trim().trim_start_matches('v');
    let core = word.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn expand(path: &str, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~/").or(path.strip_prefix("~\\")), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if path == "~" => home.map_or_else(|| PathBuf::from(path), Path::to_path_buf),
        _ => PathBuf::from(path),
    }
}

pub(super) fn agent_dir(env: &Env) -> Option<PathBuf> {
    let home = env.home();
    match env.get("PI_CODING_AGENT_DIR") {
        Some(dir) => Some(expand(&dir, home.as_deref())),
        None => Some(home?.join(".pi").join("agent")),
    }
}

/// `path` with the Node.js that Pi's installer may have put beside it.
pub(super) fn search_path(env: &Env, path: &str) -> String {
    let data = if cfg!(windows) {
        env.get("LOCALAPPDATA").map(PathBuf::from)
    } else {
        env.get("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| Some(env.home()?.join(".local").join("share")))
    };
    let node = data.map(|data| {
        let current = data.join("pi-node").join("current");
        if cfg!(windows) {
            current
        } else {
            current.join("bin")
        }
    });
    let Some(node) = node.filter(|node| node.is_dir()) else {
        return path.to_string();
    };
    let mut dirs: Vec<PathBuf> = std::env::split_paths(path).collect();
    if dirs.contains(&node) {
        return path.to_string();
    }
    dirs.push(node);
    std::env::join_paths(dirs)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path.to_string())
}

fn probe(program: &Path, path: &str, refresh: bool) -> Option<Version> {
    let changed = std::fs::metadata(program).and_then(|m| m.modified()).ok();
    if !refresh {
        if let Some((at, when, version)) = SEEN.lock().as_ref().and_then(|s| s.get(program)) {
            if *at == changed && when.elapsed() < KEEP {
                return *version;
            }
        }
    }
    let version = match crate::acp::antigravity_cli::read_version_on(program, Some(path)) {
        Ok(output) => version_of(&output),
        Err(why) => {
            log::warn!("[acp-pi] could not read the version of an installed pi: {why}");
            None
        }
    };
    SEEN.lock()
        .get_or_insert_with(HashMap::new)
        .insert(program.to_path_buf(), (changed, Instant::now(), version));
    version
}

pub(super) fn find(env: &Env, path: &str, refresh: bool) -> Found {
    let mut candidates = Vec::new();
    if let Some(own) = env.get("PI_ACP_PI_COMMAND") {
        let own = expand(&own, env.home().as_deref());
        let named = own.to_string_lossy().into_owned();
        candidates.extend(if own.components().count() > 1 {
            own.is_file().then_some(own)
        } else {
            resolve_runtime_executable(&named, path)
        });
    } else {
        let mut dirs = vec![path.to_string()];
        dirs.extend(agent_dir(env).map(|d| d.join("bin").to_string_lossy().into_owned()));
        if let Some(home) = env.home() {
            for dir in [".local/bin", ".npm-global/bin", ".bun/bin"] {
                dirs.push(home.join(dir).to_string_lossy().into_owned());
            }
        }
        for dir in dirs {
            if let Some(found) = resolve_runtime_executable("pi", &dir) {
                if !candidates.contains(&found) {
                    candidates.push(found);
                }
            }
        }
    }
    let mut old = None;
    for candidate in candidates {
        match probe(&candidate, path, refresh) {
            Some(version) if version >= FLOOR => return Found::Usable(candidate),
            Some(_) => {
                old.get_or_insert(candidate);
            }
            None => {}
        }
    }
    old.map_or(Found::Missing, Found::Old)
}

/// Before 1.11 Pi's tools drop a leading `@` of a path and replace Unicode
/// spaces in it.
pub(super) fn legacy_paths(program: &Path) -> bool {
    let seen = SEEN.lock();
    let version = seen.as_ref().and_then(|s| s.get(program)).and_then(|s| s.2);
    version.is_none_or(|v| v < (1, 11, 0))
}

/// pi-acp runs through `npx`, but needs a `pi` of its own.
pub(super) async fn apply(catalog: &mut AcpCatalog, refresh: bool) {
    let Some(agent) = catalog
        .agents
        .iter_mut()
        .find(|a| a.id == "pi-acp" && a.status == SupportedAcpAgentStatus::Ready)
    else {
        return;
    };
    let found = tokio::task::spawn_blocking(move || {
        let env = Env::default();
        find(
            &env,
            &search_path(&env, &runtime_resolution_path()),
            refresh,
        )
    })
    .await;
    match found {
        Ok(Found::Usable(_)) => {}
        Ok(other) => {
            log::info!(
                "[acp-pi] pi-acp waits for a Pi install ({})",
                if other == Found::Missing {
                    "missing"
                } else {
                    "too old"
                }
            );
            agent.status = SupportedAcpAgentStatus::ManualInstall;
        }
        Err(_) => log::warn!("[acp-pi] the search for an installed pi failed"),
    }
}

fn read_json(path: &Path) -> Option<Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()
}

pub(super) fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Pi's own rule for what needs trust.
fn needs_trust(cwd: &Path, home: Option<&Path>) -> bool {
    const GATED: [&str; 8] = [
        "settings.json",
        "mcp.json",
        "extensions",
        "skills",
        "prompts",
        "themes",
        "SYSTEM.md",
        "APPEND_SYSTEM.md",
    ];
    if GATED.iter().any(|name| cwd.join(".pi").join(name).exists()) {
        return true;
    }
    let own = home.map(|home| canonical(home).join(".agents").join("skills"));
    cwd.ancestors().any(|dir| {
        let skills = dir.join(".agents").join("skills");
        Some(&skills) != own.as_ref() && skills.exists()
    })
}

fn saved_trust(store: &Value, cwd: &Path) -> Option<bool> {
    let store = store.as_object()?;
    // Without the trailing separator `join("")` leaves.
    let cwd: PathBuf = cwd.components().collect();
    cwd.ancestors().find_map(|dir| {
        let dir = super::plain(dir);
        store
            .iter()
            .find(|(key, _)| **key == dir || (cfg!(windows) && key.eq_ignore_ascii_case(&dir)))
            .and_then(|(_, said)| said.as_bool())
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    /// Pi decides, or there is nothing to decide.
    Settled,
    /// Inherited from the repository of a worktree.
    Inherited(bool),
    /// Nobody said, and Pi would skip the folder's resources.
    Open,
}

pub(super) fn trust(env: &Env, cwd: &Path) -> Trust {
    let Some(dir) = agent_dir(env) else {
        return Trust::Settled;
    };
    let cwd = canonical(cwd);
    if !needs_trust(&cwd, env.home().as_deref()) {
        return Trust::Settled;
    }
    let file = dir.join("trust.json");
    let store = match read_json(&file) {
        Some(store) => store,
        // Pi refuses to start over a broken store; leave that to Pi.
        None if file.exists() => return Trust::Settled,
        None => json!({}),
    };
    if saved_trust(&store, &cwd).is_some() {
        return Trust::Settled;
    }
    let fallback = read_json(&dir.join("settings.json"));
    if matches!(
        fallback
            .as_ref()
            .and_then(|s| text(s, "defaultProjectTrust")),
        Some("always" | "never")
    ) {
        return Trust::Settled;
    }
    match super::trust::main_checkout(&cwd).and_then(|main| saved_trust(&store, &main)) {
        Some(said) => Trust::Inherited(said),
        None => Trust::Open,
    }
}

/// A value Pi takes as written: it expands `$NAME` and runs `!command`.
fn literal(value: &str) -> String {
    let escaped = value.replace('$', "$$");
    match escaped.strip_prefix('!') {
        Some(rest) => format!("$!{rest}"),
        None => escaped,
    }
}

fn pairs(server: &Value, key: &str) -> Map<String, Value> {
    list(server, key)
        .iter()
        .filter_map(|pair| {
            let name = pair["name"].as_str()?;
            Some((name.to_string(), json!(literal(pair["value"].as_str()?))))
        })
        .collect()
}

fn server_name(name: &str) -> String {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if name.is_empty() {
        "mcp".into()
    } else {
        name
    }
}

/// The host tools a chat uses most. The others wait behind `tool_search`.
const DIRECT: [&str; 16] = [
    "set_session_title",
    "plan",
    "ask_user",
    "read_chat",
    "subagent_start",
    "subagent_list_agents",
    "subagent_wait",
    "message_parent",
    "start_chat",
    "browser",
    "automation_guide",
    "comu_guide",
    "read_canvas_guide",
    "read_cards_guide",
    "crew_*",
    "mcp_install",
];

/// The Pi tools for the Claude tools a headless session may use.
pub(super) fn strict_tools(allowed: &Value) -> Vec<&'static str> {
    const TOOLS: [(&str, &[&str]); 5] = [
        ("Read", &["read"]),
        ("Grep", &["grep", "find", "ls"]),
        ("Edit", &["edit"]),
        ("Write", &["write"]),
        ("Bash", &["bash"]),
    ];
    let allowed = allowed.as_array().map_or(&[][..], Vec::as_slice);
    TOOLS
        .iter()
        .filter(|(claude, _)| allowed.iter().any(|a| a == claude))
        .flat_map(|(_, pi)| pi.iter().copied())
        .collect()
}

/// `ask_user` waits for a person. Pi's default is one minute.
const HOST_TIMEOUT_SECS: u64 = 24 * 60 * 60;

pub(super) fn is_host(server: &Value) -> bool {
    list(server, "args")
        .iter()
        .any(|arg| arg == crate::acp::host_mcp::CHILD_ARG)
}

/// ACP `mcpServers` as Pi's `registerMcpServer` takes them. The second value
/// says whether the host's own server is among them.
pub(super) fn servers(env: &Env, cwd: &Path, given: &[Value]) -> (Vec<Value>, bool) {
    // A server in Pi's own files wins over one registered for the session.
    let mut taken: Vec<String> = Vec::new();
    let files = [
        agent_dir(env).map(|dir| dir.join("mcp.json")),
        Some(cwd.join(".pi").join("mcp.json")),
    ];
    for file in files.into_iter().flatten() {
        if let Some(Value::Object(own)) = read_json(&file).map(|mut f| f["mcpServers"].take()) {
            taken.extend(own.keys().map(|k| k.replace('-', "_")));
        }
    }
    let mut out = Vec::new();
    let mut host = false;
    for server in given {
        let own = is_host(server);
        let base = server_name(text(server, "name").unwrap_or("mcp"));
        let mut name = base.clone();
        let mut n = 1;
        while taken.contains(&name.replace('-', "_")) {
            n += 1;
            name = format!("{base}-{n}");
        }
        let mut config = match text(server, "type") {
            None | Some("stdio") if text(server, "command").is_some() => json!({
                "command": server["command"],
                "args": list(server, "args"),
                "env": pairs(server, "env"),
            }),
            Some("http") if text(server, "url").is_some() => json!({
                "url": server["url"],
                "headers": pairs(server, "headers"),
            }),
            _ => {
                log::info!("[acp-pi] left out an MCP server whose transport Pi lacks");
                continue;
            }
        };
        if own {
            let direct: Map<String, Value> = DIRECT
                .iter()
                .map(|tool| (tool.to_string(), json!("direct")))
                .collect();
            config["exposure"] = json!("deferred");
            config["toolExposure"] = Value::Object(direct);
            config["timeout"] = json!(HOST_TIMEOUT_SECS);
            config["description"] = json!(
                "Troupe's tools: plans, questions, sub-agents, chats, automations, browser, desktop apps and canvas."
            );
            host = true;
        }
        taken.push(name.replace('-', "_"));
        out.push(json!({ "name": name, "config": config, "host": own }));
    }
    (out, host)
}
