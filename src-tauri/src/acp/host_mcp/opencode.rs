//! The `troupe` server of an OpenCode 2 process.
//!
//! OpenCode keeps one MCP server per name and folder, so every session of a
//! process in one folder shares one server. Its credentials name the process
//! and the folder. Each call names its session in
//! `_meta["ai.opencode/sessionID"]`, and the parent routes the call to that
//! session's own registration (`parent::opencode`).
//!
//! The child knows such a server by its provisional id, and hands the calling
//! session on inside that id. Every frame the child builds copies the id, so
//! no tool can lose the caller.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use parking_lot::Mutex;
use serde_json::Value;

/// `_meta` key of a `tools/call` with the OpenCode session that calls.
pub(crate) const CALLER_META: &str = "ai.opencode/sessionID";

const PREFIX: &str = "opencode:";
const SEPARATOR: char = '/';
const MAX_CALLER: usize = 256;
const MAX_KNOWN: usize = 4096;

/// Whether `session_id` is the provisional id of a shared server.
pub(crate) fn is_shared(session_id: &str) -> bool {
    session_id.starts_with(PREFIX)
}

pub(crate) fn new_id() -> String {
    format!("{PREFIX}{}", uuid::Uuid::new_v4())
}

/// `session_id` of a shared server with the session that calls.
pub(crate) fn with_caller(session_id: &str, caller: Option<&str>) -> String {
    match caller.filter(|c| !c.is_empty() && c.len() <= MAX_CALLER) {
        Some(caller) => format!("{session_id}{SEPARATOR}{caller}"),
        None => session_id.to_string(),
    }
}

/// The shared id and the caller inside `session_id`.
pub(crate) fn split(session_id: &str) -> (&str, Option<&str>) {
    match session_id.split_once(SEPARATOR) {
        Some((id, caller)) if !caller.is_empty() => (id, Some(caller)),
        Some((id, _)) => (id, None),
        None => (session_id, None),
    }
}

/// What the adapter saw of one process's sessions.
#[derive(Default)]
pub(crate) struct Seen(Mutex<SeenState>);

#[derive(Default)]
struct SeenState {
    open: HashSet<String>,
    /// Sessions that were open and closed, with their children.
    closed: HashSet<String>,
    /// Child session to its chat.
    children: HashMap<String, String>,
    /// What `ask_user` and `subagent_start` returned lately, oldest first.
    results: Vec<Returned>,
}

/// A result the transcript shows. A script may drop it, so the host keeps it.
struct Returned {
    caller: String,
    tool: &'static str,
    about: String,
    result: Value,
}

const MAX_RESULTS: usize = 32;

impl Seen {
    pub(crate) fn opened(&self, session: &str) {
        let mut seen = self.0.lock();
        seen.closed.remove(session);
        seen.open.insert(session.to_string());
    }

    pub(crate) fn closed(&self, session: &str) {
        let mut seen = self.0.lock();
        if seen.closed.len() > MAX_KNOWN {
            seen.closed.clear();
        }
        seen.open.remove(session);
        seen.closed.insert(session.to_string());
        let gone: Vec<String> = seen
            .children
            .iter()
            .filter(|(_, root)| *root == session)
            .map(|(child, _)| child.clone())
            .collect();
        for child in gone {
            seen.children.remove(&child);
            seen.closed.insert(child);
        }
    }

    pub(crate) fn child(&self, child: &str, parent: &str) {
        let mut seen = self.0.lock();
        let root = seen.children.get(parent).cloned().unwrap_or_else(|| parent.to_string());
        if root == child || !seen.open.contains(&root) || seen.open.contains(child) {
            return;
        }
        if seen.children.len() > MAX_KNOWN {
            seen.children.clear();
        }
        seen.closed.remove(child);
        seen.children.insert(child.to_string(), root);
    }

    pub(crate) fn root(&self, session: &str) -> Option<String> {
        let seen = self.0.lock();
        if seen.open.contains(session) {
            return Some(session.to_string());
        }
        seen.children.get(session).cloned()
    }

    pub(crate) fn was_closed(&self, session: &str) -> bool {
        self.0.lock().closed.contains(session)
    }

    pub(crate) fn returned(&self, caller: &str, tool: &'static str, about: &str, result: Value) {
        let mut seen = self.0.lock();
        if seen.results.len() >= MAX_RESULTS {
            seen.results.remove(0);
        }
        seen.results.push(Returned { caller: caller.to_string(), tool, about: about.trim().to_string(), result });
    }

    /// Take the result `tool` gave `caller` for `about`.
    pub(crate) fn take(&self, caller: &str, tool: &str, about: &str) -> Option<Value> {
        let mut seen = self.0.lock();
        let at = seen
            .results
            .iter()
            .position(|r| r.caller == caller && r.tool == tool && r.about == about.trim())?;
        Some(seen.results.remove(at).result)
    }

