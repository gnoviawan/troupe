//! Code Mode: the `execute` tool runs a script that calls other tools. What
//! it called arrives in `rawOutput.metadata.toolCalls` when it ends.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use super::super::{list, text};

const MAX_LISTED: usize = 20;
const MAX_NAMES: usize = 3;
const MAX_SUBJECT: usize = 200;

/// One tool a script called.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Inner {
    pub tool: String,
    pub status: String,
    pub input: Value,
}

/// The calls `metadata` lists, without catalog lookups when others ran.
pub(super) fn calls(metadata: &Value) -> Vec<Inner> {
    let all: Vec<Inner> = list(metadata, "toolCalls")
        .iter()
        .filter_map(|call| {
            Some(Inner {
                tool: text(call, "tool")?.to_string(),
                status: text(call, "status").unwrap_or("completed").to_string(),
                input: call.get("input").cloned().unwrap_or_else(|| json!({})),
            })
        })
        .collect();
    if all.iter().all(|call| call.tool == "search") {
        return all;
    }
    all.into_iter().filter(|call| call.tool != "search").collect()
}

/// The tools a script names, in order and once each. A guess for the time
/// the script runs.
pub(in super::super) fn named(code: &str) -> Vec<String> {
    static CALL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[^\w$.])(?:tools((?:\s*\.\s*[A-Za-z_$][\w$]*|\s*\[\s*["'][\w$.-]+["']\s*\])+)|\b(fetch))\s*\("#)
            .expect("valid pattern")
    });
    let mut out: Vec<String> = Vec::new();
    for found in CALL.captures_iter(code) {
        let name = match found.get(1) {
            Some(path) => path
                .as_str()
                .split(['.', '[', ']', '"', '\''])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("."),
            None => "fetch".to_string(),
        };
        if !out.contains(&name) {
            out.push(name);
        }
        if out.len() == MAX_LISTED {
            break;
        }
    }
    out
}

pub(super) fn distinct(calls: &[Inner]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for call in calls {
        if !out.contains(&call.tool) {
            out.push(call.tool.clone());
        }
    }
    out
}

fn ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Namespaces of OpenCode's own tools.
fn builtin(namespace: &str) -> bool {
    matches!(namespace, "opencode" | "browser" | "Bun")
}

/// `server.tool` as `mcp__server__tool`, the form every recognizer reads.
pub(super) fn mcp_title(tool: &str) -> Option<String> {
    let (server, name) = tool.split_once('.')?;
    (ident(server) && ident(name) && !builtin(server) && !server.ends_with('_') && !name.starts_with('_'))
        .then(|| format!("mcp__{server}__{name}"))
}

pub(super) fn troupe(tool: &str) -> Option<&str> {
    tool.strip_prefix("troupe.").filter(|name| ident(name))
}

/// The part of a Troupe tool's input its row shows.
pub(super) fn shown_input(tool: &str, input: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    for key in ["question", "title", "agent", "action"] {
        if let Some(value) = text(input, key) {
            out.insert(key.into(), json!(short(value)));
        }
    }
    if tool == "subagent_task_create" {
        let tasks: Vec<Value> = list(input, "tasks")
            .iter()
            .take(MAX_LISTED)
            .filter_map(|task| Some(json!({ "title": short(text(task, "title")?) })))
            .collect();
        out.insert("tasks".into(), Value::Array(tasks));
    }
    out
}

/// `text` on one line and short enough for a title.
pub(in super::super) fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(MAX_SUBJECT) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

/// "a, b, c and 2 more".
pub(in super::super) fn names(tools: &[String]) -> String {
    let shown = tools.iter().take(MAX_NAMES).cloned().collect::<Vec<_>>().join(", ");
    match tools.len().saturating_sub(MAX_NAMES) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

pub(super) fn listed(calls: &[Inner]) -> Value {
    calls
        .iter()
        .take(MAX_LISTED)
        .map(|call| json!({ "tool": short(&call.tool), "status": call.status }))
        .collect()
}

/// Whether a script that called `tool` is one call of it. Several calls of
/// `plan` still make one plan; of any other tool they are several.
pub(super) fn single(calls: &[Inner]) -> Option<&Inner> {
    let last = calls.last()?;
    (calls.len() == 1 || calls.iter().all(|call| call.tool == "troupe.plan")).then_some(last)
}

/// The JSON object a script returned, also when logs follow it.
pub(super) fn returned(output: &str) -> Option<Value> {
    let output = output.trim();
    if !output.starts_with('{') {
        return None;
    }
    serde_json::Deserializer::from_str(output).into_iter::<Value>().next()?.ok()
}
