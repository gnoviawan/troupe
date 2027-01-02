//! Tool calls. OpenCode names a tool only in `name`, which the driver drops,
//! and reports its result in `rawOutput.metadata`. This stage writes what
//! must last into `title`, `kind` and `status`, since saved history keeps
//! little else, and the rest into `_meta["troupe/opencodeTool"]`.
//!
//! Calls that start a subagent belong to `children`.

use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::{list, object, text, Ctx, Out, Role, Stage, TOOL_META};
use crate::acp::host_mcp::opencode as shared;

#[path = "tools_code.rs"]
pub(super) mod code;
#[path = "tools_diff.rs"]
mod diff;

pub(super) const CHILD_META: &str = "opencode/child-session";
const KEEP_IMAGE: &str = "troupe/keepImage";
/// Shorter images fit the client's usual bound.
const LARGE_IMAGE: usize = 64 * 1024;
const MAX_TRACKED: usize = 1024;
const MAX_SCRIPT: usize = 8 * 1024;
/// The client drops `rawOutput.metadata` past 32 KiB.
const MAX_METADATA: usize = 24 * 1024;

#[derive(Default)]
pub(super) struct Tools {
    /// Open calls by session and id.
    calls: HashMap<(String, String), Call>,
}

#[derive(Default, Clone)]
struct Call {
    name: String,
    input: Value,
    /// `<child title>: ` before the title of a child's call.
    prefix: String,
    /// MCP servers the chat was opened with.
    servers: Vec<String>,
}

pub(super) fn canonical(name: &str) -> String {
    match name.to_lowercase().as_str() {
        "bash" => "shell".into(),
        "task" => "subagent".into(),
        "apply_patch" => "patch".into(),
        other => other.into(),
    }
}

pub(super) fn put_meta(call: &mut Value, meta: Value) {
    object(call, "_meta").insert(TOOL_META.into(), meta);
}

/// The MCP servers the chat of `session` was opened with, as OpenCode names
/// them. The longest first.
pub(super) fn servers(ctx: &Ctx, session: &str) -> Vec<String> {
    let mut out = vec!["troupe".to_string()];
    if let Some(chat) = ctx.chats.get(&ctx.root(session)) {
        for name in list(&chat.open, "mcpServers").iter().filter_map(|s| text(s, "name")) {
            let name: String = name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out.sort_by_key(|name| std::cmp::Reverse(name.len()));
    out
}

/// `server_tool` as `server.tool`.
pub(super) fn direct(name: &str, servers: &[String]) -> Option<String> {
    servers.iter().find_map(|server| {
        let tool = name.strip_prefix(server.as_str())?.strip_prefix('_')?;
        (!tool.is_empty()).then(|| format!("{server}.{tool}"))
    })
}

fn block<'a>(item: &'a Value, kind: &str) -> Option<&'a Value> {
    let block = item.get("content")?;
    (text(item, "type") == Some("content") && text(block, "type") == Some(kind)).then_some(block)
}

