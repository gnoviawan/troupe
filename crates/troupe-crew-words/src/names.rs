//! What a title asks for and what a tool is called, in plain words.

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

pub fn runs_commands(tool: &str) -> bool {
    matches!(tool.to_lowercase().as_str(), "bash" | "shell" | "terminal" | "powershell" | "exec" | "exec_command")
}

/// "Changing files" for the agent's own `Edit`; every other label as it is.
#[must_use]
pub fn plain_label(label: &str) -> String {
    file_work(label).map_or_else(|| label.to_owned(), humanize)
}
