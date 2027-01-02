//! The config Troupe gives an OpenCode process in `OPENCODE_CONFIG_CONTENT`.
//! OpenCode applies it above the user's and the project's config, so the
//! rules of an agent defined here come last and win.

use std::path::{Component, Path};

use agent_client_protocol::v1::schema::ToolKind;
use serde_json::{json, Map, Value};

use super::super::ASK_MODE;
use crate::acp::session::{ToolAllowlist, PROTECTED_DIRS, PROTECTED_FILES};

/// The agent of a headless run.
pub(crate) const RUN_MODE: &str = "troupe-run";
/// The agent of a helper session. It has no tools.
pub(crate) const HELPER_MODE: &str = "troupe-helper";

pub(super) const ASK_LABEL: &str = "Ask first";
const ASK_ABOUT: &str = "Asks before it changes files, runs commands or uses apps.";
const ASK_ABOUT_SAVED: &str =
    "Asks before it changes files, runs commands or uses apps. What you always allowed in OpenCode still runs.";

/// Tools that reach outside the session or that OpenCode runs with no check:
/// an `ask` rule would not hold them.
const ESCAPES: [&str; 17] = [
    "subagent",
    "task",
    "execute",
    "opencode_*",
    "automation_*",
    "console_watch_*",
    "machine_*",
    "artifact_*",
    "browser",
    "browser_*",
    "cd",
    "handoff",
    "classify",
    "generate_image",
    "generate_video",
    "request_secret",
    "wait",
];

/// What the asking agent may do unasked, as Claude may in its asking mode.
const HARMLESS: [&str; 12] = [
    "read",
    "grep",
    "glob",
    "question",
    "skill",
    "todowrite",
    "cancel",
    "troupe_plan",
    "troupe_ask_user",
    "troupe_set_session_title",
    "troupe_crew_hand_off",
    "troupe_crew_routine_propose",
];

/// Built-in plugins a headless run goes without. The worktree tools share
/// their permission with `edit`, and a command can change the agent.
const NO_PLUGINS: [&str; 16] = [
    "opencode.tools",
    "opencode.tools.*",
    "opencode.tool.cross-session",
    "opencode.tool.session-interrupt",
    "opencode.tool.session-search",
    "opencode.tool.automation",
    "opencode.tool.subagent",
    "opencode.tool.codemode-agents",
    "opencode.tool.machine",
    "opencode.tool.cd",
    "opencode.tool.artifact",
    "opencode.tool.question",
    "opencode.tool.env-secret",
    "opencode.browser",
    "opencode.config.command",
    "opencode.home-memory",
];

/// Experimental features that widen what tools reach.
const NO_FLAGS: [&str; 13] = [
    "full_codemode",
    "codemode_repl",
    "codemode_agents",
    "machines",
    "home_memory",
    "artifacts",
    "console_watches",
    "mcp_apps",
    "sqlite_fts",
    // Of OpenCode 2.6.
    "codemode_wait",
    "subagent_join",
    "opencode_api",
    "env_secrets",
];

/// `OPENCODE_FLAGS` for a process that must not have those features.
pub(super) fn no_flags() -> String {
    NO_FLAGS.map(|flag| format!("-{flag}")).join(",")
}

/// What a headless run may use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Limits {
    pub tools: ToolAllowlist,
    pub cwd: String,
    /// The MCP servers the host gives the run.
    pub servers: Vec<String>,
}

const KINDS: [ToolKind; 8] = [
    ToolKind::Read,
    ToolKind::Edit,
    ToolKind::Delete,
    ToolKind::Move,
    ToolKind::Search,
    ToolKind::Execute,
    ToolKind::Think,
    ToolKind::Fetch,
];

impl Limits {
    pub(crate) fn wire(&self) -> Value {
        let kinds: Vec<ToolKind> = KINDS
            .into_iter()
            .chain([ToolKind::Other])
            .filter(|kind| self.tools.allows(*kind))
            .collect();
        json!({ "tools": kinds, "cwd": self.cwd, "servers": self.servers })
    }

    pub(super) fn of(wire: &Value) -> Option<Self> {
        let kinds: Vec<ToolKind> = serde_json::from_value(wire.get("tools")?.clone()).ok()?;
        Some(Self {
            tools: ToolAllowlist::new(kinds),
            cwd: wire["cwd"].as_str().unwrap_or_default().to_string(),
            servers: serde_json::from_value(wire["servers"].clone()).unwrap_or_default(),
        })
    }

