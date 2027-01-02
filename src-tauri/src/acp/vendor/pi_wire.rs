//! pi-acp's frames in the shape Troupe reads: prompts, titles, tool calls,
//! notices and errors.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::claude_status::Status;
use super::{list, object, text};
use crate::acp::session_trace::{self, Kind};

/// The commands pi-acp serves itself.
pub(crate) const BUILTIN: [&str; 8] = [
    "compact",
    "autocompact",
    "export",
    "session",
    "name",
    "steering",
    "follow-up",
    "changelog",
];

const GUARD_OPEN: &str = "<<<TERMUL_READ_ONLY_GUARD>>>";
const GUARD_CLOSE: &str = "<<<END_TERMUL_READ_ONLY_GUARD>>>";

pub(super) fn block(words: &str) -> Value {
    json!({ "type": "text", "text": words })
}

fn words(block: &Value) -> Option<&str> {
    (block["type"] == "text").then(|| block["text"].as_str())?
}

pub(super) fn command_of(prompt: &str) -> Option<&str> {
    let name = prompt.trim_start().strip_prefix('/')?;
    let name = name.split(char::is_whitespace).next()?;
    (!name.is_empty()).then_some(name)
}

fn is_builtin(name: &str) -> bool {
    BUILTIN.contains(&name)
}

/// The user's own words in a prompt, without what Troupe put around them.
fn own_words(blocks: &[Value]) -> Option<String> {
    let first = blocks
        .iter()
        .filter_map(words)
        .find(|w| !w.trim().is_empty() && !w.starts_with(GUARD_OPEN))?;
    let first = crate::acp::host_mcp::contract::without_notes(first);
    // Context alone: the host names the chat.
    if first.trim_start().starts_with("<termul-") {
        return None;
    }
    crate::acp::session_persistence::user_prompt_text(&json!({ "content": [block(&first)] }))
}

/// The title pi-acp makes of a prompt.
pub(super) fn pi_title(blocks: &[Value]) -> Option<String> {
    let joined = blocks
        .iter()
        .filter_map(words)
        .collect::<Vec<_>>()
        .join(" ");
    squeezed(&joined)
}

fn squeezed(words: &str) -> Option<String> {
    let flat = words.split_whitespace().collect::<Vec<_>>().join(" ");
    (!flat.is_empty()).then(|| flat.chars().take(80).collect())
}

/// The title Troupe shows for a prompt.
pub(super) fn title(blocks: &[Value]) -> Option<String> {
    squeezed(&own_words(blocks)?)
}

/// A stored title without the framing of older chats. `None` drops it.
pub(super) fn clean_title(title: &str) -> Option<String> {
    let framed = [
        "# Agent Skills",
        "# Conversation handoff",
        GUARD_OPEN,
        "<skill name=",
    ];
    (!framed.iter().any(|f| title.starts_with(f))).then(|| title.to_string())
}

/// What a prompt becomes.
#[derive(Default)]
pub(super) struct Arranged {
    /// The built-in command it runs.
    pub builtin: Option<String>,
    /// Context that waits for the next prompt.
    pub later: Vec<Value>,
}

