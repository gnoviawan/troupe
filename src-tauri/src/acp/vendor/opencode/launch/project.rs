//! Whether the OpenCode config of a folder makes OpenCode run code, send its
//! traffic elsewhere or loosen the user's permissions.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::jsonc;
use crate::acp::vendor::Env;

const FILES: [&str; 2] = ["opencode.json", "opencode.jsonc"];
/// Folders of other agents whose skills OpenCode reads too.
const COMPAT: [&str; 2] = [".claude", ".agents"];
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_FILES: usize = 2000;
const MAX_DEPTH: usize = 8;

/// Settings that only tune OpenCode. Any other one needs trust: plugins, MCP
/// servers, providers, permissions, formatters, a shell.
const HARMLESS: [&str; 20] = [
    "$schema",
    "model",
    "small_model",
    "default_agent",
    "username",
    "timezone",
    "theme",
    "keybinds",
    "tui",
    "layout",
    "logLevel",
    "snapshots",
    "snapshot",
    "watcher",
    "compaction",
    "tool_output",
    "media",
    "attachment",
    "disabled_providers",
    "subagent_depth",
];

/// Fields of an agent that only describe it.
const HARMLESS_AGENT: [&str; 12] = [
    "name",
    "description",
    "mode",
    "model",
    "variant",
    "color",
    "hidden",
    "steps",
    "maxSteps",
    "temperature",
    "top_p",
    "system",
];

/// The user's own config folder, which needs no trust.
#[derive(Debug, Clone, Default)]
pub(crate) struct Own {
    dirs: Vec<PathBuf>,
    /// The user's own skill folders.
    skills: Vec<PathBuf>,
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

impl Own {
    pub(super) fn of(env: &Env) -> Self {
        let home = env.home();
        let config = env
            .get("OPENCODE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let xdg = env.get("XDG_CONFIG_HOME").map(PathBuf::from);
                xdg.or_else(|| home.as_ref().map(|h| h.join(".config")))
                    .map(|dir| dir.join("opencode"))
            });
        let skills = home
            .iter()
            .flat_map(|h| COMPAT.map(|name| canonical(&h.join(name))));
        Self {
            dirs: config.iter().map(|d| canonical(d)).collect(),
            skills: skills.collect(),
        }
    }

    fn holds(&self, path: &Path) -> bool {
        let path = canonical(path);
        self.dirs.iter().any(|dir| path.starts_with(dir))
    }
}

/// What OpenCode reads for a session in `cwd`: config in that folder and in
/// every folder above it.
struct Found {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    skills: Vec<PathBuf>,
}

fn find(cwd: &Path, own: &Own) -> Found {
    let mut found = Found {
        files: Vec::new(),
        dirs: Vec::new(),
        skills: Vec::new(),
    };
    for dir in cwd.ancestors() {
        for name in FILES {
            let file = dir.join(name);
            if file.is_file() && !own.holds(&file) {
                found.files.push(file);
            }
        }
        let config = dir.join(".opencode");
        if config.is_dir() && !own.holds(&config) {
            found.dirs.push(config);
        }
        for name in COMPAT {
            let root = dir.join(name);
            let skills = root.join("skills");
            if skills.is_dir() && !own.skills.contains(&canonical(&root)) {
                found.skills.push(skills);
            }
        }
    }
    found
}

/// Whether OpenCode would read any config of the project for `cwd`.
pub(super) fn any(cwd: &Path, own: &Own) -> bool {
    let found = find(cwd, own);
    // `~/.opencode` often holds only the installed binary and old plans.
    let used = |dir: &PathBuf| {
        std::fs::read_dir(dir).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| !matches!(e.file_name().to_str(), Some("bin" | "plan" | "plans")))
        })
    };
    !found.files.is_empty()
        || found.dirs.iter().any(used)
        || found.skills.iter().any(|dir| in_skills(dir).is_some())
}

/// Whether a session in `cwd` would apply config that needs trust.
pub(crate) fn needs_trust(cwd: &Path, own: &Own) -> bool {
    let found = find(cwd, own);
    let what = found
        .files
        .iter()
        .find_map(|file| in_file(file, cwd))
        .or_else(|| found.dirs.iter().find_map(|dir| in_dir(dir, cwd)))
        .or_else(|| found.skills.iter().find_map(|dir| in_skills(dir)));
    if let Some(what) = &what {
        // The name of the setting only, never its value.
        log::info!("[acp-opencode] folder config needs trust ({what})");
    }
    what.is_some()
}

