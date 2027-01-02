//! The host's own MCP server under another name.
//!
//! Codex skips a server of the client when its own config defines one of that
//! name. The setup prompt for Troupe's external MCP server once suggested
//! `troupe`, the name of the host's server, so some configs define it. Such a
//! session gets the host's server under an alias, and what Codex reports of it
//! is named `troupe` again.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::super::{list, text};

pub(super) const HOST: &str = "troupe";
const ALIAS: &str = "troupe_host";
/// What the user's own `troupe` server is called beside the host's, so that
/// its calls are not read as the host's.
const USERS: &str = "troupe-config";
const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

/// Where a launch's Codex config comes from.
#[derive(Default)]
pub(super) struct Configs {
    pub home: Option<PathBuf>,
    /// Servers `CODEX_CONFIG` defines.
    pub defined: Vec<String>,
    /// `DISABLE_MCP_CONFIG_FILTERING`: Codex skips no server.
    pub unfiltered: bool,
}

/// The names one session's servers go by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Names {
    /// The alias the host's server has in this session.
    active: Option<String>,
    /// Names the user's servers have.
    taken: BTreeSet<String>,
}

fn is_alias(name: &str) -> bool {
    match name.strip_prefix(ALIAS) {
        Some("") => true,
        Some(rest) => rest
            .strip_prefix('_')
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
        None => false,
    }
}

fn free(base: &str, taken: &BTreeSet<String>) -> String {
    let mut name = base.to_string();
    let mut n = 1;
    while taken.contains(&name) {
        n += 1;
        name = format!("{base}_{n}");
    }
    name
}

fn is_host(server: &Value) -> bool {
    text(server, "name") == Some(HOST)
        && list(server, "args")
            .iter()
            .any(|arg| arg == crate::acp::host_mcp::CHILD_ARG)
}

impl Configs {
    /// Give the host's server of a session request an alias when the config
    /// takes its name.
    pub(super) fn open(&self, params: &mut Value) -> Names {
        let mut taken: BTreeSet<String> = self.defined.iter().cloned().collect();
        if let Some(home) = &self.home {
            taken.extend(servers_in(&home.join("config.toml")));
        }
        if let Some(cwd) = text(params, "cwd") {
            for dir in project_dirs(Path::new(cwd)) {
                taken.extend(servers_in(&dir.join(".codex").join("config.toml")));
            }
        }
        let conflict = taken.contains(HOST) && !self.unfiltered;
        let servers = list(params, "mcpServers");
        taken.extend(
            servers
                .iter()
                .filter(|server| !is_host(server))
                .filter_map(|server| text(server, "name"))
                .map(|name| name.replace(char::is_whitespace, "_")),
        );
        let mut names = Names {
            active: None,
            taken,
        };
        if !conflict || !servers.iter().any(is_host) {
            return names;
        }
        let alias = free(ALIAS, &names.taken);
        for server in params["mcpServers"].as_array_mut().into_iter().flatten() {
            if is_host(server) {
                server["name"] = json!(alias);
            }
        }
        log::info!(
            "[acp-vendor] the Codex config defines an MCP server named {HOST}; the host's server goes as {alias}"
        );
        names.active = Some(alias);
        if let Some(system) = params.get_mut("systemPrompt") {
            names.outgoing(system, "content");
        }
        names
    }
}

/// `cwd` and the folders above it up to the root of its repository.
fn project_dirs(cwd: &Path) -> Vec<&Path> {
    if !cwd.is_absolute() {
        return Vec::new();
    }
    let dirs: Vec<&Path> = cwd.ancestors().collect();
    match dirs.iter().position(|dir| dir.join(".git").exists()) {
        Some(root) => dirs[..=root].to_vec(),
        None => vec![cwd],
    }
}

fn servers_in(file: &Path) -> Vec<String> {
    let Ok(meta) = std::fs::metadata(file) else {
        return Vec::new();
    };
    if !meta.is_file() || meta.len() > MAX_CONFIG_BYTES {
        return Vec::new();
    }
    let Ok(body) = std::fs::read_to_string(file) else {
        log::warn!("[acp-vendor] could not read a Codex config.toml");
        return Vec::new();
    };
    super::toml::names_in(&body, "mcp_servers")
}

fn contract(name: &str) -> String {
    format!("Troupe gives you an MCP server named `{name}`.")
}

fn pill(name: &str) -> String {
    format!(" from the {name} MCP server)")
}

fn told(words: &str, from: &str, to: &str) -> String {
    words
        .replace(&contract(from), &contract(to))
        .replace(&pill(from), &pill(to))
}

fn edit(value: &mut Value, change: impl FnOnce(&str) -> String) {
    if let Some(words) = value.as_str() {
        let changed = change(words);
        if changed != words {
            *value = json!(changed);
        }
    }
}

fn edit_at(value: &mut Value, pointer: &str, change: impl FnOnce(&str) -> String) {
    if let Some(value) = value.pointer_mut(pointer) {
        edit(value, change);
    }
}

fn edit_content(call: &mut Value, change: impl Fn(&str) -> String) {
    let items = call.get_mut("content").and_then(Value::as_array_mut);
    for item in items.into_iter().flatten() {
        edit_at(item, "/content/text", &change);
    }
}