/// pi-acp joins text blocks with nothing between them and reads a command
/// only at the very start, up to the first space.
pub(super) fn arrange(
    blocks: &mut Vec<Value>,
    commands: &HashSet<String>,
    held: &mut Vec<Value>,
) -> Arranged {
    let mut out = Arranged::default();
    let guarded = blocks
        .first()
        .and_then(words)
        .is_some_and(|w| w.starts_with(GUARD_OPEN) && w.contains(GUARD_CLOSE));
    let lead = usize::from(guarded);
    let command = blocks
        .get(lead)
        .and_then(words)
        .and_then(command_of)
        .map(str::to_string);
    match command {
        Some(name) if is_builtin(&name) => {
            let said = words(&blocks[lead]).unwrap_or_default().trim();
            let rest = said[name.len() + 1..].trim();
            let line = if rest.is_empty() {
                format!("/{name}")
            } else {
                format!("/{name} {rest}")
            };
            blocks.remove(lead);
            out.later = std::mem::replace(blocks, vec![block(&line)]);
            out.later.retain(|b| {
                !words(b).is_some_and(|w| w.starts_with(GUARD_OPEN)) && b["type"] != "image"
            });
            out.builtin = Some(name);
            return out;
        }
        // Pi expands a skill or template only at the start.
        Some(name) if commands.contains(&name) => {
            if let Some(said) = words(&blocks[lead]) {
                blocks[lead]["text"] = json!(said.trim_start());
            }
            if guarded {
                blocks.swap(0, 1);
            }
        }
        _ => {}
    }
    blocks.append(held);
    let mut joined = false;
    for b in blocks.iter_mut() {
        match b["type"].as_str() {
            Some("text") => {
                let said = b["text"].as_str().unwrap_or_default();
                if said.is_empty() {
                    continue;
                }
                if joined && !said.starts_with('\n') {
                    b["text"] = json!(format!("\n\n{said}"));
                }
                joined = true;
            }
            Some("image") => {}
            _ => joined = true,
        }
    }
    out
}

/// pi-acp's thinking levels without their "Thinking: " prefix.
pub(super) fn tidy_options(options: &mut Value) {
    for option in options.as_array_mut().into_iter().flatten() {
        if option["category"] != "thought_level" {
            continue;
        }
        for choice in option["options"].as_array_mut().into_iter().flatten() {
            if let Some(level) = text(choice, "name").and_then(|n| n.strip_prefix("Thinking: ")) {
                let mut chars = level.chars();
                let name: String = chars
                    .next()
                    .into_iter()
                    .flat_map(char::to_uppercase)
                    .chain(chars)
                    .collect();
                choice["name"] = json!(name);
            }
        }
    }
}

pub(super) fn signal(body: Value) -> Value {
    json!({ "sessionUpdate": "session_info_update", "_meta": { session_trace::SIGNAL: body } })
}

fn fresh_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn trace(kind: Kind, title: &str, detail: &str) -> Value {
    let id = session_trace::id(kind, &fresh_id());
    signal(json!({ "trace": session_trace::carrier(&id, title, detail, false, false) }))
}

/// `Retrying (attempt 1/3, waiting 2s)... reason`
fn retry(said: &str) -> Option<Value> {
    if let Some(why) = said.strip_prefix("Retrying...") {
        return Some(json!({ "attempt": 1, "error": { "message": why.trim() } }));
    }
    let rest = said.strip_prefix("Retrying (attempt ")?;
    let (head, why) = rest.split_once("s)...")?;
    let (count, wait) = head.split_once(", waiting ")?;
    let (attempt, max) = count.split_once('/')?;
    let attempt: u64 = attempt.parse().ok()?;
    let wait: i64 = wait.parse().ok()?;
    let why = why.trim();
    let why = if why.is_empty() {
        "Connection error"
    } else {
        why
    };
    let at = chrono::Utc::now() + chrono::Duration::seconds(wait.clamp(0, 3600));
    Some(json!({
        "attempt": attempt,
        "nextRetryAt": at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        "error": { "message": format!("{why} (up to {max} attempts)") },
    }))
}

/// The status of one session.
#[derive(Default)]
pub(super) struct Notices {
    status: Status,
    retrying: bool,
    compacting: Option<String>,
    pub builtin: Option<String>,
}

impl Notices {
    fn clear_retry(&mut self, out: &mut Vec<Value>) {
        if std::mem::take(&mut self.retrying) {
            out.push(json!({ "sessionUpdate": "session_info_update",
                "_meta": { "opencode/retry": null } }));
        }
    }

    fn compaction(&mut self, state: &str, extra: Value, out: &mut Vec<Value>) {
        let id = self.compacting.get_or_insert_with(fresh_id).clone();
        let mut update = json!({ "compactionId": id, "status": state });
        if let Value::Object(extra) = extra {
            for (k, v) in extra {
                update[k] = v;
            }
        }
        self.status.compaction(&update, out);
        if state != "in_progress" {
            self.compacting = None;
        }
    }

