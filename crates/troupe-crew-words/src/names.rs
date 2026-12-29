//! What a title asks for and what a tool is called, in plain words.

use serde_json::{Map, Value};

/// Words a request's title starts with when it says what the member would do.
const VERBS: [&str; 32] = [
    "add", "answer", "archive", "book", "call", "change", "create", "delete", "draft", "edit", "fetch", "forward",
    "label", "make", "move", "open", "pay", "post", "publish", "read", "refund", "remove", "rename", "reply", "run",
    "schedule", "search", "send", "share", "update", "upload", "write",
];

/// What a title asks to do, to follow "wants to". The member writes the title, so one that is
/// not a plain "Send the reply" or "wants to post" is None, and is quoted as it stands.
#[must_use]
pub fn act(title: &str) -> Option<String> {
    let title = title.trim();
    if let Some(rest) = title.strip_prefix("wants to ") {
        return Some(rest.to_owned());
    }
    let (first, rest) = title.split_once(' ')?;
    let first = first.to_lowercase();
    VERBS.contains(&first.as_str()).then(|| format!("{first} {rest}"))
}

/// `gmail_send` → "Gmail send"; `whatsapp` → "Whatsapp".
pub fn humanize(name: &str) -> String {
    let spaced = name.replace(['_', '-'], " ");
    let mut chars = spaced.trim().chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The agent's own file tools, and what they do to a file.
pub fn file_work(tool: &str) -> Option<&'static str> {
    match tool {
        "Read" => Some("reading files"),
        "Edit" => Some("changing files"),
        "Write" => Some("writing files"),
        _ => None,
    }
}

/// The tool without its app: "Label mail" of `mcp__gmail__label_mail`.
pub fn plain_tool(tool: &str) -> String {
    humanize(tool.rsplit("__").next().unwrap_or(tool))
}

/// What the tool is called with, from the input `raw` of its call. Codex has it one level down,
/// beside the names of the app and of the tool. None when it is not there, as when it was too big for
/// the chat's copy.
pub fn arguments<'a>(tool: Option<&str>, raw: &'a Map<String, Value>) -> Option<&'a Map<String, Value>> {
    // The host has these names the way Claude spells them.
    let spelled = |key: &str| {
        let name = raw.get(key)?.as_str()?.chars();
        Some(name.map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect::<String>())
    };
    let named = spelled("server").zip(spelled("tool")).map(|(app, tool)| format!("mcp__{app}__{tool}"));
    // Any other tool may have arguments of these names itself, and then they are shown.
    if named.is_some() && named.as_deref() == tool { raw.get("arguments")?.as_object() } else { Some(raw) }
}

/// Whether a title is a tool's own name and no more, as `mcp__gmail__send_reply` is. A file can have the
/// same sign in its name: "Edit src/__init__.py".
#[must_use]
pub fn is_tool_name(title: &str) -> bool {
    title.contains("__") && title.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
}

pub fn runs_commands(tool: &str) -> bool {
    matches!(tool.to_lowercase().as_str(), "bash" | "shell" | "terminal" | "powershell" | "exec" | "exec_command")
}

/// The label of a rule as a person reads it: "Changing files" for the agent's own `Edit`, "Send reply"
/// for "Gmail: send_reply". A rule made with the switch on a card is called what that request was
/// called, and for some AIs that is only the tool's name. Every other label stays as it is.
#[must_use]
pub fn plain_label(label: &str) -> String {
    if let Some(work) = file_work(label) {
        return humanize(work);
    }
    let tool = label.split_once(": ").map_or(label, |(_, tool)| tool);
    let is_name = tool.contains('_') && !tool.contains(char::is_whitespace);
    if is_name { plain_tool(tool) } else { label.to_owned() }
}

/// The lowercase words of an identifier: `sendDirectMessage`,
/// `send-direct-message` and `SEND_DIRECT_MESSAGE` all give
/// `send`, `direct`, `message`. Digits are words of their own.
#[must_use]
pub fn word_parts(name: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut part = String::new();
    let mut previous: Option<char> = None;
    let mut chars = name.chars().peekable();
    while let Some(c) = chars.next() {
        let starts_word = previous.is_some_and(|before| {
            (c.is_uppercase()
                && (before.is_lowercase()
                    || (before.is_uppercase() && chars.peek().is_some_and(|next| next.is_lowercase()))))
                || c.is_numeric() != before.is_numeric()
        });
        if (starts_word || !c.is_alphanumeric()) && !part.is_empty() {
            parts.push(std::mem::take(&mut part));
        }
        if c.is_alphanumeric() {
            part.extend(c.to_lowercase());
            previous = Some(c);
        } else {
            previous = None;
        }
    }
    if !part.is_empty() { parts.push(part); }
    parts
}