impl Names {
    /// Whether `name` is an alias of the host's server. History can hold one
    /// after the conflict is gone.
    fn ours(&self, name: &str) -> bool {
        is_alias(name) && !self.taken.contains(name)
    }

    fn shown(&self, name: &str) -> Option<String> {
        if self.ours(name) {
            Some(HOST.to_string())
        } else if name == HOST && self.active.is_some() {
            Some(free(USERS, &self.taken))
        } else {
            None
        }
    }

    fn rename(&self, value: &mut Value, pointer: &str) {
        edit_at(value, pointer, |name| {
            self.shown(name).unwrap_or_else(|| name.to_string())
        });
    }

    /// Name the alias in what Troupe tells the agent.
    pub(super) fn outgoing(&self, params: &mut Value, key: &str) {
        let Some(alias) = &self.active else {
            return;
        };
        let blocks = params.get_mut(key).and_then(Value::as_array_mut);
        for block in blocks.into_iter().flatten() {
            if text(block, "type") == Some("text") {
                edit_at(block, "/text", |words| told(words, HOST, alias));
            }
        }
    }

    /// The reverse, for a replayed user message.
    pub(super) fn replayed(&self, update: &mut Value) {
        edit_at(update, "/content/text", |words| {
            if !words.contains(ALIAS) {
                return words.to_string();
            }
            let mut out = words.to_string();
            for (at, _) in words.match_indices(ALIAS) {
                let rest = &words[at..];
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(rest.len());
                let name = &rest[..end];
                if self.ours(name) {
                    out = told(&out, name, HOST);
                }
            }
            out
        });
    }

    /// Name the servers of a tool call as the host knows them.
    pub(super) fn call(&self, call: &mut Value, mcp: bool) {
        let id = text(call, "toolCallId").unwrap_or_default().to_string();
        if call["rawInput"].get("serverName").is_some() {
            // An elicitation Codex asks as a permission request.
            self.rename(call, "/rawInput/serverName");
        } else if mcp {
            self.mcp_call(call);
        } else if id.starts_with("mcp_startup.") {
            let Some((from, to)) = text(call, "title")
                .and_then(|t| t.strip_prefix("mcp__")?.strip_suffix("__startup"))
                .and_then(|from| Some((from.to_string(), self.shown(from)?)))
            else {
                return;
            };
            call["title"] = json!(format!("mcp__{to}__startup"));
            edit_content(call, |words| {
                words.replace(&format!("`{from}`"), &format!("`{to}`"))
            });
        } else if id.starts_with("guardian_assessment:") {
            for key in ["rawInput", "rawOutput"] {
                let pointer = format!("/{key}/action/server");
                let Some((from, to)) = call
                    .pointer(&pointer)
                    .and_then(Value::as_str)
                    .and_then(|from| Some((from.to_string(), self.shown(from)?)))
                else {
                    continue;
                };
                self.rename(call, &pointer);
                edit_content(call, |words| {
                    words
                        .lines()
                        .map(|line| match line.strip_suffix(&format!(" on {from}")) {
                            Some(head) if head.starts_with("Action: MCP ") => {
                                format!("{head} on {to}")
                            }
                            _ => line.to_string(),
                        })
                        .collect::<Vec<_>>()
                        .join("\n")
                });
            }
        }
    }

    fn mcp_call(&self, call: &mut Value) {
        let input = &call["rawInput"];
        if let (Some(from), Some(tool)) = (text(input, "server"), text(input, "tool")) {
            if let Some(to) = self.shown(from) {
                let (from, tool) = (from.to_string(), tool.to_string());
                edit_at(call, "/title", |title| {
                    if title == format!("{from}: {tool}") {
                        format!("{to}: {tool}")
                    } else if title == format!("mcp.{from}.{tool}") {
                        format!("mcp.{to}.{tool}")
                    } else {
                        title.to_string()
                    }
                });
                call["rawInput"]["server"] = json!(to);
            }
        }
        // "tool call failed for `server/tool`"
        edit_at(call, "/rawOutput/error/message", |message| {
            const LEAD: &str = "tool call failed for `";
            let Some((head, rest)) = message.split_once(LEAD) else {
                return message.to_string();
            };
            match rest
                .split_once('/')
                .and_then(|(from, tail)| Some((self.shown(from)?, tail)))
            {
                Some((to, tail)) => format!("{head}{LEAD}{to}/{tail}"),
                None => message.to_string(),
            }
        });
    }

    /// The list of servers `/mcp` answers with.
    pub(super) fn listing(&self, update: &mut Value) {
        edit_at(update, "/content/text", |words| {
            if !words.starts_with("**MCP servers:**") {
                return words.to_string();
            }
            words
                .split('\n')
                .map(|line| {
                    line.strip_prefix("- `")
                        .and_then(|rest| rest.split_once('`'))
                        .and_then(|(from, tail)| Some(format!("- `{}`{tail}", self.shown(from)?)))
                        .unwrap_or_else(|| line.to_string())
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
    }
}

#[cfg(test)]
#[path = "codex_alias_tests.rs"]
mod tests;