    pub(super) fn begin(&mut self, builtin: Option<String>, out: &mut Vec<Value>) {
        self.status.manual = builtin.as_deref() == Some("compact");
        if self.status.manual {
            self.compaction("in_progress", json!({}), out);
        }
        self.builtin = builtin;
    }

    pub(super) fn end(&mut self, error: Option<&str>, out: &mut Vec<Value>) {
        self.clear_retry(out);
        if self.compacting.is_some() {
            match error {
                Some(why) => self.compaction("failed", json!({ "error": why }), out),
                None => self.compaction("cancelled", json!({}), out),
            }
        }
        self.status.turn_over(out);
        self.builtin = None;
    }

    /// Take an agent text chunk that is a status. True when it is used up.
    pub(super) fn take(&mut self, update: &mut Value, out: &mut Vec<Value>) -> bool {
        let Some(said) = update["content"]["text"].as_str().map(str::to_string) else {
            return false;
        };
        if let Some(notify) = update.pointer("/_meta/piAcp/notify") {
            let said = said.trim();
            let (title, detail) = said.split_once('\n').unwrap_or((said, ""));
            let notice = json!({ "title": title, "description": detail,
                "severity": notify["level"] });
            self.status.notice(&notice, out);
            return true;
        }
        if let Some(command) = self.builtin.clone() {
            if command == "compact" && said.starts_with("Compaction completed.") {
                let (head, summary) = said.split_once("\n\n").unwrap_or((&said, ""));
                let before = head
                    .split_once("Tokens before: ")
                    .and_then(|(_, n)| n.trim().parse::<u64>().ok());
                let facts = json!({ "jetbrains": { "air": { "contextCompaction": { "preTokens": before } } } });
                self.compaction(
                    "completed",
                    json!({ "summary": [block(summary)], "_meta": facts }),
                    out,
                );
                return true;
            }
            if command != "changelog" {
                update["content"]["text"] = json!(said.replace('\n', "  \n"));
            }
            return false;
        }
        match said.as_str() {
            "Retry finished, resuming." => self.clear_retry(out),
            "Context nearing limit, running automatic compaction..." => {
                let auto = json!({ "_meta": { "jetbrains": { "air": { "contextCompaction": { "trigger": "auto" } } } } });
                self.compaction("in_progress", auto, out);
            }
            "Automatic compaction finished; context was summarized to continue the session." => {
                self.compaction("completed", json!({}), out);
            }
            "Cleared queued prompts." => out.push(trace(Kind::Info, &said, "")),
            _ if said.starts_with("Queued message (position ") && said.ends_with(").") => {
                out.push(trace(Kind::Info, &said, ""));
            }
            _ if said.starts_with("Starting queued message. (")
                && said.ends_with(" remaining)") => {}
            _ if said.starts_with("Pi ")
                && said.ends_with(" UI request is not supported in ACP yet; cancelling it.") =>
            {
                out.push(trace(Kind::Warning, &said, ""));
            }
            _ => match retry(&said) {
                Some(body) => {
                    self.retrying = true;
                    out.push(json!({ "sessionUpdate": "session_info_update",
                        "_meta": { "opencode/retry": body } }));
                }
                None => {
                    self.clear_retry(out);
                    return false;
                }
            },
        }
        true
    }

    /// `/compact` had nothing to do.
    pub(super) fn nothing_to_compact(&mut self, why: &str, out: &mut Vec<Value>) {
        if self.compacting.is_some() {
            self.compaction("cancelled", json!({}), out);
        }
        out.push(trace(Kind::Info, why, ""));
    }
}

/// The tool calls of one session.
#[derive(Default)]
pub(super) struct Calls {
    names: HashMap<String, String>,
}

fn kind_of(name: &str) -> Option<&'static str> {
    match name {
        "grep" | "find" | "ls" => Some("search"),
        "powershell" => Some("execute"),
        _ => None,
    }
}