    /// The servers whose tools the run may call. A name that starts as one of
    /// OpenCode's own tools do is left out.
    pub(super) fn usable_servers(&self) -> Vec<String> {
        if !self.tools.allows(ToolKind::Other) {
            return Vec::new();
        }
        self.servers
            .iter()
            .filter(|name| {
                let prefix = server_prefix(name);
                let own = [
                    "opencode",
                    "automation",
                    "console",
                    "machine",
                    "generate",
                    "external",
                    "artifact",
                    "browser",
                ];
                !name.is_empty()
                    && !name.contains(['*', '?', '{'])
                    && !own.iter().any(|own| prefix.starts_with(own))
            })
            .cloned()
            .collect()
    }
}

/// How OpenCode starts the names of a server's tools.
pub(crate) fn server_prefix(server: &str) -> String {
    let mut prefix: String = server
        .encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(b) if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' => b as char,
            _ => '_',
        })
        .collect();
    prefix.push('_');
    prefix
}

/// What one process is started for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Setup {
    /// Chats and helper sessions.
    Chat,
    /// A crew member's chat, or a sub-agent that asks: no saved approvals, no
    /// timers, no commands of the user's.
    Strict {
        ask_first: bool,
    },
    /// A sub-agent that may do everything.
    Free,
    Headless(Limits),
}

impl Setup {
    pub(super) fn strict(&self) -> bool {
        matches!(self, Self::Strict { .. } | Self::Headless(_))
    }
}

fn rule(action: &str, resource: &str, effect: &str) -> Value {
    json!({ "action": action, "resource": resource, "effect": effect })
}

fn agent(description: &str, permissions: Vec<Value>) -> Value {
    // Every field that decides whether the agent is offered is set, so that
    // config below this one cannot hide it.
    json!({
        "mode": "primary",
        "hidden": false,
        "disabled": false,
        "description": description,
        "permissions": permissions,
    })
}

pub(super) fn ask_rules() -> Vec<Value> {
    let mut rules = vec![rule("*", "*", "ask")];
    rules.extend(HARMLESS.iter().map(|action| rule(action, "*", "allow")));
    rules.push(rule("read", "*.env", "ask"));
    rules.push(rule("read", "*.env.*", "ask"));
    rules.push(rule("read", "*.env.example", "allow"));
    rules.extend(ESCAPES.iter().map(|action| rule(action, "*", "deny")));
    rules
}

pub(super) fn no_tools() -> Vec<Value> {
    vec![rule("*", "*", "deny")]
}

/// Patterns of the paths in `cwd` a headless run may not touch. OpenCode also
/// matches the absolute path, so a pattern that would match `cwd` itself is
/// left to the host's check.
fn protected(cwd: &str) -> Vec<String> {
    let above: Vec<String> = Path::new(cwd)
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let free = |hit: &dyn Fn(&str) -> bool| !above.iter().any(|name| hit(name));
    let mut names: Vec<(String, bool)> = Vec::new();
    for dir in PROTECTED_DIRS {
        names.push((dir.to_string(), free(&|n| n == dir)));
    }
    for file in PROTECTED_FILES {
        names.push((file.to_string(), free(&|n| n == file)));
    }
    names.push((".env*".into(), free(&|n| n.starts_with(".env"))));
    names.push(("*.env".into(), free(&|n| n.ends_with(".env"))));
    names.push(("*.env.*".into(), free(&|n| n.contains(".env."))));
    let mut patterns = vec!["..".to_string(), "../*".to_string()];
    for (name, nested) in names {
        patterns.push(name.clone());
        patterns.push(format!("{name}/*"));
        if nested {
            patterns.push(format!("*/{name}"));
            patterns.push(format!("*/{name}/*"));
        }
    }
    patterns
}

