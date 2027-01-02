//! Human titles for tool calls whose ACP kind says nothing (`other` or none): Troupe's own MCP
//! tools ("Started sub-agent Review", "Asked Which branch?"), other MCP servers' tools
//! ("Create issue" · github) and Claude's native tools the agent leaves untitled (`ToolSearch`).
//! Ported from `tool-call-names.ts`; `tools/parity/vectors/out/tool-call` pins both.

use model::js_trim;
use serde_json::Value;

type Object = model::acp::types::Object;

/// `ToolName`: a tool name split into its MCP server (None for an agent's own tool) and tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolName {
    pub server: Option<String>,
    pub tool: String,
    /// From a `server: tool` title, which may also be prose ("Note: done").
    pub loose: bool,
}

/// `HumanToolTitle`: the row's verb, object, trailing meta and icon name (`ToolIconName`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Human {
    pub verb: String,
    pub primary: String,
    pub detail: Option<String>,
    pub icon: &'static str,
}

type Primary = fn(Option<&Value>) -> String;

/// `NamedTool`: the present and past verb, the icon, and what the input names.
struct Named(&'static str, &'static str, &'static str, Primary);

/// Server names Troupe's own MCP bridge registers under.
const TROUPE_SERVERS: [&str; 2] = ["troupe", "termul"];

fn text(input: Option<&Value>, key: &str) -> String {
    input.and_then(|i| i.get(key)).and_then(Value::as_str).map(|s| js_trim(s).to_owned()).unwrap_or_default()
}

fn none(_: Option<&Value>) -> String {
    String::new()
}

fn task_titles(input: Option<&Value>) -> String {
    let tasks = input.and_then(|i| i.get("tasks")).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    tasks.iter().map(|task| text(Some(task), "title")).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

/// `TROUPE_TOOLS`.
fn troupe_tool(name: &str) -> Option<Named> {
    Some(match name {
        "ask_user" => Named("Asking", "Asked", "question", |i| text(i, "question")),
        "subagent_start" => Named("Starting sub-agent", "Started sub-agent", "agent", |i| {
            let title = text(i, "title");
            if title.is_empty() { text(i, "agent") } else { title }
        }),
        "subagent_list_agents" => Named("Listing sub-agents", "Listed sub-agents", "agent", none),
        "subagent_send" => Named("Messaging sub-agent", "Messaged sub-agent", "agent", none),
        "subagent_wait" => Named("Waiting for sub-agent", "Waited for sub-agent", "agent", none),
        "subagent_status" => Named("Checking sub-agents", "Checked sub-agents", "agent", none),
        "subagent_stop" => Named("Stopping sub-agent", "Stopped sub-agent", "agent", none),
        "subagent_answer" => Named("Answering sub-agent", "Answered sub-agent", "agent", none),
        "subagent_task_create" => Named("Creating sub-agent tasks", "Created sub-agent tasks", "agent", task_titles),
        "subagent_task_list" => Named("Listing sub-agent tasks", "Listed sub-agent tasks", "agent", none),
        "subagent_task_cancel" => Named("Cancelling sub-agent task", "Cancelled sub-agent task", "agent", none),
        "message_parent" => Named("Messaging parent chat", "Messaged parent chat", "chat", none),
        "start_chat" => Named("Starting chat", "Started chat", "chat", |i| text(i, "title")),
        "send_to_chat" => Named("Messaging chat", "Messaged chat", "chat", none),
        "read_chat" => Named("Reading chat", "Read chat", "chat", none),
        "crew_look_back" => Named("Looking through earlier work", "Looked through earlier work", "chat", none),
        "crew_projects" => Named("Looking at the projects", "Looked at the projects", "chat", none),
        "crew_skill_read" => Named("Looking up how to do it", "Looked up how to do it", "skill", none),
        "crew_note_change" => Named("Updating notes", "Updated notes", "skill", none),
        "crew_skill_save" => Named("Writing down how to do it", "Wrote down how to do it", "skill", none),
        "list_started_chats" => Named("Listing chats", "Listed chats", "chat", none),
        "set_session_title" => Named("Naming chat", "Named chat", "chat", |i| text(i, "title")),
        "mcp_install" => Named("Installing MCP server", "Installed MCP server", "mcp", none),
        "browser" => Named("Using browser", "Used browser", "fetch", |i| text(i, "action")),
        _ => return None,
    })
}

/// `toolSearchPrimary`: `select:A,B` loads tools A and B by name; anything else is a search.
fn tool_search_primary(input: Option<&Value>) -> String {
    let query = text(input, "query");
    match query.strip_prefix("select:") {
        Some(names) => names.split(',').map(js_trim).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", "),
        None => query,
    }
}

/// `NATIVE_TOOLS`: Claude's native tools that reach the client with kind `other`.
fn native_tool(name: &str) -> Option<Named> {
    Some(match name {
        "ToolSearch" => Named("Loading tools", "Loaded tools", "search", tool_search_primary),
        "Skill" => Named("Using skill", "Used skill", "skill", |i| text(i, "skill")),
        "ListMcpResourcesTool" => Named("Listing MCP resources", "Listed MCP resources", "mcp", none),
        "ReadMcpResourceTool" => Named("Reading MCP resource", "Read MCP resource", "mcp", |i| text(i, "uri")),
        "BashOutput" => Named("Reading command output", "Read command output", "execute", none),
        "KillShell" | "KillBash" => Named("Stopping command", "Stopped command", "execute", none),
        _ => return None,
    })
}

/// `IDENT`: `[A-Za-z0-9_-]+`.
fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn name(server: Option<&str>, tool: &str, loose: bool) -> ToolName {
    ToolName { server: server.map(str::to_owned), tool: tool.to_owned(), loose }
}

/// `mcp__(.+?)__(.+)`: the shortest server that leaves a tool; `.` matches no line break.
fn mcp_form(name_: &str) -> Option<ToolName> {
    let rest = name_.strip_prefix("mcp__")?;
    if rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let at = rest.char_indices().skip(1).map(|(p, _)| p).find(|&p| rest[p..].starts_with("__") && rest.len() > p + 2)?;
    Some(name(Some(&rest[..at]), &rest[at + 2..], false))
}

/// `parseName`: `mcp__server__tool`, `server: tool`, `tool (server MCP Server)`, `troupe.tool`, or
/// a native name.
fn parse_name(raw: &str) -> Option<ToolName> {
    let n = js_trim(raw);
    if let Some(parsed) = mcp_form(n) {
        return Some(parsed);
    }
    if let Some((server, tool)) = n.split_once(':') {
        // JavaScript's `\s`: Unicode spaces and the BOM, but not NEL (U+0085).
        let tool = tool.trim_start_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}');
        if is_ident(server) && is_ident(tool) {
            return Some(name(Some(server), tool, true));
        }
    }
    if let Some((tool, server)) = n.strip_suffix(" MCP Server)").and_then(|s| s.split_once(" (")) {
        if is_ident(tool) && is_ident(server) {
            return Some(name(Some(server), tool, false));
        }
    }
    if let Some((server, tool)) = n.split_once('.') {
        if TROUPE_SERVERS.iter().any(|t| server.eq_ignore_ascii_case(t)) && is_ident(tool) {
            return Some(name(Some(server), tool, false));
        }
    }
    native_tool(n).map(|_| name(None, n, false))
}