/// The agent and task of a Pi subagent extension's call.
fn dispatch(name: &str, input: &Value) -> Option<Value> {
    if !matches!(
        name,
        "subagent" | "subagents" | "delegate" | "Agent" | "Task"
    ) {
        return None;
    }
    let one = |item: &Value| -> Option<(String, String)> {
        let agent = ["agent", "agentName", "subagent_type", "role"]
            .iter()
            .find_map(|k| text(item, k))
            .unwrap_or_default();
        let task = ["task", "prompt", "description"]
            .iter()
            .find_map(|k| text(item, k))?;
        Some((agent.to_string(), task.to_string()))
    };
    let many: Vec<(String, String)> = ["tasks", "chain", "parallel"]
        .iter()
        .flat_map(|k| list(input, k))
        .filter_map(one)
        .collect();
    let (agent, task) = match one(input) {
        Some(found) => found,
        None if !many.is_empty() => (
            many.iter()
                .map(|(a, _)| a.as_str())
                .filter(|a| !a.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            many.iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        None => return None,
    };
    Some(json!({ "agent": agent, "task": task }))
}

impl Calls {
    pub(super) fn rewrite(&mut self, update: &mut Value, cwd: &std::path::Path) {
        let Some(id) = text(update, "toolCallId").map(str::to_string) else {
            return;
        };
        let first = update["sessionUpdate"] == "tool_call";
        if first {
            if self.names.len() > 2048 {
                self.names.clear();
            }
            let title = text(update, "title").unwrap_or_default();
            let name = if update["kind"] == "execute" {
                "bash"
            } else {
                title.split(' ').next().unwrap_or(title)
            };
            self.names.insert(id.clone(), name.to_string());
        }
        let name = self.names.get(&id).cloned().unwrap_or_default();

        if let Some(meta) = update.get_mut("_meta").and_then(Value::as_object_mut) {
            // pi-acp sends each new piece under the key Claude uses for all.
            if let Some(piece) = meta.remove("terminal_output") {
                meta.insert("terminal_output_delta".into(), piece);
            }
            meta.retain(|key, _| !key.starts_with("troupe/") && key != "claudeCode");
        }
        if name == "bash" && update["rawInput"].is_null() {
            if let Some(command) = text(update, "title").filter(|t| *t != "bash") {
                update["rawInput"] = json!({ "command": command });
            }
        }
        if let Some(kind) = kind_of(&name) {
            update["kind"] = json!(kind);
            let input = &update["rawInput"];
            if kind == "execute" {
                if let Some(command) = text(input, "command") {
                    update["title"] = json!(command);
                }
            } else if input.is_object() && list(update, "locations").is_empty() {
                update["locations"] = json!([{ "path": cwd.to_string_lossy() }]);
            }
        }
        if let Some(found) = dispatch(&name, &update["rawInput"]) {
            update["kind"] = json!("think");
            object(update, "_meta").insert("troupe/piSubagent".into(), found);
        }
        for item in update
            .get_mut("content")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if item["type"] == "diff" {
                if let Some(path) = text(item, "path") {
                    let path = std::path::Path::new(path);
                    if path.is_relative() && !cwd.as_os_str().is_empty() {
                        item["path"] = json!(cwd.join(path).to_string_lossy());
                    }
                }
            }
        }
        // A replayed call carries its output twice; the second copy counts.
        if !first {
            show_images(update);
        }
    }
}

fn show_images(update: &mut Value) {
    let blocks = list(&update["rawOutput"], "content");
    if !blocks.iter().any(|b| b["type"] == "image") {
        return;
    }
    let content: Vec<Value> = blocks
        .iter()
        .filter_map(|b| match b["type"].as_str()? {
            "text" => Some(super::text_content(b["text"].as_str()?)),
            "image" => {
                let data = b["data"].as_str()?;
                let mut image =
                    json!({ "type": "image", "data": data, "mimeType": b["mimeType"].as_str()? });
                if data.len() > 64 * 1024 {
                    image["_meta"] = json!({ "troupe/keepImage": true });
                }
                Some(json!({ "type": "content", "content": image }))
            }
            _ => None,
        })
        .collect();
    update["content"] = json!(content);
    if let Some(raw) = update["rawOutput"]["content"].as_array_mut() {
        raw.retain(|b| b["type"] != "image");
    }
}

/// pi-acp's errors in words a person reads.
pub(super) fn tidy_error(error: &mut Value) {
    let message = error["message"].as_str().unwrap_or_default().to_string();
    let data = error["data"].as_str().unwrap_or_default().to_string();
    if error["code"] == -32602 {
        if data.starts_with("Unknown sessionId") {
            *error = json!({ "code": -32002,
                "message": "Pi no longer has this chat's session. It may have been deleted." });
        } else if !data.is_empty() {
            error["message"] = json!(data);
        }
        return;
    }
    if let Some(rest) = message.strip_prefix("Internal error: ") {
        let rest = rest
            .strip_prefix("pi ")
            .and_then(|r| r.split_once(" failed: "))
            .filter(|(what, _)| !what.contains(' '))
            .map_or(rest, |(_, why)| why);
        error["message"] = json!(rest);
    }
}

/// Why `/compact` had nothing to do.
pub(super) fn idle_compaction(error: &Value) -> Option<&'static str> {
    let message = error["message"].as_str()?;
    if message.contains("Nothing to compact") {
        Some("Nothing to compact yet. This chat is still short.")
    } else if message.contains("Already compacted") {
        Some("This chat is already compacted.")
    } else {
        None
    }
}

