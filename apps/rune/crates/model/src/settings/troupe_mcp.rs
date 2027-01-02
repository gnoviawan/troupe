//! Settings → Troupe MCP's types and words (`TroupeMcpSettings.tsx`, `troupe-mcp-copy.ts`,
//! `troupe-mcp-api.ts`, `shared/types/troupe-mcp.types.ts`).

use serde::Deserialize;

/// The page id, in the rail and in `/host/troupe-mcp`'s settings window.
pub const PAGE: &str = "troupe-mcp";

/// How often the open page reads the status again (`TROUPE_MCP_REFRESH_MS`), in seconds.
pub const REFRESH_SECS: f64 = 5.0;

/// `TroupeMcpTransport`.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Local,
    Remote,
}

/// `TroupeMcpClient`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Client {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    pub transport: Transport,
    #[serde(default)]
    pub address: Option<String>,
    pub first_seen_ms: f64,
    pub last_seen_ms: f64,
    pub active: bool,
    pub tool_calls: u64,
    #[serde(default)]
    pub last_tool: Option<String>,
}

/// `TroupeMcpActivity`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub at_ms: f64,
    pub client_id: String,
    pub client_name: String,
    pub tool: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    pub ok: bool,
}

/// `TroupeMcpLocal`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Local {
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub fell_back: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub helper_command: Option<String>,
}

/// `TroupeMcpStatus`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub enabled: bool,
    pub allow_approvals: bool,
    pub port: u16,
    pub path: String,
    #[serde(default)]
    pub local: Option<Local>,
    #[serde(default)]
    pub clients: Vec<Client>,
    #[serde(default)]
    pub activity: Vec<Activity>,
    #[serde(default = "yes")]
    pub can_change: bool,
    #[serde(default)]
    pub same_computer: bool,
    /// Why the settings in effect are not saved; saving again clears it.
    #[serde(default)]
    pub not_saved: Option<String>,
}

fn yes() -> bool {
    true
}

/// The AI apps named under "Works with" (`WORKS_WITH`).
pub const WORKS_WITH: [&str; 6] = ["Claude Code", "Cursor", "Codex", "Gemini CLI", "Claude Desktop", "ChatGPT"];

/// Where the prompt connects to (`connectPrompt`'s target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Local(&'a str),
    Remote(&'a str),
}

const PROMPT_STEPS: &str = "1. Add it to your own MCP settings for all my projects.
2. If you can't add it yourself, give me the exact steps for this app.
3. Reload, or tell me to restart you. Then call troupe-app's list_projects and tell me how many projects you see.";

/// `connectPrompt`: the one prompt for every AI app. It never holds the token.
#[must_use]
pub fn connect_prompt(target: &Target<'_>) -> String {
    let details = match target {
        Target::Local(command) => format!("Name:     troupe-app\nCommand:  {command}"),
        Target::Remote(url) => format!(
            "Name:     troupe-app\nURL:      {url}\nToken:    read it from the TROUPE_TOKEN env variable (send it as a Bearer token)"
        ),
    };
    format!("Connect yourself to my Troupe app with MCP, then check it works.\n\n{details}\n\n{PROMPT_STEPS}")
}

/// `toolLabel`: what each tool call reads as in the activity log.
#[must_use]
pub fn tool_label(tool: &str) -> &str {
    match tool {
        "list_projects" => "Listed projects",
        "list_agents" => "Listed agents",
        "list_threads" => "Listed chats",
        "get_thread_status" => "Checked status",
        "read_thread" => "Read a chat",
        "start_thread" => "Started a chat",
        "send_to_thread" => "Sent a message",
        "cancel_thread" => "Stopped a turn",
        "list_pending_approvals" => "Checked approvals",
        "respond_approval" => "Answered approval",
        other => other,
    }
}

/// `clientInitials`: "claude-code" → "CC", "cursor" → "Cu".
#[must_use]
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| c.is_whitespace() || matches!(c, '-' | '_' | '.')).filter(|w| !w.is_empty()).collect();
    let first = |w: &str| w.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    match words.as_slice() {
        [a, b, ..] => format!("{}{}", first(a), first(b)),
        [a] => {
            let rest: String = a.chars().skip(1).take(1).collect();
            format!("{}{rest}", first(a))
        }
        [] => "?".to_owned(),
    }
}

/// `clientWhere`: "This computer" or "Remote · 203.0.113.24", then since or last seen, with
/// `clock` formatting a time.
#[must_use]
pub fn client_where(client: &Client, clock: impl Fn(f64) -> String) -> String {
    let via = match client.transport {
        Transport::Local => "This computer".to_owned(),
        Transport::Remote => format!("Remote · {}", client.address.as_deref().unwrap_or("unknown address")),
    };
    let when = if client.active {
        format!("since {}", clock(client.first_seen_ms))
    } else {
        format!("last seen {}", clock(client.last_seen_ms))
    };
    format!("{via} · {when}")
}

