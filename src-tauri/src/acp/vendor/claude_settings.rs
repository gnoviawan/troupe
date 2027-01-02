//! Whether the Claude settings of a folder make Claude Code run commands or
//! send its traffic elsewhere.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// Settings that name a command, approve MCP servers or redirect a sign-in.
const RISKY: [&str; 11] = [
    "hooks",
    "awsCredentialExport",
    "enableAllProjectMcpServers",
    "enabledMcpjsonServers",
    "statusLine",
    "subagentStatusLine",
    "fileSuggestion",
    "processWrapper",
    "forceLoginGatewayUrl",
    "httpHookAllowedEnvVars",
    "sshHostCommands",
];

/// Environment variables that only tune limits and switches. Any other one
/// counts as risky: `ANTHROPIC_BASE_URL`, `NODE_OPTIONS`, `PATH`, a proxy.
const HARMLESS_ENV: [&str; 22] = [
    "BASH_DEFAULT_TIMEOUT_MS",
    "BASH_MAX_TIMEOUT_MS",
    "BASH_MAX_OUTPUT_LENGTH",
    "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE",
    "CLAUDE_BASH_MAINTAIN_PROJECT_WORKING_DIR",
    "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
    "CLAUDE_CODE_EFFORT_LEVEL",
    "CLAUDE_CODE_ENABLE_TASKS",
    "CLAUDE_CODE_ENABLE_TELEMETRY",
    "CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "DISABLE_AUTOUPDATER",
    "DISABLE_COST_WARNINGS",
    "DISABLE_ERROR_REPORTING",
    "DISABLE_NON_ESSENTIAL_MODEL_CALLS",
    "DISABLE_TELEMETRY",
    "ENABLE_TOOL_SEARCH",
    "MAX_MCP_OUTPUT_TOKENS",
    "MAX_THINKING_TOKENS",
    "MCP_TIMEOUT",
];

fn set(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
        Value::Number(_) => true,
    }
}

/// The name of the first setting that needs trust.
pub(super) fn risky(settings: &Map<String, Value>) -> Option<&str> {
    settings.iter().find_map(|(key, value)| {
        let found = if key == "env" {
            match value {
                Value::Object(env) => env.keys().any(|name| {
                    !HARMLESS_ENV.contains(&name.as_str()) && name != "MCP_TOOL_TIMEOUT"
                }),
                other => set(other),
            }
        } else {
            (RISKY.contains(&key.as_str())
                || key.ends_with("Helper")
                || key.ends_with("AuthRefresh"))
                && set(value)
        };
        found.then_some(key.as_str())
    })
}

/// The settings files Claude Code reads for a session in `cwd`: both files of
/// the folder, and the local file of its repository's root and of the main
/// checkout of a worktree.
fn files(cwd: &Path) -> Vec<PathBuf> {
    let dir = |root: &Path| root.join(".claude");
    let mut files = vec![
        dir(cwd).join("settings.json"),
        dir(cwd).join("settings.local.json"),
    ];
    let mut also = |root: &Path| {
        let file = dir(root).join("settings.local.json");
        if !files.contains(&file) {
            files.push(file);
        }
    };
    if let Some(top) = cwd.ancestors().find(|dir| dir.join(".git").exists()) {
        also(top);
        if let Some(main) = super::trust::main_checkout(top) {
            also(&main);
        }
    }
    files
}

/// Whether a session in `cwd` would apply settings that need trust.
/// `own` is the user's own settings file, which needs none.
pub(super) fn needs_trust(cwd: &Path, own: Option<&Path>) -> bool {
    files(cwd).iter().any(|file| {
        let Ok(meta) = std::fs::metadata(file) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        if own.is_some_and(|own| std::fs::canonicalize(file).is_ok_and(|file| file == own)) {
            return false;
        }
        let found = read(file);
        if let Some(what) = &found {
            // The name of the setting only, never its value.
            log::info!("[acp-claude] folder settings need trust ({what})");
        }
        found.is_some()
    })
}

fn read(file: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(file)
        .and_then(|f| f.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes));
    if read.is_err() || bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Some("unreadable file".into());
    }
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(settings)) => risky(&settings).map(|key| key.chars().take(40).collect()),
        Ok(_) => None,
        // Claude Code may read what this parser refuses.
        Err(_) => {
            let named = RISKY
                .iter()
                .chain(&["Helper", "AuthRefresh", "\"env\""])
                .any(|key| text.contains(key));
            named.then(|| "malformed file".to_string())
        }
    }
}