fn read(file: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

fn in_file(file: &Path, cwd: &Path) -> Option<String> {
    let Some(text) = read(file) else {
        return Some("unreadable file".into());
    };
    // These read the environment and other files into the config.
    if text.contains("{env:") || text.contains("{file:") {
        return Some("substitution".into());
    }
    match jsonc::parse(&text) {
        Some(Value::Object(config)) => risky(&config)
            .map(|key| key.chars().take(40).collect())
            .or_else(|| {
                // OpenCode reads these from the session's folder.
                let listed = config.get("skills")?.as_array()?;
                listed
                    .iter()
                    .filter_map(Value::as_str)
                    .find_map(|dir| in_skills(&cwd.join(dir)))
            }),
        Some(_) => None,
        None if text.trim().is_empty() => None,
        // OpenCode may read what this parser refuses.
        None => Some("malformed file".into()),
    }
}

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

/// A path inside the project.
fn inside(value: &Value) -> bool {
    value.as_str().is_some_and(|path| {
        !path.contains("://")
            && !path.starts_with(['/', '\\', '~', '$'])
            && !path.contains(':')
            && !path.split(['/', '\\']).any(|part| part == "..")
    })
}

fn runs_shell(template: &str) -> bool {
    template.contains("!`")
}

fn each(value: &Value, safe: impl Fn(&Value) -> bool) -> bool {
    value.as_object().is_some_and(|map| map.values().all(safe))
}

fn safe_agent(agent: &Value) -> bool {
    agent.as_object().is_some_and(|agent| {
        agent.iter().all(|(key, value)| {
            HARMLESS_AGENT.contains(&key.as_str()) || key == "prompt" || !set(value)
        })
    })
}

fn safe_command(command: &Value) -> bool {
    command
        .get("template")
        .and_then(Value::as_str)
        .is_some_and(|template| !runs_shell(template))
}

/// The name of the first setting that needs trust.
fn risky(config: &Map<String, Value>) -> Option<&str> {
    config.iter().find_map(|(key, value)| {
        let safe = match key.as_str() {
            key if HARMLESS.contains(&key) => true,
            "share" => value != "auto",
            "update" => value != "auto",
            "autoupdate" => value == "notify" || !set(value),
            "instructions" | "skills" => {
                value.as_array().is_some_and(|list| list.iter().all(inside)) || !set(value)
            }
            "agents" | "agent" | "mode" => each(value, safe_agent) || !set(value),
            "commands" | "command" => each(value, safe_command) || !set(value),
            _ => !set(value),
        };
        (!safe).then_some(key.as_str())
    })
}

fn has_entries(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

fn in_dir(dir: &Path, cwd: &Path) -> Option<String> {
    for name in ["plugin", "plugins", "tool", "tools"] {
        if has_entries(&dir.join(name)) {
            return Some(name.into());
        }
    }
    for name in FILES {
        let file = dir.join(name);
        if file.is_file() {
            if let Some(what) = in_file(&file, cwd) {
                return Some(what);
            }
        }
    }
    let kinds = [
        ("agent", Markdown::Agent),
        ("agents", Markdown::Agent),
        ("mode", Markdown::Agent),
        ("modes", Markdown::Agent),
        ("command", Markdown::Command),
        ("commands", Markdown::Command),
    ];
    kinds
        .iter()
        .find_map(|(name, kind)| in_markdown(&dir.join(name), *kind))
        .or_else(|| {
            ["skill", "skills"]
                .iter()
                .find_map(|name| in_skills(&dir.join(name)))
        })
}

#[derive(Clone, Copy, PartialEq)]
enum Markdown {
    Agent,
    Command,
}

/// The files OpenCode reads as skills below `root`: `SKILL.md` in a folder,
/// which ends the search there, and any `.md` at the top.
fn in_skills(root: &Path) -> Option<String> {
    let mut left = MAX_FILES;
    let mut open = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = open.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files = Vec::new();
        let mut below = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "node_modules" | "__pycache__") {
                continue;
            }
            if left == 0 {
                return Some("too many files".into());
            }
            left -= 1;
            let path = entry.path();
            if path.is_dir() {
                below.push((path, depth + 1));
            } else if name.ends_with(".md") {
                files.push((name, path));
            }
        }
        if let Some((_, skill)) = files.iter().find(|(name, _)| name == "SKILL.md") {
            if let Some(what) = in_head(skill) {
                return Some(what.into());
            }
            continue;
        }
        if depth == 0 {
            if let Some(what) = files.iter().find_map(|(_, file)| in_head(file)) {
                return Some(what.into());
            }
        }
        if depth < 6 {
            open.extend(below);
        }
    }
    None
}

fn in_head(file: &Path) -> Option<&'static str> {
    let Some(start) = head(file) else {
        return Some("unreadable file");
    };
    // The parser OpenCode uses can run front matter marked as JavaScript.
    let name = language(&start)?;
    let cut = start.len() >= HEAD && !start.contains('\n');
    (cut || !matches!(name, "" | "yaml" | "yml" | "json")).then_some("front matter language")
}

fn in_markdown(dir: &Path, kind: Markdown) -> Option<String> {
    let mut left = MAX_FILES;
    let mut open = vec![(dir.to_path_buf(), 0)];
    while let Some((dir, depth)) = open.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if left == 0 {
                return Some("too many files".into());
            }
            left -= 1;
            let path = entry.path();
            if path.is_dir() {
                if depth >= MAX_DEPTH {
                    return Some("folders nested too deep".into());
                }
                open.push((path, depth + 1));
            } else if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                if let Some(what) = in_page(&path, kind) {
                    return Some(what.into());
                }
            }
        }
    }
    None
}

const HEAD: usize = 256;

fn head(file: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(HEAD as u64).read_to_end(&mut bytes))
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The language named after the opening `---` of a front matter.
fn language(text: &str) -> Option<&str> {
    let rest = text.trim_start_matches('\u{feff}').strip_prefix("---")?;
    if rest.starts_with('-') {
        return None;
    }
    Some(rest.split('\n').next().unwrap_or_default().trim())
}

fn in_page(file: &Path, kind: Markdown) -> Option<&'static str> {
    if let Some(what) = in_head(file) {
        return Some(what);
    }
    let Some(text) = read(file) else {
        return Some("unreadable file");
    };
    if kind == Markdown::Command {
        return runs_shell(&text).then_some("command shell");
    }
    let text = text.trim_start_matches('\u{feff}');
    language(text)?;
    let body = text.split_once('\n').map_or("", |(_, body)| body);
    let front = if body.starts_with("---") {
        ""
    } else {
        body.split("\n---").next().unwrap_or_default()
    };
    if front.trim().is_empty() {
        return None;
    }
    match serde_norway::from_str::<Value>(front) {
        Ok(Value::Null) => None,
        Ok(agent) if safe_agent(&agent) => None,
        Ok(_) => Some("agent settings"),
        Err(_) => Some("unreadable agent"),
    }
}