fn output(call: &Value) -> String {
    list(call, "content")
        .iter()
        .filter_map(|item| block(item, "text")?["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_diff(item: &Value) -> bool {
    text(item, "type") == Some("diff")
}

/// Trim large diffs and keep large images. Adds to `meta` what was cut.
pub(super) fn lighten(call: &mut Value, meta: &mut Value) {
    if let Some(cut) = diff::trim(call) {
        meta["stat"] = json!({ "added": cut.added, "removed": cut.removed });
    }
    let items = call.get_mut("content").and_then(Value::as_array_mut);
    let mut images = 0;
    for item in items.into_iter().flatten() {
        let Some(len) = block(item, "image").and_then(|b| b["data"].as_str()).map(str::len) else {
            continue;
        };
        images += len;
        if len > LARGE_IMAGE || images > LARGE_IMAGE {
            object(&mut item["content"], "_meta").insert(KEEP_IMAGE.into(), json!(true));
        }
    }
}

/// A row's words: while it runs, once done, what it acted on, and its icon.
struct Label {
    now: &'static str,
    done: &'static str,
    subject: String,
    icon: &'static str,
}

impl Label {
    fn new(now: &'static str, done: &'static str, subject: &str, icon: &'static str) -> Self {
        Self { now, done, subject: code::short(subject), icon }
    }

    fn apply(self, call: &mut Value, meta: &mut Value, prefix: &str) {
        let title = format!("{prefix}{} {}", self.done, self.subject);
        call["title"] = json!(title.trim());
        meta["label"] = json!({ "now": self.now, "done": self.done, "subject": self.subject, "icon": self.icon });
    }
}

/// `create_issue` as "Create issue".
pub(super) fn words(name: &str) -> String {
    let joined = name.split(['_', '-', '.']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let mut chars = joined.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn script(code: &str) -> String {
    if code.len() <= MAX_SCRIPT {
        return code.to_string();
    }
    let mut end = MAX_SCRIPT;
    while !code.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n…", &code[..end])
}

/// Whether a shell command that OpenCode reports as completed failed.
fn shell_failed(metadata: &Value) -> bool {
    text(metadata, "status") != Some("running")
        && (metadata["exit"].as_i64().is_some_and(|exit| exit != 0)
            || text(metadata, "signal").is_some()
            || metadata["timeout"] == true
            || metadata["killed"] == true)
}

/// The line OpenCode puts before the diffs of a finished edit.
fn status_line(line: &str) -> bool {
    let line = line.trim();
    let one = !line.contains('\n');
    (one && line.starts_with("Edited ") && (line.ends_with(" replacement)") || line.ends_with(" replacements)")))
        || (one && (line.starts_with("Created file successfully: ") || line.starts_with("Wrote file successfully: ")))
        || line.starts_with("Success. Updated the following files:")
}

impl Stage for Tools {
    fn host(&mut self, _ctx: &mut Ctx, _out: &mut Out, method: &str, frame: Value) -> Option<Value> {
        if matches!(method, "session/close" | "session/load") {
            if let Some(session) = text(&frame["params"], "sessionId") {
                self.calls.retain(|(owner, _), _| owner != session);
            }
        }
        Some(frame)
    }

    fn update(&mut self, ctx: &mut Ctx, _out: &mut Out, session: &str, mut frame: Value) -> Option<Value> {
        let update = &mut frame["params"]["update"];
        if matches!(text(update, "sessionUpdate"), Some("tool_call" | "tool_call_update")) {
            self.adapt(ctx, session, update);
        }
        Some(frame)
    }
}

impl Tools {
    fn adapt(&mut self, ctx: &Ctx, session: &str, update: &mut Value) { if std::env::var("OC_OFF").is_ok() { return; }
        let Some(id) = text(update, "toolCallId").map(str::to_string) else {
            return;
        };
        let key = (session.to_string(), id);
        let status = text(update, "status").unwrap_or_default().to_string();
        let done = matches!(status.as_str(), "completed" | "failed");
        let mut call = match (self.calls.remove(&key), text(update, "name")) {
            (Some(call), _) => call,
            (None, Some(name)) => {
                let mark = &update["_meta"][CHILD_META];
                let prefix = text(mark, "title")
                    .map(|title| format!("{title}: "))
                    .filter(|prefix| text(update, "title").is_some_and(|t| t.starts_with(prefix.as_str())))
                    .unwrap_or_default();
                Call {
                    name: name.to_string(),
                    input: json!({}),
                    prefix,
                    servers: servers(ctx, session),
                }
            }
            (None, None) => return,
        };
        let tool = canonical(&call.name);
        let reads_input = !matches!(tool.as_str(), "shell" | "read" | "edit" | "write" | "patch" | "subagent");
        if let Some(input) = update.get("rawInput").filter(|input| reads_input && input.is_object()) {
            call.input = input.clone();
        }
        if tool != "subagent" {
            let mut meta = json!({ "name": call.name });
            if ctx.launch.role != Role::Headless {
                let replayed = ctx.chats.get(&ctx.root(session)).is_some_and(|chat| chat.replaying);
                let root = ctx.root(session);
                let seen = (!replayed && done).then(|| shared::seen_by(&ctx.launch.agent_id)).flatten();
                let results = |tool: &str, about: &str| seen.as_ref()?.take(&root, tool, about);
                let fails = ctx.launch.role == Role::Chat;
                call.show(&tool, update, &mut meta, done, fails, &results);
                lighten(update, &mut meta);
                if done {
                    slim(update);
                }
            }
            put_meta(update, meta);
        }
        if !done {
            if self.calls.len() >= MAX_TRACKED {
                self.calls.clear();
            }
            self.calls.insert(key, call);
        }
    }
}

/// Keep `rawOutput.metadata` within what the client holds.
fn slim(update: &mut Value) {
    let Some(metadata) = update.pointer_mut("/rawOutput/metadata").and_then(Value::as_object_mut) else {
        return;
    };
    let size = |m: &Map<String, Value>| serde_json::to_string(m).map_or(0, |s| s.len());
    if !(metadata.contains_key("files") || metadata.contains_key("toolCalls")) || size(metadata) <= MAX_METADATA {
        return;
    }
    for (key, drop) in [("files", &["patch"][..]), ("toolCalls", &["input", "metadata"][..])] {
        for entry in metadata.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(entry) = entry.as_object_mut() {
                for field in drop {
                    entry.remove(*field);
                }
            }
        }
    }
}

impl Call {
    fn title(&self, update: &mut Value, title: &str) {
        update["title"] = json!(format!("{}{title}", self.prefix));
    }

    fn show(
        &self,
        tool: &str,
        update: &mut Value,
        meta: &mut Value,
        done: bool,
        fails: bool,
        results: &dyn Fn(&str, &str) -> Option<Value>,
    ) {
        let input = &self.input;
        let metadata = update["rawOutput"]["metadata"].clone();
        let completed = text(update, "status") == Some("completed");
        match tool {
            "shell" => {
                if completed && shell_failed(&metadata) {
                    if let Some(exit) = metadata["exit"].as_i64() {
                        meta["exit"] = json!(exit);
                    }
                    if fails {
                        update["status"] = json!("failed");
                    }
                }
            }
            "grep" | "glob" => {
                if let Some(pattern) = text(input, "pattern") {
                    self.title(update, &code::short(pattern));
                }
            }
            "websearch" => {
                update["kind"] = json!("search");
                self.title(update, &code::short(text(input, "query").unwrap_or("the web")));
            }
            "webfetch" => {
                if let Some(url) = text(input, "url") {
                    self.title(update, &code::short(url));
                }
            }
            "skill" => {
                let skill = text(&metadata, "name").or_else(|| text(input, "id")).or_else(|| text(input, "name"));
                Label::new("Using skill", "Used skill", skill.unwrap_or_default(), "skill").apply(update, meta, &self.prefix);
            }
            "question" => {
                let asked = list(input, "questions");
                let first = asked.first().and_then(|q| text(q, "question")).unwrap_or("a question");
                let subject = match asked.len() {
                    0 | 1 => first.to_string(),
                    n => format!("{} and {} more", code::short(first), n - 1),
                };
                Label::new("Asking", "Asked", &subject, "question").apply(update, meta, &self.prefix);
            }
            "edit" | "write" | "patch" if completed => {
                let files = list(&metadata, "files").len();
                let diffs = list(update, "content").iter().filter(|item| is_diff(item)).count();
                if diffs > 0 && diffs >= files {
                    if let Some(items) = update["content"].as_array_mut() {
                        items.retain(|item| !block(item, "text").and_then(|b| text(b, "text")).is_some_and(status_line));
                    }
                }
            }
            "execute" => self.execute(update, meta, &metadata, done, fails, results),
            "read" | "edit" | "write" | "patch" | "todowrite" => {}
            _ => {
                let other = matches!(text(update, "kind"), None | Some("other"));
                if !other {
                    return;
                }
                match direct(&self.name, &self.servers) {
                    Some(inner) => {
                        if let Some(title) = code::mcp_title(&inner) {
                            update["title"] = json!(title);
                            if done {
                                if let Some(name) = code::troupe(&inner) {
                                    // A direct call carries its result; drop the copy.
                                    results(name, about(name, input));
                                }
                            }
                        }
                    }
                    None if self.name.contains('_') => {
                        update["title"] = json!(format!("{}{}", self.prefix, words(&self.name)));
                    }
                    None => {}
                }
            }
        }
    }

    fn execute(
        &self,
        update: &mut Value,
        meta: &mut Value,
        metadata: &Value,
        done: bool,
        fails: bool,
        results: &dyn Fn(&str, &str) -> Option<Value>,
    ) {
        let source = text(&self.input, "code").unwrap_or_default();
        if !source.is_empty() {
            meta["script"] = json!(script(source));
        }
        let calls = if done { code::calls(metadata) } else { Vec::new() };
        let failed = metadata["error"] == true;
        if !calls.is_empty() {
            meta["calls"] = code::listed(&calls);
        }
        // Every result is taken, so none reaches a later row.
        let mut kept: Vec<Option<Value>> = calls
            .iter()
            .map(|call| {
                let name = code::troupe(&call.tool).filter(|_| call.status == "completed")?;
                results(name, about(name, &call.input))
            })
            .collect();
        let names = if done { code::distinct(&calls) } else { code::named(source) };
        let one = if done { code::single(&calls).map(|c| c.tool.as_str()) } else { (names.len() == 1).then(|| names[0].as_str()) };
        let inner = code::single(&calls);
        let input = inner.map_or(&Value::Null, |call| &call.input);
        // A sub-agent that started keeps its own card, whatever came after.
        let launched = inner.is_some_and(|c| c.tool == "troupe.subagent_start" && c.status == "completed");
        if fails && failed && !launched && text(update, "status") == Some("completed") {
            update["status"] = json!("failed");
        }
        let Some(one) = one else {
            let subject = if names.is_empty() { "script".to_string() } else { code::names(&names) };
            return Label::new("Running", "Ran", &subject, "execute").apply(update, meta, &self.prefix);
        };
        match one {
            "fetch" => {
                update["kind"] = json!("fetch");
                self.title(update, &code::short(text(input, "url").unwrap_or("a web page")));
            }
            "search" => Label::new("Looking up tools", "Looked up tools", "", "search").apply(update, meta, &self.prefix),
            _ => match (code::mcp_title(one), code::troupe(one)) {
                // The plan shows in the plan panel. A failed one stays a row.
                (Some(_), Some("plan")) if inner.is_some_and(|c| c.status != "completed") => {
                    Label::new("Updating plan", "Update plan", "", "tool").apply(update, meta, &self.prefix);
                }
                (Some(title), Some(name)) => {
                    update["title"] = json!(title);
                    let mut shown = code::shown_input(name, input);
                    if !source.is_empty() {
                        shown.insert("code".into(), json!(script(source)));
                    }
                    update["rawInput"] = Value::Object(shown);
                    let result = kept.pop().flatten().or_else(|| code::returned(&output(update)));
                    if let Some(result) = result.filter(|_| matches!(name, "ask_user" | "subagent_start")) {
                        object(update, "rawOutput").insert("result".into(), result);
                    }
                }
                (Some(title), None) => update["title"] = json!(title),
                _ if one.contains('.') => {
                    let label = words(one.strip_prefix("opencode.").unwrap_or(one));
                    Label::new("", "", &label, "tool").apply(update, meta, &self.prefix);
                }
                _ => Label::new("Running", "Ran", one, "tool").apply(update, meta, &self.prefix),
            },
        }
    }
}

/// What pairs a kept result with its call.
fn about<'a>(tool: &str, input: &'a Value) -> &'a str {
    if tool == "ask_user" {
        input["question"].as_str().unwrap_or_default()
    } else {
        ""
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