/// `toolCallName`: Claude's `_meta.claudeCode.toolName`, else the call's title.
pub fn tool_call_name(tool: &Object) -> Option<ToolName> {
    let meta = tool.get("_meta").and_then(|m| m.get("claudeCode")).and_then(|c| c.get("toolName")).and_then(Value::as_str);
    [meta, tool.get("title").and_then(Value::as_str)].into_iter().flatten().find_map(parse_name)
}

/// The other MCP server a call ran on. Troupe's own tools and native tools are none,
/// so a tool row keeps today's glyph for those.
pub fn external_mcp_server(tool: &Object) -> Option<String> {
    let human = human_title(tool, false)?;
    (human.icon == "mcp").then_some(human.detail).flatten()
}

/// `troupeToolName`: the Troupe MCP tool a call ran (`ask_user`, `subagent_start`, ...).
pub fn troupe_tool_name(tool: &Object) -> Option<String> {
    let name = tool_call_name(tool)?;
    let server = name.server?.to_lowercase();
    TROUPE_SERVERS.contains(&server.as_str()).then_some(name.tool)
}

/// `sentence`: `create_issue` becomes "Create issue".
fn sentence(tool: &str) -> String {
    let words = tool.split(['_', '-']).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ").to_lowercase();
    let mut chars = words.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// `humanToolTitle`: the human title of an untyped tool call, or None to keep the agent's own
/// title (no recognizable tool name, or a `server: word` that may be prose).
pub fn human_title(tool: &Object, running: bool) -> Option<Human> {
    if let Some(human) = super::opencode_tools::human(tool, running) {
        return Some(human);
    }
    let name = tool_call_name(tool)?;
    if !is_ident(&name.tool) {
        return None;
    }
    let input = tool.get("rawInput").filter(|i| i.is_object() || i.is_array()).map(super::codex_mcp::arguments);
    let troupe = name.server.as_deref().is_some_and(|s| TROUPE_SERVERS.contains(&s.to_lowercase().as_str()));
    let known = match &name.server {
        None => native_tool(&name.tool),
        Some(_) if troupe => troupe_tool(&name.tool),
        Some(_) => None,
    };
    if let Some(Named(now, done, icon, primary)) = known {
        let verb = if running { now } else { done }.to_owned();
        let primary = primary(input);
        // With nothing to name, the phrase itself is the row's subject.
        return Some(if primary.is_empty() {
            Human { verb: String::new(), primary: verb, detail: None, icon }
        } else {
            Human { verb, primary, detail: None, icon }
        });
    }
    let server = name.server?;
    if troupe {
        return Some(Human { verb: String::new(), primary: sentence(&name.tool), detail: None, icon: "mcp" });
    }
    // A one-word `server: tool` title may be prose; only a snake/kebab tool reads as a tool.
    if name.loose && !name.tool.contains(['_', '-']) {
        return None;
    }
    Some(Human { verb: String::new(), primary: sentence(&name.tool), detail: Some(server), icon: "mcp" })
}