/// `clientsSummary`: "2 active · 1 idle", or `None` with no apps.
#[must_use]
pub fn clients_summary(clients: &[Client]) -> Option<String> {
    if clients.is_empty() {
        return None;
    }
    let active = clients.iter().filter(|c| c.active).count();
    let idle = clients.len() - active;
    let parts: Vec<String> = [(active, "active"), (idle, "idle")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}"))
        .collect();
    Some(parts.join(" · "))
}

/// `verifiedCall`: the newest successful list_projects call.
#[must_use]
pub fn verified_call(activity: &[Activity]) -> Option<&Activity> {
    activity.iter().find(|a| a.tool == "list_projects" && a.ok)
}

/// `"{n} call"` / `"{n} calls"`.
#[must_use]
pub fn calls(n: u64) -> String {
    if n == 1 { "1 call".to_owned() } else { format!("{n} calls") }
}

/// `endpointUrl`: where an AI app reaches Troupe MCP from this device. `origin` is the page's
/// server origin for a device that is not beside the host.
#[must_use]
pub fn endpoint_url(status: &Status, origin: &str) -> Option<String> {
    if status.same_computer {
        return status.local.as_ref().and_then(|l| l.port).map(|port| format!("http://127.0.0.1:{port}{}", status.path));
    }
    (!origin.is_empty()).then(|| format!("{}{}", origin.trim_end_matches('/'), status.path))
}

/// The endpoint line's state words.
#[must_use]
pub fn listening_words(status: &Status) -> &'static str {
    let failed = status.same_computer && status.local.as_ref().is_some_and(|l| l.error.is_some());
    if !status.enabled {
        "Off"
    } else if failed {
        "Not listening"
    } else if status.same_computer {
        "Listening on this computer"
    } else {
        "Listening on this server"
    }
}

/// The Endpoint group's meta.
#[must_use]
pub fn endpoint_meta(status: &Status) -> String {
    if status.same_computer {
        let port = status.local.as_ref().and_then(|l| l.port).unwrap_or(status.port);
        format!("Local only · port {port}")
    } else {
        "This server".to_owned()
    }
}

pub const SERVER_UNREACHABLE_ERROR: &str =
    "Could not reach Troupe. Check that the server is running and try again.";

/// Turn an HTTP failure into words suited for the Settings → Troupe MCP banner.
#[must_use]
pub fn describe_error(code: &str, error: &str) -> String {
    if code == "NETWORK_ERROR" {
        SERVER_UNREACHABLE_ERROR.to_owned()
    } else {
        error.to_owned()
    }
}

pub const TITLE_SWITCH: &str = "Let other AI apps use Troupe";
pub const TITLE_SWITCH_HELP: &str = "Claude Code, Cursor, Codex, ChatGPT and other AI apps can start and watch chats here. Not the same as MCP servers, which are tools Troupe's own agents use.";
pub const APPROVALS: &str = "Let connected AI answer permission requests";
pub const APPROVALS_HELP: &str = "When an agent asks to edit files or run a command, a connected AI can answer. Off: you answer every request in Troupe.";
pub const VIEW_ONLY: &str = "View only on this device. You can see which AI is connected and what it did. Turning Troupe MCP on or off and its permissions stay with the host owner.";
pub const LOADING: &str = "Loading Troupe MCP…";
/// `notSaved`'s notice, before the host's reason.
pub const NOT_SAVED: &str = "These settings are in effect but were not saved, so they reset when Troupe restarts:";
pub const NO_CLIENTS_ON: &str = "No AI has connected yet. Paste the prompt below into one and it shows up here.";
pub const NO_CLIENTS_OFF: &str = "Turn on Troupe MCP, then connect an AI. Every app that connects shows up here.";
pub const CONNECT_META: &str = "One prompt for every AI. Paste it, and the AI connects and checks itself.";
pub const PROMPT_OFF: &str = "Turn on Troupe MCP to get the prompt for your AI.";
pub const PROMPT_LOCAL_NOTE: &str = "Paste it into any AI. No token inside: the helper finds it on this computer.";
pub const PROMPT_REMOTE_NOTE: &str = "The token stays out of the prompt. Ask the host owner for it.";
pub const NAME_NOTE: &str = "Name reported by the app. Access comes from the token.";
pub const VERIFIED_NOTE: &str = "Shown once a connected AI lists your projects through Troupe MCP.";

#[cfg(test)]
#[path = "troupe_mcp_tests.rs"]
mod tests;