/// Send the one skill of a prompt as Pi's `/skill:name`, when Pi loaded that
/// skill. Pi names no file, so only skills from folders Pi reads count.
pub(super) fn native_skill(commands: &HashSet<String>, blocks: &mut [Value]) {
    let Some(lead) = blocks
        .iter_mut()
        .find(|b| words(b).is_some_and(|w| !w.starts_with(GUARD_OPEN)))
    else {
        return;
    };
    let Some((skills, said)) = words(lead).and_then(super::shared::framed_skills) else {
        return;
    };
    let [(name, path)] = skills[..] else { return };
    let path = path.replace('\\', "/");
    let reads = ["/.agents/skills/", "/.pi/skills/", "/.pi/agent/skills/"]
        .iter()
        .any(|dir| path.contains(dir));
    let command = format!("skill:{name}");
    if reads && commands.contains(&command) {
        log::info!("[acp-pi] loading a skill natively");
        lead["text"] = json!(format!("/{command} {said}").trim_end());
    }
}

/// The listed commands with those Pi reports after a restart.
pub(super) fn with_commands(listed: &[Value], reported: &[Value]) -> Vec<Value> {
    let mut all: Vec<Value> = listed
        .iter()
        .filter(|c| text(c, "name").is_some_and(is_builtin))
        .cloned()
        .collect();
    for c in reported {
        let Some(name) = text(c, "name") else {
            continue;
        };
        if all.iter().any(|known| known["name"] == name) {
            continue;
        }
        let about = text(c, "description").map_or_else(
            || format!("({})", text(c, "source").unwrap_or("command")),
            str::to_string,
        );
        all.push(json!({ "name": name, "description": about, "input": { "hint": "optional arguments" } }));
    }
    all
}

/// A branch of a Pi session as the replay `manager::session_ext` reads, with
/// a cursor before each user message.
pub(super) fn history(entries: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for entry in entries {
        let Some(id) = text(entry, "id") else {
            continue;
        };
        let said = block(entry["text"].as_str().unwrap_or_default());
        if entry["role"] == "user" {
            out.push(
                json!({ "sessionUpdate": "user_message_chunk", "messageId": id, "content": said }),
            );
            out.push(json!({ "sessionUpdate": "cursor_update", "cursorId": id,
                "capabilities": { "fork": {} }, "anchor": { "position": "before", "messageId": id } }));
        } else {
            out.push(
                json!({ "sessionUpdate": "agent_message_chunk", "messageId": id, "content": said }),
            );
            for call in list(entry, "calls") {
                out.push(json!({ "sessionUpdate": "tool_call", "toolCallId": call }));
            }
        }
    }
    out
}