    pub(crate) fn open(&self) -> Vec<String> {
        self.0.lock().open.iter().cloned().collect()
    }
}

/// One shared server.
#[derive(Clone)]
pub(crate) struct Shared {
    pub id: String,
    pub agent_id: String,
    /// The port of the parent that issued it.
    pub port: u16,
    pub seen: Arc<Seen>,
}

/// Shared token to its server. An entry lives as long as its process.
static SERVERS: LazyLock<Mutex<HashMap<String, Shared>>> = LazyLock::new(Mutex::default);

pub(crate) fn insert(token: String, shared: Shared) {
    SERVERS.lock().insert(token, shared);
}

pub(crate) fn find(token: &str) -> Option<Shared> {
    SERVERS.lock().get(token).cloned()
}

/// What was seen of the process of `agent_id`.
pub(crate) fn seen_by(agent_id: &str) -> Option<Arc<Seen>> {
    SERVERS.lock().values().find(|s| s.agent_id == agent_id).map(|s| Arc::clone(&s.seen))
}

/// The process that held `token` ended.
pub(crate) fn forget(token: &str) {
    SERVERS.lock().remove(token);
}

/// How an OpenCode model reaches Troupe's tools.
const HOW: &str = "In OpenCode, call each Troupe tool inside the `execute` tool as \
`await tools.troupe.<tool>({...})`, and return its result. For example: \
`return await tools.troupe.set_session_title({ title: \"Fix login redirect\", branch: \"fix-login-redirect\" })`, \
`await tools.troupe.plan({ todos: [{ content: \"Read the code\", status: \"in_progress\" }, { content: \"Fix it\", status: \"pending\" }] })`, \
`return await tools.troupe.ask_user({ question: \"Which one?\", options: [{ label: \"A\" }, { label: \"B\" }] })`, \
`return await tools.troupe.read_chat({ chat_id: \"...\" })`. \
Look up the input of any other Troupe tool with `return search({ namespace: \"troupe\", query: \"<tool>\" })`. \
If your tool list shows `troupe_plan` and the like, call those directly.";

const CONTRACT_HINT: &str =
    "If your client lists its tools by name only or behind a search, load a tool before you call it.";
const INSTRUCTIONS_HINT: &str = "Troupe tools: if your client lists one of these tools by name \
only, load its definition (for example with tool search) before you call it.";

/// The tools the contract and the instructions name.
const NAMED: [&str; 20] = [
    "set_session_title",
    "plan",
    "ask_user",
    "read_chat",
    "subagent_start",
    "subagent_list_agents",
    "subagent_wait",
    "subagent_send",
    "start_chat",
    "send_to_chat",
    "automation_guide",
    "mcp_install",
    "browser",
    "comu_guide",
    "comu_list_windows",
    "comu_get_window_state",
    "comu_click",
    "comu_type_text",
    "comu_run_steps",
    "read_canvas_guide",
];

fn in_code_mode(text: &str) -> String {
    let mut out = text.to_string();
    for tool in NAMED.iter().chain(&["read_cards_guide"]) {
        out = out.replace(&format!("`{tool}`"), &format!("`tools.troupe.{tool}`"));
    }
    out
}

/// The MCP `instructions` for an OpenCode model.
pub(crate) fn instructions(cards: bool) -> String {
    let all = super::session_instructions(cards);
    // The canvas guide is figcraft's text and stays as it is.
    let canvas = super::canvas_tools::instructions();
    let (own, rest) = all.split_at(all.strip_suffix(canvas.as_str()).map_or(all.len(), str::len));
    let own = in_code_mode(&own.replace(INSTRUCTIONS_HINT, "Troupe tools:"));
    format!("{HOW}\n\n{own}{rest}")
}

/// `text` of a prompt with the contract's note in the form OpenCode takes.
/// `None` when it holds no such note.
pub(crate) fn briefing(text: &str) -> Option<String> {
    const OPEN: &str = "<troupe-context>";
    const CLOSE: &str = "</troupe-context>";
    let start = text.find(OPEN)?;
    let end = start + text[start..].find(CLOSE)?;
    let note = &text[start..end];
    if !note[OPEN.len()..].trim_start().starts_with("This is from Troupe, not from the user.") {
        return None;
    }
    let rewritten = in_code_mode(note).replace(CONTRACT_HINT, HOW);
    (rewritten != note).then(|| format!("{}{rewritten}{}", &text[..start], &text[end..]))
}

#[cfg(test)]
#[path = "opencode_tests.rs"]
mod tests;