/// Everything is denied but what the allowlist names. File tools ask the
/// host, which follows links and checks where a search looks.
pub(super) fn run_rules(limits: &Limits) -> Vec<Value> {
    let allows = |kind| limits.tools.allows(kind);
    let mut rules = no_tools();
    let servers = limits.usable_servers();
    for server in &servers {
        rules.push(rule(&format!("{}*", server_prefix(server)), "*", "allow"));
    }
    let guarded = protected(&limits.cwd);
    for (kind, action) in [(ToolKind::Read, "read"), (ToolKind::Edit, "edit")] {
        if allows(kind) {
            rules.push(rule(action, "*", "ask"));
            rules.extend(guarded.iter().map(|path| rule(action, path, "deny")));
        }
    }
    if allows(ToolKind::Search) {
        rules.push(rule("grep", "*", "ask"));
        rules.push(rule("glob", "*", "ask"));
    }
    if allows(ToolKind::Execute) {
        // A command reaches any folder anyway.
        rules.push(rule("shell", "*", "allow"));
        rules.push(rule("external_directory", "*", "allow"));
    }
    if allows(ToolKind::Fetch) {
        rules.push(rule("webfetch", "*", "allow"));
        rules.push(rule("websearch", "*", "allow"));
        // OpenCode 2.7 fetches only inside Code Mode.
        rules.push(rule("execute", "*", "allow"));
    }
    rules
}

fn list_mut<'a>(config: &'a mut Map<String, Value>, key: &str) -> &'a mut Vec<Value> {
    let slot = config.entry(key).or_insert_with(|| json!([]));
    if !slot.is_array() {
        *slot = json!([]);
    }
    match slot {
        Value::Array(list) => list,
        _ => unreachable!("just made a list"),
    }
}

fn map_mut<'a>(config: &'a mut Map<String, Value>, key: &str) -> &'a mut Map<String, Value> {
    let slot = config.entry(key).or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    match slot {
        Value::Object(map) => map,
        _ => unreachable!("just made an object"),
    }
}

fn define(config: &mut Map<String, Value>, id: &str, body: Value) {
    for legacy in ["agent", "mode"] {
        if let Some(Value::Object(agents)) = config.get_mut(legacy) {
            agents.remove(id);
        }
    }
    map_mut(config, "agents").insert(id.to_string(), body);
}

fn remove_plugins(config: &mut Map<String, Value>, ids: &[&str]) {
    let plugins = list_mut(config, "plugins");
    plugins.extend(ids.iter().map(|id| json!(format!("-{id}"))));
}

fn strict(config: &mut Map<String, Value>) {
    config.insert("automations".into(), json!(false));
    list_mut(config, "policies").push(rule("experimental.permission.save", "*", "deny"));
    let flags = map_mut(config, "experimental");
    for flag in NO_FLAGS {
        flags.insert(flag.into(), json!(false));
    }
}

/// `base`, the user's own `OPENCODE_CONFIG_CONTENT`, with what `setup` needs.
pub(super) fn build(base: &Map<String, Value>, setup: &Setup) -> Map<String, Value> {
    let mut config = base.clone();
    match setup {
        Setup::Chat => {
            define(&mut config, ASK_MODE, agent(ASK_ABOUT_SAVED, ask_rules()));
            define(&mut config, HELPER_MODE, agent("No tools.", no_tools()));
        }
        Setup::Free => {
            define(&mut config, ASK_MODE, agent(ASK_ABOUT_SAVED, ask_rules()));
        }
        Setup::Strict { ask_first } => {
            strict(&mut config);
            // A command of the user's can move the session to another agent.
            // The worktree tools hide behind `edit`.
            remove_plugins(&mut config, &["opencode.config.command", "opencode.tools"]);
            define(&mut config, ASK_MODE, agent(ASK_ABOUT, ask_rules()));
            if *ask_first {
                config.insert("default_agent".into(), json!(ASK_MODE));
            }
        }
        Setup::Headless(limits) => {
            strict(&mut config);
            config.remove("mcp");
            remove_plugins(&mut config, &NO_PLUGINS);
            let policies = list_mut(&mut config, "policies");
            policies.push(rule("plugin.use", "*", "deny"));
            policies.push(rule("mcp.use", "*", "deny"));
            for server in limits.usable_servers() {
                policies.push(rule("mcp.use", &server, "allow"));
            }
            define(
                &mut config,
                RUN_MODE,
                agent("Automation run.", run_rules(limits)),
            );
            config.insert("default_agent".into(), json!(RUN_MODE));
        }
    }
    config
}
